//! Received remote positions through the actual presentation system. No game,
//! renderer, local-player physics or transport is driven by this fixture.
use super::*;
use eq_client_assets::ui::InstalledClient;
use eq_client_core::{WorldEvent, WorldPosition, outfit::FlyMode};
use std::time::Duration;

const FEET: f32 = 3.75;

fn scene(client: InstalledClient, mode: FlyMode, kind: SpawnKind, race: u32) -> (App, Entity) {
    let mut remote = testing::pet(5, 0);
    remote.pet_owner = None;
    remote.kind = kind;
    remote.race = race;
    remote.size = 6.;
    remote.position.z = FEET;
    remote.appearance.fly_mode = mode;
    let (mut app, entity) = spawn_scene(client, remote);
    frame(&mut app);
    (app, entity)
}

fn spawn_scene(client: InstalledClient, remote: eq_client_core::SpawnState) -> (App, Entity) {
    let mut online = OnlineState::new(true);
    testing::admit(&mut online, 1, testing::player(7));
    testing::spawns(&mut online, vec![remote]);
    let floor = eq_client_core::movement::CollisionWorld::new([
        [[-500., 0., -500.], [500., 0., 500.], [500., 0., -500.]],
        [[-500., 0., -500.], [-500., 0., 500.], [500., 0., 500.]],
    ])
    .unwrap();
    let config = crate::ViewerConfig {
        installed_client: client,
        ..default()
    };
    let mut app = App::new();
    app.insert_resource(online)
        .insert_resource(crate::Collision(Some(floor)))
        .insert_resource(crate::ViewerSettings(config))
        .init_resource::<Time>()
        .add_systems(Update, interpolate);
    let entity = app
        .world_mut()
        .spawn((RemoteEntity::new(5, Some(FEET), 6.), Transform::default()))
        .id();
    (app, entity)
}

/// A fresh spawn batch contains the server's original elevation and movement
/// mode. No death or follow-up position arrives to initialize its draw state.
fn zone_entry_spawn(kind: u8, mode: u8, z: u16) -> eq_client_core::SpawnState {
    let mut record = [0u8; 385];
    record[7..14].copy_from_slice(b"Example");
    record[75..79].copy_from_slice(&6.0f32.to_le_bytes());
    record[83] = kind;
    record[102..106].copy_from_slice(&(u32::from(z) * 8).to_le_bytes());
    record[284..288].copy_from_slice(&1u32.to_le_bytes());
    record[333] = mode;
    record[340..344].copy_from_slice(&5u32.to_le_bytes());
    eq_network_game::world::titanium_spawns(&record)
        .unwrap()
        .spawns
        .remove(0)
}

#[test]
fn zone_entry_corpses_settle_from_the_server_height_without_a_death_or_move() {
    for (kind, mode) in [(2, 0), (2, 3), (3, 0), (3, 3)] {
        let spawn = zone_entry_spawn(kind, mode, 117);
        let received = spawn.position;
        let (mut app, entity) = spawn_scene(InstalledClient::Titanium, spawn);
        for _ in 0..300 {
            frame(&mut app);
        }
        assert!(
            height(&app, entity).abs() < 0.001,
            "kind {kind} mode {mode}: {}",
            height(&app, entity)
        );
        assert_eq!(
            app.world()
                .resource::<OnlineState>()
                .world()
                .spawn(5)
                .unwrap()
                .state
                .position,
            received
        );
    }
}

#[test]
fn a_zone_entry_corpse_lands_on_the_first_solid_level_below_its_report() {
    // Run the decoded spawn and its soles calculation without an app or scene.
    let floors = [0., 60.].map(|y| [[-5., y, -5.], [0., y, 5.], [5., y, -5.]]);
    let world = eq_client_core::movement::CollisionWorld::new(floors).unwrap();
    let spawn = zone_entry_spawn(3, 3, 117);
    let soles = Vec3::Y * (spawn.position.z - FEET);
    let speed = rise(eq_client_core::GameDialect::Titanium, &spawn, Some(4));
    let mut drawn = eq_client_core::reported_soles(&world, soles, FEET, speed);
    let physics = eq_client_core::CarriedFall {
        gravity: 0.4,
        kept: 0.99,
        underworld: None,
    };
    for _ in 0..120 {
        drawn = eq_client_core::carried_soles(&world, Some(drawn), soles, FEET, physics, 1.);
    }
    assert!((drawn.height - 60.).abs() < 0.001);
}

fn immerse(app: &mut App) {
    use eq_client_core::movement::{Liquid, Liquids};
    struct Water;
    impl Liquids for Water {
        fn liquid_at(&self, _: Vec3) -> Option<Liquid> {
            Some(Liquid::Water)
        }
        fn passes_through(&self, _: Vec3, _: Vec3, liquid: Liquid) -> bool {
            liquid == Liquid::Water
        }
        fn within(&self, _: Vec3, _: Vec3) -> Option<Box<dyn Liquids>> {
            Some(Box::new(Self))
        }
    }

    let mut collision = app.world_mut().resource_mut::<crate::Collision>();
    collision.0 = collision.0.take().map(|world| world.with_liquids(Water));
}

#[test]
fn zone_entry_corpse_water_and_explicit_flight_keep_the_reported_height() {
    for (mode, submerged) in [(3, true), (1, false), (2, false), (255, false)] {
        let spawn = zone_entry_spawn(2, mode, 39);
        let (mut app, entity) = spawn_scene(InstalledClient::Titanium, spawn);
        if submerged {
            immerse(&mut app);
        }
        for _ in 0..300 {
            frame(&mut app);
        }
        assert!((height(&app, entity) - (39. - FEET)).abs() < 0.001);
    }
}

fn frame(app: &mut App) {
    app.world_mut()
        .resource_mut::<Time>()
        .advance_by(Duration::from_secs_f32(1. / 60.));
    app.update();
}

fn position(app: &mut App, x: f32, height: f32) {
    testing::news(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        [WorldEvent::Position {
            spawn_id: 5,
            position: WorldPosition {
                x,
                z: height + FEET,
                ..WorldPosition::default()
            },
            velocity: [0.; 3],
            forward: 0.,
            turn: 0.0,
        }],
    );
    frame(app);
}

fn height(app: &App, entity: Entity) -> f32 {
    app.world().get::<Transform>(entity).unwrap().translation.y - FEET
}

#[test]
fn a_remote_player_teleported_high_with_zero_speed_falls_before_another_report() {
    let (mut app, entity) = scene(
        InstalledClient::Titanium,
        FlyMode::Off,
        SpawnKind::Player,
        1,
    );
    let before = app
        .world()
        .resource::<OnlineState>()
        .world()
        .player()
        .unwrap()
        .clone();
    position(&mut app, 0., 40.);
    for _ in 0..30 {
        frame(&mut app);
    }
    assert!(
        height(&app, entity) < 35.,
        "zero-speed report still hangs at {}",
        height(&app, entity)
    );
    for _ in 0..120 {
        frame(&mut app);
    }
    assert!(height(&app, entity).abs() < 0.001);
    let world = app.world().resource::<OnlineState>().world();
    assert!(
        (world.spawn(5).unwrap().state.position.z - (FEET + 40.)).abs() < 0.001,
        "drawn gravity cannot rewrite the received position"
    );
    assert_eq!(
        world.player().unwrap(),
        &before,
        "remote presentation cannot move the local player"
    );
}

#[test]
fn a_remote_player_corpse_settles_below_its_received_position() {
    let (mut app, entity) = scene(
        InstalledClient::Titanium,
        FlyMode::Off,
        SpawnKind::Player,
        1,
    );
    position(&mut app, 0., 140.);
    let death = WorldEvent::Death(eq_client_core::Death {
        spawn_id: 5,
        killer_id: 0,
        corpse_id: 5,
        bind_zone_id: 0,
        corpse_name: None,
    });
    let placed = WorldEvent::BecameCorpse {
        spawn_id: 5,
        position: [7., 0., 90. + FEET],
    };
    testing::news(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        [death, placed],
    );
    for _ in 0..300 {
        frame(&mut app);
    }
    assert!(height(&app, entity).abs() < 0.001);
    let state = app.world().resource::<OnlineState>().world();
    let corpse = state.spawn(5).unwrap();
    assert_eq!(corpse.state.kind, SpawnKind::PlayerCorpse);
    assert_eq!(corpse.state.position.z.to_bits(), (90. + FEET).to_bits());
}

#[test]
fn zero_speed_keeps_legitimate_fly_modes_and_existing_nonplayer_policy() {
    for mode in [
        FlyMode::Flying,
        FlyMode::Levitating,
        FlyMode::Water,
        FlyMode::Floating,
        FlyMode::LevitatingWhileRunning,
        FlyMode::Other(9),
    ] {
        let (mut app, entity) = scene(InstalledClient::Titanium, mode, SpawnKind::Player, 1);
        position(&mut app, 0., 40.);
        for _ in 0..120 {
            frame(&mut app);
        }
        assert!((height(&app, entity) - 40.).abs() < 0.001, "{mode:?}");
    }
    for (client, kind, race) in [
        (InstalledClient::Titanium, SpawnKind::Npc, 1),
        (InstalledClient::Titanium, SpawnKind::Player, 72),
        (InstalledClient::Titanium, SpawnKind::Player, 73),
        (InstalledClient::Titanium, SpawnKind::Player, 141),
        (InstalledClient::Titanium, SpawnKind::Player, 404),
        (InstalledClient::EqMac, SpawnKind::Player, 1),
        (InstalledClient::Rof2, SpawnKind::Player, 1),
    ] {
        let (mut app, entity) = scene(client, FlyMode::Off, kind, race);
        position(&mut app, 0., 40.);
        for _ in 0..120 {
            frame(&mut app);
        }
        assert!(
            (height(&app, entity) - 40.).abs() < 0.001,
            "{client:?} {kind:?} race={race}"
        );
    }
}

#[test]
fn zero_speed_keeps_the_known_zone_gravity_exception_on_its_existing_path() {
    let mut remote = testing::pet(5, 0);
    remote.kind = SpawnKind::Player;
    remote.race = 1;
    remote.velocity = [0.; 3];
    assert_eq!(
        rise(eq_client_core::GameDialect::Titanium, &remote, Some(0x47)),
        None
    );
    assert_eq!(
        rise(eq_client_core::GameDialect::Titanium, &remote, Some(0)),
        Some(0.)
    );
}

#[test]
fn flight_appearance_stops_a_zero_speed_fall_without_replaying_the_position() {
    use eq_network_game::appearance::AppearanceChange;
    for mode in [FlyMode::Flying, FlyMode::Levitating] {
        let (mut app, entity) = scene(
            InstalledClient::Titanium,
            FlyMode::Off,
            SpawnKind::Player,
            1,
        );
        position(&mut app, 0., 40.);
        for _ in 0..20 {
            frame(&mut app);
        }
        let before = height(&app, entity);
        assert!(before < 38.);
        let reported = app
            .world()
            .resource::<OnlineState>()
            .world()
            .spawn(5)
            .unwrap()
            .reported;
        let appearance = |app: &mut App, mode| {
            testing::news(
                &mut app.world_mut().resource_mut::<OnlineState>(),
                [WorldEvent::Appearance {
                    spawn_id: 5,
                    change: AppearanceChange::FlyMode(mode),
                }],
            );
            frame(app);
        };
        appearance(&mut app, mode);
        for _ in 0..120 {
            frame(&mut app);
            assert!((height(&app, entity) - before).abs() < 0.001, "{mode:?}");
        }
        assert_eq!(
            app.world()
                .resource::<OnlineState>()
                .world()
                .spawn(5)
                .unwrap()
                .reported,
            reported
        );
        appearance(&mut app, FlyMode::Off);
        assert!(height(&app, entity) <= before + 0.001);
        for _ in 0..30 {
            frame(&mut app);
        }
        assert!(height(&app, entity) < before - 1.);
    }
}

#[test]
fn a_new_remote_position_replaces_the_old_fall_and_a_landing_stays_put() {
    let (mut app, entity) = scene(
        InstalledClient::Titanium,
        FlyMode::Off,
        SpawnKind::Player,
        1,
    );
    position(&mut app, 0., 40.);
    for _ in 0..20 {
        frame(&mut app);
    }
    position(&mut app, 200., 20.);
    let soles = app
        .world()
        .get::<RemoteEntity>(entity)
        .unwrap()
        .soles
        .unwrap();
    assert!((soles.height - 20.).abs() < 0.001);
    assert_eq!(soles.fall, Some(0.));
    for _ in 0..30 {
        frame(&mut app);
    }
    assert!(height(&app, entity) < 18.);
    position(&mut app, 200., 0.);
    for _ in 0..120 {
        frame(&mut app);
    }
    assert!(height(&app, entity).abs() < 0.001);
    let transform = app.world().get::<Transform>(entity).unwrap();
    assert!(transform.translation.abs_diff_eq(
        Vec3::from_array(render_position(WorldPosition {
            x: 200.,
            z: FEET,
            ..WorldPosition::default()
        })),
        0.001
    ));
}

fn death() -> WorldEvent {
    WorldEvent::Death(eq_client_core::Death {
        spawn_id: 5,
        killer_id: 0,
        corpse_id: 5,
        bind_zone_id: 0,
        corpse_name: None,
    })
}

#[test]
fn witnessed_flying_npc_corpses_settle_without_rewriting_the_stored_position() {
    for race in [34, 109] {
        for mode in [FlyMode::Flying, FlyMode::Levitating] {
            for placement_first in [false, true] {
                let (mut app, entity) =
                    scene(InstalledClient::Titanium, mode, SpawnKind::Npc, race);
                position(&mut app, 0., 40.);
                for _ in 0..30 {
                    frame(&mut app);
                }
                assert!(
                    (height(&app, entity) - 40.).abs() < 0.001,
                    "living {race} {mode:?}"
                );
                let before = app
                    .world()
                    .resource::<OnlineState>()
                    .world()
                    .player()
                    .cloned();
                let placed = WorldEvent::BecameCorpse {
                    spawn_id: 5,
                    position: [7., 0., 90. + FEET],
                };
                let events = if placement_first {
                    [placed, death()]
                } else {
                    [death(), placed]
                };
                testing::news(&mut app.world_mut().resource_mut::<OnlineState>(), events);
                for _ in 0..300 {
                    frame(&mut app);
                }
                assert!(
                    height(&app, entity).abs() < 0.001,
                    "{race} {mode:?} placement_first={placement_first}: {}",
                    height(&app, entity)
                );
                let world = app.world().resource::<OnlineState>().world();
                let corpse = world.spawn(5).unwrap();
                assert_eq!(corpse.state.kind, SpawnKind::NpcCorpse);
                assert_eq!(corpse.state.appearance.fly_mode, FlyMode::Off);
                assert_eq!(corpse.state.position.z.to_bits(), (90. + FEET).to_bits());
                assert_eq!(world.player(), before.as_ref());
            }
        }
    }
}

#[test]
fn a_later_corpse_flight_update_survives_duplicate_death_and_stops_the_fall() {
    use eq_network_game::appearance::AppearanceChange;
    let (mut app, entity) = scene(
        InstalledClient::Titanium,
        FlyMode::Flying,
        SpawnKind::Npc,
        34,
    );
    position(&mut app, 0., 40.);
    testing::news(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        [death()],
    );
    for _ in 0..20 {
        frame(&mut app);
    }
    let before = height(&app, entity);
    assert!(
        before < 38.,
        "the witnessed corpse must actually start falling: {before}"
    );
    testing::news(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        [WorldEvent::Appearance {
            spawn_id: 5,
            change: AppearanceChange::FlyMode(FlyMode::Flying),
        }],
    );
    frame(&mut app);
    testing::news(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        [death()],
    );
    for _ in 0..120 {
        frame(&mut app);
        assert!((height(&app, entity) - before).abs() < 0.001);
    }
    assert_eq!(
        app.world()
            .resource::<OnlineState>()
            .world()
            .spawn(5)
            .unwrap()
            .state
            .appearance
            .fly_mode,
        FlyMode::Flying
    );
}

#[test]
fn witnessed_death_keeps_liquid_and_existing_gravity_exclusions() {
    for (race, submerged) in [
        (34, true),
        (72, false),
        (73, false),
        (141, false),
        (404, false),
    ] {
        let (mut app, entity) = scene(
            InstalledClient::Titanium,
            FlyMode::Flying,
            SpawnKind::Npc,
            race,
        );
        position(&mut app, 0., 40.);
        if submerged {
            immerse(&mut app);
        }
        testing::news(
            &mut app.world_mut().resource_mut::<OnlineState>(),
            [death()],
        );
        for _ in 0..300 {
            frame(&mut app);
        }
        let world = app.world().resource::<OnlineState>().world();
        let corpse = &world.spawn(5).unwrap().state;
        assert_eq!(corpse.appearance.fly_mode, FlyMode::Off);
        assert!(
            (height(&app, entity) - 40.).abs() < 0.001,
            "race={race} submerged={submerged}"
        );
        assert_eq!(
            rise(eq_client_core::GameDialect::Titanium, corpse, Some(0x47)),
            None
        );
    }
}
