//! Report what a zone's EQG archive holds and whether the ordinary zone
//! reader takes it, without connecting to a game server.
//!
//! `inspect_eqg_zone <install directory> <zone> [x y z]` reads the EQG even
//! where a classic archive is installed beside it: the archive is copied
//! alone into a temporary directory for the ordinary read. With a point, in
//! world coordinates, it also reports the region there and the floors under
//! and over it.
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
    let mut archive = PfsReader::open(File::open(&path)?)?;
    let files = archive.filenames()?;
    members(&files);
    for file in files.iter().filter(|file| is(file, "zon")) {
        let bytes = archive.get(file)?.ok_or("missing descriptor")?;
        match zone::parse(&bytes) {
            Ok(parsed) => descriptor(file, &parsed)?,
            Err(error) => println!("{file}: {error}"),
        }
    }
    meshes(&mut archive, &files)?;
    ordinary(&path, &name, point)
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

fn ordinary(path: &Path, name: &str, point: Option<[f32; 3]>) -> Result<(), Box<dyn Error>> {
    let alone = std::env::temp_dir().join(format!("inspect-eqg-{}", std::process::id()));
    std::fs::create_dir(&alone)?;
    let copied = std::fs::copy(path, alone.join(format!("{name}.eqg")));
    let read = copied.map(|_| {
        (
            eq_client_assets::load_zone_collision(&alone, name),
            eq_client_assets::load_zone(&alone, name),
        )
    });
    std::fs::remove_dir_all(&alone)?;
    let (solids, scene) = read?;
    match &scene {
        Ok(zone) => println!(
            "Ordinary scene: {} textures, {} models, {} objects, {} lights",
            zone.textures.len(),
            zone.models.len(),
            zone.objects.len(),
            zone.point_lights.len()
        ),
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
                at(&zone, eq_client_axes::from_world(Vec3::from_array(point)));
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
