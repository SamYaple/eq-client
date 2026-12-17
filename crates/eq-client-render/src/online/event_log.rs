//! Selected numeric event evidence at the normal apply and command owners.
//! Never format a whole spawn, item, answer or error: those can contain names.
use bevy::log::{debug, info};
use eq_client_core::ground::{ObjectAnswer, ObjectUpdate};
use eq_client_core::loot::{LootAnswer, LootCommand, LootRequest, LootRequestStatus, LootUpdate};
use eq_client_core::stamp::Stamped;
use eq_client_core::world::{Changes, ClientWorld};
use eq_client_core::{ClientCommand, SpawnState, WorldEvent, WorldPosition, WorldUpdate};

#[derive(Clone, Debug)]
struct SpawnFields {
    spawn_id: u16,
    race: u32,
    kind: Option<eq_client_core::SpawnKind>,
    gender: u32,
    size: f32,
    body_type: Option<u32>,
    fly_mode: eq_client_core::appearance::FlyMode,
    position: WorldPosition,
}

impl SpawnFields {
    fn of(spawn: &SpawnState) -> Self {
        Self {
            spawn_id: spawn.spawn_id,
            race: spawn.race,
            kind: Some(spawn.kind),
            gender: spawn.gender,
            size: spawn.size,
            body_type: spawn.body_type,
            fly_mode: spawn.appearance.fly_mode,
            position: spawn.position,
        }
    }

    fn current(world: &ClientWorld, id: u32) -> Option<Self> {
        if let Some(spawn) = u16::try_from(id).ok().and_then(|id| world.spawn(id)) {
            return Some(Self::of(&spawn.state));
        }
        world
            .player()
            .filter(|player| u32::from(player.spawn_id) == id)
            .map(|player| Self {
                spawn_id: player.spawn_id,
                race: player.race,
                kind: None,
                gender: player.gender,
                size: player.size,
                body_type: None,
                fly_mode: player.appearance.fly_mode,
                position: player.position,
            })
    }

    fn log(&self, admission: Option<u64>, ignored: bool) {
        debug!(phase = "decoded_apply", ?admission, core_ignored = ignored,
            spawn_id = self.spawn_id, race = self.race, kind = ?self.kind, gender = self.gender,
            size = self.size, body_type = ?self.body_type, fly_mode = ?self.fly_mode,
            position = ?self.position, model_choice = "unknown_at_apply_owner", drawn_height = "unknown_at_apply_owner", model_visibility = "unknown_at_apply_owner", "Spawn record");
    }
}

/// Only the metadata that an apply may remove, never names or entire records.
pub(crate) struct Before {
    spawn: Option<SpawnFields>,
    corpse_id: Option<u16>,
    selected: Option<u16>,
}

pub(crate) fn before(world: &ClientWorld, update: &WorldUpdate) -> Before {
    let id = match update {
        WorldUpdate::Game(
            WorldEvent::Despawn(id)
            | WorldEvent::BecameCorpse { spawn_id: id, .. }
            | WorldEvent::CorpseMoved { spawn_id: id, .. },
        ) => Some(u32::from(*id)),
        WorldUpdate::Game(WorldEvent::Death(death)) => Some(death.spawn_id),
        _ => None,
    };
    Before {
        spawn: id.and_then(|id| SpawnFields::current(world, id)),
        corpse_id: world.loot().map(|loot| loot.corpse_id),
        selected: world.target().selected,
    }
}

pub(crate) fn applied(
    world: &ClientWorld,
    update: &WorldUpdate,
    changes: &Changes,
    before: &Before,
) {
    let WorldUpdate::Game(event) = update else {
        return;
    };
    let admission = world.session_id();
    let ignored = changes.ignored;
    match event {
        WorldEvent::Spawns(spawns) => {
            for spawn in spawns {
                SpawnFields::of(spawn).log(admission, ignored);
            }
        }
        WorldEvent::Despawn(spawn_id) => {
            info!(phase = "decoded_apply", ?admission, core_ignored = ignored,
            spawn_id, selected_before = ?before.selected, selected_after = ?world.target().selected, attack_ended = changes.attack_ended, previous = ?before.spawn, model_choice = "unknown_at_apply_owner", drawn_height = "unknown_at_apply_owner", model_visibility = "unknown_at_apply_owner", "Spawn removal");
        }
        WorldEvent::Death(death) => {
            let after = SpawnFields::current(world, death.corpse_id);
            let fly_mode_kept = before
                .spawn
                .as_ref()
                .zip(after.as_ref())
                .map(|(a, b)| a.fly_mode == b.fly_mode);
            info!(phase = "decoded_apply", ?admission, core_ignored = ignored,
                spawn_id = death.spawn_id, killer_id = death.killer_id, corpse_id = death.corpse_id,
                selected_before = ?before.selected, selected_after = ?world.target().selected, attack_ended = changes.attack_ended,
                previous = ?before.spawn, current = ?after, ?fly_mode_kept,
                model_choice = "unknown_at_apply_owner", drawn_height = "unknown_at_apply_owner", model_visibility = "unknown_at_apply_owner", "Death and corpse state");
        }
        WorldEvent::BecameCorpse { spawn_id, position }
        | WorldEvent::CorpseMoved { spawn_id, position } => {
            let after = SpawnFields::current(world, u32::from(*spawn_id));
            let fly_mode_kept = before
                .spawn
                .as_ref()
                .zip(after.as_ref())
                .map(|(a, b)| a.fly_mode == b.fly_mode);
            let conversion = matches!(event, WorldEvent::BecameCorpse { .. });
            info!(phase = "decoded_apply", ?admission, core_ignored = ignored,
                spawn_id, conversion, reported_position = ?position,
                selected_before = ?before.selected, selected_after = ?world.target().selected, attack_ended = changes.attack_ended,
                previous = ?before.spawn, current = ?after, ?fly_mode_kept,
                model_choice = "unknown_at_apply_owner", drawn_height = "unknown_at_apply_owner", model_visibility = "unknown_at_apply_owner", "Corpse placement state");
        }
        WorldEvent::Loot(update) => loot(update, admission, ignored, before.corpse_id),
        WorldEvent::LootAnswer(answer) => loot_answer(answer, admission, ignored),
        WorldEvent::Objects(update) => objects(update, admission, ignored),
        WorldEvent::ObjectAnswer(answer) => {
            let ObjectAnswer::Action { drop_id, error } = &answer.event;
            info!(phase = "local_answer", admission = answer.session_id,
                current_admission = ?admission, core_ignored = ignored, drop_id, refused = error.is_some(), "Ground request disposition");
        }
        _ => {}
    }
}

fn loot_status(status: &LootRequestStatus) -> &'static str {
    match status {
        LootRequestStatus::Sent => "transport_submitted",
        LootRequestStatus::Refused(_) => "local_refusal",
        _ => "unknown",
    }
}

fn loot_answer(
    answer: &eq_client_core::stamp::Admitted<LootAnswer>,
    admission: Option<u64>,
    ignored: bool,
) {
    let LootAnswer::Request {
        request, status, ..
    } = &answer.event;
    let disposition = loot_status(status);
    if let Some(intent) = Intent::loot(*request) {
        intent.answer(answer.session_id, admission, ignored, disposition);
    } else {
        info!(phase = "local_answer", admission = answer.session_id,
            current_admission = ?admission, core_ignored = ignored, disposition, "Unknown loot request disposition");
    }
}

fn loot(update: &LootUpdate, admission: Option<u64>, ignored: bool, corpse_id: Option<u16>) {
    match update {
        LootUpdate::Opened { response, .. } => {
            info!(
                phase = "decoded_apply",
                ?admission,
                core_ignored = ignored,
                ?corpse_id,
                ?response,
                "Loot open response"
            );
        }
        LootUpdate::Item { place, item } => {
            info!(phase = "decoded_apply",
            ?admission, core_ignored = ignored, ?corpse_id, place, item_id = item.details.id,
            slot = item.slot.0, stack_count = ?item.stack_count, "Loot item");
        }
        LootUpdate::Listed { corpse_id } => {
            info!(
                phase = "decoded_apply",
                ?admission,
                core_ignored = ignored,
                corpse_id,
                "Loot listing complete"
            );
        }
        LootUpdate::Taken { place, accepted } => {
            info!(
                phase = "decoded_apply",
                ?admission,
                core_ignored = ignored,
                ?corpse_id,
                place,
                accepted,
                "Loot item response"
            );
        }
        LootUpdate::Acknowledged { place } => {
            info!(
                phase = "decoded_apply",
                ?admission,
                core_ignored = ignored,
                ?corpse_id,
                place,
                "Loot request acknowledged without delivery proof"
            );
        }
        LootUpdate::Closed => info!(
            phase = "decoded_apply",
            ?admission,
            core_ignored = ignored,
            ?corpse_id,
            "Loot view closed; origin may be server or session"
        ),
    }
}

fn objects(update: &ObjectUpdate, admission: Option<u64>, ignored: bool) {
    match update {
        ObjectUpdate::Snapshot(entries) => {
            info!(
                phase = "decoded_apply",
                ?admission,
                core_ignored = ignored,
                count = entries.len(),
                "Ground object table"
            );
            for entry in entries {
                object(entry, admission, ignored);
            }
        }
        ObjectUpdate::Spawn(entry) => object(entry, admission, ignored),
        ObjectUpdate::Remove { drop_id, taken_by } => {
            info!(
                phase = "decoded_apply",
                ?admission,
                core_ignored = ignored,
                drop_id,
                ?taken_by,
                "Ground object removed"
            );
        }
        ObjectUpdate::Kept { player_id } => {
            info!(
                phase = "decoded_apply",
                ?admission,
                core_ignored = ignored,
                player_id,
                object_id = "not_supplied",
                "Ground pickup refused"
            );
        }
        ObjectUpdate::Container(view) => info!(
            phase = "decoded_apply",
            ?admission,
            core_ignored = ignored,
            drop_id = view.drop_id,
            player_id = view.player_id,
            open = view.open,
            object_type = view.object_type,
            icon = view.icon,
            "World container response"
        ),
        ObjectUpdate::Closed { drop_id } => {
            info!(
                phase = "decoded_apply",
                ?admission,
                core_ignored = ignored,
                drop_id,
                "World container closed by session"
            );
        }
    }
}

fn object(entry: &eq_client_core::ground::GroundObject, admission: Option<u64>, ignored: bool) {
    info!(phase = "decoded_apply", ?admission, core_ignored = ignored,
        drop_id = entry.drop_id, model = ?entry.model, position = ?entry.position,
        object_type = entry.object_type, "Ground object record");
}

/// The remote root was registered after resolution, not proof of visible pixels.
pub(crate) fn model_created(
    world: &ClientWorld,
    id: u16,
    code: Option<&str>,
    asset_present: bool,
    root: bevy::prelude::Entity,
) {
    let record = world.spawn(id);
    debug!(phase = "model_resolution", admission = ?world.session_id(),
        spawn_id = id, kind = ?record.map(|spawn| spawn.state.kind),
        revision = ?record.map(|spawn| spawn.revision),
        incarnation = ?record.map(|spawn| spawn.incarnation),
        model_code = ?code, asset_present, root = ?root, "Remote root registered after model resolution");
}

/// Cursor drops have their own queue reservation. Record its publication
/// without assuming a server-assigned ground object ID.
pub(crate) fn cursor_drop(admission: u64, revision: u64, item_id: u32, queued: bool) {
    info!(
        phase = "queue_disposition",
        admission,
        action = "ground_drop",
        revision,
        item_id,
        queued,
        "Cursor drop queue attempt"
    );
}

/// Only numeric command identity, captured before the outbox moves the command.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Intent {
    kind: &'static str,
    id: u32,
    place: Option<u16>,
    auto: Option<bool>,
}

impl Intent {
    pub(crate) fn of(command: &ClientCommand) -> Option<Self> {
        use eq_client_core::{items::ItemCommand, tradeskills::ContainerCommand};
        let (kind, id, place, auto) = match command {
            ClientCommand::Looting(Stamped { command, .. }) => match command {
                LootCommand::Open { corpse_id } => ("loot_open", u32::from(*corpse_id), None, None),
                LootCommand::Take {
                    corpse_id,
                    place,
                    auto,
                    ..
                } => (
                    "loot_item",
                    u32::from(*corpse_id),
                    Some(*place),
                    Some(*auto),
                ),
                LootCommand::End { corpse_id } => ("loot_close", u32::from(*corpse_id), None, None),
            },
            ClientCommand::Item(Stamped {
                command: ItemCommand::PickUp { drop_id },
                ..
            }) => ("ground_pickup", *drop_id, None, None),
            ClientCommand::Container(Stamped {
                command: ContainerCommand::Open { drop_id },
                ..
            }) => ("container_open", *drop_id, None, None),
            ClientCommand::Container(Stamped {
                command: ContainerCommand::Close { drop_id },
                ..
            }) => ("container_close", *drop_id, None, None),
            _ => return None,
        };
        Some(Self {
            kind,
            id,
            place,
            auto,
        })
    }

    fn loot(request: LootRequest) -> Option<Self> {
        let (kind, id, place, auto) = match request {
            LootRequest::Open { corpse_id } => ("loot_open", u32::from(corpse_id), None, None),
            LootRequest::Item {
                corpse_id,
                place,
                auto,
                ..
            } => ("loot_item", u32::from(corpse_id), Some(place), Some(auto)),
            LootRequest::Close { corpse_id } => ("loot_close", u32::from(corpse_id), None, None),
            _ => return None,
        };
        Some(Self {
            kind,
            id,
            place,
            auto,
        })
    }

    fn answer(self, admission: u64, current: Option<u64>, ignored: bool, disposition: &str) {
        info!(phase = "local_answer", admission,
            current_admission = ?current, core_ignored = ignored, action = self.kind,
            corpse_id = self.id, place = ?self.place, auto = ?self.auto, disposition, "Loot request disposition");
    }

    pub(crate) fn log(self, admission: Option<u64>, queued: bool) {
        info!(phase = "queue_disposition", ?admission,
            action = self.kind, object_or_corpse_id = self.id, place = ?self.place,
            auto = ?self.auto, queued, "Interaction intent; origin unspecified, not transport or server outcome");
    }
}

#[cfg(test)]
pub(crate) fn captured(run: impl FnOnce()) -> Vec<String> {
    use bevy::log::{
        tracing::{Event, field::Field, subscriber},
        tracing_subscriber::{
            Layer, Registry,
            layer::{Context, SubscriberExt},
        },
    };
    use std::sync::{Arc, Mutex};

    #[derive(Clone, Default)]
    struct Capture(Arc<Mutex<Vec<String>>>);

    impl Layer<Registry> for Capture {
        fn on_event(&self, event: &Event<'_>, _context: Context<'_, Registry>) {
            if event.metadata().target() != module_path!() {
                return;
            }
            let mut line = event.metadata().level().to_string();
            event.record(&mut |field: &Field, value: &dyn std::fmt::Debug| {
                use std::fmt::Write;
                write!(line, " {}={value:?}", field.name()).unwrap();
            });
            self.0.lock().unwrap().push(line);
        }
    }

    let capture = Capture::default();
    subscriber::with_default(Registry::default().with(capture.clone()), run);
    std::mem::take(&mut *capture.0.lock().unwrap())
}

#[cfg(test)]
mod tests {
    #[test]
    fn per_spawn_details_are_debug_and_object_answers_keep_the_actual_core_flag() {
        let mut state = OnlineState::new(true);
        testing::admit(&mut state, 5, testing::player(7));
        let mut spawn = testing::pet(42, 7);
        spawn.name = "Private Actor".into();
        let lines = captured(|| {
            let update = WorldUpdate::Game(WorldEvent::Spawns(vec![spawn]));
            record_apply(&mut state, &update);
            model_created(
                state.world(),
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

    fn record_apply(state: &mut OnlineState, update: &WorldUpdate) {
        let previous = before(state.world(), update);
        let news = state.world.apply(
            update,
            std::time::Instant::now(),
            &eq_client_core::world::NoSpells,
        );
        applied(state.world(), update, &news, &previous);
    }

    use super::*;
    use crate::online::{OnlineState, testing};
    use eq_client_core::{
        appearance::FlyMode, items::ItemCommand, stamp::Stamp, tradeskills::ContainerCommand,
    };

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
        let mut online = OnlineState::new(true);
        testing::admit(&mut online, 5, testing::player(7));
        assert!(
            SpawnFields::current(online.world(), 7)
                .unwrap()
                .kind
                .is_none()
        );
        let mut spawn = testing::pet(42, 7);
        spawn.name = "Fixture NPC".into();
        spawn.appearance.fly_mode = FlyMode::Levitating;
        testing::spawns(&mut online, vec![spawn.clone()]);
        online.world.select_target(Some(42));
        let update = WorldUpdate::Game(WorldEvent::Despawn(42));
        let previous = before(online.world(), &update);
        let news = online.world.apply(
            &update,
            std::time::Instant::now(),
            &eq_client_core::world::NoSpells,
        );
        assert!(!news.ignored);
        assert!(news.attack_ended);
        assert_eq!(previous.selected, Some(42));
        assert!(online.world().target().selected.is_none());
        assert!(online.world().spawn(42).is_none());
        let saved = previous.spawn.unwrap();
        assert_eq!(saved.fly_mode, FlyMode::Levitating);
        assert_eq!(saved.position, spawn.position);
        let missing = before(online.world(), &WorldUpdate::Game(WorldEvent::Despawn(99)));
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
}
