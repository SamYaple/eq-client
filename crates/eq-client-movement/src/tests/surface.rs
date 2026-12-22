//! Deterministic normal-input/local-result surface regression fixtures.
//! The surface run on normal input, each sample checked by the session's own
//! guard and answered at once. The renderer's `motion::surface_tests` keeps
//! the one that draws it.
use super::*;
use crate::Pointer;
use eq_client_core::movement::physics::Physics;
use eq_client_core::movement::{Liquid, Liquids, SurfaceRegion};
use eq_client_core::{movement::MotionCommand, stamp::Stamped};
use eq_network_game::movement::MotionSession;
use serde_json::{Value, json};
use std::sync::mpsc;

pub(super) struct Water;

impl Liquids for Water {
    fn surface_water_identity(&self, point: Vec3) -> Option<usize> {
        (self.liquid_at(point) == Some(Liquid::Water)).then_some(0)
    }
    fn surface_water_below(
        &self,
        origin: Vec3,
        bottom: f32,
        water: SurfaceRegion,
        region: usize,
    ) -> Option<f32> {
        (origin.is_finite()
            && bottom.is_finite()
            && origin.y > 0.
            && bottom < 0.
            && water == SurfaceRegion::Water
            && region == 0)
            .then_some(0.)
    }
    fn surface_region(&self, p: Vec3) -> Option<SurfaceRegion> {
        if !p.is_finite() || p.y == 0. {
            None
        } else {
            Some(if p.y < 0. {
                SurfaceRegion::Water
            } else {
                SurfaceRegion::Air
            })
        }
    }
    fn surface_segment(&self, a: Vec3, b: Vec3, k: SurfaceRegion) -> bool {
        a.is_finite()
            && b.is_finite()
            && k == SurfaceRegion::Water
            && self.surface_region(a).is_some()
            && self.surface_region(b).is_some()
    }
    fn liquid_at(&self, p: Vec3) -> Option<Liquid> {
        (p.y < 0.).then_some(Liquid::Water)
    }
    fn passes_through(&self, a: Vec3, b: Vec3, k: Liquid) -> bool {
        k == Liquid::Water && (a.y < 0. || b.y < 0.)
    }
    fn region_known(&self, p: Vec3) -> bool {
        self.surface_region(p).is_some()
    }
    fn segment_known(&self, a: Vec3, b: Vec3) -> bool {
        a.is_finite() && b.is_finite()
    }
    fn first_outside(&self, a: Vec3, b: Vec3, _: Liquid) -> Option<std::ops::Range<f64>> {
        if a.y < 0. && b.y < 0. {
            None
        } else if a.y < 0. && b.y > 0. {
            Some(f64::from(-a.y / (b.y - a.y))..1.)
        } else {
            Some(0.0..1.0)
        }
    }
    fn water_surface_exit(&self, a: Vec3, b: Vec3) -> bool {
        a.y < 0. && b.y > 0.
    }
    fn within(&self, _: Vec3, _: Vec3) -> Option<Box<dyn Liquids>> {
        None
    }
}

struct Native {
    bench: Bench,
    receiver: mpsc::Receiver<ClientCommand>,
    session: MotionSession,
    time: Instant,
}

impl Native {
    fn new(pitch: f32, origin_y: f32, suppressed: bool, base: Instant) -> Self {
        Self::at(
            pitch,
            world_position([0., origin_y, 0.], 384.),
            suppressed,
            base,
        )
    }
    fn at(
        pitch: f32,
        placement: eq_client_core::WorldPosition,
        suppressed: bool,
        base: Instant,
    ) -> Self {
        let (mut bench, receiver) = walker();
        bench.keys.reset_all();
        bench.keys.press(ActSet::of(&[Act::Forward]));
        bench.qol.set(Fix::JesusMode, false);
        let world = CollisionWorld::new([
            [
                [-2000., -1000., -2000.],
                [2000., -1000., 2000.],
                [2000., -1000., -2000.],
            ],
            [
                [-2000., -1000., -2000.],
                [-2000., -1000., 2000.],
                [2000., -1000., 2000.],
            ],
        ])
        .unwrap()
        .with_liquids(Water)
        .with_swim_origin(3.);
        bench.collision = world;
        bench.online.place(placement);
        let grant = swimmer_grant();
        {
            bench.drawn.translation = Vec3::from_array(eq_client_core::render_position(placement));
            let camera = &mut bench.viewing;
            camera.yaw = crate::behind(eq_client_core::render_heading(placement.heading));
            camera.look = pitch;
            let controls = &mut bench.controls;
            controls.granted.speed = Some(grant.units_per_second);
            controls.granted.strafe_speed = grant.strafe.map(|s| s.units_per_second);
            controls.granted.strafe_walk_speed = grant.strafe.and_then(|s| s.walk_units_per_second);
            controls.granted.walk_speed = grant.walk.map(|s| s.units_per_second);
            controls.granted.backward_speed = grant.backward.map(|s| s.units_per_second);
            controls.granted.diagonal_rates = grant.diagonal;
            controls.granted.swim = grant.swim;
            controls.vertical.airborne = Some(AirborneController::default());
            controls.test.suppress_surface = suppressed;
            controls.test.now = Some(base);
            controls.sample.last_accepted = base.checked_sub(Duration::from_millis(100)).unwrap();
        }
        let start = base.checked_sub(Duration::from_millis(100)).unwrap();
        let mut session = MotionSession::new(11, 7, placement, start)
            .unwrap()
            .with_swimming(true)
            .with_falls(true)
            .with_heading_snapshots(true)
            .with_jump(Some((44.55, 160.)));
        session.calibrate(grant, start).unwrap();
        Self {
            bench,
            receiver,
            session,
            time: start,
        }
    }
    fn step(&mut self, ms: u64) -> (Stamped<MovementRequest>, Value) {
        self.time += Duration::from_millis(ms);
        {
            let c = &mut self.bench.controls;
            c.test.now = Some(self.time);
            c.test.sampling.span = Some(Duration::from_millis(ms).as_secs_f32());
            c.sample.last_accepted = self.time.checked_sub(Duration::from_millis(100)).unwrap();
            c.sample.last_sent = self.time.checked_sub(Duration::from_millis(ms));
        }
        self.bench.stamp_at(self.time);
        self.bench.update();
        // This bench keeps its keys fresh. Match its end-of-frame edge
        // clearing, while keeping physically held keys down.
        self.bench.keys.clear();
        let commands = self.receiver.try_iter().collect::<Vec<_>>();
        let mut requests = Vec::new();
        for command in commands {
            match command {
                ClientCommand::Motion(Stamped {
                    command: MotionCommand::ClimbReach { per_step, .. },
                    ..
                }) => self.session.set_climb(per_step),
                ClientCommand::Step(Stamped {
                    stamp,
                    command: StepCommand::Move(request),
                }) => requests.push(stamp.on(request)),
                _ => (),
            }
        }
        assert_eq!(
            requests.len(),
            1,
            "surface report {}",
            self.bench.controls.surface_report()
        );
        let request = requests.pop().unwrap();
        // Both input and the real outbox receive the same logical clock;
        // the unchanged session checks the actual request, without rewriting it.
        assert_eq!(request.stamp.created, self.time);
        let mut packet = Value::Null;
        self.session.send_move_sample(request.as_ref(),self.time,|p| {
            packet=json!({"spawn":p.spawn_id,"sequence":p.sequence,
                "position":[p.position.x.to_bits(),p.position.y.to_bits(),p.position.z.to_bits(),p.position.heading.to_bits()],
                "delta":p.delta.map(f32::to_bits),"animation":p.animation,"turn":p.delta_heading});Ok(())
        }).unwrap_or_else(|e|panic!("surface guard {ms}ms: {e}; report {}",self.bench.controls.surface_report()));
        (request, packet)
    }
    fn accept(&mut self, request: &Stamped<MovementRequest>) {
        accept_now(&mut self.bench, request);
    }
}

#[test]
fn surface_dispatch_physical_forward_uses_local_result_and_no_submitted_preview() {
    let mut f = Native::new(15_f32.to_radians(), -0.1, false, Instant::now());
    let initial = f.bench.controls.water.wet;
    let before = f.bench.drawn.translation;
    let (request, _) = f.step(100);
    assert_eq!(request.command.mode, MovementMode::Swim);
    let c = &f.bench.controls;
    assert!(c.water.surface.pending());
    assert!(c.display.preview.is_none());
    assert!(!c.sample.release_sample);
    assert_eq!(c.water.wet, initial, "proposal must not commit wet state");
    let after = f.bench.drawn.translation;
    assert_eq!(before, after);
    f.accept(&request);
    assert!(f.bench.controls.water.surface.active());
    assert_ne!(f.bench.controls.water.wet, initial);
    for ms in [117, 167] {
        let (r, _) = f.step(ms);
        f.accept(&r);
    }
    let c = &f.bench.controls;
    assert_eq!(c.water.surface.prior().unwrap().updates(), 24);
    let p = f.bench.online.world().player().unwrap().position;
    let origin = Vec3::from_array(eq_client_core::render_position(p));
    let forward = Vec2::new(origin.x, origin.z).length();
    assert!(
        (forward - 1.089_680_8).abs() < 0.000_1,
        "384ms witness {forward}"
    );
}

#[test]
fn surface_whole_medium_commands_packets_and_phase_followups_keep_ordinary_bits() {
    for origin in [-20_f32, 20.] {
        for ms in [100_u64, 117, 150, 167, 200, 250] {
            let base = Instant::now();
            let mut a = Native::new(0., origin, false, base);
            let mut b = Native::new(0., origin, true, base);
            for dt in [100, ms, 117] {
                let (ar, ap) = a.step(dt);
                let (br, bp) = b.step(dt);
                assert_eq!(ar.command.mode, br.command.mode);
                assert_eq!(ar.command.position, br.command.position);
                assert_eq!(ar.command.vertical_speed, br.command.vertical_speed);
                assert_eq!(ap, bp, "wire bits differ at origin{origin}, {dt}ms");
                a.accept(&ar);
                b.accept(&br);
                let ac = &a.bench.controls;
                let bc = &b.bench.controls;
                assert_eq!(ac.water.wet, bc.water.wet);
                assert_eq!(
                    ac.vertical.airborne.as_ref().unwrap().velocity().to_bits(),
                    bc.vertical.airborne.as_ref().unwrap().velocity().to_bits()
                );
                assert!(!ac.water.surface.active());
            }
        }
    }
}

#[test]
fn surface_dispatch_busy_rolls_back_and_correction_fences_delayed_result() {
    let mut f = Native::new(15_f32.to_radians(), -0.1, false, Instant::now());
    let before = f.bench.controls.water.wet;
    let _held = f.bench.queue(0);
    f.time += Duration::from_millis(100);
    {
        let c = &mut f.bench.controls;
        c.test.now = Some(f.time);
        c.test.sampling.span = Some(0.1);
        c.sample.last_accepted = f.time.checked_sub(Duration::from_millis(100)).unwrap();
    }
    f.bench.update();
    let c = &f.bench.controls;
    assert_eq!(c.water.wet, before);
    assert!(!c.water.surface.pending());
    assert!(c.water.surface.prior().is_none());
    let mut f = Native::new(15_f32.to_radians(), -0.1, false, Instant::now());
    let (r, _) = f.step(100);
    assert!(f.bench.controls.water.surface.pending());
    f.bench.controls.rebase();
    f.bench.controls.resolve_surface(
        Some(r.stamp.session_id),
        r.stamp.created,
        r.command.position,
        false,
    );
    assert!(f.bench.controls.water.surface.prior().is_none());
}

#[test]
fn surface_recalibration_cannot_commit_a_pre_change_velocity_snapshot() {
    let mut f = Native::new(15_f32.to_radians(), -0.1, false, Instant::now());
    let before = f.bench.controls.water.wet;
    let (r, _) = f.step(100);
    let c = &mut f.bench.controls;
    assert!(c.water.surface.pending());
    let mut grant = c.speeds();
    grant.swim.as_mut().unwrap().strafe *= 0.5;
    c.set_speeds(grant);
    assert!(!c.water.surface.pending());
    c.resolve_surface(
        Some(r.stamp.session_id),
        r.stamp.created,
        r.command.position,
        false,
    );
    assert!(c.water.surface.prior().is_none());
    assert_eq!(c.water.wet, before);
}

fn wet_handback_fixture() -> Native {
    let mut f = Native::new(15_f32.to_radians(), -0.1, false, Instant::now());
    let (r, _) = f.step(100);
    f.accept(&r);
    {
        f.bench.viewing.look = -85_f32.to_radians();
    }
    for ms in [100, 101] {
        let (r, _) = f.step(ms);
        f.accept(&r);
    }
    f
}

fn ordinary_wet_partition(
    mut velocity: eq_client_core::movement::water::WetVelocity,
    set: eq_client_core::movement::water::WetCoefficients,
    input: eq_client_core::movement::water::WetInput,
    seconds: f32,
) -> (eq_client_core::movement::water::WetVelocity, Vec3) {
    let (mut left, mut travel) = (seconds, Vec3::ZERO);
    while left > 0. {
        let piece = left.min(eq_client_core::movement::water::WET_FRAME_SECONDS);
        let (across, up) = velocity.advance(set, input, piece);
        travel += Vec3::new(across[0], up, across[1]);
        left -= piece;
    }
    (velocity, travel)
}

#[test]
fn surface_wet_handback_copies_partial_phase_and_the_next_wet_call_exactly() {
    use eq_client_core::movement::{SurfaceClock, SurfaceStroke, water::WetInput};
    let mut f = wet_handback_fixture();
    let world = &f.bench.collision;
    let c = &f.bench.controls;
    let clock = c.water.surface.prior().expect("owned wet handback");
    assert_eq!(clock.medium(), SurfaceRegion::Water);
    let seed = clock.velocity();
    assert_eq!(
        c.water.wet, seed,
        "H1 transfers the object, not reconstructed units"
    );
    assert!(!seed.frame_phase().unwrap().at_boundary);
    let position = f.bench.online.world().player().unwrap().position;
    let feet = Vec3::from_array(eq_client_core::render_position(position)) - Vec3::Y * 3.;
    let swim = c.granted.swim.unwrap();
    let yaw = eq_client_core::render_heading(position.heading);
    let flat = Vec2::new(yaw.sin(), yaw.cos()).normalize_or_zero() * swim.forward;
    let input = WetInput {
        horizontal: [flat.x, flat.y],
        vertical: swim.forward * (-85_f32).to_radians().sin(),
        jump: false,
    };
    let stroke = |seconds| SurfaceStroke {
        set: swim.set,
        input,
        seconds,
        height: 6.,
        look: None,
    };
    let mut one_call = seed;
    let (across, up) = one_call.advance(swim.set, input, 0.001);
    let partial = SurfaceClock::plan(Some(clock), world, feet, seed, stroke(0.001)).unwrap();
    assert_eq!(
        partial.clock.velocity(),
        one_call,
        "H1 direct next wet API call keeps phase"
    );
    assert_eq!(partial.feet, feet + Vec3::new(across[0], up, across[1]));
    // Same ordinary outer partition, directly from the identical carried
    // object. Different partitions have the separate ten-second bound.
    let (expected, travel) = ordinary_wet_partition(seed, swim.set, input, 0.1);
    f.bench.controls.test.suppress_surface = true;
    let (ordinary, _) = f.step(100);
    let c = &f.bench.controls;
    assert_eq!(
        c.water.wet, expected,
        "H1 actual ordinary wet call after handback"
    );
    assert_eq!(
        ordinary.command.position,
        world_position((feet + travel + Vec3::Y * 3.).to_array(), position.heading)
    );
}

#[test]
#[allow(
    clippy::too_many_lines,
    reason = "bounded ten-second ordinary/native comparison and independent phase ledger"
)]
fn surface_wet_partition_noise_over_ten_seconds_stays_inside_the_actual_clock_boundary() {
    use eq_client_core::movement::{
        SurfaceClock, SurfaceStroke,
        water::{WetFrameMedium, WetInput, WetVelocity},
    };
    let mut fixture = wet_handback_fixture();
    let world = fixture.bench.collision.clone();
    let controls = &fixture.bench.controls;
    let mut clock = controls.water.surface.prior().unwrap().clone();
    let initial_updates = clock.updates();
    let swim = controls.granted.swim.unwrap();
    let mut position = fixture.bench.online.world().player().unwrap().position;
    let mut feet = Vec3::from_array(eq_client_core::render_position(position)) - Vec3::Y * 3.;
    let yaw = eq_client_core::render_heading(position.heading);
    let flat = Vec2::new(yaw.sin(), yaw.cos()).normalize_or_zero() * swim.forward;
    let input = WetInput {
        horizontal: [flat.x, flat.y],
        vertical: swim.forward * (-85_f32).to_radians().sin(),
        jump: false,
    };
    fixture.bench.controls.test.suppress_surface = true;
    let (mut max_phase, mut max_position) = (0_f32, 0_f32);
    for _ in 0..100 {
        let before = fixture.bench.controls.water.wet;
        let (same_partition, travel) = ordinary_wet_partition(before, swim.set, input, 0.1);
        let old_feet = Vec3::from_array(eq_client_core::render_position(position)) - Vec3::Y * 3.;
        let mut expected = SurfaceClock::plan(
            Some(&clock),
            &world,
            feet,
            clock.velocity(),
            SurfaceStroke {
                set: swim.set,
                input,
                seconds: 0.1,
                height: 6.,
                look: None,
            },
        )
        .unwrap();
        let (ordinary, _) = fixture.step(100);
        assert_eq!(
            ordinary.command.position,
            world_position(
                (old_feet + travel + Vec3::Y * 3.).to_array(),
                position.heading
            )
        );
        let actual = fixture.bench.controls.water.wet;
        assert_eq!(actual, same_partition, "H1 same partition stays bit-exact");
        assert_eq!(
            actual.units_per_second(),
            expected.clock.velocity().units_per_second()
        );
        let difference = (actual.frame_phase().unwrap().remaining_seconds
            - expected
                .clock
                .velocity()
                .frame_phase()
                .unwrap()
                .remaining_seconds)
            .abs();
        max_phase = max_phase.max(difference);
        if difference > 0. {
            // Query the API's own window. No duplicate private constant and
            // no adjustment of either owner's carried state.
            let mut boundary = WetVelocity::default();
            let probe = boundary
                .advance_piece(WetFrameMedium::Water(swim.set), input, difference)
                .unwrap();
            assert!(
                !probe.starts_frame && !probe.completes_frame,
                "phase difference escaped clock boundary: {difference}"
            );
            assert!(boundary.frame_phase().unwrap().at_boundary);
        }
        let expected_position = world_position(
            (expected.feet + Vec3::Y * 3.).to_array(),
            ordinary.command.position.heading,
        );
        max_position = max_position.max(
            Vec3::from_array(eq_client_core::render_position(ordinary.command.position)).distance(
                Vec3::from_array(eq_client_core::render_position(expected_position)),
            ),
        );
        feet = Vec3::from_array(eq_client_core::render_position(expected_position)) - Vec3::Y * 3.;
        assert!(expected.clock.accepted_feet(feet));
        clock = expected.clock;
        position = ordinary.command.position;
        fixture.accept(&ordinary);
    }
    assert_eq!(clock.updates() - initial_updates, 600);
    println!(
        "H1 {}",
        json!({"elapsed_ms":10000,"ordinary_outer_ms":100,"same_partition_bit_equal":true,"velocity_bit_equal_across_partitions":true,"max_phase_seconds":max_phase,"max_position_units":max_position,"actual_api_boundary_pass":true,"reference_updates":600})
    );
}

#[test]
fn surface_takeover_does_not_silently_change_an_unclamped_snapshot() {
    use eq_client_core::movement::water::WetVelocity;
    let base = Instant::now();
    let mut ordinary = Native::new(0., -20., true, base);
    let mut candidate = Native::new(0., -20., false, base);
    let seed = WetVelocity::from_units_per_second([0., 20.], 50.);
    for f in [&mut ordinary, &mut candidate] {
        f.bench.controls.water.wet = seed;
    }
    let (a, ap) = ordinary.step(100);
    let (b, bp) = candidate.step(100);
    assert_eq!(a.command.position, b.command.position);
    assert_eq!(ap, bp);
    assert_eq!(
        ordinary.bench.controls.water.wet,
        candidate.bench.controls.water.wet
    );
    assert!(!candidate.bench.controls.water.surface.pending());
}

#[test]
fn surface_normal_dispatch_retains_clock_across_pitches_and_cadences() {
    for pitch in [15_f32, 60., 85.] {
        for cadence in [
            &[100_u64][..],
            &[150][..],
            &[250][..],
            &[100, 117, 167, 200, 250][..],
        ] {
            let mut f = Native::new(pitch.to_radians(), -0.1, false, Instant::now());
            let mut elapsed = 0;
            for i in 0..20 {
                // Scene reconciliation refreshes these containers every
                // frame even when no door/carrier geometry changed.
                {
                    let world = &mut f.bench.collision;
                    world.set_door_obstacles(Vec::new());
                    world.set_spawn_instances(Vec::new());
                }
                let ms = if i == 0 {
                    100
                } else {
                    cadence[i % cadence.len()]
                };
                let (request, _) = f.step(ms);
                let c = &f.bench.controls;
                assert!(
                    c.water.surface.pending(),
                    "pitch{pitch}, row{i}: {}",
                    c.surface_report()
                );
                assert!(c.display.preview.is_none() && !c.sample.release_sample);
                f.accept(&request);
                elapsed += ms;
                let c = &f.bench.controls;
                assert_eq!(
                    c.water.surface.prior().unwrap().updates(),
                    (elapsed * 60).div_ceil(1000)
                );
            }
        }
    }
}

#[test]
#[allow(
    clippy::too_many_lines,
    reason = "matched wet/dry handbacks, direct ordinary seed and retained jump diagnostic"
)]
fn surface_handbacks_match_the_ordinary_controller_seeded_from_the_same_carried_state() {
    use eq_client_core::movement::{SurfaceClock, SurfaceStroke, water::WetInput};
    let mut media = std::collections::BTreeSet::new();
    for pitch in [15_f32, 60., 85.] {
        for phase in [100_u64, 117, 167, 250] {
            let mut f = Native::new(pitch.to_radians(), -0.1, false, Instant::now());
            for ms in [100, phase] {
                let (r, _) = f.step(ms);
                f.accept(&r);
            }
            let world = &f.bench.collision;
            let c = &f.bench.controls;
            let position = f.bench.online.world().player().unwrap().position;
            let feet = Vec3::from_array(eq_client_core::render_position(position)) - Vec3::Y * 3.;
            let clock = c.water.surface.prior().unwrap();
            media.insert(format!("{:?}", clock.medium()));
            let raw = clock.velocity();
            assert_eq!(
                c.water.wet, raw,
                "acceptance transfers velocity without scaling"
            );
            if clock.medium() == SurfaceRegion::Air {
                let ([right, forward], up) = raw.units_per_second();
                let air = c.vertical.airborne.as_ref().unwrap();
                assert_eq!(air.velocity().to_bits(), up.to_bits());
                assert_eq!(air.drift(), Vec3::new(right, 0., forward));
            }
            let swim = c.granted.swim.unwrap();
            let mut direct = Native::at(
                pitch.to_radians(),
                position,
                true,
                f.time + Duration::from_millis(100),
            );
            {
                let controls = &mut direct.bench.controls;
                controls.water.wet = raw;
                let air = controls.vertical.airborne.as_mut().unwrap();
                if clock.medium() == SurfaceRegion::Air {
                    let ([right, forward], up) = raw.units_per_second();
                    air.carry_surface_exit(
                        up,
                        Vec3::new(right, 0., forward),
                        feet.y,
                        clock.dry_peak().unwrap(),
                    );
                } else {
                    air.reset();
                }
            }
            let stored_medium = clock.medium();
            let yaw = eq_client_core::render_heading(position.heading);
            let flat = Vec2::new(yaw.sin(), yaw.cos()).normalize_or_zero() * swim.forward;
            let continuous = SurfaceClock::plan(
                Some(clock),
                world,
                feet,
                raw,
                SurfaceStroke {
                    set: swim.set_for(world.wet_kind(feet, 6.)),
                    input: WetInput {
                        horizontal: [flat.x, flat.y],
                        vertical: swim.forward * pitch.to_radians().sin(),
                        jump: false,
                    },
                    seconds: 0.1,
                    height: 6.,
                    look: None,
                },
            )
            .unwrap();
            // Test-only selector hands the identical physical input/state
            // back to the unchanged ordinary path, without changing input.
            f.bench.controls.test.suppress_surface = true;
            let (ordinary, _) = f.step(100);
            let (seeded, _) = direct.step(100);
            assert_eq!(
                ordinary.command.position, seeded.command.position,
                "H2 directly seeded ordinary endpoint at {pitch}/{phase}"
            );
            let actual_controls = &f.bench.controls;
            let direct_controls = &direct.bench.controls;
            assert_eq!(actual_controls.water.wet, direct_controls.water.wet);
            let actual_air = actual_controls.vertical.airborne.as_ref().unwrap();
            let direct_air = direct_controls.vertical.airborne.as_ref().unwrap();
            assert_eq!(
                actual_air.velocity().to_bits(),
                direct_air.velocity().to_bits()
            );
            assert_eq!(actual_air.drift(), direct_air.drift());
            assert_eq!(actual_air.peak(), direct_air.peak());
            let endpoint =
                Vec3::from_array(eq_client_core::render_position(ordinary.command.position))
                    - Vec3::Y * 3.;
            if stored_medium == SurfaceRegion::Water {
                assert!(
                    (endpoint - feet).with_y(0.).length()
                        <= (continuous.feet - feet).with_y(0.).length(),
                    "horizontal handback gain at pitch{pitch}/phase{phase}: ordinary={} continuous={}",
                    (endpoint - feet).with_y(0.).length(),
                    (continuous.feet - feet).with_y(0.).length()
                );
                assert!(
                    f64::from(endpoint.distance(feet)) <= continuous.path,
                    "3D handback gain at pitch{pitch}/phase{phase}: ordinary={} continuous={}",
                    endpoint.distance(feet),
                    continuous.path
                );
            }
            println!(
                "H5 {}",
                json!({"pitch":pitch,"prefix_second_ms":phase,"medium":format!("{stored_medium:?}"),"ordinary_endpoint_3d":endpoint.distance(feet),"continuous_owner_path":continuous.path,"diagnostic_3d_difference":f64::from(endpoint.distance(feet))-continuous.path,"direct_ordinary_equal":true,"diagnostic_row":"6.666; dry grouped clock differs from continuous; no bound on dry diagnostic"})
            );
        }
    }
    assert_eq!(
        media.len(),
        2,
        "exercise both actual medium ownership seams"
    );
}

#[test]
fn surface_dry_local_results_keep_peak_and_handback_keeps_it_on_the_descent() {
    let mut fixture = Native::new(85_f32.to_radians(), -0.1, false, Instant::now());
    // Fast enough up to leave the water: a slower rise glides along it.
    let up = fixture.bench.controls.granted.swim.unwrap().caps().up;
    fixture.bench.controls.water.wet =
        eq_client_core::movement::water::WetVelocity::from_units_per_second([0., 0.], up);
    let falling = |f: &Native| {
        let clock = f.bench.controls.water.surface.prior();
        clock.is_some_and(|clock| clock.velocity().units_per_second().1 < 0.)
    };
    for _ in 0..10 {
        let (request, _) = fixture.step(50);
        fixture.accept(&request);
        if falling(&fixture) {
            break;
        }
    }
    let controls = &fixture.bench.controls;
    let peak = controls.water.surface.prior().unwrap().dry_peak().unwrap();
    assert_eq!(
        controls.vertical.airborne.as_ref().unwrap().peak(),
        Some(peak)
    );
    fixture.bench.controls.test.suppress_surface = true;
    let (ordinary, _) = fixture.step(50);
    assert_eq!(
        fixture
            .bench
            .controls
            .vertical
            .airborne
            .as_ref()
            .unwrap()
            .peak(),
        Some(peak)
    );
    fixture.accept(&ordinary);
    assert_eq!(
        fixture
            .bench
            .controls
            .vertical
            .airborne
            .as_ref()
            .unwrap()
            .peak(),
        Some(peak)
    );
}

#[test]
#[allow(
    clippy::too_many_lines,
    reason = "bounded matched H4 inputs, guarded requests and complete travel ledgers"
)]
fn surface_h4_redundant_forward_stays_eligible_without_compounding_gain() {
    use eq_client_core::movement::water::{LIQUID_5, WetFrameMedium, WetInput, WetVelocity};
    let mut failures = Vec::new();
    for pitch in [15_f32, 60., 85.] {
        for cadence in [
            &[100_u64][..],
            &[150][..],
            &[250][..],
            &[100, 117, 167, 200, 250][..],
        ] {
            let base = Instant::now();
            let mut alternating = Native::new(pitch.to_radians(), -0.1, false, base);
            let mut continuous = Native::new(pitch.to_radians(), -0.1, false, base);
            let mut deep = WetVelocity::default();
            let mut elapsed = 0_u64;
            let (
                mut index,
                mut actual_path,
                mut reference_path,
                mut actual_h,
                mut reference_h,
                mut deep_path,
                mut deep_h,
            ) = (0_usize, 0_f64, 0_f64, 0_f64, 0_f64, 0_f64, 0_f64);
            let (mut active_samples, mut handbacks, mut retakes, mut previously_active) =
                (0, 0, 0, false);
            let mut previous_actual = Vec3::new(0., -0.1, 0.);
            let mut previous_reference = previous_actual;
            let mut rows = Vec::new();
            while elapsed < 10000 {
                let ms = (if index == 0 {
                    100
                } else {
                    cadence[index % cadence.len()]
                })
                .min(10000 - elapsed);
                assert!(ms >= 100, "normal100ms sample gate; no extra final sample");
                let ineligible = index % 2 == 1;
                {
                    // This was the original H4 handback trigger. It now
                    // shares the ordinary stroke and must remain eligible.
                    let buttons = &mut alternating.bench.keys;
                    if ineligible {
                        buttons.press(ActSet::of(&[Act::CameraForward]));
                    } else {
                        buttons.release(ActSet::of(&[Act::CameraForward]));
                    }
                }
                let (actual, _) = alternating.step(ms);
                let (reference, _) = continuous.step(ms);
                let actual_controls = &alternating.bench.controls;
                let reference_controls = &continuous.bench.controls;
                assert_eq!(
                    actual_controls.test.sampling.motion_intent,
                    reference_controls.test.sampling.motion_intent,
                    "physical eligibility pulse changed motion intent"
                );
                assert_eq!(
                    actual.command.position.heading,
                    reference.command.position.heading
                );
                actual_path += actual_controls.test.sampling.proposal_path.unwrap();
                reference_path += reference_controls.test.sampling.proposal_path.unwrap();
                let active = actual_controls.water.surface.active();
                assert!(active, "ordinary redundant forward lost continuation");
                active_samples += usize::from(active);
                handbacks += usize::from(previously_active && !active);
                retakes += usize::from(!previously_active && active && index > 0);
                previously_active = active;
                let point =
                    Vec3::from_array(eq_client_core::render_position(actual.command.position));
                let reference_point =
                    Vec3::from_array(eq_client_core::render_position(reference.command.position));
                actual_h += f64::from((point - previous_actual).with_y(0.).length());
                reference_h +=
                    f64::from((reference_point - previous_reference).with_y(0.).length());
                previous_actual = point;
                previous_reference = reference_point;
                let mut left = Duration::from_millis(ms).as_secs_f32();
                while left > 0. {
                    let piece = deep
                        .advance_piece(
                            WetFrameMedium::Water(LIQUID_5),
                            WetInput {
                                horizontal: [1.7, 0.],
                                vertical: 1.7 * pitch.to_radians().sin(),
                                jump: false,
                            },
                            left,
                        )
                        .unwrap();
                    left -= piece.seconds;
                    let delta = Vec3::new(piece.horizontal[0], piece.vertical, piece.horizontal[1]);
                    deep_h += f64::from(delta.with_y(0.).length());
                    deep_path += delta.as_dvec3().length();
                }
                alternating.accept(&actual);
                continuous.accept(&reference);
                assert_eq!(actual.command.position, reference.command.position);
                elapsed += ms;
                index += 1;
                rows.push(json!({"sample":index,"ms":ms,"elapsed_ms":elapsed,"ineligible_physical_key":ineligible,
                    "active":active,"actual_mode":format!("{:?}",actual.command.mode),"actual":point.to_array(),
                    "actual_path":actual_path,"reference_path":reference_path,"deep_path":deep_path}));
            }
            let failed =
                actual_h > reference_h * 1.04 || actual_h > deep_h || actual_path > deep_path;
            let report = json!({"pitch":pitch,"cadence":cadence,"elapsed_ms":elapsed,"samples":index,
                "active_samples":active_samples,"handbacks":handbacks,"retakes":retakes,
                "horizontal":actual_h,"continuous_horizontal":reference_h,"deep_horizontal":deep_h,
                "resolved_path":actual_path,"continuous_resolved_path":reference_path,"deep_path":deep_path,
                "failed":failed,"rows":rows});
            println!("H4 {report}");
            if failed {
                failures.push(report);
            }
        }
    }
    assert!(
        failures.is_empty(),
        "H4 repeated-gain failures: {failures:?}"
    );
}

fn assert_ordinary_input(action: &str, controls: &Controls) {
    match action {
        "autorun" => assert!(
            controls.choices.autorun,
            "ordinary physical toggle must latch"
        ),
        "diagonal" => assert!(controls.granted.diagonal_rates.run.is_some()),
        "strafe" => assert!(matches!(
            controls.test.sampling.motion_intent.unwrap().0,
            MovementMode::Strafe(_)
        )),
        "turn" => assert_ne!(controls.test.sampling.motion_intent.unwrap().3, 0.),
        _ => (),
    }
}

#[test]
fn surface_ordinary_turn_strafe_pitch_and_autorun_keep_the_clock() {
    for action in [
        "turn", "mouse", "strafe", "diagonal", "pitch", "autorun", "walk",
    ] {
        let mut f = Native::new(15_f32.to_radians(), -0.1, false, Instant::now());
        let (first, _) = f.step(100);
        f.accept(&first);
        let updates = f.bench.controls.water.surface.prior().unwrap().updates();
        match action {
            "turn" => f.bench.keys.press(ActSet::of(&[Act::TurnLeft])),
            "mouse" => {
                f.bench.look = Some(Look {
                    held: true,
                    left: false,
                });
                f.bench.aim = Some(Pointer {
                    horizontal: Some(0.1),
                    heading: Some(400.),
                    acquired: true,
                    interrupted: false,
                });
            }
            "strafe" | "diagonal" => {
                let keys = &mut f.bench.keys;
                if action == "strafe" {
                    keys.release(ActSet::of(&[Act::Forward]));
                }
                keys.press(ActSet::of(&[Act::StrafeLeft]));
            }
            "pitch" => {
                f.bench.viewing.look = 60_f32.to_radians();
            }
            "autorun" => {
                let keys = &mut f.bench.keys;
                keys.release(ActSet::of(&[Act::Forward]));
                keys.press(ActSet::of(&[Act::Autorun]));
            }
            "walk" => f.bench.controls.choices.walking = true,
            _ => unreachable!(),
        }
        // Whole physical-frame intervals isolate input eligibility.
        for ms in [100, 150, 250] {
            let (request, _) = f.step(ms);
            assert_ordinary_input(action, &f.bench.controls);
            assert!(
                f.bench.controls.water.surface.pending(),
                "{action}: {}",
                f.bench.controls.surface_report()
            );
            f.accept(&request);
            assert!(f.bench.controls.water.surface.active(), "{action}");
        }
        assert!(f.bench.controls.water.surface.prior().unwrap().updates() > updates);
    }
}

#[test]
fn a_strafe_that_ends_in_a_tiny_partial_stays_on_the_surface_clock() {
    let base = Instant::now();
    let mut continued = Native::new(15_f32.to_radians(), -0.1, false, base);
    let mut ordinary = Native::new(15_f32.to_radians(), -0.1, false, base);
    for f in [&mut continued, &mut ordinary] {
        let (first, _) = f.step(100);
        f.accept(&first);
        let keys = &mut f.bench.keys;
        keys.release(ActSet::of(&[Act::Forward]));
        keys.press(ActSet::of(&[Act::StrafeLeft]));
    }
    ordinary.bench.controls.test.suppress_surface = true;
    let (attempted, _) = continued.step(117);
    let (direct, _) = ordinary.step(117);
    let controls = &continued.bench.controls;
    assert_ordinary_input("strafe", controls);
    assert_eq!(controls.water.surface.last_decline, None);
    assert!(controls.water.surface.pending());
    let travel = |request: &Stamped<MovementRequest>, f: &Native| {
        let from = f.bench.online.world().player().unwrap().position;
        let to = request.command.position;
        (to.x - from.x).hypot(to.y - from.y)
    };
    // The ordinary owner ends its stroke where it leaves the water.
    assert!(travel(&attempted, &continued) > travel(&direct, &ordinary));
    continued.accept(&attempted);
    assert!(continued.bench.controls.water.surface.active());
}

#[test]
fn surface_retake_delay_after_one_ineligible_interval_is_reported() {
    for pitch in [15_f32, 60., 85.] {
        for cadence in [
            &[100_u64][..],
            &[150][..],
            &[250][..],
            &[100, 117, 167, 200, 250][..],
        ] {
            let mut f = Native::new(pitch.to_radians(), -0.1, false, Instant::now());
            for ms in [100, cadence[0]] {
                let (request, _) = f.step(ms);
                f.accept(&request);
            }
            f.bench.controls.test.suppress_surface = true;
            let (ordinary, _) = f.step(cadence[0]);
            f.accept(&ordinary);
            f.bench.controls.test.suppress_surface = false;
            let mut elapsed = 0_u64;
            let mut rows = Vec::new();
            let mut retake = None;
            for index in 0..100 {
                let ms = cadence[index % cadence.len()];
                let before = f.bench.controls.water.wet.frame_phase();
                let (request, _) = f.step(ms);
                let c = &f.bench.controls;
                rows.push(json!({"elapsed_ms":elapsed,"span_ms":ms,"phase":format!("{before:?}"),"decline":format!("{:?}",c.water.surface.last_decline),"position":[request.command.position.x,request.command.position.y,request.command.position.z],"pending":c.water.surface.pending(),"boundary_delay_seconds":c.water.surface.boundary_delay}));
                if c.water.surface.pending() {
                    retake = Some(
                        (Duration::from_millis(elapsed).as_secs_f64()
                            + f64::from(c.water.surface.boundary_delay))
                            * 1000.,
                    );
                }
                f.accept(&request);
                elapsed += ms;
                if retake.is_some() || elapsed >= 10000 {
                    break;
                }
            }
            println!(
                "R3 {}",
                json!({"pitch":pitch,"cadence":cadence,"retake_ms":retake,"observed_ms":elapsed,"rows":rows})
            );
            // These measured rows all reach a proved boundary within a
            // second. Keep both the physics and local-result deadlines as
            // regressions; never reset phase to make the diagnostic pass.
            assert!(retake.is_some_and(|delay| (0. ..=1000.).contains(&delay)));
            assert!(
                elapsed <= 1000,
                "local acceptance missed the measured one-second bound"
            );
        }
    }
}

#[test]
fn surface_retake_uses_first_actual_wet_boundary_inside_the_request() {
    let base = Instant::now();
    let mut f = Native::new(0., -20., true, base);
    let mut ordinary = Native::new(0., -20., true, base);
    let (a, ap) = f.step(117);
    let (b, bp) = ordinary.step(117);
    assert_eq!(a.command.position, b.command.position);
    assert_eq!(ap, bp);
    f.accept(&a);
    ordinary.accept(&b);
    let phase = f.bench.controls.water.wet.frame_phase().unwrap();
    assert!(!phase.at_boundary);
    f.bench.controls.test.suppress_surface = false;
    let (a, ap) = f.step(100);
    let (b, bp) = ordinary.step(100);
    assert_eq!(
        a.command.position, b.command.position,
        "passive recovery changes no ordinary travel"
    );
    assert_eq!(ap, bp);
    let c = &f.bench.controls;
    assert!(
        c.water.surface.pending(),
        "first actual wet boundary was missed"
    );
    assert_eq!(c.water.surface.boundary_delay, phase.remaining_seconds);
    f.accept(&a);
    ordinary.accept(&b);
    assert!(f.bench.controls.water.surface.prior().is_some());
    assert_eq!(
        f.bench.controls.water.wet,
        ordinary.bench.controls.water.wet
    );
}

#[test]
fn surface_clock_holds_at_a_slight_uptilt_while_a_mob_and_a_door_move() {
    use eq_client_core::movement::{CollisionInstance, CollisionMesh};
    let mesh = std::sync::Arc::new(
        CollisionMesh::new([[[-2., -2., 0.], [2., -2., 0.], [-2., 2., 0.]]]).unwrap(),
    );
    let mut f = Native::new(10.8_f32.to_radians(), -0.1, false, Instant::now());
    let start = f.session.position();
    for i in 0..60_u16 {
        {
            // The mob swims a unit a frame, well clear of the swimmer, and
            // a door far off swings: its collider is made anew each frame.
            let world = &mut f.bench.collision;
            let at = Vec3::new(60. - f32::from(i), -3., 60.);
            let swung = 100. + f32::from(i) * 0.1;
            let door = [[swung, 0., 100.], [swung, 8., 100.], [100., 0., 104.]];
            world.set_door_obstacles(vec![(
                4,
                std::sync::Arc::new(CollisionMesh::new([door]).unwrap()),
            )]);
            world.set_spawn_instances(vec![(
                8,
                CollisionInstance::new(std::sync::Arc::clone(&mesh), at, Quat::IDENTITY).unwrap(),
            )]);
        }
        let ms = [100_u64, 117, 133, 150][usize::from(i) % 4];
        let (request, _) = f.step(ms);
        let c = &f.bench.controls;
        assert!(c.water.surface.pending(), "row {i}: {}", c.surface_report());
        f.accept(&request);
    }
    // About 7.5 s at the surface: the clock's travel, not the ordinary
    // path's crossing-cut strokes (about 3 units a second).
    let end = f.session.position();
    let travel = (end.x - start.x).hypot(end.y - start.y);
    assert!(travel > 70., "{travel}");
}

#[test]
fn a_surface_run_on_autorun_goes_on_whoever_has_the_keyboard() {
    let base = Instant::now();
    let mut runs = [false, true].map(|types| {
        let mut run = Native::new(15_f32.to_radians(), -0.1, false, base);
        run.bench.release();
        run.bench.controls.choices.autorun = true;
        (run, types)
    });
    for (index, ms) in [100, 117, 167, 100].into_iter().enumerate() {
        let [at_the_keys, typing] = runs.each_mut().map(|(run, types)| {
            run.bench.typing = *types && index > 0;
            let (request, packet) = run.step(ms);
            run.accept(&request);
            assert!(run.bench.controls.water.surface.active());
            (packet, run.bench.controls.physics.last().unwrap())
        });
        assert_eq!(at_the_keys, typing, "sample {index}");
        assert_eq!(typing.1.physics, Physics::Surface);
    }
}

#[test]
fn a_surface_run_ends_between_samples_when_the_keys_or_the_water_go() {
    let ends: [fn(&mut Bench); 2] = [Bench::release, |bench| {
        bench.client = InstalledClient::EqMac;
    }];
    for end in ends {
        let mut run = Native::new(15_f32.to_radians(), -0.1, false, Instant::now());
        let (request, _) = run.step(100);
        run.accept(&request);
        assert!(run.bench.controls.water.surface.active());
        end(&mut run.bench);
        // Too soon for a sample.
        run.bench.controls.sample.last_accepted = run.time;
        run.bench.update();
        assert!(!run.bench.controls.water.surface.active());
    }
}

#[test]
fn no_surface_trial_is_made_in_water_the_client_has_no_rules_for() {
    let mut run = Native::new(15_f32.to_radians(), -0.1, false, Instant::now());
    run.bench.client = InstalledClient::EqMac;
    run.bench.update();
    assert!(!run.bench.controls.water.surface.pending());
    let choice = run.bench.controls.physics.last().unwrap();
    assert_eq!(choice.physics, Physics::Ordinary);
}
