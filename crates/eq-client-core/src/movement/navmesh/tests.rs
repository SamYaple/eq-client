use super::cache::{self, Source};
use super::*;
use crate::movement::MAX_GROUNDED_STEP;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicUsize;

fn quad(a: [f32; 3], b: [f32; 3], c: [f32; 3], d: [f32; 3]) -> [[[f32; 3]; 3]; 2] {
    [[a, b, c], [a, c, d]]
}

/// A square floor at height `y`, facing up.
fn floor(y: f32, low: f32, high: f32) -> Vec<[[f32; 3]; 3]> {
    quad(
        [low, y, low],
        [low, y, high],
        [high, y, high],
        [high, y, low],
    )
    .to_vec()
}

/// A solid box's top and sides, facing out.
fn block(low: [f32; 3], high: [f32; 3]) -> Vec<[[f32; 3]; 3]> {
    let [x0, y0, z0] = low;
    let [x1, y1, z1] = high;
    [
        quad([x0, y1, z0], [x0, y1, z1], [x1, y1, z1], [x1, y1, z0]),
        quad([x0, y0, z0], [x1, y0, z0], [x1, y1, z0], [x0, y1, z0]),
        quad([x0, y0, z1], [x0, y1, z1], [x1, y1, z1], [x1, y0, z1]),
        quad([x0, y0, z0], [x0, y1, z0], [x0, y1, z1], [x0, y0, z1]),
        quad([x1, y0, z0], [x1, y0, z1], [x1, y1, z1], [x1, y1, z0]),
    ]
    .concat()
}

#[test]
fn the_place_nearest_a_spot_nobody_can_stand_on_is_beside_it_on_a_floor_near_its_height() {
    // A trunk eight wide, and round it a platform 30 up, a unit nearer to it.
    let mut triangles = floor(0.0, -30.0, 30.0);
    triangles.extend(block([-4.0, 0.0, -4.0], [4.0, 60.0, 4.0]));
    triangles.extend(block([3.0, 29.0, -12.0], [24.0, 30.0, 12.0]));
    let (mesh, _) = build(&triangles);
    let at = Vec3::new(2.0, 0.0, 1.0);
    // The floor in the trunk is one of its own.
    let outside = [Vec3::new(-20.0, 0.0, 20.0), Vec3::new(20.0, 30.0, 0.0)]
        .map(|at| mesh.island_of(mesh.locate(at).unwrap().0));
    let keep = |polygon| outside.contains(&mesh.island_of(polygon));
    for (height, floor) in [(3.0, 0.0), (27.0, 30.0)] {
        let place = mesh.nearest_among(at.with_y(height), 20.0, keep).unwrap();
        assert!((place.y - floor).abs() < 0.3, "{height}: {place}");
        assert!((4.0..6.5).contains(&place.x) && (place.z - 1.0).abs() < 0.1);
        assert!(mesh.locate(place).is_some(), "{place}");
    }
    assert_eq!(mesh.nearest_among(at, 1.0, keep), None);
    assert_eq!(mesh.nearest_among(at, 20.0, |_| false), None);
}

/// The walker's settings at a coarser cell and smaller tile, so a test
/// builds in milliseconds and still spans several tiles. The tile is a whole
/// number of cells, so tiles start every 16 units.
fn settings() -> Settings {
    Settings {
        cell_size: 0.25,
        tile: 16.0,
        ..Settings::walker(6.0)
    }
}

fn build(triangles: &[[[f32; 3]; 3]]) -> (NavMesh, BuildReport) {
    NavMesh::build(triangles, &settings(), 2, &AtomicBool::new(false)).unwrap()
}

/// Whether the floor under `a` and the floor under `b` are joined.
fn joined(mesh: &NavMesh, a: Vec3, b: Vec3) -> bool {
    let (Some((a, _)), Some((b, _))) = (mesh.locate(a), mesh.locate(b)) else {
        panic!("{a} or {b} is off the mesh");
    };
    mesh.connected(a, b)
}

#[test]
fn a_bank_is_floor_where_the_walks_own_steps_get_up_it() {
    // A bank 12 high: 56 degrees steep, then 85.
    for (long, climbs) in [(8.0, true), (1.0, false)] {
        let ground: Vec<_> = [
            ([-40.0, 0.0], [0.0, 0.0]),
            ([0.0, 0.0], [long, 12.0]),
            ([long, 12.0], [40.0, 12.0]),
        ]
        .into_iter()
        .flat_map(|([a, ay], [b, by])| {
            quad([a, ay, -20.0], [a, ay, 20.0], [b, by, 20.0], [b, by, -20.0])
        })
        .collect();
        let world = CollisionWorld::new(ground.clone()).unwrap();
        let (foot, top) = (Vec3::new(-10.0, 0.0, 0.0), Vec3::new(20.0, 12.0, 0.0));
        let up = crate::movement::path::walk(&world, foot, glam::Vec2::new(top.x, top.z), 6.0);
        assert_eq!(up.is_some(), climbs, "{long}");
        assert_eq!(joined(&build(&ground).0, foot, top), climbs, "{long}");
    }
}

/// A rolling field from -96 to 96 with a trunk near each of `trunks`, and
/// tiles that are cut in four twice.
fn field(trunks: &[(f32, f32)]) -> (Vec<[[f32; 3]; 3]>, Settings) {
    let mut triangles = Vec::new();
    for x in -6_i8..6 {
        for z in -6_i8..6 {
            let at = |dx: i8, dz: i8| {
                let (x, z) = (f32::from(x + dx) * 16.0, f32::from(z + dz) * 16.0);
                [x, (x * 0.02).sin() * 5.0 + z * 0.1, z]
            };
            triangles.extend(quad(at(0, 0), at(0, 1), at(1, 1), at(1, 0)));
        }
    }
    for &(x, z) in trunks {
        triangles.extend(block([x - 1.0, -30.0, z - 1.0], [x + 1.0, 40.0, z + 1.0]));
    }
    let cut = Settings {
        tile: 48.0,
        ..settings()
    };
    (triangles, cut)
}

#[test]
fn open_ground_is_taken_as_it_lies_and_joins_what_is_measured_beside_it() {
    let build = |trunks: &[(f32, f32)], water: &[(Vec3, Vec3)]| {
        let (triangles, cut) = field(trunks);
        let world = with_water(&triangles, water);
        let cancel = AtomicBool::new(false);
        NavMesh::build_in(&triangles, Some(&world), &cut, 2, &cancel).unwrap()
    };
    let (open, bare) = build(&[], &[]);
    let (wooded, trees) = build(&[(5.0, 5.0), (-40.0, 30.0)], &[]);
    let pool = (Vec3::new(60.0, -50.0, 60.0), Vec3::new(70.0, 50.0, 70.0));
    let (pooled, wet) = build(&[], &[pool]);
    // Its rim is measured, where the floor ends, and so are the squares a
    // trunk or the pool lies in or beside.
    assert!(bare.measured < trees.measured, "{bare:?} {trees:?}");
    assert!(bare.measured < wet.measured, "{bare:?} {wet:?}");
    for (mesh, report) in [(&open, &bare), (&wooded, &trees), (&pooled, &wet)] {
        assert!(report.refused.is_empty(), "{report:?}");
        assert_eq!(report.tiles_with_polygons, report.tiles);
        assert_eq!(mesh.island_count(), 1, "one piece whatever its squares");
        assert!(mesh.polygon_count() < 500, "{}", mesh.polygon_count());
    }
    let lost = open.floor_area(0) - wooded.floor_area(0);
    assert!((8.0..60.0).contains(&lost), "two trunks' room: {lost}");
    assert!(wooded.locate(Vec3::new(9.0, 1.5, 9.0)).is_some());
    let wet = |mesh: &NavMesh| mesh.locate(Vec3::new(65.0, 11.0, 65.0));
    assert!(wet(&open).is_some());
    assert!(wet(&pooled).is_none(), "the pool");
}

/// A folder of its own under the system's temporary folder.
fn folder(name: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!("eq-navmesh-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    folder
}

/// A path's length from `start` through its points.
fn routes_length(start: Vec3, path: &[Vec3]) -> f32 {
    std::iter::once(start)
        .chain(path.iter().copied())
        .collect::<Vec<_>>()
        .windows(2)
        .map(|pair| pair[0].distance(pair[1]))
        .sum()
}

fn files(folder: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(folder.join("navmesh"))
        .map(|entries| {
            entries
                .flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default();
    names.sort();
    names
}

#[test]
fn open_floor_across_several_tiles_is_one_island() {
    // Four tiles by four.
    let (mesh, report) = build(&floor(0.0, -32.0, 32.0));
    assert_eq!(report.tiles, 16, "{report:?}");
    assert_eq!(report.tiles_with_polygons, report.tiles);
    assert!(report.refused.is_empty(), "{report:?}");
    assert_eq!(mesh.island_count(), 1);
    let (_, height) = mesh.locate(Vec3::new(-30.0, 0.5, 30.0)).unwrap();
    assert!(height.abs() < 0.3, "{height}");
    assert!(mesh.locate(Vec3::new(60.0, 0.0, 0.0)).is_none());
}

#[test]
fn stacked_floors_are_told_apart() {
    let mut triangles = floor(0.0, -20.0, 20.0);
    triangles.extend(floor(12.0, -10.0, 10.0));
    let (mesh, _) = build(&triangles);
    let (low, low_y) = mesh.locate(Vec3::new(0.0, 0.0, 0.0)).unwrap();
    let (high, high_y) = mesh.locate(Vec3::new(0.0, 12.0, 0.0)).unwrap();
    assert_ne!(low, high);
    assert!(
        low_y.abs() < 0.3 && (high_y - 12.0).abs() < 0.3,
        "{low_y} {high_y}"
    );
    assert!(!mesh.connected(low, high));
}

#[test]
fn tiles_far_apart_in_height_build_each_over_its_own_heights() {
    // Two floors 10,000 apart, a tile and more apart: the zone is taller
    // than a heightfield can hold, each tile isn't.
    let mut triangles = quad(
        [-32.0, 0.0, -8.0],
        [-32.0, 0.0, 8.0],
        [-8.0, 0.0, 8.0],
        [-8.0, 0.0, -8.0],
    )
    .to_vec();
    triangles.extend(quad(
        [8.0, 10_000.0, -8.0],
        [8.0, 10_000.0, 8.0],
        [32.0, 10_000.0, 8.0],
        [32.0, 10_000.0, -8.0],
    ));
    let (mesh, report) = build(&triangles);
    assert!(report.refused.is_empty(), "{report:?}");
    assert_eq!(report.deep_triangles, 0);
    assert!(mesh.locate(Vec3::new(-20.0, 0.0, 0.0)).is_some());
    assert!(mesh.locate(Vec3::new(20.0, 10_000.0, 0.0)).is_some());
}

#[test]
fn a_tile_taller_than_a_heightfield_leaves_out_what_lies_far_under_it() {
    // A floor, and a block 40,000 under it in one tile: the floor builds
    // in every tile, and the block's triangles are counted, not meshed.
    let mut triangles = floor(0.0, -32.0, 32.0);
    let deep = block([-28.0, -40_001.0, -28.0], [-26.0, -40_000.0, -26.0]);
    let deep_count = deep.len();
    triangles.extend(deep);
    let (mesh, report) = build(&triangles);
    assert!(report.refused.is_empty(), "{report:?}");
    assert_eq!(report.tiles_with_polygons, report.tiles);
    assert_eq!(report.deep_triangles, deep_count);
    assert_eq!(mesh.island_count(), 1);
    assert!(mesh.locate(Vec3::new(-27.0, 0.0, -27.0)).is_some());
    assert!(mesh.locate(Vec3::new(-27.0, -40_000.0, -27.0)).is_none());
}

#[test]
fn a_tile_s_own_heights_keep_the_mesh_a_zone_wide_heightfield_gives() {
    // A tile's bottom stays on the zone's cell grid, so a floor high over
    // the zone's lowest point builds where it did: one tile's floor at 0
    // and another's at 37.03, off the cell grid.
    let mut triangles = floor(0.0, -32.0, -16.0);
    triangles.extend(floor(37.03, 16.0, 32.0));
    let (mesh, report) = build(&triangles);
    let (_, high) = mesh.locate(Vec3::new(24.0, 37.03, 24.0)).unwrap();
    let alone = build(&floor(37.03, 16.0, 32.0)).0;
    let (_, high_alone) = alone.locate(Vec3::new(24.0, 37.03, 24.0)).unwrap();
    assert!(report.refused.is_empty(), "{report:?}");
    assert!((high - 37.03).abs() < 0.3, "{high}");
    assert!((high - high_alone).abs() < 0.3, "{high} {high_alone}");
}

#[test]
fn a_far_pair_can_be_kept_to_the_floor_a_test_takes() {
    let (mesh, _) = build(&floor(0.0, -32.0, 32.0));
    let (a, b) = mesh.far_pair_where(|at| at.x < 0.0 && at.z < 0.0).unwrap();
    assert!(a.x < 0.0 && a.z < 0.0 && b.x < 0.0 && b.z < 0.0, "{a} {b}");
    assert!(a.distance(b) > 30.0, "{a} {b}");
    assert!(mesh.far_pair_where(|_| false).is_none());
}

/// `triangles`' world with these boxes of water in it.
fn with_water(triangles: &[[[f32; 3]; 3]], water: &[(Vec3, Vec3)]) -> CollisionWorld {
    let boxes = water
        .iter()
        .map(|&(low, high)| (low, high, crate::movement::Liquid::Water))
        .collect();
    CollisionWorld::new(triangles.iter().copied())
        .unwrap()
        .with_liquids(crate::movement::liquids::Boxes(boxes))
}

#[test]
fn floor_under_water_too_deep_to_stand_in_has_no_mesh() {
    // Water over the floor's high-x half closes over a 6-tall walker's
    // head; a strip of water by its middle is shallower than that.
    let triangles = floor(0.0, -32.0, 32.0);
    let world = with_water(
        &triangles,
        &[
            (Vec3::new(4.0, -1.0, -40.0), Vec3::new(40.0, 10.0, 40.0)),
            (Vec3::new(-4.0, -1.0, -40.0), Vec3::new(4.0, 3.0, 40.0)),
        ],
    );
    let (mesh, report) = NavMesh::build_in(
        &triangles,
        Some(&world),
        &settings(),
        2,
        &AtomicBool::new(false),
    )
    .unwrap();
    assert!(report.refused.is_empty(), "{report:?}");
    assert!(mesh.locate(Vec3::new(-20.0, 0.0, 0.0)).is_some());
    assert!(
        mesh.locate(Vec3::new(0.0, 0.0, 0.0)).is_some(),
        "the shallows"
    );
    assert!(mesh.locate(Vec3::new(20.0, 0.0, 0.0)).is_none(), "the deep");
    assert!(
        mesh.locate(Vec3::new(30.0, 0.0, 30.0)).is_none(),
        "the deep"
    );
}

#[test]
fn floor_under_water_only_the_tallest_size_can_wade_is_its_alone() {
    // A canal across the floor, too deep for the two shorter sizes' heads
    // and not for the tallest's.
    let mut triangles = Vec::new();
    let strip = |y: f32, z0: f32, z1: f32| {
        [
            [[-32.0, y, z0], [32.0, y, z1], [32.0, y, z0]],
            [[-32.0, y, z0], [-32.0, y, z1], [32.0, y, z1]],
        ]
    };
    let slope = |y0: f32, z0: f32, y1: f32, z1: f32| {
        [
            [[-32.0, y0, z0], [32.0, y1, z1], [32.0, y0, z0]],
            [[-32.0, y0, z0], [-32.0, y1, z1], [32.0, y1, z1]],
        ]
    };
    triangles.extend(strip(0.0, -32.0, -18.0));
    triangles.extend(slope(0.0, -18.0, -7.5, -6.0));
    triangles.extend(strip(-7.5, -6.0, 6.0));
    triangles.extend(slope(-7.5, 6.0, 0.0, 18.0));
    triangles.extend(strip(0.0, 18.0, 32.0));
    let world = with_water(
        &triangles,
        &[(Vec3::new(-40.0, -9.0, -40.0), Vec3::new(40.0, -0.3, 40.0))],
    );
    let sized = Settings {
        cell_size: 0.25,
        tile: 16.0,
        ..Settings::sized([4.0, 6.0, 9.0])
    };
    let mesh = NavMesh::build_in(&triangles, Some(&world), &sized, 2, &AtomicBool::new(false))
        .unwrap()
        .0;
    let meshes = mesh.split(sized.sizes);
    let (from, to) = (Vec3::new(0.0, 0.0, -25.0), Vec3::new(0.0, 0.0, 25.0));
    for (height, across) in [(4.0, false), (6.0, false), (9.0, true)] {
        let mesh = meshes.for_height(height).unwrap();
        let island = |at| mesh.locate(at).map(|(polygon, _)| mesh.island_of(polygon));
        assert!(island(from).is_some() && island(to).is_some(), "{height}");
        assert_eq!(island(from) == island(to), across, "{height}");
        // The bed is no floor to those it drowns.
        let bed = mesh.locate(Vec3::new(0.0, -7.5, 0.0));
        assert_eq!(bed.is_some_and(|(_, y)| y < -6.0), across, "{height}");
    }
}

#[test]
fn a_far_pair_end_lies_on_its_polygon_even_where_the_polygon_bends() {
    // An L whose corners' average lies outside it, in the corner it bends
    // round.
    let vertices = [
        [0.0, 0.0],
        [10.0, 0.0],
        [10.0, 1.0],
        [1.0, 1.0],
        [1.0, 10.0],
        [0.0, 10.0],
    ]
    .map(|[x, z]| Vec3::new(x, 0.0, z))
    .to_vec();
    let mesh = NavMesh::from_parts(
        vec![Polygon {
            vertices,
            links: Vec::new(),
            fits: Fits::ALL,
        }],
        Vec::new(),
        Vec::new(),
    );
    let (a, b) = mesh.far_pair().unwrap();
    assert!(
        mesh.locate(a).is_some() && mesh.locate(b).is_some(),
        "{a} {b}"
    );
}

#[test]
fn stairs_join_at_the_riser_limit_and_not_past_it() {
    // Risers a little under and a little over the highest step, each flight
    // up to a landing on its own side of the floor.
    for (riser, joins) in [
        (MAX_GROUNDED_STEP - 0.2, true),
        (MAX_GROUNDED_STEP + 0.5, false),
    ] {
        let mut triangles = floor(0.0, -40.0, 40.0);
        for step in 1..=3 {
            #[allow(clippy::cast_precision_loss)]
            let (x, y) = ((step - 1) as f32 * 3.0, step as f32 * riser);
            triangles.extend(block([x, 0.0, -5.0], [x + 3.0, y, 5.0]));
        }
        let top = 4.0 * riser;
        triangles.extend(block([9.0, 0.0, -5.0], [30.0, top, 5.0]));
        let (mesh, _) = build(&triangles);
        assert_eq!(
            joined(&mesh, Vec3::new(-20.0, 0.0, 0.0), Vec3::new(25.0, top, 0.0)),
            joins,
            "riser {riser}"
        );
    }
}

#[test]
fn a_ramp_joins_where_a_walker_goes_up_it_and_no_steeper() {
    // A platform ten high whose one way up is a ramp along +x: 30, 63 and 84
    // degrees. The second is over the floor limit's 45.6, and short enough to
    // be walked all the same, as a ladder is.
    for (run, joins) in [(17.3, true), (5.0, true), (1.0, false)] {
        let mut triangles = floor(0.0, -40.0, 40.0);
        triangles.extend(block([0.0, 0.0, -5.0], [30.0, 10.0, 5.0]));
        triangles.extend(quad(
            [-run, 0.0, -4.0],
            [-run, 0.0, 4.0],
            [0.0, 10.0, 4.0],
            [0.0, 10.0, -4.0],
        ));
        let (mesh, _) = build(&triangles);
        assert_eq!(
            joined(
                &mesh,
                Vec3::new(-30.0, 0.0, 20.0),
                Vec3::new(20.0, 10.0, 0.0)
            ),
            joins,
            "run {run}"
        );
    }
}

#[test]
fn a_doorway_narrower_than_the_walker_is_closed() {
    // A wall across z = 0, ten high, with a gap at x = 0.
    for (gap, open) in [(0.6, false), (4.0, true)] {
        let mut triangles = floor(0.0, -30.0, 30.0);
        triangles.extend(block([-30.0, 0.0, -0.5], [-gap / 2.0, 10.0, 0.5]));
        triangles.extend(block([gap / 2.0, 0.0, -0.5], [30.0, 10.0, 0.5]));
        let (mesh, _) = build(&triangles);
        assert_eq!(
            joined(&mesh, Vec3::new(0.0, 0.0, -15.0), Vec3::new(0.0, 0.0, 15.0)),
            open,
            "gap {gap}"
        );
    }
}

#[test]
fn tiles_join_across_their_seam() {
    let (mesh, _) = build(&floor(0.0, -32.0, 32.0));
    // Tiles start at the floor's low corner, so x = -32 + 16 is a seam.
    let seam = -32.0 + settings().tile;
    let (west, _) = mesh.locate(Vec3::new(seam - 1.0, 0.0, 0.0)).unwrap();
    let (east, _) = mesh.locate(Vec3::new(seam + 1.0, 0.0, 0.0)).unwrap();
    assert_ne!(west, east);
    assert!(mesh.connected(west, east));
    let across = mesh
        .polygons
        .iter()
        .flat_map(|p| &p.links)
        .filter(|link| (link.a.x - seam).abs() < 0.01 && (link.b.x - seam).abs() < 0.01)
        .count();
    assert!(across > 0);
}

#[test]
fn the_same_mesh_comes_from_one_thread_or_four() {
    let mut triangles = floor(0.0, -40.0, 40.0);
    triangles.extend(block([-5.0, 0.0, -5.0], [5.0, 10.0, 5.0]));
    let built = |threads| {
        NavMesh::build(&triangles, &settings(), threads, &AtomicBool::new(false)).unwrap()
    };
    let ((one, one_report), (four, four_report)) = (built(1), built(4));
    assert_eq!(one.polygons, four.polygons);
    assert_eq!(one_report.threads.len(), 1);
    assert_eq!(four_report.threads.len(), 4);
    let tiles = |report: &BuildReport| report.threads.iter().map(|t| t.0).sum::<usize>();
    assert_eq!(tiles(&one_report), one_report.tiles);
    assert_eq!(tiles(&four_report), four_report.tiles);
}

#[test]
fn a_mesh_reads_back_from_the_cache() {
    let folder = folder("read-back");
    let triangles = floor(0.0, -40.0, 40.0);
    let cancel = AtomicBool::new(false);
    let built = cache::load_or_build(
        Some(&folder),
        "zone",
        &triangles,
        None,
        &settings(),
        2,
        &cancel,
    )
    .unwrap();
    assert!(matches!(built.source, Source::Built(_)));
    let bytes = built.cached.unwrap();
    let read = cache::load_or_build(
        Some(&folder),
        "zone",
        &triangles,
        None,
        &settings(),
        2,
        &cancel,
    )
    .unwrap();
    assert!(matches!(read.source, Source::Cache));
    assert_eq!(read.cached.unwrap(), bytes);
    assert_eq!(read.mesh.polygons, built.mesh.polygons);
    assert_eq!(read.mesh.island, built.mesh.island);
    assert_eq!(read.mesh.island_count(), built.mesh.island_count());
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn incomplete_coverage_survives_cache_and_walker_splits() {
    let folder = folder("partial-coverage");
    let triangles = floor(0.0, -20.0, 20.0);
    let (mut mesh, _) = build(&triangles);
    mesh.incomplete = true;
    cache::store(&folder, "zone", &triangles, None, &settings(), &mesh).unwrap();
    let read = cache::load(&folder, "zone", &triangles, None, &settings()).unwrap();
    assert!(read.incomplete());
    assert!(!cache::present(&folder, "zone", &settings()));
    let sized = read.split([4.0, 6.0, 9.0]);
    for size in [4.0, 6.0, 9.0] {
        assert!(sized.for_height(size).unwrap().incomplete());
    }
    std::fs::remove_dir_all(folder).unwrap();
}

#[test]
fn a_changed_setting_or_triangle_changes_the_key() {
    let triangles = floor(0.0, -40.0, 40.0);
    let key = cache::key(&triangles, None, &settings()).unwrap();
    assert_eq!(cache::key(&triangles, None, &settings()).unwrap(), key);
    let taller = Settings {
        height: 6.5,
        ..settings()
    };
    assert_ne!(cache::key(&triangles, None, &taller).unwrap(), key);
    let mut moved = triangles.clone();
    moved[1][2][1] = 0.01;
    assert_ne!(cache::key(&moved, None, &settings()).unwrap(), key);
}

#[test]
fn changed_liquids_rebuild_a_cached_mesh_and_unknown_providers_are_not_cached() {
    use crate::movement::{Liquid, Liquids};
    struct Flood(Option<u64>);
    impl Liquids for Flood {
        fn cache_fingerprint(&self) -> Option<u64> {
            self.0
        }
        fn liquid_at(&self, _: Vec3) -> Option<Liquid> {
            Some(Liquid::Water)
        }
        fn passes_through(&self, _: Vec3, _: Vec3, liquid: Liquid) -> bool {
            liquid == Liquid::Water
        }
        fn within(&self, _: Vec3, _: Vec3) -> Option<Box<dyn Liquids>> {
            Some(Box::new(Self(self.0)))
        }
    }
    let folder = folder("liquid-identity");
    let triangles = floor(0.0, -40.0, 40.0);
    let dry = CollisionWorld::new(triangles.iter().copied()).unwrap();
    let wet = dry.clone().with_liquids(Flood(Some(1)));
    let unknown = dry.clone().with_liquids(Flood(None));
    let cancel = AtomicBool::new(false);
    let build = |directory: Option<&std::path::Path>, world: &CollisionWorld| {
        cache::load_or_build(
            directory,
            "zone",
            &triangles,
            Some(world),
            &settings(),
            1,
            &cancel,
        )
        .unwrap()
    };
    let first = build(Some(&folder), &dry);
    assert!(first.mesh.polygon_count() > 0);
    let flooded = build(Some(&folder), &wet);
    assert!(matches!(flooded.source, Source::Built(_)));
    assert_eq!(flooded.mesh.polygon_count(), 0);
    let fresh = build(None, &wet);
    assert_eq!(flooded.mesh.polygons, fresh.mesh.polygons);
    assert!(matches!(build(Some(&folder), &wet).source, Source::Cache));
    assert!(cache::load(&folder, "zone", &triangles, Some(&dry), &settings()).is_none());
    for _ in 0..2 {
        let uncached = build(Some(&folder), &unknown);
        assert!(matches!(uncached.source, Source::Built(_)));
        assert!(uncached.cached.is_err());
        assert_eq!(uncached.mesh.polygons, fresh.mesh.polygons);
    }
    let _ = std::fs::remove_dir_all(folder);
}

#[test]
fn cache_identity_includes_drop_terrain_but_not_dynamic_obstacles() {
    let triangles = floor(0.0, -40.0, 40.0);
    let mut world = CollisionWorld::new(triangles.iter().copied()).unwrap();
    let original = cache::key(&triangles, Some(&world), &settings());
    let other = CollisionWorld::new(floor(-3.0, -40.0, 40.0)).unwrap();
    assert_ne!(cache::key(&triangles, Some(&other), &settings()), original);
    let door = crate::movement::CollisionMesh::new(floor(2.0, -2.0, 2.0)).unwrap();
    world.set_obstacles(vec![std::sync::Arc::new(door)]);
    assert_eq!(cache::key(&triangles, Some(&world), &settings()), original);
}

#[test]
fn a_file_with_another_header_or_cut_short_is_rebuilt() {
    let folder = folder("rejected");
    let triangles = floor(0.0, -40.0, 40.0);
    let cancel = AtomicBool::new(false);
    let built = cache::load_or_build(
        Some(&folder),
        "zone",
        &triangles,
        None,
        &settings(),
        2,
        &cancel,
    )
    .unwrap();
    let path = cache::path(
        &folder,
        "zone",
        cache::key(&triangles, None, &settings()).unwrap(),
    )
    .unwrap();
    let good = std::fs::read(&path).unwrap();
    assert_eq!(good.len(), built.cached.unwrap());
    // Another format version in the header, then the body cut short.
    let mut other = good.clone();
    other[4] ^= 1;
    for bad in [other, good[..good.len() - 3].to_vec()] {
        std::fs::write(&path, bad).unwrap();
        assert!(cache::load(&folder, "zone", &triangles, None, &settings()).is_none());
        let again = cache::load_or_build(
            Some(&folder),
            "zone",
            &triangles,
            None,
            &settings(),
            2,
            &cancel,
        )
        .unwrap();
        assert!(matches!(again.source, Source::Built(_)));
        // The rebuilt mesh is stored over the rejected file.
        assert_eq!(again.cached.unwrap(), good.len());
        assert_eq!(std::fs::read(&path).unwrap(), good);
    }
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn a_new_key_removes_the_zone_s_stale_file() {
    let folder = folder("stale");
    let cancel = AtomicBool::new(false);
    let old = floor(0.0, -20.0, 20.0);
    let new = floor(1.0, -20.0, 20.0);
    // A temp file a crash left under an old key.
    std::fs::create_dir_all(folder.join("navmesh")).unwrap();
    std::fs::write(
        folder.join("navmesh").join("zone-0000000000000001.tmp"),
        b"half",
    )
    .unwrap();
    for (zone, triangles) in [("zone", &old), ("zone2", &old), ("zone", &new)] {
        let built = cache::load_or_build(
            Some(&folder),
            zone,
            triangles,
            None,
            &settings(),
            2,
            &cancel,
        )
        .unwrap();
        built.cached.unwrap();
    }
    let name = |zone: &str, triangles: &[[[f32; 3]; 3]]| {
        format!(
            "{zone}-{:016x}.bin",
            cache::key(triangles, None, &settings()).unwrap()
        )
    };
    // The other zone's file stays; nothing half-written is left beside them.
    let mut expected = vec![name("zone", &new), name("zone2", &old)];
    expected.sort();
    assert_eq!(files(&folder), expected);
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn a_build_cancelled_part_way_keeps_no_mesh_and_no_file() {
    let folder = folder("cancelled");
    let triangles = floor(0.0, -40.0, 40.0);
    // Cancelled once a few tiles are built.
    let asked = AtomicUsize::new(0);
    let cancelled = || asked.fetch_add(1, Ordering::Relaxed) >= 3;
    let loaded = cache::load_or_build_until(
        Some(&folder),
        "zone",
        &triangles,
        None,
        &settings(),
        1,
        &cancelled,
    );
    assert!(loaded.is_none());
    assert!(asked.load(Ordering::Relaxed) > 3);
    assert!(files(&folder).is_empty(), "{:?}", files(&folder));
    // Cancelled before the first tile.
    assert!(NavMesh::build(&triangles, &settings(), 4, &AtomicBool::new(true)).is_none());
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn a_tile_that_panics_is_refused_and_the_rest_are_built() {
    let triangles = floor(0.0, -32.0, 32.0);
    // The first tile built panics; one thread, so that is tile (0, 0).
    let panicked = AtomicBool::new(false);
    let panicking = |triangles: &[[[f32; 3]; 3]],
                     indices: &[u32],
                     min: Vec3,
                     max: Vec3,
                     border: u16,
                     settings: &Settings| {
        assert!(panicked.swap(true, Ordering::Relaxed), "a tile that panics");
        build::build_tile(triangles, indices, min, max, border, settings, None)
    };
    let (polygons, report) = build::polygons_with(
        &triangles,
        &settings(),
        1,
        &|| false,
        &|_, _| false,
        &panicking,
    )
    .unwrap();
    assert_eq!(
        report.refused,
        [RefusedTile {
            tile: (0, 0),
            step: "panic",
            reason: "a tile that panics".to_owned(),
        }]
    );
    assert_eq!(report.tiles_with_polygons, report.tiles - 1);
    let mesh = NavMesh::from_parts(polygons, Vec::new(), Vec::new());
    assert!(mesh.locate(Vec3::new(-28.0, 0.0, -28.0)).is_none());
    assert!(mesh.locate(Vec3::new(28.0, 0.0, 28.0)).is_some());
}

/// A floor from 0 to 48 with upright trunks on it, each `(x, z, radius,
/// sides, turn)`: a prism 10 tall whose first corner is `turn` of a side
/// round from the x axis.
fn trunks_on_floor(trunks: &[(f32, f32, f32, usize, f32)]) -> Vec<[[f32; 3]; 3]> {
    let mut triangles = floor(0.0, 0.0, 48.0);
    for &(x, z, radius, sides, turn) in trunks {
        #[allow(clippy::cast_precision_loss)] // A handful of sides.
        let corner = |k: usize| {
            let angle = (k as f32 + turn) / sides as f32 * std::f32::consts::TAU;
            (x + radius * angle.cos(), z + radius * angle.sin())
        };
        for k in 0..sides {
            let ((x0, z0), (x1, z1)) = (corner(k), corner(k + 1));
            triangles.push([[x0, 0.0, z0], [x1, 0.0, z1], [x1, 10.0, z1]]);
            triangles.push([[x0, 0.0, z0], [x1, 10.0, z1], [x0, 10.0, z0]]);
        }
    }
    triangles
}

/// The thin trunk near the floor's edge whose hole rerecast 0.4 refused its
/// tile for, before holes were merged.
const TRUNK_IN_A_REGION: (f32, f32, f32, usize, f32) = (43.648, 40.16, 0.4986, 8, 0.634);

#[test]
fn a_trunk_s_hole_is_merged_into_its_region_and_the_tile_kept() {
    let trunk = TRUNK_IN_A_REGION;
    let triangles = trunks_on_floor(&[trunk]);
    let (mesh, report) = NavMesh::build(
        &triangles,
        &Settings::walker(6.0),
        1,
        &AtomicBool::new(false),
    )
    .unwrap();
    assert!(report.refused.is_empty(), "{report:?}");
    // rerecast 1.0 joins this hole to its outline itself; ours is left
    // nothing to join and nothing it failed at.
    assert_eq!((report.merged_holes, report.failed_hole_merges), (0, 0));
    // The floor is kept beside the trunk, and the trunk is still a hole.
    assert!(mesh.locate(Vec3::new(24.0, 0.0, 24.0)).is_some());
    assert!(mesh.locate(Vec3::new(40.0, 0.0, 40.16)).is_some());
    assert!(mesh.locate(Vec3::new(trunk.0, 0.0, trunk.1)).is_none());
    let across: String = (-12_i8..=12)
        .map(|step| {
            let x = trunk.0 + f32::from(step) * 0.25;
            if mesh.locate(Vec3::new(x, 0.0, trunk.1)).is_some() {
                '#'
            } else {
                '.'
            }
        })
        .collect();
    assert!(
        across.starts_with("####") && across.contains("....."),
        "{across}"
    );
}

#[test]
fn a_hole_wound_against_its_region_s_outline_is_joined_to_it() {
    // rerecast 1.0 joins the holes it can itself, so the two contours are
    // made by hand: a region's outline and a hole wound the other way,
    // as the trunk's were.
    let contour = |points: &[(u16, u16)]| rerecast::Contour {
        vertices: points
            .iter()
            .map(|&(x, z)| (glam::U16Vec3::new(x, 11, z), 0))
            .collect(),
        region: rerecast::RegionId::from(5),
        ..Default::default()
    };
    let outline = contour(&[(0, 240), (240, 240), (240, 0), (0, 0)]);
    let hole = contour(&[(196, 11), (204, 5), (218, 8), (214, 19), (198, 17)]);
    let areas = [
        holes::twice_area(&outline.vertices),
        holes::twice_area(&hole.vertices),
    ];
    assert!(areas[0] > 0 && areas[1] < 0, "{areas:?}");
    let mut contours = rerecast::ContourSet {
        contours: vec![outline.clone(), hole.clone()],
        ..Default::default()
    };
    let merged = holes::merge_holes(&mut contours);
    assert_eq!(
        merged,
        holes::Merged {
            holes: 1,
            failed: 0
        }
    );
    // One contour through the bridge both ways: the outline's corners and
    // the hole's, with the bridge's two ends again.
    assert_eq!(contours.contours.len(), 1);
    let joined = &contours.contours[0];
    assert_eq!(
        joined.vertices.len(),
        outline.vertices.len() + hole.vertices.len() + 2
    );
    assert_eq!(holes::twice_area(&joined.vertices), areas[0] + areas[1]);
}

/// Measured with holes merged: of 1,000 fields of twelve random trunks,
/// none had a tile refused, and 10 holes were merged; before holes were
/// merged, those 10 fields each had a tile refused. Run with `--ignored
/// --nocapture` to measure again.
#[test]
#[ignore = "a measurement, not a check"]
fn random_trunk_fields_with_a_tile_refused() {
    let field = |seed: u32| {
        let mut state = seed.wrapping_mul(2_654_435_761) | 1;
        let mut next = || {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            f32::from(u16::try_from(state % 10_000).unwrap()) / 10_000.0
        };
        (0..12)
            .map(|_| {
                let (x, z, radius) = (4.0 + next() * 40.0, 4.0 + next() * 40.0, 0.3 + next() * 1.5);
                #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                let sides = 5 + (next() * 6.0) as usize;
                (x, z, radius, sides, next())
            })
            .collect::<Vec<_>>()
    };
    let (mut refused, mut merged, mut failed) = (0, 0, 0);
    for seed in 0..1_000 {
        let triangles = trunks_on_floor(&field(seed));
        let (_, report) = NavMesh::build(
            &triangles,
            &Settings::walker(6.0),
            1,
            &AtomicBool::new(false),
        )
        .unwrap();
        refused += usize::from(!report.refused.is_empty());
        merged += report.merged_holes;
        failed += report.failed_hole_merges;
        for (reason, count) in report.refusals_by_reason() {
            println!("seed={seed} refused={count} reason={reason}");
        }
    }
    println!("fields=1000 refused={refused} merged_holes={merged} failed_hole_merges={failed}");
}

#[test]
fn a_tile_lies_where_it_is_whatever_else_the_zone_holds() {
    // Each tile's box, by the corner the build hands its tile builder.
    let corners = |triangles: &[[[f32; 3]; 3]]| {
        let seen = std::sync::Mutex::new(Vec::new());
        let recording = |triangles: &[[[f32; 3]; 3]],
                         indices: &[u32],
                         min: Vec3,
                         max: Vec3,
                         border: u16,
                         settings: &Settings| {
            seen.lock().unwrap().push((min.x, min.z, max.x, max.z));
            build::build_tile(triangles, indices, min, max, border, settings, None)
        };
        build::polygons_with(
            triangles,
            &settings(),
            1,
            &|| false,
            &|_, _| false,
            &recording,
        )
        .unwrap();
        seen.into_inner().unwrap()
    };
    let near = floor(0.0, 10.0, 40.0);
    // The same floor with a far solid, which reaches the zone 30 units
    // (almost two tiles) further out on both axes.
    let mut wider = near.clone();
    wider.push([
        [-20.0, 0.0, -20.0],
        [-20.0, 0.0, -19.0],
        [-19.0, 0.0, -20.0],
    ]);
    let (alone, beside) = (corners(&near), corners(&wider));
    assert_ne!(alone, Vec::new());
    for corner in &alone {
        assert!(beside.contains(corner), "{corner:?} not in {beside:?}");
    }
}

#[test]
fn a_zone_name_that_is_not_a_plain_file_name_is_not_kept() {
    assert!(cache::path(Path::new("."), "../zone", 1).is_none());
    assert!(cache::path(Path::new("."), "", 1).is_none());
    assert!(cache::path(Path::new("."), "zone_2", 1).is_some());
}

/// Build time and each thread's share on a synthetic town (a 1,000-unit
/// floor of 4-unit quads with boxes for buildings), at the walker's own
/// settings; not a zone.
#[test]
#[ignore = "timing only; run with --release --ignored --nocapture"]
fn inspect_synthetic_build_balance() {
    let mut triangles = Vec::new();
    for i in 0..250u8 {
        for j in 0..250u8 {
            let (x, z) = (f32::from(i) * 4.0 - 500.0, f32::from(j) * 4.0 - 500.0);
            triangles.extend(quad(
                [x, 0.0, z],
                [x, 0.0, z + 4.0],
                [x + 4.0, 0.0, z + 4.0],
                [x + 4.0, 0.0, z],
            ));
        }
    }
    // Buildings on one quarter only, so tiles differ in cost.
    for i in 0..10u8 {
        for j in 0..10u8 {
            let (x, z) = (f32::from(i) * 40.0 - 480.0, f32::from(j) * 40.0 - 480.0);
            triangles.extend(block([x, 0.0, z], [x + 20.0, 15.0, z + 20.0]));
        }
    }
    for threads in [1, 4, build_threads()] {
        let (mesh, report) = NavMesh::build(
            &triangles,
            &Settings::walker(6.0),
            threads,
            &AtomicBool::new(false),
        )
        .unwrap();
        println!(
            "threads={threads} seconds={:.2} tiles={} polygons={} islands={} refused={:?}",
            report.elapsed.as_secs_f32(),
            report.tiles,
            mesh.polygon_count(),
            mesh.island_count(),
            report.refusals_by_reason(),
        );
        for (n, (tiles, busy)) in report.threads.iter().enumerate() {
            println!(
                "  thread={n} tiles={tiles} busy_seconds={:.2}",
                busy.as_secs_f32()
            );
        }
    }
}

mod routes {
    //! Routes over the mesh, each leg judged by the walker's edge tests.

    use super::{block, floor, settings};
    use crate::movement::navmesh::{Fits, MeshNavigator, NavMesh};
    use crate::movement::path::{CLEARANCE, DOOR_TOLL};
    use crate::movement::{
        BodySphere, CollisionMesh, CollisionWorld, Fallback, Navigator, Passage, PathProgress,
        Planned, Refusals, RouteSearch, Scope, SearchRequest,
    };
    use glam::{Vec2, Vec3};
    use std::sync::Arc;
    use std::sync::atomic::AtomicBool;

    /// The world over `triangles`, and the mesh over the same triangles.
    fn zone(triangles: &[[[f32; 3]; 3]]) -> (CollisionWorld, MeshNavigator) {
        let (mesh, _) = NavMesh::build(triangles, &settings(), 2, &AtomicBool::new(false)).unwrap();
        (
            CollisionWorld::new(triangles.to_vec()).unwrap(),
            MeshNavigator::new(Arc::new(mesh)),
        )
    }

    fn request(start: Vec3, goal: Vec3, doors: Vec<u8>) -> SearchRequest {
        SearchRequest {
            start,
            goal,
            reach: 1.0,
            height: 6.0,
            doors,
            pads: Arc::default(),
            lifts: Arc::default(),
            ledges: crate::movement::Ledges::default(),
            swims: None,
            ducks: None,
            body: None,
            scope: Scope::Whole,
            goal_height: None,
        }
    }

    /// One shallow valley between two level banks. Even the bent way
    /// has to cross it, though none of its waypoints lies in it.
    fn valley() -> (CollisionWorld, MeshNavigator) {
        let mut ground = Vec::new();
        for (x, y, end, finish) in [
            (-48., 0., -16., 0.),
            (-16., 0., 0., -10.),
            (0., -10., 16., 0.),
            (16., 0., 48., 0.),
        ] {
            ground.extend(super::quad(
                [x, y, -24.],
                [x, y, 24.],
                [end, finish, 24.],
                [end, finish, -24.],
            ));
        }
        zone(&ground)
    }

    #[test]
    fn the_cost_of_a_grid_bend_includes_the_valley_before_it() {
        let (world, _) = valley();
        for sign in [-1., 1.] {
            let start = Vec3::X * (-36. * sign);
            let goal = -start;
            let corner = Vec3::new(20. * sign, 0., 4.);
            assert!(crate::movement::path::clear_leg(&world, start, goal, 6.));
            assert_eq!(
                crate::movement::path::straighten(&world, start, &[corner, goal], 6.),
                [goal]
            );
        }
    }

    #[test]
    fn the_cost_of_a_mesh_bend_includes_the_valley_before_it() {
        let (_, planner) = valley();
        let mesh = planner.mesh();
        let areas = super::super::route::Areas::default();
        for sign in [-1., 1.] {
            let start = Vec3::X * (-36. * sign);
            let goal = -start;
            let corner = Vec3::new(20. * sign, 0., 4.);
            assert!(super::super::route::straight(mesh, start, goal).is_some());
            assert_eq!(
                super::super::navigator::straightened(mesh, &areas, start, vec![corner, goal]),
                [goal]
            );
        }
    }

    #[test]
    fn a_level_crossing_can_beat_two_short_steep_slopes() {
        // The slope changes at the test mesh's tile boundaries, so a
        // polygon cannot average a steep face with either level bank.
        let start = Vec3::new(-32., 0., 0.);
        let goal = Vec3::new(32., 0., 0.);
        for (depth, bridge, take_bridge) in
            [(24., true, true), (4., true, false), (24., false, false)]
        {
            let mut ground = Vec::new();
            for (x, y, end, finish, width) in [
                (-48., 0., -16., 0., 46.),
                (-16., 0., 0., -depth, 10.),
                (0., -depth, 16., 0., 10.),
                (16., 0., 48., 0., 46.),
            ] {
                ground.extend(super::quad(
                    [x, y, -16.],
                    [x, y, width],
                    [end, finish, width],
                    [end, finish, -16.],
                ));
            }
            if bridge {
                ground.extend(super::quad(
                    [-16., 0., 30.],
                    [-16., 0., 46.],
                    [16., 0., 46.],
                    [16., 0., 30.],
                ));
            }
            let (world, mesh) = zone(&ground);
            let mut search = mesh.search(request(start, goal, Vec::new()));
            let path = found(run(&mut *search, &world, 64).0);
            assert_eq!(mesh_planned(&*search).2, None);
            assert_eq!(
                path.iter().any(|p| p.z >= 30.),
                take_bridge,
                "depth {depth} bridge {bridge}: {path:?}"
            );
        }
    }

    fn split_floor(gap: f32, rise: f32) -> NavMesh {
        let rectangle = |low, high, y| super::Polygon {
            vertices: vec![
                Vec3::new(low, y, -12.0),
                Vec3::new(high, y, -12.0),
                Vec3::new(high, y, 12.0),
                Vec3::new(low, y, 12.0),
            ],
            links: Vec::new(),
            fits: Fits::ALL,
        };
        NavMesh::from_parts(
            vec![
                rectangle(-24.0, -gap / 2.0, 0.0),
                rectangle(gap / 2.0, 24.0, rise),
            ],
            Vec::new(),
            Vec::new(),
        )
    }

    /// `mesh` with its pieces joined by the walks a build finds in `world`.
    fn joined(mesh: NavMesh, world: &CollisionWorld) -> NavMesh {
        let (seams, refused) = super::seams::links(&mesh, world, [6.0; 3], 2, &|| false).unwrap();
        assert_eq!(refused, 0);
        NavMesh::from_parts(mesh.polygons, seams, Vec::new())
    }

    #[test]
    fn walkable_ground_across_an_eroded_strip_stays_on_the_mesh_in_both_directions() {
        let world = CollisionWorld::new(floor(0.0, -25.0, 25.0)).unwrap();
        let mesh = MeshNavigator::new(Arc::new(joined(split_floor(2.0, 0.0), &world)));
        for x in [-18.0, 18.0] {
            let start = Vec3::X * x;
            let goal = -start;
            let mut search = mesh.search(request(start, goal, Vec::new()));
            let path = found(run(&mut *search, &world, 64).0);
            assert!(path.last().unwrap().distance(goal) < 1.0);
            assert_eq!(mesh_planned(&*search).2, None);
        }
    }

    #[test]
    fn ordinary_ground_links_require_support_headroom_and_an_unobstructed_walk() {
        let ground = floor(0.0, -25.0, 25.0);
        let crosses = |gap: f32, rise: f32, world: &CollisionWorld| {
            joined(split_floor(gap, rise), world).connected(0, 1)
        };
        let world = CollisionWorld::new(ground.clone()).unwrap();
        assert!(crosses(2.0, 0.0, &world));
        assert!(!crosses(8.0, 0.0, &world));
        assert!(!crosses(2.0, 12.0, &world));
        let pit = CollisionWorld::new(floor(-30.0, -25.0, 25.0)).unwrap();
        assert!(!crosses(2.0, 0.0, &pit));
        let wall = block([-0.25, 0.0, -25.0], [0.25, 9.0, 25.0]);
        let blocked = CollisionWorld::new([ground.clone(), wall.clone()].concat()).unwrap();
        assert!(!crosses(2.0, 0.0, &blocked));
        let ceiling = block([-8.0, 3.0, -25.0], [8.0, 5.0, 25.0]);
        let low_room = CollisionWorld::new([ground, ceiling].concat()).unwrap();
        assert!(!crosses(2.0, 0.0, &low_room));
    }

    #[test]
    fn a_strip_under_a_door_is_crossed_only_by_a_route_that_opens_it() {
        let mut world = CollisionWorld::new(floor(0.0, -25.0, 25.0)).unwrap();
        let mesh = MeshNavigator::new(Arc::new(joined(split_floor(2.0, 0.0), &world)));
        let door = CollisionMesh::new(block([-0.25, 0.0, -25.0], [0.25, 9.0, 25.0])).unwrap();
        world.set_door_obstacles(vec![(7, Arc::new(door))]);
        for (doors, opens) in [(vec![], false), (vec![7], true)] {
            let mut search = mesh.search(request(Vec3::X * -18.0, Vec3::X * 18.0, doors));
            let (progress, _) = run(&mut *search, &world, 64);
            assert_eq!(matches!(progress, PathProgress::Found(_)), opens);
        }
    }

    /// Four floors in a row, each a strip apart from the next: a route over
    /// all of them crosses pieces neither its start nor its goal lies on.
    #[test]
    fn a_route_crosses_as_many_strips_as_lie_on_its_way() {
        let world = CollisionWorld::new(floor(0.0, -50.0, 50.0)).unwrap();
        let mesh = split_floor(2.0, 0.0);
        let mut polygons = mesh.polygons;
        for i in 0..2 {
            let mut next = polygons[i].clone();
            for corner in &mut next.vertices {
                corner.z += 26.0;
            }
            polygons.push(next);
        }
        // Only the far pair is joined across x = 0.
        for corner in &mut polygons[1].vertices {
            corner.x += 8.0;
        }
        let mesh = joined(
            NavMesh::from_parts(polygons, Vec::new(), Vec::new()),
            &world,
        );
        assert_eq!(mesh.island_count(), 1);
        let mesh = MeshNavigator::new(Arc::new(mesh));
        let (start, goal) = (Vec3::X * -18.0, Vec3::X * 20.0);
        let mut search = mesh.search(request(start, goal, Vec::new()));
        let path = found(run(&mut *search, &world, 64).0);
        assert!(path.last().unwrap().distance(goal) < 1.0);
        assert_eq!(mesh_planned(&*search).2, None);
    }

    /// A leg that climbs as it nears a wall ends too high over the wall's foot
    /// to count it, and only its middle is near: the corner that would keep
    /// the middle clear is where the leg begins. It gets none, where it was
    /// given that same corner over and over without end.
    #[test]
    fn a_leg_that_climbs_to_a_wall_is_given_no_corner_where_it_begins() {
        let corner = |x: f32, z: f32| Vec3::new(x, 0.0, z);
        let vertices = vec![
            corner(-20.0, 0.0),
            corner(20.0, 0.0),
            corner(20.0, 40.0),
            corner(-20.0, 40.0),
        ];
        let floor = super::Polygon {
            vertices,
            links: Vec::new(),
            fits: Fits::ALL,
        };
        let mesh = NavMesh::from_parts(vec![floor], Vec::new(), Vec::new());
        let (from, to) = (corner(0.0, 2.0), Vec3::new(0.0, 1.5, 0.5));
        let mut new = Vec::new();
        let way = super::super::navigator::rounded(
            &mesh,
            &super::super::route::Areas::default(),
            from,
            vec![to],
            &mut new,
        );
        assert_eq!((way, new), (vec![to], Vec::new()));
    }

    /// Two rooms joined by a doorway 10 wide, with a sill `sill` high across
    /// it. The sill has no top: the floor of the far room starts 2 further
    /// on, 1.0 up, and the ground under the near room runs on until there.
    fn sill_in_a_doorway(sill: f32) -> Vec<[[f32; 3]; 3]> {
        let ground = |y, low, high| {
            super::quad(
                [low, y, -20.0],
                [low, y, 20.0],
                [high, y, 20.0],
                [high, y, -20.0],
            )
        };
        let upright = |bottom: f32, top: f32, low: f32, high: f32| {
            [
                super::quad(
                    [0.0, bottom, low],
                    [0.0, bottom, high],
                    [0.0, top, high],
                    [0.0, top, low],
                ),
                super::quad(
                    [0.0, bottom, low],
                    [0.0, top, low],
                    [0.0, top, high],
                    [0.0, bottom, high],
                ),
            ]
            .concat()
        };
        [
            ground(0.0, -20.0, 2.0).to_vec(),
            ground(1.0, 2.0, 20.0).to_vec(),
            upright(0.0, sill, -5.0, 5.0),
            upright(11.0, 20.0, -5.0, 5.0),
            upright(0.0, 20.0, -20.0, -5.0),
            upright(0.0, 20.0, 5.0, 20.0),
        ]
        .concat()
    }

    /// The raise a program gives its walking body.
    const RAISED: f32 = 1.9;

    #[test]
    fn a_route_steps_over_a_sill_with_no_top_as_the_raised_body_does() {
        let start = Vec3::new(-12.0, 0.0, 0.0);
        let goal = Vec3::new(12.0, 1.0, 0.0);
        let (world, mesh) = zone(&sill_in_a_doorway(1.0));
        for (start, goal) in [(start, goal), (goal, start)] {
            let mut search = mesh.search(request(start, goal, Vec::new()));
            let (progress, _) = run(&mut *search, &world, 64);
            assert!(
                !matches!(progress, PathProgress::Found(_)) || mesh_planned(&*search).2.is_some(),
                "a capsule that starts under the sill's top walks through it"
            );

            let raised = world.clone().with_low_clearance(RAISED);
            let mut search = mesh.search(request(start, goal, Vec::new()));
            let path = found(run(&mut *search, &raised, 64).0);
            assert!(path.last().unwrap().distance(goal) <= 1.5, "{path:?}");
            assert_eq!(mesh_planned(&*search).2, None);
        }
    }

    #[test]
    fn a_sill_over_the_raised_body_s_base_still_closes_a_doorway() {
        let (world, _) = zone(&sill_in_a_doorway(2.5));
        let raised = world.with_low_clearance(RAISED);
        assert!(!joined(split_floor(4.0, 1.0), &raised).connected(0, 1));
        let (low, _) = zone(&sill_in_a_doorway(1.0));
        let raised = low.with_low_clearance(RAISED);
        assert!(joined(split_floor(4.0, 1.0), &raised).connected(0, 1));
    }

    /// Runs `search` to its end, `budget` at a time; what it found, and the
    /// most work any one call did.
    fn run(
        search: &mut dyn RouteSearch,
        world: &CollisionWorld,
        budget: usize,
    ) -> (PathProgress, usize) {
        let mut most = 0;
        for _ in 0..100_000 {
            let before = search.searched().0;
            let progress = search.advance(world, budget);
            most = most.max(search.searched().0 - before);
            if progress != PathProgress::Searching {
                return (progress, most);
            }
        }
        panic!("the search never ended");
    }

    fn found(progress: PathProgress) -> Vec<Vec3> {
        match progress {
            PathProgress::Found(path) => path,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_way_for_the_walker_s_own_body_goes_round_a_gap_too_narrow_for_it() {
        // Two ways through a wall, the near one three wide.
        let mut ground = floor(0.0, -30.0, 30.0);
        ground.extend(block([-1.0, 0.0, -30.0], [1.0, 12.0, -1.5]));
        ground.extend(block([-1.0, 0.0, 1.5], [1.0, 12.0, 14.0]));
        let (world, mesh) = zone(&ground);
        let (start, goal) = (Vec3::X * -9.0, Vec3::X * 9.0);
        let widest = |body: Option<BodySphere>| {
            let mut search = mesh.search(SearchRequest {
                body,
                ..request(start, goal, Vec::new())
            });
            let path = found(run(&mut *search, &world, 4096).0);
            path.iter().map(|at| at.z).fold(0.0, f32::max)
        };
        let body = |radius: f32| BodySphere::new(radius, 3.0, 1.9);
        assert!(widest(None) < 1.5);
        assert!(widest(body(1.3)) < 1.5);
        assert!(widest(body(1.8)) > 14.0);
    }

    fn length(start: Vec3, path: &[Vec3]) -> f32 {
        std::iter::once(start)
            .chain(path.iter().copied())
            .collect::<Vec<_>>()
            .windows(2)
            .map(|pair| pair[0].distance(pair[1]))
            .sum()
    }

    fn mesh_planned(search: &dyn RouteSearch) -> (usize, usize, Option<Fallback>) {
        match search.planned() {
            Planned::Mesh {
                legs,
                repaired,
                fallback,
                ..
            } => (legs, repaired.len(), fallback),
            Planned::Grid => panic!("the grid planned"),
        }
    }

    /// A wall across z = 0, ten high and a unit thick, from x = -40 to x = 20.
    fn wall_to(end: f32) -> Vec<[[f32; 3]; 3]> {
        block([-40.0, 0.0, -0.5], [end, 10.0, 0.5])
    }

    #[test]
    fn a_route_goes_straight_over_open_floor() {
        let (world, mesh) = zone(&floor(0.0, -40.0, 40.0));
        let (start, goal) = (Vec3::new(-30.0, 0.0, -30.0), Vec3::new(30.0, 0.0, 30.0));
        let mut search = mesh.search(request(start, goal, Vec::new()));
        let path = found(run(&mut *search, &world, 256).0);
        assert!(
            length(start, &path) <= start.distance(goal) * 1.01,
            "{path:?}"
        );
        assert!(path.last().unwrap().distance(goal) < 0.3, "{path:?}");
        assert_eq!(mesh_planned(&*search), (1, 0, None));
    }

    /// Every way a fixture can lie on the tests' 16-unit world grid, in
    /// steps of 2 across and along.
    fn tilings() -> impl Iterator<Item = Vec3> {
        (0..8_u8).flat_map(|x| {
            (0..8_u8).map(move |z| Vec3::new(f32::from(2 * x), 0.0, f32::from(2 * z)))
        })
    }

    /// The way from one side of a wall to the other round its end at x = 20,
    /// with the whole floor and wall moved by `by`: the path, the nearest
    /// any leg comes to the wall end's corners, and the mesh's plan.
    fn round_a_wall_s_end(by: Vec3) -> (Vec<Vec3>, f32, (usize, usize, Option<Fallback>)) {
        let moved = |t: [[f32; 3]; 3]| t.map(|p| (Vec3::from_array(p) + by).to_array());
        let mut triangles: Vec<_> = floor(0.0, -40.0, 40.0).into_iter().map(moved).collect();
        triangles.extend(wall_to(20.0).into_iter().map(moved));
        let (world, mesh) = zone(&triangles);
        let (start, goal) = (
            Vec3::new(0.0, 0.0, -20.0) + by,
            Vec3::new(0.0, 0.0, 20.0) + by,
        );
        let mut search = mesh.search(request(start, goal, Vec::new()));
        let path = found(run(&mut *search, &world, 256).0);
        assert!(
            path.iter().any(|p| p.x > 20.0 + by.x),
            "round the end: {path:?}"
        );
        let flat = |v: Vec3| Vec2::new(v.x, v.z);
        let legs: Vec<Vec3> = std::iter::once(start).chain(path.iter().copied()).collect();
        let nearest = [Vec2::new(20.0, -0.5), Vec2::new(20.0, 0.5)]
            .into_iter()
            .map(|corner| corner + flat(by))
            .flat_map(|corner| {
                legs.windows(2).map(move |pair| {
                    let (a, b) = (flat(pair[0]), flat(pair[1]));
                    let t = ((corner - a).dot(b - a) / (b - a).length_squared()).clamp(0.0, 1.0);
                    corner.distance(a.lerp(b, t))
                })
            })
            .fold(f32::MAX, f32::min);
        (path, nearest, mesh_planned(&*search))
    }

    #[test]
    fn a_route_turns_at_a_wall_s_end_with_room_to_spare() {
        // Moved so the floor's low corner lies on the world grid. Every
        // other tiling is the next test's.
        let (path, nearest, (legs, repaired, fallback)) =
            round_a_wall_s_end(Vec3::new(8.0, 0.0, 0.0));
        // Round the wall's end, every leg a clearance clear of its corners
        // (a little less where a leg cuts between two corners of the way).
        assert!(nearest >= CLEARANCE - 0.25, "{nearest}: {path:?}");
        assert!(
            legs >= 2 && repaired == 0 && fallback.is_none(),
            "{legs} {repaired} {fallback:?}"
        );
    }

    /// How the floor is cut into tiles must not bring a route nearer a
    /// wall's end: every leg keeps the room in all 64 tilings (1.90 to 2.68
    /// when this was written). It didn't once: a corner where tiles only
    /// meet kept its place within the room of the wall's end, the corridor
    /// ran along the wall where the cut left slivers there, and the legs
    /// between a corner's two sides cut inside the arc round it, for 0.88
    /// to 2.50.
    #[test]
    fn a_route_round_a_wall_s_end_keeps_its_room_however_the_tiles_fall() {
        for by in tilings() {
            let (path, nearest, (_, repaired, fallback)) = round_a_wall_s_end(by);
            assert!(
                nearest >= CLEARANCE - 0.25,
                "{nearest} moved {by}: {path:?}"
            );
            assert_eq!((repaired, fallback), (0, None), "moved {by}: {path:?}");
        }
    }

    #[test]
    fn a_doorway_is_crossed_through_its_middle_however_wide() {
        // Doorways of 8 and of 3 at x = 0 in a wall across z = 0; 3 is
        // narrower than twice the clearance.
        for gap in [8.0_f32, 3.0] {
            let mut triangles = floor(0.0, -30.0, 30.0);
            triangles.extend(block([-30.0, 0.0, -0.5], [-gap / 2.0, 10.0, 0.5]));
            triangles.extend(block([gap / 2.0, 0.0, -0.5], [30.0, 10.0, 0.5]));
            let (world, mesh) = zone(&triangles);
            let (start, goal) = (Vec3::new(-10.0, 0.0, -15.0), Vec3::new(10.0, 0.0, 15.0));
            let mut search = mesh.search(request(start, goal, Vec::new()));
            let path = found(run(&mut *search, &world, 256).0);
            // Where the path crosses the wall's line.
            let mut previous = start;
            let crossed = path
                .iter()
                .find_map(|&p| {
                    let at = (previous.z < 0.0 && p.z >= 0.0)
                        .then(|| previous.lerp(p, -previous.z / (p.z - previous.z)).x);
                    previous = p;
                    at
                })
                .expect("through the doorway");
            let room = (gap / 2.0 - CLEARANCE).max(0.0) + 0.5;
            assert!(
                crossed.abs() <= room,
                "gap {gap}: crossed at x = {crossed}, {path:?}"
            );
            assert_eq!(mesh_planned(&*search).2, None, "gap {gap}");
        }
    }

    /// A room 60 across with a wall across z = 0 and a doorway at
    /// 10 < x < 14 shut by door 7, the doorway the one way through.
    fn walled_room() -> (CollisionWorld, MeshNavigator) {
        walled_room_moved(Vec3::ZERO)
    }

    /// [`walled_room`], moved by `by`.
    fn walled_room_moved(by: Vec3) -> (CollisionWorld, MeshNavigator) {
        let moved = |t: [[f32; 3]; 3]| t.map(|p| (Vec3::from_array(p) + by).to_array());
        let mut triangles: Vec<_> = floor(0.0, -30.0, 30.0).into_iter().map(moved).collect();
        triangles.extend(
            block([-30.0, 0.0, -0.5], [10.0, 10.0, 0.5])
                .into_iter()
                .map(moved),
        );
        triangles.extend(
            block([14.0, 0.0, -0.5], [30.0, 10.0, 0.5])
                .into_iter()
                .map(moved),
        );
        let (mut world, mesh) = zone(&triangles);
        let door = CollisionMesh::new(
            block([10.0, 0.0, -0.25], [14.0, 10.0, 0.25])
                .into_iter()
                .map(moved)
                .collect::<Vec<_>>(),
        )
        .unwrap();
        world.set_door_obstacles(vec![(7, Arc::new(door))]);
        (world, mesh)
    }

    #[test]
    fn a_door_that_can_t_be_opened_closes_only_its_doorway() {
        let (world, mesh) = walled_room();
        // Across the room beside the door: routed on the mesh, past the door.
        let (start, goal) = (Vec3::new(-20.0, 0.0, -5.0), Vec3::new(25.0, 0.0, -3.0));
        let mut search = mesh.search(request(start, goal, Vec::new()));
        let path = found(run(&mut *search, &world, 256).0);
        assert!(
            length(start, &path) < start.distance(goal) * 1.05,
            "{path:?}"
        );
        assert_eq!(mesh_planned(&*search).2, None);
        // Through the door: no corridor past it, so the grid finds no way.
        let through = request(
            Vec3::new(12.0, 0.0, -10.0),
            Vec3::new(12.0, 0.0, 10.0),
            Vec::new(),
        );
        let mut search = mesh.search(through);
        assert_eq!(run(&mut *search, &world, 256).0, PathProgress::Failed);
        assert_eq!(mesh_planned(&*search).2, Some(Fallback::NoCorridor));
    }

    #[test]
    fn a_door_that_can_be_opened_costs_its_toll_only_through_its_doorway() {
        // Moved so the floor's low corner lies on the world grid: the tiling
        // this test was written on. Where the crossing ends under other
        // tilings is the seam test's.
        let by = Vec3::new(14.0, 0.0, 14.0);
        let (world, mesh) = walled_room_moved(by);
        // Beside the door, the toll changes nothing.
        let (start, goal) = (
            Vec3::new(-20.0, 0.0, -5.0) + by,
            Vec3::new(25.0, 0.0, -3.0) + by,
        );
        let mut search = mesh.search(request(start, goal, vec![7]));
        let path = found(run(&mut *search, &world, 256).0);
        assert!(
            length(start, &path) < start.distance(goal) * 1.05,
            "{path:?}"
        );
        assert!(search.passages().iter().all(Option::is_none));
        // Through it: one step crosses the door, from a cell short of it.
        let (start, goal) = (
            Vec3::new(12.0, 0.0, -10.0) + by,
            Vec3::new(12.0, 0.0, 10.0) + by,
        );
        let mut search = mesh.search(request(start, goal, vec![7]));
        let path = found(run(&mut *search, &world, 256).0);
        let doors = search.passages();
        let crossing = doors
            .iter()
            .position(|door| *door == Some(Passage::Door(7)))
            .expect("door 7");
        assert_eq!(doors.iter().flatten().count(), 1, "{doors:?}");
        let before = if crossing == 0 {
            start
        } else {
            path[crossing - 1]
        };
        assert!(before.z <= by.z - 1.5, "{path:?}");
        assert!(path[crossing].z > by.z, "{path:?}");
        // A way round as long as the toll loses to the door.
        let mut triangles = floor(0.0, -30.0, 30.0);
        triangles.extend(block([-30.0, 0.0, -0.5], [10.0, 10.0, 0.5]));
        triangles.extend(block([14.0, 0.0, -0.5], [16.0, 10.0, 0.5]));
        triangles.extend(block([22.0, 0.0, -0.5], [30.0, 10.0, 0.5]));
        let (mut world, mesh) = zone(&triangles);
        let door = CollisionMesh::new(block([10.0, 0.0, -0.25], [14.0, 10.0, 0.25])).unwrap();
        world.set_door_obstacles(vec![(7, Arc::new(door))]);
        let mut search = mesh.search(request(start, goal, vec![7]));
        let path = found(run(&mut *search, &world, 256).0);
        let round = length(start, &path);
        // Through the gap at 16 < x < 22 is longer by less than the toll.
        assert!(round - start.distance(goal) < DOOR_TOLL, "{round}");
        assert!(search.passages().iter().all(Option::is_none), "{path:?}");
    }

    /// A known defect, pinned so it can't get worse: a doorway narrower
    /// than twice the route's room is crossed at the roomiest point of each
    /// edge in it, and which edges lie in it depends on how the tiles fall,
    /// so where the step that crosses the door ends does too: from 0.38
    /// short of the door's line to the goal itself over the 64 tilings, on
    /// or short of the line in 23. The door is still crossed once, its toll
    /// paid, and the goal reached.
    #[test]
    fn a_door_is_crossed_once_to_the_far_side_however_the_tiles_fall() {
        for by in tilings() {
            let (world, mesh) = walled_room_moved(by);
            let (start, goal) = (
                Vec3::new(12.0, 0.0, -10.0) + by,
                Vec3::new(12.0, 0.0, 10.0) + by,
            );
            let mut search = mesh.search(request(start, goal, vec![7]));
            let path = found(run(&mut *search, &world, 256).0);
            let doors = search.passages();
            assert_eq!(
                doors.iter().flatten().collect::<Vec<_>>(),
                [&Passage::Door(7)],
                "moved {by}: {doors:?}"
            );
            let crossing = doors
                .iter()
                .position(|door| *door == Some(Passage::Door(7)))
                .unwrap();
            let before = if crossing == 0 {
                start
            } else {
                path[crossing - 1]
            };
            assert!(before.z <= by.z - 1.5, "moved {by}: {path:?}");
            assert!(path[crossing].z >= by.z - 0.4, "moved {by}: {path:?}");
            assert!(
                path.last().unwrap().distance(goal) < 1.0,
                "moved {by}: {path:?}"
            );
        }
    }

    /// The stand-in for the probe's Thurgadin stretch (EQ x -21..-44 at
    /// y -377): a corner the mesh doesn't know is there, beside a leg it
    /// gives. In the zone the cause was the mesh's voxel-rounded walls; here
    /// it is a post standing in the world but left out of the mesh. Either
    /// way the leg fails the walker's edge tests, and a short grid search
    /// replaces that leg only.
    fn post_beside_the_way() -> (CollisionWorld, MeshNavigator) {
        let mut triangles = floor(0.0, -40.0, 40.0);
        triangles.extend(wall_to(20.0));
        let (mut world, mesh) = zone(&triangles);
        let post = CollisionMesh::new(block([16.5, 0.0, -7.0], [17.5, 10.0, -6.0])).unwrap();
        world.set_obstacles(vec![Arc::new(post)]);
        (world, mesh)
    }

    /// Open floor, a post the mesh doesn't know beside the shaped way's
    /// first leg, which is repaired, and a second shaped leg that ends at
    /// `second` in a world with `solid` added: the search's path and plan.
    fn shaped_then_plain(second: Vec3, solid: Option<Vec<[[f32; 3]; 3]>>) -> (Vec<Vec3>, Planned) {
        let (mut world, mesh) = zone(&floor(0.0, -40.0, 40.0));
        let post = block([9.5, 0.0, -15.5], [10.5, 10.0, -14.5]);
        let solids = std::iter::once(post)
            .chain(solid)
            .map(|triangles| Arc::new(CollisionMesh::new(triangles).unwrap()))
            .collect();
        world.set_obstacles(solids);
        let (start, goal) = (Vec3::new(0.0, 0.0, -20.0), Vec3::new(0.0, 0.0, 20.0));
        let shaped = [Vec3::new(20.0, 0.0, -10.0), second];
        let mut search = mesh.search_with_legs(request(start, goal, Vec::new()), &shaped);
        let path = found(run(&mut *search, &world, 256).0);
        assert_eq!(path, [goal]);
        (path, search.planned())
    }

    #[test]
    fn a_shaped_leg_no_repair_mends_gives_way_to_the_funnel_s_own_legs() {
        // The second leg ends inside a solid the mesh doesn't know: the
        // walk stops short, no repair can end there, and the funnel's own
        // legs, straight to the goal, are checked from the start in its
        // place. Nothing of the shaped way's is left, its first leg's
        // repair included.
        let solid = block([17.0, 0.0, -3.0], [23.0, 10.0, 3.0]);
        let (path, planned) = shaped_then_plain(Vec3::new(20.0, 0.0, 0.0), Some(solid));
        let Planned::Mesh {
            legs,
            repaired,
            fallback,
            refused,
            ..
        } = planned
        else {
            panic!("the grid planned");
        };
        assert_eq!((refused.walk, refused.height), (2, 0), "{refused:?}");
        assert_eq!((legs, repaired.len(), fallback), (1, 0, None), "{path:?}");
    }

    #[test]
    fn a_shaped_leg_that_ends_off_the_floor_gives_way_without_a_repair() {
        // The second leg ends far under the floor: the walk gets there and
        // the floor isn't where the leg's end is, so the funnel's own legs
        // come at once.
        let (path, planned) = shaped_then_plain(Vec3::new(20.0, -30.0, 0.0), None);
        let Planned::Mesh {
            legs,
            repaired,
            fallback,
            refused,
            ..
        } = planned
        else {
            panic!("the grid planned");
        };
        assert_eq!((refused.walk, refused.height), (1, 1), "{refused:?}");
        assert_eq!((legs, repaired.len(), fallback), (1, 0, None), "{path:?}");
    }

    #[test]
    fn a_leg_the_mesh_gets_wrong_is_repaired_by_a_short_grid_search() {
        let (world, mesh) = post_beside_the_way();
        let (start, goal) = (Vec3::new(0.0, 0.0, -20.0), Vec3::new(0.0, 0.0, 20.0));
        let mut search = mesh.search(request(start, goal, Vec::new()));
        let path = found(run(&mut *search, &world, 256).0);
        let (legs, repaired, fallback) = mesh_planned(&*search);
        assert_eq!((repaired, fallback), (1, None), "{legs} legs: {path:?}");
        // The repaired route is walkable from end to end.
        let mut feet = start;
        for &next in &path {
            let to = Vec2::new(next.x, next.z);
            feet = crate::movement::path::walk(&world, feet, to, 6.0)
                .unwrap_or_else(|| panic!("{feet} to {next} in {path:?}"));
        }
        assert!(feet.distance(goal) < 1.5, "{feet}");
    }

    /// The most a leg's check costs in the wall's zones: its length in grid
    /// cells, plus one, for legs under 28 long from the start round the
    /// wall's end.
    const ONE_LEG: usize = 15;

    fn mesh_refused(search: &dyn RouteSearch) -> Refusals {
        match search.planned() {
            Planned::Mesh { refused, .. } => refused,
            Planned::Grid => panic!("the grid planned"),
        }
    }

    #[test]
    fn a_leg_ends_on_the_floor_where_the_mesh_lies_under_it() {
        // The mesh's floor 2.5 under the world's, more than a step, as the
        // mesh's surface sinks under a sloped floor; the wall's end makes a
        // corner the route turns at, a mesh point.
        let mut low = floor(0.0, -40.0, 40.0);
        low.extend(wall_to(20.0));
        let (_, mesh) = zone(&low);
        let mut high = floor(2.5, -40.0, 40.0);
        high.extend(block([-40.0, 2.5, -0.5], [20.0, 12.5, 0.5]));
        let world = CollisionWorld::new(high).unwrap();
        let (start, goal) = (Vec3::new(0.0, 2.5, -20.0), Vec3::new(0.0, 2.5, 20.0));
        let mut search = mesh.search(request(start, goal, Vec::new()));
        let path = found(run(&mut *search, &world, 256).0);
        let (_, repaired, fallback) = mesh_planned(&*search);
        assert_eq!((repaired, fallback), (0, None), "{path:?}");
        assert_eq!(mesh_refused(&*search), Refusals::default());
        assert!(
            path.iter().all(|feet| (feet.y - 2.5).abs() < 0.01),
            "{path:?}"
        );
    }

    #[test]
    fn a_long_refused_leg_is_cut_and_only_its_refused_piece_repaired() {
        // Open floor the mesh sees clear, with a post in the world alone
        // halfway along the way.
        let (world, mesh) = {
            let (mut world, mesh) = zone(&floor(0.0, -150.0, 150.0));
            let post = CollisionMesh::new(block([-0.5, 0.0, 9.5], [0.5, 10.0, 10.5])).unwrap();
            world.set_obstacles(vec![Arc::new(post)]);
            (world, mesh)
        };
        let (start, goal) = (Vec3::new(0.0, 0.0, -140.0), Vec3::new(0.0, 0.0, 140.0));
        let mut search = mesh.search(request(start, goal, Vec::new()));
        let path = found(run(&mut *search, &world, 256).0);
        let Planned::Mesh {
            legs,
            pieces,
            cut,
            clear,
            drops,
            repaired,
            fallback,
            refused,
            ..
        } = search.planned()
        else {
            panic!("the grid planned");
        };
        assert_eq!((legs, fallback), (1, None), "{path:?}");
        // The leg, 280 across, cut once into five pieces; only the piece by
        // the post refused, and the counts by outcome add up to the pieces.
        assert_eq!((cut, pieces), (1, 5));
        assert_eq!(
            refused,
            Refusals {
                walk: 1,
                ..Refusals::default()
            }
        );
        assert!(
            clear + drops + repaired.len() <= pieces,
            "{clear} {drops} {repaired:?}"
        );
        let [(from, to)] = repaired[..] else {
            panic!("{repaired:?}");
        };
        assert!(Vec2::new(to.x - from.x, to.z - from.z).length() <= 64.0 + 1.0);
        assert!(from.z < 10.0 && to.z > 10.0, "{from} {to}");
        assert!(path.last().unwrap().distance(goal) < 1.5, "{path:?}");
    }

    #[test]
    fn a_cut_leg_s_pieces_end_on_the_corridor_s_floor_not_its_straight_line() {
        // A ridge 20 high across the way, the straight line between its feet
        // far under its top, with a post in the world alone on its slope.
        let ridge = [(-150.0, 0.0), (0.0, 20.0), (150.0, 0.0)];
        let triangles: Vec<_> = ridge
            .windows(2)
            .flat_map(|pair| {
                let ((z0, y0), (z1, y1)) = (pair[0], pair[1]);
                super::quad(
                    [-40.0, y0, z0],
                    [-40.0, y1, z1],
                    [40.0, y1, z1],
                    [40.0, y0, z0],
                )
            })
            .collect();
        let (mut world, mesh) = zone(&triangles);
        let post = CollisionMesh::new(block([-0.5, 0.0, 29.5], [0.5, 30.0, 30.5])).unwrap();
        world.set_obstacles(vec![Arc::new(post)]);
        let (start, goal) = (Vec3::new(0.0, 0.0, -140.0), Vec3::new(0.0, 0.0, 140.0));
        let mut search = mesh.search(request(start, goal, Vec::new()));
        let path = found(run(&mut *search, &world, 256).0);
        let (_, repaired, fallback) = mesh_planned(&*search);
        assert_eq!((repaired, fallback), (1, None), "{path:?}");
        assert!(matches!(search.planned(), Planned::Mesh { cut: 1, .. }));
        assert!(path.iter().any(|feet| feet.y > 15.0), "{path:?}");
    }

    /// A mesh built over a rise `high` in the middle of the way, its ramps
    /// 30 long, and a world whose floor is flat under it: the mesh off the
    /// floor there by more than its lift reaches, as a polygon's corners can
    /// lie off curved ground.
    fn rise_in_the_mesh_alone(high: f32) -> (CollisionWorld, MeshNavigator) {
        let ground = [
            (-150.0, 0.0),
            (-70.0, 0.0),
            (-40.0, high),
            (40.0, high),
            (70.0, 0.0),
            (150.0, 0.0),
        ];
        let triangles: Vec<_> = ground
            .windows(2)
            .flat_map(|pair| {
                let ((z0, y0), (z1, y1)) = (pair[0], pair[1]);
                super::quad(
                    [-40.0, y0, z0],
                    [-40.0, y1, z1],
                    [40.0, y1, z1],
                    [40.0, y0, z0],
                )
            })
            .collect();
        let (_, mesh) = zone(&triangles);
        (
            CollisionWorld::new(floor(0.0, -150.0, 150.0)).unwrap(),
            mesh,
        )
    }

    #[test]
    fn a_piece_partway_along_ends_on_the_floor_its_walk_reached_under_the_corridor() {
        let (world, mesh) = rise_in_the_mesh_alone(7.0);
        let (start, goal) = (Vec3::new(0.0, 0.0, -140.0), Vec3::new(0.0, 0.0, 140.0));
        let mut search = mesh.search(request(start, goal, Vec::new()));
        let path = found(run(&mut *search, &world, 256).0);
        let Planned::Mesh {
            pieces,
            loose,
            repaired,
            fallback,
            refused,
            ..
        } = search.planned()
        else {
            panic!("the grid planned");
        };
        assert_eq!((repaired.len(), fallback), (0, None), "{repaired:?}");
        assert_eq!(refused, Refusals::default());
        // The pieces ending on the rise stood on the walked floor.
        assert!(loose >= 1 && loose < pieces, "{loose} of {pieces}");
        assert!(path.iter().all(|feet| feet.y.abs() < 0.01), "{path:?}");
    }

    #[test]
    fn a_piece_s_walk_with_no_corridor_within_reach_over_it_is_still_refused() {
        // The rise 14 high: the walked floor lies farther under the corridor
        // than a search's own end may stand off.
        let (world, mesh) = rise_in_the_mesh_alone(14.0);
        let (start, goal) = (Vec3::new(0.0, 0.0, -140.0), Vec3::new(0.0, 0.0, 140.0));
        let mut search = mesh.search(request(start, goal, Vec::new()));
        run(&mut *search, &world, 256);
        let Planned::Mesh { loose, refused, .. } = search.planned() else {
            panic!("the grid planned");
        };
        assert_eq!(loose, 0);
        assert!(refused.height >= 1, "{refused:?}");
    }

    #[test]
    fn a_leg_s_own_end_off_the_floor_is_still_refused() {
        let (world, mesh) = rise_in_the_mesh_alone(7.0);
        // The goal 5 over the floor, on the rise's ramp in the mesh: the last
        // piece's end, which stays strict.
        let (start, goal) = (Vec3::new(0.0, 0.0, -140.0), Vec3::new(0.0, 5.0, -45.0));
        let mut search = mesh.search(request(start, goal, Vec::new()));
        found(run(&mut *search, &world, 256).0);
        let Planned::Mesh {
            repaired, refused, ..
        } = search.planned()
        else {
            panic!("the grid planned");
        };
        assert_eq!(refused.height, 1, "{refused:?}");
        assert!(
            matches!(repaired[..], [(_, to)] if to == goal),
            "{repaired:?}"
        );
    }

    /// The most a piece's check costs: a piece's length in grid cells, plus
    /// one, from feet that ended within a hair of the last piece's end.
    const ONE_PIECE: usize = 34;

    #[test]
    fn a_long_leg_s_check_keeps_to_each_call_s_budget_a_piece_at_a_time() {
        let (world, mesh) = zone(&floor(0.0, -150.0, 150.0));
        let (start, goal) = (Vec3::new(0.0, 0.0, -140.0), Vec3::new(0.0, 0.0, 140.0));
        let mut search = mesh.search(request(start, goal, Vec::new()));
        let (progress, most) = run(&mut *search, &world, 16);
        found(progress);
        assert!(most <= 16 + ONE_PIECE, "{most}");
    }

    #[test]
    fn a_repair_and_its_fallback_keep_to_each_call_s_budget() {
        let (world, mesh) = post_beside_the_way();
        let (start, goal) = (Vec3::new(0.0, 0.0, -20.0), Vec3::new(0.0, 0.0, 20.0));
        let mut search = mesh.search(request(start, goal, Vec::new()));
        let (progress, most) = run(&mut *search, &world, 16);
        found(progress);
        assert_eq!(mesh_planned(&*search).1, 1);
        // A call's work is its budget, and at most one leg's check beyond.
        assert!(most <= 16 + ONE_LEG, "{most}");
    }

    #[test]
    fn a_way_the_walker_is_refused_is_passed_by_for_another_over_the_mesh() {
        // Two gaps in a wall: the near one is open in the mesh and filled in
        // the world, with no way round it a short search finds.
        let mut triangles = floor(0.0, -200.0, 200.0);
        triangles.extend(block([-160.0, 0.0, -0.5], [20.0, 10.0, 0.5]));
        triangles.extend(block([28.0, 0.0, -0.5], [200.0, 10.0, 0.5]));
        let (mut world, mesh) = zone(&triangles);
        let plug = CollisionMesh::new(block([19.0, 0.0, -0.5], [29.0, 10.0, 0.5])).unwrap();
        world.set_obstacles(vec![Arc::new(plug)]);
        let (start, goal) = (Vec3::new(0.0, 0.0, -20.0), Vec3::new(0.0, 0.0, 20.0));
        let mut search = mesh.search(request(start, goal, Vec::new()));
        let path = found(run(&mut *search, &world, 256).0);
        assert!(path.iter().any(|at| at.x < -159.0), "{path:?}");
        let Planned::Mesh {
            again, fallback, ..
        } = search.planned()
        else {
            panic!("the grid planned");
        };
        assert!(again > 0);
        assert_eq!(fallback, None);
    }

    #[test]
    fn a_leg_no_repair_can_mend_hands_the_whole_way_to_the_grid() {
        // The wall's gap filled in the world but open in the mesh.
        let mut triangles = floor(0.0, -40.0, 40.0);
        triangles.extend(wall_to(20.0));
        let (mut world, mesh) = zone(&triangles);
        let plug = CollisionMesh::new(block([20.0, 0.0, -0.5], [40.0, 10.0, 0.5])).unwrap();
        world.set_obstacles(vec![Arc::new(plug)]);
        let (start, goal) = (Vec3::new(0.0, 0.0, -20.0), Vec3::new(0.0, 0.0, 20.0));
        let mut search = mesh.search(request(start, goal, Vec::new()));
        let (progress, most) = run(&mut *search, &world, 64);
        assert_eq!(progress, PathProgress::Failed);
        assert!(matches!(
            mesh_planned(&*search).2,
            Some(Fallback::Leg { .. })
        ));
        assert!(most <= 64 + ONE_LEG, "{most}");
        // The grid's nearest reach stands, for a route that ends as close as it can.
        assert!(
            search
                .closest()
                .is_some_and(|path| path.last().unwrap().z < 0.0)
        );
    }

    #[test]
    fn ends_off_the_mesh_or_on_another_island_go_to_the_grid() {
        let mut triangles = floor(0.0, -20.0, 20.0);
        triangles.extend(floor(25.0, -10.0, 10.0));
        let (world, mesh) = zone(&triangles);
        let start = Vec3::new(-15.0, 0.0, -15.0);
        for (goal, why) in [
            (Vec3::new(0.0, 25.0, 0.0), Fallback::OtherIsland),
            (Vec3::new(0.0, 40.0, 0.0), Fallback::OffMesh),
        ] {
            let mut search = mesh.search(request(start, goal, Vec::new()));
            assert_eq!(run(&mut *search, &world, 256).0, PathProgress::Failed);
            assert_eq!(mesh_planned(&*search), (0, 0, Some(why)));
        }
    }

    #[test]
    fn a_walk_starting_off_the_map_takes_the_first_way_back_to_mapped_ground() {
        // The starting apron is missing from the map. A whole grid search
        // would walk the entire long hall, or hit its limit and give up.
        let world = CollisionWorld::new(floor(0.0, -80.0, 80.0)).unwrap();
        let (_, planner) = zone(&floor(0.0, -60.0, 60.0));
        let start = Vec3::X * -66.0;
        let goal = Vec3::X * 56.0;
        assert!(planner.mesh().locate(start).is_none());
        assert!(planner.mesh().locate(goal).is_some());
        for budget in [1, 23, 256] {
            let mut search = planner.search(request(start, goal, Vec::new()));
            // Even with a long hall ahead, one unit pays for just the
            // first expansion. A later mesh check may finish one 64-unit
            // piece (32 cells plus one) in the call that starts it.
            assert_eq!(search.advance(&world, 1), PathProgress::Searching);
            assert_eq!(search.searched().0, 1);
            let (progress, most) = run(&mut *search, &world, budget);
            let path = found(progress);
            assert!(mesh_planned(&*search).0 > 0, "never left the grid");
            assert!(most <= budget + 33, "{most}");
            let entry = path
                .iter()
                .position(|&at| planner.mesh().locate(at).is_some())
                .unwrap();
            assert!(entry > 0 && path[entry].x < -55.0, "{path:?}");
            assert!(path[entry].distance(path[entry - 1]) < 3.0);
            assert_eq!(search.passages(), vec![None; path.len()]);
            assert!(path.last().unwrap().distance(goal) < 1.1);
        }
    }

    #[test]
    fn a_return_to_mapped_ground_cannot_cross_a_wall_or_jump_to_another_floor() {
        let (_, planner) = zone(&floor(0.0, -20.0, 20.0));
        let start = Vec3::X * -24.0;
        let goal = Vec3::X * 15.0;
        let mut closed = floor(0.0, -30.0, 30.0);
        closed.extend(block([-22.0, 0.0, -31.0], [-21.0, 13.0, 31.0]));
        for (ground, from) in [
            (closed, start),
            (floor(-12.0, -30.0, 30.0), start.with_y(-12.0)),
        ] {
            let world = CollisionWorld::new(ground).unwrap();
            let mut search = planner.search(request(from, goal, Vec::new()));
            assert_eq!(run(&mut *search, &world, 32).0, PathProgress::Failed);
            assert_eq!(mesh_planned(&*search).0, 0);
            assert!(
                search
                    .closest()
                    .unwrap()
                    .iter()
                    .all(|&at| planner.mesh().locate(at).is_none())
            );
        }
    }

    #[test]
    fn reaching_mapped_ground_on_an_isolated_island_keeps_the_original_grid_walk() {
        let world = CollisionWorld::new(floor(0.0, -40.0, 40.0)).unwrap();
        // A break only in the map. The first island cannot carry the
        // walker onward but there is a plain floor all the way across.
        let planner = MeshNavigator::new(Arc::new(split_floor(12.0, 0.0)));
        let start = Vec3::X * -32.0;
        let goal = Vec3::X * 16.0;
        assert!(planner.mesh().locate(start).is_none());
        assert!(!planner.mesh().connected(0, 1));
        let mut search = planner.search(request(start, goal, Vec::new()));
        let path = found(run(&mut *search, &world, 16).0);
        assert!(path[0].distance(start) < 3.0);
        assert!(path.windows(2).all(|pair| pair[0].distance(pair[1]) < 3.0));
        assert!(path.last().unwrap().distance(goal) <= 1.0);
        assert_eq!(search.passages(), vec![None; path.len()]);
    }

    #[test]
    fn a_dry_approach_keeps_its_door_and_needs_no_shore_search() {
        // The door stands on the approach, outside the mapped hall.
        let (_, planner) = zone(&floor(0.0, -20.0, 20.0));
        let mut world = super::with_water(&floor(0.0, -40.0, 40.0), &[]);
        let door = CollisionMesh::new(block([-41.0, 0.0, -25.25], [41.0, 10.0, -24.75])).unwrap();
        world.set_door_obstacles(vec![(7, Arc::new(door))]);
        let start = Vec3::Z * -32.0;
        let goal = Vec3::Z * 16.0;
        let mut ask = request(start, goal, vec![7]);
        ask.swims = Some(100.0);
        let mut search = planner.search(ask);
        let path = found(run(&mut *search, &world, 16).0);
        let passages = search.passages();
        assert_eq!(path.len(), passages.len());
        assert_eq!(
            passages.iter().flatten().collect::<Vec<_>>(),
            [&Passage::Door(7)]
        );
        let step = passages.iter().position(Option::is_some).unwrap();
        assert!(step > 0 && path[step - 1].z < -25.0 && path[step].z > -25.0);
        assert!(planner.mesh().locate(path[step]).is_none());
        assert!(mesh_planned(&*search).0 > 0);
        assert!(path.last().unwrap().distance(goal) <= 1.0);
        // A gap at the start doesn't mean no dry way exists. Don't search
        // the whole zone for shores before trying the mapped walk.
        assert!(crate::locks::lock(&planner.mesh().shores).is_empty());

        let mut shut = planner.search(request(start, goal, Vec::new()));
        assert_eq!(run(&mut *shut, &world, 16).0, PathProgress::Failed);
        assert!(shut.closest().unwrap().iter().all(|point| point.z < -25.0));
    }

    #[test]
    fn a_short_way_round_stays_with_the_grid() {
        let (world, mesh) = zone(&floor(0.0, -20.0, 20.0));
        let mut local = request(Vec3::ZERO, Vec3::new(10.0, 0.0, 0.0), Vec::new());
        local.scope = Scope::Local;
        let mut search = mesh.search(local);
        found(run(&mut *search, &world, 256).0);
        assert_eq!(search.planned(), Planned::Grid);
    }
    mod ledges {
        //! Ways off ledges and up them, found at the build and taken by
        //! searches that ask for them.

        use super::super::super::ledges::{THINNING, over, stretch_links};
        use super::super::super::{LedgeLink, MeshNavigator, NavMesh, Settings};
        use super::super::quad;
        use super::{block, floor, found, length, request, run, settings, zone};
        use crate::movement::path::{drop, walk};
        use crate::movement::{
            CollisionMesh, CollisionWorld, Fallback, MAX_GROUNDED_STEP, Navigator, Passage,
            PathProgress, Planned, Route, RouteSearch, RouteStep, SearchRequest,
        };
        use glam::{Vec2, Vec3};
        use std::sync::Arc;
        use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
        use std::time::Duration;

        /// A floor at y = 0 and a platform `high` tall over z < -5, with a
        /// ramp up to it at its far end when `ramp` is set.
        fn platform(high: f32, ramp: bool) -> Vec<[[f32; 3]; 3]> {
            let mut triangles = floor(0.0, -40.0, 40.0);
            triangles.extend(block([-30.0, 0.0, -30.0], [20.0, high, -5.0]));
            if ramp {
                // Half as steep as long: well inside the walker's slope limit.
                let run = 2.0 * high;
                triangles.push([
                    [20.0, high, -30.0],
                    [20.0, high, -5.0],
                    [20.0 + run, 0.0, -5.0],
                ]);
                triangles.push([
                    [20.0, high, -30.0],
                    [20.0 + run, 0.0, -5.0],
                    [20.0 + run, 0.0, -30.0],
                ]);
            }
            triangles
        }

        fn falling(start: Vec3, goal: Vec3) -> SearchRequest {
            SearchRequest {
                ledges: crate::movement::Ledges::off(crate::movement::HARMLESS_DROP),
                ..request(start, goal, Vec::new())
            }
        }

        fn planned(search: &dyn RouteSearch) -> (usize, usize, usize, Option<Fallback>) {
            match search.planned() {
                Planned::Mesh {
                    legs,
                    drops,
                    repaired,
                    fallback,
                    ..
                } => (legs, drops, repaired.len(), fallback),
                Planned::Grid => panic!("the grid planned"),
            }
        }

        /// Follows `path` from `start` as the walker would: a walk to each
        /// waypoint, or where a walk can't reach it, a drop; where it ends.
        fn follow(world: &CollisionWorld, start: Vec3, path: &[Vec3]) -> Vec3 {
            let mut feet = start;
            for &next in path {
                let to = Vec2::new(next.x, next.z);
                feet = walk(world, feet, to, 6.0)
                    .filter(|end| (end.y - next.y).abs() <= MAX_GROUNDED_STEP)
                    .or_else(|| drop(world, feet, to, 6.0, crate::movement::HARMLESS_DROP))
                    .unwrap_or_else(|| panic!("{feet} to {next} in {path:?}"));
            }
            feet
        }

        fn links(mesh: &NavMesh) -> &[LedgeLink] {
            &mesh.ledges
        }

        fn mesh_of(navigator: &crate::movement::navmesh::MeshNavigator) -> &NavMesh {
            navigator.mesh()
        }

        #[test]
        fn a_route_with_drops_steps_off_the_ledge_and_one_without_takes_the_ramp() {
            let (world, mesh) = zone(&platform(8.0, true));
            let (start, goal) = (Vec3::new(0.0, 8.0, -15.0), Vec3::new(0.0, 0.0, 10.0));
            let mut search = mesh.search(falling(start, goal));
            let path = found(run(&mut *search, &world, 256).0);
            let (_, drops, repaired, fallback) = planned(&*search);
            assert_eq!((drops, repaired, fallback), (1, 0, None), "{path:?}");
            assert!(length(start, &path) < 40.0, "{path:?}");
            assert!(
                follow(&world, start, &path).distance(goal) < 1.5,
                "{path:?}"
            );
            // Without drops, down the ramp.
            let mut search = mesh.search(request(start, goal, Vec::new()));
            let path = found(run(&mut *search, &world, 256).0);
            let (_, drops, _, fallback) = planned(&*search);
            assert_eq!((drops, fallback), (0, None), "{path:?}");
            assert!(path.iter().any(|p| p.x > 20.0), "{path:?}");
            assert!(
                follow(&world, start, &path).distance(goal) < 1.5,
                "{path:?}"
            );
        }

        #[test]
        fn a_walker_a_ledge_would_hurt_goes_round_by_the_ramp() {
            let (start, goal) = (Vec3::new(0.0, 8.0, -15.0), Vec3::new(0.0, 0.0, 10.0));
            for (deepest, ramp, dropped) in [
                (20.0, true, Some(1)),
                (6.0, true, Some(0)),
                (6.0, false, None),
            ] {
                let (world, mesh) = zone(&platform(8.0, ramp));
                let mut request = falling(start, goal);
                request.ledges.down = deepest;
                let mut search = mesh.search(request);
                let progress = run(&mut *search, &world, 256).0;
                let (_, drops, _, fallback) = planned(&*search);
                if let Some(dropped) = dropped {
                    let path = found(progress);
                    assert_eq!((drops, fallback), (dropped, None), "{path:?}");
                    let round = path.iter().any(|p| p.x > 20.0);
                    assert_eq!(round, dropped == 0, "{path:?}");
                } else {
                    assert_eq!(progress, PathProgress::Failed);
                    assert_eq!(fallback, Some(Fallback::OtherIsland));
                }
            }
        }

        #[test]
        fn a_ledge_deeper_than_the_drop_limit_gives_no_way_down() {
            // Deeper than anybody takes unhurt, so the map holds none.
            let (_, mesh) = zone(&platform(32.0, false));
            assert_eq!(links(mesh_of(&mesh)).len(), 0);
            let (world, mesh) = zone(&platform(30.0, false));
            let (start, goal) = (Vec3::new(0.0, 30.0, -15.0), Vec3::new(0.0, 0.0, 10.0));
            for (own, down) in [(20.0, false), (30.3, true)] {
                let mut request = falling(start, goal);
                request.ledges.down = own;
                let mut search = mesh.search(request);
                let progress = run(&mut *search, &world, 256).0;
                if down {
                    let end = *found(progress).last().unwrap();
                    assert!(end.distance(goal) < 0.1, "{own}: {end:?}");
                    continue;
                }
                assert_eq!(progress, PathProgress::Failed, "{own}");
                assert_eq!(planned(&*search).3, Some(Fallback::OtherIsland));
            }
        }

        #[test]
        fn a_drop_goes_one_way_only() {
            let (world, mesh) = zone(&platform(8.0, true));
            let (start, goal) = (Vec3::new(0.0, 0.0, 10.0), Vec3::new(0.0, 8.0, -15.0));
            let mut search = mesh.search(falling(start, goal));
            let path = found(run(&mut *search, &world, 256).0);
            let (_, drops, _, fallback) = planned(&*search);
            assert_eq!((drops, fallback), (0, None), "{path:?}");
            assert!(path.iter().any(|p| p.x > 20.0), "up the ramp: {path:?}");
        }

        /// One whose stride takes them up edges as high as `up`.
        fn striding(start: Vec3, goal: Vec3, up: f32) -> SearchRequest {
            SearchRequest {
                ledges: crate::movement::Ledges {
                    up,
                    ..Default::default()
                },
                ..request(start, goal, Vec::new())
            }
        }

        #[test]
        fn a_ledge_no_higher_than_the_walkers_stride_is_a_way_up() {
            let (start, goal) = (Vec3::new(0.0, 0.0, 10.0), Vec3::new(0.0, 4.0, -15.0));
            let (world, mesh) = zone(&platform(4.0, false));
            let mut search = mesh.search(striding(start, goal, 4.5));
            let path = found(run(&mut *search, &world, 256).0);
            let passages = search.passages();
            let climb = passages
                .iter()
                .position(|passage| *passage == Some(Passage::Climb))
                .unwrap_or_else(|| panic!("{passages:?} {path:?}"));
            assert!(path[climb - 1].y < 0.1 && path[climb].y > 3.9, "{path:?}");
            assert!(path.last().unwrap().distance(goal) < 1.5, "{path:?}");
            // For one whose stride is shorter there is none.
            let mut search = mesh.search(striding(start, goal, 3.5));
            assert_eq!(run(&mut *search, &world, 256).0, PathProgress::Failed);
            assert_eq!(planned(&*search).3, Some(Fallback::OtherIsland));
        }

        #[test]
        fn a_ramp_is_a_better_way_up_than_a_ledge() {
            let (start, goal) = (Vec3::new(0.0, 0.0, 10.0), Vec3::new(0.0, 4.0, -15.0));
            let (world, mesh) = zone(&platform(4.0, true));
            let mut search = mesh.search(striding(start, goal, 4.5));
            let path = found(run(&mut *search, &world, 256).0);
            assert!(path.iter().any(|p| p.x > 20.0), "{path:?}");
        }

        #[test]
        fn a_roof_low_over_a_ledge_leaves_no_way_up() {
            // Room to stand below and on top, and over the edge none for a body
            // that tall, or less than one that ducks walks upright in.
            let (start, goal) = (Vec3::new(0.0, 0.0, 10.0), Vec3::new(-5.0, 4.0, -17.0));
            let ducked = Some(crate::movement::Ducked {
                height: 4.4,
                room: 8.0,
            });
            for (roof, ducks, up) in [
                (7.0, None, false),
                (11.0, None, true),
                (11.0, ducked, false),
            ] {
                let mut triangles = platform(4.0, false);
                for (low, high) in [
                    ([-38.0, -10.0], [28.0, 3.0]),
                    ([-38.0, -38.0], [28.0, -25.0]),
                    ([-38.0, -38.0], [-25.0, 3.0]),
                    ([15.0, -38.0], [28.0, 3.0]),
                ] {
                    let ([x0, z0], [x1, z1]) = (low, high);
                    triangles.extend(block([x0, roof, z0], [x1, 13.0, z1]));
                    let under = [[x0, z0], [x1, z0], [x1, z1], [x0, z1]];
                    let [a, b, c, d] = under.map(|[x, z]| [x, roof, z]);
                    triangles.extend([[a, b, c], [a, c, d]]);
                }
                let (world, mesh) = zone(&triangles);
                let request = SearchRequest {
                    ducks,
                    ..striding(start, goal, 4.5)
                };
                let mut search = mesh.search(request);
                let progress = run(&mut *search, &world, 256).0;
                assert_eq!(
                    matches!(progress, PathProgress::Found(_)),
                    up,
                    "{roof} {ducks:?}"
                );
                // Known before any such way is tried.
                let Planned::Mesh { again, .. } = search.planned() else {
                    panic!("{:?}", search.planned());
                };
                assert_eq!(again, 0, "{roof} {ducks:?}");
            }
        }

        #[test]
        fn a_walker_a_ledge_holds_back_looks_for_a_way_without_it() {
            let (start, goal) = (Vec3::new(0.0, 0.0, 10.0), Vec3::new(0.0, 4.0, -15.0));
            let (world, mesh) = zone(&platform(4.0, false));
            let mut route = Route::new(start, goal, 1.0, 6.0)
                .with_navigator(Box::new(mesh))
                .with_ledges(crate::movement::Ledges {
                    up: 4.5,
                    ..Default::default()
                });
            let (mut feet, mut climbed) = (start, false);
            for frame in 0..600 {
                let now = Duration::from_millis(50) * frame;
                match route.next(&world, feet, goal, 4096, now) {
                    // A body whose stride doesn't take it up.
                    RouteStep::Toward(next) if !route.climbing() => {
                        feet += (next - feet).with_y(0.0).clamp_length_max(1.0);
                    }
                    RouteStep::Toward(_) => climbed = true,
                    RouteStep::Searching => (),
                    // With none, the walk ends as near below as it gets.
                    RouteStep::Unreachable | RouteStep::Arrived => {
                        assert!(climbed && feet.y < 0.1, "{feet}");
                        return;
                    }
                    other => panic!("{other:?} at {feet}"),
                }
            }
            panic!("still at {feet}");
        }

        #[test]
        fn a_step_down_is_a_walk_not_a_drop() {
            let mut triangles = floor(0.0, -20.0, 20.0);
            triangles.extend(block([-20.0, 0.0, -20.0], [20.0, 1.5, 0.0]));
            let (_, mesh) = zone(&triangles);
            assert_eq!(links(mesh_of(&mesh)).len(), 0);
        }

        #[test]
        fn a_step_down_onto_a_slope_is_a_way_down_and_up() {
            // A platform a step high, and a slope that falls away from its
            // foot: a stride out ends lower than a step, without a fall.
            // The lower of the two is walked off, with no drop at all.
            for (high, slope, off) in [(2.0, 0.3, 1), (1.7, 0.9, 0)] {
                let mut triangles = block([-20.0, -10.0, -30.0], [20.0, 0.0, 0.0]);
                let at = |x: f32, z: f32| [x, -high - z * slope, z];
                triangles.extend([
                    [at(-20.0, 0.0), at(-20.0, 30.0), at(20.0, 30.0)],
                    [at(-20.0, 0.0), at(20.0, 30.0), at(20.0, 0.0)],
                ]);
                let (world, mesh) = zone(&triangles);
                let (top, below) = (Vec3::new(0.0, 0.0, -15.0), Vec3::from(at(0.0, 20.0)));
                for (start, goal, drops) in [(top, below, off), (below, top, 0)] {
                    let mut search = mesh.search(SearchRequest {
                        ledges: crate::movement::Ledges {
                            down: crate::movement::HARMLESS_DROP,
                            up: 4.0,
                            ladders: false,
                            ..Default::default()
                        },
                        ..request(start, goal, Vec::new())
                    });
                    found(run(&mut *search, &world, 256).0);
                    let (_, dropped, repaired, fallback) = planned(&*search);
                    let planned = (dropped, repaired, fallback);
                    assert_eq!(planned, (drops, 0, None), "{high} {slope}: {start}");
                }
            }
        }

        #[test]
        fn a_wall_with_one_side_is_a_way_from_behind_alone() {
            // Two rooms on one level, and between them a wall whose front
            // faces the second; the same wall on a sill, and one the rooms
            // are a fall apart at.
            for (sill, fall) in [(0.0, 0.0), (1.5, 0.0), (0.0, 8.0)] {
                let mut triangles = block([-20.0, -10.0, -30.0], [20.0, 0.0, 0.0]);
                triangles.extend(block([-20.0, -20.0, 0.0], [20.0, -fall, 30.0]));
                if sill > 0.0 {
                    triangles.extend(block([-20.0, 0.0, -0.5], [20.0, sill, 0.5]));
                }
                triangles.extend(quad(
                    [-20.0, sill, 0.0],
                    [20.0, sill, 0.0],
                    [20.0, 20.0, 0.0],
                    [-20.0, 20.0, 0.0],
                ));
                let settings = Settings {
                    steps_over: 1.9,
                    ..settings()
                };
                let (mesh, _) =
                    NavMesh::build(&triangles, &settings, 2, &AtomicBool::new(false)).unwrap();
                let mesh = MeshNavigator::new(Arc::new(mesh));
                let world = CollisionWorld::new(triangles)
                    .unwrap()
                    .with_low_clearance(1.9);
                let behind = Vec3::new(3.0, 0.0, -15.0);
                let before = Vec3::new(3.0, -fall, 15.0);
                let search = |start, goal| {
                    let mut search = mesh.search(SearchRequest {
                        ledges: crate::movement::Ledges {
                            down: crate::movement::HARMLESS_DROP,
                            up: 4.0,
                            ladders: false,
                            ..Default::default()
                        },
                        ..request(start, goal, Vec::new())
                    });
                    let progress = run(&mut *search, &world, 256).0;
                    (progress, planned(&*search))
                };
                let (progress, (_, _, repaired, fallback)) = search(behind, before);
                let path = found(progress);
                assert_eq!((repaired, fallback), (0, None), "{sill} {fall}");
                assert!(path.last().unwrap().distance(before) < 1.5, "{path:?}");
                let (_, (.., fallback)) = search(before, behind);
                assert_eq!(fallback, Some(Fallback::OtherIsland), "{sill} {fall}");
            }
        }

        #[test]
        fn drops_along_one_ledge_onto_one_floor_are_kept_apart() {
            let (_, mesh) = zone(&platform(8.0, false));
            let links = links(mesh_of(&mesh));
            assert_ne!(links.len(), 0);
            for (i, a) in links.iter().enumerate() {
                assert!(a.start.y - a.end.y > MAX_GROUNDED_STEP, "{a:?}");
                for b in &links[i + 1..] {
                    if (a.from, a.to) == (b.from, b.to) {
                        assert!(a.start.distance(b.start) >= THINNING, "{a:?} {b:?}");
                    }
                }
            }
        }

        #[test]
        fn islands_a_drop_leads_down_to_are_reached_only_with_drops() {
            let (world, mesh) = zone(&platform(8.0, false));
            let (top, below) = (Vec3::new(0.0, 8.0, -15.0), Vec3::new(0.0, 0.0, 10.0));
            let mut search = mesh.search(falling(top, below));
            let path = found(run(&mut *search, &world, 256).0);
            assert_eq!(planned(&*search).1, 1, "{path:?}");
            for (request, why) in [
                (request(top, below, Vec::new()), Fallback::OtherIsland),
                (falling(below, top), Fallback::OtherIsland),
            ] {
                let mut search = mesh.search(request);
                assert_eq!(run(&mut *search, &world, 256).0, PathProgress::Failed);
                assert_eq!(planned(&*search).3, Some(why));
            }
        }

        #[test]
        fn a_drop_the_world_refuses_is_repaired_with_drops() {
            // A railing at the ledge's edge, in the world but not in the mesh.
            let (mut world, mesh) = zone(&platform(8.0, false));
            let railing = CollisionMesh::new(block([-4.0, 8.0, -5.4], [4.0, 11.0, -5.0])).unwrap();
            world.set_obstacles(vec![Arc::new(railing)]);
            let (start, goal) = (Vec3::new(0.0, 8.0, -15.0), Vec3::new(0.0, 0.0, 10.0));
            let mut search = mesh.search(falling(start, goal));
            let path = found(run(&mut *search, &world, 256).0);
            let (_, _, repaired, fallback) = planned(&*search);
            assert!(
                repaired >= 1 && fallback.is_none(),
                "{repaired} {fallback:?} {path:?}"
            );
            assert!(
                follow(&world, start, &path).distance(goal) < 1.5,
                "{path:?}"
            );
        }

        #[test]
        fn a_drop_into_deep_water_is_no_way_down_in_a_world_with_water() {
            // Water over the floor below the ledge, deep enough to close over
            // the walker's head: its own drop never falls into it.
            let triangles = platform(8.0, false);
            let (_, navigator) = zone(&triangles);
            // The floor in front of the platform, where the water is.
            let into_water = |links: &[LedgeLink]| links.iter().filter(|l| l.end.z > -5.0).count();
            assert_ne!(into_water(links(mesh_of(&navigator))), 0);
            let water = crate::movement::liquids::Boxes(vec![(
                Vec3::new(-40.0, -1.0, -5.0),
                Vec3::new(40.0, 7.0, 40.0),
                crate::movement::Liquid::Water,
            )]);
            let world = CollisionWorld::new(triangles.iter().copied())
                .unwrap()
                .with_liquids(water);
            let (mesh, report) = NavMesh::build_in(
                &triangles,
                Some(&world),
                &settings(),
                2,
                &AtomicBool::new(false),
            )
            .unwrap();
            assert_eq!(into_water(links(&mesh)), 0);
            // The floor under the water is left out of the mesh, so no drop
            // has a landing there.
            assert!(mesh.locate(Vec3::new(0.0, 0.0, 20.0)).is_none());
            // The drops off its other sides, onto dry floor, stay.
            assert_ne!(report.drop_links, 0);
        }

        #[test]
        fn drops_built_in_the_zones_world_leave_its_doors_out() {
            let triangles = platform(8.0, false);
            let (_, navigator) = zone(&triangles);
            let alone = links(mesh_of(&navigator)).to_vec();
            // A shut door along the ledge: the mesh's drops don't depend on it.
            let mut world = CollisionWorld::new(triangles.iter().copied()).unwrap();
            let door = CollisionMesh::new(block([-4.0, 8.0, -5.4], [4.0, 11.0, -5.0])).unwrap();
            world.set_door_obstacles(vec![(1, Arc::new(door))]);
            let (mesh, report) = NavMesh::build_in(
                &triangles,
                Some(&world),
                &settings(),
                2,
                &AtomicBool::new(false),
            )
            .unwrap();
            assert_eq!(report.drop_links, alone.len());
            assert_eq!(links(&mesh), &alone[..]);
        }

        #[test]
        fn a_build_cancelled_in_its_drops_keeps_nothing() {
            let triangles = platform(8.0, false);
            // One thread asks once a tile and once past the last: so many
            // asks, and the drops' first few, before it is cancelled.
            let (_, report) = super::super::build(&triangles);
            let asked = AtomicUsize::new(0);
            let limit = report.tiles + 3;
            let cancelled = || asked.fetch_add(1, Ordering::Relaxed) >= limit;
            assert!(NavMesh::build_until(&triangles, None, &settings(), 1, &cancelled).is_none());
            assert!(asked.load(Ordering::Relaxed) > limit);
        }

        #[test]
        fn a_stretch_whose_drops_panic_is_refused_and_the_rest_are_found() {
            let triangles = platform(8.0, false);
            let (_, navigator) = zone(&triangles);
            let mesh = mesh_of(&navigator);
            let world = CollisionWorld::new(triangles.iter().copied()).unwrap();
            let first = AtomicBool::new(true);
            let (found, refused) = over(&mesh.outline, 1, &|| false, &|stretch| {
                assert!(!first.swap(false, Ordering::Relaxed), "the first stretch");
                stretch_links(mesh, &world, stretch, 6.0)
            })
            .unwrap();
            assert_eq!(refused, 1);
            assert_ne!(found.len(), 0);
        }

        #[test]
        fn drops_are_kept_in_the_cache() {
            let triangles = platform(4.0, false);
            let folder = super::super::folder("drops");
            let cancel = AtomicBool::new(false);
            let built = crate::movement::navmesh::cache::load_or_build(
                Some(&folder),
                "zone",
                &triangles,
                None,
                &settings(),
                2,
                &cancel,
            )
            .unwrap();
            let read = crate::movement::navmesh::cache::load(
                &folder,
                "zone",
                &triangles,
                None,
                &settings(),
            )
            .unwrap();
            // Off the ledge, and up it.
            for down in [true, false] {
                assert!(
                    built
                        .mesh
                        .ledges
                        .iter()
                        .any(|link| (link.rise() < 0.0) == down)
                );
            }
            assert_eq!(read.ledges, built.mesh.ledges);
            let _ = std::fs::remove_dir_all(&folder);
        }
    }
}

mod sizes {
    //! One build tagged for three walker sizes, each size's mesh split out.

    use super::{block, floor, folder};
    use crate::movement::navmesh::{MeshNavigator, NavMesh, Settings, SizedMeshes, cache};
    use crate::movement::{
        CollisionWorld, Fallback, Navigator, PathProgress, Planned, Scope, SearchRequest,
    };
    use glam::Vec3;
    use std::sync::Arc;
    use std::sync::atomic::AtomicBool;

    const SIZES: [f32; 3] = [4.0, 6.0, 9.0];

    /// A box hung over the floor: its sides, its top and its underside,
    /// which a walker meets overhead.
    fn beam(low: [f32; 3], high: [f32; 3]) -> Vec<[[f32; 3]; 3]> {
        let ([x0, y0, z0], [x1, _, z1]) = (low, high);
        let mut triangles = block(low, high);
        // Facing down.
        triangles.push([[x0, y0, z0], [x1, y0, z0], [x1, y0, z1]]);
        triangles.push([[x0, y0, z0], [x1, y0, z1], [x0, y0, z1]]);
        triangles
    }

    fn sized() -> Settings {
        Settings {
            cell_size: 0.25,
            tile: 16.0,
            ..Settings::sized(SIZES)
        }
    }

    fn plain(height: f32) -> Settings {
        Settings {
            cell_size: 0.25,
            tile: 16.0,
            ..Settings::walker(height)
        }
    }

    /// A floor split by a wall across x = 0, with a doorway at z -3..3 under
    /// a beam whose `underside` is that high, and an open way through at
    /// z 12..18.
    fn lintel(underside: f32) -> Vec<[[f32; 3]; 3]> {
        let mut triangles = floor(0.0, -20.0, 20.0);
        triangles.extend(block([-1.0, 0.0, -20.0], [1.0, 14.0, -3.0]));
        triangles.extend(beam([-1.0, underside, -3.0], [1.0, 14.0, 3.0]));
        triangles.extend(block([-1.0, 0.0, 3.0], [1.0, 14.0, 12.0]));
        triangles.extend(block([-1.0, 0.0, 18.0], [1.0, 14.0, 20.0]));
        triangles
    }

    fn build(triangles: &[[[f32; 3]; 3]], settings: &Settings) -> NavMesh {
        NavMesh::build(triangles, settings, 2, &AtomicBool::new(false))
            .unwrap()
            .0
    }

    #[test]
    fn every_link_of_a_tagged_build_meets_the_polygon_it_leads_to() {
        let triangles = lintel(5.0);
        for settings in [sized(), plain(SIZES[0])] {
            let mesh = build(&triangles, &settings);
            let (links, faults) = mesh.link_faults(settings.cell_size * 1.5, 0.5);
            assert!(links > 0);
            assert!(faults.is_empty(), "{faults:?}");
        }
    }

    #[test]
    fn a_taller_sizes_floor_stops_short_of_a_ceiling_too_low_for_it() {
        // The floor under a beam 5 high is the short size's alone. A plain
        // build for a taller walker erodes its floor back from the beam by
        // the walker's radius; the tagged build's taller sizes stop there
        // too, not at the beam's edge.
        let triangles = lintel(5.0);
        let reach = |mesh: &NavMesh| {
            mesh.polygons
                .iter()
                .flat_map(|polygon| polygon.vertices.iter())
                .filter(|v| v.x < -0.9 && v.z.abs() <= 3.5 && v.y < 2.0)
                .map(|v| v.x)
                .fold(f32::MIN, f32::max)
        };
        let tagged = build(&triangles, &sized()).split(SIZES);
        for height in [SIZES[1], SIZES[2]] {
            let plain = reach(&build(&triangles, &plain(height)));
            let sized = reach(&tagged.for_height(height).unwrap());
            assert!(plain < -1.2, "{height}: {plain}");
            assert!(
                (sized - plain).abs() <= 0.25,
                "{height}: {sized} against {plain}"
            );
        }
    }

    /// The route from `start` to `goal` for a walker `height` tall on
    /// `mesh`: its path, and any fallback.
    fn route(
        mesh: &Arc<NavMesh>,
        world: &CollisionWorld,
        start: Vec3,
        goal: Vec3,
        height: f32,
    ) -> (Option<Vec<Vec3>>, Option<Fallback>) {
        let navigator = MeshNavigator::new(Arc::clone(mesh));
        let mut search = navigator.search(SearchRequest {
            start,
            goal,
            reach: 1.0,
            height,
            doors: Vec::new(),
            pads: Arc::default(),
            lifts: Arc::default(),
            ledges: crate::movement::Ledges::default(),
            swims: None,
            ducks: None,
            body: None,
            scope: Scope::Whole,
            goal_height: None,
        });
        let progress = loop {
            match search.advance(world, 5000) {
                PathProgress::Searching => (),
                done => break done,
            }
        };
        let fallback = match search.planned() {
            Planned::Mesh { fallback, .. } => fallback,
            Planned::Grid => panic!("the grid planned"),
        };
        match progress {
            PathProgress::Found(path) => (Some(path), fallback),
            _ => (None, fallback),
        }
    }

    /// Whether the path from `start` crosses the wall at x = 0 under the
    /// beam.
    fn through_beam(start: Vec3, path: &[Vec3]) -> bool {
        std::iter::once(start)
            .chain(path.iter().copied())
            .collect::<Vec<_>>()
            .windows(2)
            .any(|pair| {
                let (a, b) = (pair[0], pair[1]);
                (a.x < 0.0) != (b.x < 0.0) && {
                    let z = a.z + (b.z - a.z) * (0.0 - a.x) / (b.x - a.x);
                    z.abs() < 3.0
                }
            })
    }

    #[test]
    fn a_low_beam_lets_the_short_size_through_and_sends_the_others_round() {
        let triangles = lintel(5.0);
        let world = CollisionWorld::new(triangles.iter().copied()).unwrap();
        let tagged = build(&triangles, &sized());
        // Every polygon on the floor under the beam carries the short size
        // alone.
        let under: Vec<u8> = tagged
            .polygons
            .iter()
            .filter(|polygon| {
                #[allow(clippy::cast_precision_loss)] // A polygon has a few corners.
                let centre = polygon.vertices.iter().sum::<Vec3>() / polygon.vertices.len() as f32;
                centre.x.abs() < 1.0 && centre.z.abs() < 3.0 && centre.y < 2.0
            })
            .map(|polygon| polygon.fits.0)
            .collect();
        assert!(
            !under.is_empty() && under.iter().all(|&fits| fits == 0b001),
            "{under:?}"
        );
        let meshes = tagged.split(SIZES);
        let (start, goal) = (Vec3::new(-10.0, 0.5, 0.0), Vec3::new(10.0, 0.5, 0.0));
        let short = meshes.for_height(SIZES[0]).unwrap();
        let (path, fallback) = route(&short, &world, start, goal, SIZES[0]);
        let path = path.unwrap_or_else(|| panic!("{fallback:?}"));
        assert!(through_beam(start, &path), "{path:?}");
        for height in [SIZES[1], SIZES[2]] {
            let mesh = meshes.for_height(height).unwrap();
            let (path, fallback) = route(&mesh, &world, start, goal, height);
            let path = path.unwrap_or_else(|| panic!("{height}: {fallback:?}"));
            assert!(!through_beam(start, &path), "{height}: {path:?}");
            assert!(path.iter().any(|p| p.z > 10.0), "{height}: round: {path:?}");
        }
    }

    #[test]
    fn with_no_way_round_the_taller_sizes_fall_back() {
        let mut triangles = floor(0.0, -20.0, 20.0);
        triangles.extend(block([-1.0, 0.0, -20.0], [1.0, 14.0, -3.0]));
        triangles.extend(beam([-1.0, 5.0, -3.0], [1.0, 14.0, 3.0]));
        triangles.extend(block([-1.0, 0.0, 3.0], [1.0, 14.0, 20.0]));
        let world = CollisionWorld::new(triangles.iter().copied()).unwrap();
        let meshes = build(&triangles, &sized()).split(SIZES);
        let (start, goal) = (Vec3::new(-10.0, 0.5, 0.0), Vec3::new(10.0, 0.5, 0.0));
        let short = meshes.for_height(SIZES[0]).unwrap();
        assert!(route(&short, &world, start, goal, SIZES[0]).0.is_some());
        let medium = meshes.for_height(SIZES[1]).unwrap();
        let (path, fallback) = route(&medium, &world, start, goal, SIZES[1]);
        assert!(path.is_none());
        assert_eq!(fallback, Some(Fallback::OtherIsland));
    }

    #[test]
    fn each_size_of_a_tagged_build_matches_a_plain_build_at_that_size() {
        // Beams at each size's edges: one only the short fits, one the short
        // and medium fit.
        let mut triangles = floor(0.0, -40.0, 40.0);
        triangles.extend(block([-1.0, 0.0, -40.0], [1.0, 14.0, -24.0]));
        triangles.extend(beam([-1.0, 5.0, -24.0], [1.0, 14.0, -18.0]));
        triangles.extend(block([-1.0, 0.0, -18.0], [1.0, 14.0, 0.0]));
        triangles.extend(beam([-1.0, 7.5, 0.0], [1.0, 14.0, 6.0]));
        triangles.extend(block([-1.0, 0.0, 6.0], [1.0, 14.0, 24.0]));
        triangles.extend(block([-1.0, 0.0, 30.0], [1.0, 14.0, 40.0]));
        let world = CollisionWorld::new(triangles.iter().copied()).unwrap();
        let meshes = build(&triangles, &sized()).split(SIZES);
        let tagged = meshes.for_height(SIZES[0]).unwrap();
        let (start, goal) = (Vec3::new(-20.0, 0.5, -21.0), Vec3::new(20.0, 0.5, -21.0));
        for (size, &height) in SIZES.iter().enumerate() {
            let plain = Arc::new(build(&triangles, &plain(height)));
            let ours = meshes.for_height(height).unwrap();
            #[allow(clippy::cast_possible_truncation)] // Three sizes.
            let (area, plain_area) = (tagged.floor_area(size as u8), plain.floor_area(0));
            assert!(
                (area - plain_area).abs() <= 0.02 * plain_area,
                "{height}: {area} against {plain_area}"
            );
            let (ours, ours_fallback) = route(&ours, &world, start, goal, height);
            let (theirs, theirs_fallback) = route(&plain, &world, start, goal, height);
            assert_eq!(ours_fallback, theirs_fallback, "{height}");
            let (ours, theirs) = (ours.unwrap(), theirs.unwrap());
            let length = |path: &[Vec3]| super::routes_length(start, path);
            assert!(
                (length(&ours) - length(&theirs)).abs() <= 0.03 * length(&theirs),
                "{height}: {ours:?} against {theirs:?}"
            );
        }
    }

    #[test]
    fn a_walker_uses_the_smallest_size_that_fits_it_and_none_past_the_tallest() {
        let meshes: SizedMeshes = build(&floor(0.0, -10.0, 10.0), &sized()).split(SIZES);
        for (height, size) in [
            (3.5, Some(0)),
            (4.0, Some(0)),
            (5.0, Some(1)),
            (6.0, Some(1)),
            (8.0, Some(2)),
            (9.0, Some(2)),
            (9.5, None),
        ] {
            assert_eq!(meshes.size_for(height), size, "{height}");
        }
        assert!(meshes.for_height(9.5).is_none());
    }

    #[test]
    fn a_tagged_mesh_keeps_its_sizes_in_the_cache_and_is_counted_by_its_header() {
        let triangles = lintel(5.0);
        let folder = folder("sizes");
        assert!(!cache::present(&folder, "zone", &sized()));
        let built = cache::load_or_build(
            Some(&folder),
            "zone",
            &triangles,
            None,
            &sized(),
            2,
            &AtomicBool::new(false),
        )
        .unwrap();
        let read = cache::load(&folder, "zone", &triangles, None, &sized()).unwrap();
        assert_eq!(read.polygons, built.mesh.polygons);
        assert!(cache::present(&folder, "zone", &sized()));
        assert!(!cache::present(&folder, "other", &sized()));
        assert!(!cache::present(&folder, "zone", &plain(6.0)));
        // A file that isn't a mesh doesn't count.
        let name = super::files(&folder).pop().unwrap();
        std::fs::write(folder.join("navmesh").join(&name), b"EQNM").unwrap();
        assert!(!cache::present(&folder, "zone", &sized()));
        let _ = std::fs::remove_dir_all(&folder);
    }
}

mod headroom {
    //! The build and the walker's capsule asked about one ceiling: both
    //! sides here, so a change to either breaks these.

    use super::{block, floor, settings};
    use crate::movement::navmesh::{MeshNavigator, NavMesh, Settings};
    use crate::movement::{
        CollisionWorld, Ducked, LIFT, Navigator, PathProgress, Scope, SearchRequest,
    };
    use glam::Vec3;
    use std::sync::Arc;
    use std::sync::atomic::AtomicBool;

    const HEIGHT: f32 = 6.0;

    #[test]
    fn the_build_asks_the_capsule_s_own_lift() {
        assert_eq!(settings().lift, LIFT);
    }

    /// A floor with a slab across it from x -4 to 4, its underside `low`
    /// over the floor.
    fn under_slab(low: f32) -> Vec<[[f32; 3]; 3]> {
        let mut triangles = floor(0.0, -20.0, 20.0);
        triangles.extend(block([-4.0, low, -20.0], [4.0, low + 1.0, 20.0]));
        // Facing down.
        triangles.push([[-4.0, low, -20.0], [4.0, low, -20.0], [4.0, low, 20.0]]);
        triangles.push([[-4.0, low, -20.0], [4.0, low, 20.0], [-4.0, low, 20.0]]);
        triangles
    }

    /// How far across the walker gets from x -10 toward x 10 at z 0.
    fn walked(triangles: &[[[f32; 3]; 3]], height: f32) -> f32 {
        let world = CollisionWorld::new(triangles.iter().copied()).unwrap();
        let mut feet = Vec3::new(-10.0, 0.0, 0.0);
        for _ in 0..40 {
            feet = world.step(feet, Vec3::new(0.5, 0.0, 0.0), height);
        }
        feet.x
    }

    fn floored(triangles: &[[[f32; 3]; 3]], settings: &Settings) -> bool {
        let (mesh, _) = NavMesh::build(triangles, settings, 2, &AtomicBool::new(false)).unwrap();
        mesh.locate(Vec3::new(0.0, 0.0, 0.0)).is_some()
    }

    #[test]
    fn a_ceiling_under_the_capsule_s_top_has_no_floor_and_stops_the_walker() {
        let triangles = under_slab(HEIGHT + LIFT / 2.0);
        assert!(!floored(&triangles, &settings()));
        assert!(walked(&triangles, HEIGHT) < -4.0);
    }

    #[test]
    fn a_ceiling_just_over_the_capsule_s_top_keeps_its_floor_and_lets_the_walker_by() {
        let triangles = under_slab(HEIGHT + LIFT + 0.15);
        assert!(floored(&triangles, &settings()));
        assert!(walked(&triangles, HEIGHT) > 9.0);
    }

    #[test]
    fn a_set_room_takes_the_place_of_the_capsule_s() {
        let plain = Settings {
            cell_size: 0.25,
            tile: 16.0,
            ..Settings::sized([4.0, HEIGHT, 9.0])
        };
        let ruled = plain.with_room(|size| 0.8 * size);
        assert_eq!(plain.room, [0.0; 3]);
        for (index, size) in plain.sizes.iter().enumerate() {
            assert!((plain.clearance(index) - (size + LIFT)).abs() < 1e-6);
        }
        assert!((ruled.clearance(0) - 3.2).abs() < 1e-6);
        assert!((ruled.clearance(1) - 0.8 * HEIGHT).abs() < 1e-6);
        assert!((ruled.clearance(2) - 7.2).abs() < 1e-6);
        let under = Vec3::new(0.0, 0.0, 0.0);
        let fits = |settings: &Settings, low: f32, height: f32| {
            NavMesh::build(&under_slab(low), settings, 2, &AtomicBool::new(false))
                .unwrap()
                .0
                .split(settings.sizes)
                .for_height(height)
                .unwrap()
                .locate(under)
                .is_some()
        };
        // A ceiling at 5.5: the capsule doesn't fit under it, the room does.
        assert!(!fits(&plain, 5.5, HEIGHT));
        assert!(fits(&ruled, 5.5, HEIGHT));
        assert!(!fits(&ruled, 5.5, 9.0));
        assert!(!fits(&ruled, 4.0, HEIGHT));
        // The cache can't serve one build for the other.
        let triangles = under_slab(5.5);
        assert_ne!(
            crate::movement::navmesh::cache::key(&triangles, None, &plain),
            crate::movement::navmesh::cache::key(&triangles, None, &ruled)
        );
    }

    /// The way from x -17 to x 17 past a low ceiling between x -15 and x 15
    /// that ends at z `side`, for a walker who may duck.
    fn past_a_low_ceiling(side: f32, ducks: Option<Ducked>) -> Option<Vec<Vec3>> {
        let low = 5.5;
        let mut triangles = floor(0.0, -20.0, 20.0);
        triangles.extend(block([-15.0, low, -20.0], [15.0, low + 1.0, side]));
        // Facing down.
        triangles.push([[-15.0, low, -20.0], [15.0, low, -20.0], [15.0, low, side]]);
        triangles.push([[-15.0, low, -20.0], [15.0, low, side], [-15.0, low, side]]);
        let settings = Settings {
            cell_size: 0.25,
            tile: 16.0,
            ..Settings::walker(HEIGHT)
        }
        .with_room(|_| 5.35);
        let (mesh, _) = NavMesh::build(&triangles, &settings, 2, &AtomicBool::new(false)).unwrap();
        let world = CollisionWorld::new(triangles).unwrap();
        let mut search = MeshNavigator::new(Arc::new(mesh)).search(SearchRequest {
            start: Vec3::new(-17.0, 0.0, 0.0),
            goal: Vec3::new(17.0, 0.0, 0.0),
            reach: 1.0,
            goal_height: None,
            height: HEIGHT,
            ducks,
            body: None,
            doors: Vec::new(),
            pads: Arc::default(),
            lifts: Arc::default(),
            ledges: crate::movement::Ledges::default(),
            swims: None,
            scope: Scope::Whole,
        });
        loop {
            match search.advance(&world, 500) {
                PathProgress::Searching => (),
                PathProgress::Found(path) => return Some(path),
                PathProgress::Failed => return None,
            }
        }
    }

    #[test]
    fn a_walker_who_ducks_goes_under_a_low_ceiling_only_where_no_way_round_is_near() {
        let ducked = Some(Ducked {
            height: 4.4,
            room: 8.0,
        });
        let across = |path: Vec<Vec3>| path.iter().map(|at| at.z.abs()).fold(0.0, f32::max);
        assert!(past_a_low_ceiling(20.0, None).is_none());
        assert!(across(past_a_low_ceiling(20.0, ducked).unwrap()) < 2.0);
        assert!(across(past_a_low_ceiling(4.0, ducked).unwrap()) > 4.0);
        assert!(across(past_a_low_ceiling(4.0, None).unwrap()) > 4.0);
    }

    #[test]
    fn each_size_asks_for_its_height_and_the_lift() {
        let sized = Settings {
            cell_size: 0.25,
            tile: 16.0,
            ..Settings::sized([4.0, HEIGHT, 9.0])
        };
        let triangles = under_slab(HEIGHT + LIFT / 2.0);
        let meshes = NavMesh::build(&triangles, &sized, 2, &AtomicBool::new(false))
            .unwrap()
            .0
            .split(sized.sizes);
        let under = Vec3::new(0.0, 0.0, 0.0);
        assert!(meshes.for_height(4.0).unwrap().locate(under).is_some());
        assert!(meshes.for_height(HEIGHT).unwrap().locate(under).is_none());
        assert!(walked(&triangles, 4.0) > 9.0);
        assert!(walked(&triangles, HEIGHT) < -4.0);
    }
}

#[test]
fn the_main_island_has_the_most_floor_and_says_how_clearly() {
    // A large floor and a small one far off: the large one is the main
    // island, clearly; two floors alike are not told apart clearly.
    let mut triangles = floor(0.0, -32.0, 32.0);
    triangles.extend(floor(0.0, 64.0, 72.0));
    let (mesh, _) = build(&triangles);
    let main = mesh.main_island(|_| true).unwrap();
    let (big, _) = mesh.locate(Vec3::new(0.0, 0.0, 0.0)).unwrap();
    let (small, _) = mesh.locate(Vec3::new(68.0, 0.0, 68.0)).unwrap();
    assert_eq!(main.island, mesh.island_of(big));
    assert!(main.dry && main.clear(), "{main:?}");
    assert!(main.area > main.runner_up * 10.0, "{main:?}");
    assert!((mesh.island_area(main.island) - main.area).abs() < 1.0);
    assert!(!mesh.island_reaches(
        main.island,
        mesh.island_of(small),
        crate::movement::Ledges::off(crate::movement::HARMLESS_DROP)
    ));
    assert!(mesh.island_reaches(main.island, main.island, crate::movement::Ledges::default()));

    let mut alike = floor(0.0, -32.0, 0.0);
    alike.extend(floor(0.0, 16.0, 48.0));
    let (mesh, _) = build(&alike);
    assert!(!mesh.main_island(|_| true).unwrap().clear());
}

#[test]
fn a_zone_with_no_dry_floor_takes_the_largest_island_of_any_kind() {
    let mut triangles = floor(0.0, -32.0, 32.0);
    triangles.extend(floor(0.0, 64.0, 72.0));
    let (mesh, _) = build(&triangles);
    let (big, _) = mesh.locate(Vec3::new(0.0, 0.0, 0.0)).unwrap();
    let main = mesh.main_island(|_| false).unwrap();
    assert_eq!(main.island, mesh.island_of(big));
    assert!(!main.dry, "{main:?}");
    // Dry floor alone counts where there is some, however small.
    let dry_small = mesh.main_island(|at| at.x > 60.0).unwrap();
    assert_ne!(dry_small.island, mesh.island_of(big));
    assert!(dry_small.dry);
    assert_eq!(
        NavMesh::build(&[], &settings(), 1, &AtomicBool::new(false))
            .and_then(|(m, _)| m.main_island(|_| true)),
        None
    );
}

#[test]
fn islands_near_the_main_ones_size_count_as_walked_too() {
    // Two floors alike, as a zone the mesh splits at a door, and a small
    // top far off: both large floors are walked, the small top isn't.
    let mut triangles = floor(0.0, -32.0, 0.0);
    triangles.extend(floor(0.0, 16.0, 48.0));
    triangles.extend(floor(20.0, 60.0, 66.0));
    let (mesh, _) = build(&triangles);
    let walked = mesh.walked_islands(|_| true, 0.5);
    let island = |at: Vec3| mesh.island_of(mesh.locate(at).unwrap().0);
    assert!(walked.contains(&island(Vec3::new(-16.0, 0.0, -16.0))));
    assert!(walked.contains(&island(Vec3::new(32.0, 0.0, 32.0))));
    assert!(!walked.contains(&island(Vec3::new(63.0, 20.0, 63.0))));
    assert_eq!(walked.len(), 2);
}

#[path = "../tests/navmesh_doors.rs"]
mod doors;

/// A 144-unit floor with ten clusters of one to four small solids, squashed
/// prisms of three to seven sides, placed by `seed`.
fn clusters_on_floor(seed: u32) -> Vec<[[f32; 3]; 3]> {
    let mut state = seed.wrapping_mul(2_654_435_761) | 1;
    let mut draw = || {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        u16::try_from(state % 10_000).unwrap()
    };
    let mut triangles = floor(0.0, 0.0, 144.0);
    for _ in 0..10 {
        let mut next = || f32::from(draw()) / 10_000.0;
        let (cx, cz) = (4.0 + next() * 136.0, 4.0 + next() * 136.0);
        let members = 1 + draw() * 4 / 10_000;
        for _ in 0..members {
            let mut next = || f32::from(draw()) / 10_000.0;
            let (x, z) = (cx + (next() - 0.5) * 5.0, cz + (next() - 0.5) * 5.0);
            let radius = 0.1 + next() * 1.4;
            let sides = 3 + draw() / 2_000;
            let mut next = || f32::from(draw()) / 10_000.0;
            let (turn, height, squash) = (next(), 0.3 + next() * 8.0, 0.2 + next() * 0.8);
            let corner = |k: u16| {
                let angle = (f32::from(k) + turn) / f32::from(sides) * std::f32::consts::TAU;
                (x + radius * angle.cos(), z + radius * squash * angle.sin())
            };
            for k in 0..sides {
                let ((x0, z0), (x1, z1)) = (corner(k), corner(k + 1));
                triangles.push([[x0, 0.0, z0], [x1, 0.0, z1], [x1, height, z1]]);
                triangles.push([[x0, 0.0, z0], [x1, height, z1], [x0, height, z0]]);
                triangles.push([[x, height, z], [x0, height, z0], [x1, height, z1]]);
            }
        }
    }
    triangles
}

/// rerecast 0.4.0 kept the squared length of an ear's diagonal in sixteen
/// bits. Across a tile 240 cells wide that wraps, the ears were cut in the
/// wrong order, and an outline joined to a small solid's hole was refused
/// as an invalid contour, with its whole tile. These four fields each lost
/// a tile that way; large outdoor zones lost a few tiles each.
#[test]
fn a_small_solid_s_hole_in_a_wide_tile_keeps_its_tile() {
    for seed in [265, 500, 996, 1100] {
        let (_, report) = NavMesh::build(
            &clusters_on_floor(seed),
            &Settings::walker(6.0),
            2,
            &AtomicBool::new(false),
        )
        .unwrap();
        assert!(
            report.refused.is_empty(),
            "seed {seed}: {:?}",
            report.refused
        );
        assert_eq!(report.failed_hole_merges, 0, "seed {seed}");
    }
}

#[path = "../tests/navmesh_lifts.rs"]
mod navmesh_lifts;
#[path = "../tests/navmesh_pads.rs"]
mod navmesh_pads;
#[path = "../tests/navmesh_water.rs"]
mod navmesh_water;
