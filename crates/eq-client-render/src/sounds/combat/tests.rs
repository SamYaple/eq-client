use super::*;
use crate::{
    online::{OnlineState, Updates, receive, testing},
    sounds,
};
use bevy::prelude::*;
use eq_client_core::GameDialect;
use eq_client_core::{Death, combat::Animation};
use std::sync::{Arc, Mutex, mpsc};

fn fixture() -> (App, mpsc::Sender<WorldUpdate>) {
    let (tx, rx) = mpsc::channel();
    let mut app = crate::testing::app();
    let mut state = OnlineState::new(true);
    testing::admit(&mut state, 1, testing::player(7));
    let mut npc = testing::pet(9, 7);
    npc.size = 4.0;
    npc.position.x = 10.0;
    let mut observer = testing::pet(11, 0);
    observer.size = 6.0;
    testing::spawns(&mut state, vec![npc, observer]);
    let bank = eq_client_assets::sounds::SoundBank::open(
        &std::env::temp_dir(),
        eq_client_assets::sounds::SoundFiles {
            archive_stem: "synthetic_audio_fixture",
            folders: &[],
            numbers: "unused.txt",
        },
    )
    .unwrap();
    app.insert_resource(state)
        .insert_resource(Updates(Mutex::new(Some(rx))))
        .insert_resource(Sounds {
            bank: Some(Arc::new(Mutex::new(bank))),
            numbers: sounds::SoundNumbers::parse(
                "126^swing.wav\n45^pain.wav\n152^death.wav\n148^heavy.wav\n161^own_death.wav",
            ),
            combat: CombatSounds {
                races: RaceSounds::parse(
                    "75^0^0^0^0^45^45^45^45^0^0^152\n1^0^0^0^0^0^0^0^0^0^0^161",
                ),
                ..default()
            },
            ..default()
        })
        .insert_resource(crate::loading::Loading::waiting_for_gesture(true))
        .init_resource::<Assets<Mesh>>()
        .init_resource::<Assets<bevy::mesh::skinning::SkinnedMeshInverseBindposes>>()
        .init_resource::<Assets<StandardMaterial>>()
        .add_systems(Update, receive);
    (app, tx)
}

fn damage(outcome: DamageOutcome) -> Damage {
    Damage {
        target_id: 9,
        source_id: 7,
        kind: 4,
        spell_id: None,
        outcome,
        push: None,
    }
}

fn death(spawn_id: u32) -> WorldEvent {
    WorldEvent::Death(Death {
        spawn_id,
        killer_id: 7,
        corpse_id: spawn_id,
        bind_zone_id: 0,
        corpse_name: None,
    })
}

#[test]
fn receive_routes_swing_and_pain_to_their_actors_and_death_only_once() {
    let (mut app, tx) = fixture();
    let event = |event| tx.send(WorldUpdate::Game(event)).unwrap();
    for id in [7, 9, 55] {
        event(WorldEvent::Animation(Animation {
            spawn_id: id,
            action: 1,
            speed: 1.0,
        }));
    }
    event(WorldEvent::Damage(damage(DamageOutcome::Miss)));
    event(WorldEvent::Damage(damage(DamageOutcome::Hit(10))));
    event(death(9));
    event(death(9));
    event(death(7));
    app.update();
    let sounds = app.world().resource::<Sounds>();
    let names: Vec<_> = sounds.asked.iter().map(|cue| cue.name.as_str()).collect();
    assert_eq!(
        names,
        [
            "swing.wav",
            "swing.wav",
            "heavy.wav",
            "pain.wav",
            "death.wav",
            "own_death.wav"
        ]
    );
    assert_ne!(sounds.asked[0].at, sounds.asked[1].at);
    assert_eq!(sounds.asked[0].acoustics.far.to_bits(), 72.0_f32.to_bits());
    assert_eq!(sounds.asked[1].acoustics.far.to_bits(), 48.0_f32.to_bits());
    assert_eq!(sounds.asked[0].acoustics.gain.to_bits(), 0.8_f32.to_bits());
}

#[test]
fn reactions_use_the_visible_weapon_models_and_silent_outcomes_stay_silent() {
    let (app, _) = fixture();
    let world = app.world().resource::<OnlineState>().world();
    let mut actor = Voice::get(world, 9, Instant::now()).unwrap();
    let mut combat = CombatSounds::default();
    actor.primary = weapon(1);
    assert_eq!(
        combat.damage(actor, Some(actor), &damage(DamageOutcome::Block)),
        [Some(120), None]
    );
    actor.primary = weapon(61);
    assert_eq!(combat.swing(actor, 2), [Some(150), None]);
    assert_eq!(
        combat.damage(actor, Some(actor), &damage(DamageOutcome::Parry)),
        [Some(132), None]
    );
    actor.secondary = weapon(200);
    assert_eq!(combat.swing(actor, 7), [Some(124), None]);
    for outcome in [
        DamageOutcome::Miss,
        DamageOutcome::Dodge,
        DamageOutcome::Invulnerable,
    ] {
        assert_eq!(
            combat.damage(actor, Some(actor), &damage(outcome)),
            [None; 2]
        );
    }
}

#[test]
fn nearby_bystander_hears_the_living_target_and_unresolved_damage_has_no_body_voice() {
    let (mut app, tx) = fixture();
    for source_id in [11, 99] {
        let hit = Damage {
            source_id,
            ..damage(DamageOutcome::Hit(10))
        };
        tx.send(WorldUpdate::Game(WorldEvent::Damage(hit))).unwrap();
    }
    app.update();
    let sounds = app.world().resource::<Sounds>();
    assert_eq!(
        sounds
            .asked
            .iter()
            .map(|cue| cue.name.as_str())
            .collect::<Vec<_>>(),
        ["heavy.wav", "pain.wav"]
    );
}

#[test]
fn combat_music_and_zone_ambience_do_not_mute_an_admitted_melee_swing() {
    let (mut app, tx) = fixture();
    let mut options = app
        .world_mut()
        .resource_mut::<crate::options::OptionsState>();
    options.options.environment_sounds = false;
    options.options.combat_music = false;
    tx.send(WorldUpdate::Game(WorldEvent::Animation(Animation {
        spawn_id: 7,
        action: 1,
        speed: 1.0,
    })))
    .unwrap();
    app.update();
    assert_eq!(app.world().resource::<Sounds>().asked.len(), 1);
}

#[test]
fn unrelated_client_generations_do_not_use_titanium_combat_tables() {
    for generation in [GameDialect::EqMac, GameDialect::Rof2] {
        let (mut app, tx) = fixture();
        testing::generation(
            &mut app.world_mut().resource_mut::<OnlineState>(),
            generation,
        );
        tx.send(WorldUpdate::Game(WorldEvent::Damage(damage(
            DamageOutcome::Hit(10),
        ))))
        .unwrap();
        app.update();
        assert_eq!(app.world().resource::<Sounds>().asked.len(), 0);
    }
}
