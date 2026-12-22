//! Actual movement input on the installed Erud's Crossing aft deck.
use super::ship_fixture::{player, prepare};
use super::*;

/// A stride on from `at` lacks the room a ducked body needs too.
fn check_lower_opening(app: &App, at: eq_client_core::WorldPosition) {
    let world = app.world().resource::<Collision>().0.as_ref().unwrap();
    let feet = Vec3::from_array(eq_client_core::render_position(at)) - Vec3::Y * HUMAN.feet_offset;
    let next = feet + Vec3::from_array(eq_client_core::render_vector([0.0, -0.64, 0.0]));
    let (id, floor) = world.spawn_floor(next, 0.5, 0.5).unwrap();
    assert_eq!(id, 96);
    let refusal = refused(
        InstalledClient::Titanium,
        world,
        (&HUMAN, HUMAN.feet_offset),
        (feet, next.with_y(floor)),
        (true, false),
    )
    .expect("the ducked step also lacks room");
    assert_eq!(refusal.room, 5.25);
    assert!(refusal.ceiling.unwrap() - refusal.floor.unwrap() < refusal.room);
}

/// The rigging comes down to the deck here, so ducking gets nobody on. The
/// program ducks at every refusal (eqgame.exe 0x48bdc7-0x48bdf8) and would
/// hold the rider there ducked; this client ducks only where that gets them
/// on (`duck_step_passes`), so it holds them standing.
#[test]
#[ignore = "requires EQ_PROBE_INSTALL"]
fn the_aft_rigging_too_low_to_duck_under_holds_the_rider_standing() {
    let (mut app, receiver) = prepare(611.2, -1792.0, 256.0, 12.8);
    let start = Instant::now();
    let mut held_at = None;
    for frame in 0..120 {
        app.world_mut().resource_mut::<Controls>().test.now =
            Some(start + Duration::from_millis(frame * 50));
        let before = player(&app);
        app.update();
        let requested = accepted_commands(&mut app, &receiver);
        let after = player(&app);
        let controls = app.world().resource::<Controls>();
        let blocked = controls.vertical.headroom_refused;
        let linked = controls.carrier.boat.map(|boat| boat.sample.spawn_id);
        if blocked && held_at.is_none() || matches!(frame, 0 | 60 | 119) {
            println!("frame={frame} after={after:?} blocked={blocked} linked={linked:?}");
        }
        assert_eq!(linked, Some(96), "frame {frame}");
        assert!(requested.is_empty(), "frame {frame}: {requested:?}");
        let world = app.world_mut();
        let mut shown = world.query_filtered::<&mut Transform, With<Player>>();
        shown.single_mut(world).unwrap().translation =
            Vec3::from_array(eq_client_core::render_position(after));
        if blocked {
            assert_eq!((after.x, after.y), (before.x, before.y));
            held_at.get_or_insert((after.x, after.y));
        }
    }
    let end = player(&app);
    assert_eq!(held_at, Some((end.x, end.y)), "refused, and held there");
    check_lower_opening(&app, end);
}
