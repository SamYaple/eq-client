//! Installed sail-area probes use the stopped carrier pose. Distances and
//! contacts describe this static scene; the actor's live pose is unobserved.
use super::*;
use eq_client_assets::ui::InstalledClient;
use eq_client_core::movement::{
    AirborneController, CollisionInstance, CollisionMesh, CollisionWorld, VerticalPhysics,
};

pub(super) const HUMAN: PlayerBody = PlayerBody {
    feet_offset: 3.75,
    height: 6.0,
    size: 6.0,
};

fn position(x: f32, y: f32, z: f32) -> Vec3 {
    Vec3::from_array(eq_client_core::render_position(
        eq_client_core::WorldPosition {
            x,
            y,
            z,
            heading: 0.0,
        },
    ))
}

pub(crate) fn ship() -> (CollisionWorld, CollisionWorld) {
    let install = PathBuf::from(std::env::var("EQ_PROBE_INSTALL").unwrap());
    let zone = eq_client_assets::load_zone(&install, "erudsxing").unwrap();
    let terrain = build_collision(&zone).unwrap();
    let tag = eq_client_core::races::carrier_actor(72, 2).unwrap();
    let actor = eq_client_assets::actors::load_installed_actor(&install, "erudsxing", tag).unwrap();
    let drawn = crate::entities::Drawn::by(InstalledClient::Titanium, None, (72, 2, 0.0));
    let mesh =
        CollisionMesh::new(actor.model.collision.iter().map(|triangle| {
            triangle.map(|point| (Vec3::from_array(point) * drawn.scale).to_array())
        }))
        .unwrap();
    let mut boarded = terrain.clone();
    let instance = CollisionInstance::new(
        std::sync::Arc::new(mesh),
        position(612.0, -1781.0, -17.25),
        Quat::from_rotation_y(eq_client_core::static_yaw(0.0)),
    )
    .unwrap()
    .with_spawn_kind(eq_client_core::SpawnKind::Npc);
    boarded.set_spawn_instances(vec![(96, instance)]);
    (terrain, boarded)
}

pub(super) fn physics() -> VerticalPhysics {
    motion::walking(
        motion::physics(InstalledClient::Titanium, None),
        InstalledClient::Titanium,
        &HUMAN,
        1,
        (true, false),
    )
}

fn travel(
    world: &CollisionWorld,
    feet: Vec3,
    forward: Vec3,
    jump: bool,
    frames: usize,
) -> (Vec3, usize) {
    let physics = physics();
    let mut air = AirborneController::default();
    let mut at = feet;
    let mut airborne_stalls = 0;
    for frame in 0..frames {
        let next = motion::fall_step_with_water(
            &mut air,
            world,
            physics,
            Some(physics.reach()),
            at,
            forward,
            0.05,
            HUMAN.height,
            jump && frame == 0,
            true,
        );
        let planar = (next - at).with_y(0.0).length();
        if planar < 0.01 && world.support(at).is_none() && air.drift().length() > 1.0 {
            airborne_stalls += 1;
        }
        if frame == 0 || planar < 0.01 || frame + 1 == frames {
            let geometric_contact = world.first_contact(at, forward, HUMAN.height);
            let probe = at + forward;
            println!(
                "frame={frame} feet={:?} next={:?} support={:?} ahead_climb={:?} ahead_body={:?} overhead={:?} raw_contact={geometric_contact:?}",
                eq_client_core::axes::to_world(at),
                eq_client_core::axes::to_world(next),
                world.support(at),
                world.spawn_floor(probe, physics.climb, physics.ground_tolerance),
                world.ground(probe, HUMAN.height, 0.0),
                world.ray_distance(probe + Vec3::Y * HUMAN.feet_offset, Vec3::Y, HUMAN.height),
            );
        }
        at = next;
    }
    (at, airborne_stalls)
}

fn deck(world: &CollisionWorld, x: f32, y: f32) -> Vec3 {
    let at = position(x, y, 5.03);
    let (owner, floor) = world
        .spawn_floor(at, 2.0, 2.0)
        .expect("carrier deck at recorded start");
    assert_eq!(owner, 96);
    at.with_y(floor)
}

#[test]
#[ignore = "requires EQ_PROBE_INSTALL"]
fn a_running_jump_continues_across_the_forward_rigging() {
    let (_, ship) = ship();
    let world = ship.with_titanium_walking(HUMAN.feet_offset);
    let start = deck(&world, 611.2, -1709.9);
    let north = Vec3::from_array(eq_client_core::render_vector([0.0, 1.0, 0.0]));
    let (end, stalls) = travel(&world, start, north * 1.6, true, 12);
    // An eventual landing on deck can conceal several blocked airborne frames.
    assert_eq!(
        stalls, 0,
        "the carrier arrested the rider's horizontal jump momentum"
    );
    // The reported trap is 8.7 units ahead. Stay over the same ship.
    assert!(
        (end - start).dot(north) > 10.0,
        "end={:?}",
        eq_client_core::axes::to_world(end)
    );
}

#[test]
#[ignore = "requires EQ_PROBE_INSTALL"]
fn trace_grounded_steps_aft_through_the_reported_stall() {
    let (_, ship) = ship();
    let world = ship.with_titanium_walking(HUMAN.feet_offset);
    let start = deck(&world, 611.2, -1781.0);
    let aft = Vec3::from_array(eq_client_core::render_vector([0.0, -1.0, 0.0]));
    let (end, _) = travel(&world, start, aft * 0.64, false, 32);
    println!("aft progress {}", (end - start).dot(aft));
    assert_eq!(world.ground_spawn(end, 0.01, 0.05), Some(96));

    // Sample the independent posture gate at the same deck positions, even
    // beyond the point where the ordinary body stride stops. These are
    // disposable geometry probes, without sending a move or changing posture.
    let client = InstalledClient::Titanium;
    let stand = HUMAN.feet_offset;
    let probe = eq_client_movement::stance::headroom_dimensions(client, stand);
    for ducked in [false, true] {
        let mut feet = start;
        let mut refusal = None;
        for _ in 0..32 {
            let next = feet + aft * 0.64;
            let (id, height) = world.spawn_floor(next, 0.5, 0.5).expect("aft deck");
            assert_eq!(id, 96);
            let next = next.with_y(height);
            refusal = eq_client_movement::headroom::refused_probe(
                client,
                &world,
                (&HUMAN, stand),
                (feet, next),
                (ducked, false),
                (probe, 0.0, 0.05),
            );
            if refusal.is_some() {
                break;
            }
            feet = next;
        }
        println!(
            "aft ducked={ducked} last_clear={:?} first_refusal={refusal:?}",
            eq_client_core::axes::to_world(feet)
        );
    }
}

#[test]
#[ignore = "requires EQ_PROBE_INSTALL"]
fn a_rider_dropped_over_a_sail_lands_on_its_authored_surface() {
    let install = PathBuf::from(std::env::var("EQ_PROBE_INSTALL").unwrap());
    let actor =
        eq_client_assets::actors::load_installed_actor(&install, "erudsxing", "PRE").unwrap();
    let (_, ship) = ship();
    let world = ship.with_titanium_walking(HUMAN.feet_offset);
    let draw = crate::entities::Drawn::by(InstalledClient::Titanium, None, (72, 2, 0.0));
    let base = position(612.0, -1781.0, -17.25);
    let sail = actor.model.primitives.iter().filter(|part| {
        part.texture
            .is_some_and(|i| actor.textures[i].name.eq_ignore_ascii_case("PRECH0002.BMP"))
    });
    for part in sail {
        for &[i, j, k] in part.indices.as_chunks::<3>().0 {
            let points = [i, j, k].map(|i| part.positions[i as usize]);
            // A drawn triangle qualifies only if its three points also
            // belong to one authored collision face.
            if !actor
                .model
                .collision
                .iter()
                .any(|face| points.iter().all(|p| face.contains(p)))
            {
                continue;
            }
            let [a, b, c] = points.map(|p| base + Vec3::from_array(p) * draw.scale);
            let centre = (a + b + c) / 3.0;
            let start = centre + Vec3::Y * 8.0;
            // The sail must be the first centre-ray floor under the drop,
            // without a different part of the ship above it.
            let Some(floor) = world.ground(start, 0.0, 9.0) else {
                continue;
            };
            if (centre.y - floor).abs() > 0.01 {
                continue;
            }
            let Some((96, support)) = world.spawn_floor(start, 0.0, 9.0) else {
                continue;
            };
            let mut air = AirborneController::default();
            let mut feet = start;
            for _ in 0..80 {
                feet = air.step(
                    &world,
                    feet,
                    physics(),
                    eq_client_core::movement::MotionStep {
                        horizontal: Vec3::ZERO,
                        jump: false,
                        seconds: 0.05,
                        height: HUMAN.height,
                    },
                );
            }
            println!(
                "sail centre={:?} support={support} end={:?}",
                eq_client_core::axes::to_world(centre),
                eq_client_core::axes::to_world(feet)
            );
            assert!(
                (support - feet.y).abs() < 0.05,
                "expected sail support at {support}, got {feet:?}"
            );
            assert_eq!(world.ground_spawn(feet, 0.01, 0.05), Some(96));
            assert!(air.take_landing().is_some());
            return;
        }
    }
    panic!("the installed ship has no qualified unobstructed sail floor sample");
}
