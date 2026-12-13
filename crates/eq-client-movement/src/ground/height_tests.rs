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
        false,
        HeadingUpdate::Rate,
        false,
    )
    .unwrap()
}

#[test]
fn resting_floor_round_trips_keep_the_accepted_height_without_reporting() {
    let bench = bench();
    let accepted = bench.world.player().unwrap().position;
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
            control.report(&bench.world, bench.sender(), now).unwrap(),
            None
        );
    }
}

#[test]
fn translation_turn_input_velocity_and_real_height_changes_still_report() {
    let bench = bench();
    let accepted = bench.world.player().unwrap().position;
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
            control.report(&bench.world, bench.sender(), now).unwrap(),
            Some(now)
        );
    }
}

#[test]
fn gaining_and_leaving_support_at_the_same_pose_each_report() {
    let bench = bench();
    let accepted = bench.world.player().unwrap().position;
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
        control.report(&bench.world, bench.sender(), now).unwrap(),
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
        control.report(&bench.world, bench.sender(), now).unwrap(),
        None
    );
    let now = now + Duration::from_millis(50);
    let ashore = rest(now, accepted.z);
    control.observe(Some(&ashore));
    assert_eq!(
        control.report(&bench.world, bench.sender(), now).unwrap(),
        Some(now)
    );
}

#[test]
fn unconfirmed_motion_cannot_supply_a_new_resting_height() {
    let bench = bench();
    let accepted = bench.world.player().unwrap().position;
    let mut control = Control::default();
    control.start_at(SESSION, &rest(bench.now, accepted.z), accepted);
    let now = bench.now + Duration::from_millis(50);
    let mut moving = rest(now, accepted.z);
    moving.position.x += 1.;
    control.observe(Some(&moving));
    assert_eq!(
        control.report(&bench.world, bench.sender(), now).unwrap(),
        Some(now)
    );
    let now = now + Duration::from_millis(50);
    let returned = rest(now, accepted.z.next_up());
    control.observe(Some(&returned));
    assert_eq!(control.current.unwrap().position, returned.position);
    assert_eq!(
        control.report(&bench.world, bench.sender(), now).unwrap(),
        Some(now)
    );
}

#[test]
fn a_real_floor_correction_reports_once_even_when_its_receipt_follows_the_next_frame() {
    let bench = bench();
    let at = bench.world.player().unwrap().position;
    let mut control = Control::default();
    control.start_at(SESSION, &rest(bench.now, at.z), at);
    let sent = bench.now + Duration::from_millis(50);
    let floor = rest(sent, at.z - 0.125);
    control.observe(Some(&floor));
    assert_eq!(
        control.report(&bench.world, bench.sender(), sent).unwrap(),
        Some(sent)
    );
    let next = sent + Duration::from_millis(16);
    let idle = rest(next, floor.position.z.next_up());
    control.observe(Some(&idle));
    assert_eq!(control.current.unwrap().position, idle.position);
    assert!(control.reconcile(Some(SESSION), sent, floor.position, false, next));
    assert_eq!(control.current.unwrap().position, floor.position);
    assert_eq!(
        control.report(&bench.world, bench.sender(), next).unwrap(),
        None
    );
}
