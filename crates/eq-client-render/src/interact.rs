//! The Use key. On Titanium (and `RoF2`, inferred) it casts the program's ray
//! through the centre of the 3D view (read R49-19, checklist 6.609): the
//! scene's pick does that ([`crate::target::input`]). Here is the older
//! nearest rule, which `EQMac` keeps until its path is read, and which the
//! quality-of-life setting "Use Picks Nearest" keeps for anyone who wants
//! it: whatever is nearest within reach, a door, an item on the ground, or a
//! world container such as a forge.
use bevy::prelude::*;

/// Whether the Use key casts the centre ray rather than taking the nearest
/// door or object. `EQMac` keeps the nearest rule until its key is read (U6).
pub(super) fn by_ray(
    state: &super::online::OnlineState,
    qol: &eq_client_core::qol::Settings,
) -> bool {
    crate::generations::dialect(state.world().generation()).use_by_ray
        && !qol.on(eq_client_core::qol::Fix::UsePicksNearest)
}

/// The options' quality-of-life choices, or their defaults where no options
/// are kept (a hand-built app).
pub(super) fn qol(options: Option<&crate::options::OptionsState>) -> eq_client_core::qol::Settings {
    options.map_or_else(eq_client_core::qol::Settings::default, |options| {
        options.options.qol
    })
}

/// What the Use action would use now.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Use {
    /// Open or close a door, with its model.
    Door(u8, String),
    /// Pick up an item on the ground, or open a world container.
    Object(u32),
}

/// The door or object nearest the player within reach, if any.
pub(super) fn nearest(state: &super::online::OnlineState, now: std::time::Instant) -> Option<Use> {
    let door = super::doors::nearest(state, now);
    let item = state
        .world()
        .player()
        .filter(|_| state.in_world())
        .and_then(|player| {
            eq_client_core::ground::nearest_usable_for(
                state.world().objects(),
                player.position,
                crate::outbox::offered(state.world(), eq_client_core::Capability::WorldContainers),
            )
        });
    match (door, item) {
        (Some((door_distance, door)), item)
            if item.is_none_or(|(_, distance)| door_distance <= distance) =>
        {
            Some(Use::Door(door.id, door.model.clone()))
        }
        (_, Some((drop_id, _))) => Some(Use::Object(drop_id)),
        _ => None,
    }
}

/// One explicit key press queues one request; no state is predicted. Where
/// the key casts the centre ray, the scene's pick answers it instead.
#[allow(clippy::needless_pass_by_value)] // Bevy system parameters are value wrappers.
pub(super) fn input(
    keys: super::keys::Keys,
    mut chat: ResMut<super::chat::ChatState>,
    outbox: ResMut<crate::outbox::Outbox>,
    mut state: ResMut<super::online::OnlineState>,
    options: Option<Res<crate::options::OptionsState>>,
    real: crate::real_clock::RealClock,
) {
    if !keys.pressed(super::keys::Act::Use) || by_ray(&state, &qol(options.as_deref())) {
        return;
    }
    match nearest(&state, real.now()) {
        Some(Use::Door(door_id, _)) => super::doors::open(door_id, &state, &outbox),
        Some(Use::Object(drop_id)) => {
            if let Some(refusal) = super::ground::use_object(drop_id, &mut state, &outbox) {
                chat.refuse(refusal);
            }
        }
        None => (),
    }
}

/// Registers the world's clicks, after the inventory's colours and before
/// targeting in the frame's input.
pub(crate) struct InteractPlugin;

impl Plugin for InteractPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            input
                .after(crate::inventory::colors::input)
                .before(crate::target::input)
                .in_set(crate::Stage::Input),
        );
    }
}

#[cfg(test)]
mod tests;
