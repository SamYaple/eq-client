//! Script acts keep calibrated movement while a text field owns native keys.
use super::*;
use crate::keys::Act;
use crate::keys::Holder;

#[test]
fn script_walk_6721_text_fields_keep_forward_proposals_without_reading_their_keys() {
    for field in ["chat", "map", "spell", "quantity", "report", "script"] {
        let mut scene = Scene::with_speed(0, true, 6.);
        let route = eq_client_core::movement::Route::new(Vec3::ZERO, Vec3::Z * 100., 1., 6.);
        scene.app.insert_resource(
            crate::script::Script::new(vec![crate::script::Step::WalkPlace {
                destination: crate::script::PlaceDestination::Coordinates([0., 100., 0.]),
                range: 1.,
                duration: Duration::from_secs(60),
            }])
            .holding_for_test(vec![Act::Forward], None)
            .routing_for_test(route),
        );
        {
            let mut typing = scene.app.world_mut().resource_mut::<crate::keys::Typing>();
            match field {
                "chat" => typing.composing = true,
                "map" => typing.set(Holder::MapSearch, true),
                "spell" => typing.set(Holder::SpellSearch, true),
                "quantity" => typing.set(Holder::Quantity, true),
                "report" => typing.set(Holder::Report, true),
                "script" => typing.set(Holder::Script, true),
                _ => unreachable!(),
            }
        }
        // A text field's raw Back key cannot reverse the authored forward act.
        latency_tests::key(&mut scene.app, KeyCode::ArrowDown, true);
        let start = scene.owner.position();
        for _ in 0..120 {
            scene.step(false);
        }
        let end = scene.owner.position();
        assert!(
            end.y - start.y > 1.,
            "{field}: script movement was lost: {start:?} -> {end:?}"
        );
        assert_eq!(scene.refusals, 0);
        assert!(
            scene
                .submissions
                .iter()
                .any(|entry| entry.accepted.position.y > start.y)
        );
    }
}

/// The session's own guard takes the headings of a walk that faces each new
/// way at once, up to a turn right back, and the player runs on through them.
#[test]
fn an_efficient_walks_turns_pass_the_session_guard_at_a_run() {
    for delay in [0, 1, 6] {
        let mut scene = Scene::with_speed(delay, true, 32.);
        let route = eq_client_core::movement::Route::new(Vec3::ZERO, Vec3::Z * 100., 1., 6.);
        scene.app.insert_resource(
            crate::script::Script::new(vec![crate::script::Step::WalkPlace {
                destination: crate::script::PlaceDestination::Coordinates([0., 100., 0.]),
                range: 1.,
                duration: Duration::from_secs(60),
            }])
            .holding_for_test(vec![Act::Forward], None)
            .routing_for_test(route)
            .guidance_for_test(0.)
            .stride_for_test(eq_client_movement::RouteStride {
                end: None,
                snaps: true,
                over: None,
            }),
        );
        for goal in [0., 128., 384., 0., 256., 300.] {
            scene
                .app
                .world_mut()
                .resource_mut::<crate::script::Script>()
                .guide_for_test(goal);
            let sent = scene.submissions.len();
            for _ in 0..120 {
                scene.step(false);
            }
            // The gate lets a packet or two a second through.
            let turned = &scene.submissions[sent..];
            assert!(turned.len() >= 2, "{delay} {goal}: {}", turned.len());
            for (from, to) in turned.iter().zip(&turned[1..]) {
                let (from, to) = (from.accepted.position, to.accepted.position);
                assert!(arc(to.heading, goal).abs() < 0.2, "{delay} {goal}: {to:?}");
                let went = (to.x - from.x).hypot(to.y - from.y);
                assert!(went > 1., "{delay} {goal}: stopped at {to:?}");
            }
        }
        assert_eq!(scene.refusals, 0);
    }
}
