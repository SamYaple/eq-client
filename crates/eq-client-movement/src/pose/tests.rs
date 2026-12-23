use super::*;
use crate::{
    Controls, DisplayControls, SampleControls, fall_step_observed, fall_step_with_water, physics,
};
use eq_client_assets::ui::InstalledClient;
use eq_client_core::movement::{AirborneController, CollisionWorld};
use glam::{Vec2, Vec3};
use std::time::Instant;

fn floor() -> CollisionWorld {
    CollisionWorld::new([
        // Wound to face up, so the floor stays support once downward
        // faces stop counting as floor (6.651).
        [
            [-100.0, 0.0, -100.0],
            [100.0, 0.0, 100.0],
            [100.0, 0.0, -100.0],
        ],
        [
            [-100.0, 0.0, -100.0],
            [-100.0, 0.0, 100.0],
            [100.0, 0.0, 100.0],
        ],
    ])
    .unwrap()
}

/// A jump taken while running, in samples `span` long: each sample's path,
/// endpoint and span, and the highest the feet came. The physics' step
/// clock stands `off_step` seconds into a step when the jump starts, as it
/// runs on the ground too.
fn running_jump(span: f32, off_step: f32) -> (Vec<(Path, Vec3, f32)>, f32) {
    let world = floor();
    let physics = physics(InstalledClient::Titanium, None);
    let mut controller = AirborneController::default();
    if off_step > 0.0 {
        // Only the clock is wanted: the jump starts where the model stands.
        let _ = fall_step_with_water(
            &mut controller,
            &world,
            physics,
            None,
            Vec3::ZERO,
            Vec3::ZERO,
            off_step,
            6.0,
            false,
            false,
        );
    }
    let mut feet = Vec3::ZERO;
    let mut peak = 0.0_f32;
    let mut samples = Vec::new();
    for sample in 0..10 {
        let mut path = Path::default();
        let next = fall_step_observed(
            &mut controller,
            &world,
            physics,
            None,
            feet,
            Vec3::X * 30.0 * span,
            span,
            6.0,
            sample == 0,
            false,
            Some(&mut path),
        );
        peak = path.positions.iter().map(|(_, p)| p.y).fold(peak, f32::max);
        path.origins(0.0, feet, next, span);
        let _ = controller.take_jump();
        let _ = controller.take_landing();
        samples.push((path, next, span));
        feet = next;
    }
    (samples, peak)
}

#[test]
fn a_running_jump_fed_sample_by_sample_is_drawn_without_flat_frames() {
    // As it runs live: a sample arrives every seven frames. One a little
    // shorter than seven frames has played when the next arrives, while a
    // step's height is still being drawn, and the next starts from its
    // endpoint. One a little longer is still playing, and the next waits
    // its turn.
    for (span, restarts) in [(0.1166_f32, true), (0.1168, false)] {
        let (samples, physical_peak) = running_jump(span, 0.024);
        let end = samples.last().unwrap().1;
        let mut samples = samples.into_iter();
        let mut controls = Controls::default();
        let mut shown = crate::Drawn::IDENTITY;
        let mut places = vec![shown.translation];
        let mut restarted = false;
        for frame in 0..120 {
            if frame % 7 == 0
                && let Some((path, to, span)) = samples.next()
            {
                restarted |= controls
                    .display
                    .visual
                    .as_ref()
                    .is_some_and(|visual| visual.played() && !visual.finished());
                controls.display.sample_pose = Some(path);
                controls.sample.sent_span = span;
                controls.display_sample(shown, crate::world_position(to.to_array(), 0.0));
            }
            controls.advance_display(1.0 / 60.0, &mut shown);
            places.push(shown.translation);
        }
        assert_eq!(restarted, restarts, "{span}");
        let off = places.iter().position(|place| place.y > 1e-6).unwrap();
        let down = off
            + places[off..]
                .iter()
                .position(|place| place.y <= 1e-6)
                .unwrap();
        let climbs: Vec<f32> = places[off - 1..down]
            .windows(2)
            .map(|pair| pair[1].y - pair[0].y)
            .collect();
        assert!(climbs.len() > 30, "{span}: {climbs:?}");
        assert!(
            climbs.iter().all(|climb| *climb != 0.0),
            "{span}: a frame in the air repeats the height before it: {climbs:?}"
        );
        let inside = &climbs[1..climbs.len() - 3];
        assert!(
            inside
                .windows(2)
                .all(|pair| (pair[1] - pair[0]).abs() < 0.2),
            "{span}: the climb jumps between frames: {climbs:?}"
        );
        // The body moves on across in every frame of the jump too: a
        // sample that starts from the endpoint loses no time.
        assert!(
            places[..down].windows(2).all(|pair| pair[1].x > pair[0].x),
            "{span}: {places:?}"
        );
        let peak = places.iter().map(|place| place.y).fold(0.0_f32, f32::max);
        assert!(
            peak <= physical_peak + 1e-4 && peak > physical_peak - 0.1,
            "{span}: {peak} against {physical_peak}"
        );
        assert_eq!(shown.translation, end);
        assert!(controls.display.visual.is_none());
    }
}

#[test]
fn clearing_the_poses_drops_the_step_heights_still_being_drawn() {
    let (mut samples, _) = running_jump(7.0 / 60.0, 0.024);
    let (path, to, span) = samples.remove(0);
    let mut controls = Controls::default();
    let mut shown = crate::Drawn::IDENTITY;
    controls.display.sample_pose = Some(path);
    controls.sample.sent_span = span;
    controls.display_sample(shown, crate::world_position(to.to_array(), 0.0));
    controls.advance_display(span * 0.5, &mut shown);
    controls.clear_poses();
    // With its path gone the sample is drawn straight to its endpoint,
    // with nothing taken out of that line.
    controls.advance_display(span * 0.25, &mut shown);
    assert!(
        (shown.translation.y - to.y * 0.75).abs() < 1e-4,
        "{shown:?}"
    );
    controls.advance_display(span, &mut shown);
    assert_eq!(shown.translation, to);
    assert!(controls.display.visual.is_none());
}

#[test]
fn own_jump_queued_paths_land_and_reset_without_replaying_the_rise() {
    let mut controller = AirborneController::default();
    let mut feet = Vec3::ZERO;
    let mut controls = Controls::default();
    for index in 0..12 {
        let mut path = Path::default();
        feet = fall_step_observed(
            &mut controller,
            &floor(),
            physics(InstalledClient::Titanium, None),
            None,
            feet,
            Vec3::X * 3.0,
            0.1,
            6.0,
            index == 0,
            false,
            Some(&mut path),
        );
        controls.display.sample_pose = Some(path);
        controls.sample.sent_span = 0.1;
        controls.display_sample(
            crate::Drawn::IDENTITY,
            crate::world_position(feet.to_array(), 0.0),
        );
    }
    let mut shown = crate::Drawn::IDENTITY;
    let visual = controls.display.visual.as_mut().unwrap();
    visual.advance(0.033, &mut shown);
    let early = visual.pose.as_ref().unwrap().at(visual.elapsed).unwrap();
    assert!(
        early.vertical >= eq_client_assets::falls::JUMP_STRENGTH,
        "queued landing must not replace the drawn launch"
    );
    visual.advance(2.0, &mut shown);
    let pose = visual.pose.as_ref().unwrap().at(visual.elapsed).unwrap();
    assert!(pose.vertical.abs() < f32::EPSILON);
    assert_eq!(shown.translation, feet);
    controls.display.drawn_pose = Some(pose);
    controls.reset(Some(30.0));
    assert!(controls.drawn_pose().is_none());
    assert!(controls.display.sample_pose.is_none());
}

#[test]
fn own_jump_snapshots_clear_on_paused_prediction_and_flight() {
    let snapshot = Snapshot {
        horizontal: Vec2::X * 30.0,
        vertical: 44.55,
        ..Default::default()
    };
    let mut path = Path::default();
    path.push(0.0, snapshot);
    let mut controls = Controls {
        display: DisplayControls {
            sample_pose: Some(path.clone()),
            ..Default::default()
        },
        sample: SampleControls {
            sent_span: 0.1,
            ..Default::default()
        },
        ..Default::default()
    };
    controls.display_sample(
        crate::Drawn::IDENTITY,
        crate::world_position([1.0, 1.0, 0.0], 0.0),
    );
    controls.display.sample_pose = Some(path.clone());
    controls.display.drawn_pose = Some(snapshot);
    controls.choose_movement(eq_client_core::movement::MovementOptions {
        fly: true,
        ..Default::default()
    });
    assert!(controls.drawn_pose().is_none());
    assert!(controls.display.sample_pose.is_none());
    assert!(controls.display.visual.as_ref().unwrap().pose.is_none());
    controls.choose_movement(eq_client_core::movement::MovementOptions::default());
    assert!(controls.drawn_pose().is_none());
    controls.display.sample_pose = Some(path);
    controls.display.drawn_pose = Some(snapshot);
    controls.pause_prediction();
    assert!(controls.drawn_pose().is_none());
    assert!(controls.display.sample_pose.is_none());
    assert!(controls.display.visual.is_none());
}

#[test]
fn own_jump_retry_does_not_inherit_an_old_refusal_in_its_display() {
    let mut path = Path::default();
    path.push(
        0.0,
        Snapshot {
            horizontal: Vec2::X * 30.0,
            vertical: 44.55,
            ..Default::default()
        },
    );
    let mut controls = Controls {
        sample: SampleControls {
            refused: Some("old refusal".into()),
            sent_span: 0.1,
            ..Default::default()
        },
        display: DisplayControls {
            sample_pose: Some(path),
            ..Default::default()
        },
        ..Default::default()
    };
    controls.preview_sample(
        Some(11),
        Instant::now(),
        crate::Drawn::IDENTITY,
        crate::world_position([1.0, 1.0, 0.0], 0.0),
    );
    assert!(controls.display.visual.as_ref().unwrap().pose.is_some());
}
