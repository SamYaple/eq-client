//! Handing items to another character, as the official client does:
//! clicking an NPC or another player with an item or coins on the cursor
//! asks them to trade, their answer opens the skin's give window (an NPC) or
//! trade window (a player), and what the cursor held moves into the
//! window's first slot. Another player's request opens the trade window by
//! itself. More items go in from the cursor; Give hands them to an NPC, and
//! a trade goes through once both players click Trade (anything put in
//! undoes both clicks, and a side that clicked shows its name lit). Closing
//! the window (its Cancel button or Escape) takes everything back. The
//! session decides what may be asked and moved; this module keeps the
//! window with the world's exchange.
use crate::inventory::{Handed, right_button::Action as Right};
use crate::{
    online::OnlineState,
    outbox::{Outbox, Refusal},
    windows::{Shown, WindowId},
};
use bevy::prelude::*;
use eq_client_assets::ui::GiveAtOpen;
use eq_client_core::{
    ClientCommand, SpawnKind,
    exchange::Partner,
    inventory::InventorySlot,
    world::{Asker, ClientWorld, Exchange},
};
use eq_client_core::{exchange::TradeCommand, stamp::Stamp};

mod range;
pub(crate) use range::close_distant;

/// The give window's Give button.
#[derive(Component)]
pub(crate) struct GiveButton;

/// Why no local trade offer was queued.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum OfferFailure {
    EmptyCursor,
    UnsuitableTarget,
    ExchangeInProgress,
    Refused(Refusal),
}

impl OfferFailure {
    pub(crate) const fn text(self) -> &'static str {
        match self {
            Self::EmptyCursor => "give needs an item or coins on the cursor",
            Self::UnsuitableTarget => "give needs an NPC or another player",
            Self::ExchangeInProgress => "give cannot start while an exchange is pending or open",
            Self::Refused(refusal) => refusal.text(),
        }
    }
}

/// Queues an offer to an NPC or another player while holding an item or coins
/// on the cursor. A queued offer still awaits the server's answer.
///
/// # Errors
/// Returns a local precondition failure or a typed outbox refusal. The caller
/// owns the feedback.
pub(crate) fn offer(
    spawn_id: u16,
    online: &mut OnlineState,
    outbox: &Outbox,
) -> Result<(), OfferFailure> {
    let world = online.world();
    let holding = world
        .inventory()
        .items()
        .contains_key(&InventorySlot::CURSOR)
        || crate::coins::on_cursor(world).is_some();
    if !holding {
        return Err(OfferFailure::EmptyCursor);
    }
    let other = world
        .player()
        .is_some_and(|player| player.spawn_id != spawn_id);
    let takes = world
        .spawn(spawn_id)
        .is_some_and(|spawn| matches!(spawn.state.kind, SpawnKind::Npc | SpawnKind::Player));
    if !other || !takes {
        return Err(OfferFailure::UnsuitableTarget);
    }
    if world.exchange().is_some() {
        return Err(OfferFailure::ExchangeInProgress);
    }
    outbox
        .try_post(world, |stamp| {
            ClientCommand::Trade(
                Stamp {
                    session_id: stamp.session_id,
                    created: stamp.created,
                }
                .on(TradeCommand::Offer { with_id: spawn_id }),
            )
        })
        .map_err(OfferFailure::Refused)?;
    online.offer_trade(spawn_id);
    Ok(())
}

/// A side of a trade.
#[derive(Clone, Copy)]
pub(crate) enum Side {
    Mine,
    Theirs,
}

/// The colour a side's name shows in: lit once that side clicked Trade.
pub(crate) fn ink(world: &ClientWorld, side: Side) -> Color {
    let clicked = world.exchange().is_some_and(|exchange| match side {
        Side::Mine => exchange.given,
        Side::Theirs => exchange.partner_accepted,
    });
    if eq_client_core::world::uses_titanium_trade_rules(world.generation())
        && world
            .exchange()
            .is_some_and(|exchange| exchange.partner == Partner::Player)
    {
        return if clicked {
            Color::srgb(0.0, 1.0, 0.0)
        } else {
            Color::srgb(1.0, 0.0, 0.0)
        };
    }
    if clicked {
        crate::theme::AGREED
    } else {
        crate::theme::INK_BRIGHT
    }
}

/// The window an exchange shows in: the give window for an NPC, the trade
/// window for another player.
const fn window_of(exchange: &Exchange) -> WindowId {
    match exchange.partner {
        Partner::Npc => WindowId::Give,
        Partner::Player => WindowId::Trade,
    }
}

/// The name of the character the give or trade window is with.
pub(crate) fn partner(world: &ClientWorld) -> String {
    world
        .exchange()
        .and_then(|exchange| world.spawn(exchange.with))
        .map(|spawn| eq_client_core::entities::display_name(&spawn.state.name))
        .unwrap_or_default()
}

/// Closes the exchange the player walked away from; what it held comes back.
fn cancel(online: &mut OnlineState, outbox: &Outbox) {
    // The outbox says a refusal itself; the window closes either way.
    let _ = outbox.post(online.world(), |stamp| {
        ClientCommand::Trade(stamp.on(TradeCommand::Cancel))
    });
    online.close_trade();
}

/// Keeps the give or trade window with the exchange: it opens when the other
/// side answers, taking what is on the cursor when the player asked (coins
/// to the trade's coins, an item where the installed generation puts it:
/// [`GiveAtOpen`], a merge's remainder once the merge settles), and closes
/// when the server ends the exchange. A window the player closes cancels
/// it.
#[allow(clippy::needless_pass_by_value)] // Bevy system parameters are value wrappers.
pub(crate) fn window(
    mut online: ResMut<OnlineState>,
    outbox: ResMut<Outbox>,
    mut shown: ResMut<Shown>,
    mut inventory: ResMut<crate::inventory::InventoryState>,
    (mut opened, mut merging): (Local<Option<(u16, WindowId)>>, Local<bool>),
    (settings, messages, mut chat): (
        Res<crate::ViewerSettings>,
        Res<crate::hud::messages::Messages>,
        ResMut<crate::chat::ChatState>,
    ),
) {
    let open = online
        .world()
        .exchange()
        .filter(|exchange| exchange.open)
        .map(|exchange| ((exchange.with, window_of(exchange)), exchange.asker));
    match (open, *opened) {
        (Some((window, asker)), mine) if mine != Some(window) => {
            if let Some((_, before)) = mine
                && before != window.1
            {
                shown.close(before);
            }
            shown.open(window.1);
            *opened = Some(window);
            if asker == Asker::Partner {
                return;
            }
            if let Some((coin, amount)) = crate::coins::on_cursor(online.world()) {
                let transfer = eq_client_core::money::CoinTransfer {
                    from: eq_client_core::money::CoinPlace::Cursor,
                    to: eq_client_core::money::CoinPlace::Trade,
                    coin,
                    into: coin,
                    amount,
                };
                crate::coins::send(transfer, &mut online, &outbox);
            } else {
                let rule = settings.0.installed_client.give_at_open();
                let handed = inventory.hand_over_cursor(&mut online, &outbox, rule);
                *merging = handed == Handed::Stacked;
                if handed == Handed::NoRoom && rule == GiveAtOpen::StackFirst {
                    no_room(&messages, &mut chat);
                }
            }
        }
        (Some(_), Some((_, id))) if !shown.is_open(id) => {
            cancel(&mut online, &outbox);
            *opened = None;
            *merging = false;
        }
        (None, Some((_, id))) => {
            shown.close(id);
            *opened = None;
            *merging = false;
        }
        // After a merge, its projected cursor remainder goes on: onto
        // the next stack with room, then into the first empty slot (N4 2).
        (Some(_), Some(_)) if *merging => {
            let handed = inventory.hand_over_cursor(&mut online, &outbox, GiveAtOpen::StackFirst);
            *merging = handed == Handed::Stacked;
            if handed == Handed::NoRoom {
                no_room(&messages, &mut chat);
            }
        }
        _ => (),
    }
}

/// The program's line when no trade slot can take the cursor's item, in its
/// colour (N4 section 2).
fn no_room(messages: &crate::hud::messages::Messages, chat: &mut crate::chat::ChatState) {
    chat.history.push(crate::chat::system_line(
        messages.said(12319, &[]).typed(10),
    ));
}

type OtherItem = (Entity, u64, u16, u8, u32);

/// Holding the right button shows the other player's offered item.
#[allow(clippy::needless_pass_by_value)] // Bevy system parameters are value wrappers.
pub(crate) fn inspect_theirs(
    mouse: Res<ButtonInput<MouseButton>>,
    online: Res<OnlineState>,
    slots: Query<(Entity, &Interaction, &crate::skinned::TheirSlot)>,
    mut items: ResMut<crate::items::ItemState>,
    mut press: Local<crate::inventory::right_button::Press<OtherItem>>,
    clock: crate::real_clock::RealClock,
    keys: crate::keys::Keys,
) {
    if !keys.window_focused() {
        press.cancel_if(|_| true);
        return;
    }
    let world = online.world();
    let over = slots
        .iter()
        .find(|(_, over, _)| **over != Interaction::None)
        .and_then(|(entity, _, slot)| {
            let exchange = world.exchange()?;
            let item = exchange.theirs.get(&slot.0)?;
            Some((
                entity,
                world.session_id()?,
                exchange.with,
                slot.0,
                item.details.id,
            ))
        });
    match press.action(&mouse, clock.now(), over) {
        Some(Right::Inspect((_, _, _, slot, _))) => {
            if let Some(item) = world.exchange().and_then(|x| x.theirs.get(&slot)) {
                items.open_received(item.details.clone());
            }
        }
        Some(Right::Close((_, _, _, _, id))) => items.close_held(id),
        _ => {}
    }
}

/// Hands what the give window holds over when Give is pressed.
#[allow(clippy::needless_pass_by_value)] // Bevy system parameters are value wrappers.
pub(crate) fn buttons(
    mut online: ResMut<OnlineState>,
    outbox: ResMut<Outbox>,
    buttons: crate::clicks::Clicks<GiveButton>,
) {
    if !buttons.any() {
        return;
    }
    let open = online
        .world()
        .exchange()
        .is_some_and(|exchange| exchange.open && !exchange.given);
    if open
        && outbox
            .post(online.world(), |stamp| {
                ClientCommand::Trade(
                    Stamp {
                        session_id: stamp.session_id,
                        created: stamp.created,
                    }
                    .on(TradeCommand::Accept),
                )
            })
            .is_ok()
    {
        online.give();
    }
}

/// Registers the give window: it opens before its frame is drawn, and its
/// buttons act.
pub(crate) struct GivePlugin;

impl Plugin for GivePlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            (
                (buttons, inspect_theirs).in_set(crate::Slot::Buttons),
                (close_distant, window).chain().in_set(crate::Slot::Opening),
            ),
        );
    }
}

/// How the give and trade windows bind their skins' buttons: Give or Trade
/// hands over what the window holds, Cancel closes it, and the coin boxes
/// hold what is offered.
pub(crate) struct Skin;

impl crate::skinned::SkinWindow for Skin {
    /// The trade window's other eight slots show what the other player
    /// put in, and are not the player's to fill.
    fn others_slot(
        &self,
        owner: crate::windows::WindowId,
        slot: eq_client_core::inventory::InventorySlot,
    ) -> Option<u8> {
        if owner != crate::windows::WindowId::Trade {
            return None;
        }
        slot.0
            .checked_sub(eq_client_core::exchange::THEIR_FIRST_SLOT)
            .and_then(|index| u8::try_from(index).ok())
            .filter(|index| *index < 8)
    }

    fn label(
        &self,
        name: &str,
        owner: crate::windows::WindowId,
    ) -> Option<crate::skinned::Labelled> {
        use crate::skinned::{Labelled, Shows};
        use crate::windows::WindowId;
        match (owner, name) {
            (WindowId::Give, "GVW_NPCName") | (WindowId::Trade, "TRDW_HisName") => {
                Some(Labelled::carries(Shows::Partner))
            }
            // The player's own name in the trade window, lit once they
            // click Trade.
            (WindowId::Trade, "TRDW_MyName") => Some(Labelled::carries(Shows::Trader)),
            _ => None,
        }
    }

    fn button(&self, id: &str, owner: WindowId) -> Option<crate::skinned::Bound> {
        match id {
            "GVW_Give_Button" | "TRDW_Trade_Button" => {
                Some(crate::skinned::Bound::makes("Gives", || GiveButton))
            }
            "GVW_Cancel_Button" | "TRDW_Cancel_Button" => Some(crate::skinned::closes(owner)),
            _ => crate::coins::skin_box(id),
        }
    }
}

#[cfg(test)]
mod tests;
