//! Ordinary source discovery and exact geometry identity, without GPU/game input.
use super::*;
use libeq::pfs::PfsWriter;
use std::io::Cursor;

struct Install(PathBuf);

impl Install {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "eq-bazaar-prebuild-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}

impl Drop for Install {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn words(bytes: &mut Vec<u8>, values: &[u32]) {
    bytes.extend(values.iter().flat_map(|word| word.to_le_bytes()));
}

fn mesh(model: bool) -> Vec<u8> {
    let mut bytes = if model {
        b"EQGM".to_vec()
    } else {
        b"EQGT".to_vec()
    };
    let points = if model {
        vec![[0.0_f32, 0.0, 0.0], [0.0, 0.0, 6.0], [6.0, 0.0, 0.0]]
    } else {
        vec![
            [0.0, 0.0, 0.0],
            [96.0, 0.0, 0.0],
            [0.0, 96.0, 0.0],
            [96.0, 96.0, 0.0],
        ]
    };
    words(
        &mut bytes,
        &[
            1,
            6,
            1,
            u32::try_from(points.len()).unwrap(),
            if model { 1 } else { 2 },
        ],
    );
    if model {
        words(&mut bytes, &[0]);
    }
    bytes.extend(b"Floor\0");
    words(&mut bytes, &[0, 0, u32::MAX, 0]);
    for point in points {
        words(&mut bytes, &point.map(f32::to_bits));
        words(&mut bytes, &[0, 0, 1.0_f32.to_bits(), 0, 0]);
    }
    words(&mut bytes, &[0, 1, 2, 0, 0]);
    if !model {
        words(&mut bytes, &[1, 3, 2, 0, 0]);
    }
    bytes
}

fn write_eqg(directory: &Path, shift: f32) {
    write_eqg_with_region(directory, shift, None);
}

fn write_eqg_with_region(directory: &Path, shift: f32, region: Option<f32>) {
    let mut table = b"root.ter\0bench.mod\0instance\0".to_vec();
    if region.is_some() {
        table.extend(b"ATP_01_synthetic\0");
    }
    let mut descriptor = b"EQGZ".to_vec();
    words(
        &mut descriptor,
        &[
            1,
            u32::try_from(table.len()).unwrap(),
            2,
            1,
            u32::from(region.is_some()),
            0,
        ],
    );
    descriptor.extend(table);
    words(&mut descriptor, &[0, 9, 1, 19]);
    words(
        &mut descriptor,
        &[shift, 4.0, 0.0, 0.0, 0.0, 0.0, 1.0].map(f32::to_bits),
    );
    if let Some(x) = region {
        words(&mut descriptor, &[28]);
        words(
            &mut descriptor,
            &[x, 0.0, 0.0, 0.0, 0.0, 0.0, 2.0, 4.0, 8.0].map(f32::to_bits),
        );
    }
    let root = mesh(false);
    let actor = mesh(true);
    let mut writer = PfsWriter::create(Cursor::new(Vec::new())).unwrap();
    for (name, bytes) in [
        ("bazaar.zon", descriptor.as_slice()),
        ("root.ter", root.as_slice()),
        ("bench.mod", actor.as_slice()),
        ("onlydoor.mod", actor.as_slice()),
    ] {
        writer.insert(name, bytes).unwrap();
    }
    std::fs::write(
        directory.join("bazaar.eqg"),
        writer.finish().unwrap().into_inner(),
    )
    .unwrap();
}

#[test]
fn ordinary_bazaar_cache_identity_contains_placed_collision_but_not_catalog_placements() {
    let directory = Install::new();
    let settings = crate::zone_navmesh::settings(
        eq_client_assets::ui::InstalledClient::Titanium,
        eq_client_assets::scale::ZoneScale::default(),
    );
    let key = |shift| {
        write_eqg(&directory.0, shift);
        let whole = eq_client_assets::load_zone(&directory.0, "bazaar").unwrap();
        let solids = eq_client_assets::load_zone_collision(&directory.0, "bazaar").unwrap();
        let triangles = crate::collision_triangles(&whole);
        assert_eq!(triangles.len(), 3);
        assert_eq!(crate::collision_triangles(&solids), triangles);
        assert_eq!(whole.models.len(), 2);
        assert_eq!(whole.objects.len(), 1);
        let world = crate::collision_world(&solids, triangles.clone(), None);
        cache::key(&triangles, world.as_ref(), &settings).unwrap()
    };
    let first = key(8.0);
    assert_eq!(key(8.0), first);
    assert_ne!(key(32.0), first);
}

#[test]
fn prebuild_bazaar_rechecks_geometry_even_when_a_stale_cache_is_counted_present() {
    let directory = Install::new();
    write_eqg(&directory.0, 8.0);
    let installed = Installed {
        installation: directory.0.clone(),
        directory: directory.0.join("settings"),
        client: eq_client_assets::ui::InstalledClient::Titanium,
    };
    let asset = eq_client_assets::load_zone_collision(&directory.0, "bazaar").unwrap();
    let triangles = crate::collision_triangles(&asset);
    let world = crate::collision_world(&asset, triangles.clone(), None);
    let settings = installed.settings();
    let (mesh, _) = eq_client_core::movement::navmesh::NavMesh::build_in(
        &triangles,
        world.as_ref(),
        &settings,
        1,
        &AtomicBool::new(false),
    )
    .unwrap();
    assert!(mesh.polygon_count() > 0 && !mesh.incomplete());
    cache::store(
        &installed.directory,
        "bazaar",
        &triangles,
        world.as_ref(),
        &settings,
        &mesh,
    )
    .unwrap();
    assert_eq!(installed.held("bazaar"), Held::Kept);
    write_eqg(&directory.0, 32.0);
    assert!(cache::present(&installed.directory, "bazaar", &settings));
    assert_eq!(installed.held("bazaar"), Held::Missing);
    std::fs::write(directory.0.join("bazaar.eqg"), b"invalid selected archive").unwrap();
    // An archive the reader refuses is no zone to build a mesh of.
    assert_eq!(installed.held("bazaar"), Held::Unread);
    assert!(matches!(
        installed.build("bazaar", 2, &AtomicBool::new(false)),
        Built::Unread(_)
    ));
}

#[test]
fn ordinary_bazaar_teleport_routes_preserve_navigation_identity() {
    let directory = Install::new();
    let settings = crate::zone_navmesh::settings(
        eq_client_assets::ui::InstalledClient::Titanium,
        eq_client_assets::scale::ZoneScale::default(),
    );
    let key = |x| {
        write_eqg_with_region(&directory.0, 8.0, Some(x));
        let asset = eq_client_assets::load_zone_collision(&directory.0, "bazaar").unwrap();
        assert_eq!(asset.regions.boundary_region_count(), 1);
        assert_eq!(asset.regions.liquid_region_count(), 0);
        let triangles = crate::collision_triangles(&asset);
        let world = crate::collision_world(&asset, triangles.clone(), None);
        (
            cache::key(&triangles, world.as_ref(), &settings).unwrap(),
            asset.regions.zone_line_at([1.0, 0.5, -0.75]),
        )
    };
    let original = key(0.0);
    assert_eq!(original, key(0.0));
    let shifted = key(20.0);
    assert_eq!(
        original.1,
        Some(eq_client_assets::regions::ZoneLine::Reference(10))
    );
    assert_eq!(shifted.1, None);
    // ATP destinations do not change walkable geometry or liquid admission.
    assert_eq!(original.0, shifted.0);
}

#[test]
#[ignore = "requires EQ_PROBE_INSTALL with genuine EQGZ1 Bazaar assets"]
fn installed_bazaar_ordinary_render_collision_matches_texture_free_source() {
    let directory = PathBuf::from(std::env::var_os("EQ_PROBE_INSTALL").unwrap());
    let whole = eq_client_assets::load_zone(&directory, "bazaar").unwrap();
    let solids = eq_client_assets::load_zone_collision(&directory, "bazaar").unwrap();
    let drawn = crate::collision_triangles(&whole);
    let bare = crate::collision_triangles(&solids);
    assert_eq!(drawn.len(), bare.len());
    for (index, (drawn, bare)) in drawn.iter().zip(&bare).enumerate() {
        assert_eq!(drawn, bare, "triangle {index}");
    }
    let placed = whole
        .objects
        .iter()
        .map(|object| whole.models[object.model].collision.len())
        .sum::<usize>();
    assert_eq!(drawn.len(), whole.collision.len() + placed);
    assert!(placed > 0);
    assert_eq!(whole.objects.len(), 839);
    assert_eq!(whole.models.len(), 46);
    let settings = crate::zone_navmesh::settings(
        eq_client_assets::ui::InstalledClient::Titanium,
        eq_client_assets::scale::ZoneScale::default(),
    );
    let whole_world = crate::collision_world(&whole, drawn.clone(), None);
    let solid_world = crate::collision_world(&solids, bare.clone(), None);
    assert_eq!(
        cache::key(&drawn, whole_world.as_ref(), &settings),
        cache::key(&bare, solid_world.as_ref(), &settings)
    );
}

#[test]
fn a_classic_zone_that_wont_load_is_a_failure_to_show_not_a_zone_left_out() {
    let directory = Install::new();
    std::fs::write(directory.0.join("qeynos.s3d"), b"a damaged archive").unwrap();
    let installed = Installed {
        installation: directory.0.clone(),
        directory: directory.0.join("settings"),
        client: eq_client_assets::ui::InstalledClient::Titanium,
    };
    // The same holds where a newer archive is installed beside the classic
    // one the loader takes.
    std::fs::write(directory.0.join("arena.s3d"), b"a damaged archive").unwrap();
    std::fs::write(directory.0.join("arena.eqg"), b"a newer archive").unwrap();
    for zone in ["qeynos", "arena"] {
        assert_eq!(installed.held(zone), Held::Missing, "{zone}");
        assert!(
            matches!(
                installed.build(zone, 2, &AtomicBool::new(false)),
                Built::Failed(_)
            ),
            "{zone}"
        );
    }
}
