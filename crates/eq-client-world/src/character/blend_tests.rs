use super::*;
use std::time::Duration;

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-4
}

#[test]
fn a_clip_fades_in_over_a_tenth_of_a_second_and_the_newer_standing_over_more() {
    for clip in ["L01", "L03", "D05"] {
        assert!(close(blend_seconds(clip, true), 0.1));
    }
    assert!(close(blend_seconds(STANDING_CLIP, true), 0.175));
    assert!(close(blend_seconds("O01", true), 0.175));
    // The controller of the classic and Luclin models knows no such clips.
    for clip in [STANDING_CLIP, stance::RELAXED_CLIP, "O01", "L01"] {
        assert!(close(blend_seconds(clip, false), 0.1));
    }
}

#[test]
fn a_fade_runs_in_a_straight_line_while_the_clip_left_plays_on() {
    let fade = Fade::leaving((("P01", false), 0.5, 1.0), Timing::Running, None, 0.1);
    assert_eq!((fade.clip, fade.weight), (("P01", false), 1.0));
    // At the change the pose is still all the clip left.
    assert!(close(fade.share(), 0.0));
    for (dt, share) in [(0.025, 0.25), (0.05, 0.5), (0.075, 0.75)] {
        let later = fade.after(dt).unwrap();
        assert!(close(later.share(), share), "{dt}");
        assert!(close(later.at, 0.5 + dt), "{dt}");
    }
    // Once the blend time has passed nothing of it is left.
    assert_eq!(fade.after(0.1), None);
    assert_eq!(fade.after(0.05).and_then(|fade| fade.after(0.06)), None);
    // Into standing it takes 175 ms.
    let standing = Fade::leaving((("L01", false), 0.5, 1.0), Timing::Running, None, 0.175);
    assert!(standing.after(0.17).is_some());
    assert_eq!(standing.after(0.175), None);
    // A swim clip left plays on at the rate it had.
    let swim = Fade::leaving((("P06", false), 1.0, 0.5), Timing::Running, None, 0.1);
    assert!(close(swim.after(0.05).unwrap().at, 1.025));
}

#[test]
fn a_pinned_clip_stays_as_it_was_drawn_while_it_fades() {
    // The swing was drawn 0.2 s in, whatever its own clock has run on to.
    let fade = Fade::leaving((("C05", true), 0.23, 1.0), Timing::Pinned(0.2), None, 0.1);
    assert!(close(fade.at, 0.2));
    assert!(close(fade.after(0.05).unwrap().at, 0.2));
}

#[test]
fn a_change_during_a_fade_drops_the_oldest_clip_and_fades_the_other_from_its_weight() {
    let first = Fade::leaving((("P01", false), 0.5, 1.0), Timing::Running, None, 0.1);
    let half = first.after(0.05).unwrap();
    // The run had reached half its weight when the jump took over.
    let second = Fade::leaving(
        (("L02", false), 0.05, 1.0),
        Timing::Running,
        Some(half),
        0.1,
    );
    assert_eq!(second.clip, ("L02", false));
    assert!(close(second.weight, 0.5));
    // The stance is gone at once: the pose is all the run's.
    assert!(close(second.share(), 0.0));
    // Halfway the jump's track is at 0.5 and the run's at 0.25.
    assert!(close(second.after(0.05).unwrap().share(), 2.0 / 3.0));
    assert_eq!(second.after(0.1), None);
    // A clip left at no weight at all shows nothing of itself.
    let none = Fade {
        weight: 0.0,
        ..second
    };
    assert!(close(none.share(), 1.0));
}

/// A test model that walks, drawn in an app that poses it, with its
/// animated bone's entity.
fn walker() -> (App, Entity, Entity) {
    let mut app = crate::testing::app();
    testing::stores(app.world_mut());
    app.add_systems(Update, animate);
    let asset = CharacterAsset::testing_animations(&["L01", "L02"]);
    let prepared = testing::prepared_from(app.world_mut(), asset);
    let root = testing::drawn(app.world_mut(), &prepared);
    let joint = app.world().get::<AnimatedCharacter>(root).unwrap().joints[1];
    (app, root, joint)
}

#[test]
fn a_change_of_clip_blends_the_drawn_pose_from_the_old_clip_to_the_new() {
    let (mut app, root, joint) = walker();
    let rest = app.world().get::<Transform>(joint).unwrap().rotation;
    // The bone's turn from its rest, in degrees: the test clips turn it a
    // quarter round in their first second.
    let turn = |app: &App| {
        app.world()
            .get::<Transform>(joint)
            .unwrap()
            .rotation
            .angle_between(rest)
            .to_degrees()
    };
    let frame = |app: &mut App, carry: bool| {
        if carry {
            app.world_mut()
                .get_mut::<Transform>(root)
                .unwrap()
                .translation
                .x += 5.0;
        }
        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(Duration::from_millis(50));
        app.update();
    };
    let fade = |app: &App| app.world().get::<AnimatedCharacter>(root).unwrap().fade;
    for _ in 0..10 {
        frame(&mut app, false);
    }
    // Half a second into the stance, with nothing to blend from before it.
    assert_eq!(testing::clip(app.world(), root), STANDING_CLIP);
    assert_eq!(fade(&app), None);
    assert!((turn(&app) - 45.0).abs() < 0.01, "{}", turn(&app));
    // It starts to walk: the walk begins at its first frame, but the pose
    // drawn is still the stance's, played on.
    frame(&mut app, true);
    assert!(matches!(testing::clip(app.world(), root), "L01" | "L02"));
    assert!(testing::elapsed(app.world(), root).abs() < 1e-6);
    assert!((turn(&app) - 49.5).abs() < 0.01, "{}", turn(&app));
    // Halfway through the tenth of a second it is midway between the
    // stance 0.6 s in (54 degrees) and the walk 0.05 s in (4.5).
    frame(&mut app, true);
    assert!((turn(&app) - 29.25).abs() < 0.01, "{}", turn(&app));
    // Then the walk alone.
    frame(&mut app, true);
    assert_eq!(fade(&app), None);
    assert!((turn(&app) - 9.0).abs() < 0.01, "{}", turn(&app));
    // Stopping, it fades back into the stance as fast.
    let mut frames = 0;
    while testing::clip(app.world(), root) != STANDING_CLIP {
        frame(&mut app, false);
        frames += 1;
        assert!(frames < 10);
    }
    let walked = testing::elapsed(app.world(), root);
    assert!(walked.abs() < 1e-6);
    assert!(fade(&app).is_some_and(|fade| close(fade.over, 0.1)));
    frame(&mut app, false);
    assert!(fade(&app).is_some());
    frame(&mut app, false);
    assert_eq!(fade(&app), None);
    // The stance 0.1 s in.
    assert!((turn(&app) - 9.0).abs() < 0.01, "{}", turn(&app));
}

#[test]
fn a_first_pose_is_drawn_whole() {
    let (mut app, root, joint) = walker();
    // A body that arrived dead lies from its first pose: there is no pose
    // before it to blend from.
    app.world_mut().entity_mut(root).insert(Corpse::default());
    app.world_mut()
        .resource_mut::<Time>()
        .advance_by(Duration::from_millis(50));
    app.update();
    let character = app.world().get::<AnimatedCharacter>(root).unwrap();
    assert_eq!(character.clip, DEATH);
    assert_eq!(character.fade, None);
    let lain = character.asset.joints(DEATH.0, 1000.0, false)[1];
    assert_eq!(
        *app.world().get::<Transform>(joint).unwrap(),
        Transform::from_matrix(lain)
    );
}
