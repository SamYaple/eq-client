use super::*;

#[test]
#[ignore = "requires the local Titanium zone and human model"]
fn south_kaladim_flight_can_back_away_after_climbing_into_low_headroom() {
    let directory = std::env::var_os("EQ_PROBE_INSTALL").expect("set EQ_PROBE_INSTALL");
    let directory = std::path::Path::new(&directory);
    let zone = eq_client_assets::load_zone_collision(directory, "kaladima").unwrap();
    let collision = zone_collision(&zone).unwrap();
    let human = eq_client_assets::characters::load_installed_character(
        directory,
        "kaladima",
        "HUM",
        &eq_client_assets::characters::CharacterArchives::default(),
    )
    .unwrap();
    let height = human.height();
    let feet = |x, z| {
        Vec3::from_array(eq_client_core::render_position(
            eq_client_core::WorldPosition {
                x,
                y: 11.0,
                z,
                heading: 0.0,
            },
        ))
    };
    let start = feet(473.0, 14.45);
    let uphill = Vec3::from_array(eq_client_core::render_vector([-1.0, 0.0, 0.0]));
    let mut position = start;
    for _ in 0..120 {
        position = collision.fly_step(position, uphill * 0.125, height);
    }
    let stop = position;
    let climb = (stop - start).dot(uphill);
    assert!(
        climb > 1.0 && climb < 10.0 && stop.y > start.y,
        "climb={climb} stop={stop:?} height={height}"
    );
    assert!(stop.distance(collision.fly_step(stop, uphill * 0.125, height)) < 0.001);
    // Session positions are spawn origins. Use the same offset as motion::input
    // before replaying the first backward sample at the low ceiling.
    let reported = feet(468.710_05, 16.875_88) - Vec3::Y * 3.750_000_2;
    let backward = -uphill * 1.280_000_1;
    let reversed = collision.fly_step(reported, backward, height);
    assert!(
        (reversed - reported).dot(-uphill) > 0.1 && reversed.y <= reported.y + 0.001,
        "at reported feet {reported:?}, reversing reached {reversed:?}, height={height}"
    );
    for blocked in [stop, reported] {
        position = blocked;
        for _ in 0..24 {
            position = collision.fly_step(position, -uphill * 0.125, height);
        }
        assert!(
            (blocked - position).dot(uphill) > 2.0 && position.y <= blocked.y + 0.001,
            "reverse from {blocked:?} reached {position:?}, height={height}"
        );
    }
}

#[test]
fn floor_support_preserves_authored_wld_winding_through_the_loader() {
    // This proves propagation, not an orientation convention by itself.
    // The renderer culls single-sided backs by this same winding, and
    // select_spots already accepts upward-authored geometric normals.
    // The standing/reachable F4 census supplies the real-data control.
    let directory = std::env::temp_dir().join(format!("floor-winding-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    eq_client_assets::testing::write_floor_winding(&directory);
    let zone = eq_client_assets::load_zone(&directory, "floor_winding").unwrap();
    let world = zone_collision(&zone).unwrap();
    assert_eq!(zone.collision.len(), 2);
    let drawn = zone
        .primitives
        .iter()
        .flat_map(|primitive| {
            primitive
                .indices
                .as_chunks::<3>()
                .0
                .iter()
                .map(move |triangle| {
                    triangle.map(|index| Vec3::from_array(primitive.positions[index as usize]))
                })
        })
        .collect::<Vec<_>>();
    for (index, sign) in [(0, 1.0), (1, -1.0)] {
        let solid = zone.collision[index].map(Vec3::from_array);
        assert_eq!(drawn[index], solid);
        let [a, b, c] = solid;
        assert!((b - a).cross(c - a).y * sign > 0.0);
        let center = (a + b + c) / 3.0;
        assert_eq!(world.ground(center, 0.1, 0.1).is_some(), sign > 0.0);
        assert!(
            world
                .ray_distance(center + Vec3::Y, -Vec3::Y, 2.0)
                .is_some()
        );
    }
    std::fs::remove_dir_all(directory).unwrap();
}
