#[test]
fn reported_positions_sit_a_size_and_model_scaled_offset_above_the_feet() {
    let offset = super::z_offset;
    assert!((offset(1, 6.0) - 3.75).abs() < 0.0001); // human
    assert!((offset(10, 9.0) - 5.625).abs() < 0.0001); // ogre
    assert!((offset(8, 4.0) - 0.56).abs() < 0.0001); // dwarf, race 8 in races.h
    assert!((offset(437, 10.0) - 1.054).abs() < 0.0001); // Dragon2
    // Players arrive with size 0, which means the race's default.
    assert!((offset(1, 0.0) - 3.75).abs() < 0.0001);
    assert!((offset(10, 0.0) - 5.625).abs() < 0.0001);
    assert!((offset(12, f32::NAN) - 1.875).abs() < 0.0001); // gnome
}

#[test]
fn remote_models_hang_their_soles_by_their_drawn_scale() {
    let offset = super::drawn_feet_offset;
    // A classic model drawn at size × 0.2 hangs 0.625 × size.
    assert!((offset(6.0 * 0.2) - 3.75).abs() < 0.0001); // human, as z_offset
    assert!((offset(4.8 * 0.2) - 3.0).abs() < 0.0001); // Coldain
    // A model drawn smaller than its size hangs by its scale.
    assert!((offset(0.54) - 1.6875).abs() < 0.0001);
}

/// A ramp rising `grade` units per unit along world x, in renderer
/// coordinates, and the floor's height at a world x.
fn ramp(grade: f32) -> crate::movement::CollisionWorld {
    let corner = |x: f32, y: f32| {
        glam::Vec3::from_array(super::render_position(super::WorldPosition {
            x,
            y,
            z: grade * x,
            heading: 0.0,
        }))
        .to_array()
    };
    crate::movement::CollisionWorld::new([
        [
            corner(-100.0, -20.0),
            corner(300.0, 20.0),
            corner(300.0, -20.0),
        ],
        [
            corner(-100.0, -20.0),
            corner(-100.0, 20.0),
            corner(300.0, 20.0),
        ],
    ])
    .unwrap()
}

/// Both programs' fall for a spawn on the ground: the default gravity of
/// 0.4 a step and the vertical D of 0.99 (Decompile R-z).
const FALL: super::CarriedFall = super::CarriedFall {
    gravity: 0.4,
    kept: 0.99,
    underworld: None,
};

/// The most a carried spawn on a ramp of `grade` is drawn over the floor,
/// walking 11.8 units a second, reported on the floor every 5 s with no
/// vertical motion as `EQEmu` and P99 report a walking NPC, drawn at
/// `fps`; it is never drawn under the floor.
fn most_over_the_ramp(grade: f32, fps: u16) -> f32 {
    let (size, speed) = (6.0, 11.8);
    let feet = super::drawn_feet_offset(size * 0.2);
    let world = ramp(grade);
    let mut previous = None;
    let mut most = 0.0_f32;
    for frame in 0..=fps * 10 {
        let t = f32::from(frame) / f32::from(fps);
        let report = (t / 5.0).floor() * 5.0;
        if (t - report).abs() < 1e-6 {
            previous = None;
        }
        let x = speed * t;
        let reported_z = grade * speed * report + feet;
        let soles = glam::Vec3::from_array(super::render_position(super::WorldPosition {
            x,
            y: 0.0,
            z: reported_z - feet,
            heading: 0.0,
        }));
        let steps = 20.0 / f32::from(fps);
        let drawn = super::carried_soles(&world, previous, soles, feet, FALL, steps);
        let floor = super::render_position(super::WorldPosition {
            x,
            y: 0.0,
            z: grade * x,
            heading: 0.0,
        })[1];
        assert!(
            drawn.height >= floor - 0.01,
            "grade {grade} at {fps} fps, {t:.2} s: drawn {}, under the floor {floor}",
            drawn.height
        );
        most = most.max(drawn.height - floor);
        previous = Some(drawn);
    }
    most
}

#[test]
fn a_carried_spawn_keeps_to_the_floor_up_a_slope_and_falls_down_one() {
    // Up to 55°, the steepest P99 walks an NPC on, which the floor test
    // of 45.6° once refused, leaving it at each report's height. Going
    // up it stands on the floor at once; going down it falls onto it
    // under gravity, as the programs' do, a little over it.
    let steepest = 55.0_f32.to_radians().tan();
    for grade in [0.05_f32, 0.19, 0.45, 0.99, steepest] {
        for fps in [60_u16, 10] {
            let over = most_over_the_ramp(grade, fps);
            assert!(over < 0.01, "up {grade} at {fps} fps: {over} over");
        }
    }
    // Going down, the most it is drawn over the floor is the lag the
    // programs' fall gives (6.335), measured at 60 frames a second, the
    // largest: none to 19%, 0.05 at 0.45, 0.34 at 45° and 0.78 at 55°
    // (0.64 and 0.10 at 30 and 10 frames a second).
    for (grade, lag) in [
        (0.05_f32, 0.01),
        (0.19, 0.01),
        (0.45, 0.05),
        (0.99, 0.35),
        (steepest, 0.8),
    ] {
        for fps in [60_u16, 30, 10] {
            let over = most_over_the_ramp(-grade, fps);
            assert!(
                over < lag,
                "down {grade} at {fps} fps: {over} over the floor, against the fall's lag of {lag}"
            );
        }
    }
    // Held at the reported height, as before, it loses the floor two
    // seconds into a 19% climb and is drawn 4.5 under the hill.
    let world = ramp(0.19);
    let soles = glam::Vec3::from_array(super::render_position(super::WorldPosition {
        x: 11.8 * 2.0,
        ..Default::default()
    }));
    assert!((super::grounded_soles(&world, soles, 6.0) - soles.y).abs() < 0.001);
}

#[test]
fn a_carried_spawn_keeps_to_the_floor_nearest_its_soles() {
    // A deck two over the ground, and a slab three over the deck.
    let plate = |y: f32, half: f32| {
        [
            [[-half, y, -half], [half, y, half], [half, y, -half]],
            [[-half, y, -half], [-half, y, half], [half, y, half]],
        ]
    };
    let world = crate::movement::CollisionWorld::new(
        [plate(0.0, 50.0), plate(2.0, 20.0), plate(5.0, 10.0)].concat(),
    )
    .unwrap();
    let standing = |x: f32| super::DrawnSoles {
        height: 2.0,
        spot: glam::Vec2::new(x, 0.0),
        fall: Some(0.0),
    };
    // A long frame: the reach up takes in the slab, yet it stays on the
    // deck.
    let on = super::carried_soles(
        &world,
        Some(standing(0.0)),
        glam::Vec3::new(2.0, 2.0, 0.0),
        3.75,
        FALL,
        3.0,
    );
    assert!(
        (on.height - 2.0).abs() < 0.001 && on.fall == Some(0.0),
        "{on:?}"
    );
    // Off the deck's end, it falls to the ground under it.
    let mut drawn = super::carried_soles(
        &world,
        Some(standing(19.0)),
        glam::Vec3::new(21.0, 2.0, 0.0),
        3.75,
        FALL,
        1.0 / 3.0,
    );
    assert!(
        drawn.height < 2.0 && drawn.fall.is_some_and(|speed| speed < 0.0),
        "{drawn:?}"
    );
    for _ in 0..30 {
        drawn = super::carried_soles(
            &world,
            Some(drawn),
            glam::Vec3::new(21.0, 2.0, 0.0),
            3.75,
            FALL,
            1.0 / 3.0,
        );
    }
    assert!(
        drawn.height.abs() < 0.001 && drawn.fall == Some(0.0),
        "{drawn:?}"
    );
}

#[test]
fn a_carried_spawn_off_a_drop_reaches_the_floor_within_a_report_gap() {
    // Pair 967 of the 11-01 P99 sitting: on the floor at a report, then a
    // 16-unit drop. Under the zone's default gravity it lands well inside
    // the report's 1 s gap, at 60 and at 10 frames a second, where the
    // carried height stayed 16 over it.
    let plate = |y: f32, from: f32, to: f32| {
        [
            [[from, y, -20.0], [to, y, 20.0], [to, y, -20.0]],
            [[from, y, -20.0], [from, y, 20.0], [to, y, 20.0]],
        ]
    };
    let world = crate::movement::CollisionWorld::new(
        [plate(16.0, -20.0, 0.0), plate(0.0, 0.0, 40.0)].concat(),
    )
    .unwrap();
    for fps in [60_u16, 10] {
        let mut drawn = None;
        let mut landed = None;
        for frame in 0..=fps {
            let t = f32::from(frame) / f32::from(fps);
            // Running 30 units a second off the edge at x 0, carried at
            // the report's height.
            let soles = glam::Vec3::new(-5.0 + 30.0 * t, 16.0, 0.0);
            let next =
                super::carried_soles(&world, drawn, soles, 3.75, FALL, 20.0 / f32::from(fps));
            if landed.is_none() && soles.x > 0.0 && next.height.abs() < 0.001 {
                landed = Some(t);
            }
            drawn = Some(next);
        }
        assert!(
            landed.is_some_and(|t| t < 0.7),
            "{fps} fps: landed at {landed:?}"
        );
    }
}

#[test]
fn a_carried_runner_reported_over_its_floor_falls_onto_it_and_keeps_to_it() {
    // Pair 967 of the 11-01 P99 sitting: a size 4.5 player running 30
    // units a second down a 27° slope, reported with its soles 1.4 over
    // our floor and carried at that height. It falls onto the floor and
    // follows it down, where the report's height held it 16 over it.
    let grade = -27.0_f32.to_radians().tan();
    let world = ramp(grade);
    let size = 4.5;
    for fps in [60_u16, 10] {
        let mut drawn = None;
        let mut over = 0.0_f32;
        for frame in 0..=fps {
            let t = f32::from(frame) / f32::from(fps);
            let x = 30.0 * t;
            let soles = glam::Vec3::from_array(super::render_position(super::WorldPosition {
                x,
                y: 0.0,
                z: 1.4,
                heading: 0.0,
            }));
            let next = super::carried_soles(
                &world,
                drawn,
                soles,
                super::drawn_feet_offset(size * 0.2),
                FALL,
                20.0 / f32::from(fps),
            );
            let floor = super::render_position(super::WorldPosition {
                x,
                y: 0.0,
                z: grade * x,
                heading: 0.0,
            })[1];
            assert!(
                next.height >= floor - 0.01,
                "{fps} fps at {t:.2} s: {next:?} under {floor}"
            );
            if t > 0.3 {
                over = over.max(next.height - floor);
            }
            drawn = Some(next);
        }
        assert!(over < 1.5, "{fps} fps: {over} over the floor after 0.3 s");
    }
}

#[test]
fn a_carried_flyer_stays_at_its_reported_height() {
    let world = ramp(0.0);
    let soles = glam::Vec3::Y * 9.0;
    let first = super::carried_soles(&world, None, soles, 3.75, FALL, 0.0);
    assert!(
        (first.height - 9.0).abs() < 0.001 && first.fall.is_none(),
        "{first:?}"
    );
    let on = glam::Vec3::new(1.0, 9.0, 0.0);
    let next = super::carried_soles(&world, Some(first), on, 3.75, FALL, 1.0 / 3.0);
    assert!(
        (next.height - 9.0).abs() < 0.001 && next.fall.is_none(),
        "{next:?}"
    );
    // Come down within reach of the floor, it falls onto it.
    let low = glam::Vec3::new(2.0, 3.0, 0.0);
    let mut drawn = super::carried_soles(&world, Some(next), low, 3.75, FALL, 1.0 / 3.0);
    assert!(
        (drawn.height - 3.0).abs() < 0.001 && drawn.fall == Some(0.0),
        "{drawn:?}"
    );
    for _ in 0..20 {
        drawn = super::carried_soles(&world, Some(drawn), low, 3.75, FALL, 1.0 / 3.0);
    }
    assert!(
        drawn.height.abs() < 0.001 && drawn.fall == Some(0.0),
        "{drawn:?}"
    );
}

#[test]
fn a_reported_zero_speed_is_distinct_from_unknown_gravity() {
    let world = ramp(0.0);
    let soles = glam::Vec3::Y * 40.0;
    let unknown = super::reported_soles(&world, soles, 3.75, None);
    assert_eq!((unknown.height, unknown.fall), (40.0, None));
    for speed in [f32::NAN, f32::INFINITY] {
        assert_eq!(
            super::reported_soles(&world, soles, 3.75, Some(speed)),
            unknown
        );
    }
    for fps in [10_u16, 60] {
        let mut at = super::reported_soles(&world, soles, 3.75, Some(0.0));
        assert_eq!((at.height, at.fall), (40.0, Some(0.0)));
        for _ in 0..fps * 2 {
            at = super::carried_soles(&world, Some(at), soles, 3.75, FALL, 20.0 / f32::from(fps));
        }
        assert!(at.height.abs() < 0.001);
        assert_eq!(at.fall, Some(0.0));
    }
}

/// A jumper's soles over a flat floor at height 0, drawn at 60 frames a
/// second from reports of (frame, height over the floor, vertical speed in
/// units a second), for `frames`: the height drawn each frame, and at each
/// report how far the report moved it from where it was drawn.
fn jumper(reports: &[(u16, f32, f32)], frames: u16) -> (Vec<f32>, Vec<f32>) {
    let world = ramp(0.0);
    let stand = 3.75;
    let mut drawn: Option<super::DrawnSoles> = None;
    let mut reports = reports.iter().copied().peekable();
    let (mut heights, mut moved) = (Vec::new(), Vec::new());
    for frame in 0..frames {
        let next = if let Some((_, height, speed)) = reports.next_if(|report| report.0 == frame) {
            moved.push(height - drawn.map_or(height, |drawn| drawn.height));
            super::reported_soles(&world, glam::Vec3::Y * height, stand, Some(speed * 0.05))
        } else {
            let soles = glam::Vec3::Y * drawn.unwrap().height;
            super::carried_soles(&world, drawn, soles, stand, FALL, 1.0 / 3.0)
        };
        heights.push(next.height);
        drawn = Some(next);
    }
    (heights, moved)
}

#[test]
fn a_jumper_reported_in_the_air_goes_up_and_comes_down_between_its_reports() {
    // A standing jump as a second client saw it on the local server on
    // 12-01: on the floor, then 3.2 over it rising 26.2 a second, 0.3 s
    // (18 frames) later 4.3 over it falling 14.1 a second, and on the
    // floor again 0.82 s after that. Drawn from rest at each report it
    // fell to the floor after the first, was put back 4.45 up by the
    // second and hung there until the third put it down.
    let reports = [
        (0, 0.0, 0.0),
        (30, 3.2, 26.2),
        (48, 4.3, -14.1),
        (97, 0.0, 0.0),
    ];
    let (heights, moved) = jumper(&reports, 120);
    // After the first report in the air it goes on up, over the top and
    // down, and is never back on the floor before the second.
    let rising = &heights[30..48];
    let top = rising.iter().copied().fold(0.0_f32, f32::max);
    assert!(top > 4.5 && top < 6.5, "{rising:?}");
    assert!(rising.iter().all(|height| *height > 3.0), "{rising:?}");
    // So the second report moves it about a unit, where it moved it 4.45.
    assert!(moved[2].abs() < 1.5, "{moved:?}");
    // From there it falls at the speed reported, onto the floor, where
    // the last report finds it.
    let falling = &heights[48..97];
    assert!(
        falling.windows(2).all(|pair| pair[1] <= pair[0]),
        "{falling:?}"
    );
    let landed = falling
        .iter()
        .position(|height| height.abs() < 1e-3)
        .unwrap();
    assert!(landed > 6 && landed < 15, "{landed}: {falling:?}");
    assert!(moved[3].abs() < 1e-3, "{moved:?}");
    assert!(heights[97..].iter().all(|height| height.abs() < 1e-3));
}

#[test]
fn a_spawn_reported_leaving_the_floor_leaves_it() {
    // Reported on the floor at the player's own launch speed, 2.2275 a
    // step, and not again: it goes up about a jump's height and comes back
    // down in about a jump's time.
    let (heights, _) = jumper(&[(0, 0.0, 2.2275 * 20.0)], 60);
    let top = heights.iter().copied().fold(0.0_f32, f32::max);
    assert!(top > 5.0 && top < 6.5, "{top}: {heights:?}");
    let down = 1 + heights[1..]
        .iter()
        .position(|height| height.abs() < 1e-3)
        .unwrap();
    assert!(down > 28 && down < 38, "{down}: {heights:?}");
    assert!(heights[down..].iter().all(|height| height.abs() < 1e-3));
    // One reported a little under the floor stands on it, and leaves from
    // there if it is going up.
    let world = ramp(0.0);
    let under = glam::Vec3::Y * -0.5;
    let up = super::reported_soles(&world, under, 3.75, Some(1.0));
    assert_eq!((up.height, up.fall), (0.0, Some(1.0)));
    let down = super::reported_soles(&world, under, 3.75, Some(-1.0));
    assert_eq!((down.height, down.fall), (0.0, Some(0.0)));
}

#[test]
fn a_jumper_under_a_floor_above_is_stopped_by_it_and_comes_back_down() {
    // A floor at 0 and a second one 8 over it, as thin as a face. A
    // jumper reported 3.2 up rising 26.2 a second would rise to 5.2: its
    // origin, 3.75 over its soles, is stopped under the upper floor, and
    // it is not stood on that floor as one whose soles came under a step
    // would be.
    let level = |y: f32| {
        [
            [[-50.0, y, -50.0], [50.0, y, 50.0], [50.0, y, -50.0]],
            [[-50.0, y, -50.0], [-50.0, y, 50.0], [50.0, y, 50.0]],
        ]
    };
    let world =
        crate::movement::CollisionWorld::new(level(0.0).into_iter().chain(level(8.0))).unwrap();
    let mut drawn = super::reported_soles(&world, glam::Vec3::Y * 3.2, 3.75, Some(26.2 * 0.05));
    let mut top = drawn.height;
    for _ in 0..60 {
        let soles = glam::Vec3::Y * drawn.height;
        drawn = super::carried_soles(&world, Some(drawn), soles, 3.75, FALL, 1.0 / 3.0);
        top = top.max(drawn.height);
    }
    assert!(top > 4.2 && top < 4.25, "{top}");
    assert!(
        drawn.height.abs() < 1e-3 && drawn.fall == Some(0.0),
        "{drawn:?}"
    );
}

#[test]
fn a_runner_reported_climbing_with_its_slope_keeps_to_the_floor() {
    // A runner going up a ramp at 30 a second, reported every 0.3 s on
    // the floor with the ramp's own rise as its vertical speed: it is
    // drawn on the ramp, not hopping at each report.
    for grade in [0.1_f32, 0.45, 1.0] {
        let world = ramp(grade);
        let mut drawn: Option<super::DrawnSoles> = None;
        for frame in 0..180_u16 {
            let x = f32::from(frame) * 0.5;
            let floor = grade * x;
            let soles = |height: f32| {
                glam::Vec3::from_array(super::render_position(super::WorldPosition {
                    x,
                    y: 0.0,
                    z: height,
                    heading: 0.0,
                }))
            };
            let next = if frame % 18 == 0 {
                super::reported_soles(&world, soles(floor), 3.75, Some(grade * 30.0 * 0.05))
            } else {
                let at = soles(drawn.unwrap().height);
                super::carried_soles(&world, drawn, at, 3.75, FALL, 1.0 / 3.0)
            };
            assert!(
                (next.height - floor).abs() < 0.01,
                "grade {grade}, frame {frame}: {next:?} over {floor}"
            );
            drawn = Some(next);
        }
    }
}

struct Sea;
impl crate::movement::Liquids for Sea {
    fn liquid_at(&self, point: glam::Vec3) -> Option<crate::movement::Liquid> {
        (point.y < 20.0).then_some(crate::movement::Liquid::Water)
    }
    fn passes_through(&self, _: glam::Vec3, _: glam::Vec3, _: crate::movement::Liquid) -> bool {
        false
    }
    fn within(&self, _: glam::Vec3, _: glam::Vec3) -> Option<Box<dyn crate::movement::Liquids>> {
        Some(Box::new(Self))
    }
}

#[test]
fn a_swimmer_reported_going_up_is_not_thrown_as_a_jumper_is() {
    // Gravity does not take a swimmer, so one reported in water with a
    // vertical speed keeps the rule it had: in mid-water it stays at its
    // carried height.
    let world = ramp(0.0).with_liquids(Sea);
    let soles = glam::Vec3::Y * 9.0;
    let wet = super::reported_soles(&world, soles, 3.75, Some(1.3));
    assert_eq!((wet.height, wet.fall), (9.0, None));
    assert_eq!(super::reported_soles(&world, soles, 3.75, Some(0.0)), wet);
    // Over the water the same report is a jumper's.
    let dry = super::reported_soles(&world, glam::Vec3::Y * 30.0, 3.75, Some(1.3));
    assert_eq!((dry.height, dry.fall), (30.0, Some(1.3)));
    // An unestablished gravity mode retains the conservative old behavior.
    let still = super::reported_soles(&world, glam::Vec3::Y * 30.0, 3.75, None);
    assert_eq!((still.height, still.fall), (30.0, None));
}

#[test]
fn a_spawn_that_falls_into_water_stops_under_the_surface() {
    // The 12-01 two-client look: a player ran off a ledge over water and
    // was drawn falling on through it to the bed, 12.6 under where its
    // next report had it swimming. Water under 20 over a bed at 0: one
    // reported falling at 40 comes down into the water and is held with
    // its origin just under the surface, however long the next report
    // takes.
    let world = ramp(0.0).with_liquids(Sea);
    let stand = 3.75;
    let mut drawn = super::reported_soles(&world, glam::Vec3::Y * 40.0, stand, Some(-0.5));
    assert_eq!((drawn.height, drawn.fall), (40.0, Some(-0.5)));
    let mut lowest = f32::MAX;
    for _ in 0..240 {
        let soles = glam::Vec3::Y * drawn.height;
        drawn = super::carried_soles(&world, Some(drawn), soles, stand, FALL, 1.0 / 3.0);
        lowest = lowest.min(drawn.height);
    }
    // Its origin, `stand` over its soles, is in the water, less than a
    // frame's fall under the surface.
    let origin = drawn.height + stand;
    assert!(origin < 20.0 && origin > 18.0, "{origin}");
    assert!((lowest - drawn.height).abs() < 1e-6, "{lowest} {drawn:?}");
    // Over a dry floor the same fall lands on it.
    let dry = ramp(0.0);
    let mut drawn = super::reported_soles(&dry, glam::Vec3::Y * 40.0, stand, Some(-0.5));
    for _ in 0..240 {
        let soles = glam::Vec3::Y * drawn.height;
        drawn = super::carried_soles(&dry, Some(drawn), soles, stand, FALL, 1.0 / 3.0);
    }
    assert!(drawn.height.abs() < 1e-3, "{drawn:?}");
    // And one wading on the bed, its origin under water, keeps to the bed.
    let mut wading = super::reported_soles(&world, glam::Vec3::Y * 0.5, stand, None);
    for _ in 0..10 {
        let soles = glam::Vec3::Y * wading.height;
        wading = super::carried_soles(&world, Some(wading), soles, stand, FALL, 1.0 / 3.0);
    }
    assert!(wading.height.abs() < 1e-3, "{wading:?}");
}

/// Spawn 119 of the 11-01 local `EQEmu` look, carried from a report
/// along its heading at its walk for one of its two long gaps, at 60
/// frames a second, over the floor Live's floor run found under its
/// carried spot (npc-motion/floor-run-eqemu-1316Z-119.txt): its height
/// at each twentieth of the gap, up to where the collision ends, between
/// the last twentieth with a floor and the first without. Past that edge
/// is a surface `above` the last floor, if any, in a zone whose top is
/// `top` and whose underworld is -500. Gives where its soles were drawn
/// at the gap's end, the lowest they were drawn, and that last floor.
fn spawn_119(gap: usize, above: Option<f32>, top: f32) -> (super::DrawnSoles, f32, f32) {
    // From the report, at the report's height, to where the walk took it
    // after the gap's seconds (EQ x, y, z).
    let (x0, y0, z0, x1, y1, seconds) = [
        (
            -989.0_f32,
            1213.1_f32,
            15.2_f32,
            -1415.7_f32,
            1499.7_f32,
            49.094_f32,
        ),
        (-1476.9, 1291.6, 2.4, -2108.0, 1295.5, 60.278),
    ][gap];
    let floors: &[f32] = [
        &[
            13.5, 12.3, 11.2, 11.1, 10.1, 9.1, 8.6, 9.0, 10.3, 12.3, 19.7, 33.5, 49.2, 62.7, 75.2,
            85.4, 95.2,
        ][..],
        &[-4.3; 14][..],
    ][gap];
    #[allow(clippy::cast_precision_loss)]
    let edge = (floors.len() as f32 - 0.6) / 20.0;
    let feet = 3.75;
    let render = |x: f32, y: f32, z: f32| {
        super::render_position(super::WorldPosition {
            x,
            y,
            z,
            heading: 0.0,
        })
    };
    let along = |share: f32| (x0 + (x1 - x0) * share, y0 + (y1 - y0) * share);
    // A strip 40 wide along the path, from `from` to `to` of the way,
    // rising from one height to another.
    let (dx, dy) = (x1 - x0, y1 - y0);
    let length = dx.hypot(dy);
    let (nx, ny) = (-dy / length * 20.0, dx / length * 20.0);
    let strip = |(from, low): (f32, f32), (to, high): (f32, f32)| {
        let ((ax, ay), (bx, by)) = (along(from), along(to));
        let (a, b, c, d) = (
            render(ax + nx, ay + ny, low),
            render(ax - nx, ay - ny, low),
            render(bx - nx, by - ny, high),
            render(bx + nx, by + ny, high),
        );
        [[a, c, b], [a, d, c]]
    };
    let last = floors[floors.len() - 1];
    #[allow(clippy::cast_precision_loss)]
    let mut points: Vec<(f32, f32)> = floors
        .iter()
        .enumerate()
        .map(|(at, &height)| (at as f32 / 20.0, height))
        .collect();
    points[0].0 = -0.05;
    points.push((edge, last));
    let mut triangles: Vec<_> = points
        .windows(2)
        .flat_map(|pair| strip(pair[0], pair[1]))
        .collect();
    if let Some(above) = above {
        triangles.extend(strip((edge, last + above), (1.05, last + above)));
    }
    let world = crate::movement::CollisionWorld::new(triangles).unwrap();
    let fall = super::CarriedFall {
        underworld: Some(super::UnderworldReturn {
            underworld: -500.0,
            highest: top - 10.0,
            search_from: 32_000.0,
        }),
        ..FALL
    };
    let fps = 60.0;
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let frames = (seconds * fps) as u32;
    let soles_z = z0 - feet;
    let mut drawn = None;
    let mut lowest = f32::MAX;
    for frame in 0..=frames {
        #[allow(clippy::cast_precision_loss)]
        let (x, y) = along(frame as f32 / fps / seconds);
        let soles = glam::Vec3::from_array(render(x, y, soles_z));
        let next = super::carried_soles(&world, drawn, soles, feet, fall, 20.0 / fps);
        lowest = lowest.min(next.height);
        drawn = Some(next);
    }
    (drawn.unwrap(), lowest, last)
}

#[test]
fn a_carried_spawn_fallen_under_the_zone_is_put_back_on_its_top_surface() {
    // Spawn 119's gaps, with a surface 60 over the floor past the edge:
    // it falls where its floor ends, comes to the zone's underworld well
    // before the next report, and is put on that surface, which it then
    // stands on.
    for gap in [0, 1] {
        let (drawn, lowest, last) = spawn_119(gap, Some(60.0), 10_000.0);
        assert!(lowest < -490.0, "gap {gap}: lowest {lowest}");
        assert!(
            (drawn.height - (last + 60.0)).abs() < 0.01 && drawn.fall == Some(0.0),
            "gap {gap}: {drawn:?}"
        );
        // Within 10 of the zone's top, that surface is too high: it is
        // left be, falling on.
        let (drawn, _, _) = spawn_119(gap, Some(60.0), last + 65.0);
        assert!(
            drawn.height < -500.0 && drawn.fall.is_some_and(|speed| speed < 0.0),
            "gap {gap}: {drawn:?}"
        );
    }
}

#[test]
fn a_carried_spawn_walked_off_the_world_falls_on() {
    // Spawn 119 in the look: past the collision's edge there is no
    // surface over or under its carried spot, so nothing puts it back.
    // The program's search finds none either and puts it at -1e27, so
    // it is lost from view on both clients (6.362).
    for gap in [0, 1] {
        let (drawn, lowest, _) = spawn_119(gap, None, 10_000.0);
        assert!(
            drawn.height < -500.0 && (drawn.height - lowest).abs() < 0.001,
            "gap {gap}: {drawn:?}"
        );
    }
    // Without a zone header, nothing puts back a spawn under the zone.
    let world = ramp(0.0);
    let falling = super::DrawnSoles {
        height: -600.0,
        spot: glam::Vec2::ZERO,
        fall: Some(-8.0),
    };
    let soles = glam::Vec3::new(0.0, -600.0, 0.0);
    let drawn = super::carried_soles(&world, Some(falling), soles, 3.75, FALL, 1.0);
    assert!(drawn.height < -600.0, "{drawn:?}");
    // With one, it is put on the floor over it.
    let fall = super::CarriedFall {
        underworld: Some(super::UnderworldReturn {
            underworld: -500.0,
            highest: 990.0,
            search_from: 32_000.0,
        }),
        ..FALL
    };
    // Searched from 32,000, the height is good to a few thousandths;
    // the next step's landing stands it on the floor.
    let drawn = super::carried_soles(&world, Some(falling), soles, 3.75, fall, 1.0);
    assert!(drawn.height.abs() < 0.01, "{drawn:?}");
    let drawn = super::carried_soles(&world, Some(drawn), soles, 3.75, fall, 1.0);
    assert!(
        drawn.height.abs() < 0.001 && drawn.fall == Some(0.0),
        "{drawn:?}"
    );
}

#[test]
fn a_correction_slides_evenly_onto_the_carried_point_within_a_tenth_of_a_second() {
    // A runner at 30 units a second, carried on with no report: drawn at
    // its carried point each frame, never behind it.
    let mut none = super::Correction::default();
    for frame in 0..60_u8 {
        let target = glam::Vec3::X * 30.0 * f32::from(frame) / 60.0;
        assert!(none.advance(target, 1.0 / 60.0).distance(target) < 1e-6);
    }
    // A report 4 units ahead of where it was drawn: drawn where it was at
    // first, half way at 0.05 s, on the carried point from 0.1 s.
    let drawn = glam::Vec3::new(10.0, 0.0, 0.0);
    let target = glam::Vec3::new(14.0, 0.0, 0.0);
    let mut correction = super::Correction::new(drawn, target);
    assert!(correction.advance(target, 0.0).distance(drawn) < 1e-6);
    let half = correction.advance(target, 0.05);
    assert!(
        half.distance(glam::Vec3::new(12.0, 0.0, 0.0)) < 1e-4,
        "{half}"
    );
    let moved = target + glam::Vec3::X * 1.5;
    assert!(correction.advance(moved, 0.05).distance(moved) < 1e-4);
    assert!(correction.advance(moved, 1.0).distance(moved) < 1e-6);
}

#[test]
fn remote_models_stand_on_a_floor_near_their_soles() {
    let floor = [
        [[-20.0, 0.0, -20.0], [20.0, 0.0, 20.0], [20.0, 0.0, -20.0]],
        [[-20.0, 0.0, -20.0], [-20.0, 0.0, 20.0], [20.0, 0.0, 20.0]],
    ];
    let world = crate::movement::CollisionWorld::new(floor).unwrap();
    let soles = |y: f32| super::grounded_soles(&world, glam::Vec3::Y * y, 4.0);
    // Reported two under the floor, as a walked mob's z puts it, it lands;
    // two over, as a flyer or a mob on a lift, it stays.
    assert!(soles(-2.0).abs() < 0.001);
    assert!((soles(2.0) - 2.0).abs() < 0.001);
    // It reaches up 0.6 × size to a floor above its soles, and no further.
    assert!(soles(-2.39).abs() < 0.001);
    assert!((soles(-2.41) + 2.41).abs() < 0.001);
    // It reaches down only 0.5, the measured excess of a standing spawn.
    assert!(soles(0.49).abs() < 0.001);
    assert!((soles(0.51) - 0.51).abs() < 0.001);
    assert!((soles(5.0) - 5.0).abs() < 0.001);
}

/// The soles on the ramp at a world x and y, in renderer coordinates.
fn on_ramp(grade: f32, x: f32, y: f32) -> glam::Vec3 {
    glam::Vec3::from_array(super::render_position(super::WorldPosition {
        x,
        y,
        z: grade * x,
        heading: 0.0,
    }))
}

#[test]
fn a_corpse_pitches_to_the_slope_it_lies_along() {
    // A size 6 skeleton lying 6 behind its soles, facing up the ramp
    // (world +x, the renderer's -Z), then down it.
    for grade in [0.1_f32, 0.3, 0.45, -0.45] {
        let world = ramp(grade);
        let slope = grade.atan();
        let soles = on_ramp(grade, 0.0, 0.0);
        for (yaw, raised) in [(std::f32::consts::PI, slope), (0.0, -slope)] {
            let tilt = super::corpse_tilt(&world, soles, yaw, -6.0, 6.0);
            // A negative pitch raises the way it faces.
            assert!(
                (-tilt.pitch - raised).abs() < 1.0_f32.to_radians(),
                "grade {grade}, yaw {yaw}: {tilt:?}"
            );
            assert!(tilt.roll.abs() < 1e-4, "{tilt:?}");
            // Turned by it, the way it faces runs up the slope as the
            // floor does.
            let facing = glam::Quat::from_rotation_y(yaw) * tilt.rotation() * glam::Vec3::Z;
            let along = glam::Vec2::new(facing.x, facing.z).length();
            assert!(((facing.y / along).atan() - raised).abs() < 1.0_f32.to_radians());
        }
        // Lying ahead of its soles instead, on an even slope, it leans
        // the same.
        let ahead = super::corpse_tilt(&world, soles, std::f32::consts::PI, 6.0, 6.0);
        assert!(
            (-ahead.pitch - slope).abs() < 1.0_f32.to_radians(),
            "grade {grade}: {ahead:?}"
        );
    }
    // A slope steeper than 35° is followed only so far.
    let world = ramp(0.9);
    let tilt = super::corpse_tilt(&world, glam::Vec3::ZERO, std::f32::consts::PI, -6.0, 6.0);
    assert!((tilt.pitch + super::MOST_TILT).abs() < 1e-5, "{tilt:?}");
}

#[test]
fn a_corpse_samples_the_floor_where_its_body_lies() {
    // Level ground behind a crest at world x = 0, falling 0.3 a unit
    // past it; the corpse faces over the crest (world +x).
    let grade = 0.3_f32;
    let corner = |x: f32, y: f32| {
        super::render_position(super::WorldPosition {
            x,
            y,
            z: if x > 0.0 { -grade * x } else { 0.0 },
            heading: 0.0,
        })
    };
    let world = crate::movement::CollisionWorld::new([
        [corner(-50.0, -20.0), corner(0.0, 20.0), corner(0.0, -20.0)],
        [corner(-50.0, -20.0), corner(-50.0, 20.0), corner(0.0, 20.0)],
        [corner(0.0, -20.0), corner(50.0, 20.0), corner(50.0, -20.0)],
        [corner(0.0, -20.0), corner(0.0, 20.0), corner(50.0, 20.0)],
    ])
    .unwrap();
    let yaw = std::f32::consts::PI;
    // Lying behind, on the level, it lies level; lying ahead, over the
    // crest, it pitches down the fall.
    let behind = super::corpse_tilt(&world, glam::Vec3::ZERO, yaw, -6.0, 6.0);
    assert!(behind.upright(), "{behind:?}");
    let ahead = super::corpse_tilt(&world, glam::Vec3::ZERO, yaw, 6.0, 6.0);
    assert!(
        (ahead.pitch - grade.atan()).abs() < 1.0_f32.to_radians(),
        "{ahead:?}"
    );
    assert!(ahead.roll.abs() < 1e-4, "{ahead:?}");
}

#[test]
fn a_corpse_rolls_to_a_slope_across_it() {
    // Facing world +y, the ramp rises to its X side.
    for grade in [0.2_f32, -0.4] {
        let world = ramp(grade);
        let yaw = std::f32::consts::FRAC_PI_2;
        let tilt = super::corpse_tilt(&world, on_ramp(grade, 0.0, 0.0), yaw, -6.0, 6.0);
        assert!(
            (tilt.roll - grade.atan()).abs() < 1.0_f32.to_radians(),
            "grade {grade}: {tilt:?}"
        );
        assert!(tilt.pitch.abs() < 1e-4, "{tilt:?}");
    }
}

#[test]
fn a_corpse_on_flat_ground_lies_level() {
    let world = ramp(0.0);
    for yaw in [0.0_f32, 0.7, 2.0, -2.9] {
        let tilt = super::corpse_tilt(&world, glam::Vec3::ZERO, yaw, -5.0, 6.0);
        assert!(tilt.upright(), "yaw {yaw}: {tilt:?}");
        assert_eq!(tilt.rotation(), glam::Quat::IDENTITY);
    }
}

#[test]
fn a_corpse_missing_a_floor_sample_stays_upright_on_that_axis() {
    let grade = 0.3;
    let world = ramp(grade);
    // Behind its soles, where its body lies, the ramp has ended: no
    // pitch, though it slopes; lying ahead instead, it has the floor.
    let edge = on_ramp(grade, -99.5, 0.0);
    let tilt = super::corpse_tilt(&world, edge, std::f32::consts::PI, -6.0, 6.0);
    assert!(tilt.upright(), "{tilt:?}");
    let tilt = super::corpse_tilt(&world, edge, std::f32::consts::PI, 6.0, 6.0);
    assert!(
        (-tilt.pitch - grade.atan()).abs() < 1.0_f32.to_radians(),
        "{tilt:?}"
    );
    // With only its middle on the floor it still pitches, fitted to
    // the soles and the middle.
    let tilt = super::corpse_tilt(
        &world,
        on_ramp(grade, -96.5, 0.0),
        std::f32::consts::PI,
        -6.0,
        6.0,
    );
    assert!(
        (-tilt.pitch - grade.atan()).abs() < 1.0_f32.to_radians(),
        "{tilt:?}"
    );
    // Facing along that edge, one side is off the ramp: no roll, though
    // the ramp rises to its side.
    let tilt = super::corpse_tilt(&world, edge, std::f32::consts::FRAC_PI_2, -6.0, 6.0);
    assert!(tilt.upright(), "{tilt:?}");
    // Facing up the ramp by its side edge, the pitch still follows it
    // with a side off the ramp.
    let along = on_ramp(grade, 0.0, 19.5);
    let tilt = super::corpse_tilt(&world, along, std::f32::consts::PI, -6.0, 6.0);
    assert!(
        (-tilt.pitch - grade.atan()).abs() < 1.0_f32.to_radians(),
        "{tilt:?}"
    );
    assert!(tilt.roll.abs() < f32::EPSILON, "{tilt:?}");
    // With no floor at its soles, it stays upright.
    let over = on_ramp(grade, 0.0, 0.0) + glam::Vec3::Y * 9.0;
    let tilt = super::corpse_tilt(&world, over, std::f32::consts::PI, -6.0, 6.0);
    assert_eq!(tilt, super::Tilt::default());
    // A model with no death clip to measure has no length to lie along.
    let tilt = super::corpse_tilt(&world, on_ramp(grade, 0.0, 0.0), 0.0, 0.0, 6.0);
    assert!(tilt.upright());
}

#[test]
fn a_falling_corpse_takes_a_share_of_its_lean() {
    let tilt = super::Tilt {
        pitch: -0.4,
        roll: 0.2,
    };
    assert!(tilt.share(0.0).upright());
    assert_eq!(
        tilt.share(0.5),
        super::Tilt {
            pitch: -0.2,
            roll: 0.1
        }
    );
    assert_eq!(tilt.share(1.0), tilt);
    assert_eq!(tilt.share(3.0), tilt);
}

use super::{WorldPosition, render_position, world_position};

#[test]
fn maps_world_coordinates_to_y_up_render_coordinates() {
    let position = WorldPosition {
        x: 10.0,
        y: 20.0,
        z: 30.0,
        heading: 0.0,
    };

    let actual = render_position(position);
    assert!(
        actual
            .iter()
            .zip([20.0, 30.0, -10.0])
            .all(|(a, b)| (a - b).abs() < f32::EPSILON)
    );
    assert_eq!(world_position(actual, position.heading), position);
}

#[test]
fn receive_clock_age_requires_current_admission_and_a_nonfuture_exact_timestamp() {
    let received_at = std::time::Instant::now();
    let clock = crate::TransportFreshness {
        run_id: 31,
        session_id: 7,
        received_at,
    };
    let later = received_at + std::time::Duration::from_millis(125);
    assert_eq!(
        clock.age_at(Some(7), received_at),
        Some(std::time::Duration::ZERO)
    );
    assert_eq!(
        clock.age_at(Some(7), later),
        Some(std::time::Duration::from_millis(125))
    );
    assert_eq!(clock.age_at(None, later), None);
    assert_eq!(clock.age_at(Some(8), later), None);
    assert_eq!(
        crate::TransportFreshness {
            received_at: later,
            ..clock
        }
        .age_at(Some(7), received_at),
        None
    );
}
