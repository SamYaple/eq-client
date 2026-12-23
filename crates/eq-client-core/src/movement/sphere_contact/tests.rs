use super::*;

const WALL: [DVec3; 3] = [
    DVec3::new(0.0, -50.0, -50.0),
    DVec3::new(0.0, 50.0, 0.0),
    DVec3::new(0.0, -50.0, 50.0),
];

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}

#[test]
fn a_face_an_edge_and_a_corner_are_met_where_the_sphere_touches_them() {
    let face = contact(WALL, DVec3::new(10.0, -20.0, 0.0), DVec3::X * -20.0, 2.0).unwrap();
    assert!(near(face.fraction, 0.4) && face.outward == DVec3::X && !face.overlaps);
    assert_eq!(face.point, DVec3::new(0.0, -20.0, 0.0));
    // Past the lower edge by 1.2 of a radius of 2: 1.6 before the plane.
    let edge = contact(WALL, DVec3::new(10.0, -51.2, 0.0), DVec3::X * -20.0, 2.0).unwrap();
    assert!(near(edge.fraction, 0.42));
    assert!(edge.outward.distance(DVec3::new(0.8, -0.6, 0.0)) < 1e-9);
    // Over the upper corner by as much.
    let corner = contact(WALL, DVec3::new(10.0, 51.2, 0.0), DVec3::X * -20.0, 2.0).unwrap();
    assert!(near(corner.fraction, 0.42));
    assert!(corner.outward.distance(DVec3::new(0.8, 0.6, 0.0)) < 1e-9);
    for past in [-52.1, 52.1] {
        assert!(contact(WALL, DVec3::new(10.0, past, 0.0), DVec3::X * -20.0, 2.0).is_none());
    }
    assert!(contact(WALL, DVec3::new(10.0, 0.0, 0.0), DVec3::X * -7.9, 2.0).is_none());
}

#[test]
fn a_way_a_hair_toward_a_near_wall_has_its_length() {
    // The library's cast answered that this touches at the start.
    let from = DVec3::new(2.001_08, 0.0, 0.0);
    let along = DVec3::new(-0.000_1, 0.0, 0.097_5);
    assert!(contact(WALL, from, along, 2.0).is_none());
    let further = contact(WALL, from, along * 20.0, 2.0).unwrap();
    assert!(near(further.fraction, 0.54), "{further:?}");
}

#[test]
fn a_sphere_in_a_wall_is_held_from_going_further_in_and_from_nothing_else() {
    for (depth, overlaps) in [(0.0, false), (0.3, true), (1.9, true)] {
        let from = DVec3::new(2.0 - depth, 0.0, 0.0);
        let inward = contact(WALL, from, DVec3::new(-0.1, 0.0, 1.0), 2.0).unwrap();
        assert!(inward.fraction == 0.0 && inward.outward == DVec3::X);
        assert_eq!(inward.overlaps, overlaps);
        for free in [DVec3::Z, DVec3::Y, DVec3::new(0.1, 0.0, 1.0)] {
            assert!(contact(WALL, from, free, 2.0).is_none(), "{depth} {free}");
        }
    }
}

#[test]
fn no_sphere_goes_into_a_triangle_before_its_touch() {
    let mut seed = 0x2545_F491_4F6C_DD1D_u64;
    let mut next = |reach: f64| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (f64::from(u32::try_from(seed >> 32).unwrap()) / f64::from(u32::MAX) - 0.5) * 2.0 * reach
    };
    let (mut touches, mut misses) = (0, 0);
    for _ in 0..20_000 {
        let mut place = |reach| DVec3::new(next(reach), next(reach), next(reach));
        let corners = [place(5.0), place(5.0), place(5.0)];
        let (from, along) = (place(10.0), place(15.0));
        let apart = |share: f64| {
            let middle = from + along * share;
            middle.distance(nearest(corners, middle).0)
        };
        if apart(0.0) <= 1.5 {
            continue;
        }
        let end = contact(corners, from, along, 1.5).map_or(1.0, |hit| {
            touches += 1;
            assert!((apart(hit.fraction) - 1.5).abs() < 1e-6, "{hit:?}");
            hit.fraction
        });
        misses += i32::from(end >= 1.0);
        for part in 0..40 {
            assert!(apart(end * f64::from(part) / 40.0) > 1.5 - 1e-6);
        }
    }
    assert!(touches > 500 && misses > 5_000, "{touches} {misses}");
}
