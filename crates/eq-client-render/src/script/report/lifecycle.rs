//! Bounded snapshots of model facts, without inferred ownership or correlation.
use eq_client_core::{deletion::Scope, world::ClientWorld};
use serde_json::{Value, json};

const MAX_ENTRIES: usize = 16;
const MAX_NAME_BYTES: usize = 63;
const MAX_ZONE_BYTES: usize = 128;
const MAX_JSON_BYTES: usize = 8192;

#[derive(Clone, Copy)]
struct View {
    scope: Scope,
    entering: bool,
}

pub(super) fn state(online: &crate::online::OnlineState) -> String {
    let view = online.selection.as_ref().map(|selection| View {
        scope: selection.scope(),
        entering: selection.entering(),
    });
    snapshot(online.world(), view, online.enabled)
}

fn snapshot(world: &ClientWorld, view: Option<View>, online_enabled: bool) -> String {
    if let Err(reason) = validate(world) {
        return incomplete(reason).to_string();
    }
    let list = world.characters();
    let matches = list.zip(view).is_some_and(|(list, view)| {
        list.scope() == view.scope
            && !world.ended()
            && world.session_id().is_none()
            && world.player().is_none()
    });
    let selection_state = match (list.is_some(), matches, view) {
        (true, true, Some(View { entering: true, .. })) => "entering_view",
        (true, true, _) => "selection_view",
        (true, false, _) => "cached_snapshot",
        (false, _, Some(_)) => "view_without_snapshot",
        (false, _, None) => "absent",
    };
    let offered = list.map(|list| {
        let capacity = list.creation.map(eq_client_core::creation::Rules::slots);
        let free_slots = capacity.map(|capacity| {
            (0..capacity)
                .filter(|slot| {
                    !list
                        .characters
                        .iter()
                        .any(|entry| usize::from(entry.slot) == *slot)
                })
                .collect::<Vec<_>>()
        });
        let entries = list
            .characters
            .iter()
            .map(|entry| {
                json!({
                    "slot": entry.slot, "name": entry.name,
                    "level": entry.level, "zone_id": entry.zone_id,
                })
            })
            .collect::<Vec<_>>();
        json!({
            "scope": list.scope(), "entries": entries,
            "creation_rules": list.creation, "deletion_rules": list.deletion,
            "capacity": capacity, "capacity_source": capacity.map(|_| "creation_rules"),
            "free_slots": free_slots, "free_slot_count": free_slots.as_ref().map(Vec::len),
        })
    });
    // The model retains this answer across admission/camp/loss. Its counter
    // alone is not a request, list, connection or run identity.
    let creation = world.creation().map(|answer| {
        json!({
            "currency": "history_unscoped", "count": answer.count,
            "name": answer.name, "outcome": answer.outcome,
            "request_id": null, "scope": null,
        })
    });
    let player = world.player().map(|player| {
        json!({
            "currency": if world.connected() && !world.ended() && world.session_id().is_some() {
                "current_admission"
            } else { "retained_admission" },
            "admission_id": world.session_id(), "spawn_id": player.spawn_id,
            "name": player.name, "level": player.level, "race": player.race,
            "displayed_level": world.displayed_level(),
            "gender": player.gender, "class": player.class,
            "zone": (!world.zone().is_empty()).then_some(world.zone()),
        })
    });
    let mut report = envelope(true, None);
    report["lifecycle"] = json!({
        "online_enabled": online_enabled, "connected": world.connected(),
        "ended": world.ended(), "admission_id": world.session_id(),
        "has_player": world.player().is_some(), "in_world": world.in_world(),
        "dead": world.is_dead(), "transfer_pending": world.pending_transfer().is_some(),
        "active_world_scope": null, "last_link": null,
        "camp_completion": world.camp_completion().map(|completion| json!({
            "currency": "last_completed_camp",
            "admission_id": completion.admission_id,
            "destination": match completion.destination {
                eq_client_core::camp::CampTo::CharacterSelect => "character_select",
                eq_client_core::camp::CampTo::Desktop => "desktop",
            },
            "evidence": match completion.outcome {
                eq_client_core::camp::CampOutcome::LogoutReply => "logout_reply",
                eq_client_core::camp::CampOutcome::LocalDeadline => "local_deadline_without_reply",
                eq_client_core::camp::CampOutcome::ServerClosedWithoutReply => "server_closed_without_reply",
            },
        })),
    });
    report["selection"] = json!({
        "state": selection_state, "snapshot": offered,
        "view": view.map(|view| json!({"scope": view.scope, "entering": view.entering})),
    });
    report["creation_answer"] = creation.unwrap_or(Value::Null);
    report["player"] = player.unwrap_or(Value::Null);
    bounded(&report)
}

fn validate(world: &ClientWorld) -> Result<(), &'static str> {
    if let Some(list) = world.characters() {
        if list.characters.len() > MAX_ENTRIES {
            return Err("entry_limit");
        }
        if list.connection_id == 0 {
            return Err("invalid_scope");
        }
        let capacity = list.creation.map(eq_client_core::creation::Rules::slots);
        if capacity.is_some_and(|capacity| capacity > MAX_ENTRIES) {
            return Err("capacity_limit");
        }
        for (index, entry) in list.characters.iter().enumerate() {
            if !name(&entry.name) {
                return Err("invalid_character_name");
            }
            if capacity.is_some_and(|capacity| usize::from(entry.slot) >= capacity) {
                return Err("capacity_mismatch");
            }
            if list.characters[..index].iter().any(|previous| {
                previous.slot == entry.slot || previous.name.eq_ignore_ascii_case(&entry.name)
            }) {
                return Err("ambiguous_selection");
            }
        }
    }
    if world.creation().is_some_and(|answer| !name(&answer.name)) {
        return Err("invalid_creation_name");
    }
    if world.player().is_some_and(|player| !name(&player.name)) {
        return Err("invalid_player_name");
    }
    if !text(world.zone(), MAX_ZONE_BYTES) {
        return Err("invalid_zone");
    }
    Ok(())
}

fn name(value: &str) -> bool {
    !value.is_empty() && text(value, MAX_NAME_BYTES)
}

fn text(value: &str, limit: usize) -> bool {
    value.len() <= limit && value.is_ascii() && !value.bytes().any(|byte| byte.is_ascii_control())
}

fn envelope(complete: bool, reason: Option<&str>) -> Value {
    json!({
        "version": 1, "complete": complete, "incomplete_reason": reason,
        "consumer_reliance": if complete { "external_binding_required" } else { "forbidden" },
        "limits": {"entries": MAX_ENTRIES, "name_bytes": MAX_NAME_BYTES,
            "zone_bytes": MAX_ZONE_BYTES, "json_bytes": MAX_JSON_BYTES},
        "lifecycle": null, "selection": null, "creation_answer": null, "player": null,
    })
}

fn incomplete(reason: &'static str) -> Value {
    envelope(false, Some(reason))
}

fn bounded(report: &Value) -> String {
    let encoded = report.to_string();
    if encoded.len() <= MAX_JSON_BYTES {
        encoded
    } else {
        incomplete("json_limit").to_string()
    }
}

#[cfg(test)]
#[path = "../tests/report_lifecycle.rs"]
mod tests;
