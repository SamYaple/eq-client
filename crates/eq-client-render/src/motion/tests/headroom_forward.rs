//! A running jump on the installed Erud's Crossing bow.
use super::ship_fixture::{player, prepare};
use super::*;

#[test]
#[ignore = "requires EQ_PROBE_INSTALL"]
fn holding_forward_through_a_bow_jump_never_strands_the_rider_without_support() {
    let (mut app, receiver) = prepare(618.75, -1703.5, 0.0, 29.87);
    app.world_mut()
        .resource_mut::<Controls>()
        .granted
        .backward_speed = Some(12.8);
    let initial = player(&app);
    let start = Instant::now();
    let mut in_flight = false;
    let mut descended = false;
    let mut landed = false;
    let mut stop = None;
    let mut previous = initial;
    for frame in 0..60 {
        {
            let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
            keys.clear();
            if frame == 2 {
                keys.press(KeyCode::Space);
            } else if frame == 3 {
                keys.release(KeyCode::Space);
            } else if frame == 42 {
                keys.release(KeyCode::KeyW);
            } else if frame == 50 {
                keys.press(KeyCode::KeyS);
            }
        }
        app.world_mut().resource_mut::<Controls>().test.now =
            Some(start + Duration::from_millis(frame * 50));
        app.update();
        for requested in accepted_commands(&mut app, &receiver) {
            match requested {
                Posture::Ducking => posture(&mut app, PostureState::Ducking),
                Posture::Standing => posture(&mut app, PostureState::Standing),
                Posture::Sitting => panic!("unexpected sit"),
            }
        }
        let at = player(&app);
        let world = app.world_mut();
        let origin = Vec3::from_array(eq_client_core::render_position(at));
        let feet = origin - Vec3::Y * HUMAN.feet_offset;
        let supported = world
            .resource::<Collision>()
            .0
            .as_ref()
            .unwrap()
            .support(feet)
            .is_some_and(|z| (z - feet.y).abs() < 0.05);
        world
            .query_filtered::<&mut Transform, With<Player>>()
            .single_mut(world)
            .unwrap()
            .translation = origin;
        if frame >= 2 && !supported {
            assert!(
                at.y.to_bits() != previous.y.to_bits() || (at.z - previous.z).abs() > 0.001,
                "held input froze unsupported feet at {at:?}"
            );
            in_flight = true;
            descended |= at.z < previous.z - 0.01;
        } else if in_flight && supported {
            landed = true;
        }
        if frame == 41 {
            assert!(
                landed && supported,
                "expected a supported stop near the bow, got {at:?}"
            );
            assert!(at.y > initial.y + 20.);
            stop = Some(at);
        }
        if (42..50).contains(&frame) {
            let stop = stop.unwrap();
            assert!((at.z - stop.z).abs() < 0.05 && (at.y - stop.y).abs() < 0.05);
        }
        previous = at;
    }
    assert!(in_flight && descended && landed);
    let stop = stop.unwrap();
    assert!(
        previous.y < stop.y - 2. && previous.z < stop.z,
        "stop={stop:?}, retreat={previous:?}"
    );
}
