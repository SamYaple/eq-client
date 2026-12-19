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

fn scene_with_asset(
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

fn update(app: &mut App, at: Instant, velocity: [f32; 3], forward: f32) {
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

fn frame(app: &mut App) {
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
fn remote_player_fix_keeps_other_generations_and_npc_pace_controls() {
    for (generation, kind) in [
        (GameDialect::EqMac, SpawnKind::Player),
        (GameDialect::Rof2, SpawnKind::Player),
        (GameDialect::Titanium, SpawnKind::Npc),
    ] {
        let (mut app, root, now) = scene(generation, kind, false);
        update(&mut app, now, [4.0, 0.0, 0.0], 0.725);
        assert_eq!(testing::clip(app.world(), root), "L01");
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
