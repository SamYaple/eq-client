//! Which spawns the player may choose as a target, and which one a typed name
//! picks. The rules read the world alone; a caller hands them the spawns its
//! question is about, such as the ones drawn.
use crate::{Capability, SpawnKind, entities, outbox, world::ClientWorld};
use glam::Vec3;
use std::borrow::Cow;

/// Why a spawn the program's target setter refuses by its body type cannot
/// be chosen: only this client's own windows, such as the map's Target
/// button, say it. The program's paths refuse in silence (program read R44),
/// and so do this client's click, cycle and `/target` (the last two
/// inferred until their handlers are read, recording checklist 6.486).
pub const REFUSED_BY_BODY: &str = "This entity cannot be targeted";

/// Why a known entity cannot be newly selected from a local interface. Map
/// visibility does not grant targeting through invisibility or past the clip.
/// Without a `session` to ask, as in the offline viewer, no server withholds
/// targeting.
#[must_use]
pub fn unavailable(world: &ClientWorld, session: bool, id: u16) -> Option<&'static str> {
    if world.is_dead() {
        return Some(outbox::Refusal::Dead.text());
    }
    if !world.in_world() {
        return Some(outbox::Refusal::Away.text());
    }
    if session && !world.can(Capability::Targeting) {
        return Some(outbox::UNAVAILABLE);
    }
    if world.is_player(id) {
        return None;
    }
    let Some(spawn) = world.spawn(id) else {
        return Some("This entity is no longer present");
    };
    if !world.can_see(&spawn.state) {
        return Some("This entity is invisible");
    }
    if matches!(spawn.state.kind, SpawnKind::Unknown(_)) {
        return Some("This entity type cannot be targeted");
    }
    // The official client targets nothing past its clip plane, and servers
    // log a target beyond it as a possible cheat.
    if world
        .far_clip()
        .zip(world.player())
        .is_some_and(|(clip, player)| {
            !entities::within(player.position, spawn.state.position, clip)
        })
    {
        return Some("Beyond the zone's targeting range");
    }
    // Last, so that a refused spawn a click may still meet is otherwise
    // targetable ([`clickable`]).
    if world.refuses_target(&spawn.state) {
        return Some(REFUSED_BY_BODY);
    }
    None
}

/// Those of `ids` the player may target.
pub fn targetable(
    world: &ClientWorld,
    session: bool,
    ids: impl IntoIterator<Item = u16>,
) -> Vec<u16> {
    ids.into_iter()
        .filter(|id| unavailable(world, session, *id).is_none())
        .collect()
}

/// Those of `ids` a click may meet: the targetable ones and the ones the
/// program's target setter refuses by body type.
pub fn clickable(
    world: &ClientWorld,
    session: bool,
    ids: impl IntoIterator<Item = u16>,
) -> Vec<u16> {
    ids.into_iter()
        .filter(|id| {
            unavailable(world, session, *id).is_none_or(|reason| reason == REFUSED_BY_BODY)
        })
        .collect()
}

/// Whether the program's target setter refuses this spawn by its body type.
#[must_use]
pub fn refused_by_body(world: &ClientWorld, id: u16) -> bool {
    world
        .spawn(id)
        .is_some_and(|spawn| world.refuses_target(&spawn.state))
}

/// Whether the program interacts with this spawn at all, by its body type.
#[must_use]
pub fn interacts(world: &ClientWorld, id: u16) -> bool {
    world
        .spawn(id)
        .is_none_or(|spawn| world.interacts_with(&spawn.state))
}

/// Titanium's `/target <query>`: it checks the full server name first,
/// ignoring ASCII case. Otherwise it takes the nearest prefix match, including
/// names with a numeric suffix. `ids` are the spawns that may be chosen, and
/// underscores in the query already read as spaces.
#[must_use]
pub fn nearest_named(world: &ClientWorld, session: bool, ids: &[u16], query: &str) -> Option<u16> {
    // The admitted actor need not also have an entry in the zone's spawn map.
    // Only the full current name gets this route; other prefixes use the list.
    if let Some(player) = world.player().filter(|player| {
        player.name.replace('_', " ").eq_ignore_ascii_case(query)
            && unavailable(world, session, player.spawn_id).is_none()
    }) {
        return Some(player.spawn_id);
    }
    if let Some(exact) = ids.iter().copied().find(|id| {
        world.spawn(*id).is_some_and(|spawn| {
            spawn
                .state
                .name
                .replace('_', " ")
                .eq_ignore_ascii_case(query)
        })
    }) {
        return Some(exact);
    }
    let query = query.to_lowercase();
    let corpse_query = query.replace('`', "'");
    let origin = world
        .player()
        .map(|player| Vec3::from_array(crate::render_position(player.position)));
    ids.iter()
        .filter_map(|id| {
            let spawn = &world.spawn(*id)?.state;
            let (name, query) =
                if matches!(spawn.kind, SpawnKind::PlayerCorpse | SpawnKind::NpcCorpse) {
                    (Cow::Owned(spawn.name.replace('`', "'")), &corpse_query)
                } else {
                    (Cow::Borrowed(spawn.name.as_str()), &query)
                };
            let shown = entities::display_name(&name).to_lowercase();
            let full = name.replace('_', " ").to_lowercase();
            (shown.starts_with(query) || full.starts_with(query)).then(|| {
                let position = Vec3::from_array(crate::render_position(spawn.position));
                let away = origin.map_or(0.0, |origin| position.distance_squared(origin));
                (*id, away)
            })
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(id, _)| id)
}

/// A name as the TAKP program compares it: digits and '#' dropped, '_' read
/// as a space, and case ignored (TAKP read T6).
fn cleaned(name: &str) -> String {
    name.chars()
        .filter(|c| !c.is_ascii_digit() && *c != '#')
        .map(|c| {
            if c == '_' {
                ' '
            } else {
                c.to_ascii_lowercase()
            }
        })
        .collect()
}

/// `EQMac`'s `/target <query>` (TAKP read T6): any known visible spawn at any
/// range whose cleaned name starts with the cleaned text; the shortest name
/// wins, and a tie goes to the lowest spawn ID (inferred, checklist 6.313).
#[must_use]
pub fn shortest_named(world: &ClientWorld, query: &str) -> Option<u16> {
    let query = cleaned(query);
    world
        .spawns()
        .iter()
        .filter(|(_, spawn)| !spawn.state.invisible)
        .filter_map(|(id, spawn)| {
            let name = cleaned(&spawn.state.name);
            name.starts_with(&query).then_some((*id, name.len()))
        })
        // `min_by_key` keeps the first of equals, and the map runs by ID.
        .min_by_key(|(_, length)| *length)
        .map(|(id, _)| id)
}

/// Cycles a stable nearby-entity order, wrapping in either direction.
pub fn cycle(ids: &[u16], current: Option<u16>, backward: bool) -> Option<u16> {
    if ids.is_empty() {
        return None;
    }
    let index = current.and_then(|id| ids.iter().position(|v| *v == id));
    Some(
        ids[match index {
            Some(i) if backward => (i + ids.len() - 1) % ids.len(),
            Some(i) => (i + 1) % ids.len(),
            None if backward => ids.len() - 1,
            None => 0,
        }],
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cycling_wraps_and_recovers_after_despawn() {
        let ids = [7, 9, 3];
        assert_eq!(cycle(&ids, None, false), Some(7));
        assert_eq!(cycle(&ids, Some(7), false), Some(9));
        assert_eq!(cycle(&ids, Some(3), false), Some(7));
        assert_eq!(cycle(&ids, Some(7), true), Some(3));
        assert_eq!(cycle(&ids, Some(99), false), Some(7));
        assert_eq!(cycle(&[], Some(7), false), None);
    }
}
