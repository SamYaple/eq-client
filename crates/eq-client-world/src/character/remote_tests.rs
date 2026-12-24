use super::*;
use crate::online::OnlineState;
use eq_client_core::{GameDialect, SpawnKind, WorldEvent, WorldPosition};
use eq_client_state::online::testing as session;
use std::time::{Duration, Instant};

fn scene(generation: GameDialect, kind: SpawnKind, luclin: bool) -> (App, Entity, Instant) {
    scene_with_model(generation, kind, luclin, false)
}

fn scene_with_model(
    generation: GameDialect,
    kind: SpawnKind,
    luclin: bool,
    root_bone: bool,
) -> (App, Entity, Instant) {
    let mut asset = CharacterAsset::testing_animations(&["L01", "L02", "L03", "L04", "L05"]);
    asset.set_luclin(luclin);
    if root_bone {
        asset = asset.testing_root_bone();
    }
    scene_with_asset(generation, kind, asset)
}

pub(super) fn scene_with_asset(
    generation: GameDialect,
    kind: SpawnKind,
    asset: CharacterAsset,
) -> (App, Entity, Instant) {
    let mut app = crate::testing::app();
    testing::stores(app.world_mut());
    app.add_systems(Update, animate);
    let now = Instant::now();
    {
        let mut online = app.world_mut().resource_mut::<OnlineState>();
        session::generation(&mut online, generation);
        session::admit(&mut online, 1, session::player(7));
        let mut other = session::pet(5, 7);
        other.kind = kind;
        other.pet_owner = None;
        other.race = 1;
        other.gender = 0;
        other.size = 6.0;
        other.walk_speed = 0.7;
        other.run_speed = 1.4;
        session::spawns(&mut online, vec![other]);
    }
    let prepared = testing::prepared_from(app.world_mut(), asset);
    let root = testing::drawn(app.world_mut(), &prepared);
    app.world_mut()
        .entity_mut(root)
        .insert(crate::entities::RemoteEntity::new(5, None, 6.0));
    app.insert_resource(eq_client_state::real_clock::TestNow(now));
    (app, root, now)
}

pub(super) fn update(app: &mut App, at: Instant, velocity: [f32; 3], forward: f32) {
    session::news_at(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        [WorldEvent::Position {
            spawn_id: 5,
            position: WorldPosition::default(),
            velocity,
            forward,
            turn: 0.0,
        }],
        at,
    );
    app.insert_resource(eq_client_state::real_clock::TestNow(at));
    frame(app);
}

pub(super) fn frame(app: &mut App) {
    app.world_mut()
        .resource_mut::<Time>()
        .advance_by(Duration::from_millis(100));
    app.update();
}

#[test]
fn remote_player_position_updates_choose_walk_run_and_stop_on_native_input() {
    for luclin in [false, true] {
        let (mut app, root, start) = scene(GameDialect::Titanium, SpawnKind::Player, luclin);
        for (index, (velocity, forward, clip)) in [
            ([20.0, 0.0, 0.0], 0.7, "L01"),
            ([4.0, 0.0, 0.0], 0.725, "L02"),
            ([20.0, 0.0, 0.0], 0.7_f32.next_down(), "L01"),
            ([20.0, 0.0, 0.0], 0.7_f32.next_up(), "L02"),
            ([20.0, 0.0, 0.0], -0.7, "L01"),
            ([0.0; 3], 0.0, STANDING_CLIP),
        ]
        .into_iter()
        .enumerate()
        {
            update(
                &mut app,
                start + Duration::from_millis(u64::try_from(index).unwrap() * 100),
                velocity,
                forward,
            );
            assert_eq!(testing::clip(app.world(), root), clip, "Luclin={luclin}");
        }
    }
}

#[test]
fn remote_player_ground_playback_uses_live_horizontal_speed_and_reverses() {
    let (mut app, root, now) = scene(GameDialect::Titanium, SpawnKind::Player, false);
    update(&mut app, now, [12.0, 16.0, 0.0], 0.7);
    assert!((app.world().get::<AnimatedCharacter>(root).unwrap().rate - 1.5).abs() < 0.0001);
    frame(&mut app);
    assert!((testing::elapsed(app.world(), root) - 0.15).abs() < 0.0001);
    update(&mut app, now, [12.0, 16.0, 0.0], -0.7);
    assert!((app.world().get::<AnimatedCharacter>(root).unwrap().rate + 1.5).abs() < 0.0001);
    frame(&mut app);
    let character = app.world().get::<AnimatedCharacter>(root).unwrap();
    let at = animation_time(&character.asset, character.clip, character.elapsed);
    assert!((at - 0.15).abs() < 0.0001);
    // Another reverse frame crosses zero. Its actual joints sample the
    // track's end, rather than clamping a negative time to its first pose.
    frame(&mut app);
    frame(&mut app);
    let character = app.world().get::<AnimatedCharacter>(root).unwrap();
    assert!(character.elapsed < 0.0);
    let at = animation_time(&character.asset, character.clip, character.elapsed);
    let expected = character.asset.joints(character.clip.0, at, true);
    for (joint, expected) in character.joints.iter().zip(expected) {
        let actual = app.world().get::<Transform>(*joint).unwrap().to_matrix();
        assert!(actual.abs_diff_eq(expected, 0.0001));
    }
}

#[test]
fn remote_player_zero_delta_input_is_carried_before_animation_and_stop_is_immediate() {
    let (mut app, root, now) = scene(GameDialect::Titanium, SpawnKind::Player, false);
    update(&mut app, now, [0.0; 3], 0.7);
    assert_eq!(testing::clip(app.world(), root), STANDING_CLIP);
    app.insert_resource(eq_client_state::real_clock::TestNow(
        now + Duration::from_millis(50),
    ));
    frame(&mut app);
    assert_eq!(testing::clip(app.world(), root), "L01");
    assert!(app.world().get::<AnimatedCharacter>(root).unwrap().rate > 1.0);
    update(&mut app, now + Duration::from_millis(100), [0.0; 3], 0.0);
    assert_eq!(testing::clip(app.world(), root), STANDING_CLIP);
    assert!((app.world().get::<AnimatedCharacter>(root).unwrap().rate - 1.0).abs() < 0.0001);
    app.world_mut()
        .get_mut::<Transform>(root)
        .unwrap()
        .translation
        .x += 30.0;
    frame(&mut app);
    assert_eq!(testing::clip(app.world(), root), STANDING_CLIP);
}

#[test]
fn remote_player_stops_without_report_smoothing_delay() {
    let (mut app, root, now) = scene(GameDialect::Titanium, SpawnKind::Player, false);
    update(&mut app, now, [10.0, 0.0, 0.0], 0.7);
    assert_eq!(testing::clip(app.world(), root), "L01");
    update(&mut app, now + Duration::from_millis(100), [0.0; 3], 0.0);
    assert_eq!(testing::clip(app.world(), root), STANDING_CLIP);
}

#[test]
fn remote_player_motion_gate_keeps_native_velocity_equality_and_ignores_vertical_for_rate() {
    let (mut app, root, now) = scene(GameDialect::Titanium, SpawnKind::Player, false);
    update(&mut app, now, [2.0, 0.0, 0.0], 0.0);
    assert_eq!(testing::clip(app.world(), root), "L01");
    update(&mut app, now, [2.0_f32.next_down(), 0.0, 0.0], 0.0);
    assert_eq!(testing::clip(app.world(), root), STANDING_CLIP);
    update(&mut app, now, [12.0, 16.0, 20.0], 0.7);
    assert_eq!(testing::clip(app.world(), root), "L01");
    assert!((app.world().get::<AnimatedCharacter>(root).unwrap().rate - 1.5).abs() < 0.0001);
}

#[test]
fn remote_ground_pace_uses_titanium_input_without_changing_other_generations_or_npc_rate() {
    for (generation, kind, expected) in [
        (GameDialect::EqMac, SpawnKind::Player, "L01"),
        (GameDialect::Rof2, SpawnKind::Player, "L01"),
        (GameDialect::Titanium, SpawnKind::Npc, "L02"),
    ] {
        let (mut app, root, now) = scene(generation, kind, false);
        update(&mut app, now, [4.0, 0.0, 0.0], 0.725);
        assert_eq!(testing::clip(app.world(), root), expected);
        assert!((app.world().get::<AnimatedCharacter>(root).unwrap().rate - 1.0).abs() < 0.0001);
    }
}

#[test]
fn remote_player_root_bone_rates_use_actor_scale_full_speed_and_distinct_paces() {
    for luclin in [false, true] {
        let (mut app, root, now) =
            scene_with_model(GameDialect::Titanium, SpawnKind::Player, luclin, true);
        app.world_mut().get_mut::<Transform>(root).unwrap().scale = Vec3::splat(2.0);
        for (forward, clip, factor) in [
            (0.7, "L01", f32::from_bits(0x3fb9_81db)),
            (0.725, "L02", f32::from_bits(0x3f2b_cfe4)),
            (-0.7, "L01", -f32::from_bits(0x3fb9_81db)),
        ] {
            update(&mut app, now, [12.0, 16.0, 20.0], forward);
            assert_eq!(testing::clip(app.world(), root), clip);
            let character = app.world().get::<AnimatedCharacter>(root).unwrap();
            assert!((character.rate - 2.0_f32.sqrt() * factor / 2.0).abs() < 0.0001);
        }
    }
}

#[test]
fn remote_player_uses_authored_backward_walk_before_reversing_forward_walk() {
    let asset =
        CharacterAsset::testing_animations(&["L01", "L02", "BWLK", "L03"]).testing_root_bone();
    let (mut app, root, now) = scene_with_asset(GameDialect::Titanium, SpawnKind::Player, asset);
    update(&mut app, now, [20.0, 0.0, 0.0], -0.7);
    assert_eq!(testing::clip(app.world(), root), "BWLK");
    assert!(app.world().get::<AnimatedCharacter>(root).unwrap().rate > 0.0);
    update(&mut app, now, [20.0, 0.0, 27.0], -0.7);
    assert_eq!(testing::clip(app.world(), root), "L03");
    assert!((app.world().get::<AnimatedCharacter>(root).unwrap().rate - 1.0).abs() < 0.0001);
}

fn npc_scene(
    generation: GameDialect,
    race: u32,
    root_bone: bool,
    walk_speed: f32,
) -> (App, Entity, Instant) {
    pace_scene(generation, SpawnKind::Npc, race, root_bone, walk_speed)
}

fn pace_scene(
    generation: GameDialect,
    kind: SpawnKind,
    race: u32,
    root_bone: bool,
    walk_speed: f32,
) -> (App, Entity, Instant) {
    let (mut app, root, _) = scene_with_model(generation, kind, false, root_bone);
    let mut actor = session::pet(5, 0);
    actor.kind = kind;
    actor.pet_owner = None;
    actor.race = race;
    actor.size = 7.0;
    actor.appearance.fly_mode = eq_client_core::outfit::FlyMode::Off;
    actor.walk_speed = walk_speed;
    actor.run_speed = 1.25;
    session::spawns(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        vec![actor],
    );
    let asset = &app.world().get::<AnimatedCharacter>(root).unwrap().asset;
    assert!(asset.clip_moves_body("L01") && asset.clip_moves_body("L02"));
    (app, root, Instant::now())
}

#[test]
fn npc_input_only_pace_is_signed_and_strict_without_changing_rate_or_stop_hold() {
    for root_bone in [false, true] {
        let (mut app, root, start) = npc_scene(GameDialect::Titanium, 2, root_bone, 0.45);
        for (millis, forward, expected) in [
            (0, 0.45, "L01"),
            (100, -1.25, "L01"),
            (200, 0.45_f32.next_up(), "L02"),
            (300, 1.25, "L02"),
            (400, 0.0, "L01"),
        ] {
            update(
                &mut app,
                start + Duration::from_millis(millis),
                [0.0; 3],
                forward,
            );
            assert_eq!(
                testing::clip(app.world(), root),
                expected,
                "forward={forward}, root={root_bone}"
            );
            assert!(
                (app.world().get::<AnimatedCharacter>(root).unwrap().rate - 1.0).abs() < 0.0001
            );
        }
        // The existing NPC motion hold lasts 150 ms.
        frame(&mut app);
        assert_eq!(testing::clip(app.world(), root), STANDING_CLIP);
    }
}

#[test]
fn npc_ground_pace_follows_signed_input_even_when_horizontal_speed_disagrees() {
    for root_bone in [false, true] {
        let (mut app, root, now) = npc_scene(GameDialect::Titanium, 2, root_bone, 0.45);
        for (millis, velocity, input, expected) in [
            (0, [0.0, 4.0, 0.0], 1.25, "L02"),
            (100, [29.0, 0.0, 0.0], 0.45, "L01"),
            (200, [29.0, 0.0, 0.0], -1.25, "L01"),
            (300, [29.0, 0.0, 0.0], 0.0, "L01"),
        ] {
            update(
                &mut app,
                now + Duration::from_millis(millis),
                velocity,
                input,
            );
            assert_eq!(testing::clip(app.world(), root), expected);
        }
    }
}

#[test]
fn npc_forward_chase_covers_mounts_and_both_controllers_only_in_titanium() {
    use GameDialect::{EqMac, Rof2, Titanium};
    for (generation, race, root_bone, walk, expected) in [
        (EqMac, 2, false, 0.45, "L01"),
        (Rof2, 2, false, 0.45, "L01"),
        (Titanium, 0, false, 0.45, "L02"),
        (Titanium, 216, false, 0.45, "L02"),
        (Titanium, 472, true, 0.45, "L02"),
        (Titanium, 403, true, 0.45, "L02"),
        (Titanium, 405, true, 0.45, "L02"),
        (Titanium, 2, false, 0.0, "L02"),
        (Titanium, 2, false, f32::NAN, "L01"),
    ] {
        let (mut app, root, now) = npc_scene(generation, race, root_bone, walk);
        update(&mut app, now, [0.0; 3], 1.25);
        assert_eq!(
            testing::clip(app.world(), root),
            expected,
            "{generation:?} race={race} walk={walk}"
        );
        if generation != Titanium {
            update(
                &mut app,
                now + Duration::from_millis(100),
                [29.0, 0.0, 0.0],
                0.45,
            );
            assert_eq!(testing::clip(app.world(), root), "L02");
        }
    }
}

#[test]
fn remote_ground_pace_observes_exact_controller_and_mount_boundaries() {
    use SpawnKind::{Npc, Player};
    // Walk 0.5, run 1.25. Race 472 uses the midpoint even on the new controller.
    for (kind, race, root_bone, threshold) in [
        (Npc, 0, true, 0.5_f32),
        (Npc, 216, false, 0.875),
        (Npc, 472, true, 0.875),
        (Npc, 403, false, 0.5),
        (Npc, 403, true, 0.7),
        (Npc, 404, true, 0.5),
        (Npc, 405, true, 0.7),
        (Npc, 406, true, 0.7),
        (Player, 403, true, 0.5),
        (Player, 405, true, 0.5),
    ] {
        let (mut app, root, now) = pace_scene(GameDialect::Titanium, kind, race, root_bone, 0.5);
        for (millis, input, expected) in [(0, threshold, "L01"), (100, threshold.next_up(), "L02")]
        {
            update(
                &mut app,
                now + Duration::from_millis(millis),
                [4.0, 0.0, 0.0],
                input,
            );
            assert_eq!(
                testing::clip(app.world(), root),
                expected,
                "{kind:?} race={race} root={root_bone} input={input}"
            );
        }
    }
}

#[test]
fn npc_ground_clip_uses_input_even_with_flight_flag_but_an_airborne_clip_takes_precedence() {
    let (mut app, root, now) = npc_scene(GameDialect::Titanium, 2, false, 0.45);
    let mut flying = app
        .world()
        .resource::<OnlineState>()
        .world()
        .spawn(5)
        .unwrap()
        .state
        .clone();
    flying.appearance.fly_mode = eq_client_core::outfit::FlyMode::Flying;
    session::spawns(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        vec![flying],
    );
    update(&mut app, now, [0.0; 3], 1.25);
    assert_eq!(testing::clip(app.world(), root), "L02");

    let (mut app, root, now) = npc_scene(GameDialect::Titanium, 2, false, 0.45);
    update(&mut app, now, [0.0, 0.0, 27.0], 1.25);
    assert_eq!(testing::clip(app.world(), root), "L03");
}
