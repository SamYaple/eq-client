use super::*;
use crate::{character::AnimatedCharacter, online::testing, real_clock::TestNow};
use bevy::ecs::system::RunSystemOnce;
use std::time::Duration;

fn setup() -> (World, Entity, Instant) {
    let (mut world, root) = super::super::actor::tests::scene();
    let mut table = b"EDD\x00110\0".to_vec();
    table.resize(8 + 2 * 416, 0);
    let row = &mut table[8 + 416..];
    row[64..72].copy_from_slice(b"test.tga");
    for (at, value) in [(0x78, -0.25_f32), (0x7c, 0.5), (0x88, 25.0), (0xcc, 1.0)] {
        row[at..at + 4].copy_from_slice(&value.to_le_bytes());
    }
    for at in [0x80, 0x84] {
        row[at..at + 4].copy_from_slice(&1_u32.to_le_bytes());
    }
    world.insert_resource(LevelParticles {
        finished: true,
        catalog: Some(ActorEffects::parse(&table).unwrap()),
        ..Default::default()
    });
    world.insert_resource(TerrainSurface(vec![[
        Vec3::new(-200., -2., -200.),
        Vec3::new(200., -2., -200.),
        Vec3::new(0., -2., 200.),
    ]]));
    world.get_mut::<Transform>(root).unwrap().translation = Vec3::new(25.0, 10.0, 0.0);
    let at = Instant::now();
    world.insert_resource(TestNow(at));
    (world, root, at)
}

fn receive(world: &mut World, id: u16, rows: &[Particle], now: Instant) {
    world.resource_scope(|world, mut level: Mut<LevelParticles>| {
        level.receive(world.resource::<OnlineState>().world(), id, rows, now);
    });
}

fn step(world: &mut World, at: Instant) {
    world
        .resource_mut::<Time>()
        .advance_by(Duration::from_millis(50));
    world.resource_mut::<TestNow>().0 = at;
    world.run_system_once(update).unwrap();
}

fn row(slot: u32, ground: u32) -> Particle {
    Particle {
        effect: 1,
        slot,
        ground,
    }
}
fn latest(world: &World) -> Vec<Vec3> {
    world
        .resource::<LevelParticles>()
        .effects
        .iter()
        .map(|a| {
            a.running
                .as_ref()
                .unwrap()
                .spray
                .particles
                .live
                .last()
                .unwrap()
                .position
        })
        .collect()
}

#[test]
fn level_appearance_follows_the_selected_joint_and_leaves_ground_effects_at_the_first_hit() {
    let (mut world, root, at) = setup();
    let rig = world.get::<AnimatedCharacter>(root).unwrap();
    let chest = rig.bone_entity(rig.asset.spell_point(1).unwrap()).unwrap();
    let head = rig.bone_entity(rig.asset.spell_point(2).unwrap()).unwrap();
    assert_ne!(chest, head);
    receive(&mut world, 12, &[row(1, 256), row(2, 0), row(2, 257)], at);
    step(&mut world, at);
    let first = latest(&world);
    assert_eq!(first.len(), 3);
    assert_eq!(first[2].y.to_bits(), (-1.95_f32).to_bits());
    world.get_mut::<Transform>(head).unwrap().translation += Vec3::Y * 4.0;
    world.get_mut::<Transform>(root).unwrap().translation += Vec3::X * 8.0;
    step(&mut world, at + Duration::from_millis(100));
    let second = latest(&world);
    assert!((second[0] - first[0]).abs_diff_eq(Vec3::X * 8.0, 0.001));
    assert!((second[1] - first[1]).distance(Vec3::X * 8.0) > 1.0);
    assert_eq!(first[2], second[2]);
    let meshes: Vec<_> = world
        .resource::<LevelParticles>()
        .effects
        .iter()
        .map(|e| {
            e.running
                .as_ref()
                .unwrap()
                .spray
                .drawn
                .as_ref()
                .unwrap()
                .entity
        })
        .collect();
    step(&mut world, at + Duration::from_secs(1));
    assert_eq!(world.resource::<LevelParticles>().effects.len(), 0);
    assert!(meshes.iter().all(|id| world.get_entity(*id).is_err()));
}

#[test]
fn level_appearance_skips_unknown_actors_slots_rows_and_detaches_on_readmission() {
    let (mut world, _, at) = setup();
    receive(&mut world, 500, &[row(1, 0)], at);
    receive(
        &mut world,
        12,
        &[
            row(10, 0),
            row(7, 0),
            Particle {
                effect: 0,
                ..row(0, 0)
            },
            Particle {
                effect: 99,
                ..row(0, 0)
            },
            row(0, 0),
            row(1, 0),
        ],
        at,
    );
    step(&mut world, at);
    let level = world.resource::<LevelParticles>();
    assert_eq!(level.effects.len(), 1);
    let entity = level.effects[0]
        .running
        .as_ref()
        .unwrap()
        .spray
        .drawn
        .as_ref()
        .unwrap()
        .entity;
    testing::admit(
        &mut world.resource_mut::<OnlineState>(),
        8,
        testing::player(12),
    );
    step(&mut world, at + Duration::from_millis(50));
    assert_eq!(world.resource::<LevelParticles>().effects.len(), 0);
    assert!(world.get_entity(entity).is_err());
}

#[test]
fn level_appearance_uses_only_a_downward_hit_within_the_native_sweep() {
    let origin = Vec3::new(8., 10., 12.);
    assert_eq!(ground_position(origin, Some(11.)), None);
    assert_eq!(ground_position(origin, Some(-991.)), None);
    assert_eq!(ground_position(origin, None), None);
    assert_eq!(
        ground_position(origin, Some(-990.)),
        Some(Vec3::new(8., -989.95, 12.))
    );
}

#[test]
fn level_appearance_is_not_replayed_into_a_replacement_scene_with_the_same_ids() {
    let (mut world, _, at) = setup();
    receive(&mut world, 12, &[row(1, 0)], at);
    step(&mut world, at);
    let entity = world.resource::<LevelParticles>().effects[0]
        .running
        .as_ref()
        .unwrap()
        .spray
        .drawn
        .as_ref()
        .unwrap()
        .entity;
    testing::news(
        &mut world.resource_mut::<OnlineState>(),
        [eq_client_core::WorldEvent::Entered {
            capabilities: Vec::new(),
            choices: Vec::new(),
            session_id: 7,
            zone: "qeynos".into(),
            player: Box::new(testing::player(12)),
            far_clip: None,
            server: eq_client_core::server_rules::Server::EqEmu,
            zone_id: 1,
        }],
    );
    testing::connect(&mut world.resource_mut::<OnlineState>(), true);
    step(&mut world, at + Duration::from_millis(50));
    assert_eq!(world.resource::<LevelParticles>().effects.len(), 0);
    assert!(world.get_entity(entity).is_err());
}

#[test]
fn level_appearance_admitted_before_connected_waits_for_the_rig_without_restarting_its_clock() {
    let (mut world, root, at) = setup();
    let mut state = OnlineState::new(true);
    testing::news(
        &mut state,
        [eq_client_core::WorldEvent::Entered {
            capabilities: Vec::new(),
            choices: Vec::new(),
            session_id: 7,
            zone: "qeytoqrg".into(),
            player: Box::new(testing::player(12)),
            far_clip: None,
            server: eq_client_core::server_rules::Server::EqEmu,
            zone_id: 0,
        }],
    );
    world.insert_resource(state);
    assert!(!world.resource::<OnlineState>().world().connected());
    world.entity_mut(root).remove::<crate::Player>();
    receive(&mut world, 12, &[row(1, 0)], at);
    step(&mut world, at);
    testing::connect(&mut world.resource_mut::<OnlineState>(), true);
    step(&mut world, at + Duration::from_millis(25));
    assert_eq!(world.resource::<LevelParticles>().effects.len(), 1);
    assert_eq!(
        world.resource::<LevelParticles>().effects[0]
            .running
            .as_ref()
            .unwrap()
            .spray
            .particles
            .len(),
        0
    );
    world.entity_mut(root).insert(crate::Player);
    step(&mut world, at + Duration::from_millis(50));
    assert_eq!(latest(&world).len(), 1);

    // A second request never gets its render rig during the birth window.
    let later = at + Duration::from_secs(1);
    step(&mut world, later);
    receive(&mut world, 12, &[row(1, 0)], later);
    world.entity_mut(root).remove::<crate::Player>();
    step(&mut world, later + Duration::from_millis(40));
    step(&mut world, later + Duration::from_millis(260));
    world.entity_mut(root).insert(crate::Player);
    step(&mut world, later + Duration::from_millis(300));
    assert_eq!(world.resource::<LevelParticles>().effects.len(), 0);
}
#[test]
fn spawn_effect_trace_distinguishes_visible_mesh_from_absent_actor_definition() {
    let (mut world, _, at) = setup();
    let text = super::super::trace::capture("level", || {
        receive(
            &mut world,
            12,
            &[
                row(1, 0),
                Particle {
                    effect: 77,
                    ..row(1, 0)
                },
            ],
            at,
        );
        step(&mut world, at);
        step(&mut world, at + Duration::from_millis(50));
    });
    assert!(text.contains("effect=77 decision=\"missing_emitter\""));
    assert_eq!(text.matches("decision=\"mesh_visible\"").count(), 1);
}
