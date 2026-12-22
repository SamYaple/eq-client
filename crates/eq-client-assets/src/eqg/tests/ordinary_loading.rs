//! Ordinary Bazaar source, mandatory geometry, and image-free solids.
use super::*;
use crate::{Archive, ZoneLayout};

fn ordinary_descriptor() -> Vec<u8> {
    let (table, at) = strings(&[
        "root.ter",
        "bench.mod",
        "root_instance",
        "bench_instance",
        "ATP_01_synthetic",
    ]);
    let mut bytes = b"EQGZ".to_vec();
    words(
        &mut bytes,
        &[1, u32::try_from(table.len()).unwrap(), 2, 2, 1, 0],
    );
    bytes.extend(table);
    words(&mut bytes, &at[..2]);
    // The root descriptor record is not an actor placement; preserve raw root.
    words(&mut bytes, &[0, at[2]]);
    floats(&mut bytes, &[90., 100., 110., 0.3, 0.5, 0.7, 1.]);
    words(&mut bytes, &[1, at[3]]);
    floats(&mut bytes, &[7., 11., 13., 0.3, -0.5, 1.1, 2.]);
    words(&mut bytes, &[at[4]]);
    floats(&mut bytes, &[10., 20., 30., 0., 0., 0., 2., 4., 8.]);
    bytes
}

fn ordinary_install(image: &[u8], include_model: bool) -> tempfile_dir::Dir {
    let descriptor = ordinary_descriptor();
    let terrain = mesh(*b"EQGT");
    let model = mesh(*b"EQGM");
    let mut files = vec![
        ("bazaar.zon", descriptor.as_slice()),
        ("root.ter", terrain.as_slice()),
        ("wall.dds", image),
    ];
    if include_model {
        files.push(("bench.mod", model.as_slice()));
    }
    let dir = install(&files);
    std::fs::rename(
        dir.path().join("example.eqg"),
        dir.path().join("bazaar.eqg"),
    )
    .unwrap();
    dir
}

fn classic_archive(directory: &Path, name: &str) {
    use crate::test_world::{Coordinates, OLD_FORMAT, WorldFile, material, palette, triangle};
    let mut world = WorldFile::new(OLD_FORMAT);
    let m = world.name("M_MDF");
    let p = world.name("P_MP");
    let t = world.name("T_DMSPRITEDEF");
    let material = world.fragment(0x30, material(m, 0x8000_0001));
    let palette = world.fragment(0x31, palette(p, material));
    let coordinates = Coordinates::Old([(0, 0), (256, 0), (0, 256)]);
    world.fragment(0x36, triangle(t, palette, &coordinates, 1));
    crate::test_world::write_archive(
        directory,
        &format!("{name}.s3d"),
        &[(&format!("{name}.wld"), world.bytes())],
    );
}

type ModelSolids = Vec<(String, Vec<[[f32; 3]; 3]>)>;
type Poses = Vec<(usize, [f32; 3], [f32; 4], [f32; 3])>;

fn model_solids(zone: &ZoneAsset) -> ModelSolids {
    zone.models
        .iter()
        .map(|model| (model.name.clone(), model.collision.clone()))
        .collect()
}

fn poses(zone: &ZoneAsset) -> Poses {
    zone.objects
        .iter()
        .map(|object| {
            (
                object.model,
                object.translation,
                object.rotation,
                object.scale,
            )
        })
        .collect()
}

#[test]
fn ordinary_bazaar_scene_solids_and_regions_select_one_complete_eqgz1() {
    use crate::regions::ZoneLine;
    let dir = ordinary_install(&texture(), true);
    let whole = crate::load_zone(dir.path(), "bazaar").unwrap();
    let solids = crate::load_zone_collision(dir.path(), "bazaar").unwrap();
    let regions = crate::load_zone_regions(dir.path(), "bazaar", ZoneLayout::Classic).unwrap();
    assert_eq!(whole.collision.len(), 2);
    assert_eq!(solids.collision, whole.collision);
    assert_eq!(model_solids(&solids), model_solids(&whole));
    assert_eq!(poses(&solids), poses(&whole));
    assert_eq!(whole.objects.len(), 1);
    assert!(solids.primitives.is_empty() && solids.textures.is_empty());
    assert!(solids.point_lights.is_empty() && solids.day_light.is_none());
    assert!(
        solids
            .models
            .iter()
            .all(|model| model.primitives.is_empty())
    );
    let point = render([10., 20., 30.]);
    for regions in [&whole.regions, &solids.regions, &regions] {
        assert_eq!(regions.zone_line_at(point), Some(ZoneLine::Reference(10)));
    }
    // The actual rendered collision assembly / native equation is a separate
    // renderer control using object_transform, not an invented loader transform.
}

#[test]
fn ordinary_bazaar_collision_and_regions_never_decode_diffuse_images() {
    let dir = ordinary_install(b"present but not a supported image", true);
    assert!(matches!(
        crate::load_zone(dir.path(), "bazaar"),
        Err(LoadError::DecodeTexture { .. })
    ));
    let solids = crate::load_zone_collision(dir.path(), "bazaar").unwrap();
    assert_eq!(solids.collision.len(), 2);
    assert_eq!(solids.objects.len(), 1);
    assert!(solids.primitives.is_empty() && solids.textures.is_empty());
    assert!(
        solids
            .models
            .iter()
            .all(|model| model.primitives.is_empty())
    );
    assert_eq!(
        crate::load_zone_regions(dir.path(), "bazaar", ZoneLayout::Classic)
            .unwrap()
            .boundary_region_count(),
        1
    );
}

#[test]
fn ordinary_bazaar_missing_model_never_returns_a_partial_world() {
    let dir = ordinary_install(&texture(), false);
    for result in [
        crate::load_zone(dir.path(), "bazaar"),
        crate::load_zone_collision(dir.path(), "bazaar"),
    ] {
        assert!(matches!(result, Err(LoadError::Unreadable { .. })));
    }
    assert!(matches!(
        crate::load_zone_regions(dir.path(), "bazaar", ZoneLayout::Classic),
        Err(LoadError::Unreadable { .. })
    ));
    // The old explicit-reader missing-model behavior is a separate historical
    // compatibility control. Do not assert it was a complete ordinary fixture.
}

#[test]
fn a_zone_with_both_archives_loads_its_classic_world_and_its_eqg_once_alone() {
    let dir = ordinary_install(&texture(), true);
    classic_archive(dir.path(), "bazaar");
    let classic = crate::load_zone(dir.path(), "bazaar").unwrap();
    assert_eq!(classic.collision.len(), 1);
    assert!(classic.objects.is_empty());
    assert_eq!(classic.regions.boundary_region_count(), 0);
    assert_eq!(
        crate::load_zone_collision(dir.path(), "bazaar")
            .unwrap()
            .collision,
        classic.collision
    );
    assert_eq!(
        crate::load_zone_regions(dir.path(), "bazaar", ZoneLayout::Classic)
            .unwrap()
            .boundary_region_count(),
        0
    );
    std::fs::remove_file(dir.path().join("bazaar.s3d")).unwrap();
    let zone = crate::load_zone(dir.path(), "bazaar").unwrap();
    assert_eq!(zone.collision.len(), 2);
    assert_eq!(zone.objects.len(), 1);
    assert_eq!(zone.regions.boundary_region_count(), 1);
    assert_eq!(
        crate::load_zone_collision(dir.path(), "bazaar")
            .unwrap()
            .collision,
        zone.collision
    );
    assert_eq!(
        crate::load_zone_regions(dir.path(), "bazaar", ZoneLayout::Classic)
            .unwrap()
            .boundary_region_count(),
        1
    );
}

#[test]
fn the_revamped_layout_reads_every_view_from_the_eqg_beside_a_classic_archive() {
    let dir = ordinary_install(&texture(), true);
    classic_archive(dir.path(), "bazaar");
    let views = |layout| {
        let scene = crate::load_zone_with_graphics(dir.path(), "bazaar", layout, &[]).unwrap();
        let regions = crate::load_zone_regions(dir.path(), "bazaar", layout).unwrap();
        (
            scene.collision.len(),
            scene.objects.len(),
            scene.regions.boundary_region_count(),
            regions.boundary_region_count(),
        )
    };
    assert_eq!(views(ZoneLayout::Classic), (1, 0, 0, 0));
    assert_eq!(views(ZoneLayout::Revamped), (2, 1, 1, 1));
    // The two archives need separate walking maps under either layout.
    for layout in [ZoneLayout::Classic, ZoneLayout::Revamped] {
        let source = crate::zone_source(dir.path(), "bazaar", layout).unwrap();
        assert!(source.requires_geometry_key());
        assert_eq!(source.is_eqg(), layout == ZoneLayout::Revamped);
    }
    // An EQG with no descriptor in or beside it has no world to offer.
    overwrite_bazaar(dir.path(), &[("root.ter", &mesh(*b"EQGT"))]);
    assert_eq!(views(ZoneLayout::Revamped), (1, 0, 0, 0));
    // A broken EQG is reported, never quietly swapped for the classic zone.
    std::fs::write(dir.path().join("bazaar.eqg"), b"not a PFS archive").unwrap();
    let revamped = ZoneLayout::Revamped;
    assert!(crate::load_zone_with_graphics(dir.path(), "bazaar", revamped, &[]).is_err());
    assert_eq!(views(ZoneLayout::Classic), (1, 0, 0, 0));
}

/// `mesh` as version 3 stores it: a color and a second texture coordinate in
/// every vertex.
fn wide(mesh: &[u8]) -> Vec<u8> {
    let word = |at: usize| u32::from_le_bytes(mesh[at..at + 4].try_into().unwrap()) as usize;
    let header = if mesh.starts_with(b"EQGM") { 28 } else { 24 };
    // Two materials, the first with one property, then four vertices.
    let vertices = header + word(8) + 28 + 16;
    let mut wide = mesh[..vertices].to_vec();
    wide[4] = 3;
    for vertex in mesh[vertices..vertices + 4 * 32].chunks(32) {
        wide.extend(&vertex[..24]);
        words(&mut wide, &[0xff80_8080]);
        wide.extend(&vertex[24..]);
        floats(&mut wide, &[0.0, 0.0]);
    }
    wide.extend(&mesh[vertices + 4 * 32..]);
    wide
}

#[test]
fn a_zone_described_beside_its_archive_loads_whole_with_the_option_on() {
    let dir = ordinary_install(&texture(), true);
    let inside = crate::load_zone(dir.path(), "bazaar").unwrap();
    classic_archive(dir.path(), "bazaar");
    overwrite_bazaar(
        dir.path(),
        &[
            ("root.ter", &wide(&mesh(*b"EQGT"))),
            ("bench.mod", &wide(&mesh(*b"EQGM"))),
            ("wall.dds", &texture()),
            ("water.fx", b"a shader, never asked for"),
        ],
    );
    // Version 2 adds each placement's count of vertex colors, and the colors.
    let one = ordinary_descriptor();
    let strings = u32::from_le_bytes(one[8..12].try_into().unwrap()) as usize;
    let placements = 28 + strings + 2 * 4;
    let mut two = one[..placements].to_vec();
    two[4] = 2;
    for placement in one[placements..placements + 2 * 36].chunks(36) {
        two.extend(placement);
        words(&mut two, &[2, 0xff11_2233, 0xff44_5566]);
    }
    two.extend(&one[placements + 2 * 36..]);
    std::fs::write(dir.path().join("Bazaar.zon"), two).unwrap();
    let revamped = ZoneLayout::Revamped;
    let beside = crate::load_zone_with_graphics(dir.path(), "bazaar", revamped, &[]).unwrap();
    assert_eq!(beside.collision, inside.collision);
    assert_eq!(model_solids(&beside), model_solids(&inside));
    assert_eq!(poses(&beside), poses(&inside));
    let regions = crate::load_zone_regions(dir.path(), "bazaar", revamped).unwrap();
    assert_eq!(regions.boundary_region_count(), 1);
    let classic = crate::load_zone(dir.path(), "bazaar").unwrap();
    assert!(classic.objects.is_empty());
}

#[test]
fn a_malformed_eqg_is_an_error_when_chosen_and_ignored_beside_a_classic_archive() {
    let dir = ordinary_install(&texture(), true);
    std::fs::write(dir.path().join("bazaar.eqg"), b"not a PFS archive").unwrap();
    assert!(crate::load_zone(dir.path(), "bazaar").is_err());
    assert!(crate::load_zone_collision(dir.path(), "bazaar").is_err());
    assert!(crate::load_zone_regions(dir.path(), "bazaar", ZoneLayout::Classic).is_err());
    // Safe ordinary policy, not an assertion of native aggregate fallback.
    classic_archive(dir.path(), "bazaar");
    assert_eq!(
        crate::load_zone(dir.path(), "bazaar")
            .unwrap()
            .collision
            .len(),
        1
    );
}

#[test]
fn an_eqg_beside_a_classic_archive_changes_nothing_and_alone_is_the_zone() {
    let dir = ordinary_install(&texture(), true);
    classic_archive(dir.path(), "ecommons");
    let before = crate::load_zone(dir.path(), "ecommons").unwrap();
    std::fs::copy(
        dir.path().join("bazaar.eqg"),
        dir.path().join("ecommons.eqg"),
    )
    .unwrap();
    let after = crate::load_zone(dir.path(), "ecommons").unwrap();
    assert_eq!(after.collision, before.collision);
    assert_eq!(model_solids(&after), model_solids(&before));
    assert_eq!(poses(&after), poses(&before));
    std::fs::write(dir.path().join("ecommons.eqg"), b"not a PFS archive").unwrap();
    assert_eq!(
        crate::load_zone_collision(dir.path(), "ecommons")
            .unwrap()
            .collision,
        before.collision
    );
    let descriptor = ordinary_descriptor();
    let root = mesh(*b"EQGT");
    let model = mesh(*b"EQGM");
    let image = texture();
    let mut writer = PfsWriter::create(Cursor::new(Vec::new())).unwrap();
    for (name, bytes) in [
        ("ecommons.zon", descriptor.as_slice()),
        ("root.ter", root.as_slice()),
        ("bench.mod", model.as_slice()),
        ("wall.dds", image.as_slice()),
    ] {
        writer.insert(name, bytes).unwrap();
    }
    std::fs::write(
        dir.path().join("ecommons.eqg"),
        writer.finish().unwrap().into_inner(),
    )
    .unwrap();
    assert_eq!(
        crate::load_zone(dir.path(), "ecommons").unwrap().collision,
        before.collision
    );
    // The rule names no zone: with the classic archive gone, the complete
    // EQG of any zone is that zone.
    std::fs::remove_file(dir.path().join("ecommons.s3d")).unwrap();
    let alone = crate::load_zone(dir.path(), "ecommons").unwrap();
    assert_eq!(alone.collision.len(), 2);
    assert_eq!(alone.objects.len(), 1);
}

fn overwrite_bazaar(directory: &Path, files: &[(&str, &[u8])]) {
    let mut writer = PfsWriter::create(Cursor::new(Vec::new())).unwrap();
    for (name, bytes) in files {
        writer.insert(*name, *bytes).unwrap();
    }
    std::fs::write(
        directory.join("bazaar.eqg"),
        writer.finish().unwrap().into_inner(),
    )
    .unwrap();
}

#[test]
fn ordinary_bazaar_actor_catalog_never_invents_a_static_placement() {
    let dir = ordinary_install(&texture(), true);
    let descriptor = ordinary_descriptor();
    let terrain = mesh(*b"EQGT");
    let model = mesh(*b"EQGM");
    let png = texture();
    overwrite_bazaar(
        dir.path(),
        &[
            ("bazaar.zon", &descriptor),
            ("root.ter", &terrain),
            ("bench.mod", &model),
            ("onlydoor.mod", &model),
            ("wall.dds", &png),
            ("di _cave ceiling-c copy.dds", b"never asked for"),
        ],
    );
    for zone in [
        crate::load_zone(dir.path(), "bazaar").unwrap(),
        crate::load_zone_collision(dir.path(), "bazaar").unwrap(),
    ] {
        assert_eq!(zone.models.len(), 2);
        let door = zone
            .models
            .iter()
            .position(|model| model.name == "ONLYDOOR")
            .unwrap();
        assert_eq!(zone.objects.len(), 1);
        assert!(zone.objects.iter().all(|object| object.model != door));
        assert_eq!(zone.collision.len(), 2);
        assert_eq!(zone.objects_unplaced, 0);
    }
}

fn incompatible_model(model: &mut Vec<u8>, reason: &str) {
    match reason {
        "skeletal" => model[24..28].copy_from_slice(&1_u32.to_le_bytes()),
        "version" => model[4..8].copy_from_slice(&3_u32.to_le_bytes()),
        "flags" => {
            let at = model.len() - 4;
            model[at..].copy_from_slice(&4_u32.to_le_bytes());
        }
        "suffix" => model.push(1),
        "nonfinite" | "overflow-face" => {
            let value = if reason == "nonfinite" {
                f32::NAN
            } else {
                f32::MAX
            };
            let strings =
                usize::try_from(u32::from_le_bytes(model[8..12].try_into().unwrap())).unwrap();
            let at = 28 + strings + 28 + 16;
            model[at..at + 4].copy_from_slice(&value.to_le_bytes());
        }
        _ => {}
    }
}

fn incompatible_descriptor(descriptor: &mut Vec<u8>, reason: &str) {
    let strings =
        usize::try_from(u32::from_le_bytes(descriptor[8..12].try_into().unwrap())).unwrap();
    let instance = 28 + strings + 8 + 36;
    match reason {
        "null-placement" => {
            descriptor[instance..instance + 4].copy_from_slice(&u32::MAX.to_le_bytes());
        }
        "overflow-origin" => {
            descriptor[instance + 8..instance + 12].copy_from_slice(&f32::MAX.to_le_bytes());
        }
        "zero-scale" | "overflow-scale" => {
            let scale = if reason == "zero-scale" {
                0.0_f32
            } else {
                f32::MAX
            };
            descriptor[instance + 32..instance + 36].copy_from_slice(&scale.to_le_bytes());
        }
        "region" => {
            let at = descriptor
                .windows(6)
                .position(|bytes| bytes == b"ATP_01")
                .unwrap();
            descriptor[at + 4] = b'-';
        }
        "descriptor-suffix" => descriptor.push(1),
        "descriptor-version" => descriptor[4..8].copy_from_slice(&2_u32.to_le_bytes()),
        _ => {}
    }
}

#[test]
fn ordinary_bazaar_refuses_unread_geometry_in_every_consumer() {
    for reason in [
        "skeletal",
        "version",
        "flags",
        "suffix",
        "nonfinite",
        "overflow-face",
        "actor-list",
        "null-placement",
        "zero-scale",
        "overflow-scale",
        "overflow-origin",
        "region",
        "descriptor-suffix",
        "descriptor-version",
        "actor-alias",
        "malformed-extra",
    ] {
        let dir = ordinary_install(&texture(), true);
        let mut descriptor = ordinary_descriptor();
        let terrain = mesh(*b"EQGT");
        let mut model = mesh(*b"EQGM");
        incompatible_model(&mut model, reason);
        incompatible_descriptor(&mut descriptor, reason);
        let png = texture();
        let mut files = vec![
            ("bazaar.zon", descriptor.as_slice()),
            ("root.ter", terrain.as_slice()),
            ("bench.mod", model.as_slice()),
            ("wall.dds", png.as_slice()),
        ];
        match reason {
            "actor-list" => files.push(("bench.lod", b"EQLOD\n")),
            "actor-alias" => files.push(("bench_ACTORDEF.mod", model.as_slice())),
            "malformed-extra" => files.push(("onlydoor.mod", b"not a mesh")),
            _ => {}
        }
        overwrite_bazaar(dir.path(), &files);
        assert!(
            matches!(
                crate::load_zone(dir.path(), "bazaar"),
                Err(LoadError::Unreadable { .. })
            ),
            "{reason}"
        );
        assert!(
            matches!(
                crate::load_zone_collision(dir.path(), "bazaar"),
                Err(LoadError::Unreadable { .. })
            ),
            "{reason}"
        );
        assert!(
            matches!(
                crate::load_zone_regions(dir.path(), "bazaar", ZoneLayout::Classic),
                Err(LoadError::Unreadable { .. })
            ),
            "{reason}"
        );
    }
}

#[test]
#[ignore = "requires EQ_PROBE_INSTALL with genuine EQGZ1 Bazaar assets"]
fn installed_bazaar_ordinary_consumers_share_complete_static_geometry_and_routes() {
    use crate::regions::ZoneLine;
    let directory = std::path::PathBuf::from(std::env::var_os("EQ_PROBE_INSTALL").unwrap());
    let whole = crate::load_zone(&directory, "bazaar").unwrap();
    let solids = crate::load_zone_collision(&directory, "bazaar").unwrap();
    let boundaries = crate::load_zone_regions(&directory, "bazaar", ZoneLayout::Classic).unwrap();
    let explicit = load_eqg_zone(&directory, "bazaar").unwrap();
    assert_eq!(whole.models.len(), 46);
    assert_eq!(whole.objects.len(), 839);
    assert_eq!(whole.objects_unplaced, 0);
    assert_eq!(whole.point_lights.len(), 237);
    assert_eq!(whole.regions.boundary_region_count(), 4);
    assert_eq!(whole.collision, explicit.collision);
    assert_eq!(solids.collision, whole.collision);
    assert_eq!(model_solids(&solids), model_solids(&whole));
    assert_eq!(poses(&solids), poses(&whole));
    assert!(solids.primitives.is_empty() && solids.textures.is_empty());
    assert!(solids.point_lights.is_empty() && solids.day_light.is_none());
    assert!(
        solids
            .models
            .iter()
            .all(|model| model.primitives.is_empty())
    );
    for name in [
        "BAZAARDOOR",
        "POK_DOOR",
        "PORCH",
        "PORCH_LONG",
        "PORCH_SHORT",
        "PORTAL_DISC",
    ] {
        let index = whole
            .models
            .iter()
            .position(|model| model.name == name)
            .unwrap();
        assert!(whole.objects.iter().all(|object| object.model != index));
    }
    let mut archive = Archive::open(&directory.join("bazaar.eqg")).unwrap();
    let bytes = archive.get("bazaar.zon").unwrap().unwrap();
    let descriptor = zone::parse(&bytes).unwrap();
    for region in &descriptor.regions {
        let [x, y, z, ..] = region.data.map(f32::from_bits);
        let point = render([x, y, z]);
        let expected = whole.regions.zone_line_at(point);
        assert!(matches!(expected, Some(ZoneLine::Reference(_))));
        assert_eq!(solids.regions.zone_line_at(point), expected);
        assert_eq!(boundaries.zone_line_at(point), expected);
    }
}

#[test]
fn zone_pack_changes_only_requested_eqg_images_and_leaves_solids_on_stock_files() {
    let dir = ordinary_install(b"broken image", true);
    let pack = dir.path().join("graphics/packs/one/bazaar.eqg");
    std::fs::create_dir_all(&pack).unwrap();
    std::fs::write(pack.join("bazaar.zon"), b"not a descriptor").unwrap();
    std::fs::write(pack.join("wall.dds"), texture()).unwrap();
    assert!(crate::load_zone(dir.path(), "bazaar").is_err());
    let whole =
        crate::load_zone_with_graphics(dir.path(), "bazaar", ZoneLayout::Classic, &["one".into()])
            .unwrap();
    let solids = crate::load_zone_collision(dir.path(), "bazaar").unwrap();
    assert_eq!(whole.collision, solids.collision);
    assert_eq!(model_solids(&whole), model_solids(&solids));
    assert_eq!(poses(&whole), poses(&solids));
    let image = &whole.textures[whole.primitives[0].texture.unwrap()];
    assert_eq!(&image.rgba8[..4], [9, 8, 7, 255]);
}

#[test]
fn ordinary_bazaar_reads_its_baked_light_for_the_scene_alone() {
    let (descriptor, model) = (ordinary_descriptor(), mesh(*b"EQGM"));
    let light = |red: u8| {
        let mut bytes = b"EQGP".to_vec();
        words(&mut bytes, &[4]);
        bytes.extend((0..4).flat_map(|vertex| [0, 0, red + vertex, 9]));
        bytes
    };
    let dir = install(&[
        ("bazaar.zon", &descriptor),
        ("root.ter", &mesh(*b"EQGT")),
        ("bench.mod", &model),
        ("wall.dds", &texture()),
        ("root.lit", &light(10)),
        ("bench_instance.lit", &light(50)),
    ]);
    std::fs::rename(
        dir.path().join("example.eqg"),
        dir.path().join("bazaar.eqg"),
    )
    .unwrap();
    let whole = crate::load_zone(dir.path(), "bazaar").unwrap();
    assert_eq!(whole.surface_light, crate::SurfaceLight::Eqg);
    assert_eq!(whole.primitives[0].light[1], [11, 0, 0, 9]);
    let own = whole.objects[0].light.as_ref().unwrap();
    assert!(own.iter().all(|colour| (50..54).contains(&colour[0])));
    let solids = crate::load_zone_collision(dir.path(), "bazaar").unwrap();
    assert!(solids.objects[0].light.is_none());
}
