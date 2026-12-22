//! Inspect local zone tags without connecting to a game server. Without a zone
//! it lists the zone lines that lead nowhere in every classic zone of the
//! install, and the zones whose regions it refuses.
use libeq::{
    pfs::PfsReader,
    wld::parser::{WldDoc, WorldTree, Zone},
};
use std::{
    fs::File,
    path::{Path, PathBuf},
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let directory = PathBuf::from(args.next().ok_or("supply an EQ install directory")?);
    let Some(zone) = args.next() else {
        return list_dead_lines(&directory);
    };
    if !zone.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return Err("invalid zone short name".into());
    }
    let mut archive = PfsReader::open(File::open(directory.join(format!("{zone}.s3d")))?)?;
    let bytes = archive
        .get(&format!("{zone}.wld"))?
        .ok_or("missing zone world")?;
    let doc = WldDoc::parse(&bytes).map_err(|_| "invalid zone world")?;
    let regions = eq_client_assets::regions::ZoneRegions::from_doc(&doc)?;
    println!("Boundary regions: {}", regions.boundary_region_count());
    let query = args
        .map(|value| value.parse::<f32>())
        .collect::<Result<Vec<_>, _>>()?;
    if !query.is_empty() {
        let position: [f32; 3] = query
            .try_into()
            .map_err(|_| "supply exactly three world coordinates: x, y, z")?;
        let position = eq_client_axes::from_world(glam::Vec3::from_array(position));
        println!(
            "Boundary query: {:?}",
            regions.zone_line_at(position.to_array())
        );
    }
    for tree in doc.fragment_iter::<WorldTree>() {
        println!("BSP nodes: {}", tree.world_nodes.len());
    }
    for region in doc.fragment_iter::<Zone>() {
        println!(
            "{}: {} regions, tag {:?}",
            doc.get_string(region.name_reference).unwrap_or("unnamed"),
            region.regions.len(),
            region.user_data
        );
    }
    Ok(())
}

/// Names each classic zone with a zone line that leads nowhere, or with
/// regions it refuses.
fn list_dead_lines(directory: &Path) -> Result<(), Box<dyn std::error::Error>> {
    let mut zones: Vec<_> = std::fs::read_dir(directory)?
        .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
        .filter_map(|name| Some(name.to_lowercase().strip_suffix(".s3d")?.to_owned()))
        .collect();
    zones.sort();
    let mut read = 0;
    for zone in zones {
        // Most archives are models and textures, without a world of their name.
        let world = File::open(directory.join(format!("{zone}.s3d")))
            .ok()
            .and_then(|file| PfsReader::open(file).ok())
            .and_then(|mut archive| archive.get(&format!("{zone}.wld")).ok()?);
        let Some(world) = world else { continue };
        let regions = WldDoc::parse(&world)
            .map_err(|_| "invalid zone world".to_owned())
            .and_then(|doc| {
                eq_client_assets::regions::ZoneRegions::from_doc(&doc)
                    .map_err(|error| error.to_string())
            });
        match regions {
            Ok(regions) => {
                read += 1;
                for tag in regions.dead_zone_lines() {
                    println!("{zone}: {tag}");
                }
            }
            Err(error) => println!("{zone}: refused, {error}"),
        }
    }
    println!("{read} zones read");
    Ok(())
}
