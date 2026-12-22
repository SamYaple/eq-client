#[test]
fn per_spawn_details_are_debug_and_object_answers_keep_the_actual_core_flag() {
    let mut state = ClientWorld::default();
    testing::enter(&mut state, 5, testing::player(7));
    let mut spawn = testing::pet(42, 7);
    spawn.name = "Private Actor".into();
    let lines = captured(|| {
        let update = WorldUpdate::Game(WorldEvent::Spawns(vec![spawn]));
        record_apply(&mut state, &update);
        model_created(
            &state,
            42,
            Some("BAT"),
            true,
            bevy::prelude::Entity::PLACEHOLDER,
        );
        for error in [None, Some("Private refusal".to_owned())] {
            let update =
                WorldUpdate::Game(WorldEvent::ObjectAnswer(eq_client_core::stamp::Admitted {
                    session_id: 5,
                    event: ObjectAnswer::Action { drop_id: 91, error },
                }));
            record_apply(&mut state, &update);
        }
        record_apply(&mut state, &WorldUpdate::Game(WorldEvent::Despawn(42)));
    });
    assert_eq!(lines.len(), 5, "{lines:?}");
    assert!(lines[0].starts_with("DEBUG ") && lines[0].contains("Spawn record"));
    assert!(lines[1].starts_with("DEBUG ") && lines[1].contains("Remote root registered"));
    assert!(lines[2..].iter().all(|line| line.starts_with("INFO ")));
    assert!(lines[2].contains("core_ignored=true") && lines[2].contains("refused=false"));
    assert!(lines[3].contains("core_ignored=false") && lines[3].contains("refused=true"));
    assert!(lines[4].contains("spawn_id=42"));
    assert!(lines.iter().all(|line| !line.contains("Private")));
}

fn record_apply(state: &mut ClientWorld, update: &WorldUpdate) {
    let previous = before(&*state, update);
    let news = state.apply(
        update,
        std::time::Instant::now(),
        &eq_client_core::world::NoSpells,
    );
    applied(&*state, update, &news, &previous);
}

use super::*;
use crate::testing;
use eq_client_core::world::ClientWorld;
use eq_client_core::{
    appearance::FlyMode, items::ItemCommand, stamp::Stamp, tradeskills::ContainerCommand,
};

#[test]
fn capture_keeps_a_callsite_first_used_on_another_thread() {
    let lines = captured(|| {
        // A different test can reach this same log statement before the
        // capturing thread does. Order those calls without relying on timing.
        std::thread::spawn(|| cursor_drop(1, 20, 30, false))
            .join()
            .unwrap();
        cursor_drop(2, 21, 31, true);
    });
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines[0].contains("admission=2") && lines[0].contains("queued=true"));
}

#[test]
fn spawn_log_fields_keep_geometry_without_names() {
    let mut spawn = testing::pet(42, 7);
    spawn.name = "Fixture NPC".into();
    spawn.race = 123;
    spawn.kind = eq_client_core::SpawnKind::NpcCorpse;
    spawn.gender = 2;
    spawn.size = 3.5;
    spawn.body_type = Some(7);
    spawn.appearance.fly_mode = FlyMode::Flying;
    spawn.position = WorldPosition {
        x: 1.0,
        y: 2.0,
        z: 3.0,
        heading: 4.0,
    };
    let fields = SpawnFields::of(&spawn);
    assert_eq!((fields.spawn_id, fields.race, fields.gender), (42, 123, 2));
    assert_eq!(fields.kind, Some(eq_client_core::SpawnKind::NpcCorpse));
    assert_eq!(fields.size.to_bits(), 3.5_f32.to_bits());
    assert_eq!(fields.body_type, Some(7));
    assert_eq!(fields.fly_mode, FlyMode::Flying);
    assert_eq!(fields.position, spawn.position);
    assert!(!format!("{fields:?}").contains("Fixture NPC"));
}

#[test]
fn removal_log_retains_pre_apply_state_without_inventing_missing_spawns() {
    let mut online = ClientWorld::default();
    testing::enter(&mut online, 5, testing::player(7));
    assert!(SpawnFields::current(&online, 7).unwrap().kind.is_none());
    let mut spawn = testing::pet(42, 7);
    spawn.name = "Fixture NPC".into();
    spawn.appearance.fly_mode = FlyMode::Levitating;
    online.apply(
        &WorldUpdate::Game(WorldEvent::Spawns(vec![spawn.clone()])),
        std::time::Instant::now(),
        &eq_client_core::world::NoSpells,
    );
    online.select_target(Some(42));
    let update = WorldUpdate::Game(WorldEvent::Despawn(42));
    let previous = before(&online, &update);
    let news = online.apply(
        &update,
        std::time::Instant::now(),
        &eq_client_core::world::NoSpells,
    );
    assert!(!news.ignored());
    assert!(news.attack_ended);
    assert_eq!(previous.selected, Some(42));
    assert!(online.target().selected.is_none());
    assert!(online.spawn(42).is_none());
    let saved = previous.spawn.unwrap();
    assert_eq!(saved.fly_mode, FlyMode::Levitating);
    assert_eq!(saved.position, spawn.position);
    let missing = before(&online, &WorldUpdate::Game(WorldEvent::Despawn(99)));
    assert!(missing.spawn.is_none());
}

#[test]
fn interaction_logs_project_numeric_intent_and_redact_refusal_text() {
    let stamp = Stamp::now(5);
    let commands = [
        (
            ClientCommand::Looting(stamp.on(LootCommand::Open { corpse_id: 42 })),
            "loot_open",
            42,
        ),
        (
            ClientCommand::Looting(stamp.on(LootCommand::Take {
                corpse_id: 42,
                own_id: 7,
                place: 12,
                auto: true,
            })),
            "loot_item",
            42,
        ),
        (
            ClientCommand::Looting(stamp.on(LootCommand::End { corpse_id: 42 })),
            "loot_close",
            42,
        ),
        (
            ClientCommand::Item(stamp.on(ItemCommand::PickUp { drop_id: 91 })),
            "ground_pickup",
            91,
        ),
        (
            ClientCommand::Container(stamp.on(ContainerCommand::Open { drop_id: 92 })),
            "container_open",
            92,
        ),
        (
            ClientCommand::Container(stamp.on(ContainerCommand::Close { drop_id: 92 })),
            "container_close",
            92,
        ),
    ];
    for (command, kind, id) in commands {
        let intent = Intent::of(&command).unwrap();
        assert_eq!((intent.kind, intent.id), (kind, id));
        if kind == "loot_item" {
            assert_eq!((intent.place, intent.auto), (Some(12), Some(true)));
        } else {
            assert_eq!((intent.place, intent.auto), (None, None));
        }
    }
    assert_eq!(loot_status(&LootRequestStatus::Sent), "transport_submitted");
    assert_eq!(
        loot_status(&LootRequestStatus::Refused("Fixture private reason".into())),
        "local_refusal"
    );
    let request = LootRequest::Item {
        corpse_id: 42,
        own_id: 7,
        place: 12,
        auto: true,
    };
    assert_eq!(
        Intent::loot(request),
        Some(Intent {
            kind: "loot_item",
            id: 42,
            place: Some(12),
            auto: Some(true)
        })
    );
}
