use super::*;
use crate::motion::body_model::{self, Selected};
use crate::{Player, PlayerBody, ViewerConfig, options::OptionsState};
use bevy::ecs::system::RunSystemOnce;
use eq_client_core::{WorldEvent, outfit::Features};
use eq_client_movement::body_model::NativeBody;
use eq_network_game::appearance::{AppearanceChange, Illusion};
use std::time::Duration;

fn scene() -> (World, Entity) {
    let mut ecs = World::new();
    character::testing::stores(&mut ecs);
    ecs.init_resource::<Time>();
    ecs.init_resource::<OptionsState>();
    ecs.insert_resource(ViewerSettings(ViewerConfig {
        eq_directory: Some("synthetic".into()),
        ..Default::default()
    }));
    ecs.init_resource::<NearbyEntities>();
    let model = character::testing::prepared(&mut ecs);
    for race in [1, 2] {
        let name = races::model(race, 0).unwrap();
        for generation in [Generation::Classic, Generation::Luclin] {
            ecs.resource_mut::<NearbyEntities>()
                .models
                .insert((name, generation), Some(model.clone()));
        }
    }
    let mut state = OnlineState::new(true);
    let mut player = testing::player(7);
    player.race = 1;
    player.gender = 0;
    player.size = 6.0;
    testing::enter(&mut state, 11, player, None);
    let mut spawn = testing::pet(9, 0);
    spawn.race = 1;
    spawn.gender = 0;
    spawn.size = 6.0;
    testing::spawns(&mut state, vec![spawn]);
    ecs.insert_resource(state);
    let root = ecs
        .run_system_once(move |mut commands: Commands| {
            let root = commands
                .spawn((
                    Player,
                    PlayerBody {
                        feet_offset: 3.0,
                        size: 6.0,
                        height: 6.0,
                    },
                    Transform::from_xyz(2., 4., 3.),
                    Visibility::Inherited,
                ))
                .id();
            character::spawn(&mut commands, root, model.clone(), 3., 1.);
            root
        })
        .unwrap();
    frame(&mut ecs);
    (ecs, root)
}

fn frame(ecs: &mut World) {
    ecs.resource_mut::<Time>()
        .advance_by(Duration::from_millis(120));
    ecs.run_system_once(reconcile).unwrap();
}
fn send(ecs: &mut World, id: u16, change: AppearanceChange) {
    testing::news(
        &mut ecs.resource_mut::<OnlineState>(),
        [WorldEvent::Appearance {
            spawn_id: id,
            change,
        }],
    );
    frame(ecs);
}
fn illusion() -> AppearanceChange {
    AppearanceChange::Illusion(Illusion {
        race: 2,
        gender: 0,
        size: 8.,
        texture: None,
        helm_texture: None,
        features: Features::default(),
    })
}

fn header(flag: u32) -> eq_client_core::zones::ZoneDescription {
    eq_client_core::zones::ZoneDescription {
        long_name: "Synthetic body fixture".into(),
        zone_type: 0,
        gravity: 0.4,
        safe_point: [0.0; 3],
        max_z: 100.0,
        underworld: -1000.0,
        min_clip: 10.0,
        max_clip: 1000.0,
        experience_multiplier: 1.0,
        weather: [eq_client_core::zones::WeatherOdds::default(); 4],
        music: None,
        sky_lock: None,
        graveyard_minutes: None,
        classic_model_scale_flag: Some(flag),
    }
}

#[test]
fn already_drawn_remote_changes_form_and_size_without_replacing_the_game_spawn() {
    let (mut ecs, _) = scene();
    let id = 9;
    let rendered = |w: &World| w.resource::<NearbyEntities>().rendered[&id];
    let identity = |w: &World| {
        let spawn = w.resource::<OnlineState>().world().spawn(id).unwrap();
        (spawn.revision, spawn.incarnation)
    };
    let before = rendered(&ecs);
    let original = identity(&ecs);
    send(&mut ecs, id, illusion());
    let after = rendered(&ecs);
    assert_ne!(before, after);
    assert_eq!(identity(&ecs), original);
    send(&mut ecs, id, illusion());
    assert_eq!(rendered(&ecs), after);
    let scale = ecs.get::<Transform>(after).unwrap().scale;
    send(&mut ecs, id, AppearanceChange::Size(3.0));
    let shrunk = rendered(&ecs);
    assert!(ecs.get::<Transform>(shrunk).unwrap().scale.x < scale.x);
    send(&mut ecs, id, AppearanceChange::Size(3.0));
    assert_eq!(rendered(&ecs), shrunk);
    assert_eq!(identity(&ecs), original);
}

#[test]
fn already_drawn_player_changes_model_without_replacing_or_scaling_the_movement_root() {
    let (mut ecs, root) = scene();
    let model = |w: &World| w.get::<character::AnimatedCharacter>(root).unwrap().model;
    let original = model(&ecs);
    let placement = *ecs.get::<Transform>(root).unwrap();
    send(&mut ecs, 7, illusion());
    let changed = model(&ecs);
    assert_ne!(original, changed);
    assert!(ecs.get_entity(original).is_err());
    let scale = ecs.get::<Transform>(changed).unwrap().scale;
    send(&mut ecs, 7, AppearanceChange::Size(3.));
    let shrunk = model(&ecs);
    assert!(ecs.get::<Transform>(shrunk).unwrap().scale.x < scale.x);
    send(&mut ecs, 7, AppearanceChange::Size(3.));
    assert_eq!(model(&ecs), shrunk);
    assert_eq!(ecs.get::<Transform>(root), Some(&placement));
    let world = ecs.resource::<OnlineState>().world();
    assert_eq!(world.player().unwrap().race, 1);
    assert_eq!(world.player_form(), Some((2, 0, 3.0)));
}

/// The player's body is read at admission, before the zone's header names its
/// scale, and only the header lets that body move ([`Selected::query`]).
#[test]
fn every_zone_header_scales_the_players_body_even_where_it_repeats_the_last_ones() {
    let (mut ecs, root) = scene();
    for session in [12, 13, 14] {
        let mut player = testing::player(7);
        (player.race, player.gender, player.size) = (1, 0, 6.0);
        let state = &mut ecs.resource_mut::<OnlineState>();
        testing::enter(state, session, player, None);
        let identity = body_model::identity(state.world()).unwrap();
        let radius = eq_client_assets::body::DefinitionRadius::for_testing(12.0);
        let read = NativeBody::read(radius, "", "HUM", identity).unwrap();
        let unscaled = Selected::testing(read, state.world().classic_model_scale_flag());
        assert!(unscaled.dimensions().is_none());
        ecs.entity_mut(root).insert(unscaled);
        ecs.run_system_once(
            |mut commands: Commands, mut nearby: ResMut<NearbyEntities>| {
                nearby.forget(&mut commands);
            },
        )
        .unwrap();
        testing::news(
            &mut ecs.resource_mut::<OnlineState>(),
            [WorldEvent::ZoneDescription(header(0))],
        );
        frame(&mut ecs);
        let body = ecs.get::<Selected>(root).unwrap();
        assert!(body.dimensions().is_some(), "zone {session}");
    }
}

#[test]
fn face_and_wear_updates_restyle_visible_actors_without_reloading_their_rigs() {
    use eq_client_core::outfit::{TextureSlot, WearChange};
    let (mut ecs, own) = scene();
    let remote = ecs.resource::<NearbyEntities>().rendered[&9];
    let before = [own, remote].map(|e| ecs.get::<character::AnimatedCharacter>(e).unwrap().model);
    let mut online = ecs.resource_mut::<OnlineState>();
    for id in [7, 9] {
        testing::news(
            &mut online,
            [
                WorldEvent::FaceChanged {
                    spawn_id: Some(id),
                    features: Features {
                        face: 3,
                        ..Features::default()
                    },
                    eye_colors: None,
                },
                WorldEvent::WearChange(WearChange {
                    spawn_id: id,
                    slot: TextureSlot::Primary,
                    material: 44,
                    tint: None,
                }),
            ],
        );
    }
    frame(&mut ecs);
    assert_eq!(ecs.resource::<NearbyEntities>().rendered[&9], remote);
    assert_eq!(
        [own, remote].map(|e| ecs.get::<character::AnimatedCharacter>(e).unwrap().model),
        before
    );
    let world = ecs.resource::<OnlineState>().world();
    for look in [
        world.player().unwrap().appearance,
        world.spawn(9).unwrap().state.appearance,
    ] {
        assert_eq!(look.face, 3);
        assert_eq!(look.material(TextureSlot::Primary), 44);
    }
}

#[test]
fn titanium_illusion_can_change_race_without_changing_the_current_gender() {
    let (mut ecs, _) = scene();
    let AppearanceChange::Illusion(mut look) = illusion() else {
        unreachable!()
    };
    look.gender = u8::MAX;
    for id in [7, 9] {
        send(&mut ecs, id, AppearanceChange::Illusion(look));
    }
    let world = ecs.resource::<OnlineState>().world();
    assert_eq!(world.player_form(), Some((2, 0, 8.0)));
    let spawn = &world.spawn(9).unwrap().state;
    assert_eq!((spawn.race, spawn.gender), (2, 0));
}
