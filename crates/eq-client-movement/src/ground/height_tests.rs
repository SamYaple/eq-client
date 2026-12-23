use super::*;
use crate::bench::{Bench, SESSION, boat::boat, floor};
use eq_client_core::{GameDialect, WorldEvent, movement::Carriers};

fn bench() -> Bench {
    Bench::new(CollisionWorld::new(floor(0.)).unwrap(), Vec3::Y * 3., 0.)
}

fn rest(at: Instant, height: f32) -> Frame {
    Frame::observed(
        at,
        GroundMotion::new(Vec3::Y * height).unwrap(),
        0.,
        (0., 0.),
        None,
        HeadingUpdate::Rate,
        false,
    )
    .unwrap()
}

#[test]
fn resting_floor_round_trips_keep_the_accepted_height_without_reporting() {
    let bench = bench();
    let accepted = bench.online.world.player().unwrap().position;
    let mut control = Control::default();
    control.start_at(SESSION, &rest(bench.now, accepted.z.next_up()), accepted);
    for (index, z) in [accepted.z.next_down(), accepted.z.next_up()]
        .into_iter()
        .cycle()
        .take(300)
        .enumerate()
    {
        let now = bench.now + Duration::from_millis(u64::try_from(index).unwrap() + 1);
        control.observe(Some(&rest(now, z)));
        let frame = control.current.unwrap();
        assert_eq!(frame.position, accepted);
        assert_eq!(frame.drawn.translation, Vec3::Y * accepted.z);
        assert_eq!(frame.motion.feet(), Vec3::Y * z);
        assert_eq!(
            control
                .report(&bench.online.world, bench.sender(), now)
                .unwrap(),
            None
        );
    }
}

#[test]
fn translation_turn_input_velocity_and_real_height_changes_still_report() {
    let bench = bench();
    let accepted = bench.online.world.player().unwrap().position;
    let now = bench.now + Duration::from_millis(50);
    let frame = rest(now, accepted.z.next_up());
    let mut travel = frame;
    travel.position.x = 0.25;
    let mut turn = frame;
    turn.position.heading = 1.;
    let mut pressed = frame;
    pressed.state = GroundState::new([0.; 2], true).unwrap();
    let mut glide = frame;
    glide.state = GroundState::new([1., 0.], false).unwrap();
    for sample in [
        travel,
        turn,
        pressed,
        glide,
        rest(now, accepted.z.next_up().next_up()),
        rest(now, accepted.z - 1.),
    ] {
        let mut control = Control::default();
        control.start_at(SESSION, &rest(bench.now, accepted.z), accepted);
        control.observe(Some(&sample));
        assert_eq!(control.current.unwrap().position, sample.position);
        assert_eq!(
            control
                .report(&bench.online.world, bench.sender(), now)
                .unwrap(),
            Some(now)
        );
    }
}

#[test]
fn gaining_and_leaving_support_at_the_same_pose_each_report() {
    let bench = bench();
    let accepted = bench.online.world.player().unwrap().position;
    let mut carriers = Carriers::default();
    let boat = boat();
    let id = boat.spawn_id;
    carriers.observe(
        &WorldEvent::Spawns(vec![boat]),
        GameDialect::Titanium,
        bench.now,
    );
    let mut control = Control::default();
    control.start_at(SESSION, &rest(bench.now, accepted.z), accepted);
    let now = bench.now + Duration::from_millis(50);
    let mut aboard = rest(now, accepted.z);
    aboard.support = Some(carriers.latest(id).unwrap().sample());
    control.observe(Some(&aboard));
    assert_eq!(
        control
            .report(&bench.online.world, bench.sender(), now)
            .unwrap(),
        Some(now)
    );
    assert!(control.reconcile(Some(SESSION), now, accepted, false, now));
    let now = now + Duration::from_millis(50);
    carriers.observe(
        &WorldEvent::Position {
            spawn_id: id,
            position: WorldPosition::default(),
            velocity: [0.; 3],
            forward: 0.,
            turn: 0.0,
        },
        GameDialect::Titanium,
        now,
    );
    let mut unchanged = rest(now, accepted.z);
    unchanged.support = Some(carriers.latest(id).unwrap().sample());
    assert_ne!(unchanged.support, aboard.support);
    control.observe(Some(&unchanged));
    assert_eq!(
        control
            .report(&bench.online.world, bench.sender(), now)
            .unwrap(),
        None
    );
    let now = now + Duration::from_millis(50);
    let ashore = rest(now, accepted.z);
    control.observe(Some(&ashore));
    assert_eq!(
        control
            .report(&bench.online.world, bench.sender(), now)
            .unwrap(),
        Some(now)
    );
}

#[test]
fn unconfirmed_motion_cannot_supply_a_new_resting_height() {
    let bench = bench();
    let accepted = bench.online.world.player().unwrap().position;
    let mut control = Control::default();
    control.start_at(SESSION, &rest(bench.now, accepted.z), accepted);
    let now = bench.now + Duration::from_millis(50);
    let mut moving = rest(now, accepted.z);
    moving.position.x += 1.;
    control.observe(Some(&moving));
    assert_eq!(
        control
            .report(&bench.online.world, bench.sender(), now)
            .unwrap(),
        Some(now)
    );
    let now = now + Duration::from_millis(50);
    let returned = rest(now, accepted.z.next_up());
    control.observe(Some(&returned));
    assert_eq!(control.current.unwrap().position, returned.position);
    assert_eq!(
        control
            .report(&bench.online.world, bench.sender(), now)
            .unwrap(),
        Some(now)
    );
}

#[test]
fn a_real_floor_correction_reports_once_even_when_its_receipt_follows_the_next_frame() {
    let bench = bench();
    let at = bench.online.world.player().unwrap().position;
    let mut control = Control::default();
    control.start_at(SESSION, &rest(bench.now, at.z), at);
    let sent = bench.now + Duration::from_millis(50);
    let floor = rest(sent, at.z - 0.125);
    control.observe(Some(&floor));
    assert_eq!(
        control
            .report(&bench.online.world, bench.sender(), sent)
            .unwrap(),
        Some(sent)
    );
    let next = sent + Duration::from_millis(16);
    let idle = rest(next, floor.position.z.next_up());
    control.observe(Some(&idle));
    assert_eq!(control.current.unwrap().position, idle.position);
    assert!(control.reconcile(Some(SESSION), sent, floor.position, false, next));
    assert_eq!(control.current.unwrap().position, floor.position);
    assert_eq!(
        control
            .report(&bench.online.world, bench.sender(), next)
            .unwrap(),
        None
    );
}

#[test]
fn changed_body_basis_pauses_completed_ground_observation_until_normal_handover() {
    struct Dry;
    impl eq_client_core::movement::Liquids for Dry {
        fn liquid_at(&self, _: Vec3) -> Option<eq_client_core::movement::Liquid> {
            None
        }
        fn passes_through(&self, _: Vec3, _: Vec3, _: eq_client_core::movement::Liquid) -> bool {
            false
        }
        fn segment_known(&self, _: Vec3, _: Vec3) -> bool {
            true
        }
        fn within(&self, _: Vec3, _: Vec3) -> Option<Box<dyn eq_client_core::movement::Liquids>> {
            Some(Box::new(Self))
        }
    }
    // Keep the change inside the independent two-unit admission budget, so
    // this specifically tests basis freshness rather than that existing gate.
    for offset in [3.0, 4.0] {
        let mut bench = bench();
        bench.collision = bench.collision.with_liquids(Dry);
        let before = bench.now.checked_sub(Duration::from_millis(16)).unwrap();
        let previous = Frame::observed(
            before,
            GroundMotion::new(Vec3::ZERO).unwrap(),
            3.0,
            (0.0, 0.0),
            None,
            HeadingUpdate::Rate,
            false,
        )
        .unwrap();
        let mut controls = Controls::default();
        controls.ground.start(SESSION, &previous);
        // A genuine recent observation keeps the existing handover interval.
        // Changing shape cannot bypass that interval or restamp the frame.
        controls.ground.last_posted = Some(before);
        let body = PlayerBody {
            feet_offset: offset,
            height: 2.0 * offset,
            size: 6.0,
        };
        assert!(
            input(
                &mut controls,
                Context {
                    client: bench.client,
                    online: crate::Online {
                        world: &bench.online.world,
                        regions: &bench.online.regions,
                        enabled: true,
                        server_placement: bench.online.placements.last(&bench.online.world),
                        placement_revision: bench.online.placements.revision()
                    },
                    world: &bench.collision,
                    body: &body,
                    drawn: &bench.drawn,
                    outbox: bench.sender(),
                    now: bench.now,
                    first_span: Duration::from_millis(16),
                    physics: eq_client_core::movement::PROVISIONAL_PHYSICS,
                    against: None,
                    strides: false,
                    mouse_heading: None,
                    headroom: Headroom::new(
                        bench.client,
                        &bench.online.world,
                        &body,
                        None,
                        (false, true)
                    ),
                },
                MotionInput {
                    mode: MovementMode::Forward,
                    speed: 6.0,
                    direction: Vec3::X,
                    turn: 0.0,
                    preserve_facing: false,
                    strafing: None,
                    diagonal: None
                }
            )
            .is_ok()
        );
        let observed = controls.ground.current.unwrap();
        assert!(
            (observed.position.z - 3.0).abs() < 0.00001,
            "new basis reinterpreted an old observation: {:?}",
            observed.position
        );
        if offset > 3.0 {
            assert_eq!(
                (observed.position.x, observed.position.y),
                (previous.position.x, previous.position.y)
            );
            assert_eq!(observed.motion.velocity(), Vec3::ZERO);
        } else {
            assert!(
                observed.motion.feet().x > 0.0,
                "unchanged basis still moves"
            );
        }
    }
}

/// A zone without water.
struct Dry;
impl eq_client_core::movement::Liquids for Dry {
    fn liquid_at(&self, _: Vec3) -> Option<eq_client_core::movement::Liquid> {
        None
    }
    fn passes_through(&self, _: Vec3, _: Vec3, _: eq_client_core::movement::Liquid) -> bool {
        false
    }
    fn segment_known(&self, _: Vec3, _: Vec3) -> bool {
        true
    }
    fn within(&self, _: Vec3, _: Vec3) -> Option<Box<dyn eq_client_core::movement::Liquids>> {
        Some(Box::new(Self))
    }
}

#[test]
fn a_seated_turn_keeps_the_point_the_standing_body_rested_at() {
    for (seated, ordinary) in [(false, false), (true, false), (true, true)] {
        let mut bench = bench();
        bench.collision = bench.collision.with_liquids(Dry);
        if seated {
            let spawn_id = bench.online.world.player().unwrap().spawn_id;
            bench.news([WorldEvent::Posture {
                spawn_id,
                posture: eq_client_core::PostureState::Sitting,
            }]);
        }
        let before = bench.now.checked_sub(Duration::from_millis(16)).unwrap();
        // Where a body sphere rests the feet on a slope: over the face
        // straight under them.
        let rest = Vec3::Y * 0.03;
        let previous = Frame::observed(
            before,
            GroundMotion::new(rest).unwrap(),
            3.0,
            (0.0, 0.0),
            None,
            HeadingUpdate::Rate,
            false,
        )
        .unwrap();
        let mut controls = Controls::default();
        controls.ground.start(SESSION, &previous);
        controls.ground.last_posted = Some(before);
        controls.ground.ordinary = ordinary;
        let body = PlayerBody {
            feet_offset: 3.0,
            height: 6.0,
            size: 6.0,
        };
        let world = &bench.online.world;
        let headroom = Headroom::new(bench.client, world, &body, None, (false, true));
        assert!(
            input(
                &mut controls,
                Context {
                    client: bench.client,
                    online: crate::Online {
                        world: &bench.online.world,
                        regions: &bench.online.regions,
                        enabled: true,
                        server_placement: bench.online.placements.last(&bench.online.world),
                        placement_revision: bench.online.placements.revision()
                    },
                    world: &bench.collision,
                    body: &body,
                    drawn: &bench.drawn,
                    outbox: bench.sender(),
                    now: bench.now,
                    first_span: Duration::from_millis(16),
                    physics: eq_client_core::movement::PROVISIONAL_PHYSICS,
                    against: None,
                    strides: false,
                    mouse_heading: None,
                    headroom,
                },
                MotionInput {
                    mode: MovementMode::Forward,
                    speed: 6.0,
                    direction: Vec3::ZERO,
                    turn: 1.0,
                    preserve_facing: false,
                    strafing: None,
                    diagonal: None
                }
            )
            .is_ok()
        );
        let observed = controls.ground.current.unwrap();
        // The frame this owner holds rests a hair off the session's point,
        // as one started over a body the sphere stood does: a seated turn
        // sends the session's point all the same, and a standing one rests.
        let session = bench.online.world.player().unwrap().position;
        assert_ne!(previous.position.z.to_bits(), session.z.to_bits());
        if seated {
            assert_eq!(
                [
                    observed.position.x,
                    observed.position.y,
                    observed.position.z
                ]
                .map(f32::to_bits),
                [session.x, session.y, session.z].map(f32::to_bits),
            );
        } else {
            assert_ne!(observed.position.z.to_bits(), previous.position.z.to_bits());
        }
        assert_eq!(controls.ground.ordinary, ordinary);
    }
}
