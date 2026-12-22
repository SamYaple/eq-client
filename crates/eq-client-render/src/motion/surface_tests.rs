//! Deterministic normal-input/local-result surface regression fixtures.
use super::*;
use crate::keys::Act;
use eq_client_core::movement::{Liquid, Liquids, SurfaceRegion};
use eq_client_core::{movement::MotionCommand, stamp::Stamped};
use eq_network_game::movement::{MotionSession, SpeedState, titanium_speeds};
use serde_json::{Value, json};
use std::sync::mpsc;

struct Water;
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
    app: App,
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
        let (mut app, receiver) = tests::fixture();
        crate::keys::testing::bind(
            &mut app,
            Act::CameraForward,
            crate::keys::Chord::key(KeyCode::KeyT),
        );
        crate::keys::testing::bind(
            &mut app,
            Act::Forward,
            crate::keys::Chord::key(KeyCode::KeyW),
        );
        app.world_mut()
            .resource_mut::<crate::options::OptionsState>()
            .options
            .qol
            .set(Fix::JesusMode, false);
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
        app.insert_resource(Collision(Some(world)));
        online::testing::place(
            &mut app.world_mut().resource_mut::<online::OnlineState>(),
            placement,
        );
        let grant = titanium_speeds(&SpeedState {
            run: 0.7,
            walk: 0.46,
            level: 50,
            hit_points: Some((500, 500)),
            rate: 0,
            weight: 0,
            capacity: 100,
            sneaking: false,
            ducking: false,
            zone_id: 1,
            swimming_skill: Some(100),
        })
        .motion
        .unwrap();
        {
            let world = app.world_mut();
            let mut player = world.query_filtered::<&mut Transform, With<Player>>();
            player.single_mut(world).unwrap().translation =
                Vec3::from_array(eq_client_core::render_position(placement));
            let mut camera = world.query::<&mut OrbitCamera>();
            let mut camera = camera.single_mut(world).unwrap();
            camera.yaw = crate::camera::behind(eq_client_core::render_heading(placement.heading));
            camera.look = pitch;
            let mut controls = world.resource_mut::<Controls>();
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
        app.add_systems(Update, input);
        let start = base.checked_sub(Duration::from_millis(100)).unwrap();
        let mut session = MotionSession::new(11, 7, placement, start)
            .unwrap()
            .with_swimming(true)
            .with_falls(true)
            .with_heading_snapshots(true)
            .with_jump(Some((44.55, 160.)));
        session.calibrate(grant, start).unwrap();
        Self {
            app,
            receiver,
            session,
            time: start,
        }
    }
    fn step(&mut self, ms: u64) -> (Stamped<MovementRequest>, Value) {
        self.time += Duration::from_millis(ms);
        {
            let mut c = self.app.world_mut().resource_mut::<Controls>();
            c.test.now = Some(self.time);
            c.test.sampling.span = Some(Duration::from_millis(ms).as_secs_f32());
            c.sample.last_accepted = self.time.checked_sub(Duration::from_millis(100)).unwrap();
            c.sample.last_sent = self.time.checked_sub(Duration::from_millis(ms));
        }
        self.app
            .world_mut()
            .resource_mut::<crate::outbox::Outbox>()
            .set_test_time(self.time);
        self.app.update();
        // This minimal App has no InputPlugin. Match its end-of-frame edge
        // clearing, while keeping physically held keys down.
        self.app
            .world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .clear();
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
            self.app.world().resource::<Controls>().surface_report()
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
        }).unwrap_or_else(|e|panic!("surface guard {ms}ms: {e}; report {}",self.app.world().resource::<Controls>().surface_report()));
        (request, packet)
    }
    fn accept(&mut self, request: &Stamped<MovementRequest>) {
        tests::accept_now(&mut self.app, request);
    }
}

#[test]
fn surface_present_follows_only_the_accepted_endpoint_without_extra_distance() {
    use bevy::ecs::system::RunSystemOnce;
    let mut f = Native::new(15_f32.to_radians(), -0.1, false, Instant::now());
    let (request, _) = f.step(100);
    let root = {
        let w = f.app.world_mut();
        let (entity, transform, body) = w
            .query_filtered::<(Entity, &Transform, &PlayerBody), With<Player>>()
            .single(w)
            .map(|(e, t, b)| (e, *t, *b))
            .unwrap();
        w.despawn(entity);
        crate::character::testing::stores(w);
        let asset = eq_client_assets::characters::CharacterAsset::testing_animations(&[
            "P06", "L09", "L01", "L02",
        ]);
        let prepared = crate::character::testing::prepared_from(w, asset);
        let root = crate::character::testing::drawn(w, &prepared);
        w.entity_mut(root).insert((Player, transform, body));
        root
    };
    f.app
        .init_resource::<Time>()
        .init_resource::<crate::spellbook::SpellNames>()
        .add_systems(
            Update,
            (
                interpolate.after(input),
                crate::character::animate.after(interpolate),
            ),
        );
    // Prime the normal 30 Hz picker without running input or accepting
    // the pending movement. Startup's default clip is not swim evidence.
    f.app
        .world_mut()
        .resource_mut::<Time>()
        .advance_by(Duration::from_millis(50));
    f.app
        .world_mut()
        .run_system_once(crate::character::animate)
        .unwrap();
    assert_eq!(crate::character::testing::clip(f.app.world(), root), "L09");
    let start = Vec3::new(0., -0.1, 0.);
    let drawn = |app: &mut App| {
        let w = app.world_mut();
        w.query_filtered::<&Transform, With<Player>>()
            .single(w)
            .unwrap()
            .translation
    };
    f.app
        .world_mut()
        .resource_mut::<Time>()
        .advance_by(Duration::from_millis(16));
    f.app.update();
    assert_eq!(
        drawn(&mut f.app),
        start,
        "pending cannot play unaccepted travel"
    );
    f.accept(&request);
    let end = Vec3::from_array(eq_client_core::render_position(request.command.position));
    let mut last = 0.;
    let mut last_swim_phase = None;
    let mut dry_swim = false;
    for _ in 0..12 {
        f.app
            .world_mut()
            .resource_mut::<Time>()
            .advance_by(Duration::from_millis(16));
        f.app.update();
        let at = drawn(&mut f.app);
        let distance = at.distance(start);
        assert!(distance >= last && distance <= end.distance(start) + 0.000_001);
        last = distance;
        let clip = crate::character::testing::clip(f.app.world(), root);
        assert!(matches!(clip, "P06" | "L09"));
        if matches!(clip, "P06" | "L09") {
            let phase = crate::character::testing::elapsed(f.app.world(), root);
            if let Some(previous) = last_swim_phase {
                assert!(phase >= previous, "dry origin restarted swim");
            }
            last_swim_phase = Some(phase);
            dry_swim |= at.y > 0.;
        }
    }
    assert!(dry_swim, "exercise the actual dry-origin/wet-soles picker");
    assert!(drawn(&mut f.app).distance(end) < 0.000_001);
    assert!(
        f.receiver.try_iter().all(|c| !matches!(
            c,
            ClientCommand::Step(Stamped {
                command: StepCommand::Move(_),
                ..
            })
        )),
        "presentation adds no sample"
    );
}

/// The program has one body in the water and out of it. The surface run rises
/// out of the water and falls back in, and in open water, where nothing is
/// met, the body's shape makes no difference to it: neither a dry origin nor a
/// wet one ends the run.
#[test]
fn a_surface_run_goes_on_with_either_body_while_its_origin_is_dry() {
    use eq_client_assets::{body::DefinitionRadius, regions::ZoneRegions};
    use eq_client_core::{PostureState, WorldEvent};
    let start = Instant::now();
    let travel = |sphere: bool, degrees: f32| {
        let mut f = Native::new(degrees.to_radians(), -0.1, false, start);
        let world = f.app.world_mut();
        let regions =
            ZoneRegions::test_liquid_surface(0., eq_client_assets::regions::Liquid::Water)
                .with_titanium_liquids();
        let mut collision = world.resource_mut::<Collision>();
        let pool = collision.0.take().unwrap();
        collision.0 = Some(pool.with_liquids(crate::scene_collision::ZoneLiquids(regions.clone())));
        let mut state = world.resource_mut::<online::OnlineState>();
        state.regions = regions;
        online::testing::news(
            &mut state,
            [
                super::body_model::tests::header(Some(1)),
                WorldEvent::BuffSnapshot(Vec::new()),
                WorldEvent::Posture {
                    spawn_id: 7,
                    posture: PostureState::Standing,
                },
            ],
        );
        let identity = super::body_model::identity(state.world()).unwrap();
        if sphere {
            let body = eq_client_movement::body_model::NativeBody::read(
                DefinitionRadius::for_testing(12.),
                "",
                "HUM",
                identity,
            )
            .unwrap();
            // As the zone's build does, the water reads the body's own origin.
            let origin = body.dimensions(Some(1)).unwrap().feet_offset;
            let mut collision = world.resource_mut::<Collision>();
            collision.0 = collision.0.take().map(|pool| pool.with_swim_origin(origin));
            let player = world
                .query_filtered::<Entity, With<Player>>()
                .single(world)
                .unwrap();
            world
                .entity_mut(player)
                .insert(super::body_model::Selected::testing(body));
        }
        let from = f.session.position();
        let mut running = 0;
        for _ in 0..50 {
            let (request, _) = f.step(100);
            f.accept(&request);
            let clock = &f.app.world().resource::<Controls>().water.surface;
            running += u32::from(clock.active());
        }
        assert!(
            running > 45,
            "the run ended at {degrees} degrees: {running} of 50"
        );
        let to = f.session.position();
        (to.x - from.x).hypot(to.y - from.y)
    };
    for degrees in [5., 10., 30., 52.] {
        let (capsule, sphere) = (travel(false, degrees), travel(true, degrees));
        // The two stand at other heights, so single frames round to either
        // side of the surface.
        assert!(
            (sphere - capsule).abs() < 0.01 * capsule,
            "at {degrees} degrees: {sphere} against {capsule}"
        );
    }
}
