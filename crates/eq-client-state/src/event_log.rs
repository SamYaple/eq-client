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
pub struct Before {
    spawn: Option<SpawnFields>,
    corpse_id: Option<u16>,
    selected: Option<u16>,
}

/// What an update may remove, read before it applies.
pub fn before(world: &ClientWorld, update: &WorldUpdate) -> Before {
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

/// Logs what an applied update changed, beside what it removed.
pub fn applied(world: &ClientWorld, update: &WorldUpdate, changes: &Changes, before: &Before) {
    let WorldUpdate::Game(event) = update else {
        return;
    };
    let admission = world.session_id();
    let ignored = changes.ignored();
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
pub fn model_created(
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
pub fn cursor_drop(admission: u64, revision: u64, item_id: u32, queued: bool) {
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
pub struct Intent {
    kind: &'static str,
    id: u32,
    place: Option<u16>,
    auto: Option<bool>,
}

impl Intent {
    /// The interaction a command asks for, where it is one this log follows.
    pub fn of(command: &ClientCommand) -> Option<Self> {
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

    /// Logs the interaction and whether it was queued.
    pub fn log(self, admission: Option<u64>, queued: bool) {
        info!(phase = "queue_disposition", ?admission,
            action = self.kind, object_or_corpse_id = self.id, place = ?self.place,
            auto = ?self.auto, queued, "Interaction intent; origin unspecified, not transport or server outcome");
    }
}

/// The lines this module logs while `run` runs, for tests.
///
/// # Panics
/// When the capture's lock is poisoned.
#[cfg(any(test, feature = "testing"))]
pub fn captured(run: impl FnOnce()) -> Vec<String> {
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

    // With a single registered dispatcher, tracing-core can cache the first
    // caller's thread-local interest for every thread. Keep a second, silent
    // dispatcher registered during capture so first use on an unrelated test
    // thread cannot disable our event. Only this thread installs a subscriber.
    let _silent = bevy::log::tracing::Dispatch::new(subscriber::NoSubscriber::default());
    let capture = Capture::default();
    subscriber::with_default(Registry::default().with(capture.clone()), run);
    std::mem::take(&mut *capture.0.lock().unwrap())
}

#[cfg(test)]
mod tests;
