//! Actual movement input on the installed Erud's Crossing aft deck.
use super::ship_fixture::{player, prepare};
use super::*;

// The short carrier-body ceiling sweep can already stop the proposal.
// Independently test the intended ducked stride, including its actual
// deck height, even when the move-end check saw only a stationary body.
fn check_lower_opening(app: &App, at: eq_client_core::WorldPosition) {
    let world = app.world().resource::<Collision>().0.as_ref().unwrap();
    let feet = Vec3::from_array(eq_client_core::render_position(at)) - Vec3::Y * HUMAN.feet_offset;
    let next = feet + Vec3::from_array(eq_client_core::render_vector([0.0, -0.64, 0.0]));
    let (id, floor) = world.spawn_floor(next, 0.5, 0.5).unwrap();
    assert_eq!(id, 96);
    let one_step = (feet, next.with_y(floor));
    let refusal = refused(
        InstalledClient::Titanium,
        world,
        (&HUMAN, HUMAN.feet_offset),
        one_step,
        (true, false),
    )
    .expect("the intended ducked step also lacks room");
    assert_eq!(refusal.room, 5.25);
    assert!(refusal.ceiling.unwrap() - refusal.floor.unwrap() < refusal.room);
}

#[test]
#[ignore = "requires EQ_PROBE_INSTALL"]
fn the_aft_refusal_ducks_then_holds_in_the_lower_rigging_and_can_stand_on_open_deck() {
    let (mut app, receiver) = prepare(611.2, -1792.0, 256.0, 12.8);
    let clear_deck = player(&app);
    let start = Instant::now();
    let mut first_refusal = None;
    let mut ducked = None;
    let mut deep_refusal = None;
    let mut stood = None;
    for frame in 0..120 {
        app.world_mut().resource_mut::<Controls>().test.now =
            Some(start + Duration::from_millis(frame * 50));
        let before = player(&app);
        app.update();
        let blocked = app.world().resource::<Controls>().vertical.headroom_refused;
        let requested = accepted_commands(&mut app, &receiver);
        let after = player(&app);
        let controls = app.world().resource::<Controls>();
        if !requested.is_empty() || matches!(frame, 0 | 10 | 60 | 119) {
            println!(
                "frame={frame} after={after:?} request={requested:?} held={:?} linked={:?}",
                controls.sample.held,
                controls.carrier.boat.map(|boat| boat.sample.spawn_id)
            );
        }
        if frame <= 60 {
            assert_eq!(
                controls.carrier.boat.map(|boat| boat.sample.spawn_id),
                Some(96)
            );
        }
        let world = app.world_mut();
        let mut shown = world.query_filtered::<&mut Transform, With<Player>>();
        shown.single_mut(world).unwrap().translation =
            Vec3::from_array(eq_client_core::render_position(after));
        if blocked {
            assert_eq!((after.x, after.y), (before.x, before.y));
            if ducked.is_none() {
                first_refusal.get_or_insert(frame);
            }
        }
        if ducked.is_some_and(|y| after.y < y)
            && after.y.to_bits() == before.y.to_bits()
            && deep_refusal.is_none()
        {
            check_lower_opening(&app, after);
            deep_refusal = Some(after.y);
        }
        for request in requested {
            match request {
                Posture::Ducking => {
                    assert_eq!(Some(frame - 1), first_refusal);
                    assert!(ducked.replace(after.y).is_none());
                    posture(&mut app, PostureState::Ducking);
                }
                Posture::Standing => {
                    assert!(frame > first_refusal.unwrap() + 40);
                    assert!(after.y > ducked.unwrap());
                    stood = Some(after.y);
                    posture(&mut app, PostureState::Standing);
                }
                Posture::Sitting => panic!("unexpected sit"),
            }
        }
        // Hold the actual duck in the low opening beyond its deadline.
        // Then test stand-up on the known-clear part of this same deck.
        // A same-admission placement isolates the return geometry from
        // the separate question of which path gets a rider out.
        if frame == 60 {
            assert!(stood.is_none());
            assert!(
                deep_refusal.is_some(),
                "{first_refusal:?} {ducked:?} {after:?}"
            );
            let world = app.world_mut();
            world.resource_mut::<ButtonInput<KeyCode>>().reset_all();
            testing::place(&mut world.resource_mut::<online::OnlineState>(), clear_deck);
            world.resource_mut::<Controls>().rebase();
            world
                .query_filtered::<&mut Transform, With<Player>>()
                .single_mut(world)
                .unwrap()
                .translation = Vec3::from_array(eq_client_core::render_position(clear_deck));
        }
        if stood.is_some() {
            break;
        }
    }
    assert!(
        stood.is_some(),
        "{first_refusal:?} {ducked:?} {deep_refusal:?} end={:?}",
        player(&app)
    );
}
