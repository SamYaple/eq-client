//! Report what a zone's EQG archive holds and whether the ordinary zone
//! reader takes it, without connecting to a game server.
//!
//! `inspect_eqg_zone <install directory> <zone> [x y z]` reads the EQG even
//! where a classic archive is installed beside it: the archive and any
//! descriptor beside it are copied into a temporary directory for the read. With a point, in
//! world coordinates, it also reports the region there, the floors under and
//! over it, every terrain face in that column (walked through or not), and the
//! nearest spots to stand in lava.
use eq_client_assets::ZoneAsset;
use glam::{Mat4, Quat, Vec3};
use libeq::pfs::PfsReader;
use libeq_eqg::{mesh, zone};
use std::collections::BTreeMap;
use std::error::Error;
use std::fs::File;
use std::path::{Path, PathBuf};

type Counts = BTreeMap<String, usize>;

fn count(counts: &mut Counts, key: impl Into<String>) {
    *counts.entry(key.into()).or_default() += 1;
}

fn main() -> Result<(), Box<dyn Error>> {
    let mut args = std::env::args().skip(1);
    let directory = PathBuf::from(args.next().ok_or("supply an EQ install directory")?);
    let name = args.next().ok_or("supply a zone short name")?;
    if !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return Err("invalid zone short name".into());
    }
    let query = args
        .map(|value| value.parse::<f32>())
        .collect::<Result<Vec<_>, _>>()?;
    let point: Option<[f32; 3]> = match query.len() {
        0 => None,
        3 => Some([query[0], query[1], query[2]]),
        _ => return Err("supply exactly three world coordinates: x, y, z".into()),
    };
    let path = directory.join(format!("{name}.eqg"));
    let loose = beside(&directory, &name)?;
    let mut archive = PfsReader::open(File::open(&path)?)?;
    let files = archive.filenames()?;
    members(&files);
    let mut descriptors = Vec::new();
    for file in files.iter().filter(|file| is(file, "zon")) {
        let bytes = archive.get(file)?.ok_or("missing descriptor")?;
        descriptors.push((file.clone(), bytes));
    }
    if let Some(loose) = &loose {
        let name = format!("{} beside the archive", loose.display());
        descriptors.push((name, std::fs::read(loose)?));
    }
    for (file, bytes) in &descriptors {
        match zone::parse(bytes) {
            Ok(parsed) => {
                descriptor(file, &parsed)?;
                volumes_against_faces(&mut archive, &files, &parsed)?;
            }
            Err(error) => println!("{file}: {error}"),
        }
    }
    meshes(&mut archive, &files)?;
    materials(&mut archive, &files)?;
    if let Some(point) = point {
        column(&mut archive, &files, Vec3::from_array(point))?;
    }
    ordinary(&path, loose.as_deref(), &name, point)
}

/// The zone's descriptor beside its archive, in any case.
fn beside(directory: &Path, name: &str) -> std::io::Result<Option<PathBuf>> {
    let wanted = format!("{name}.zon");
    for entry in std::fs::read_dir(directory)? {
        let entry = entry?;
        if entry
            .file_name()
            .to_string_lossy()
            .eq_ignore_ascii_case(&wanted)
        {
            return Ok(Some(entry.path()));
        }
    }
    Ok(None)
}

/// A stored angle as radians.
type Turn = fn(f32) -> f32;

/// How many of the terrain's lava and water faces lie in some liquid volume,
/// under each reading of a volume's angles: the stored number as a step of
/// 512 to a turn, or as radians.
fn volumes_against_faces(
    archive: &mut PfsReader<File>,
    files: &[String],
    zone: &zone::Zone<'_>,
) -> Result<(), Box<dyn Error>> {
    let readings: [(&str, Turn); 3] = [
        ("steps", |angle| {
            angle.trunc() * std::f32::consts::TAU / 512.0
        }),
        ("radians", |angle| angle),
        ("radians, turned back", |angle| -angle),
    ];
    let mut faces = Vec::new();
    for file in files.iter().filter(|file| is(file, "ter")) {
        let bytes = archive.get(file)?.ok_or("missing mesh")?;
        let mesh = mesh::parse(&bytes)?;
        for triangle in &mesh.triangles {
            let Some(material) = mesh.materials.get(triangle.material_index as usize) else {
                continue;
            };
            let mut names =
                String::from_utf8_lossy(mesh.string(material.name_offset)?).to_ascii_lowercase();
            if let Some(shader) = material.shader_offset {
                names += &String::from_utf8_lossy(mesh.string(shader)?).to_ascii_lowercase();
            }
            let corners = triangle
                .vertex_indices
                .map(|index| Vec3::from_array(mesh.vertices[index as usize].position));
            let normal = (corners[1] - corners[0]).cross(corners[2] - corners[0]);
            if (names.contains("maxlava") || names.contains("water"))
                && normal.normalize_or_zero().z.abs() > 0.9
            {
                faces.push((corners[0] + corners[1] + corners[2]) / 3.0 - Vec3::Z);
            }
        }
    }
    println!("Flat lava and water faces of the terrain: {}", faces.len());
    for (reading, turn) in readings {
        let mut inside = vec![false; faces.len()];
        let mut empty = 0;
        for region in &zone.regions {
            let tag = zone.string(region.name_offset)?;
            if !tag.starts_with(b"A") || tag.starts_with(b"ATP") {
                continue;
            }
            let data = region.data.map(f32::from_bits);
            let rotation = Quat::from_euler(
                glam::EulerRot::ZYX,
                turn(data[3]),
                -turn(data[4]),
                turn(data[5]),
            );
            let centre = Vec3::new(data[0], data[1], data[2]);
            let reach = Vec3::new(data[6], data[7], data[8]).abs();
            let mut any = false;
            for (face, inside) in faces.iter().zip(&mut inside) {
                let local = rotation.inverse() * (*face - centre);
                if local.abs().cmple(reach).all() {
                    (*inside, any) = (true, true);
                }
            }
            empty += usize::from(!any);
        }
        let covered = inside.iter().filter(|inside| **inside).count();
        println!("  angles as {reading}: {covered} inside a volume, {empty} volumes hold none");
    }
    Ok(())
}

fn is(file: &str, extension: &str) -> bool {
    file.rsplit_once('.')
        .is_some_and(|(_, found)| found.eq_ignore_ascii_case(extension))
}

fn members(files: &[String]) {
    let mut extensions = Counts::new();
    for file in files {
        let (stem, extension) = file.rsplit_once('.').unwrap_or((file, "none"));
        count(&mut extensions, extension.to_ascii_lowercase());
        if stem.is_empty()
            || !stem
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
        {
            println!("Unusual member name: {file:?}");
        }
    }
    println!("Members by extension: {extensions:?}");
}

fn descriptor(file: &str, zone: &zone::Zone<'_>) -> Result<(), Box<dyn Error>> {
    println!(
        "{file}: version {}, {} models, {} placements, {} regions, {} lights, {} trailing bytes",
        zone.version,
        zone.models.len(),
        zone.placements.len(),
        zone.regions.len(),
        zone.lights.len(),
        zone.trailing_data.len()
    );
    let text = |offset| -> Result<String, zone::ParseError> {
        Ok(String::from_utf8_lossy(zone.string(offset)?).into_owned())
    };
    let mut names = Counts::new();
    for offset in &zone.models {
        match offset {
            Some(offset) => count(&mut names, text(*offset)?.to_ascii_lowercase()),
            None => count(&mut names, "(undefined)"),
        }
    }
    for (name, times) in &names {
        if *times > 1 || !(is(name, "mod") || is(name, "ter")) {
            println!("Model name {name:?} listed {times} times");
        }
    }
    let mut unusual = Counts::new();
    for placement in &zone.placements {
        if placement.scale <= 0.0 || !placement.scale.is_finite() {
            count(&mut unusual, format!("scale {}", placement.scale));
        }
        if !placement.extension_data.is_empty() {
            count(&mut unusual, "extension data");
        }
        if placement
            .model_index
            .is_none_or(|index| index as usize >= zone.models.len())
        {
            count(&mut unusual, "undefined model");
        }
    }
    println!("Unusual placements: {unusual:?}");
    let mut tags = Counts::new();
    for region in &zone.regions {
        let tag = text(region.name_offset)?;
        if tag.starts_with("ATP") {
            println!("Zone line {tag:?}: {:?}", region.data.map(f32::from_bits));
        }
        count(&mut tags, tag.chars().take(3).collect::<String>());
    }
    println!("Region tags: {tags:?}");
    let mut lights = Counts::new();
    for light in &zone.lights {
        let label = text(light.name_offset)?;
        count(&mut lights, label.chars().take(3).collect::<String>());
    }
    println!("Light labels: {lights:?}");
    Ok(())
}

fn meshes(archive: &mut PfsReader<File>, files: &[String]) -> Result<(), Box<dyn Error>> {
    let (mut shapes, mut flags) = (Counts::new(), Counts::new());
    let (mut shaders, mut properties) = (Counts::new(), Counts::new());
    for file in files
        .iter()
        .filter(|file| is(file, "mod") || is(file, "ter"))
    {
        let bytes = archive.get(file)?.ok_or("missing mesh")?;
        let mesh = match mesh::parse(&bytes) {
            Ok(mesh) => mesh,
            Err(error) => {
                println!("{file}: {error}");
                continue;
            }
        };
        let shape = format!(
            "{:?} v{} marker {:?} suffix {} empty {}",
            mesh.kind,
            mesh.version,
            mesh.uv_marker,
            !mesh.trailing_data.is_empty(),
            mesh.vertices.is_empty() || mesh.triangles.is_empty()
        );
        count(&mut shapes, shape);
        if mesh.bone_count.is_some_and(|bones| bones != 0) {
            println!("{file}: {:?} bones", mesh.bone_count);
        }
        for triangle in &mesh.triangles {
            count(&mut flags, format!("{:#x}", triangle.flags));
            if triangle.material_index != u32::MAX
                && triangle.material_index as usize >= mesh.materials.len()
            {
                count(&mut flags, "undefined material");
            }
        }
        for material in &mesh.materials {
            let shader = match material.shader_offset {
                Some(offset) => String::from_utf8_lossy(mesh.string(offset)?).into_owned(),
                None => "(none)".to_owned(),
            };
            count(&mut shaders, shader);
            for property in &material.properties {
                let name = String::from_utf8_lossy(mesh.string(property.name_offset)?).into_owned();
                count(&mut properties, name);
            }
        }
    }
    println!("Meshes: {shapes:?}");
    println!("Face flags: {flags:?}");
    println!("Shaders by material: {shaders:?}");
    println!("Material properties: {properties:?}");
    Ok(())
}

/// Every terrain face the vertical line through a world point meets, with its
/// flags and material, those the zone's solids leave out included.
fn column(
    archive: &mut PfsReader<File>,
    files: &[String],
    point: Vec3,
) -> Result<(), Box<dyn Error>> {
    let at = eq_client_axes::from_world(point);
    let mut met = Vec::new();
    for file in files.iter().filter(|file| is(file, "ter")) {
        let bytes = archive.get(file)?.ok_or("missing mesh")?;
        let mesh = mesh::parse(&bytes)?;
        for triangle in &mesh.triangles {
            let corners = triangle.vertex_indices.map(|index| {
                eq_client_axes::from_wld(Vec3::from_array(mesh.vertices[index as usize].position))
            });
            let Some((height, up)) = height(corners, at) else {
                continue;
            };
            let material = match mesh.materials.get(triangle.material_index as usize) {
                Some(material) => {
                    String::from_utf8_lossy(mesh.string(material.name_offset)?).into_owned()
                }
                None => "(none)".to_owned(),
            };
            met.push((height, up, triangle.flags, material));
        }
    }
    met.sort_by(|a, b| a.0.total_cmp(&b.0));
    println!("Terrain faces in the column of {point}: height, upward share, flags, material:");
    for (height, up, flags, material) in met {
        println!("  {height:.3} {up:.2} {flags:#x} {material:?}");
    }
    Ok(())
}

/// The first material of each shader, with every property it carries.
fn materials(archive: &mut PfsReader<File>, files: &[String]) -> Result<(), Box<dyn Error>> {
    let mut seen = std::collections::BTreeSet::new();
    for file in files
        .iter()
        .filter(|file| is(file, "ter") || is(file, "mod"))
    {
        let bytes = archive.get(file)?.ok_or("missing mesh")?;
        let mesh = mesh::parse(&bytes)?;
        let text = |offset| -> Result<String, mesh::ParseError> {
            Ok(String::from_utf8_lossy(mesh.string(offset)?).into_owned())
        };
        for material in &mesh.materials {
            let shader = match material.shader_offset {
                Some(offset) => text(offset)?,
                None => "(none)".to_owned(),
            };
            if !seen.insert((is(file, "ter"), shader.clone())) {
                continue;
            }
            let mut properties = Vec::new();
            for property in &material.properties {
                let value = match property.kind {
                    0 => f32::from_bits(property.value).to_string(),
                    2 => text(property.value)?,
                    kind => format!("kind {kind} {:#x}", property.value),
                };
                properties.push(format!("{}={value}", text(property.name_offset)?));
            }
            println!(
                "Material {:?} of {file}, {shader}: {}",
                text(material.name_offset)?,
                properties.join(", ")
            );
        }
    }
    Ok(())
}

/// What the scene draws, by area: each texture's share, size, mean color and
/// mean opacity, or none at all.
fn drawn(zone: &ZoneAsset) {
    let models = zone.models.iter().flat_map(|model| &model.primitives);
    for (what, primitives) in [
        ("Terrain", zone.primitives.iter().collect::<Vec<_>>()),
        ("Models", models.collect()),
    ] {
        let mut areas: BTreeMap<Option<usize>, f64> = BTreeMap::new();
        for primitive in &primitives {
            let area: f64 = primitive
                .positions
                .as_chunks::<3>()
                .0
                .iter()
                .map(|corner| {
                    let [a, b, c] = [corner[0], corner[1], corner[2]].map(Vec3::from_array);
                    f64::from((b - a).cross(c - a).length()) / 2.0
                })
                .sum();
            *areas.entry(primitive.texture).or_default() += area;
        }
        let total: f64 = areas.values().sum();
        let mut areas: Vec<_> = areas.into_iter().collect();
        areas.sort_by(|a, b| b.1.total_cmp(&a.1));
        for (texture, area) in areas {
            let share = 100.0 * area / total;
            let Some(texture) = texture.and_then(|index| zone.textures.get(index)) else {
                println!("{what} drawn with no texture: {share:.1}%");
                continue;
            };
            let mut sums = [0_u64; 4];
            for pixel in texture.rgba8.as_chunks::<4>().0 {
                for (sum, value) in sums.iter_mut().zip(pixel) {
                    *sum += u64::from(*value);
                }
            }
            let pixels = u64::from(texture.width) * u64::from(texture.height);
            println!(
                "{what} drawn with {}: {share:.1}%, {}x{}, mean {:?}",
                texture.name,
                texture.width,
                texture.height,
                sums.map(|sum| sum / pixels.max(1))
            );
        }
    }
    for light in zone.point_lights.iter().step_by(10) {
        println!("Light: {light:?}");
    }
}

fn ordinary(
    path: &Path,
    loose: Option<&Path>,
    name: &str,
    point: Option<[f32; 3]>,
) -> Result<(), Box<dyn Error>> {
    let alone = std::env::temp_dir().join(format!("inspect-eqg-{}", std::process::id()));
    std::fs::create_dir(&alone)?;
    let copied = std::fs::copy(path, alone.join(format!("{name}.eqg"))).and_then(|_| {
        loose.map_or(Ok(0), |loose| {
            std::fs::copy(loose, alone.join(format!("{name}.zon")))
        })
    });
    let read = copied.map(|_| {
        (
            eq_client_assets::load_zone_collision(&alone, name),
            eq_client_assets::load_zone(&alone, name),
        )
    });
    std::fs::remove_dir_all(&alone)?;
    let (solids, scene) = read?;
    match &scene {
        Ok(zone) => {
            println!(
                "Ordinary scene: {} textures, {} models, {} objects, {} lights",
                zone.textures.len(),
                zone.models.len(),
                zone.objects.len(),
                zone.point_lights.len()
            );
            drawn(zone);
        }
        Err(error) => println!("Ordinary scene refused: {error}"),
    }
    match solids {
        Ok(zone) => {
            println!(
                "Ordinary solids: {} terrain faces, {} zone lines, {} liquids",
                zone.collision.len(),
                zone.regions.boundary_region_count(),
                zone.regions.liquid_region_count()
            );
            if let Some(point) = point {
                let point = eq_client_axes::from_world(Vec3::from_array(point));
                at(&zone, point);
                lava(&zone, point);
            }
        }
        Err(error) => println!("Ordinary solids refused: {error}"),
    }
    Ok(())
}

fn at(zone: &ZoneAsset, point: Vec3) {
    println!(
        "At the point: kind {:?}, liquid {:?}, zone line {:?}",
        zone.regions.kind_at(point.to_array()),
        zone.regions.liquid_at(point.to_array()),
        zone.regions.zone_line_at(point.to_array())
    );
    let mut heights: Vec<(f32, f32)> = zone
        .collision
        .iter()
        .filter_map(|face| height(face.map(Vec3::from_array), point))
        .collect();
    for object in &zone.objects {
        let pose = Mat4::from_scale_rotation_translation(
            Vec3::from_array(object.scale),
            Quat::from_array(object.rotation),
            Vec3::from_array(object.translation),
        );
        let faces = &zone.models[object.model].collision;
        heights.extend(faces.iter().filter_map(|face| {
            height(
                face.map(|corner| pose.transform_point3(Vec3::from_array(corner))),
                point,
            )
        }));
    }
    heights.sort_by(|a, b| a.0.total_cmp(&b.0));
    println!(
        "Asked height {:.3}; faces through that column, height and upward share:",
        point.y
    );
    for (height, up) in heights {
        println!("  {height:.3} {up:.2}");
    }
}

/// The nearest spots with lava at least four units deep over a floor and
/// nothing solid just above, so a character can drop in.
fn lava(zone: &ZoneAsset, near: Vec3) {
    // The middles of a grid of columns over the largest zone's reach.
    let middles: Vec<f32> = (0..1000_u16)
        .map(|step| f32::from(step) * 20.0 - 9_990.0)
        .collect();
    let within = |a: f32, b: f32, c: f32| {
        let start = middles.partition_point(|middle| *middle < a.min(b).min(c));
        start..middles.partition_point(|middle| *middle <= a.max(b).max(c))
    };
    let mut columns: BTreeMap<(usize, usize), Vec<(f32, f32)>> = BTreeMap::new();
    for face in &zone.collision {
        let [a, b, c] = face.map(Vec3::from_array);
        for x in within(a.x, b.x, c.x) {
            for z in within(a.z, b.z, c.z) {
                if let Some(met) = height([a, b, c], Vec3::new(middles[x], 0.0, middles[z])) {
                    columns.entry((x, z)).or_default().push(met);
                }
            }
        }
    }
    let filled = |x: f32, height: f32, z: f32| {
        zone.regions.liquid_at([x, height, z]) == Some(eq_client_assets::regions::Liquid::Lava)
    };
    let mut spots = Vec::new();
    for ((x, z), mut met) in columns {
        let (x, z) = (middles[x], middles[z]);
        met.sort_by(|a, b| a.0.total_cmp(&b.0));
        for (index, &(floor, up)) in met.iter().enumerate() {
            let mut surface = floor + 0.5;
            while filled(x, surface, z) && surface < floor + 200.0 {
                surface += 0.5;
            }
            let above = met.get(index + 1).map_or(f32::INFINITY, |next| next.0);
            if up.abs() > 0.5 && surface > floor + 4.0 && above > surface + 15.0 {
                spots.push((Vec3::new(x, floor, z), surface));
            }
        }
    }
    println!("Open floors under lava: {}; the nearest:", spots.len());
    spots.sort_by(|a, b| {
        a.0.distance_squared(near)
            .total_cmp(&b.0.distance_squared(near))
    });
    for (floor, surface) in spots.iter().take(12) {
        let world = eq_client_axes::to_world(*floor);
        println!(
            "  {:.1} {:.1}: floor {:.2}, lava to {surface:.2}",
            world.x, world.y, world.z
        );
    }
}

/// The height at which the vertical line through a point meets a face, and
/// how far the face looks up.
fn height([a, b, c]: [Vec3; 3], point: Vec3) -> Option<(f32, f32)> {
    let normal = (b - a).cross(c - a).try_normalize()?;
    if normal.y.abs() < 1e-4 {
        return None;
    }
    let height = a.y - (normal.x * (point.x - a.x) + normal.z * (point.z - a.z)) / normal.y;
    let on = Vec3::new(point.x, height, point.z);
    [(a, b), (b, c), (c, a)]
        .into_iter()
        .all(|(from, to)| (to - from).cross(on - from).dot(normal) >= -1e-3)
        .then_some((height, normal.y))
}
