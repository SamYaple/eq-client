use super::*;
use eq_client_movement::{
    Controls,
    pose::{Forward, Snapshot},
};
use std::time::Duration;

fn motion(horizontal: f32, vertical: f32) -> Snapshot {
    Snapshot {
        horizontal: Vec2::new(horizontal, 0.0),
        vertical,
        forward: Forward::Run,
    }
}

#[test]
fn own_jump_uses_exact_moving_and_standing_thresholds() {
    let strength = eq_client_assets::falls::JUMP_STRENGTH;
    let horizontal_boundary = 0.001 * TICKS_PER_SECOND;
    for (horizontal, vertical, expected) in [
        (30.0, strength, "L03"),
        (30.0, strength.next_down(), "L02"),
        (30.0, 0.0, "L02"),
        (30.0, -64.0, "L02"),
        (30.0, (-64.0_f32).next_down(), "L05"),
        (0.0, strength * 0.5, "L04"),
        (0.0, (strength * 0.5).next_down(), "P01"),
        (0.0, 0.0, "P01"),
        (0.0, -45.0, "P01"),
        (0.0, (-45.0_f32).next_down(), "L05"),
        (horizontal_boundary, 20.0, "L02"),
        (-horizontal_boundary, 20.0, "L02"),
        (horizontal_boundary.next_down(), 20.0, "L04"),
        // A half-strength launch does not halve the selector's actor strength.
        (30.0, 44.55 * 0.5, "L02"),
    ] {
        assert_eq!(
            own_air_clip(("L02", false), motion(horizontal, vertical), |_| true).0,
            expected,
            "{horizontal}, {vertical}"
        );
    }
    let y_boundary = Snapshot {
        horizontal: Vec2::new(0.0, -horizontal_boundary),
        vertical: 20.0,
        ..Default::default()
    };
    assert_eq!(own_air_clip(("L02", false), y_boundary, |_| true).0, "L02");
    assert_eq!(
        own_air_clip(("L01", false), motion(10.0, 0.0), |_| true).0,
        "L01"
    );
}

#[test]
fn own_jump_preserves_special_poses_and_missing_clip_fallback() {
    for clip in [
        "D05", "P02", "P05", "L06", "L07", "L08", "P06", "L09", "C05", "T04",
    ] {
        let selected = (clip, true);
        assert_eq!(
            own_air_clip(selected, motion(30.0, 44.55), |_| true),
            selected
        );
        assert_eq!(
            own_air_clip(selected, motion(30.0, -80.0), |_| true),
            selected
        );
    }
    assert_eq!(
        own_air_clip(("L02", false), motion(30.0, 44.55), |_| false),
        ("P01", false)
    );
    assert_eq!(
        own_air_clip(("L02", false), motion(30.0, f32::NAN), |_| true),
        ("L02", false)
    );
}

#[test]
fn own_jump_animation_uses_drawn_velocity_and_updates_joints() {
    use crate::online::OnlineState;
    use eq_client_state::online::testing as session;
    let mut app = crate::testing::app();
    testing::stores(app.world_mut());
    app.init_resource::<Controls>().add_systems(Update, animate);
    session::admit(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        11,
        session::player(7),
    );
    let asset = CharacterAsset::testing_animations(&["L01", "L02", "L03", "L04", "L05"]);
    let prepared = testing::prepared_from(app.world_mut(), asset);
    let root = testing::drawn(app.world_mut(), &prepared);
    app.world_mut()
        .entity_mut(root)
        .insert(crate::scene::Player);
    for (pose, expected) in [
        (motion(30.0, 44.55), "L03"),
        (motion(30.0, 0.0), "L02"),
        (motion(30.0, -80.0), "L05"),
        (motion(0.0, 27.0), "L04"),
        (motion(0.0, 0.0), "P01"),
    ] {
        app.world_mut()
            .resource_mut::<Controls>()
            .set_test_pose(Some(pose));
        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(Duration::from_millis(40));
        app.update();
        assert_eq!(
            app.world().get::<AnimatedCharacter>(root).unwrap().clip.0,
            expected
        );
        // A jump clip plays out before the next clip takes its place.
        for _ in 0..40 {
            app.world_mut()
                .resource_mut::<Time>()
                .advance_by(Duration::from_millis(100));
            app.update();
        }
    }
    app.world_mut()
        .resource_mut::<Controls>()
        .set_test_pose(Some(motion(30.0, 44.55)));
    app.world_mut()
        .resource_mut::<Time>()
        .advance_by(Duration::from_millis(40));
    app.update();
    let joint = app.world().get::<AnimatedCharacter>(root).unwrap().joints[1];
    let before = app.world().get::<Transform>(joint).unwrap().rotation;
    app.world_mut()
        .resource_mut::<Time>()
        .advance_by(Duration::from_millis(40));
    app.update();
    assert!(
        app.world()
            .get::<Transform>(joint)
            .unwrap()
            .rotation
            .angle_between(before)
            > 0.01
    );
}

#[test]
fn a_started_jump_clip_plays_to_its_end_before_the_next_clip() {
    let seconds = |clip: &str| (clip != "L09").then_some(0.5);
    for jump in ["L03", "L04"] {
        // What the picker asks for in its place waits while it plays.
        for next in ["L01", "L02", "P01", "L05", "L03", "L04"] {
            let held = held_jump((jump, true), 0.49, (next, false), seconds);
            assert_eq!(held.0, jump, "{jump} then {next}");
            let ended = held_jump((jump, true), 0.5, (next, false), seconds);
            assert_eq!(ended.0, next, "{jump} ended, then {next}");
        }
        // A posture, a gesture or a swim does not wait.
        for next in ["P02", "C05", "D05", SWIM_CLIP] {
            assert_eq!(held_jump((jump, true), 0.1, (next, false), seconds).0, next);
        }
    }
    // The run, the stance and the fall are replaced at once, and so is a
    // jump clip the model has no length for.
    for current in ["L01", "L02", "P01", "L05", "L09"] {
        assert_eq!(
            held_jump((current, false), 0.1, ("L03", true), seconds).0,
            "L03"
        );
    }
}

#[test]
fn own_jump_clip_outlasts_the_rise_and_a_second_jump_does_not_restart_it() {
    use crate::online::OnlineState;
    use eq_client_state::online::testing as session;
    let mut app = crate::testing::app();
    testing::stores(app.world_mut());
    app.init_resource::<Controls>().add_systems(Update, animate);
    session::admit(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        11,
        session::player(7),
    );
    let asset = CharacterAsset::testing_animations(&["L01", "L02", "L03", "L04", "L05"]);
    let length = asset.clip_seconds("L03").unwrap();
    let prepared = testing::prepared_from(app.world_mut(), asset);
    let root = testing::drawn(app.world_mut(), &prepared);
    app.world_mut()
        .entity_mut(root)
        .insert(crate::scene::Player);
    let frame = |app: &mut App, pose: Snapshot| {
        app.world_mut()
            .resource_mut::<Controls>()
            .set_test_pose(Some(pose));
        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(Duration::from_secs_f32(length / 8.0));
        app.update();
        (
            testing::clip(app.world(), root),
            testing::elapsed(app.world(), root),
        )
    };
    // The rise is over after two frames; the clip plays on through the
    // rest of the jump, a second launch included, and the run follows it.
    let rise = motion(30.0, 44.55);
    let over = motion(30.0, 10.0);
    let mut last = 0.0;
    for (index, pose) in [rise, rise, over, over, rise, over, over]
        .into_iter()
        .enumerate()
    {
        let (clip, elapsed) = frame(&mut app, pose);
        assert_eq!(clip, "L03", "frame {index}");
        assert!(elapsed > last || index == 0, "frame {index}: {elapsed}");
        last = elapsed;
    }
    // It is not left before its end: the frame that leaves it is the first
    // whose time reaches the clip's length.
    let step = (length / 8.0).min(0.1);
    let mut left = false;
    for _ in 0..400 {
        let (clip, elapsed) = frame(&mut app, over);
        if clip == "L02" {
            left = true;
            break;
        }
        assert_eq!(clip, "L03");
        assert!(elapsed < length, "{elapsed} of {length}");
        last = elapsed;
    }
    assert!(left && last + step >= length - 1e-4, "{last} of {length}");
}

fn own(asset: CharacterAsset) -> (App, Entity) {
    own_on(eq_client_core::GameDialect::Titanium, asset)
}

fn own_on(generation: eq_client_core::GameDialect, asset: CharacterAsset) -> (App, Entity) {
    use crate::online::OnlineState;
    use eq_client_state::online::testing as session;
    let mut app = crate::testing::app();
    testing::stores(app.world_mut());
    app.init_resource::<Controls>().add_systems(Update, animate);
    let mut player = session::player(7);
    (player.walk_speed, player.run_speed) = (0.46, 0.7);
    session::admit_on(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        eq_client_core::stand_in_server(generation),
        11,
        player,
    );
    let prepared = testing::prepared_from(app.world_mut(), asset);
    let root = testing::drawn(app.world_mut(), &prepared);
    app.world_mut()
        .entity_mut(root)
        .insert(crate::scene::Player);
    (app, root)
}

/// Draws the player going at this speed with this input: the clip and its
/// rate.
fn going(app: &mut App, root: Entity, speed: f32, forward: Forward) -> (&'static str, f32) {
    app.world_mut()
        .resource_mut::<Controls>()
        .set_test_pose(Some(Snapshot {
            forward,
            ..motion(speed, 0.0)
        }));
    app.world_mut()
        .resource_mut::<Time>()
        .advance_by(Duration::from_millis(100));
    app.update();
    let character = app.world().get::<AnimatedCharacter>(root).unwrap();
    (character.clip.0, character.rate)
}

/// The rule every other player follows (`remote_tests`): 0x44fa8f for the
/// older skeletons and 0x4868ee for the newer.
#[test]
fn the_players_own_ground_clip_follows_velocity_and_forward_input() {
    let walk = f32::from_bits(0x3fb9_81db);
    let run = f32::from_bits(0x3f2b_cfe4);
    let clips = ["L01", "L02"];
    let older = CharacterAsset::testing_animations(&clips);
    let newer = CharacterAsset::testing_animations(&clips).testing_root_bone();
    let authored = CharacterAsset::testing_animations(&["L01", "L02", "BWLK"]).testing_root_bone();
    for (asset, rows) in [
        (
            older,
            [
                (Forward::Run, 30.0, "L02", 1.75),
                (Forward::Walk, 20.0, "L01", 1.5),
                // Strafing alone, at a run and at a walk.
                (Forward::None, 30.0, "L01", 1.75),
                (Forward::None, 20.0, "L01", 1.5),
                (Forward::Back, 20.0, "L01", -1.5),
                // Sliding on after a release, and its end.
                (Forward::None, 4.0, "L01", 1.1),
                (Forward::None, 1.9, STANDING_CLIP, 1.0),
            ],
        ),
        (
            newer,
            [
                (Forward::Run, 30.0, "L02", 1.5 * run),
                (Forward::Walk, 20.0, "L01", walk),
                (Forward::None, 30.0, "L01", 1.5 * walk),
                (Forward::None, 20.0, "L01", walk),
                (Forward::Back, 20.0, "L01", -walk),
                (Forward::None, 4.0, "L01", 0.2 * walk),
                (Forward::None, 1.9, STANDING_CLIP, 1.0),
            ],
        ),
        (
            authored,
            [
                (Forward::Run, 30.0, "L02", 1.5 * run),
                (Forward::Walk, 20.0, "L01", walk),
                (Forward::None, 30.0, "L01", 1.5 * walk),
                (Forward::None, 20.0, "L01", walk),
                (Forward::Back, 20.0, "BWLK", walk),
                (Forward::None, 4.0, "L01", 0.2 * walk),
                (Forward::None, 1.9, STANDING_CLIP, 1.0),
            ],
        ),
    ] {
        let (mut app, root) = own(asset);
        for (row, (forward, speed, clip, rate)) in rows.into_iter().enumerate() {
            let shown = going(&mut app, root, speed, forward);
            assert_eq!(shown.0, clip, "row {row}");
            assert!((shown.1 - rate).abs() < 0.0001, "row {row}: {shown:?}");
        }
    }
}

/// Forward input is 0 as soon as the key is up while the body slides on
/// (0x4a1d74), so the slide walks, and the original stands ready after it.
/// Only a run that stops dead leaves the player relaxed.
#[test]
fn the_slide_after_a_run_leaves_the_player_ready() {
    let clips = CharacterAsset::testing_animations(&["L01", "L02", "P01", "P08"]);
    let (mut app, root) = own(clips);
    assert_eq!(going(&mut app, root, 30.0, Forward::Run).0, "L02");
    assert_eq!(going(&mut app, root, 4.0, Forward::None).0, "L01");
    assert_eq!(going(&mut app, root, 1.9, Forward::None).0, "P01");
    assert_eq!(going(&mut app, root, 30.0, Forward::Run).0, "L02");
    assert_eq!(going(&mut app, root, 0.0, Forward::None).0, "P08");
}

/// How the other programs pick their own player's clip is unread, so there
/// the chosen pace still does.
#[test]
fn only_titanium_picks_the_players_clip_by_the_drawn_input() {
    use eq_client_core::GameDialect;
    for (generation, clip) in [
        (GameDialect::Titanium, "L01"),
        (GameDialect::EqMac, "L02"),
        (GameDialect::Rof2, "L02"),
    ] {
        let clips = CharacterAsset::testing_animations(&["L01", "L02"]);
        let (mut app, root) = own_on(generation, clips);
        let shown = going(&mut app, root, 30.0, Forward::None);
        assert_eq!(shown.0, clip, "{generation:?}");
    }
}

/// Afloat, in flight and before the first step nothing drawn says how the
/// player goes, so the pace they chose does.
#[test]
fn without_a_drawn_step_the_players_clip_follows_the_chosen_pace() {
    let (mut app, root) = own(CharacterAsset::testing_animations(&["L01", "L02"]));
    let mut walks = |walking: bool| {
        app.world_mut().resource_mut::<Controls>().choices.walking = walking;
        for _ in 0..3 {
            app.world_mut()
                .get_mut::<Transform>(root)
                .unwrap()
                .translation
                .x += 2.0;
            app.world_mut()
                .resource_mut::<Time>()
                .advance_by(Duration::from_millis(100));
            app.update();
        }
        let character = app.world().get::<AnimatedCharacter>(root).unwrap();
        (character.clip.0, character.rate)
    };
    let (run, walk) = (walks(false), walks(true));
    assert_eq!((run.0, walk.0), ("L02", "L01"));
    assert!(run.1 > walk.1 && walk.1 > 1.0, "{run:?} {walk:?}");
}
