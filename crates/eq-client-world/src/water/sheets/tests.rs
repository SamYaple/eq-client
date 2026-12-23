use super::*;
use eq_client_assets::MaterialMode;

/// A level piece 400 across, its corners at these heights, seen from above
/// or from below.
fn piece([a, b, c, d]: [f32; 4], up: bool) -> ZonePrimitive {
    let positions = vec![
        [0.0, a, 0.0],
        [400.0, b, 0.0],
        [0.0, c, 400.0],
        [400.0, d, 400.0],
    ];
    ZonePrimitive {
        normals: vec![[0.0, if up { 1.0 } else { -1.0 }, 0.0]; positions.len()],
        texture_coordinates: vec![[0.0; 2]; positions.len()],
        positions,
        indices: if up {
            vec![0, 2, 1, 1, 2, 3]
        } else {
            vec![0, 1, 2, 1, 3, 2]
        },
        texture: None,
        material_mode: MaterialMode::Opaque,
        light: Vec::new(),
    }
}

/// The sea of Erud's Crossing: the sheet that faces down hangs from its
/// corners, up to a unit under the level one that faces up.
fn crossing_sea() -> (Vec<ZonePrimitive>, Sheets) {
    let mut sea = vec![
        piece([-20.0625; 4], true),
        piece([-20.0625, -20.594, -20.344, -21.125], false),
        // The bed under it is no surface, and stays.
        piece([-20.9; 4], false),
    ];
    let liquids = [Some(Liquid::Water), Some(Liquid::Water), None];
    let sheets = Sheets::join(&mut sea, &[], &liquids);
    (sea, sheets)
}

fn heights(primitive: &ZonePrimitive) -> Vec<f32> {
    primitive.positions.iter().map(|[_, y, _]| *y).collect()
}

/// An eye between the two sheets would be behind both and see no water.
#[test]
fn the_side_seen_from_below_lies_at_the_height_of_the_side_seen_from_above() {
    let (sea, _) = crossing_sea();
    assert_eq!(heights(&sea[0]), [-20.0625; 4]);
    for height in heights(&sea[1]) {
        assert!((height + 20.0625).abs() < 1e-4, "{height}");
    }
    assert_eq!(heights(&sea[2]), [-20.9; 4]);
}

#[test]
fn sheets_of_other_water_stay_where_they_are() {
    // A pool of its own, 2 lower, and one past the edge of the first.
    let mut aside = piece([4.9; 4], false);
    for position in &mut aside.positions {
        position[0] += 500.0;
    }
    let mut pools = vec![piece([5.0; 4], true), piece([3.0; 4], false), aside];
    Sheets::join(&mut pools, &[], &[Some(Liquid::Water); 3]);
    assert_eq!(heights(&pools[1]), [3.0; 4]);
    assert_eq!(heights(&pools[2]), [4.9; 4]);
}

/// Zones' regions end up to a unit from the sheet; the view changes sides
/// at the sheet, once.
#[test]
fn the_drawn_sheet_is_where_the_view_changes_sides() {
    let (_, sheets) = crossing_sea();
    let place = |height: f32| Vec3::new(130.0, height, 170.0);
    for top in [-20.7, -20.1, -20.0625, -20.0, -19.5] {
        let regions = |at: Vec3| (at.y < top).then_some(());
        for step in -300..=300_i16 {
            let above = f32::from(step) * 0.01 + 0.005;
            let wet = sheets.liquid(place(-20.0625 + above), regions).is_some();
            assert_eq!(wet, above < 0.0, "{top} {above}");
        }
        // Past the water's edge the regions alone say.
        let aside = Vec3::new(-50.0, top - 0.01, 0.0);
        assert!(sheets.liquid(aside, regions).is_some());
        assert!(sheets.liquid(aside + Vec3::Y * 0.02, regions).is_none());
    }
    // A sheet with no liquid under it is no water to look through.
    assert!(sheets.liquid(place(-20.5), |_| None::<()>).is_none());
}

#[test]
fn the_way_from_the_eye_is_clear_up_to_the_sheet() {
    let (_, sheets) = crossing_sea();
    let eye = Vec3::new(130.0, -20.0625 + 0.1, 170.0);
    let clear = |eye: Vec3, reach: Vec3| sheets.clear(eye, reach);
    assert!((clear(eye, Vec3::new(0.5, -0.4, 0.5)) - 0.25).abs() < 1e-3);
    assert!((clear(eye - Vec3::Y * 0.2, Vec3::new(0.5, 0.4, 0.5)) - 0.25).abs() < 1e-3);
    for reach in [Vec3::new(0.5, -0.05, 0.5), Vec3::new(0.0, 0.5, 0.9)] {
        assert_eq!(clear(eye, reach).to_bits(), 1.0_f32.to_bits());
    }
    // From the shore out over the water, and across a cell's edge.
    let shore = Vec3::new(-0.2, -20.0625 + 0.1, 170.0);
    assert!((clear(shore, Vec3::new(0.8, -0.4, 0.0)) - 0.25).abs() < 1e-3);
    let edge = Vec3::new(255.8, -20.0625 + 0.1, 255.8);
    assert!((clear(edge, Vec3::new(0.5, -0.4, 0.5)) - 0.25).abs() < 1e-3);
    // Far from any water.
    let dry = Vec3::new(-900.0, 3.0, 0.0);
    assert_eq!(clear(dry, Vec3::NEG_Y).to_bits(), 1.0_f32.to_bits());
}
