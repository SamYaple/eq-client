use super::*;

#[test]
fn navigation_identity_tracks_planes_and_liquid_assignments() {
    let mut regions = ZoneRegions {
        nodes: vec![Node {
            normal: [0.0, 1.0, 0.0],
            distance: 0.0,
            region: Some(0),
            front: None,
            back: None,
        }],
        liquids: BTreeMap::from([(0, Liquid::Water)]),
        ..Default::default()
    };
    let first = regions.liquid_fingerprint();
    assert_eq!(regions.clone().liquid_fingerprint(), first);
    regions.nodes[0].distance = 1.0;
    assert_ne!(regions.liquid_fingerprint(), first);
    regions.nodes[0].distance = 0.0;
    regions.liquids.insert(0, Liquid::Lava);
    assert_ne!(regions.liquid_fingerprint(), first);
    regions.liquids.insert(0, Liquid::Water);
    regions.routes.insert(0, ZoneLine::Reference(42));
    assert_eq!(regions.liquid_fingerprint(), first);
}

/// The rules are those of eqgame.exe 0x435db5 and 0x489cc2. The tags are made
/// up, in the forms installed zones have.
#[test]
fn zone_line_tags_are_read_field_by_field_as_the_original_reads_them() {
    let absolute = |zone_id, position, heading| {
        Some(ZoneLine::Absolute {
            zone_id,
            position,
            heading,
        })
    };
    // Positions are written in WLD order, the world's Y first.
    for (tag, line) in [
        ("DRNTP00255000007_ZONE", Some(ZoneLine::Reference(7))),
        (
            "WTNTP0025500000800000000000000_ZONE",
            Some(ZoneLine::Reference(8)),
        ),
        // Only the `TP` counts, whatever fills the region.
        ("DRPTP00255000009_ZONE", Some(ZoneLine::Reference(9))),
        ("DRNTP0025500000x_ZONE", Some(ZoneLine::Reference(0))),
        (
            "DRNTP00061-00012000034000056999_ZONE",
            absolute(61, [34.0, -12.0, 56.0], 999.0),
        ),
        // A fraction takes the place of leading zeros, up to the next field.
        (
            "DRNTP00061-01234-145.6-00078999_ZONE",
            absolute(61, [-145.6, -1234.0, -78.0], 999.0),
        ),
        (
            "DRNTP000612345.6123.45-00078128_ZONE",
            absolute(61, [123.45, 2345.6, -78.0], 128.0),
        ),
        (
            "DRNTP000619999995047.2999999999_ZONE",
            absolute(61, [5047.2, 999_999.0, 999_999.0], 999.0),
        ),
        // What is missing, or is no number, is zero.
        ("DRNTP00061_ZONE", absolute(61, [0.0; 3], 0.0)),
        (
            "DRNTP000611.2.34 00045  0078",
            absolute(61, [45.0, 1.2, 78.0], 0.0),
        ),
        // No zone is numbered zero, and no other tag is a zone line.
        ("DRNTP_ZONE", None),
        ("DRNTP00000000007_ZONE", None),
        ("drntp00255000007_ZONE", None),
        ("WT_ZONE", None),
        ("DRP_ZONE", None),
        ("ATP_01", None),
    ] {
        assert_eq!(zone_line_tag(tag), line, "{tag}");
    }
}

/// A zone line that leads nowhere is named, for the log; other tags are not.
#[test]
fn a_zone_line_that_leads_nowhere_is_kept_for_the_log() {
    let tags = [
        "DRNTP00061-01234-145.6-00078999_ZONE",
        "DRNTP_ZONE",
        "WT_ZONE",
        "DRP_ZONE",
    ];
    let world = crate::testing::tagged_world(&tags);
    let regions = ZoneRegions::from_doc(&WldDoc::parse(&world).unwrap()).unwrap();
    assert_eq!(regions.boundary_region_count(), 1);
    assert_eq!(regions.dead_zone_lines(), ["DRNTP_ZONE"]);
}

/// A quay standing in water, whose inside the file gives no region: water at
/// x below 0 and the quay past it.
#[test]
fn the_space_inside_a_solid_is_dry_for_a_body_and_still_no_region() {
    let plane = |back| Node {
        normal: [-1.0, 0.0, 0.0],
        distance: 0.0,
        region: None,
        front: Some(1),
        back,
    };
    let quay = |back| ZoneRegions {
        nodes: vec![plane(back), leaf(0)],
        kinds: BTreeMap::from([(0, RegionKind::WATER)]),
        ..ZoneRegions::default()
    };
    let (water, solid) = ([-1.0, 0.0, 0.0], [1.0, 0.0, 0.0]);
    let regions = quay(None);
    assert_eq!(regions.body_kind_at(water), Some(RegionKind::WATER));
    assert_eq!(regions.body_kind_at(solid), Some(RegionKind::DRY));
    assert_eq!(regions.kind_at(solid), None);
    assert!(!regions.inside(solid));
    // Nothing is known without a tree, or from one that leads nowhere.
    assert_eq!(ZoneRegions::default().body_kind_at(solid), None);
    assert_eq!(quay(Some(0)).body_kind_at(solid), None, "a cycle");
    assert_eq!(quay(Some(9)).body_kind_at(solid), None, "a broken tree");
    assert_eq!(regions.body_kind_at([f32::NAN, 0.0, 0.0]), None);
}

fn leaf(region: usize) -> Node {
    Node {
        normal: [0.0; 3],
        distance: 0.0,
        region: Some(region),
        front: None,
        back: None,
    }
}

#[test]
fn exit_floor_clipping_finds_a_narrow_source_region_not_its_arrival_coordinates() {
    let arrival = ZoneLine::Absolute {
        zone_id: 54,
        position: [9000.0, 8000.0, 7000.0],
        heading: 0.0,
    };
    let regions = ZoneRegions {
        nodes: vec![
            Node {
                normal: [1.0, 0.0, 0.0],
                distance: -10.0,
                region: None,
                front: Some(1),
                back: Some(3),
            },
            Node {
                normal: [-1.0, 0.0, 0.0],
                distance: 10.01,
                region: None,
                front: Some(2),
                back: Some(3),
            },
            leaf(0),
            leaf(1),
        ],
        routes: BTreeMap::from([(0, arrival)]),
        ..ZoneRegions::default()
    };
    // No vertex lies in the narrow x10..10.01 region.
    let floors = [[[0.0, 0.0, 0.0], [0.0, 0.0, 20.0], [20.0, 0.0, 0.0]]];
    let points = regions.zone_line_floor_points(&floors, 3.75, |line| line == arrival, &|| false);
    assert_eq!(points.len(), 1);
    assert!(points[0][0] > 10.0 && points[0][0] < 10.01);
    assert_eq!(points[0][1], 0.0);
    assert_eq!(
        regions.zone_line_at((Vec3::from_array(points[0]) + Vec3::Y * 3.75).to_array()),
        Some(arrival)
    );
    assert_eq!(
        regions.zone_line_floor_points(&floors, 3.75, |_| true, &|| true),
        [] as [[f32; 3]; 0]
    );
}

#[test]
fn exit_floor_clipping_uses_actor_origin_height_and_rejects_walls() {
    let regions = ZoneRegions {
        nodes: vec![
            Node {
                normal: [0.0, 1.0, 0.0],
                distance: -3.0,
                region: None,
                front: Some(1),
                back: Some(2),
            },
            leaf(0),
            leaf(1),
        ],
        routes: BTreeMap::from([(0, ZoneLine::Reference(7))]),
        ..ZoneRegions::default()
    };
    let floors = [[[0.0, 0.0, 0.0], [0.0, 0.0, 20.0], [20.0, 0.0, 0.0]]];
    assert_eq!(
        regions.zone_line_floor_points(&floors, 2.0, |_| true, &|| false),
        [] as [[f32; 3]; 0]
    );
    assert_eq!(
        regions.zone_line_floor_points(&floors, 3.0, |_| true, &|| false),
        [] as [[f32; 3]; 0]
    );
    assert_eq!(
        regions
            .zone_line_floor_points(&floors, 4.0, |line| line == ZoneLine::Reference(7), &|| {
                false
            })
            .len(),
        1
    );
    let walls = [[[0.0, 0.0, 0.0], [0.0, 20.0, 0.0], [20.0, 0.0, 0.0]]];
    assert_eq!(
        regions.zone_line_floor_points(&walls, 4.0, |_| true, &|| false),
        [] as [[f32; 3]; 0]
    );
}

fn tree() -> ZoneRegions {
    ZoneRegions {
        nodes: vec![
            Node {
                normal: [1.0, 0.0, 0.0],
                distance: -10.0,
                region: None,
                front: Some(1),
                back: Some(2),
            },
            leaf(0),
            leaf(1),
        ],
        routes: BTreeMap::from([(0, ZoneLine::Reference(7))]),
        liquids: BTreeMap::new(),
        media: BTreeMap::new(),
        kinds: BTreeMap::new(),
        boundaries_inclusive: false,
        dead_lines: Vec::new(),
    }
}

#[test]
fn movement_region_boundary_uses_the_endpoint_and_allows_zones_without_a_tree() {
    let mut regions = tree();
    regions.nodes[0].back = None;
    assert!(regions.inside([11., 0., 0.]));
    assert!(!regions.inside([9., 0., 0.]));
    assert!(ZoneRegions::default().inside([9., 0., 0.]));
}

#[test]
fn segment_detects_a_thin_boundary_that_both_endpoints_miss() {
    let regions = ZoneRegions {
        nodes: vec![
            Node {
                normal: [1.0, 0.0, 0.0],
                distance: -10.0,
                region: None,
                front: Some(1),
                back: Some(2),
            },
            Node {
                normal: [1.0, 0.0, 0.0],
                distance: -10.125,
                region: None,
                front: Some(2),
                back: Some(3),
            },
            leaf(1),
            leaf(0),
        ],
        routes: BTreeMap::from([(0, ZoneLine::Reference(7))]),
        liquids: BTreeMap::new(),
        media: BTreeMap::new(),
        kinds: BTreeMap::new(),
        boundaries_inclusive: false,
        dead_lines: Vec::new(),
    };
    let start = [9.0, 0.0, 0.0];
    let end = [11.0, 0.0, 0.0];
    assert!(regions.zone_line_at(start).is_none());
    assert!(regions.zone_line_at(end).is_none());
    for (from, to) in [(start, end), (end, start)] {
        let entry = regions.zone_line_entry(from, to).unwrap();
        assert!(entry[0] > 10.0 && entry[0] < 10.125);
        assert_eq!(regions.zone_line_at(entry), Some(ZoneLine::Reference(7)));
        assert!(regions.zone_line_entry(entry, to).is_none());
    }
    assert!(regions.zone_line_entry(start, start).is_none());
    assert!(regions.zone_line_entry([f32::NAN, 0.0, 0.0], end).is_none());
}

#[test]
fn water_and_lava_are_read_as_the_servers_water_maps_read_them() {
    assert_eq!(liquid_tag("WT_ZONE", ""), Some(Liquid::Water));
    assert_eq!(liquid_tag("LA_ZONE", ""), Some(Liquid::Lava));
    // A zone line under water is water too.
    assert_eq!(liquid_tag("WTNTP00255000007_ZONE", ""), Some(Liquid::Water));
    // A name of another kind decides, whatever the user data says.
    assert_eq!(liquid_tag("DRNTP00255000007_ZONE", "WT"), None);
    assert_eq!(liquid_tag("DRP_ZONE", "LA"), None);
    assert_eq!(liquid_tag("SLIME_ZONE", "WT"), None);
    // Any other name leaves it to the user data.
    assert_eq!(liquid_tag("Z0001_ZONE", "WTN__"), Some(Liquid::Water));
    assert_eq!(liquid_tag("Z0001_ZONE", "LA"), Some(Liquid::Lava));
    assert_eq!(liquid_tag("Z0001_ZONE", "VWA"), None);
    assert_eq!(liquid_tag("Z0001_ZONE", ""), None);
    // The comparison is exact, as the server's is.
    assert_eq!(liquid_tag("wt_zone", ""), None);
}

#[test]
fn a_point_is_in_the_liquid_of_the_region_holding_it() {
    let mut regions = tree();
    regions.liquids = BTreeMap::from([(1, Liquid::Water)]);
    assert_eq!(regions.liquid_at([9.0, 50.0, 1.0]), Some(Liquid::Water));
    assert_eq!(regions.liquid_at([11.0, 50.0, 1.0]), None);
    // On the plane, or nowhere, is in neither.
    assert_eq!(regions.liquid_at([10.0, 50.0, 1.0]), None);
    assert_eq!(regions.liquid_at([f32::NAN, 0.0, 0.0]), None);
    assert_eq!(regions.liquid_region_count(), 1);
    // The zone line keeps its route.
    assert_eq!(
        regions.zone_line_at([11.0, 50.0, 1.0]),
        Some(ZoneLine::Reference(7))
    );
}

/// Air above y 0, a thin layer of lava down to y -0.125, and water
/// below it.
fn layers() -> ZoneRegions {
    let flat = |distance, front, back| Node {
        normal: [0.0, 1.0, 0.0],
        distance,
        region: None,
        front: Some(front),
        back: Some(back),
    };
    ZoneRegions {
        nodes: vec![
            flat(0.0, 1, 2),
            leaf(0),
            flat(0.125, 3, 4),
            leaf(1),
            leaf(2),
        ],
        routes: BTreeMap::new(),
        liquids: BTreeMap::from([(1, Liquid::Lava), (2, Liquid::Water)]),
        media: BTreeMap::from([(1, Medium::Lava), (2, Medium::Water)]),
        kinds: BTreeMap::new(),
        boundaries_inclusive: false,
        dead_lines: Vec::new(),
    }
}

#[test]
fn liquid_surface_uses_the_first_entry_from_air() {
    let mut regions = layers();
    let top = [0.0, 1.0, 0.0];
    let (surface, liquid) = regions.liquid_surface(top, -20.0).unwrap();
    assert!(surface.abs() < 1e-6);
    assert_eq!(liquid, Liquid::Lava);
    assert_eq!(regions.liquid_surface([0.0, -0.05, 0.0], -20.0), None);
    regions.liquids.remove(&1);
    let (surface, liquid) = regions.liquid_surface(top, -20.0).unwrap();
    assert!((surface + 0.125).abs() < 1e-6);
    assert_eq!(liquid, Liquid::Water);
    assert_eq!(regions.liquid_surface(top, -0.1), None);
    assert_eq!(regions.liquid_surface([0.0, -0.5, 0.0], -20.0), None);
    assert_eq!(regions.liquid_surface([f32::NAN, 1.0, 0.0], -20.0), None);

    // Two adjacent water leaves are one body of water.
    regions.liquids.insert(1, Liquid::Water);
    assert_eq!(regions.liquid_surface([0.0, -0.1, 0.0], -20.0), None);
    let (surface, liquid) = regions.liquid_surface(top, -20.0).unwrap();
    assert!(surface.abs() < 1e-6);
    assert_eq!(liquid, Liquid::Water);
}

#[test]
fn liquid_surface_requires_a_resolved_dry_prefix() {
    let mut regions = layers();
    regions.liquids.remove(&1);
    let (top, bottom) = ([0.0, 1.0, 0.0], [0.0, -1.0, 0.0]);
    // Keep valid dry air at the start of the probe. The unresolved
    // interval just before mapped water can be missing, cyclic or
    // coplanar with a later split.
    regions.nodes[3] = Node {
        normal: [1.0, 0.0, 0.0],
        distance: 0.0,
        region: None,
        front: None,
        back: None,
    };
    for unresolved in [None, Some(2), Some(3)] {
        regions.nodes[2].front = unresolved;
        assert_eq!(regions.liquid_surface(top, bottom[1]), None);
        assert!(regions.passes_through(top, bottom, Liquid::Water));
    }
    // Swimming still treats an unresolved span as outside the water.
    regions.nodes[0].front = None;
    assert_eq!(
        regions.first_outside(top, bottom, Liquid::Water),
        Some(0.0..0.5)
    );
}

#[test]
fn titanium_media_use_native_tags_and_keep_unresolved_positions_unknown() {
    assert_eq!(titanium_medium("LA_ZONE", ""), Medium::Lava);
    assert_eq!(titanium_medium("LA_ZONE", "WT_ZONE"), Medium::Water);
    assert_eq!(titanium_medium("Z0001_ZONE", "ALV_"), Medium::Lava);
    assert_eq!(
        titanium_medium("Z0001_ZONE", "VWA_"),
        Medium::OtherSubmerging
    );
    assert_eq!(titanium_medium("Z0001_ZONE", "LA"), Medium::Air);
    for (tag, kind) in [
        ("WT_ZONE", RegionKind::WATER),
        ("AWT_", RegionKind::WATER),
        ("SL_ZONE", RegionKind::SLIME),
        ("LA_ZONE", RegionKind::LAVA),
        ("ALV_", RegionKind::LAVA),
        ("VWA_", RegionKind::VELIOUS_WATER),
        ("AVW_", RegionKind::VELIOUS_WATER),
        ("W2_ZONE", RegionKind::WATER_2),
        ("W3_ZONE", RegionKind::WATER_3),
        ("DRP_ZONE", RegionKind::DRY),
        ("VW", RegionKind::DRY),
    ] {
        assert_eq!(titanium_kind("Z0001_ZONE", tag), kind, "{tag}");
    }

    let regions = layers();
    assert_eq!(regions.medium_at([0.0, 1.0, 0.0]), Some(Medium::Air));
    assert_eq!(regions.medium_at([0.0, -0.0625, 0.0]), Some(Medium::Lava));
    assert_eq!(regions.medium_at([0.0, -1.0, 0.0]), Some(Medium::Water));
    // On a split plane is on its front side.
    assert_eq!(regions.medium_at([0.0, 0.0, 0.0]), Some(Medium::Air));
    assert_eq!(ZoneRegions::default().medium_at([0.0; 3]), None);
}

#[test]
fn titanium_collision_uses_native_assignments_for_point_and_segment_queries() {
    let mut regions = layers();
    let water = [0.0, -1.0, 0.0];
    let air = [0.0, 1.0, 0.0];
    // A native AWT assignment has no equivalent on the server-map side.
    regions.liquids.remove(&2);
    regions.media.insert(2, titanium_medium("OTHER", "AWT_"));
    regions.kinds.insert(2, titanium_kind("OTHER", "AWT_"));
    assert!(!regions.passes_through(air, water, Liquid::Water));
    let regions = regions.with_titanium_liquids();
    assert_eq!(regions.liquid_at(water), Some(Liquid::Water));
    assert!(regions.passes_through(air, water, Liquid::Water));
    assert!(regions.first_outside(water, air, Liquid::Water).is_some());
    assert_eq!(regions.medium_at([0.0; 3]), Some(Medium::Air));
}

#[cfg(feature = "testing")]
#[test]
fn every_titanium_liquid_kind_moves_as_water_but_lava() {
    // The program swims every kind of 5 or more (R33, R49-26): slime,
    // Velious water and the second and third waters move as water;
    // lava stays lava; dry stays dry.
    for (tag, liquid) in [
        ("WT_ZONE", Some(Liquid::Water)),
        ("SL_ZONE", Some(Liquid::Water)),
        ("VWA_", Some(Liquid::Water)),
        ("AVW_", Some(Liquid::Water)),
        ("W2_ZONE", Some(Liquid::Water)),
        ("W3_ZONE", Some(Liquid::Water)),
        ("LA_ZONE", Some(Liquid::Lava)),
        ("ALV_", Some(Liquid::Lava)),
        ("DRP_ZONE", None),
    ] {
        let kind = titanium_kind("Z0001_ZONE", tag);
        let regions = ZoneRegions::test_kind_surface(0.0, kind).with_titanium_liquids();
        assert_eq!(regions.liquid_at([0.0, -1.0, 0.0]), liquid, "{tag}");
        assert_eq!(regions.liquid_at([0.0, 1.0, 0.0]), None, "{tag}");
        // The player's own moves swim lava as water too.
        let own = ZoneRegions::test_kind_surface(0.0, kind).with_titanium_own_liquids();
        let swum = liquid.map(|_| Liquid::Water);
        assert_eq!(own.liquid_at([0.0, -1.0, 0.0]), swum, "{tag}");
        assert_eq!(own.liquid_at([0.0, 1.0, 0.0]), None, "{tag}");
        assert_eq!(
            own.kind_at([0.0, -1.0, 0.0]),
            regions.kind_at([0.0, -1.0, 0.0]),
            "{tag}"
        );
    }
}

#[cfg(feature = "testing")]
#[test]
fn every_titanium_water_kind_can_surface_through_its_movement_view() {
    for kind in [
        RegionKind::WATER,
        RegionKind::SLIME,
        RegionKind::VELIOUS_WATER,
        RegionKind::WATER_2,
        RegionKind::WATER_3,
    ] {
        let regions = ZoneRegions::test_kind_surface(0.0, kind).with_titanium_liquids();
        let (wet, air) = ([0.0, -0.01, 0.0], [0.0, 0.04, 0.0]);
        assert_eq!(regions.medium_at(wet), Some(kind.medium()));
        assert!(regions.water_surface_exit(wet, air), "{kind:?}");
        assert!(!regions.water_surface_exit(air, wet), "{kind:?}");
        assert!(regions.water_surface_exit(wet, [0.0; 3]), "{kind:?}");
    }
    // The original view keeps its old classification. A native kind
    // alone must not turn an unmapped medium into movement water.
    for kind in [
        RegionKind::SLIME,
        RegionKind::VELIOUS_WATER,
        RegionKind::LAVA,
    ] {
        let regions = ZoneRegions::test_kind_surface(0.0, kind);
        assert!(!regions.water_surface_exit([0.0, -0.01, 0.0], [0.0, 0.04, 0.0]));
    }
}

#[cfg(feature = "testing")]
#[test]
fn every_titanium_own_liquid_surfaces_but_guarded_lava_does_not() {
    for kind in [
        RegionKind::WATER,
        RegionKind::SLIME,
        RegionKind::LAVA,
        RegionKind::VELIOUS_WATER,
        RegionKind::WATER_2,
        RegionKind::WATER_3,
    ] {
        let regions = ZoneRegions::test_kind_surface(0.0, kind);
        let guarded = regions.clone().with_titanium_liquids();
        let own = regions.with_titanium_own_liquids();
        let (wet, air) = ([0.0, -0.01, 0.0], [0.0, 0.04, 0.0]);
        assert_eq!(
            guarded.water_surface_exit(wet, air),
            kind != RegionKind::LAVA,
            "guarded: {kind:?}"
        );
        assert!(own.water_surface_exit(wet, air), "own: {kind:?}");
        assert!(own.water_surface_exit(wet, [0.0; 3]), "{kind:?}");
        assert_eq!(own.medium_at(wet), Some(kind.medium()));
    }
}

#[test]
fn every_water_kind_keeps_forbidden_and_unknown_surface_exit_spans() {
    let split = |distance, front, back| Node {
        normal: [1.0, 0.0, 0.0],
        distance,
        region: None,
        front: Some(front),
        back: Some(back),
    };
    for kind in [
        RegionKind::WATER,
        RegionKind::SLIME,
        RegionKind::VELIOUS_WATER,
        RegionKind::WATER_2,
        RegionKind::WATER_3,
    ] {
        let mut regions = ZoneRegions {
            nodes: vec![
                split(0.0, 2, 1),
                leaf(0),
                split(-0.0625, 4, 3),
                leaf(1),
                leaf(2),
            ],
            routes: BTreeMap::new(),
            liquids: BTreeMap::new(),
            media: BTreeMap::from([(0, kind.medium()), (1, Medium::Lava)]),
            kinds: BTreeMap::from([(0, kind), (1, RegionKind::LAVA)]),
            boundaries_inclusive: false,
            dead_lines: Vec::new(),
        }
        .with_titanium_liquids();
        let (wet, air) = ([-1.0, 0.0, 0.0], [1.0, 0.0, 0.0]);
        assert!(!regions.water_surface_exit(wet, air), "lava: {kind:?}");
        assert!(
            regions
                .clone()
                .with_titanium_own_liquids()
                .water_surface_exit(wet, air),
            "own lava: {kind:?}"
        );
        regions.liquids.remove(&1);
        regions.kinds.remove(&1);
        regions.media.insert(1, Medium::OtherSubmerging);
        assert!(!regions.water_surface_exit(wet, air), "unmapped: {kind:?}");
        assert!(
            !regions
                .clone()
                .with_titanium_own_liquids()
                .water_surface_exit(wet, air),
            "own unmapped: {kind:?}"
        );
        regions.nodes[2].back = None;
        assert!(!regions.water_surface_exit(wet, air), "unknown: {kind:?}");
        assert!(
            !regions
                .with_titanium_own_liquids()
                .water_surface_exit(wet, air),
            "own unknown: {kind:?}"
        );
    }
}

#[test]
fn a_segment_passes_through_a_liquid_however_thin() {
    let regions = layers();
    let (high, low) = ([0.0, 10.0, 0.0], [0.0, -10.0, 0.0]);
    // Neither end is in the lava, but the segment passes through it,
    // whichever way it runs.
    assert_eq!(regions.liquid_at(high), None);
    assert_eq!(regions.liquid_at(low), Some(Liquid::Water));
    for (from, to) in [(high, low), (low, high)] {
        assert!(regions.passes_through(from, to, Liquid::Lava));
        assert!(regions.passes_through(from, to, Liquid::Water));
    }
    let lava = [0.0, -0.0625, 0.0];
    assert!(regions.passes_through(high, lava, Liquid::Lava));
    assert!(!regions.passes_through(high, lava, Liquid::Water));
    // Air alone, a segment in a plane, and a broken query pass through
    // neither.
    for liquid in [Liquid::Water, Liquid::Lava] {
        assert!(!regions.passes_through(high, [5.0, 1.0, 5.0], liquid));
        assert!(!regions.passes_through([-5.0, 0.0, 0.0], [5.0, 0.0, 0.0], liquid));
        assert!(!regions.passes_through([f32::NAN, 0.0, 0.0], low, liquid));
    }
}

#[test]
fn first_liquid_gap_follows_the_segment_and_ignores_wet_seams() {
    let split = |distance, front, back| Node {
        normal: [1.0, 0.0, 0.0],
        distance,
        region: None,
        front: Some(front),
        back: Some(back),
    };
    let mut regions = ZoneRegions {
        nodes: vec![
            split(0.0, 2, 1),
            leaf(0),
            split(-0.0625, 4, 3),
            leaf(1),
            leaf(2),
        ],
        routes: BTreeMap::new(),
        liquids: BTreeMap::from([(0, Liquid::Water), (2, Liquid::Water)]),
        media: BTreeMap::new(),
        kinds: BTreeMap::new(),
        boundaries_inclusive: false,
        dead_lines: Vec::new(),
    };
    let (a, b) = ([-1.0, 0.0, 0.0], [1.0, 0.0, 0.0]);
    assert_eq!(
        regions.first_outside(a, b, Liquid::Water),
        Some(0.5..0.53125)
    );
    assert_eq!(
        regions.first_outside(b, a, Liquid::Water),
        Some(0.46875..0.5)
    );

    regions.liquids.insert(1, Liquid::Water);
    assert!(regions.first_outside(a, b, Liquid::Water).is_none());
}

#[test]
fn a_water_surface_exit_requires_resolved_air_and_no_other_medium() {
    let mut regions = ZoneRegions {
        nodes: vec![
            Node {
                normal: [0.02, 1.0, 0.0],
                distance: 0.0,
                region: None,
                front: Some(1),
                back: Some(2),
            },
            leaf(0),
            leaf(1),
        ],
        routes: BTreeMap::new(),
        liquids: BTreeMap::from([(1, Liquid::Water)]),
        media: BTreeMap::from([(1, Medium::Water)]),
        kinds: BTreeMap::new(),
        boundaries_inclusive: false,
        dead_lines: Vec::new(),
    };
    let (water, air) = ([-1.0, -0.01, 0.0], [1.0, -0.01, 0.0]);
    assert!(regions.water_surface_exit(water, air));
    assert!(!regions.water_surface_exit(air, water));
    assert!(regions.water_surface_exit(water, [0.0; 3]));
    for medium in [Medium::Lava, Medium::OtherSubmerging] {
        regions.media.insert(0, medium);
        assert!(!regions.water_surface_exit(water, air));
    }
    regions.media.remove(&0);
    regions.nodes[0].front = None;
    assert!(!regions.water_surface_exit(water, air));
}

#[test]
fn a_water_surface_exit_cannot_skip_a_thin_other_medium() {
    let split = |distance, front, back| Node {
        normal: [1.0, 0.0, 0.0],
        distance,
        region: None,
        front: Some(front),
        back: Some(back),
    };
    let mut regions = ZoneRegions {
        nodes: vec![
            split(0.0, 2, 1),
            leaf(0),
            split(-0.0625, 4, 3),
            leaf(1),
            leaf(2),
        ],
        routes: BTreeMap::new(),
        liquids: BTreeMap::from([(0, Liquid::Water)]),
        media: BTreeMap::from([(0, Medium::Water), (1, Medium::OtherSubmerging)]),
        kinds: BTreeMap::new(),
        boundaries_inclusive: false,
        dead_lines: Vec::new(),
    };
    for medium in [Medium::OtherSubmerging, Medium::Lava] {
        regions.media.insert(1, medium);
        assert!(!regions.water_surface_exit([-1.0, 0.0, 0.0], [1.0, 0.0, 0.0]));
    }
    regions.nodes[2].back = None;
    assert!(!regions.water_surface_exit([-1.0, 0.0, 0.0], [1.0, 0.0, 0.0]));
}

#[test]
fn surface_motion_preserves_exact_kind_and_the_entire_bsp_path() {
    let split = |distance, front, back| Node {
        normal: [1., 0., 0.],
        distance,
        region: None,
        front: Some(front),
        back: Some(back),
    };
    for water in [RegionKind::WATER, RegionKind::WATER_2, RegionKind::WATER_3] {
        let mut regions = ZoneRegions {
            nodes: vec![
                split(0., 2, 1),
                leaf(0),
                split(-0.0625, 4, 3),
                leaf(1),
                leaf(2),
            ],
            routes: BTreeMap::new(),
            liquids: BTreeMap::from([(0, Liquid::Water)]),
            media: BTreeMap::from([(0, Medium::Water)]),
            kinds: BTreeMap::from([(0, water)]),
            boundaries_inclusive: false,
            dead_lines: Vec::new(),
        };
        let (wet, air) = ([-1., 0., 0.], [1., 0., 0.]);
        assert_eq!(regions.surface_motion_region(wet), Some(water));
        assert!(regions.surface_motion_segment(wet, air, water));
        assert!(regions.surface_motion_segment(air, wet, water));
        let different = if water == RegionKind::WATER {
            RegionKind::WATER_2
        } else {
            RegionKind::WATER
        };
        regions.kinds.insert(1, different);
        regions.liquids.insert(1, Liquid::Water);
        assert!(
            !regions.surface_motion_segment(wet, air, water),
            "thin other water kind"
        );
        regions.kinds.remove(&1);
        regions.liquids.remove(&1);
        regions.routes.insert(1, ZoneLine::Reference(7));
        assert!(
            !regions.surface_motion_segment(wet, air, water),
            "thin zone line"
        );
        regions.routes.clear();
        regions.media.insert(1, Medium::OtherSubmerging);
        assert!(
            !regions.surface_motion_segment(wet, air, water),
            "unmapped medium"
        );
        regions.media.clear();
        regions.nodes[2].back = None;
        assert!(
            !regions.surface_motion_segment(wet, air, water),
            "unknown interior"
        );
    }
}

#[cfg(feature = "testing")]
#[test]
fn surface_water_below_is_original_resolved_exact_kind_evidence() {
    for kind in [RegionKind::WATER, RegionKind::WATER_2, RegionKind::WATER_3] {
        let mut regions = ZoneRegions::test_kind_surface(0., kind).with_titanium_own_liquids();
        let identity = regions
            .surface_motion_water_identity([0., -1., 0.])
            .unwrap();
        let surface = regions
            .surface_motion_water_below([0., 2., 0.], -1000., kind, identity)
            .unwrap();
        // The original f64 BSP interpolation need not round to exact zero.
        assert!(surface.abs() < 1e-12, "{kind:?}: {surface}");
        let other = if kind == RegionKind::WATER {
            RegionKind::WATER_2
        } else {
            RegionKind::WATER
        };
        assert_eq!(
            regions.surface_motion_water_below([0., 2., 0.], -1000., other, identity),
            None
        );
        assert_eq!(
            regions.surface_motion_water_below([0., -1., 0.], -1000., kind, identity),
            None
        );
        assert_eq!(
            regions.surface_motion_water_below([0., 2., 0.], f32::NAN, kind, identity),
            None
        );
        assert_eq!(
            regions.surface_motion_water_below([0., 2., 0.], 3., kind, identity),
            None
        );
        let wet = regions.region_at([0., -1., 0.]).unwrap();
        regions.routes.insert(wet, ZoneLine::Reference(7));
        assert_eq!(
            regions.surface_motion_water_below([0., 2., 0.], -1000., kind, identity),
            None
        );
    }
}

#[test]
fn water_kind_alone_cannot_establish_the_same_water_region_below() {
    let split = |normal, distance, front, back| Node {
        normal,
        distance,
        region: None,
        front: Some(front),
        back: Some(back),
    };
    let regions = ZoneRegions {
        nodes: vec![
            split([1., 0., 0.], -0.5, 4, 1),
            split([0., 1., 0.], 0., 3, 2),
            leaf(0),
            leaf(2),
            split([0., 1., 0.], 100., 3, 5),
            leaf(1),
        ],
        routes: BTreeMap::new(),
        liquids: BTreeMap::from([(0, Liquid::Water), (1, Liquid::Water)]),
        kinds: BTreeMap::from([(0, RegionKind::WATER), (1, RegionKind::WATER)]),
        boundaries_inclusive: false,
        dead_lines: Vec::new(),
        media: BTreeMap::from([(0, Medium::Water), (1, Medium::Water)]),
    };
    assert_eq!(
        regions.surface_motion_water_identity([0., -0.1, 0.]),
        Some(0)
    );
    assert_eq!(
        regions.surface_motion_water_identity([1., -101., 0.]),
        Some(1)
    );
    assert_eq!(
        regions.surface_motion_water_below([1., 2., 0.], -1000., RegionKind::WATER, 0),
        None
    );
    assert_eq!(
        regions.surface_motion_water_below([1., 2., 0.], -1000., RegionKind::WATER, 1),
        Some(-100.)
    );
}

#[test]
fn a_box_s_own_tree_finds_the_liquids_the_whole_tree_does_inside_it() {
    // Water at x under 10 (the tree's back side), and the layers' lava
    // and water under y 0 behind a plane at x 20.
    let mut regions = layers();
    let shift = regions.nodes.len();
    let mut nodes = vec![
        Node {
            normal: [1.0, 0.0, 0.0],
            distance: -10.0,
            region: None,
            front: Some(2),
            back: Some(1),
        },
        leaf(3),
        Node {
            normal: [1.0, 0.0, 0.0],
            distance: -20.0,
            region: None,
            front: Some(4),
            back: Some(3),
        },
        leaf(4),
    ];
    for node in &mut regions.nodes {
        node.front = node.front.map(|i| i + 4);
        node.back = node.back.map(|i| i + 4);
    }
    nodes.append(&mut regions.nodes);
    assert_eq!(nodes.len(), shift + 4);
    regions.nodes = nodes;
    regions.liquids.insert(3, Liquid::Water);
    // A box across the plane at x 20 keeps the layers; one between the
    // planes holds no liquid.
    let across = regions
        .within([15.0, -5.0, -5.0], [25.0, 5.0, 5.0])
        .unwrap();
    assert!(across.nodes.len() < regions.nodes.len());
    // Points inside and on its faces, at several heights: deep, just
    // under the water's top, in the lava, at its top, above it.
    for x in [15.0, 15.5, 19.5, 20.5, 24.5, 25.0] {
        for y in [-5.0, -4.5, -0.13, -0.0625, -0.03, 0.5, 4.5, 5.0] {
            for z in [-5.0, 1.0, 5.0] {
                let at = [x, y, z];
                assert_eq!(across.liquid_at(at), regions.liquid_at(at), "{at:?}");
            }
        }
    }
    assert!(
        regions
            .within([11.0, -5.0, -5.0], [19.0, 5.0, 5.0])
            .is_none()
    );
    // One across x 10 finds the water there.
    let water = regions.within([5.0, 0.0, 0.0], [15.0, 1.0, 1.0]).unwrap();
    assert_eq!(water.liquid_at([9.0, 0.5, 0.5]), Some(Liquid::Water));
    assert_eq!(water.liquid_at([11.0, 0.5, 0.5]), None);
    assert!(ZoneRegions::default().within([0.0; 3], [1.0; 3]).is_none());
}

#[test]
fn a_box_s_tree_through_a_break_or_a_cycle_holds_nothing_there() {
    let mut regions = layers();
    regions.nodes[2].back = Some(99);
    // The lava is still found; the broken water side is in neither.
    let pruned = regions.within([-1.0, -5.0, -1.0], [1.0, 5.0, 1.0]).unwrap();
    assert_eq!(pruned.liquid_at([0.0, -0.0625, 0.0]), Some(Liquid::Lava));
    assert_eq!(pruned.liquid_at([0.0, -3.0, 0.0]), None);
    regions.nodes[2].back = Some(0);
    regions.nodes[2].front = Some(2);
    assert!(
        regions
            .within([-1.0, -5.0, -1.0], [1.0, -1.0, 1.0])
            .is_none()
    );
}

#[test]
fn a_segment_in_a_broken_tree_or_a_cycle_passes_through_nothing_there() {
    let mut regions = layers();
    let (high, below, low) = ([0.0, 10.0, 0.0], [0.0, -1.0, 0.0], [0.0, -10.0, 0.0]);
    regions.nodes[2].back = Some(99);
    assert!(!regions.passes_through(below, low, Liquid::Water));
    // The lava above the break is still found.
    assert!(regions.passes_through(high, low, Liquid::Lava));
    regions.nodes[2].back = Some(0);
    assert!(!regions.passes_through(below, low, Liquid::Water));
}

#[test]
fn positive_plane_side_enters_boundary_and_invalid_queries_fail_closed() {
    let mut regions = tree();
    assert_eq!(
        regions.zone_line_at([11.0, 50.0, 1.0]),
        Some(ZoneLine::Reference(7))
    );
    assert_eq!(regions.zone_line_at([9.0, 50.0, 1.0]), None);
    assert_eq!(
        regions.zone_line_at([10.0, 50.0, 1.0]),
        Some(ZoneLine::Reference(7))
    );
    assert_eq!(regions.zone_line_at([f32::NAN, 0.0, 0.0]), None);
    regions.nodes[0].front = Some(0);
    assert_eq!(regions.zone_line_at([11.0, 0.0, 0.0]), None);
    regions.nodes[0].front = Some(99);
    assert_eq!(regions.zone_line_at([11.0, 0.0, 0.0]), None);
}

#[test]
fn explicit_volumes_keep_their_own_cache_identity() {
    let mut regions = tree();
    let classic = regions.liquid_fingerprint();
    regions.boundaries_inclusive = true;
    assert_ne!(regions.liquid_fingerprint(), classic);
}

#[test]
fn a_piece_clipped_to_no_area_is_flat() {
    let [a, b, c] = [Vec3::ZERO, Vec3::X, Vec3::X * 3.0];
    assert!(flat(&[]));
    assert!(flat(&[a, b, c]));
    assert!(flat(&[a, b, b, a]));
    assert!(!flat(&[a, b, Vec3::Z]));
    // A square, whose second half alone has area.
    assert!(!flat(&[a, b, c, Vec3::Z]));
}

#[test]
fn a_floor_that_only_touches_an_explicit_volume_makes_no_exit_point() {
    let near = -10.0;
    let volume = volumes::BoundaryVolume {
        planes: [
            [1.0, 0.0, 0.0, near],
            [-1.0, 0.0, 0.0, 20.0],
            [0.0, 1.0, 0.0, 5.0],
            [0.0, -1.0, 0.0, 5.0],
            [0.0, 0.0, 1.0, 5.0],
            [0.0, 0.0, -1.0, 5.0],
        ],
        bounds: [[10.0, -5.0, -5.0], [20.0, 5.0, 5.0]],
        kind: RegionKind::DRY,
        route: Some(ZoneLine::Reference(10)),
    };
    let regions = ZoneRegions::from_boundary_volumes(&[volume]).unwrap();
    // Faces hold their own points, so an edge on one is inside; the floor
    // up to that edge still leads nowhere.
    let up_to = |far: f32| [[[0.0, 0.0, 0.0], [far, 0.0, 4.0], [far, 0.0, 0.0]]];
    let points =
        |floor: &[[[f32; 3]; 3]]| regions.zone_line_floor_points(floor, 1.0, |_| true, &|| false);
    assert!(regions.zone_line_at([10.0, 1.0, 0.0]).is_some());
    assert_eq!(points(&up_to(10.0)), [] as [[f32; 3]; 0]);
    assert_eq!(points(&up_to(11.0)).len(), 1);
}
