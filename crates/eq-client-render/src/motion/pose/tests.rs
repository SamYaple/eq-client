use super::super::{
    AirborneController, CollisionWorld, Controls, DisplayControls, Player, SampleControls,
    fall_step_observed, fall_step_with_water, interpolate, physics,
};
use super::*;
use crate::motion::pose::Forward;
use crate::online::{OnlineState, testing as session};
use eq_client_assets::ui::InstalledClient;
use eq_client_core::StepCommand;
use eq_client_core::{PostureCommand, stamp::Stamp, stamp::Stamped};
use std::time::{Duration, Instant};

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

fn render_app(path: Path, endpoint: Vec3, span: f32) -> (App, Entity) {
    let mut online = OnlineState::new(true);
    session::admit(&mut online, 11, session::player(7));
    let mut controls = Controls {
        display: DisplayControls {
            sample_pose: Some(path),
            ..Default::default()
        },
        sample: SampleControls {
            sent_span: span,
            ..Default::default()
        },
        ..default()
    };
    controls.preview_sample(
        Some(11),
        Instant::now(),
        crate::motion::Drawn::IDENTITY,
        crate::world_position(endpoint.to_array(), 0.0),
    );
    let mut app = App::new();
    app.init_resource::<Time>()
        .init_resource::<crate::spellbook::SpellNames>()
        .insert_resource(online)
        .insert_resource(controls)
        .add_systems(Update, (interpolate, crate::character::animate).chain());
    crate::character::testing::stores(app.world_mut());
    let asset = eq_client_assets::characters::CharacterAsset::testing_animations(&[
        "L01", "L02", "L03", "L04", "L05",
    ]);
    let prepared = crate::character::testing::prepared_from(app.world_mut(), asset);
    let root = crate::character::testing::drawn(app.world_mut(), &prepared);
    app.world_mut().entity_mut(root).insert(Player);
    (app, root)
}

fn jump_segments(cadence: &[f32]) -> (Vec<(Path, Vec3, f32)>, f32) {
    let world = floor();
    let mut controller = AirborneController::default();
    let mut feet = Vec3::ZERO;
    let mut peak = 0.0_f32;
    let mut paths = Vec::new();
    for batch in 0..16 {
        let span = cadence[batch % cadence.len()];
        let mut path = Path::default();
        let next = fall_step_observed(
            &mut controller,
            &world,
            physics(InstalledClient::Titanium, None),
            None,
            feet,
            Vec3::ZERO,
            span,
            6.0,
            batch == 0,
            false,
            Some(&mut path),
        );
        peak = path.positions.iter().map(|(_, p)| p.y).fold(peak, f32::max);
        path.origins(0.0, feet, next, span);
        let _ = controller.take_jump();
        let _ = controller.take_landing();
        paths.push((path, next, span));
        feet = next;
    }
    (paths, peak)
}

#[test]
fn observed_jump_positions_reach_the_measured_apex_without_a_longer_geometric_flight() {
    let mut drawn = std::collections::BTreeMap::new();
    for cadence in [
        vec![0.1, 0.138, 0.138, 0.138, 0.138],
        vec![0.05],
        vec![0.1],
        vec![0.15],
        vec![0.25],
    ] {
        let (segments, physical_peak) = jump_segments(&cadence);
        for fps in [30_u32, 60, 100] {
            let mut measurements = Vec::new();
            for observed in [false, true] {
                let mut paths = segments.clone();
                if !observed {
                    for (path, _, _) in &mut paths {
                        path.clear_positions();
                    }
                }
                let (first, to, span) = paths.remove(0);
                let (mut app, root) = render_app(first, to, span);
                for (path, to, span) in paths {
                    let mut controls = app.world_mut().resource_mut::<Controls>();
                    controls.display.sample_pose = Some(path);
                    controls.sample.sent_span = span;
                    controls.display_sample(
                        crate::motion::Drawn::IDENTITY,
                        crate::world_position(to.to_array(), 0.0),
                    );
                }
                let mut peak = 0.0_f32;
                let mut off = None;
                let mut down = None;
                for frame in 1..=fps * 4 {
                    app.world_mut()
                        .resource_mut::<Time>()
                        .advance_by(Duration::from_secs_f64(1.0 / f64::from(fps)));
                    app.update();
                    let y = app.world().get::<Transform>(root).unwrap().translation.y;
                    peak = peak.max(y);
                    if y > 1e-6 {
                        off.get_or_insert(frame);
                    } else if off.is_some() {
                        down.get_or_insert(frame);
                    }
                }
                assert!(peak <= physical_peak + 1e-4, "drawing exceeds real arc");
                measurements.push((peak, off.unwrap(), down.unwrap()));
            }
            assert!(
                measurements[1].1 >= measurements[0].1,
                "no earlier geometric takeoff"
            );
            // Each physics step's height is drawn over the step after it,
            // so the landing is drawn up to one step after the endpoint
            // chord's, and the flight is never longer.
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // A few frames.
            let step_frames = (f64::from(fps) * 0.05).ceil() as u32;
            assert!(
                measurements[1].2 <= measurements[0].2 + step_frames,
                "no landing later than a physics step"
            );
            assert!(measurements[1].2 - measurements[1].1 <= measurements[0].2 - measurements[0].1);
            // The arc is drawn at the physics' own times, whatever the
            // length of the samples that carried it.
            let flight = (measurements[1].1, measurements[1].2);
            assert_eq!(*drawn.entry(fps).or_insert(flight), flight, "{cadence:?}");
            if cadence.len() > 1 {
                assert!(
                    measurements[1].0 > measurements[0].0 + 0.1,
                    "endpoint chord still cuts the apex"
                );
            }
            println!(
                "observed_jump fps={fps} cadence={cadence:?} physical_peak={physical_peak} baseline={:?} observed={:?}",
                measurements[0], measurements[1]
            );
        }
    }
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
fn a_running_jump_is_drawn_without_flat_frames_between_physics_steps() {
    // The cadence of the live trace: a sample every seven frames at 60 a
    // second, walked in three pieces of 39 ms against 50 ms physics steps,
    // so some pieces hold no step. Those were drawn flat for two or three
    // frames, and the piece after them steep.
    for off_step in [0.0, 0.011, 0.024, 0.037] {
        let (mut samples, physical_peak) = running_jump(7.0 / 60.0, off_step);
        let end = samples.last().unwrap().1;
        assert!(
            end.y.abs() < f32::EPSILON,
            "the jump lands in these samples"
        );
        let (first, to, span) = samples.remove(0);
        let (mut app, root) = render_app(first, to, span);
        for (path, to, span) in samples {
            let mut controls = app.world_mut().resource_mut::<Controls>();
            controls.display.sample_pose = Some(path);
            controls.sample.sent_span = span;
            controls.display_sample(
                crate::motion::Drawn::IDENTITY,
                crate::world_position(to.to_array(), 0.0),
            );
        }
        let mut heights = vec![0.0_f32];
        for _ in 0..120 {
            app.world_mut()
                .resource_mut::<Time>()
                .advance_by(Duration::from_secs_f64(1.0 / 60.0));
            app.update();
            heights.push(app.world().get::<Transform>(root).unwrap().translation.y);
        }
        let off = heights.iter().position(|y| *y > 1e-6).unwrap();
        let down = off + heights[off..].iter().position(|y| *y <= 1e-6).unwrap();
        let climbs: Vec<f32> = heights[off - 1..down]
            .windows(2)
            .map(|pair| pair[1] - pair[0])
            .collect();
        assert!(climbs.len() > 30, "{off_step}: {climbs:?}");
        assert!(
            climbs.iter().all(|climb| *climb != 0.0),
            "{off_step}: a frame in the air repeats the height before it: {climbs:?}"
        );
        // A step changes the climb by gravity's share of a frame, about
        // 0.13 here. A flat piece beside a steep one changes it by far more.
        let inside = &climbs[1..climbs.len() - 3];
        assert!(
            inside
                .windows(2)
                .all(|pair| (pair[1] - pair[0]).abs() < 0.2),
            "{off_step}: the climb jumps between frames: {climbs:?}"
        );
        let peak = heights.iter().copied().fold(0.0_f32, f32::max);
        assert!(
            peak <= physical_peak + 1e-4 && peak > physical_peak - 0.1,
            "{off_step}: {peak} against {physical_peak}"
        );
        // Every step's height is drawn within a step of its sample's end.
        assert_eq!(app.world().get::<Transform>(root).unwrap().translation, end);
        assert!(app.world().resource::<Controls>().display.visual.is_none());
    }
}

#[test]
fn observed_jump_path_cannot_be_drained_as_a_flat_release_or_survive_refusal() {
    let mut path = Path::default();
    path.position(0.0, Vec3::ZERO, false);
    path.position(0.05, Vec3::Y, true);
    path.position(0.1, Vec3::ZERO, false);
    let (mut app, root) = render_app(path, Vec3::ZERO, 0.1);
    let created = app
        .world()
        .resource::<Controls>()
        .display
        .preview
        .unwrap()
        .created;
    app.world_mut()
        .resource_mut::<Controls>()
        .display
        .visual
        .as_mut()
        .unwrap()
        .release_translation(true);
    assert!(
        app.world()
            .resource::<Controls>()
            .display
            .visual
            .as_ref()
            .unwrap()
            .translation
            .is_none()
    );
    app.world_mut()
        .resource_mut::<Time>()
        .advance_by(Duration::from_millis(50));
    app.update();
    assert!((app.world().get::<Transform>(root).unwrap().translation.y - 1.0).abs() < 1e-5);
    assert!(
        app.world_mut()
            .resource_mut::<Controls>()
            .reconcile_preview(
                Some(11),
                created,
                eq_client_core::WorldPosition::default(),
                true
            )
    );
    app.world_mut()
        .resource_mut::<Time>()
        .advance_by(Duration::from_millis(50));
    app.update();
    assert_eq!(
        app.world().get::<Transform>(root).unwrap().translation,
        Vec3::ZERO
    );
}

#[test]
fn own_jump_sampling_matrix_keeps_early_pose_and_rolls_back_refusals() {
    for (milliseconds, frame_micros) in [50_u16, 100, 150, 250]
        .into_iter()
        .flat_map(|ms| [16_667_u32, 33_334].map(move |micros| (ms, micros)))
    {
        for running in [false, true] {
            let span = f32::from(milliseconds) / 1000.0;
            let delta = if running {
                Vec3::X * 30.0 * span
            } else {
                Vec3::ZERO
            };
            let mut controller = AirborneController::default();
            let mut unchanged = controller.clone();
            let mut path = Path::default();
            let physics = physics(InstalledClient::Titanium, None);
            let endpoint = fall_step_observed(
                &mut controller,
                &floor(),
                physics,
                None,
                Vec3::ZERO,
                delta,
                span,
                6.0,
                true,
                false,
                Some(&mut path),
            );
            let baseline = fall_step_with_water(
                &mut unchanged,
                &floor(),
                physics,
                None,
                Vec3::ZERO,
                delta,
                span,
                6.0,
                true,
                false,
            );
            // Observing presentation leaves every motion result unchanged.
            assert_eq!(endpoint, baseline);
            assert_eq!(
                controller.velocity().to_bits(),
                unchanged.velocity().to_bits()
            );
            assert_eq!(controller.drift(), unchanged.drift());
            assert_eq!(controller.peak(), unchanged.peak());
            for delay in [1, 3] {
                for refused in [false, true] {
                    let (mut app, root) = render_app(path.clone(), endpoint, span);
                    let created = app
                        .world()
                        .resource::<Controls>()
                        .display
                        .preview
                        .unwrap()
                        .created;
                    let mut seen_rise = false;
                    for frame in 0..18 {
                        app.world_mut()
                            .resource_mut::<Time>()
                            .advance_by(Duration::from_micros(u64::from(frame_micros)));
                        app.update();
                        if app.world().resource::<Controls>().drawn_pose().is_some() {
                            let clip = crate::character::testing::clip(app.world(), root);
                            seen_rise |= clip == if running { "L03" } else { "L04" };
                        }
                        if frame == delay {
                            let position = if refused { Vec3::ZERO } else { endpoint };
                            assert!(
                                app.world_mut()
                                    .resource_mut::<Controls>()
                                    .reconcile_preview(
                                        Some(11),
                                        created,
                                        crate::world_position(position.to_array(), 0.0),
                                        refused
                                    )
                            );
                            if refused {
                                assert!(app.world().resource::<Controls>().drawn_pose().is_none());
                            }
                        }
                    }
                    assert!(
                        seen_rise,
                        "{milliseconds}ms running={running} delay={delay}"
                    );
                    if refused {
                        assert!(app.world().resource::<Controls>().drawn_pose().is_none());
                    }
                }
            }
        }
    }
}

#[test]
fn own_jump_selector_leaves_the_outgoing_command_list_identical_across_matrix() {
    use bevy::ecs::system::RunSystemOnce;
    let stamp = Instant::now();
    for milliseconds in [50_u16, 100, 150, 250] {
        for delay in [1, 3] {
            for refused in [false, true] {
                let mut lists = Vec::new();
                for enabled in [false, true] {
                    let (mut app, requests) =
                        super::super::tests::standing_jump(InstalledClient::Titanium);
                    app.world_mut()
                        .resource_mut::<ButtonInput<KeyCode>>()
                        .press(KeyCode::KeyW);
                    app.world_mut()
                        .resource_mut::<Controls>()
                        .test
                        .sampling
                        .span = Some(f32::from(milliseconds) / 1000.0);
                    app.update();
                    crate::character::testing::stores(app.world_mut());
                    app.init_resource::<Time>()
                        .init_resource::<crate::spellbook::SpellNames>();
                    let asset =
                        eq_client_assets::characters::CharacterAsset::testing_animations(&[
                            "L01", "L02", "L03", "L04", "L05",
                        ]);
                    let prepared = crate::character::testing::prepared_from(app.world_mut(), asset);
                    let root = crate::character::testing::drawn(app.world_mut(), &prepared);
                    app.world_mut().entity_mut(root).insert(Player);
                    app.world_mut()
                        .resource_mut::<Controls>()
                        .set_test_pose(None);
                    app.world_mut()
                        .run_system_once(crate::character::animate)
                        .unwrap();
                    for _ in 0..delay {
                        app.world_mut().resource_mut::<Controls>().set_test_pose(
                            enabled.then_some(Snapshot {
                                horizontal: Vec2::new(30.0, 0.0),
                                vertical: 44.55,
                                ..Default::default()
                            }),
                        );
                        app.world_mut()
                            .resource_mut::<Time>()
                            .advance_by(Duration::from_millis(17));
                        app.world_mut()
                            .run_system_once(crate::character::animate)
                            .unwrap();
                    }
                    if refused {
                        let preview = app.world().resource::<Controls>().display.preview.unwrap();
                        app.world_mut()
                            .resource_mut::<Controls>()
                            .reconcile_preview(
                                Some(11),
                                preview.created,
                                eq_client_core::WorldPosition::default(),
                                true,
                            );
                    }
                    app.world_mut()
                        .run_system_once(crate::character::animate)
                        .unwrap();
                    let mut commands: Vec<_> = requests.try_iter().collect();
                    assert!(commands.iter().any(|command| matches!(
                        command,
                        eq_client_core::ClientCommand::Posture(Stamped {
                            command: PostureCommand::Jump { .. },
                            ..
                        })
                    )));
                    // Only the wall-clock request stamps differ between the
                    // two executions. Preserve and compare every action field.
                    for command in &mut commands {
                        match command {
                            eq_client_core::ClientCommand::Step(Stamped {
                                stamp: Stamp { created, .. },
                                command: StepCommand::Move(_),
                            })
                            | eq_client_core::ClientCommand::Posture(Stamped {
                                stamp: Stamp { created, .. },
                                command: PostureCommand::Jump { .. },
                            }) => {
                                *created = stamp;
                            }
                            _ => {}
                        }
                    }
                    lists.push(format!("{commands:?}"));
                }
                assert_eq!(
                    lists[0], lists[1],
                    "{milliseconds}ms delay={delay} refused={refused}"
                );
            }
        }
    }
}

fn ordinary_pose_clock(mut controls: ResMut<Controls>) {
    // Negative control: the merged #710 selector reads the unchanged
    // orientation timeline, even after the translation path is finished.
    controls.display.drawn_pose = controls.display.visual.as_ref().and_then(|visual| {
        visual
            .pose
            .as_ref()
            .and_then(|path| path.at(visual.elapsed))
    });
}

fn release_frame(app: &mut App) {
    app.world_mut()
        .resource_mut::<Time>()
        .advance_by(Duration::from_micros(16_667));
    app.update();
}

fn resume_translation(app: &mut App, root: Entity) {
    let from = crate::motion::drawn_of(app.world().get::<Transform>(root).unwrap());
    let mut controls = app.world_mut().resource_mut::<Controls>();
    controls.sample.sent_span = 0.1;
    controls
        .display
        .visual
        .as_mut()
        .unwrap()
        .release_translation(false);
    controls.display_sample(from, crate::world_position((Vec3::X * 2.0).to_array(), 0.0));
}

#[test]
fn release_restore_cursor_keeps_the_ordinary_walk_and_run_pose_clock() {
    for walking in [false, true] {
        let mut path = Path::default();
        path.push(
            0.0,
            Snapshot {
                horizontal: Vec2::X * 10.0,
                vertical: 0.0,
                forward: if walking { Forward::Walk } else { Forward::Run },
            },
        );
        let (mut app, root) = render_app(path, Vec3::X, 0.25);
        app.world_mut().resource_mut::<Controls>().choices.walking = walking;
        for _ in 0..4 {
            release_frame(&mut app);
        }
        let moving = if walking { "L01" } else { "L02" };
        assert_eq!(crate::character::testing::clip(app.world(), root), moving);
        let mut phase = crate::character::testing::elapsed(app.world(), root);
        app.world_mut()
            .resource_mut::<Controls>()
            .display
            .restore_translation = true;
        for _ in 0..3 {
            release_frame(&mut app);
            assert_eq!(crate::character::testing::clip(app.world(), root), moving);
            let next = crate::character::testing::elapsed(app.world(), root);
            assert!(next > phase, "restore restarted the moving clip");
            phase = next;
            let controls = app.world().resource::<Controls>();
            let cursor = controls
                .display
                .visual
                .as_ref()
                .unwrap()
                .translation
                .as_ref()
                .unwrap();
            assert!(cursor.finished() && !cursor.rested());
            assert_eq!(controls.drawn_pose().unwrap().horizontal, Vec2::X * 10.0);
        }
    }
}

#[test]
fn release_rest_stops_walk_and_run_at_the_translation_endpoint() {
    for walking in [false, true] {
        for snapshots in [false, true] {
            let mut rotations = Vec::new();
            for baseline in [false, true] {
                let mut path = Path::default();
                if snapshots {
                    path.push(
                        0.0,
                        Snapshot {
                            horizontal: Vec2::X * 10.0,
                            vertical: 0.0,
                            forward: if walking { Forward::Walk } else { Forward::Run },
                        },
                    );
                }
                let (mut app, root) = render_app(path, Vec3::X, 0.25);
                app.world_mut().resource_mut::<Controls>().choices.walking = walking;
                if baseline {
                    app.add_systems(
                        Update,
                        ordinary_pose_clock
                            .after(interpolate)
                            .before(crate::character::animate),
                    );
                }
                let original_world = app
                    .world()
                    .resource::<OnlineState>()
                    .world()
                    .player()
                    .unwrap()
                    .position;
                for _ in 0..4 {
                    release_frame(&mut app);
                }
                let moving_clip = if walking { "L01" } else { "L02" };
                assert_eq!(
                    crate::character::testing::clip(app.world(), root),
                    moving_clip
                );
                {
                    let mut controls = app.world_mut().resource_mut::<Controls>();
                    let visual = controls.display.visual.as_mut().unwrap();
                    // render_app's target rotation is the ordinary sample
                    // facing; make the initial pose agree for this flat path.
                    visual.from.rotation = visual.to.rotation;
                    visual.release_translation(true);
                    assert!(visual.translation.is_some());
                }
                for _ in 0..3 {
                    release_frame(&mut app);
                }
                assert_eq!(
                    app.world().get::<Transform>(root).unwrap().translation,
                    Vec3::X
                );
                rotations.push(app.world().get::<Transform>(root).unwrap().rotation);
                assert!(
                    app.world()
                        .resource::<Controls>()
                        .display
                        .visual
                        .as_ref()
                        .unwrap()
                        .elapsed
                        < 0.25
                );
                assert_eq!(
                    crate::character::testing::clip(app.world(), root),
                    if baseline { moving_clip } else { "P01" },
                    "walking={walking} snapshots={snapshots} baseline={baseline}"
                );
                assert_eq!(
                    app.world()
                        .resource::<OnlineState>()
                        .world()
                        .player()
                        .unwrap()
                        .position,
                    original_world
                );
                if !baseline {
                    for _ in 0..2 {
                        release_frame(&mut app);
                    }
                    assert_eq!(crate::character::testing::clip(app.world(), root), "P01");
                    // New submitted deck-free travel resumes animation;
                    // the standing snapshot cannot stick over a fresh leg.
                    resume_translation(&mut app, root);
                    for _ in 0..2 {
                        release_frame(&mut app);
                    }
                    assert_eq!(
                        crate::character::testing::clip(app.world(), root),
                        moving_clip
                    );
                }
            }
            assert_eq!(
                rotations[0], rotations[1],
                "presentation changed the rotation clock"
            );
        }
    }
}
