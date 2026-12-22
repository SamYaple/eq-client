//! Report the light baked into a zone's EQG around some points, without
//! connecting to a game server.
//!
//! `inspect_eqg_light <install directory> <zone> x y z [x y z ...]` takes
//! world coordinates. For each point it lists the baked colours (`.lit`) of the
//! terrain's vertices and of the placed models near it, and the zone's point
//! lights, nearest first.
use glam::Vec3;
use libeq::pfs::PfsReader;
use libeq_eqg::{mesh, zone};
use std::collections::BTreeMap;
use std::error::Error;
use std::fs::File;
use std::path::PathBuf;

/// How far from a point its vertices and models are.
const NEAR: [f32; 2] = [40.0, 120.0];

fn main() -> Result<(), Box<dyn Error>> {
    let mut args = std::env::args().skip(1);
    let directory = PathBuf::from(args.next().ok_or("supply an EQ install directory")?);
    let name = args.next().ok_or("supply a zone short name")?;
    let query = args
        .map(|value| value.parse::<f32>())
        .collect::<Result<Vec<_>, _>>()?;
    let points: Vec<Vec3> = query
        .as_chunks::<3>()
        .0
        .iter()
        .map(|point| Vec3::from_array(*point))
        .collect();
    let mut archive = PfsReader::open(File::open(directory.join(format!("{name}.eqg")))?)?;
    let files = archive.filenames()?;
    let mut baked = BTreeMap::new();
    for file in &files {
        let lower = file.to_ascii_lowercase();
        if let Some(stem) = lower.strip_suffix(".lit") {
            let bytes = archive.get(file)?.ok_or("missing colours")?;
            match colours(&bytes) {
                Some(colours) => drop(baked.insert(stem.to_owned(), colours)),
                None => println!("{file}: not a colour list"),
            }
        }
    }
    println!("Colour lists: {}", baked.len());
    for (what, colours) in &baked {
        if colours.len() > 20_000 {
            println!("{what}: {}", summary(colours));
        }
    }
    for file in files.iter().filter(|file| ends(file, ".ter")) {
        let bytes = archive.get(file)?.ok_or("missing terrain")?;
        let mesh = mesh::parse(&bytes)?;
        let stem = file.to_ascii_lowercase().replace(".ter", "");
        println!("Terrain {file}: {} vertices", mesh.vertices.len());
        let Some(colours) = baked.get(&stem) else {
            println!("  no colour list of its own");
            continue;
        };
        for point in &points {
            for reach in NEAR {
                let near: Vec<[u8; 4]> = mesh
                    .vertices
                    .iter()
                    .zip(colours)
                    .filter(|(vertex, _)| world(vertex.position).distance(*point) < reach)
                    .map(|(_, colour)| *colour)
                    .collect();
                println!("  within {reach} of {point}: {}", summary(&near));
            }
            columns(&mesh, colours, *point);
        }
    }
    for file in files.iter().filter(|file| ends(file, ".zon")) {
        let bytes = archive.get(file)?.ok_or("missing descriptor")?;
        let descriptor = zone::parse(&bytes)?;
        models(&mut archive, &files, &descriptor, &baked, &points)?;
        lights(&descriptor, &points)?;
    }
    textures(&directory, &name)
}

fn ends(file: &str, extension: &str) -> bool {
    file.to_ascii_lowercase().ends_with(extension)
}

/// A point of the terrain or a placement in world coordinates.
fn world(position: [f32; 3]) -> Vec3 {
    eq_client_axes::to_world(eq_client_axes::from_wld(Vec3::from_array(position)))
}

/// A list's colours as red, green, blue and alpha.
fn colours(bytes: &[u8]) -> Option<Vec<[u8; 4]>> {
    let (count, rest) = bytes.strip_prefix(b"EQGP")?.split_first_chunk::<4>()?;
    let words = rest.as_chunks::<4>().0;
    (u32::from_le_bytes(*count) as usize == words.len()).then(|| {
        let colour = |[blue, green, red, alpha]: &[u8; 4]| [*red, *green, *blue, *alpha];
        words.iter().map(colour).collect()
    })
}

/// How many colours, and each channel's lowest, median and highest tenth.
fn summary(colours: &[[u8; 4]]) -> String {
    if colours.is_empty() {
        return "none".to_owned();
    }
    let channels = ["red", "green", "blue", "alpha"].into_iter().enumerate();
    let tenths = channels.map(|(channel, name)| {
        let mut values: Vec<u8> = colours.iter().map(|colour| colour[channel]).collect();
        values.sort_unstable();
        let at = |tenth: usize| values[(values.len() - 1) * tenth / 10];
        format!("{name} {}/{}/{}", at(1), at(5), at(9))
    });
    let tenths = tenths.collect::<Vec<_>>().join(", ");
    format!("{} colours; {tenths}", colours.len())
}

/// How far apart the columns [`columns`] looks along are, and how many there
/// are to each side of the point.
const COLUMNS: (f32, i16) = (25.0, 3);

/// The terrain's faces above and below a grid of spots around a point: what
/// is drawn there, and the baked colours of its corners.
fn columns(mesh: &mesh::Mesh<'_>, colours: &[[u8; 4]], around: Vec3) {
    let (step, side) = COLUMNS;
    for (x, y) in (-side..=side).flat_map(|x| (-side..=side).map(move |y| (x, y))) {
        let spot = around.truncate() + glam::Vec2::new(f32::from(x), f32::from(y)) * step;
        println!("  At {spot:.0}:");
        for face in &mesh.triangles {
            let corners = face.vertex_indices.map(|index| index as usize);
            let [a, b, c] = corners.map(|corner| world(mesh.vertices[corner].position));
            let across =
                |from: Vec3, to: Vec3| (to - from).truncate().perp_dot(spot - from.truncate());
            let (ab, bc, ca) = (across(a, b), across(b, c), across(c, a));
            let sum = ab + bc + ca;
            if sum == 0.0 || [ab, bc, ca].iter().any(|part| part * sum < 0.0) {
                continue;
            }
            let height = (c.z * ab + a.z * bc + b.z * ca) / sum;
            let material = mesh
                .materials
                .iter()
                .find(|material| material.index == face.material_index);
            let name = |offset: Option<u32>| {
                offset.map_or_else(String::new, |offset| {
                    mesh.string(offset).map_or_else(
                        |_| String::new(),
                        |name| String::from_utf8_lossy(name).into(),
                    )
                })
            };
            println!(
                "    height {height:.1}, facing {:.2}, {} ({}), flags {:#x}, colours {:?}",
                (b - a).cross(c - a).normalize_or_zero().z,
                name(material.map(|material| material.name_offset)),
                name(material.and_then(|material| material.shader_offset)),
                face.flags,
                corners.map(|corner| colours[corner]),
            );
        }
    }
}

fn models(
    archive: &mut PfsReader<File>,
    files: &[String],
    descriptor: &zone::Zone<'_>,
    baked: &BTreeMap<String, Vec<[u8; 4]>>,
    points: &[Vec3],
) -> Result<(), Box<dyn Error>> {
    let mut fits = BTreeMap::<String, usize>::new();
    for placement in &descriptor.placements {
        let name = String::from_utf8_lossy(descriptor.string(placement.name_offset)?).into_owned();
        let Some(Some(model)) = placement
            .model_index
            .and_then(|index| descriptor.models.get(index as usize))
        else {
            continue;
        };
        let model = String::from_utf8_lossy(descriptor.string(*model)?).to_ascii_lowercase();
        let Some(file) = files
            .iter()
            .find(|file| file.eq_ignore_ascii_case(&model) || ends(file, &format!("{model}.mod")))
        else {
            continue;
        };
        let bytes = archive.get(file)?.ok_or("missing model")?;
        let mesh = mesh::parse(&bytes)?;
        let list = baked.get(&name.to_ascii_lowercase());
        let fit = match list {
            Some(list) if list.len() == mesh.vertices.len() => "a list of the model's length",
            Some(_) => "a list of another length",
            None => "no list",
        };
        *fits.entry(fit.to_owned()).or_default() += 1;
        let at = world(placement.position);
        for point in points {
            if at.distance(*point) > NEAR[1] {
                continue;
            }
            let mut shaders = Vec::new();
            for material in &mesh.materials {
                if let Some(shader) = material.shader_offset {
                    shaders.push(String::from_utf8_lossy(mesh.string(shader)?).into_owned());
                }
            }
            println!(
                "Near {point}: {name} of {file} at {at:.0}, {} vertices, {shaders:?}, {fit}: {}",
                mesh.vertices.len(),
                list.map_or_else(String::new, |list| summary(list))
            );
        }
    }
    println!("Placed models: {fits:?}");
    Ok(())
}

fn lights(descriptor: &zone::Zone<'_>, points: &[Vec3]) -> Result<(), Box<dyn Error>> {
    for point in points {
        println!("Lights by distance from {point}:");
        let mut found = Vec::new();
        for light in &descriptor.lights {
            let [x, y, z, red, green, blue, radius] = light.data.map(f32::from_bits);
            // Lights are stored on another basis than the terrain, as the zone
            // reader notes.
            let at = world([y, -x, z]);
            let name = String::from_utf8_lossy(descriptor.string(light.name_offset)?).into_owned();
            found.push((
                at.distance(*point),
                format!("{name} at {at:.0}: radius {radius}, colour {red:.2} {green:.2} {blue:.2}"),
            ));
        }
        found.sort_by(|a, b| a.0.total_cmp(&b.0));
        for (distance, light) in found {
            println!("  {distance:.0}: {light}");
        }
    }
    Ok(())
}

/// The mean colour of every texture the zone draws, by name.
fn textures(directory: &std::path::Path, name: &str) -> Result<(), Box<dyn Error>> {
    let layout = eq_client_assets::ZoneLayout::Revamped;
    let zone = eq_client_assets::load_zone_with_graphics(directory, name, layout, &[])?;
    for texture in &zone.textures {
        let mut sums = [0_u64; 4];
        for pixel in texture.rgba8.as_chunks::<4>().0 {
            for (sum, value) in sums.iter_mut().zip(pixel) {
                *sum += u64::from(*value);
            }
        }
        let pixels = (u64::from(texture.width) * u64::from(texture.height)).max(1);
        println!(
            "Texture {}: mean {:?}",
            texture.name,
            sums.map(|sum| sum / pixels)
        );
    }
    Ok(())
}
