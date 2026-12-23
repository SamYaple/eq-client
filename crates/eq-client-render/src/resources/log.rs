//! A log of what the maxima are worked out from, one line whenever any of it
//! changes, beside the lines on the numbers themselves
//! (`eq_client_core::world`): with both, a full bar tells which sum a server
//! uses. Off unless `RUST_LOG` turns `eq_pools` on.
use super::{Attribute, ClientWorld, Maxima, SpellNames, attributes, maxima};
use bevy::log::{Level, debug, tracing::enabled};

/// The effects that raise the maximum hit points: by an amount, for good or
/// while they last, and by hundredths of a percent.
const HIT_POINTS: [u32; 3] = [69, 0, 214];

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Inputs {
    class: Option<u32>,
    level: u8,
    /// Strength, stamina, dexterity, agility, wisdom, intelligence and
    /// charisma as shown, and whether each is wholly known.
    stats: [(i64, bool); 7],
    /// What is added to the maximum mana and endurance, by its source.
    mana: attributes::Terms,
    endurance: attributes::Terms,
    /// What [`HIT_POINTS`] add up to.
    hit_point_effects: [i64; 3],
    item_hit_points: Option<i64>,
    /// The maximum as the server's report and the items make it.
    hit_points: Option<u32>,
    /// The maxima as this client works them out.
    maxima: Option<Maxima>,
}

impl Inputs {
    pub(super) fn of(world: &ClientWorld, names: &SpellNames) -> Option<Self> {
        let player = world.player()?;
        let terms = |of| attributes::parts(world, names, player, of).1;
        Some(Self {
            class: player.class,
            level: player.level,
            stats: [
                Attribute::Strength,
                Attribute::Stamina,
                Attribute::Dexterity,
                Attribute::Agility,
                Attribute::Wisdom,
                Attribute::Intelligence,
                Attribute::Charisma,
            ]
            .map(|of| attributes::value(world, names, player, of)),
            mana: terms(Attribute::AddedMana),
            endurance: terms(Attribute::AddedEndurance),
            hit_point_effects: HIT_POINTS
                .map(|id| attributes::value(world, names, player, Attribute::Effect(id)).0),
            item_hit_points: world.vitals().item_hp,
            hit_points: world.hit_points().map(|(_, maximum)| maximum),
            maxima: maxima(world, names),
        })
    }
}

/// Logs the inputs when they differ from the last logged.
pub(super) fn inputs(logged: &mut Option<Inputs>, world: &ClientWorld, names: &SpellNames) {
    if !enabled!(target: "eq_pools", Level::DEBUG) || !world.connected() {
        return;
    }
    let now = Inputs::of(world, names);
    if *logged != now {
        if let Some(inputs) = &now {
            debug!(target: "eq_pools", ?inputs, "Own pool inputs");
        }
        *logged = now;
    }
}
