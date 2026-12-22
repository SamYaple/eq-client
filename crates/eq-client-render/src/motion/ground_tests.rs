//! Actual input/receive/present with the unchanged ordinary session guard.
use super::*;
use crate::keys::Act;
use eq_client_core::movement::{Liquid, Liquids};
use eq_client_core::{movement::MotionAnswer, stamp::Admitted};
use eq_client_core::{movement::MotionCommand, stamp::Stamped};
use eq_network_game::movement::{GroundSampleResult, MotionSession, TITANIUM_FLAGS, UpdateGate};
use std::{collections::VecDeque, sync::mpsc};

mod camera_locked;
mod guidance;
mod orbit;
mod pursuit;
mod turn_release;

struct Dry;
impl Liquids for Dry {
    fn liquid_at(&self, _: Vec3) -> Option<Liquid> {
        None
    }
    fn passes_through(&self, _: Vec3, _: Vec3, _: Liquid) -> bool {
        false
    }
    fn segment_known(&self, _: Vec3, _: Vec3) -> bool {
        true
    }
    fn within(&self, _: Vec3, _: Vec3) -> Option<Box<dyn Liquids>> {
        Some(Box::new(Self))
    }
}

#[derive(Clone, Copy, Debug)]
struct Row {
    shown: Vec3,
    predicted: Vec3,
    focus: Vec3,
    camera: Vec3,
    owned: Vec3,
    forward: bool,
    accepted_before_commands: eq_client_core::WorldPosition,
    accepted: eq_client_core::WorldPosition,
    ordinary_bridge: bool,
}

struct ResultNews {
    due: u32,
    created: Instant,
    position: eq_client_core::WorldPosition,
    refused: Option<String>,
}

struct Submission {
    at: Instant,
    sample: eq_network_game::movement::PositionPacket,
    accepted: Admission,
    committed_before_call: eq_client_core::WorldPosition,
    stage: &'static str,
    body: [u8; 36],
}

#[derive(Clone, Copy)]
struct Admission {
    created: Instant,
    position: eq_client_core::WorldPosition,
}

#[derive(Clone, Copy)]
struct SendWitness {
    accepted: Admission,
    committed_before_call: eq_client_core::WorldPosition,
    stage: &'static str,
}

fn submit(
    packets: &mut Vec<(Instant, eq_client_core::WorldPosition, i16)>,
    submissions: &mut Vec<Submission>,
    now: Instant,
    witness: SendWitness,
    sample: &eq_network_game::movement::PositionPacket,
) -> anyhow::Result<()> {
    anyhow::ensure!(
        witness.accepted.created <= now,
        "acceptance is in the future"
    );
    anyhow::ensure!(
        sample.position == witness.accepted.position,
        "reported position differs from independently accepted motion"
    );
    let body = sample.encode()?;
    // Independently accepted coordinates must also be the actual float bytes
    // handed to the Titanium transport encoder, not just packet metadata.
    for (offset, value) in [
        (4, witness.accepted.position.y),
        (24, witness.accepted.position.x),
        (28, witness.accepted.position.z),
    ] {
        anyhow::ensure!(
            body[offset..offset + 4] == value.to_le_bytes(),
            "encoded position differs from independent admission"
        );
    }
    packets.push((now, sample.position, sample.animation));
    submissions.push(Submission {
        at: now,
        sample: *sample,
        accepted: witness.accepted,
        committed_before_call: witness.committed_before_call,
        stage: witness.stage,
        body,
    });
    Ok(())
}

struct Scene {
    app: App,
    commands: mpsc::Receiver<ClientCommand>,
    news: mpsc::Sender<eq_client_core::WorldUpdate>,
    owner: MotionSession,
    // Same genuine inputs, calibration and existing guards, committed through
    // a separate no-transport session before checking the actual send. Its
    // expectation is not taken from the emitted packet or unchecked proposal.
    independent_owner: MotionSession,
    base: Instant,
    frame: u32,
    elapsed: Duration,
    delay: u32,
    replies: VecDeque<ResultNews>,
    packets: Vec<(Instant, eq_client_core::WorldPosition, i16)>,
    submissions: Vec<Submission>,
    last_admission: Admission,
    origin: eq_client_core::WorldPosition,
    observations: usize,
    admissions: usize,
    refusals: usize,
    early_refuse: bool,
    ordinary_stops: usize,
    ordinary_modes: Vec<MovementMode>,
    ordinary_supports: Vec<Option<Support>>,
    speed_trace: Option<Vec<SpeedSample>>,
}

#[derive(Clone)]
struct CarrierFixture {
    collision: CollisionWorld,
    origin: eq_client_core::WorldPosition,
    body: PlayerBody,
    ship: eq_client_core::SpawnState,
    native: bool,
    clock: Option<Instant>,
}

#[allow(
    clippy::too_many_lines,
    reason = "one qualified fixture keeps installed and controlled geometry explicit"
)]
fn docked_carrier(native: bool, installed: bool) -> CarrierFixture {
    use eq_client_core::movement::{CollisionInstance, CollisionMesh};
    use std::sync::Arc;
    let pose = eq_client_core::WorldPosition {
        x: 277.,
        y: 21.,
        z: -19.5,
        heading: 0.75,
    };
    let transform = crate::zone::placement(pose)
        .with_rotation(Quat::from_rotation_y(eq_client_core::static_yaw(
            pose.heading,
        )))
        .with_scale(Vec3::splat(
            crate::entities::Drawn::by(InstalledClient::Titanium, None, (72, 2, 0.)).scale,
        ));
    let mut height = 6.;
    let (mut world, local) = if installed {
        let directory = std::env::var("EQ_CARRIER_TRANSFER_DIR")
            .expect("set the authorized local Titanium asset directory");
        let directory = std::path::Path::new(&directory);
        let zone = eq_client_assets::load_zone_collision(directory, "qeynos").unwrap();
        let actor =
            eq_client_assets::actors::load_installed_actor(directory, "qeynos", "PRE").unwrap();
        let human = eq_client_assets::characters::load_installed_character(
            directory,
            "qeynos",
            "HUM",
            &eq_client_assets::characters::CharacterArchives::default(),
        )
        .unwrap();
        height = human.height();
        println!(
            "installed carrier172 PRE triangles={} scale={} player_height={height} feet=3.75 pose={pose:?}",
            actor.model.collision.len(),
            transform.scale.x
        );
        (
            crate::scene_collision::zone_collision(&zone)
                .unwrap()
                .with_swim_origin(3.75),
            actor.model.collision,
        )
    } else {
        // A deterministic supported-carrier seam; the ignored installed row
        // below separately qualifies the exact authored Qeynos/PRE geometry.
        let point = |x, y| {
            Vec3::from_array(eq_client_core::render_position(
                eq_client_core::WorldPosition {
                    x,
                    y,
                    z: 2.25,
                    heading: 0.,
                },
            ))
        };
        let mut triangles = vec![
            [point(243.5, 0.), point(270., 0.), point(243.5, 20.)],
            [point(270., 0.), point(270., 20.), point(243.5, 20.)],
        ];
        let inverse = transform.compute_affine().inverse();
        for triangle in &mut triangles {
            if (triangle[1] - triangle[0])
                .cross(triangle[2] - triangle[0])
                .y
                < 0.
            {
                triangle.swap(1, 2);
            }
            *triangle = triangle.map(|point| inverse.transform_point3(point));
        }
        let floor = CollisionWorld::new([
            [
                [-2000., 0., -2000.],
                [-2000., 0., 2000.],
                [2000., 0., -2000.],
            ],
            [[2000., 0., -2000.], [-2000., 0., 2000.], [2000., 0., 2000.]],
        ])
        .unwrap()
        .with_liquids(Dry);
        (
            floor,
            triangles
                .into_iter()
                .map(|triangle| triangle.map(|point| point.to_array()))
                .collect(),
        )
    };
    let mesh = Arc::new(
        CollisionMesh::new(local.into_iter().map(|triangle| {
            triangle.map(|point| (Vec3::from_array(point) * transform.scale).to_array())
        }))
        .unwrap(),
    );
    world.set_spawn_instances(vec![(
        172,
        CollisionInstance::new(mesh, transform.translation, transform.rotation)
            .unwrap()
            .with_spawn_kind(eq_client_core::SpawnKind::Npc),
    )]);
    let mut ship = crate::online::testing::pet(172, 7);
    ship.race = 72;
    ship.gender = 2;
    ship.position = pose;
    ship.forward = 0.;
    ship.velocity = [0.; 3];
    CarrierFixture {
        collision: world,
        origin: eq_client_core::WorldPosition {
            x: 200.,
            y: 10.,
            z: 3.75,
            heading: 128.,
        },
        body: PlayerBody {
            feet_offset: 3.75,
            height,
            size: 6.,
        },
        ship,
        native,
        clock: None,
    }
}

fn carrier_crossing(installed: bool) {
    let mut failed = Vec::new();
    for delay in [0, 6] {
        let mut distances = Vec::new();
        for native in [false, true] {
            let mut scene = Scene::with_carrier_fixture(
                delay,
                true,
                29.866_667,
                false,
                Some(docked_carrier(native, installed)),
            );
            for _ in 0..60 {
                scene.step(true);
            }
            let mut previous = latency_tests::shown(&mut scene.app).0;
            let start = world_position(previous.to_array(), 128.);
            let mut distance = 0.;
            let mut stopped = 0;
            let mut stopped_run = 0;
            let mut longest_stop = 0;
            for _ in 0..60 {
                let shown = scene.step(true).shown;
                let delta = (shown - previous).with_y(0.).length();
                distance += delta;
                stopped += usize::from(delta < 0.000_01);
                stopped_run = if delta < 0.000_01 { stopped_run + 1 } else { 0 };
                longest_stop = longest_stop.max(stopped_run);
                previous = shown;
            }
            let end = world_position(previous.to_array(), 128.);
            println!(
                "carrier-crossing installed={installed} delay={delay} native={native} path={distance} stopped_frames={stopped} longest_stop_frames={longest_stop} start={start:?} end={end:?} native_observations={} ordinary_requests={} packets={}",
                scene.observations,
                scene.ordinary_modes.len(),
                scene.packets.len()
            );
            assert!(
                scene.ordinary_supports.iter().any(
                    |support| matches!(support,Some(Support::Spawn(sample)) if sample.spawn_id==172)
                ),
                "fixture never produced an actual supported-carrier request"
            );
            assert_eq!(scene.refusals, 0);
            if native && longest_stop >= 6 {
                failed.push((delay, "zero-frame"));
            }
            distances.push(distance);
        }
        if (distances[1] - distances[0]).abs() / distances[0] > 0.01 {
            failed.push((delay, "distance"));
        }
    }
    assert_eq!(
        failed,
        Vec::new(),
        "supported carrier handover lost time/distance"
    );
}

// Fixed before observing crossing outcomes. Frame93 is an ordinary admission
// for both7-frame (reply0) and13-frame (reply6) cycles, and a native3-frame
// admission. The92 held warmup frames follow the initial idle frame.
const MATCHED_WARMUP_FRAMES: u32 = 92;
const MATCHED_APPROACH_X: f32 = 230.;
const CARRIER_SPEED: f32 = 29.866_667;

fn warm_carrier(fixture: CarrierFixture, delay: u32) -> (Scene, Vec<f32>) {
    let mut scene = Scene::with_carrier_fixture(delay, true, CARRIER_SPEED, false, Some(fixture));
    let mut previous = latency_tests::shown(&mut scene.app).0;
    let mut speeds = Vec::new();
    for _ in 0..MATCHED_WARMUP_FRAMES {
        let row = scene.step(true);
        speeds.push((row.shown - previous).with_y(0.).length() * 60.);
        assert!(
            (row.shown.y - 3.75).abs() < 0.001,
            "warmup left the clear approach"
        );
        previous = row.shown;
    }
    assert!(scene.ordinary_supports.iter().all(Option::is_none));
    assert_eq!(scene.refusals, 0);
    (scene, speeds)
}

fn matched_carrier(
    installed: bool,
    native: bool,
    delay: u32,
    clock: Instant,
    approach_x: f32,
) -> Scene {
    let target = eq_client_core::WorldPosition {
        x: approach_x,
        y: 10.,
        z: 3.75,
        heading: 128.,
    };
    let mut fixture = docked_carrier(native, installed);
    fixture.clock = Some(clock);
    fixture.origin.x = 150.;
    let initial = Vec3::from_array(eq_client_core::render_position(fixture.origin));
    let (mut pilot, _) = warm_carrier(fixture.clone(), delay);
    let travelled = latency_tests::shown(&mut pilot.app).0 - initial;
    // Coordinate alignment of the untouched warmup only. No correction,
    // clock/velocity reset, geometry swap or outcome-based adjustment occurs
    // at the fixed measurement boundary or during its following one second.
    fixture.origin = world_position(
        (Vec3::from_array(eq_client_core::render_position(target)) - travelled).to_array(),
        target.heading,
    );
    let (mut scene, speeds) = warm_carrier(fixture, delay);
    let shown = latency_tests::shown(&mut scene.app).0;
    assert!(shown.distance(Vec3::from_array(eq_client_core::render_position(target))) < 0.001);
    let settled = &speeds[speeds.len() - 8..];
    assert!(
        settled
            .iter()
            .all(|speed| (*speed - CARRIER_SPEED).abs() < 0.01),
        "unsettled approach velocity: {settled:?}"
    );
    assert_eq!(scene.frame, 93);
    let latest = scene.replies.back().expect("matched latest admission");
    assert_eq!(latest.due, scene.frame + delay + 1);
    assert!(latest.refused.is_none());
    assert_eq!(latest.position, scene.owner.position());
    let world = scene.app.world_mut();
    let controls = world.resource::<Controls>();
    assert_eq!(controls.ground.active(), native);
    assert!(
        controls
            .ground
            .current
            .is_none_or(|frame| frame.carrier.is_none())
    );
    let collision = world.resource::<Collision>().0.as_ref().unwrap();
    let feet_offset = 3.75;
    // The actor, worker endpoint and every pending reply all precede the
    // first possible carrier handover, including ordinary future playback.
    for position in std::iter::once(world_position(shown.to_array(), 128.))
        .chain(std::iter::once(scene.owner.position()))
        .chain(scene.replies.iter().map(|reply| reply.position))
    {
        let feet =
            Vec3::from_array(eq_client_core::render_position(position)) - Vec3::Y * feet_offset;
        assert!(
            collision
                .support(feet)
                .is_some_and(|floor| floor.abs() < 0.001)
        );
        assert_eq!(collision.ground_frame_carrier(feet, 5.), None);
    }
    println!(
        "MATCHED-START {}",
        serde_json::json!({
            "installed": installed, "native": native, "delay_frames": delay,
            "fixed_target": target, "actual_shown": world_position(shown.to_array(),128.),
            "worker_position": scene.owner.position(), "frame": scene.frame,
            "latest_reply_due_frame": latest.due,
            "latest_request_created_ns": latest.created.duration_since(clock).as_nanos(),
            "settled_last8_speeds": settled, "submissions_before": scene.submissions.len(),
            "qualification": "normal held-input warmup; fixed measurement pose and frame; no state transplant",
        })
    );
    scene
}

struct MeasuredRun {
    horizontal: f64,
    stopped: u32,
    packet_times: Vec<u128>,
    samples: Vec<eq_network_game::movement::PositionPacket>,
    accepted_positions: Vec<eq_client_core::WorldPosition>,
    max_time_budget_excess: f64,
    max_session_lead: f64,
    max_pre_owner_lead: f64,
    max_accepted_budget_excess: f64,
    roundoff: f64,
}

#[allow(
    clippy::too_many_lines,
    reason = "one observed frame trace keeps actor, actual admission and delayed receipt separate"
)]
fn measure_carrier(scene: &mut Scene, frames: u32, installed: bool, native: bool) -> MeasuredRun {
    let start_at = scene.now();
    let before = scene.submissions.len();
    let mut previous = latency_tests::shown(&mut scene.app).0;
    let start = previous;
    let mut drawn_history = std::collections::BTreeMap::from([(start_at, start)]);
    let start_admission = scene.owner.position();
    let mut horizontal = 0_f64;
    let mut spatial = 0_f64;
    let mut stopped = 0;
    let mut max_time_budget_excess = 0_f64;
    let mut max_session_lead = 0_f64;
    let mut max_pre_owner_lead = 0_f64;
    let mut max_accepted_budget_excess = 0_f64;
    let mut rows = Vec::new();
    let mut roundoff = 4. * f64::from(f32::EPSILON) * f64::from(start.abs().max_element().max(1.));
    for _ in 0..frames {
        let row = scene.step(true);
        drawn_history.insert(scene.now(), row.shown);
        let elapsed = scene.now().duration_since(start_at);
        let delta = (row.shown - previous).as_dvec3();
        horizontal += delta.with_y(0.).length();
        spatial += delta.length();
        stopped += u32::from(delta.with_y(0.).length() < 0.000_01);
        assert_eq!(row.shown, row.focus);
        assert_eq!(row.accepted, scene.last_admission.position);
        let shown = world_position(row.shown.to_array(), 128.);
        let received = scene
            .app
            .world()
            .resource::<online::OnlineState>()
            .world()
            .player()
            .unwrap()
            .position;
        let age = scene.now().duration_since(scene.last_admission.created);
        let lead = f64::from(shown.x) - f64::from(row.accepted.x);
        let accepted_allowance =
            f64::from(CARRIER_SPEED) * age.min(MAX_CYCLE_DURATION).as_secs_f64();
        max_time_budget_excess = max_time_budget_excess
            .max(horizontal - f64::from(CARRIER_SPEED) * elapsed.as_secs_f64());
        max_session_lead = max_session_lead.max(lead);
        max_pre_owner_lead =
            max_pre_owner_lead.max(f64::from(shown.x) - f64::from(row.accepted_before_commands.x));
        max_accepted_budget_excess = max_accepted_budget_excess.max(lead - accepted_allowance);
        roundoff = roundoff
            .max(4. * f64::from(f32::EPSILON) * f64::from(row.shown.abs().max_element().max(1.)));
        rows.push(serde_json::json!({
            "frame": scene.frame, "elapsed_ns": elapsed.as_nanos(), "shown": shown,
            "session_accepted": row.accepted,
            "session_accepted_before_commands": row.accepted_before_commands,
            "ordinary_bridge": row.ordinary_bridge,
            "session_accepted_created_ns": scene.last_admission.created.duration_since(scene.base).as_nanos(),
            "client_received": received, "session_lead": lead,
            "received_lead": f64::from(shown.x) - f64::from(received.x),
            "accepted_elapsed_allowance": accepted_allowance,
            "rendered_travel": horizontal,
            "session_travel": f64::from(row.accepted.x) - f64::from(start_admission.x),
            "calibrated_elapsed_budget": f64::from(CARRIER_SPEED) * elapsed.as_secs_f64(),
            "owned_velocity": row.owned.to_array(), "pending_replies": scene.replies.len(),
        }));
        previous = row.shown;
    }
    let packets: Vec<_> = scene.submissions[before..].iter().map(|submitted| {
        serde_json::json!({
            "elapsed_ns": submitted.at.duration_since(start_at).as_nanos(),
            "position": submitted.sample.position, "sequence": submitted.sample.sequence,
            "delta": submitted.sample.delta, "animation": submitted.sample.animation,
            "delta_heading": submitted.sample.delta_heading, "titanium_body": submitted.body.to_vec(),
            "independently_accepted": submitted.accepted.position,
            "accepted_created_ns": submitted.accepted.created.duration_since(scene.base).as_nanos(),
            "actual_committed_before_call": submitted.committed_before_call,
            "send_stage": submitted.stage,
        })
    }).collect();
    let packet_times = scene.submissions[before..]
        .iter()
        .map(|submitted| submitted.at.duration_since(start_at).as_nanos())
        .collect();
    let samples = scene.submissions[before..]
        .iter()
        .map(|submitted| submitted.sample)
        .collect();
    if native {
        for submitted in &scene.submissions[before..] {
            let completed = drawn_history
                .get(&submitted.accepted.created)
                .expect("sent native state must identify an observed completed frame");
            let accepted =
                Vec3::from_array(eq_client_core::render_position(submitted.accepted.position));
            assert!(
                f64::from(completed.distance(accepted)) <= roundoff,
                "guard admission did not match independent rendered-frame history"
            );
        }
    }
    let accepted_positions = scene.submissions[before..]
        .iter()
        .map(|submitted| submitted.accepted.position)
        .collect();
    println!(
        "GATE326-RUN {}",
        serde_json::json!({
            "installed": installed, "native": native, "delay_frames": scene.delay, "frames": frames,
            "elapsed_ns": scene.now().duration_since(start_at).as_nanos(),
            "start": world_position(start.to_array(),128.), "end": world_position(previous.to_array(),128.),
            "start_session_accepted": start_admission, "horizontal_path": horizontal,
            "spatial_path": spatial, "stopped_frames": stopped,
            "max_calibrated_time_excess": max_time_budget_excess, "roundoff_bound": roundoff,
            "max_literal_session_lead": max_session_lead,
            "max_pre_owner_lead": max_pre_owner_lead,
            "max_accepted_elapsed_budget_excess": max_accepted_budget_excess,
            "actual_submissions": packets, "session_acceptance_frames": rows,
        })
    );
    assert_eq!(scene.refusals, 0);
    assert!(scene.ordinary_supports.iter().any(|support| {
        matches!(support, Some(Support::Spawn(sample)) if sample.spawn_id == 172)
    }));
    for pair in scene.packets.windows(2) {
        assert!(pair[1].0.duration_since(pair[0].0) > TITANIUM_FLAGS.spacing);
    }
    MeasuredRun {
        horizontal,
        stopped,
        packet_times,
        samples,
        accepted_positions,
        max_time_budget_excess,
        max_session_lead,
        max_pre_owner_lead,
        max_accepted_budget_excess,
        roundoff,
    }
}

fn gate326(installed: bool, frames: u32) {
    let mut failures = Vec::new();
    // Ten seconds uses the same straight calibrated run with a nine-second
    // antecedent. Its final second reaches the unchanged230 approach point;
    // no fake floor, shorter duration or slower speed makes the route fit.
    let approach = if frames == 600 {
        MATCHED_APPROACH_X - CARRIER_SPEED * 9.
    } else {
        MATCHED_APPROACH_X
    };
    for delay in [0, 6] {
        let clock = Instant::now();
        let mut runs = Vec::new();
        for native in [false, true] {
            let mut scene = matched_carrier(installed, native, delay, clock, approach);
            let run = measure_carrier(&mut scene, frames, installed, native);
            if native {
                if run.max_time_budget_excess > run.roundoff {
                    failures.push((delay, "calibrated elapsed-time excess"));
                }
                if run.stopped != 0 {
                    failures.push((delay, "stopped frame during qualified crossing/run"));
                }
                if run.max_session_lead > f64::from(CARRIER_SPEED) * 0.1 + run.roundoff {
                    failures.push((delay, "actual owner lead exceeds two admission intervals"));
                }
                if run.max_pre_owner_lead
                    > f64::from(CARRIER_SPEED) * (0.1 + 1. / 60.) + run.roundoff
                {
                    failures.push((
                        delay,
                        "pre-owner lead exceeds admission intervals plus frame",
                    ));
                }
                if run.max_accepted_budget_excess > run.roundoff {
                    failures.push((delay, "accepted elapsed budget exceeded"));
                }
            }
            runs.push(run);
        }
        let relative = (runs[1].horizontal / runs[0].horizontal - 1.).abs();
        println!(
            "GATE326-COMPARE {}",
            serde_json::json!({
                "installed": installed, "frames": frames, "delay_frames": delay,
                "relative_percent": relative * 100., "ordinary_held_frames": runs[0].stopped,
                "candidate_stopped_frames": runs[1].stopped,
                "ordinary_packet_times": runs[0].packet_times,
                "candidate_packet_times": runs[1].packet_times,
            })
        );
        let same_count = runs[0].packet_times.len() == runs[1].packet_times.len();
        let within_frame = runs[0]
            .packet_times
            .iter()
            .zip(&runs[1].packet_times)
            .all(|(main, candidate)| main.abs_diff(*candidate) <= 16_666_667);
        if !same_count || !within_frame {
            failures.push((delay, "actual packet count/timing differs"));
        }
        // This formerly compared absolute coordinates across legacy proposal
        // playback and native completed observations. Those frontiers differ
        // even on clear ground. Mail329 requires each actual send to equal
        // motion independently admitted at that instant, not the other
        // controller's coordinates. Keep count/cadence/path/speed independent.
        for run in &runs {
            if run.samples.len() != run.accepted_positions.len()
                || run
                    .samples
                    .iter()
                    .zip(&run.accepted_positions)
                    .any(|(sample, accepted)| sample.position != *accepted)
            {
                failures.push((delay, "sent position differs from independent admission"));
            }
        }
        let coordinate_noise = runs[0].roundoff.max(runs[1].roundoff);
        let mut semantics_differ = false;
        for (main, candidate) in runs[0].samples.iter().zip(&runs[1].samples) {
            if main.animation != candidate.animation
                || main.delta_heading != candidate.delta_heading
                || main.sequence != candidate.sequence
                || main.position.heading.to_bits() != candidate.position.heading.to_bits()
                || Vec3::from(main.delta)
                    .as_dvec3()
                    .distance(Vec3::from(candidate.delta).as_dvec3())
                    > coordinate_noise
            {
                semantics_differ = true;
            }
        }
        if semantics_differ {
            failures.push((delay, "actual packet body semantics differ"));
        }
        if frames == 600 && relative > 0.04 {
            failures.push((delay, "matched ten-second travel differs by over4%"));
        }
    }
    assert!(failures.is_empty(), "{failures:?}");
}

#[test]
fn native_ground_matched_supported_carrier_crossing() {
    gate326(false, 60);
}

#[test]
#[ignore = "requires authorized installed Titanium assets; offline CPU collision only"]
fn installed_qeynos_matched_supported_carrier_crossing() {
    gate326(true, 60);
}

#[test]
fn native_ground_ten_second_matched_carrier_run() {
    gate326(false, 600);
}

#[test]
fn supported_carrier_handover_does_not_add_receipt_delay_to_observation_spacing() {
    for delay in [0, 6] {
        for shift in [-CARRIER_SPEED / 60., 0., CARRIER_SPEED / 60.] {
            let mut scene = matched_carrier(
                false,
                true,
                delay,
                Instant::now(),
                MATCHED_APPROACH_X + shift,
            );
            let run = measure_carrier(&mut scene, 60, false, true);
            // A first ordinary observation waits at most one50ms interval
            // after a native observation less than one interval beyond
            // admission. Later spacing is50ms regardless of receipt delay.
            // Pending is never called acceptance; actual owner is observed.
            let admitted_bound = f64::from(CARRIER_SPEED) * 0.1;
            let before_owner_bound = f64::from(CARRIER_SPEED) * (0.1 + 1. / 60.);
            assert!(run.max_session_lead <= admitted_bound + run.roundoff);
            assert!(run.max_pre_owner_lead <= before_owner_bound + run.roundoff);
            assert_eq!(run.stopped, 0);
            assert!(run.max_time_budget_excess <= run.roundoff);
            assert_eq!(run.packet_times, vec![466_666_676]);
            println!(
                "BRIDGE327 delay={delay} shift={shift} post_owner={} pre_owner={} post_bound={admitted_bound} pre_bound={before_owner_bound}",
                run.max_session_lead, run.max_pre_owner_lead
            );
        }
    }
}

#[test]
fn reported_position_check_rejects_a_drawn_but_unaccepted_step() {
    let mut scene = Scene::new(0, true);
    let mut row = scene.step(true);
    for _ in 0..7 {
        row = scene.step(true);
    }
    let accepted = scene.independent_admission();
    let mut packet = scene.submissions.last().unwrap().sample;
    packet.position = world_position(row.shown.to_array(), accepted.position.heading);
    assert_ne!(
        packet.position, accepted.position,
        "control needs a pending frame"
    );
    let witness = SendWitness {
        accepted,
        committed_before_call: scene.owner.position(),
        stage: "negative control: reject an unadmitted displayed point",
    };
    let mut packets = Vec::new();
    let mut submissions = Vec::new();
    assert!(
        submit(
            &mut packets,
            &mut submissions,
            scene.now(),
            witness,
            &packet
        )
        .is_err()
    );
    assert!(submissions.is_empty());
    packet.position = accepted.position;
    submit(
        &mut packets,
        &mut submissions,
        scene.now(),
        witness,
        &packet,
    )
    .unwrap();
    assert_eq!(submissions.len(), 1);
    assert_eq!(submissions[0].accepted.position, packet.position);
}

#[test]
fn carrier_display_settlement_distinguishes_new_frames_from_processed_observations() {
    for delay in [0, 6] {
        let mut scene = matched_carrier(false, true, delay, Instant::now(), MATCHED_APPROACH_X);
        let mut drawn = std::collections::BTreeMap::new();
        drawn.insert(scene.now(), latency_tests::shown(&mut scene.app).0);
        let mut previous_admission = scene.owner.sampled();
        let mut processed = 0;
        let mut max_live_after_process = 0_f32;
        let mut max_lead_3d = 0_f32;
        let mut max_lead_before_3d = 0_f32;
        let mut coordinate_noise = 0_f32;
        for _ in 0..60 {
            let row = scene.step(true);
            coordinate_noise =
                coordinate_noise.max(4. * f32::EPSILON * row.shown.abs().max_element().max(1.));
            let accepted = Vec3::from_array(eq_client_core::render_position(row.accepted));
            let before = Vec3::from_array(eq_client_core::render_position(
                row.accepted_before_commands,
            ));
            max_lead_3d = max_lead_3d.max(row.shown.distance(accepted));
            max_lead_before_3d = max_lead_before_3d.max(row.shown.distance(before));
            if scene.owner.sampled() != previous_admission
                && let Some(observation) = drawn.get(&scene.owner.sampled())
            {
                // Processing settles THAT recorded rendered observation to
                // zero. Continuing Input/Present has already drawn a newer
                // frame, which still leads by one actual60Hz frame, not zero.
                assert!(observation.distance(accepted) <= coordinate_noise);
                let residual = row.shown.distance(accepted);
                assert!(residual > 0.49);
                assert!(residual <= CARRIER_SPEED / 60. + coordinate_noise);
                max_live_after_process = max_live_after_process.max(residual);
                processed += 1;
            }
            previous_admission = scene.owner.sampled();
            drawn.insert(scene.now(), row.shown);
        }
        assert!(processed > 10);
        // "Frame cap" is the production150ms maximum physics step, not the
        // actual16.667ms render frame. Keep both interpretations observable.
        let frame_cap_travel = CARRIER_SPEED * 0.15;
        assert!(max_lead_3d <= frame_cap_travel + coordinate_noise);
        assert!(max_lead_before_3d <= frame_cap_travel + coordinate_noise);
        let mut first_zero = None;
        for released in 1..=60 {
            let row = scene.step(false);
            coordinate_noise =
                coordinate_noise.max(4. * f32::EPSILON * row.shown.abs().max_element().max(1.));
            let accepted = Vec3::from_array(eq_client_core::render_position(row.accepted));
            if row.owned == Vec3::ZERO
                && row.shown.distance(accepted) <= coordinate_noise
                && scene.replies.is_empty()
            {
                first_zero.get_or_insert(released);
            }
        }
        assert!(first_zero.is_some(), "stopped prefix never settled");
        println!(
            "SETTLE329 delay={delay} processed={processed} current_frame_residual={max_live_after_process} peak3d={max_lead_3d} peak_pre3d={max_lead_before_3d} frame_cap_travel={frame_cap_travel} first_zero_release_frame={first_zero:?}"
        );
    }
}

#[test]
#[ignore = "requires authorized installed Titanium assets; full normal input and collision route qualification"]
fn installed_qeynos_ten_second_matched_carrier_run() {
    gate326(true, 600);
}

#[test]
#[ignore = "pre326 raw-display1% comparison retained as a diagnostic, not the approved gate"]
fn native_ground_transfers_once_to_supported_carrier_without_a_zero_sample() {
    carrier_crossing(false);
}

#[test]
#[ignore = "pre326 raw-display1% diagnostic, requiring authorized installed Titanium assets"]
fn installed_qeynos_pre_carrier172_crossing_matches_main() {
    carrier_crossing(true);
}

#[test]
fn supported_carrier_handover_release_and_late_results_never_replay_travel() {
    for delay in [0, 6] {
        let mut scene = Scene::with_carrier_fixture(
            delay,
            true,
            29.866_667,
            false,
            Some(docked_carrier(true, false)),
        );
        for _ in 0..120 {
            scene.step(true);
        }
        assert!(
            scene
                .app
                .world()
                .resource::<Controls>()
                .ground
                .current
                .is_some_and(|frame| {
                    frame
                        .carrier
                        .is_some_and(|riding| riding.sample.spawn_id == 172)
                }),
            "release fixture must exercise the active supported-carrier continuation"
        );
        assert!(scene.ordinary_supports.iter().any(|support| {
            matches!(support, Some(Support::Spawn(sample)) if sample.spawn_id == 172)
        }));
        let mut previous = scene.step(false);
        for _ in 0..60 {
            let row = scene.step(false);
            assert!(!row.forward);
            assert!(row.owned.length() <= previous.owned.length() + 0.000_01);
            let forward = Vec3::from_array(eq_client_core::render_vector([1., 0., 0.]));
            assert!((row.shown - previous.shown).dot(forward) >= -0.000_01);
            assert!(row.shown.distance(previous.shown) <= previous.owned.length() / 60. + 0.000_1);
            assert_eq!(row.shown, row.focus);
            previous = row;
        }
        assert_eq!(previous.owned, Vec3::ZERO);
        assert!(
            previous
                .shown
                .distance(Vec3::from_array(eq_client_core::render_position(
                    scene.owner.position()
                ),))
                < 0.001
        );
        assert_eq!(scene.refusals, 0);
        for packets in scene.packets.windows(2) {
            assert!(packets[1].0.duration_since(packets[0].0) > TITANIUM_FLAGS.spacing);
        }
    }
}

#[test]
fn supported_carrier_handover_genuine_correction_retires_the_continuation() {
    let mut scene = Scene::with_carrier_fixture(
        6,
        true,
        29.866_667,
        false,
        Some(docked_carrier(true, false)),
    );
    for _ in 0..120 {
        scene.step(true);
    }
    assert!(
        scene
            .app
            .world()
            .resource::<Controls>()
            .ground
            .current
            .is_some_and(|frame| {
                frame
                    .carrier
                    .is_some_and(|riding| riding.sample.spawn_id == 172)
            }),
        "correction fixture must exercise the active supported-carrier continuation"
    );
    let corrected = eq_client_core::WorldPosition {
        x: 220.,
        y: 10.,
        z: 3.75,
        heading: 80.,
    };
    scene.correct(corrected);
    scene
        .news
        .send(eq_client_core::WorldUpdate::Game(
            eq_client_core::WorldEvent::Position {
                spawn_id: 7,
                position: corrected,
                velocity: [0.; 3],
                forward: 0.,
                turn: 0.0,
            },
        ))
        .unwrap();
    scene.replies.clear();
    let actual = Vec3::from_array(eq_client_core::render_position(corrected));
    for _ in 0..20 {
        let row = scene.step(false);
        assert_eq!(row.shown, actual);
        assert_eq!(row.focus, actual);
    }
}

// Each piece meets its neighbour exactly; the collision owner's capsule,
// support probes and ordinary walk decide the actual body height.
fn rolling_ground(profile: &[(f32, f32)], wall: bool) -> CollisionWorld {
    let mut triangles = Vec::new();
    for pair in profile.windows(2) {
        let [(a, ay), (b, by)] = [pair[0], pair[1]];
        triangles.extend([
            [[a, ay, -10.], [a, ay, 10.], [b, by, -10.]],
            [[b, by, -10.], [a, ay, 10.], [b, by, 10.]],
        ]);
    }
    if wall {
        triangles.extend([
            [[3., 0., -10.], [3., 0., 10.], [3., 10., -10.]],
            [[3., 10., -10.], [3., 0., 10.], [3., 10., 10.]],
        ]);
    }
    CollisionWorld::new(triangles).unwrap().with_liquids(Dry)
}

#[test]
fn native_ground_rolling_walkable_slopes_keep_the_same_frame_owner() {
    for (delay, speed) in [(0, 6.), (6, 6.), (0, 29.866_667), (6, 29.866_667)] {
        let mut scene = Scene::with_speed(delay, true, speed);
        scene.app.insert_resource(Collision(Some(rolling_ground(
            &[
                (-100., 0.),
                (1., 0.),
                (5., 1.),
                (9., 0.),
                (13., 1.),
                (17., 0.),
                (1000., 0.),
            ],
            false,
        ))));
        let mut handovers = 0;
        let mut restarts = 0;
        let mut prior_native = false;
        let mut stopped_frames = 0;
        let mut previous = latency_tests::shown(&mut scene.app).0;
        for frame in 0..240 {
            let row = scene.step(true);
            let native = scene.app.world().resource::<Controls>().ground.active();
            handovers += usize::from(prior_native && !native);
            restarts += usize::from(!prior_native && native && frame != 0);
            stopped_frames += usize::from(frame > 8 && row.shown.distance(previous) < 0.000_01);
            prior_native = native;
            previous = row.shown;
        }
        println!(
            "rolling delay={delay} speed={speed} handovers={handovers} restarts={restarts} stopped_frames={stopped_frames} final={previous:?}"
        );
        assert_eq!(scene.refusals, 0);
        assert_eq!(handovers, 0, "ordinary slopes changed the recurrence owner");
        assert_eq!(restarts, 0);
        assert_eq!(stopped_frames, 0);
        assert!(previous.x > speed * 3.95);
    }
}

#[test]
fn native_ground_blocked_at_a_ramp_boundary_does_not_restart_while_forward_is_held() {
    for delay in [0, 6] {
        let mut scene = Scene::new(delay, true);
        scene.app.insert_resource(Collision(Some(rolling_ground(
            &[(-100., 0.), (2.95, 0.), (100., 9.705)],
            true,
        ))));
        let mut handovers = 0;
        let mut restarts = 0;
        let mut prior_native = false;
        for frame in 0..300 {
            let row = scene.step(true);
            let native = scene.app.world().resource::<Controls>().ground.active();
            handovers += usize::from(prior_native && !native);
            restarts += usize::from(!prior_native && native && frame != 0);
            prior_native = native;
            assert!(row.shown.x < 2.58, "the collision wall was crossed");
        }
        println!("blocked-ramp delay={delay} handovers={handovers} restarts={restarts}");
        assert_eq!(scene.refusals, 0);
        assert_eq!(handovers, 0, "blocked ramp changed the recurrence owner");
        assert_eq!(restarts, 0, "held input was mistaken for a fresh start");
    }
}

#[test]
fn native_ground_running_key_turn_retains_owner_and_ordinary_path_distance() {
    for speed in [6., 29.866_667] {
        for turn in [Act::TurnLeft, Act::TurnRight] {
            let mut distances = Vec::new();
            for native in [false, true] {
                let mut scene = Scene::with_speed(0, native, speed);
                crate::keys::testing::bind(
                    &mut scene.app,
                    turn,
                    crate::keys::Chord::key(KeyCode::ArrowLeft),
                );
                for _ in 0..90 {
                    scene.step(true);
                }
                latency_tests::key(&mut scene.app, KeyCode::ArrowLeft, true);
                let mut previous = latency_tests::shown(&mut scene.app).0;
                let mut distance = 0.;
                let mut handovers = 0;
                for _ in 0..60 {
                    let row = scene.step(true);
                    distance += row.shown.distance(previous);
                    handovers += usize::from(
                        native && !scene.app.world().resource::<Controls>().ground.active(),
                    );
                    previous = row.shown;
                }
                latency_tests::key(&mut scene.app, KeyCode::ArrowLeft, false);
                for _ in 0..12 {
                    scene.step(true);
                }
                assert_eq!(handovers, 0);
                assert_eq!(scene.refusals, 0);
                for pair in scene.packets.windows(2) {
                    assert!(pair[1].0.duration_since(pair[0].0) > TITANIUM_FLAGS.spacing);
                }
                println!(
                    "key-turn native={native} speed={speed} turn={turn:?} path={distance} packets={}",
                    scene.packets.len()
                );
                distances.push(distance);
            }
            assert!(
                (distances[1] - distances[0]).abs() / distances[0] < 0.01,
                "key turn lost travel versus ordinary path: {distances:?}"
            );
        }
    }
}

#[test]
fn native_ground_granted_strafe_and_diagonal_stay_on_the_ordinary_owner() {
    for diagonal in [false, true] {
        let mut scene = Scene::with_rates(0, true, 6., true);
        crate::keys::testing::bind(
            &mut scene.app,
            Act::StrafeRight,
            crate::keys::Chord::key(KeyCode::KeyL),
        );
        latency_tests::key(&mut scene.app, KeyCode::KeyL, true);
        for _ in 0..90 {
            scene.step(diagonal);
        }
        let before = latency_tests::shown(&mut scene.app).0;
        for _ in 0..60 {
            scene.step(diagonal);
        }
        let after = latency_tests::shown(&mut scene.app).0;
        let expected = if diagonal {
            MovementMode::GroundedDiagonal(GroundedDiagonal {
                along: DiagonalAlong::Run,
                side: StrafeSide::Right,
            })
        } else {
            MovementMode::Strafe(Pace::Run)
        };
        assert!(scene.ordinary_modes.iter().all(|mode| *mode == expected));
        assert_ne!(scene.ordinary_modes, Vec::<MovementMode>::new());
        assert_eq!(
            scene.observations, 0,
            "lateral movement was submitted as native Forward"
        );
        assert!(!scene.app.world().resource::<Controls>().ground.active());
        assert_eq!(scene.refusals, 0);
        // Components keep their independent ordinary rates. No radial
        // normalisation or Forward-rate substitution is introduced here.
        assert!(((after.z - before.z).abs() - 3.).abs() < 0.02);
        assert!(((after.x - before.x).abs() - if diagonal { 6. } else { 0. }).abs() < 0.02);
        println!(
            "lateral diagonal={diagonal} displacement={:?} ordinary={}",
            after - before,
            scene.ordinary_modes.len()
        );
    }
}

#[test]
fn native_ground_an_unobserved_press_release_has_no_input_or_forced_stop_report() {
    let mut scene = Scene::new(0, true);
    let before = latency_tests::shown(&mut scene.app).0;
    let packets = scene.packets.len();
    latency_tests::key(&mut scene.app, KeyCode::ArrowUp, true);
    latency_tests::key(&mut scene.app, KeyCode::ArrowUp, false);
    for _ in 0..10 {
        assert_eq!(scene.step(false).shown, before);
    }
    assert_eq!(scene.observations, 0);
    assert_eq!(scene.ordinary_stops, 0);
    assert_eq!(scene.packets.len(), packets);
}

#[test]
fn native_ground_known_dry_headroom_refusal_reaches_the_ordinary_posture_controller() {
    let mut scene = Scene::new(0, true);
    let mut triangles = vec![
        [[-20., 0., -20.], [-20., 0., 20.], [20., 0., -20.]],
        [[20., 0., -20.], [-20., 0., 20.], [20., 0., 20.]],
    ];
    triangles.extend([
        [[-20., 6.3, -20.], [20., 6.3, -20.], [-20., 6.3, 20.]],
        [[20., 6.3, -20.], [20., 6.3, 20.], [-20., 6.3, 20.]],
    ]);
    let collision = CollisionWorld::new(triangles).unwrap().with_liquids(Dry);
    {
        let world = scene.app.world_mut();
        let mut players = world.query_filtered::<(&PlayerBody, &Transform), With<Player>>();
        let (body, transform) = players.single(world).unwrap();
        let feet = transform.translation - Vec3::Y * body.feet_offset;
        let online = world.resource::<online::OnlineState>();
        let stand = crate::posture::stand_height(InstalledClient::Titanium, online.world(), body);
        assert!(
            collision
                .clearance(feet, body.height, 0.)
                .is_some_and(|room| room >= 0.),
            "ordinary capsule fits; only the strict native room rule refuses"
        );
        assert!(
            headroom::refused(
                InstalledClient::Titanium,
                &collision,
                (body, stand),
                (feet, feet),
                (false, false)
            )
            .is_some(),
            "fixture must hit the existing strict room rule"
        );
    }
    scene.app.insert_resource(Collision(Some(collision)));
    let before = scene.owner.position();
    scene.step(true);
    let controls = scene.app.world().resource::<Controls>();
    assert!(
        controls.vertical.headroom_refused,
        "known-dry native eligibility must not bypass the merged headroom refusal; active={}",
        controls.ground.active()
    );
    assert_eq!(scene.owner.position(), before);
}

#[test]
fn native_ground_hands_a_blocked_candidate_back_before_drawing_it() {
    let mut scene = Scene::new(0, true);
    let triangles = vec![
        [[-20., 0., -20.], [-20., 0., 20.], [20., 0., -20.]],
        [[20., 0., -20.], [-20., 0., 20.], [20., 0., 20.]],
        [[10., 6.3, -20.], [20., 6.3, -20.], [10., 6.3, 20.]],
        [[20., 6.3, -20.], [20., 6.3, 20.], [10., 6.3, 20.]],
    ];
    let collision = CollisionWorld::new(triangles).unwrap().with_liquids(Dry);
    let (body, stand) = {
        let world = scene.app.world_mut();
        let body = *world
            .query_filtered::<&PlayerBody, With<Player>>()
            .single(world)
            .unwrap();
        let online = world.resource::<online::OnlineState>();
        (
            body,
            crate::posture::stand_height(InstalledClient::Titanium, online.world(), &body),
        )
    };
    let clear = |world: &CollisionWorld, feet| {
        headroom::refused(
            InstalledClient::Titanium,
            world,
            (&body, stand),
            (feet, feet),
            (false, false),
        )
        .is_none()
    };
    assert!(clear(&collision, Vec3::ZERO));
    assert!(!clear(&collision, Vec3::X * 12.));
    scene.app.insert_resource(Collision(Some(collision)));
    let mut handed_back = false;
    let mut moved = false;
    for _ in 0..180 {
        let row = scene.step(true);
        moved |= row.shown.x > 1.;
        let world = scene.app.world();
        assert!(
            clear(
                world.resource::<Collision>().0.as_ref().unwrap(),
                row.shown - Vec3::Y * body.feet_offset
            ),
            "a refused candidate must never become the current drawn frame"
        );
        if world.resource::<Controls>().vertical.headroom_refused {
            handed_back = true;
            break;
        }
    }
    assert!(moved, "the approach must exercise held native movement");
    assert!(
        handed_back,
        "ordinary headroom receives the held-input refusal"
    );
    assert_eq!(
        scene.refusals, 0,
        "unchanged movement guard still accepts every posted observation"
    );
}

#[test]
fn native_ground_static_riser_uses_the_same_titanium_body_reach_without_a_handback() {
    for delay in [0, 6] {
        let mut scene = Scene::with_speed(delay, true, 29.866_667);
        let mut triangles = Vec::new();
        for (a, b, y) in [(-100., 3., 0.), (3., 100., 2.25)] {
            triangles.extend([
                [[a, y, -10.], [a, y, 10.], [b, y, -10.]],
                [[b, y, -10.], [a, y, 10.], [b, y, 10.]],
            ]);
        }
        triangles.extend([
            [[3., 0., -10.], [3., 0., 10.], [3., 2.25, -10.]],
            [[3., 2.25, -10.], [3., 0., 10.], [3., 2.25, 10.]],
        ]);
        scene.app.insert_resource(Collision(Some(
            CollisionWorld::new(triangles).unwrap().with_liquids(Dry),
        )));
        let mut handovers = 0;
        let mut previous = latency_tests::shown(&mut scene.app).0;
        for _ in 0..90 {
            let row = scene.step(true);
            handovers += usize::from(!scene.app.world().resource::<Controls>().ground.active());
            assert!(row.shown.x - previous.x <= 29.866_667 / 60. + 0.000_01);
            previous = row.shown;
        }
        println!(
            "static-riser delay={delay} handover_frames={handovers} final={previous:?} climb={}",
            super::tests::fixture_climb()
        );
        assert_eq!(scene.refusals, 0);
        assert_eq!(handovers, 0);
        assert!(previous.x > 43.);
        assert!((previous.y - 5.25).abs() < 0.000_01);
    }
}

fn focus(scene: &mut Scene, focused: bool) {
    let world = scene.app.world_mut();
    let (entity, mut window) = world
        .query_filtered::<(Entity, &mut Window), With<bevy::window::PrimaryWindow>>()
        .single_mut(world)
        .unwrap();
    window.focused = focused;
    world.write_message(bevy::window::WindowFocused {
        window: entity,
        focused,
    });
}

impl Scene {
    fn new(delay: u32, known: bool) -> Self {
        Self::with_speed(delay, known, 6.)
    }

    fn with_speed(delay: u32, known: bool, speed: f32) -> Self {
        Self::with_rates(delay, known, speed, false)
    }

    fn with_rates(delay: u32, known: bool, speed: f32, lateral: bool) -> Self {
        Self::with_carrier_fixture(delay, known, speed, lateral, None)
    }

    #[allow(
        clippy::too_many_lines,
        reason = "one real input/receive/present fixture and unchanged session calibration"
    )]
    fn with_carrier_fixture(
        delay: u32,
        known: bool,
        speed: f32,
        lateral: bool,
        fixture: Option<CarrierFixture>,
    ) -> Self {
        let (mut app, commands, news) = latency_tests::timing_app();
        app.world_mut().resource_mut::<Controls>().granted.speed = Some(speed);
        let diagonal = if lateral {
            DiagonalRates {
                run: Some(3.),
                walk: None,
            }
        } else {
            DiagonalRates::default()
        };
        {
            let mut controls = app.world_mut().resource_mut::<Controls>();
            controls.granted.strafe_speed = lateral.then_some(3.);
            controls.granted.diagonal_rates = diagonal;
        }
        // Physical Forward deliberately differs from the fixture's camera-W.
        crate::keys::testing::bind(
            &mut app,
            Act::Forward,
            crate::keys::Chord::key(KeyCode::ArrowUp),
        );
        let plane = vec![
            [
                [-2000., 0., -2000.],
                [-2000., 0., 2000.],
                [2000., 0., -2000.],
            ],
            [[2000., 0., -2000.], [-2000., 0., 2000.], [2000., 0., 2000.]],
        ];
        let collision = CollisionWorld::new(plane).unwrap();
        let collision = if known {
            collision.with_liquids(Dry)
        } else {
            collision
        };
        let base = fixture
            .as_ref()
            .and_then(|fixture| fixture.clock)
            .unwrap_or_else(Instant::now);
        let start = base.checked_sub(Duration::from_secs(1)).unwrap();
        let carrier = fixture.is_some();
        if let Some(fixture) = fixture {
            let mut reports = eq_client_core::movement::Carriers::default();
            let spawned = eq_client_core::WorldEvent::Spawns(vec![fixture.ship]);
            let changes = reports.observe(&spawned, eq_client_core::GameDialect::Titanium, start);
            {
                let world = app.world_mut();
                world.resource_mut::<Controls>().test.suppress_ground = !fixture.native;
                world.resource_mut::<Controls>().vertical.airborne =
                    Some(AirborneController::default());
                {
                    let mut online = world.resource_mut::<online::OnlineState>();
                    crate::online::testing::place(&mut online, fixture.origin);
                    crate::online::testing::news(
                        &mut online,
                        [spawned, eq_client_core::WorldEvent::Carriers(changes)],
                    );
                }
                let mut player =
                    world.query_filtered::<(&mut Transform, &mut PlayerBody), With<Player>>();
                let (mut transform, mut body) = player.single_mut(world).unwrap();
                *transform = crate::zone::placement(fixture.origin);
                *body = fixture.body;
            }
            app.insert_resource(Collision(Some(fixture.collision)));
        } else {
            app.insert_resource(Collision(Some(collision)));
        }
        app.world_mut()
            .resource_mut::<Controls>()
            .sample
            .last_accepted = start;
        let origin = app
            .world()
            .resource::<online::OnlineState>()
            .world()
            .player()
            .unwrap()
            .position;
        let make_owner = || {
            let mut owner = MotionSession::new(11, 7, origin, start)
                .unwrap()
                .with_heading_snapshots(true)
                .with_gate(Some(UpdateGate::Flagged {
                    pack: |packet| packet.packet(),
                    rule: TITANIUM_FLAGS,
                }));
            if carrier {
                owner = owner.with_fall_speed(Some(
                    physics(InstalledClient::Titanium, None).terminal_speed,
                ));
            }
            owner
                .calibrate(
                    eq_client_core::MotionCalibration {
                        units_per_second: speed,
                        velocity_scale: if carrier { 0.05 } else { 1. },
                        animation: 12,
                        swim: None,
                        swim_backward_units_per_second: None,
                        diagonal,
                        strafe: lateral.then_some(eq_network_game::movement::StrafeCalibration {
                            units_per_second: 3.,
                            velocity_scale: 1.,
                            animation: 8,
                            walk_units_per_second: None,
                        }),
                        walk: None,
                        backward: None,
                    },
                    start,
                )
                .unwrap();
            owner
        };
        let climb = {
            let world = app.world_mut();
            let body = world
                .query_filtered::<&PlayerBody, With<Player>>()
                .single(world)
                .unwrap();
            walking(
                physics(InstalledClient::Titanium, None),
                InstalledClient::Titanium,
                body,
                1,
                (true, false),
            )
            .reach()
        };
        let mut owner = make_owner();
        let mut independent_owner = make_owner();
        owner.set_climb(climb);
        independent_owner.set_climb(climb);
        app.world_mut()
            .resource_mut::<Controls>()
            .vertical
            .climb_sent = Some((11, climb));
        let mut scene = Self {
            app,
            commands,
            news,
            owner,
            independent_owner,
            base,
            frame: 0,
            elapsed: Duration::ZERO,
            delay,
            replies: VecDeque::new(),
            packets: Vec::new(),
            submissions: Vec::new(),
            last_admission: Admission {
                created: start,
                position: origin,
            },
            origin,
            observations: 0,
            admissions: 0,
            refusals: 0,
            early_refuse: false,
            ordinary_stops: 0,
            ordinary_modes: Vec::new(),
            ordinary_supports: Vec::new(),
            speed_trace: None,
        };
        scene.step(false);
        scene
    }

    fn now(&self) -> Instant {
        self.base + self.elapsed
    }

    fn independent_admission(&self) -> Admission {
        Admission {
            created: self.independent_owner.sampled(),
            position: self.independent_owner.position(),
        }
    }

    fn send_witness(&self, stage: &'static str) -> SendWitness {
        SendWitness {
            accepted: self.independent_admission(),
            committed_before_call: self.owner.position(),
            stage,
        }
    }

    fn correct(&mut self, position: eq_client_core::WorldPosition) {
        self.owner.correct(position, self.now()).unwrap();
        self.independent_owner
            .correct(position, self.now())
            .unwrap();
    }

    fn attack_on(&mut self) {
        let world = self.app.world();
        let stamp = world
            .resource::<crate::outbox::Outbox>()
            .stamp(world.resource::<online::OnlineState>().world())
            .unwrap();
        self.app
            .world_mut()
            .resource_mut::<crate::chat::ChatState>()
            .attack_asked
            .push((stamp, crate::combat::AttackChoice::Set(true)));
        self.step(false);
    }

    fn reply(&mut self, created: Instant, refused: Option<String>) {
        if refused.is_none() {
            self.last_admission = Admission {
                created,
                position: self.owner.position(),
            };
        }
        self.replies.push_back(ResultNews {
            due: self.frame + self.delay + 1,
            created,
            position: self.owner.position(),
            refused,
        });
    }

    fn publish(&mut self, command: ClientCommand, now: Instant) {
        let before = self.speed_trace.as_ref().and_then(|_| match &command {
            ClientCommand::Step(Stamped { stamp, command }) => match command {
                StepCommand::Ground { request, .. } | StepCommand::Move(request) => Some((
                    *stamp,
                    request.mode,
                    self.owner.position(),
                    self.owner.sampled(),
                    matches!(command, StepCommand::Move(_))
                        .then_some(self.app.world().resource::<Controls>().sample.sent_span),
                )),
                _ => None,
            },
            _ => None,
        });
        let outcome = match command {
            ClientCommand::Step(Stamped {
                stamp,
                command: StepCommand::Ground { request, state },
            }) => Some(self.publish_ground(&stamp.on(request), state, now)),
            ClientCommand::Step(Stamped {
                stamp,
                command: StepCommand::Move(request),
            }) => {
                self.publish_move(&stamp.on(request), now);
                Some(SpeedOutcome::Accepted)
            }
            ClientCommand::Motion(Stamped {
                command: MotionCommand::ClimbReach { per_step },
                ..
            }) => {
                self.climb(per_step);
                None
            }
            _ => None,
        };
        if let Some((stamp, mode, from, sampled, ordinary_span)) = before {
            self.speed_trace.as_mut().unwrap().push(SpeedSample {
                stamp,
                mode,
                from,
                sampled,
                accepted: self.owner.position(),
                accepted_at: self.owner.sampled(),
                ordinary_span,
                outcome: outcome.expect("a measured Step has its SDK outcome"),
            });
        }
    }

    fn publish_ground(
        &mut self,
        request: &Stamped<MovementRequest>,
        state: eq_client_core::GroundState,
        now: Instant,
    ) -> SpeedOutcome {
        if self.early_refuse {
            self.news
                .send(eq_client_core::WorldUpdate::Game(
                    eq_client_core::WorldEvent::MotionAnswer(Admitted {
                        session_id: 11,
                        event: MotionAnswer::Refused {
                            created: request.stamp.created,
                            reason: "outside action admission".into(),
                        },
                    }),
                ))
                .unwrap();
            return SpeedOutcome::Refused;
        }
        self.observations += 1;
        let independent =
            self.independent_owner
                .try_send_ground_sample(request.as_ref(), state, now, |_| Ok(()));
        if matches!(independent, Ok(GroundSampleResult::WaitingForInterval)) {
            self.independent_owner
                .observe_ground_input(
                    request.stamp.session_id,
                    request.stamp.created,
                    state.forward(),
                    now,
                )
                .unwrap();
        }
        let witness = self.send_witness(
            "guard-validated prepared admission; actual commit follows successful send",
        );
        let packets = &mut self.packets;
        let submissions = &mut self.submissions;
        let result = self
            .owner
            .try_send_ground_sample(request.as_ref(), state, now, |packet| {
                submit(packets, submissions, now, witness, packet)
            });
        assert_eq!(result.is_ok(), independent.is_ok());
        assert_eq!(self.owner.position(), self.independent_owner.position());
        assert_eq!(self.owner.sampled(), self.independent_owner.sampled());
        if matches!(result, Ok(GroundSampleResult::WaitingForInterval)) {
            self.owner
                .observe_ground_input(
                    request.stamp.session_id,
                    request.stamp.created,
                    state.forward(),
                    now,
                )
                .unwrap();
            SpeedOutcome::Waiting
        } else if let Err(error) = result {
            self.refusals += 1;
            self.reply(request.stamp.created, Some(error.to_string()));
            SpeedOutcome::Refused
        } else {
            assert!(matches!(result, Ok(GroundSampleResult::Accepted)));
            self.admissions += 1;
            self.reply(request.stamp.created, None);
            SpeedOutcome::Accepted
        }
    }

    fn publish_move(&mut self, request: &Stamped<MovementRequest>, now: Instant) {
        self.ordinary_modes.push(request.command.mode);
        self.ordinary_supports.push(request.command.support);
        let carrier = match request.command.support {
            Some(Support::Spawn(sample)) => self
                .app
                .world()
                .resource::<online::OnlineState>()
                .world()
                .carriers()
                .pose(sample, request.stamp.created)
                .map(|pose| (sample, pose)),
            _ => None,
        };
        self.owner.allow_carrier(carrier);
        self.independent_owner.allow_carrier(carrier);
        let heading = request.command.position.heading;
        let rejected = |error| panic!("SDK rejected move at heading {heading:?}: {error}");
        self.independent_owner
            .send_move_sample(request.as_ref(), now, |_| Ok(()))
            .unwrap_or_else(rejected);
        let witness = self.send_witness(
            "guard-validated prepared admission; actual commit follows successful send",
        );
        self.ordinary_stops += usize::from(request.command.position == self.owner.position());
        let packets = &mut self.packets;
        let submissions = &mut self.submissions;
        self.owner
            .send_move_sample(request.as_ref(), now, |packet| {
                submit(packets, submissions, now, witness, packet)
            })
            .unwrap_or_else(rejected);
        assert_eq!(self.owner.position(), self.independent_owner.position());
        assert_eq!(self.owner.sampled(), self.independent_owner.sampled());
        self.reply(request.stamp.created, None);
    }

    fn climb(&mut self, per_step: f32) {
        self.owner.set_climb(per_step);
        self.independent_owner.set_climb(per_step);
    }

    fn step(&mut self, held: bool) -> Row {
        self.step_for(held, Duration::from_nanos(16_666_667))
    }

    fn step_for(&mut self, held: bool, seconds: Duration) -> Row {
        self.frame += 1;
        self.elapsed += seconds;
        let now = self.now();
        while self
            .replies
            .front()
            .is_some_and(|reply| reply.due <= self.frame)
        {
            let reply = self.replies.pop_front().unwrap();
            self.news
                .send(eq_client_core::WorldUpdate::Game(
                    eq_client_core::WorldEvent::MotionAnswer(Admitted {
                        session_id: 11,
                        event: MotionAnswer::Sent {
                            created: reply.created,
                            position: reply.position,
                            refused: reply.refused,
                        },
                    }),
                ))
                .unwrap();
        }
        let was_held = self
            .app
            .world()
            .resource::<ButtonInput<KeyCode>>()
            .pressed(KeyCode::ArrowUp);
        if held != was_held {
            latency_tests::key(&mut self.app, KeyCode::ArrowUp, held);
        }
        self.app.world_mut().resource_mut::<Controls>().test.now = Some(now);
        self.app
            .world_mut()
            .resource_mut::<crate::outbox::Outbox>()
            .set_test_time(now);
        self.app
            .world_mut()
            .resource_mut::<Time>()
            .advance_by(seconds);
        self.app.update();
        let accepted_before_commands = self.owner.position();
        let trace_phase = std::env::var_os("EQ_LAND_PHASE_TRACE").is_some()
            && (self.frame <= 4
                || (60..=64).contains(&self.frame)
                || (118..=124).contains(&self.frame)
                || (658..=664).contains(&self.frame));
        if trace_phase {
            self.phase("before_commands");
        }
        while let Ok(command) = self.commands.try_recv() {
            if trace_phase {
                println!("PHASE327-COMMAND frame={} {command:?}", self.frame);
            }
            self.publish(command, now);
        }
        if trace_phase {
            self.phase("before_tick");
        }
        self.independent_owner.tick_sample(now, |_| Ok(())).unwrap();
        let accepted = self.independent_admission();
        assert_eq!(self.owner.position(), accepted.position);
        let witness = self.send_witness("timer release of already committed motion");
        let packets = &mut self.packets;
        let submissions = &mut self.submissions;
        self.owner
            .tick_sample(now, |packet| {
                submit(packets, submissions, now, witness, packet)
            })
            .unwrap();
        if trace_phase {
            self.phase("after_tick");
        }
        let (shown, focus) = latency_tests::shown(&mut self.app);
        let current = self.app.world().resource::<Controls>().ground.current;
        let world = self.app.world_mut();
        let camera = world
            .query_filtered::<&Transform, With<OrbitCamera>>()
            .single(world)
            .unwrap()
            .translation;
        let row = Row {
            shown,
            predicted: current.map_or(shown, |frame| frame.drawn.translation),
            focus,
            camera,
            owned: current.map_or(Vec3::ZERO, |frame| frame.motion.velocity()),
            forward: current.is_some_and(|frame| frame.state.forward()),
            accepted_before_commands,
            accepted: self.owner.position(),
            ordinary_bridge: self
                .app
                .world()
                .resource::<Controls>()
                .ground
                .ordinary_for_test(),
        };
        if std::env::var_os("EQ_LAND_TRACE").is_some() {
            println!("land-frame frame={} held={held} {row:?}", self.frame);
        }
        row
    }

    fn phase(&self, stage: &str) {
        println!(
            "PHASE327-SESSION {} {:?}",
            serde_json::json!({
                "frame": self.frame, "stage": stage, "origin": self.origin,
                "native": !self.app.world().resource::<Controls>().test.suppress_ground,
                "delay": self.delay, "packet_count": self.submissions.len(),
                "accepted_created_ns": self.last_admission.created.saturating_duration_since(self.base).as_nanos(),
                "base": format!("{:?}", self.base),
            }),
            self.owner
        );
    }

    fn forget_contact(&mut self) {
        self.app.insert_resource(Collision(Some(
            CollisionWorld::new([
                [
                    [-2000., 0., -2000.],
                    [-2000., 0., 2000.],
                    [2000., 0., -2000.],
                ],
                [[2000., 0., -2000.], [-2000., 0., 2000.], [2000., 0., 2000.]],
            ])
            .unwrap(),
        )));
    }
}

// These observations do not grant movement. Scene still submits through both
// session owners, their unchanged guards and the actual packet encoder.
#[derive(Debug)]
struct SpeedSample {
    stamp: eq_client_core::stamp::Stamp,
    mode: MovementMode,
    from: eq_client_core::WorldPosition,
    sampled: Instant,
    accepted: eq_client_core::WorldPosition,
    accepted_at: Instant,
    ordinary_span: Option<f32>,
    outcome: SpeedOutcome,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SpeedOutcome {
    Accepted,
    Waiting,
    Refused,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SpeedOrigin {
    AuthoredMove,
    PhysicalForward,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SpeedOwner {
    Ordinary,
    CompletedFrame,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct SpeedInput {
    at: Duration,
    origin: SpeedOrigin,
    mode: MovementMode,
    rate: f32,
    walking: bool,
    straddling: bool,
    owner: SpeedOwner,
}

#[derive(Default, Resource)]
struct SpeedInputs(Vec<SpeedInput>);

fn observe_script_speed(
    keys: crate::keys::Keys,
    controls: Res<Controls>,
    navigation: Res<crate::navigation::NavigationKeys>,
    time: Res<Time<Real>>,
    mut observed: ResMut<SpeedInputs>,
) {
    let keyboard = crate::keys::movement::chorded_keyboard(
        &keys.map,
        &navigation.sample(&keys.input),
        &|key| keys.presses.in_chord(key),
    );
    // Both fixtures keep a fixed heading and have no mouse look. Re-read the
    // production selector after ready/settle, without changing any controller.
    let intent = controls.intent(
        &keyboard,
        crate::keys::movement::commands(keys.scripted()),
        keys.has_keyboard(),
        (0., 0.),
        None,
    );
    if intent.direction != Vec3::ZERO {
        let row = SpeedInput {
            at: time.elapsed(),
            origin: if keys.scripted().is_empty() {
                SpeedOrigin::PhysicalForward
            } else {
                SpeedOrigin::AuthoredMove
            },
            mode: intent.mode,
            rate: intent.speed,
            walking: controls.choices.walking,
            straddling: controls.granted.straddle.is_some(),
            owner: if controls.ground.active() {
                SpeedOwner::CompletedFrame
            } else {
                SpeedOwner::Ordinary
            },
        };
        if observed.0.last().is_none_or(|previous| {
            (previous.rate - row.rate).abs() > 0.000_1
                || previous.straddling != row.straddling
                || previous.owner != row.owner
        }) {
            println!("script-speed input boundary {row:?}");
        }
        observed.0.push(row);
    }
}

fn script_speed_scene() -> Scene {
    let mut scene = Scene::with_speed(0, true, 29.866_667);
    // The first real-clock update seeds its origin without advancing elapsed.
    // Match the Scene clock already advanced by its constructor's first frame.
    let mut clock = Time::<Real>::new(scene.base);
    clock.update_with_instant(scene.base);
    clock.update_with_instant(scene.now());
    assert_eq!(clock.elapsed(), scene.elapsed);
    assert_eq!(
        scene
            .app
            .world()
            .resource::<online::OnlineState>()
            .world()
            .session_id(),
        Some(11)
    );
    crate::keys::testing::bind(
        &mut scene.app,
        Act::Walk,
        crate::keys::Chord::key(KeyCode::F8),
    );
    scene
        .app
        .init_resource::<crate::windows::Moves>()
        .insert_resource(clock)
        .init_resource::<SpeedInputs>()
        .add_message::<AppExit>()
        .add_message::<bevy::window::WindowFocused>()
        .add_systems(
            PreUpdate,
            crate::script::drive.after(crate::keys::presses::capture),
        )
        .add_systems(
            Update,
            observe_script_speed
                .after(input)
                .in_set(crate::systems::Stage::Input),
        );
    let world = scene.app.world_mut();
    let window = world
        .query_filtered::<Entity, With<bevy::window::PrimaryWindow>>()
        .single(world)
        .unwrap();
    assert!(world.get::<Window>(window).unwrap().focused);
    scene.speed_trace = Some(Vec::new());
    scene
}

const SPEED_FRAME: Duration = Duration::from_millis(20);
const SPEED_BEFORE: (f32, f32) = (29.866_667, 12.800_001);
const SPEED_AFTER: (f32, f32) = (46.293_335, 29.226_667);

fn script_speed_frame(scene: &mut Scene, held: bool) -> Row {
    {
        let mut clock = scene.app.world_mut().resource_mut::<Time<Real>>();
        let next = clock.startup() + scene.elapsed + SPEED_FRAME;
        clock.update_with_instant(next);
    }
    let row = scene.step_for(held, SPEED_FRAME);
    assert_eq!(
        scene.app.world().resource::<Time<Real>>().elapsed(),
        scene.elapsed,
        "driver and accepted-movement samples use the same elapsed boundary"
    );
    row
}

fn script_speed_grant(scene: &mut Scene, (run, walk): (f32, f32)) {
    let at = scene.now() + SPEED_FRAME;
    let calibration = eq_client_core::MotionCalibration {
        units_per_second: run,
        velocity_scale: 1.,
        animation: 12,
        walk: Some(eq_network_game::movement::WalkCalibration {
            units_per_second: walk,
            velocity_scale: 1.,
            animation: 12,
        }),
        strafe: None,
        backward: None,
        diagonal: DiagonalRates::default(),
        swim: None,
        swim_backward_units_per_second: None,
    };
    scene.owner.calibrate(calibration, at).unwrap();
    scene.independent_owner.calibrate(calibration, at).unwrap();
    scene
        .news
        .send(eq_client_core::WorldUpdate::Game(
            eq_client_core::WorldEvent::MotionAnswer(Admitted {
                session_id: 11,
                event: MotionAnswer::State {
                    units_per_second: Some(run),
                    walk_units_per_second: Some(walk),
                    backward_units_per_second: None,
                    strafe_units_per_second: None,
                    strafe_walk_units_per_second: None,
                    swim_backward_units_per_second: None,
                    swim: None,
                    diagonal: DiagonalRates::default(),
                    falls: true,
                    jump_factor: 1.,
                },
            }),
        ))
        .unwrap();
}

fn settle_script_speed(scene: &mut Scene, rates: (f32, f32)) {
    script_speed_grant(scene, rates);
    for _ in 0..110 {
        script_speed_frame(scene, false);
    }
    let controls = scene.app.world().resource::<Controls>();
    assert!(controls.granted.straddle.is_none());
    assert!((controls.granted.speed.unwrap() - rates.0).abs() < 0.000_1);
    assert!((controls.granted.walk_speed.unwrap() - rates.1).abs() < 0.000_1);
}

fn speed_distance(from: eq_client_core::WorldPosition, to: eq_client_core::WorldPosition) -> f32 {
    (to.x - from.x).hypot(to.y - from.y)
}

fn speed_leg_result(scene: &Scene, origin: SpeedOrigin, walking: bool, last: Row) -> f32 {
    let rows = &scene.app.world().resource::<SpeedInputs>().0;
    assert_ne!(rows.as_slice(), &[] as &[SpeedInput]);
    let expected = if walking {
        MovementMode::Walk
    } else {
        MovementMode::Forward
    };
    for row in rows {
        assert_eq!(
            (row.origin, row.walking, row.mode),
            (origin, walking, expected)
        );
        assert!(row.rate.is_finite() && row.rate > 0.);
        if walking {
            assert_eq!(
                row.owner,
                SpeedOwner::Ordinary,
                "explicit Walk retains its ordinary owner"
            );
        }
    }
    let mut travelled = 0.;
    let mut accepted_span = Duration::ZERO;
    let mut ordinary_span = 0.;
    let mut ground_samples = 0;
    for sample in scene.speed_trace.as_ref().unwrap() {
        let distance = speed_distance(sample.from, sample.accepted);
        if distance > 0.000_1 {
            assert_eq!(sample.mode, expected);
            assert_eq!(sample.accepted_at, sample.stamp.created);
            travelled += distance;
            accepted_span += sample.accepted_at.saturating_duration_since(sample.sampled);
            if let Some(span) = sample.ordinary_span {
                assert!(span.is_finite() && span > 0. && span <= 0.250_01);
                ordinary_span += span;
            } else {
                ground_samples += 1;
            }
        }
    }
    println!(
        "script-speed origin={origin:?} walk={walking} first={:?} last={:?} active_frames={} active_span={:?} travel={travelled} accepted_span={accepted_span:?} ordinary_sent_span={ordinary_span} ground_samples={ground_samples} accepted={:?} shown={:?}",
        rows.first(),
        rows.last(),
        rows.len(),
        SPEED_FRAME * u32::try_from(rows.len()).unwrap(),
        last.accepted,
        last.shown,
    );
    if !walking {
        assert!(
            rows.iter()
                .any(|row| row.owner == SpeedOwner::CompletedFrame),
            "Forward must exercise the completed-frame owner, whoever holds it"
        );
        assert!(ground_samples > 0);
    }
    assert!(travelled > 1.);
    assert_eq!(scene.refusals, 0);
    travelled
}

fn script_speed_held(scene: &Scene) -> bool {
    scene
        .app
        .world()
        .get_resource::<crate::script::Script>()
        .is_some_and(|script| script.acts().contains(&Act::Forward))
}

fn script_speed_driver_diagnostic(scene: &mut Scene) {
    let world = scene.app.world_mut();
    let window = world
        .query_filtered::<(Entity, &Window), With<bevy::window::PrimaryWindow>>()
        .single(world)
        .ok()
        .map(|(entity, window)| (entity, window.focused));
    let online = world.resource::<online::OnlineState>();
    let script = world.get_resource::<crate::script::Script>();
    let status = script
        .map(crate::script::Script::status)
        .or_else(|| world.get_resource::<crate::script::RunStatus>());
    println!(
        "script-speed driver window={window:?} enabled={} connected={} in_world={} \
         session={:?} player={} scene_elapsed={:?} driver_elapsed={:?} acts={:?}",
        online.enabled,
        online.world().connected(),
        online.world().in_world(),
        online.world().session_id(),
        online.world().player().is_some(),
        scene.elapsed,
        world.resource::<Time<Real>>().elapsed(),
        script.map(crate::script::Script::acts),
    );
    if let Some(status) = status {
        println!(
            "script-speed status phase={:?} progress={:?} elapsed={:?} line={:?}",
            status.phase(),
            status.progress(),
            status.elapsed(),
            status.line(),
        );
        for event in status.events().iter().rev().take(3) {
            let message: String = event.message.chars().take(160).collect();
            println!("script-speed recent line={:?}: {message}", event.line);
        }
    }
}

fn paired_script_speed_leg(pair: &mut [Scene; 2], walking: bool, crossing: bool) -> [f32; 2] {
    let steps =
        crate::script::parse::parse("move(\"forward\", 1500)", std::path::Path::new(".")).unwrap();
    assert!(
        matches!(steps.as_slice(), [crate::script::Step::Move(crate::script::parse::MoveCommand::Forward, duration)] if *duration == Duration::from_millis(1500))
    );
    pair[0]
        .app
        .insert_resource(crate::script::Script::new(steps));
    for scene in &mut *pair {
        scene.speed_trace.as_mut().unwrap().clear();
        scene
            .app
            .world_mut()
            .resource_mut::<SpeedInputs>()
            .0
            .clear();
    }
    let mut active = false;
    let mut last = None;
    for frame in 0..120 {
        if crossing && frame == 30 {
            if !script_speed_held(&pair[0]) {
                script_speed_driver_diagnostic(&mut pair[0]);
            }
            assert!(script_speed_held(&pair[0]));
            for scene in &mut *pair {
                script_speed_grant(scene, SPEED_AFTER);
            }
        }
        let authored = script_speed_frame(&mut pair[0], false);
        let held = script_speed_held(&pair[0]);
        active |= held;
        last = Some([authored, script_speed_frame(&mut pair[1], held)]);
    }
    if !active {
        script_speed_driver_diagnostic(&mut pair[0]);
    }
    assert!(active, "the parsed Move must actually execute");
    assert_eq!(
        pair[0]
            .app
            .world()
            .get_resource::<crate::script::Script>()
            .map_or(&[] as &[Act], crate::script::Script::acts),
        &[] as &[Act],
    );
    // Normal completion retires the executor and keeps its real final status.
    assert!(
        pair[0]
            .app
            .world()
            .get_resource::<crate::script::Script>()
            .is_none()
    );
    assert_eq!(
        pair[0]
            .app
            .world()
            .resource::<crate::script::RunStatus>()
            .phase(),
        crate::script::Phase::Completed,
    );
    assert_eq!(
        pair[0].app.world().resource::<SpeedInputs>().0.len(),
        pair[1].app.world().resource::<SpeedInputs>().0.len()
    );
    let [authored, physical] = last.unwrap();
    let travelled = [
        speed_leg_result(&pair[0], SpeedOrigin::AuthoredMove, walking, authored),
        speed_leg_result(&pair[1], SpeedOrigin::PhysicalForward, walking, physical),
    ];
    assert_eq!(
        travelled[0].to_bits(),
        travelled[1].to_bits(),
        "a script's move goes exactly as far as the held key: {travelled:?}"
    );
    travelled
}

#[test]
fn parsed_forward_and_held_forward_select_live_run_and_walk_grants() {
    let mut boosted = Vec::new();
    for walking in [false, true] {
        let mut pair = [script_speed_scene(), script_speed_scene()];
        for scene in &mut pair {
            settle_script_speed(scene, SPEED_BEFORE);
            if walking {
                latency_tests::key(&mut scene.app, KeyCode::F8, true);
                script_speed_frame(scene, false);
                latency_tests::key(&mut scene.app, KeyCode::F8, false);
                script_speed_frame(scene, false);
            }
            assert_eq!(
                scene.app.world().resource::<Controls>().choices.walking,
                walking
            );
        }
        let before = paired_script_speed_leg(&mut pair, walking, false);
        let before_frames = pair[0].app.world().resource::<SpeedInputs>().0.len();
        for scene in &pair {
            let expected = if walking {
                SPEED_BEFORE.1
            } else {
                SPEED_BEFORE.0
            };
            assert!(
                scene
                    .app
                    .world()
                    .resource::<SpeedInputs>()
                    .0
                    .iter()
                    .all(|row| !row.straddling && (row.rate - expected).abs() < 0.000_1)
            );
        }
        for scene in &mut pair {
            settle_script_speed(scene, SPEED_AFTER);
        }
        let after = paired_script_speed_leg(&mut pair, walking, false);
        assert_eq!(
            before_frames,
            pair[0].app.world().resource::<SpeedInputs>().0.len()
        );
        for (index, scene) in pair.iter().enumerate() {
            let expected = if walking {
                SPEED_AFTER.1
            } else {
                SPEED_AFTER.0
            };
            for row in &scene.app.world().resource::<SpeedInputs>().0 {
                assert!(!row.straddling && (row.rate - expected).abs() < 0.000_1);
            }
            // Same observed input frames, not an assumed 1.5 s travel budget.
            assert!(
                after[index] > before[index] * 1.35,
                "accepted travel must respond to the higher grant: {before:?} -> {after:?}"
            );
        }
        boosted.push(after);
    }
    for index in 0..2 {
        assert!(
            boosted[1][index] < boosted[0][index] * 0.8,
            "explicit Walk must remain distinct from Run: {boosted:?}"
        );
    }
}

#[test]
fn parsed_forward_grant_crossing_settles_in_the_running_leg() {
    let mut pair = [script_speed_scene(), script_speed_scene()];
    for scene in &mut pair {
        settle_script_speed(scene, SPEED_BEFORE);
    }
    let grant_at = pair[0].elapsed + SPEED_FRAME * 31;
    paired_script_speed_leg(&mut pair, false, true);
    for scene in &pair {
        let rows = &scene.app.world().resource::<SpeedInputs>().0;
        assert!((rows.first().unwrap().rate - SPEED_BEFORE.0).abs() < 0.000_1);
        let last = rows.last().unwrap();
        assert!(!last.straddling && (last.rate - SPEED_AFTER.0).abs() < 0.000_1);
        let mut settled = rows
            .iter()
            .filter(|row| row.at >= grant_at + Duration::from_millis(300))
            .peekable();
        assert!(
            settled.peek().is_some(),
            "the leg must still be active after the crossing window"
        );
        for row in settled {
            assert!(!row.straddling && (row.rate - SPEED_AFTER.0).abs() < 0.000_1);
        }
    }
}

#[test]
fn native_ground_a_grant_hands_ordinary_motion_only_the_unspent_accepted_interval() {
    let mut scene = script_speed_scene();
    settle_script_speed(&mut scene, SPEED_BEFORE);
    for _ in 0..30 {
        script_speed_frame(&mut scene, true);
    }
    assert!(scene.app.world().resource::<Controls>().ground.active());
    let accepted = scene.owner.position();
    let sampled = scene.owner.sampled();
    let first = scene.speed_trace.as_ref().unwrap().len();
    script_speed_grant(&mut scene, SPEED_AFTER);
    script_speed_frame(&mut scene, true);
    let controls = scene.app.world().resource::<Controls>();
    assert!(!controls.ground.active());
    assert!(controls.granted.straddle.is_some());
    assert_eq!(controls.granted.speed, Some(SPEED_BEFORE.0));
    assert!(!controls.choices.walking);
    let mut ordinary = None;
    for frame in 0..5 {
        if frame != 0 {
            script_speed_frame(&mut scene, true);
        }
        let speed_samples = scene.speed_trace.as_ref().unwrap();
        for (index, sample) in speed_samples.iter().enumerate().skip(first) {
            if sample.ordinary_span.is_some() {
                ordinary = Some(index);
                break;
            }
            // Posting a completed frame is not a new local acceptance.
            println!("ordinary-handoff pre-Move {sample:?}");
            assert_eq!(sample.outcome, SpeedOutcome::Waiting, "{sample:?}");
            assert_eq!(sample.accepted_at, sample.sampled);
            assert_eq!(sample.accepted, sample.from);
        }
        if ordinary.is_some() {
            break;
        }
        assert_eq!(scene.owner.position(), accepted);
        assert_eq!(scene.owner.sampled(), sampled);
    }
    let handoff = &scene.speed_trace.as_ref().unwrap()
        [ordinary.expect("the first ordinary Move must be produced within 100 ms")];
    let controls = scene.app.world().resource::<Controls>();
    assert!(!controls.ground.active());
    assert!(controls.granted.straddle.is_some());
    assert_eq!(controls.granted.speed, Some(SPEED_BEFORE.0));
    assert!(!controls.choices.walking);
    assert_eq!(handoff.outcome, SpeedOutcome::Accepted);
    let interval = handoff.stamp.created.duration_since(sampled).as_secs_f32();
    assert!(interval > 0.0 && interval < 0.25);
    assert_eq!(handoff.from, accepted);
    assert_eq!(handoff.sampled, sampled);
    assert_eq!(handoff.accepted_at, handoff.stamp.created);
    assert_eq!(handoff.mode, MovementMode::Forward);
    // The ordinary path goes on from the place shown, so the sample holds what
    // the frames before it showed and its own steps, and none of it twice.
    let gone = speed_distance(accepted, handoff.accepted);
    assert!(gone <= SPEED_BEFORE.0 * interval + 0.01);
    assert!(gone >= SPEED_BEFORE.0 * (interval - 1. / 60.), "{gone}");
    for _ in 0..20 {
        script_speed_frame(&mut scene, true);
    }
    let controls = scene.app.world().resource::<Controls>();
    assert!(controls.granted.straddle.is_none());
    assert_eq!(controls.granted.speed, Some(SPEED_AFTER.0));
    assert!(!controls.choices.walking);
    for _ in 0..30 {
        script_speed_frame(&mut scene, false);
    }
    assert_eq!(scene.refusals, 0);
}

/// A held key ends with the window. What the player set going does not.
#[test]
fn losing_the_window_ends_a_held_walk_but_not_autorun() {
    let apart = |a: eq_client_core::WorldPosition, b: eq_client_core::WorldPosition| {
        (a.x - b.x).hypot(a.y - b.y)
    };
    for autorun in [false, true] {
        let mut scene = Scene::new(0, true);
        for _ in 0..60 {
            scene.step(true);
        }
        assert!(apart(scene.origin, scene.owner.position()) > 1.);
        if autorun {
            scene
                .app
                .world_mut()
                .resource_mut::<Controls>()
                .choices
                .autorun = true;
        }
        crate::keys::testing::lose_window(&mut scene.app);
        // The last steps before the stop reaches the server.
        for _ in 0..30 {
            scene.step(false);
        }
        let from = scene.owner.position();
        for _ in 0..60 {
            scene.step(false);
        }
        let moved = apart(from, scene.owner.position());
        assert_eq!(moved > 1., autorun, "moved {moved}");
        assert!(autorun || moved < 0.001, "moved {moved}");
    }
}

#[test]
fn native_ground_sit_drops_autorun_and_owned_release_velocity_before_the_answer() {
    for delay in [0, 2, 6] {
        let mut scene = Scene::new(delay, true);
        scene
            .app
            .world_mut()
            .resource_mut::<Controls>()
            .choices
            .autorun = true;
        let mut running = scene.step(false);
        for _ in 0..20 {
            running = scene.step(false);
        }
        assert!(running.forward && running.owned.length() > 0.);
        scene
            .app
            .world_mut()
            .resource_scope(|world, mut online: Mut<online::OnlineState>| {
                crate::chat::submit_game_command(
                    "/sit",
                    &mut online,
                    world.resource::<crate::outbox::Outbox>(),
                    &eq_client_core::qol::Settings::default(),
                )
                .unwrap();
            });
        // No posture answer is injected here. Motion receipts from earlier
        // frames cannot re-arm the latch or its owned horizontal momentum.
        for _ in 0..12 {
            let row = scene.step(false);
            assert!(!scene.app.world().resource::<Controls>().choices.autorun);
            assert!(!row.forward);
            assert_eq!(row.owned, Vec3::ZERO);
        }
    }
}

#[test]
fn native_ground_release_uses_the_release_frame_and_receipts_never_replay_distance() {
    for delay in [0, 2, 6] {
        for held in [1_u16, 2, 5, 7, 13] {
            let mut scene = Scene::new(delay, true);
            let before = latency_tests::shown(&mut scene.app).0;
            let mut prior = scene.step(true);
            assert!(prior.shown.distance(before) > 0.001, "cold first frame");
            for _ in 1..held {
                prior = scene.step(true);
            }
            let release_pose = prior.shown;
            let mut prior_step = f32::INFINITY;
            for _ in 0..40 {
                let row = scene.step(false);
                assert!(!row.forward, "release did not remove actual input");
                assert!(row.owned.length() <= prior.owned.length() + 0.000_001);
                let step = row.shown.distance(prior.shown);
                assert!(
                    step <= prior_step + 0.000_01,
                    "release/receipt accelerated the display: {row:?}"
                );
                assert_eq!(row.shown, row.focus);
                assert_eq!(row.shown, row.predicted);
                assert!(
                    ((row.camera - prior.camera) - (row.shown - prior.shown)).length() < 0.000_01,
                    "camera introduced a separate release step"
                );
                prior_step = step;
                prior = row;
            }
            assert_eq!(prior.owned, Vec3::ZERO);
            let stopped = prior.shown;
            for _ in 0..30 {
                assert_eq!(scene.step(false).shown, stopped);
            }
            assert!(stopped.distance(before) <= 6. * (f32::from(held) / 60.) + 0.001);
            assert_eq!(scene.refusals, 0);
            let accepted = Vec3::from_array(eq_client_core::render_position(prior.accepted));
            assert!(
                stopped.distance(accepted) < 0.001,
                "final stop never admitted"
            );
            println!(
                "delay={delay} held={held} release={release_pose:?} stop={stopped:?} coast={} observations={} admitted={}",
                stopped.distance(release_pose),
                scene.observations,
                scene.admissions
            );
        }
    }
}

#[test]
fn native_ground_repress_retains_only_owned_velocity_and_new_actual_input() {
    for delay in [0, 6] {
        for gap in [1, 3, 12, 60] {
            let mut scene = Scene::new(delay, true);
            let before = latency_tests::shown(&mut scene.app).0;
            let initial = if gap == 60 { 1_u16 } else { 2 };
            for _ in 0..initial {
                scene.step(true);
            }
            for _ in 0..gap {
                scene.step(false);
            }
            if gap == 60 {
                let controls = scene.app.world().resource::<Controls>();
                println!(
                    "long-rest delay={delay} unfiltered_timeout={}",
                    controls.ground.old_timeout(scene.now())
                );
                assert!(
                    !controls.ground.timed_out(scene.now()),
                    "an admitted rest became a new unresolved prefix"
                );
            }
            for _ in 0..11 {
                scene.step(true);
                assert!(
                    scene
                        .app
                        .world()
                        .resource::<Controls>()
                        .ground
                        .current
                        .is_some(),
                    "re-press left the native controller"
                );
            }
            let mut last = scene.step(false);
            for _ in 0..50 {
                last = scene.step(false);
            }
            assert!(last.shown.distance(before) <= 6. * ((f32::from(initial) + 11.) / 60.) + 0.001);
            assert_eq!(last.owned, Vec3::ZERO);
            assert_eq!(scene.step(false).shown, last.shown);
            assert_eq!(scene.refusals, 0);
        }
    }
}

#[test]
fn native_ground_a_subframe_tap_never_invents_held_duration() {
    let mut scene = Scene::new(0, true);
    let before = latency_tests::shown(&mut scene.app).0;
    latency_tests::key(&mut scene.app, KeyCode::ArrowUp, true);
    latency_tests::key(&mut scene.app, KeyCode::ArrowUp, false);
    let row = scene.step(false);
    assert_eq!(row.shown, before);
    assert_eq!(row.owned, Vec3::ZERO);
    assert!(!row.forward);
    assert_eq!(scene.observations, 0);
}

#[test]
fn native_ground_unavailable_outbox_never_draws_an_unpermitted_first_step() {
    let mut scene = Scene::new(0, true);
    let before = latency_tests::shown(&mut scene.app).0;
    scene.app.insert_resource(crate::outbox::Outbox::new(None));
    let row = scene.step(true);
    assert_eq!(row.shown, before);
    assert!(
        scene
            .app
            .world()
            .resource::<Controls>()
            .ground
            .current
            .is_none()
    );
    assert_eq!(scene.observations, 0);
}

#[test]
fn native_ground_other_protocol_generations_keep_the_existing_request_path() {
    let mut scene = Scene::new(0, true);
    {
        let world = scene.app.world_mut();
        online::testing::generation(
            &mut world.resource_mut::<online::OnlineState>(),
            eq_client_core::GameDialect::EqMac,
        );
        world.resource_mut::<Controls>().ground.retire();
    }
    scene.step(true);
    assert!(
        scene
            .app
            .world()
            .resource::<Controls>()
            .ground
            .current
            .is_none()
    );
    assert_eq!(scene.observations, 0);
}

#[test]
fn native_ground_paused_translation_keeps_the_independent_mouse_heading_preview() {
    let mut scene = Scene::new(6, true);
    for _ in 0..8 {
        scene.step(true);
    }
    let before = latency_tests::shown(&mut scene.app).0;
    scene
        .app
        .world_mut()
        .resource_mut::<crate::options::OptionsState>()
        .options
        .qol
        .run_speed_multiplier = eq_client_core::movement::RunSpeedMultiplier::MAX;
    {
        let mut controls = scene.app.world_mut().resource_mut::<Controls>();
        controls.turn.mouse_heading = Some(37.125);
    }
    let row = scene.step(true);
    assert_eq!(
        row.shown, before,
        "another run speed advanced native translation"
    );
    assert!(
        scene
            .app
            .world()
            .resource::<Controls>()
            .ground
            .current
            .is_some()
    );
    let world = scene.app.world_mut();
    let drawn = world
        .query_filtered::<&Transform, With<Player>>()
        .single(world)
        .unwrap();
    let expected = Quat::from_rotation_y(eq_client_core::render_heading(37.125));
    assert!(drawn.rotation.angle_between(expected) < 0.000_01);
    let camera = world.query::<&OrbitCamera>().single(world).unwrap();
    assert!(
        (camera.yaw - crate::camera::behind(eq_client_core::render_heading(37.125))).abs()
            < 0.000_01
    );
}

#[test]
fn native_ground_ten_seconds_keeps_held_travel_and_ordinary_report_cadence() {
    let mut scene = Scene::new(0, true);
    let before = latency_tests::shown(&mut scene.app).0;
    let mut last = scene.step(true);
    for _ in 1..600 {
        last = scene.step(true);
    }
    let distance = last.shown.distance(before);
    assert!(
        (distance - 60.).abs() / 60. < 0.04,
        "ten-second native acceleration: {distance}"
    );
    for pair in scene.packets.windows(2) {
        assert!(pair[1].0.duration_since(pair[0].0) > TITANIUM_FLAGS.spacing);
    }
    assert!(
        scene.packets.len() <= 35,
        "per-frame observations increased wire cadence"
    );
    assert!(scene.observations > scene.admissions && scene.admissions > scene.packets.len());
    assert_eq!(scene.refusals, 0);
    println!(
        "10s held distance={distance} packets={} observations={} admissions={}",
        scene.packets.len(),
        scene.observations,
        scene.admissions
    );
}

#[test]
fn unknown_geometry_negative_control_retains_the_old_projected_tap_tail() {
    let mut scene = Scene::new(0, false);
    let before = latency_tests::shown(&mut scene.app).0;
    let release = scene.step(true).shown;
    let mut stop = release;
    for _ in 0..60 {
        stop = scene.step(false).shown;
    }
    assert!(
        scene
            .app
            .world()
            .resource::<Controls>()
            .ground
            .current
            .is_none()
    );
    assert!(
        stop.distance(release) > 0.4,
        "negative control did not reproduce projected tail"
    );
    assert!((stop.distance(before) - 0.6).abs() < 0.01);
}

#[test]
fn native_ground_real_correction_rolls_back_in_receive_and_retires_the_simulation() {
    let mut scene = Scene::new(6, true);
    for _ in 0..8 {
        scene.step(true);
    }
    let corrected = world_position([0., 3., -2.], 80.);
    scene.correct(corrected);
    scene
        .news
        .send(eq_client_core::WorldUpdate::Game(
            eq_client_core::WorldEvent::Position {
                spawn_id: 7,
                position: corrected,
                velocity: [0.; 3],
                forward: 0.,
                turn: 0.0,
            },
        ))
        .unwrap();
    // Preserve the real worker's FIFO: already accepted results precede the
    // correction, never an invented late acceptance of its old coordinates.
    scene.replies.clear();
    let row = scene.step(false);
    let actual = Vec3::from_array(eq_client_core::render_position(corrected));
    assert_eq!(row.shown, actual);
    assert_eq!(row.focus, actual);
    assert!(
        scene
            .app
            .world()
            .resource::<Controls>()
            .ground
            .current
            .is_none_or(|frame| {
                frame.motion.velocity() == Vec3::ZERO && frame.position == corrected
            })
    );
    for _ in 0..10 {
        assert_eq!(scene.step(false).shown, actual);
    }
}

#[test]
fn native_ground_a_full_command_queue_restores_the_genuinely_accepted_pose() {
    let mut scene = Scene::new(0, true);
    for _ in 0..8 {
        scene.step(true);
    }
    let (sender, _receiver) = mpsc::sync_channel(0);
    scene
        .app
        .insert_resource(crate::outbox::Outbox::new(Some(sender)));
    let row = scene.step(false);
    let actual = Vec3::from_array(eq_client_core::render_position(
        scene
            .app
            .world()
            .resource::<online::OnlineState>()
            .world()
            .player()
            .unwrap()
            .position,
    ));
    assert_eq!(row.shown, actual);
    assert_eq!(row.focus, actual);
    assert!(
        scene
            .app
            .world()
            .resource::<Controls>()
            .ground
            .current
            .is_none()
    );
    assert!(
        scene
            .app
            .world()
            .resource::<Controls>()
            .display
            .preview
            .is_none()
    );
}

#[test]
fn native_ground_guard_and_pre_admission_refusals_restore_observed_state() {
    for early in [false, true] {
        let mut scene = Scene::new(0, true);
        let before = latency_tests::shown(&mut scene.app).0;
        scene
            .app
            .world_mut()
            .resource_mut::<Controls>()
            .turn
            .mouse_heading = Some(37.125);
        scene.step(true);
        if early {
            scene.early_refuse = true;
        } else {
            scene
                .owner
                .set_hold(eq_network_game::movement::Hold::Stunned);
            scene
                .independent_owner
                .set_hold(eq_network_game::movement::Hold::Stunned);
        }
        scene.step(false);
        let row = scene.step(false);
        assert_eq!(row.shown, before);
        assert_eq!(row.focus, before);
        assert!(
            scene
                .app
                .world()
                .resource::<Controls>()
                .ground
                .current
                .is_none()
        );
        assert!(
            scene
                .app
                .world()
                .resource::<Controls>()
                .sample
                .refused
                .is_some()
        );
        assert_eq!(
            scene.app.world().resource::<Controls>().turn.mouse_heading,
            Some(37.125)
        );
        if !early {
            assert_eq!(scene.refusals, 1);
        }
    }
}

#[test]
fn native_ground_unknown_contact_hands_back_only_after_the_observed_prefix_is_admitted() {
    for delay in [0, 6] {
        let mut scene = Scene::new(delay, true);
        for _ in 0..8 {
            scene.step(true);
        }
        let held_pose = latency_tests::shown(&mut scene.app).0;
        scene.app.insert_resource(Collision(Some(
            CollisionWorld::new([
                [
                    [-2000., 0., -2000.],
                    [-2000., 0., 2000.],
                    [2000., 0., -2000.],
                ],
                [[2000., 0., -2000.], [-2000., 0., 2000.], [2000., 0., 2000.]],
            ])
            .unwrap(),
        )));
        let mut handed_back = None;
        for frame in 1..=30 {
            let row = scene.step(true);
            if scene
                .app
                .world()
                .resource::<Controls>()
                .ground
                .current
                .is_some()
            {
                assert_eq!(
                    row.shown, held_pose,
                    "unknown contact advanced native simulation"
                );
            } else if row.shown.distance(held_pose) > 0.001 {
                handed_back = Some(frame);
                break;
            }
        }
        let frames = handed_back.expect("bounded handback to existing ordinary path");
        assert!(frames <= 20);
        let mut previous = latency_tests::shown(&mut scene.app).0;
        for _ in 0..30 {
            let row = scene.step(true);
            assert!(
                row.shown.x >= previous.x - 0.000_01,
                "late native receipt rewound legacy playback"
            );
            assert!(
                row.shown.distance(previous) <= 6. / 60. + 0.000_01,
                "handback caught up a frozen interval"
            );
            previous = row.shown;
        }
        assert_eq!(scene.refusals, 0);
        println!(
            "unknown-contact delay={delay} handback_frames={frames} pause_ms={}",
            f64::from(frames) * 1000. / 60.
        );
    }
}

#[test]
fn native_ground_unknown_contact_hands_idle_momentum_to_the_existing_stop_path() {
    for delay in [0, 6] {
        let mut scene = Scene::new(delay, true);
        for _ in 0..8 {
            scene.step(true);
        }
        scene.forget_contact();
        let before = latency_tests::shown(&mut scene.app).0;
        for _ in 0..40 {
            scene.step(false);
        }
        assert!(
            scene.ordinary_stops > 0,
            "handback stranded raw moving state without an ordinary stop"
        );
        assert_eq!(latency_tests::shown(&mut scene.app).0, before);
        assert_eq!(scene.refusals, 0);
    }
}
