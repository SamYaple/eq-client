//! Effect 234's total for the Apply Poison wait, which this client sums and
//! tells the session ([`eq_client_core::poisons::PoisonCommand::Wait`], checklist 6.493b): the
//! program's tick waits that many ms in place of 10 s when it is not 0 (read
//! R49-1f).
//!
//! The total is 0x4106a3(0xea)'s: the effect's value from every active buff
//! at its caster's level, a type-4 record negated (0x41002f), and from every
//! AA the player's class may use at their level (0x40feaa). Worn items do
//! not count: neither 0x41002f nor 0x40feaa reads them. Where something
//! that could carry the effect is unknown (a buff's spell, its formula, the
//! AA definitions of a player who holds AAs), the total is None, and the
//! session keeps its 10 s.
//!
//! This is the host's own report: no script, slash line or social can post
//! it or choose its value (reviewer H1).
use bevy::prelude::*;
use eq_client_assets::spells::Effect;
use eq_client_core::{ClientCommand, GameDialect, PlayerState, buffs::Carried, world::ClientWorld};
use eq_client_core::{poisons::PoisonCommand, stamp::Stamp};

use super::{online::OnlineState, outbox::Outbox};

/// The poison-apply-time effect (read R49-1f).
const POISON_APPLY_TIME: u32 = 234;

/// One buff's effect 234 ([`Carried::amount`]); None when its spell is
/// unknown, or when it carries the effect and the client can't work it out. As
/// the breath path, an instrument's boost is not evaluated.
fn share(
    carried: &Carried,
    dialect: GameDialect,
    mechanics: &impl Fn(u32) -> Option<Vec<Effect>>,
) -> Option<i64> {
    let mut total = 0;
    for effect in mechanics(carried.spell())?
        .iter()
        .filter(|effect| effect.id == POISON_APPLY_TIME)
    {
        let amount = carried.amount(dialect, effect.id, effect.formula, |level| {
            effect.base_magnitude(level)
        })?;
        if amount != 0 && !carried.plain() {
            return None;
        }
        total += amount;
    }
    Some(total)
}

/// Effect 234's total for the player in ms, as the program sums it; None
/// where something that could carry it is unknown (reviewer H2).
pub(super) fn total(
    world: &ClientWorld,
    player: &PlayerState,
    mechanics: impl Fn(u32) -> Option<Vec<Effect>>,
) -> Option<i64> {
    let buffs = world.buffs();
    let dialect = world.generation();
    let mut total = 0;
    for buff in buffs.carried()? {
        total += share(&buff, dialect, &mechanics)?;
    }
    // A landing the server gave no slot may replace a slotted buff, so one
    // that carries the effect leaves the total unknown, as the breath path
    // does for its additive effects.
    for landing in buffs.landings().filter(|landing| !landing.slotted) {
        let carried = landing.modelled.unwrap_or(landing.received);
        if share(&carried, dialect, &mechanics)? != 0 {
            return None;
        }
    }
    // A player whose profile holds no AA, or on a server that offers none,
    // has nothing there to add; otherwise every definition must be known.
    let holds_none = match player.titanium_environment {
        Some(profile) => !profile.has_alternate_advancement,
        None => !world.can(eq_client_core::Capability::AlternateAdvancement),
    };
    if !holds_none {
        let class = player.class?;
        for effect in world
            .alternate_advancement()
            .effects(class, player.level)?
            .into_iter()
            .filter(|effect| effect.id == POISON_APPLY_TIME)
        {
            total += i64::from(effect.value);
        }
    }
    Some(total)
}

/// The total last told, for the admission it was told in.
#[derive(Default)]
pub(super) struct Told(Option<(u64, Option<i64>)>);

/// Tells the session effect 234's total whenever it changes, and again in
/// each new admission, while the session offers Apply Poison.
pub(super) fn report(
    online: Res<OnlineState>,
    outbox: ResMut<Outbox>,
    spells: Res<crate::spellbook::SpellNames>,
    mut told: Local<Told>,
) {
    let world = online.world();
    let (Some(session_id), Some(player)) = (world.session_id(), world.player()) else {
        told.0 = None;
        return;
    };
    if !online.enabled
        || !online.in_world()
        || !world.can(eq_client_core::Capability::ApplyingPoison)
    {
        return;
    }
    let total_ms = total(world, player, |id| {
        spells
            .mechanics(id)
            .map(|mechanics| mechanics.effects.to_vec())
    });
    if told.0 == Some((session_id, total_ms)) {
        return;
    }
    if outbox.tell(
        world,
        ClientCommand::Poison(Stamp::now(session_id).on(PoisonCommand::Wait { total_ms })),
    ) {
        told.0 = Some((session_id, total_ms));
    }
}

/// Registers the poison wait's report, between the own-HP report and the
/// login watch as the world is received.
pub(crate) struct PoisonWaitPlugin;

impl Plugin for PoisonWaitPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            report
                .after(crate::unconscious::report_hp)
                .before(crate::login::watch)
                .in_set(crate::Stage::Receive),
        );
    }
}

#[cfg(test)]
mod tests;
