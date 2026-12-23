//! Corpse loot and merchant windows; the server settles every transfer.
//!
//! L loots the targeted corpse, U trades with the targeted NPC, and Escape
//! closes the window (see `escape`). A window closes only once the server has
//! been told, so the server never keeps a session the player can no longer end.
use crate::controls_base::{Button, Interaction};
use crate::{
    online::OnlineState,
    outbox::{Outbox, Refusal, Stamp},
    theme::{self, Size},
};
use bevy::prelude::*;
use eq_client_core::abilities::SkillCommand;
use eq_client_core::combat::CombatCommand;
use eq_client_core::loot::LootCommand;
use eq_client_core::merchant::MerchantCommand;
use eq_client_core::{
    ClientCommand, SpawnKind,
    inventory::{InventoryItem, InventorySlot},
    no_drop::is_no_drop,
    services::Service,
    world::{Asked, ClientWorld, Goods, Request, TradeRefused, holds_items},
};

use super::windows;

mod auto_loot;
mod loot_all;
mod loot_clicks;
pub(crate) mod loot_range;
mod merchant;
mod merchant_quantity;
pub(crate) mod no_drop;
pub(crate) use merchant_quantity::{Selection as MerchantSelection, merchant_status};
pub(crate) mod spawn_use;
pub(crate) use merchant::{
    ChosenPicture, MerchantRows, MerchantSlot, chosen, fill as fill_wares, picture,
};

/// Why nothing is looted while the cursor holds an item.
const CURSOR_FULL: &str = "Your cursor must be empty to loot.";
/// Said as Loot all ends with items on the corpse that it won't take.
const ASKS_FIRST: &str = "The items left are NO DROP. Click one to loot it.";

/// The open loot and merchant windows: what they show besides the world's
/// lists, which say what is on the corpse and for sale.
#[derive(Resource, Default)]
pub(super) struct TradeState {
    range: loot_range::RangeClose,
    loot_press: loot_clicks::Press,
    automatic: auto_loot::AutoLoot,
    /// One scene click, consumed once in its own admission.
    right_clicked: Option<(u64, u16)>,
    /// Whether the player asked for everything on the open corpse.
    loot_all: bool,
    /// The admission and corpse whose looting waits for an empty cursor, as
    /// the chat has said.
    waits_for_cursor: Option<(u64, u16)>,
    /// Whether the merchant window is on the player's screen, as last drawn.
    /// The world says whether a shop is open; this only says what a press on
    /// a carried item was made at, in the frame the shop opens or closes.
    shop_shown: bool,
    /// What the merchant window has chosen to buy or to sell.
    chosen: Option<Goods>,
    /// Words/pricing retained for a matched sale result, never a local success.
    merchant_sale: Option<merchant_quantity::SaleNotice>,
    /// What was chosen, as it was when the player chose it.
    merchant_choice: Option<MerchantSelection>,
    /// Whether a press on Buy or Sell waits for the inventory's moves.
    press_held: bool,
    revision: u64,
    /// How the installed client prices its merchant window, where its
    /// program's rules are read.
    prices: Option<eq_client_assets::merchants::MerchantPrices>,
    /// A NO DROP loot the dialog asks about, or is about to.
    no_drop: no_drop::Confirm,
}

impl TradeState {
    /// Slash loot shares normal opening/custody without the Loot key's close toggle.
    pub(crate) fn slash_loot(
        &mut self,
        online: &mut OnlineState,
        outbox: &Outbox,
        stamp: Stamp,
        target: u16,
        revision: Option<u64>,
    ) {
        let world = online.world();
        if world.busy() {
            return;
        }
        if !world.spawn(target).is_some_and(|spawn| {
            Some(spawn.revision) == revision
                && world.target().selected == Some(target)
                && !world.target_stale()
                && !spawn.state.invisible
                && Service::of(&spawn.state) == Some(Service::Corpse)
        }) {
            return;
        }
        let _ = self.open_loot(online, outbox, stamp, target);
    }

    /// A script withdrawn before release must not leave a native right gesture.
    pub(crate) fn cancel_loot_press(&mut self, entity: Entity) {
        self.loot_press.cancel_target(entity);
    }

    /// Both buttons and a delayed confirmation use the same current request gates.
    fn can_take_loot(
        &self,
        world: &ClientWorld,
        place: u16,
        chat: &mut super::chat::ChatState,
    ) -> bool {
        let ready = !world.ability_reply_pending()
            && !self.range.closing(world)
            && !taking_loot(world)
            && world
                .loot()
                .is_some_and(|loot| loot.items.contains_key(&place));
        if ready && !loot_clicks::cursor_empty(world) {
            chat.history.push(super::chat::system_line(CURSOR_FULL));
            return false;
        }
        ready
    }

    /// Says that looting everything on a corpse waits for an empty cursor,
    /// once until the cursor empties or the player asks again.
    fn wait_for_cursor(&mut self, corpse: (u64, u16), chat: &mut super::chat::ChatState) {
        if self.waits_for_cursor.replace(corpse) != Some(corpse) {
            chat.history.push(super::chat::system_line(CURSOR_FULL));
        }
    }

    /// The spawn a scene click or the Use key asked to use, until taken.
    #[cfg(test)]
    pub(crate) fn right_clicked(&self) -> Option<u16> {
        self.right_clicked.map(|(_, id)| id)
    }

    /// Opens what a spawn offers. A right click, the loot and trade keys and
    /// a script's `interact` all end here.
    fn open_service(
        &mut self,
        online: &mut OnlineState,
        outbox: &Outbox,
        shown: &mut windows::Shown,
        stamp: Stamp,
        (id, service): (u16, Service),
    ) -> Result<(), &'static str> {
        match service {
            Service::Corpse => self.open_loot(online, outbox, stamp, id),
            // Only the server's answer opens the window. Where the reach is
            // unread, a merchant out of the server's range gets no answer
            // and nothing opens; whether the official client says anything
            // then is inferred (item 6.236).
            Service::Merchant => {
                let player = online.world().player().ok_or("Enter the world first")?;
                let own_id = player.spawn_id;
                open_shop(online, outbox, stamp, id, own_id)
            }
            Service::AdventureMerchant => {
                crate::purchases::open_adventure(online.world(), outbox, id)
            }
            // A banker opens the bank, drawn from the skin, while in reach.
            Service::Banker => {
                shown.open(windows::WindowId::Bank);
                Ok(())
            }
            // A guildmaster's answer opens the Training window.
            Service::Guildmaster => outbox
                .send(
                    online.world(),
                    ClientCommand::Skill(stamp.on(SkillCommand::Train {
                        request: eq_client_core::training::TrainingRequest::Open { trainer: id },
                    })),
                )
                .map_err(Refusal::text),
        }
    }

    fn open_loot(
        &mut self,
        online: &mut OnlineState,
        outbox: &Outbox,
        stamp: Stamp,
        corpse_id: u16,
    ) -> Result<(), &'static str> {
        if holds_corpses_shut(online.world()) {
            return Err("Wait for the current action");
        }
        outbox
            .send(
                online.world(),
                ClientCommand::Looting(stamp.on(LootCommand::Open { corpse_id })),
            )
            .map_err(Refusal::text)?;
        online.asked(stamp, Request::OpenCorpse { corpse_id });
        // Reopening even the same corpse is a fresh native close latch.
        self.range = loot_range::RangeClose::default();
        self.loot_all = false;
        self.changed();
        Ok(())
    }

    /// What the skin's merchant window has chosen, if anything.
    pub(crate) const fn chosen(&self) -> Option<Goods> {
        self.chosen
    }

    /// A persistent inventory selection while its merchant and item remain.
    pub(crate) fn selected_sale(&self, world: &ClientWorld, slot: i32) -> bool {
        self.chosen() == Some(Goods::Carried(slot))
            && world.merchant().is_some()
            && !world.inventory().stale()
            && world
                .inventory()
                .items()
                .contains_key(&eq_client_core::inventory::InventorySlot(slot))
    }

    /// Chooses one of the player's carried items to sell, as a click on it
    /// does while the skin's merchant window is open; false, leaving the
    /// click to the inventory, when no merchant is open or the slot is not
    /// one a merchant buys from.
    pub(crate) fn offer(&mut self, slot: i32) -> bool {
        if !self.shop_shown || !InventorySlot(slot).is_carried() {
            return false;
        }
        self.chosen = Some(Goods::Carried(slot));
        self.merchant_choice = None;
        self.press_held = false;
        self.changed();
        true
    }

    /// What a ware of the open merchant's costs, as the window shows it:
    /// the installed client's price for one at the merchant's rate where its
    /// rule is read (the Mac-era servers list prices before the rate), else
    /// the price the server listed.
    pub(crate) fn ware_price(&self, world: &ClientWorld, price: u32) -> u32 {
        match (self.prices, world.merchant()) {
            (Some(prices), Some(merchant)) => {
                u32::try_from(prices.buy_total(price, merchant.rate, 1)).unwrap_or(u32::MAX)
            }
            _ => price,
        }
    }

    /// What the open merchant pays for one of a carried item, as the window
    /// shows it: the installed client's value where its rule is read, else
    /// the server's own offer where the session offers it; None where
    /// neither says.
    pub(crate) fn sale_price(&self, world: &ClientWorld, item: &InventoryItem) -> Option<u32> {
        match self.prices {
            Some(prices) => {
                let merchant = world.merchant()?;
                if prices.says_sale && (!merchant.rate.is_finite() || merchant.rate <= 0.0) {
                    return None;
                }
                let price = sale_base(prices, item)?;
                u32::try_from(prices.sale_total(price, merchant.rate, 1)).ok()
            }
            None => crate::outbox::offered(world, eq_client_core::Capability::MerchantOffers)
                .then(|| world.merchant()?.offer(item))
                .flatten(),
        }
    }

    /// The installed client's merchant prices, where its rule is read.
    pub(crate) const fn prices(&self) -> Option<eq_client_assets::merchants::MerchantPrices> {
        self.prices
    }

    /// Something the windows show changed: draw them again.
    pub(super) fn changed(&mut self) {
        self.revision = self.revision.wrapping_add(1);
    }

    /// Drops what the windows had chosen or asked for once the corpse or the
    /// shop it was about is no longer open in the world: the server closed or
    /// refused it, or the zone ended.
    pub(super) fn follow(&mut self, world: &ClientWorld) {
        if world.loot().is_none() {
            self.loot_all = false;
        }
        if world.requests().get(Asked::Trade).is_none() {
            self.merchant_sale = None;
        }
        let open = world.merchant().is_some();
        let stale = self
            .merchant_choice
            .is_some_and(|selection| !selection.same_shop(world));
        if stale || self.shop_shown != open {
            self.shop_shown = open;
            self.chosen = None;
            self.merchant_choice = None;
            self.press_held = false;
            self.changed();
        }
    }

    /// The player gets no more of the corpse by themselves asking for it
    /// all: an item was refused, or came with a receipt that does not say
    /// the next one may be asked for.
    pub(super) fn stop_looting_all(&mut self) {
        self.loot_all = false;
        self.changed();
    }
}

/// Whether an action under way keeps the player from opening a corpse.
fn holds_corpses_shut(world: &ClientWorld) -> bool {
    world.ability_reply_pending() || world.casting().holds_courtesy()
}

/// What the trade key opens at the target. An NPC whose class the server left
/// out is asked to trade, and its silence is the answer.
fn trade_key_opens(world: &ClientWorld) -> Option<(u16, Service)> {
    let id = world.target().selected?;
    let spawn = &world.spawn(id)?.state;
    let service = match Service::of(spawn) {
        None if spawn.kind == SpawnKind::Npc && spawn.class.is_none() => Service::Merchant,
        service => service?,
    };
    (service != Service::Corpse && !spawn.invisible).then_some((id, service))
}

/// Whether an item on the corpse is on its way.
fn taking_loot(world: &ClientWorld) -> bool {
    world.requests().get(Asked::Loot).is_some()
}

/// Asks a merchant to trade; only the server's answer opens the shop. The
/// world keeps the request until some shop answers.
fn open_shop(
    online: &mut OnlineState,
    outbox: &Outbox,
    stamp: Stamp,
    merchant_id: u16,
    own_id: u16,
) -> Result<(), &'static str> {
    outbox
        .send(
            online.world(),
            ClientCommand::Merchant(stamp.on(MerchantCommand::Shop {
                merchant_id,
                own_id,
                open: true,
            })),
        )
        .map_err(Refusal::text)?;
    online.asked(stamp, Request::OpenShop { merchant_id });
    Ok(())
}

/// Asks for an item on the corpse; the world keeps the request until its
/// answer.
fn take_loot(
    online: &mut OnlineState,
    outbox: &Outbox,
    stamp: Stamp,
    (corpse_id, own_id, place, auto): (u16, u16, u16, bool),
) {
    let command = LootCommand::Take {
        corpse_id,
        own_id,
        place,
        auto,
    };
    if outbox
        .send(online.world(), ClientCommand::Looting(stamp.on(command)))
        .is_ok()
    {
        online.asked(
            stamp,
            Request::TakeLoot {
                corpse_id,
                own_id,
                place,
                auto,
            },
        );
    }
}

use crate::generations::merchant_reach;

/// The open corpse's `(place, item id)` and the merchant's rate and
/// `(slot, item id, price)` lists, for script reports.
pub(super) fn summary(world: &ClientWorld) -> String {
    let loot = world.loot().map(|loot| {
        let items: Vec<_> = loot
            .items
            .iter()
            .map(|(place, item)| (*place, item.details.id))
            .collect();
        format!("loot corpse={} items={items:?}", loot.corpse_id)
    });
    let merchant = world.merchant().map(|merchant| {
        let stock: Vec<_> = merchant
            .stock
            .values()
            .map(|entry| (entry.slot, entry.item.details.id, entry.price))
            .collect();
        format!(
            "merchant {} rate={:?} stock={stock:?}",
            merchant.merchant_id, merchant.rate
        )
    });
    [loot, merchant]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join("; ")
}
/// `1p 2g 3s 4c`, omitting empty denominations.
pub(super) fn coin_text(copper: u64) -> String {
    let parts: Vec<String> = [
        (copper / 1000, "p"),
        (copper / 100 % 10, "g"),
        (copper / 10 % 10, "s"),
        (copper % 10, "c"),
    ]
    .iter()
    .filter(|(amount, _)| *amount > 0)
    .map(|(amount, unit)| format!("{amount}{unit}"))
    .collect();
    if parts.is_empty() {
        "0c".into()
    } else {
        parts.join(" ")
    }
}

/// A loot or merchant window, by the list it shows.
#[derive(Component)]
pub(super) struct Panel(Rows);

/// The scrolling item list inside the loot or merchant window.
#[derive(Component, Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Rows {
    Loot,
    Merchant,
}

#[derive(Component, Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Action {
    /// Takes the item at a place on the corpse, from 0.
    Take {
        place: u16,
        auto: bool,
    },
    TakeAll,
    EndLoot,
    Buy(u32),
    Sell(i32),
    EndShop,
    /// Chooses one of the merchant's wares in the skin's merchant window.
    Choose(u32),
    /// Buys the ware chosen in the skin's merchant window.
    BuyChosen,
    /// Sells the carried item chosen in the skin's merchant window.
    SellChosen,
}

/// What the session must offer for a loot or merchant button to work.
pub(crate) const fn needs(action: Action) -> eq_client_core::Capability {
    use eq_client_core::Capability;
    match action {
        Action::Take { .. } | Action::TakeAll | Action::EndLoot => Capability::Looting,
        Action::Buy(_)
        | Action::Sell(_)
        | Action::EndShop
        | Action::Choose(_)
        | Action::BuyChosen
        | Action::SellChosen => Capability::Trading,
    }
}

/// Opens, drives and closes sessions from keys and window buttons.
#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
pub(super) fn input(
    keys: super::keys::Keys,
    mut online: ResMut<super::online::OnlineState>,
    outbox: ResMut<crate::outbox::Outbox>,
    mut trade: ResMut<TradeState>,
    (mut chat, mut asks, mut shown): (
        ResMut<super::chat::ChatState>,
        ResMut<eq_client_state::asks::Asks>,
        ResMut<windows::Shown>,
    ),
    (buttons, mut loot_buttons, wares): (
        crate::clicks::Clicks<Action>,
        loot_clicks::Buttons,
        crate::clicks::Clicks<merchant::WareChoice>,
    ),
    escape: Res<super::escape::Escape>,
    (settings, messages, mut inventory, skinned): (
        Res<crate::ViewerSettings>,
        Res<super::hud::messages::Messages>,
        ResMut<crate::inventory::InventoryState>,
        Option<Res<crate::skinned::Skinned>>,
    ),
    options: Option<Res<crate::options::OptionsState>>,
    real: crate::real_clock::RealClock,
) {
    trade.follow_automatic(
        online.world(),
        options
            .as_ref()
            .is_some_and(|options| options.options.qol.on(eq_client_core::qol::Fix::AutoLoot)),
        real.now(),
    );
    let prices = settings.0.installed_client.merchant_prices();
    if trade.prices != prices {
        trade.prices = prices;
    }
    let loot_no_drop = if settings.0.installed_client.asks_before_no_drop_loot() {
        options
            .as_ref()
            .map_or_else(Default::default, |options| options.options.loot_no_drop)
    } else {
        eq_client_core::no_drop::LootNoDrop::Take
    };
    trade.follow(online.world());
    if loot_clicks::cursor_empty(online.world()) {
        trade.waits_for_cursor = None;
    }
    inventory.refresh_merchant(&trade, online.world());
    if trade.chosen().is_some() && trade.merchant_choice.is_none() {
        trade.merchant_choice = trade.quantity_selection(online.world());
        // Already gone: nothing that comes in its place was chosen.
        if trade.merchant_choice.is_none() {
            trade.chosen = None;
            trade.changed();
        }
    }
    let inspect_others = options.as_ref().is_none_or(|options| {
        options
            .options
            .get(eq_client_core::options::Toggle::InspectOthers)
    });
    let right_clicked = trade.take_right_click(
        online.world(),
        settings.0.installed_client,
        &outbox,
        inspect_others,
    );
    match right_clicked {
        // A right-click on a boat goes to the piloting request, which sends
        // nothing unless the player stands on it (read R35).
        Some(spawn_use::Use::Boat(boat)) => asks.ask(crate::piloting::Asked::Touched(boat)),
        // A player too far to inspect: the program names them by line
        // 0x305a (read R49-16).
        Some(spawn_use::Use::TooFarToInspect(id)) => {
            if let Some(spawn) = online.world().spawn(id) {
                let name = eq_client_core::entities::display_name(&spawn.state.name);
                chat.history.push(super::chat::system_line(messages.said_or(
                    spawn_use::TOO_FAR_TO_INSPECT,
                    std::slice::from_ref(&name),
                    &format!("{name} is too far away to inspect."),
                )));
            }
            return;
        }
        _ => (),
    }
    // Only a player in the world trades; the outbox stamps what they ask.
    let (Some(stamp), Some(own_id)) = (
        outbox.peek(online.world()),
        online.world().player().map(|player| player.spawn_id),
    ) else {
        return;
    };
    let (session_id, now) = (stamp.session_id, stamp.created);
    // The outbox says why a request did not leave.
    let send = |world: &eq_client_core::world::ClientWorld, command: ClientCommand| {
        outbox.send(world, command).is_ok()
    };
    let used = match right_clicked {
        Some(spawn_use::Use::Open(id, service)) => Some((id, service)),
        _ => None,
    };
    let (used_corpse, used_trader) = match used {
        Some((_, Service::Corpse)) => (used, None),
        _ => (None, used),
    };
    // Loot cells have their own two-button rule; do not also consume their
    // generic left-release/OnPress action, including a scripted right press.
    let mut clicked: Vec<Action> = buttons
        .iter()
        .filter(|action| !matches!(action, Action::Take { .. }))
        .copied()
        .collect();
    clicked.extend(trade.held_press(online.world()));
    clicked.extend(loot_buttons.actions(online.world(), &mut trade.loot_press, real.now()));
    match *escape {
        super::escape::Escape::Close(windows::WindowId::Loot) => clicked.push(Action::EndLoot),
        super::escape::Escape::Close(windows::WindowId::Merchant) => {
            clicked.push(Action::EndShop);
        }
        _ => (),
    }
    if keys.pressed(super::keys::Act::Loot) || used_corpse.is_some() {
        let corpse = used_corpse.or_else(|| {
            let id = online.world().target().selected?;
            let service = Service::of(&online.world().spawn(id)?.state)?;
            (service == Service::Corpse).then_some((id, service))
        });
        if online.world().loot().is_some() {
            clicked.push(Action::EndLoot);
        } else if let Some(corpse) = corpse {
            let _ = trade.open_service(&mut online, &outbox, &mut shown, stamp, corpse);
        } else {
            chat.history
                .push(super::chat::system_line("Target a corpse to loot it."));
        }
    }
    if keys.pressed(super::keys::Act::Trade) || used_trader.is_some() {
        if online.world().merchant().is_some() {
            clicked.push(Action::EndShop);
        } else if let Some((id, service)) = used_trader.or_else(|| trade_key_opens(online.world()))
        {
            let out_of_reach = service == Service::Merchant
                && merchant_reach(settings.0.installed_client).is_some_and(|reach| {
                    online
                        .world()
                        .player()
                        .zip(online.world().spawn(id))
                        .is_some_and(|(player, merchant)| {
                            !reach.admits(player.position, merchant.state.position)
                        })
                });
            if out_of_reach {
                // Out of the generation's reach the program considers the
                // merchant instead of asking to trade (TAKP read T6).
                let consider = CombatCommand::Consider {
                    own_id,
                    target_id: id,
                };
                let _ = outbox.send(online.world(), ClientCommand::Combat(stamp.on(consider)));
            } else {
                let _ = trade.open_service(&mut online, &outbox, &mut shown, stamp, (id, service));
            }
        } else {
            chat.history.push(super::chat::system_line(
                "Target a merchant to trade with it.",
            ));
        }
    }
    let corpse = online.world().loot().map(|loot| loot.corpse_id);
    let merchant = online
        .world()
        .merchant()
        .map(|merchant| merchant.merchant_id);
    let closing = clicked.contains(&Action::EndShop);
    if closing {
        inventory.cancel_merchant();
    } else if !online.world().inventory_moves_pending()
        && let Some((selection, quantity)) = inventory.take_merchant()
        && let Err(reason) = trade.submit_quantity(&mut online, &outbox, stamp, selection, quantity)
    {
        say_refused(&mut chat, &messages, online.world(), reason);
    }
    for action in clicked {
        if trade.range.closing(online.world())
            && matches!(
                action,
                Action::Take { .. } | Action::TakeAll | Action::EndLoot
            )
        {
            continue;
        }
        if crate::generations::installed(settings.0.installed_client).merchant_range_checked
            && matches!(
                action,
                Action::Buy(_) | Action::Sell(_) | Action::BuyChosen | Action::SellChosen
            )
        {
            if closing {
                continue;
            }
            let choice = match action {
                Action::Buy(slot) => Some(Goods::Ware(slot)),
                Action::Sell(slot) => Some(Goods::Carried(slot)),
                Action::BuyChosen => trade
                    .chosen()
                    .filter(|choice| matches!(choice, Goods::Ware(_))),
                Action::SellChosen => trade
                    .chosen()
                    .filter(|choice| matches!(choice, Goods::Carried(_))),
                _ => None,
            };
            if let Some(choice) = choice {
                let current = !matches!(action, Action::BuyChosen | Action::SellChosen)
                    || trade
                        .merchant_choice
                        .is_none_or(|selection| selection.current(&trade, online.world()));
                if !current {
                    chat.refuse("Merchant or inventory changed; choose the item again".to_owned());
                    continue;
                }
                if trade.hold_press(online.world(), choice) {
                    continue;
                }
                match trade.quantity_limit(online.world(), choice) {
                    Ok(limit) => {
                        trade.chosen = Some(choice);
                        trade.changed();
                        if let Some(selection) = trade.quantity_selection(online.world()) {
                            trade.merchant_choice = Some(selection);
                            inventory.cancel_merchant();
                            if limit == 1 {
                                if let Err(reason) =
                                    trade.submit_quantity(&mut online, &outbox, stamp, selection, 1)
                                {
                                    say_refused(&mut chat, &messages, online.world(), reason);
                                }
                            } else {
                                inventory.select_merchant(selection, limit);
                                // Unskinned inventories contain the existing picker.
                                if skinned
                                    .as_ref()
                                    .is_none_or(|skin| !skin.has(windows::WindowId::Quantity))
                                {
                                    shown.open(windows::WindowId::Inventory);
                                }
                            }
                        }
                    }
                    Err(reason) => {
                        say_refused(&mut chat, &messages, online.world(), reason);
                    }
                }
            }
            continue;
        }
        // The skin's Buy and Sell act on what its window has chosen.
        let chosen = trade.chosen();
        let action = match (action, chosen) {
            (Action::BuyChosen, Some(Goods::Ware(slot))) => Action::Buy(slot),
            (Action::SellChosen, Some(Goods::Carried(slot))) => {
                if online.world().ability_reply_pending() {
                    say_refused(&mut chat, &messages, online.world(), TradeRefused::SaleHeld);
                    continue;
                }
                trade.chosen = None;
                trade.changed();
                Action::Sell(slot)
            }
            (Action::BuyChosen | Action::SellChosen, _) => continue,
            (other, _) => other,
        };
        match action {
            Action::Take { place, auto } => {
                if trade.no_drop.active() || !trade.can_take_loot(online.world(), place, &mut chat)
                {
                    continue;
                }
                if let Some(question) =
                    no_drop::question(online.world(), session_id, place, auto, loot_no_drop)
                {
                    trade.no_drop.want(question);
                    continue;
                }
                if let Some(corpse_id) = corpse {
                    take_loot(
                        &mut online,
                        &outbox,
                        stamp,
                        (corpse_id, own_id, place, auto),
                    );
                }
            }
            Action::TakeAll => {
                if !online.world().loot_continuation().automatic() {
                    chat.history.push(super::chat::system_line(
                        "Take items individually; automatic looting is unavailable here.",
                    ));
                } else if online.world().loot().is_some() {
                    trade.loot_all = true;
                    trade.waits_for_cursor = None;
                }
            }
            Action::EndLoot => {
                if let Some(corpse_id) = corpse
                    && send(
                        online.world(),
                        ClientCommand::Looting(
                            Stamp::now(session_id).on(LootCommand::End { corpse_id }),
                        ),
                    )
                {
                    online.close_loot();
                    trade.loot_all = false;
                    trade.changed();
                }
            }
            Action::Buy(slot) => {
                // The Mac-era client sends no buy the coins on the player
                // don't cover, and says so.
                if let Some(short) = short_of(&trade, online.world(), slot, 1) {
                    let names = short_names(online.world(), slot);
                    chat.refuse(messages.said(short, &names));
                    continue;
                }
                if let Some(merchant_id) = merchant.filter(|_| online.world().merchant().is_some())
                {
                    send(
                        online.world(),
                        ClientCommand::Merchant(
                            Stamp {
                                session_id,
                                created: now,
                            }
                            .on(MerchantCommand::Buy {
                                merchant_id,
                                own_id,
                                slot,
                                quantity: 1,
                            }),
                        ),
                    );
                }
            }
            Action::Sell(slot) => {
                // The row may be older than the inventory: sell only what the
                // slot holds now.
                let Some(item) = online
                    .world()
                    .inventory()
                    .items()
                    .get(&eq_client_core::inventory::InventorySlot(slot))
                else {
                    continue;
                };
                if is_no_drop(item) {
                    chat.history.push(super::chat::system_line(
                        "The merchant will not buy NO DROP items.",
                    ));
                    continue;
                }
                // Servers take a bag with its contents and the contents are
                // lost; the official client has the bag emptied first.
                if holds_items(item, online.world().inventory().items()) {
                    chat.history
                        .push(super::chat::system_line("Empty the bag before selling it."));
                    continue;
                }
                let quantity = item.stack_count.unwrap_or(1).max(1);
                // The Mac-era client won't sell an item worth less than a
                // copper a unit.
                if let (Some(prices), Some(open)) = (trade.prices, online.world().merchant())
                    && prices.sale_unit(item.details.price.unwrap_or(0), open.rate) < 1
                {
                    continue;
                }
                if let Some(merchant_id) = merchant.filter(|_| online.world().merchant().is_some())
                {
                    send(
                        online.world(),
                        ClientCommand::Merchant(
                            Stamp {
                                session_id,
                                created: now,
                            }
                            .on(MerchantCommand::Sell {
                                merchant_id,
                                own_id,
                                slot,
                                quantity,
                            }),
                        ),
                    );
                }
            }
            Action::Choose(slot) => {
                if !wares.iter().any(|ware| ware.selects(online.world(), slot)) {
                    continue;
                }
                if online
                    .world()
                    .merchant()
                    .is_some_and(|merchant| merchant.stock.contains_key(&slot))
                {
                    trade.chosen = Some(Goods::Ware(slot));
                    trade.press_held = false;
                    trade.changed();
                    trade.merchant_choice = trade.quantity_selection(online.world());
                }
            }
            Action::BuyChosen | Action::SellChosen => (),
            Action::EndShop => {
                if let Some(merchant_id) = merchant.filter(|_| online.world().merchant().is_some())
                    && send(
                        online.world(),
                        ClientCommand::Merchant(
                            Stamp {
                                session_id,
                                created: now,
                            }
                            .on(MerchantCommand::Shop {
                                merchant_id,
                                own_id,
                                open: false,
                            }),
                        ),
                    )
                {
                    online.close_shop();
                    trade.follow(online.world());
                }
            }
        }
    }
    // Preserve the existing loop only where its reply boundary is supported.
    let next = Some(())
        .filter(|()| trade.loot_all && !taking_loot(online.world()))
        // Both explicit Loot All and automatic continuation retain their work
        // through casting, independently of the manual courtesy choice.
        .filter(|()| !crate::spellbook::action_pending(online.world()))
        .filter(|()| !online.world().ability_reply_pending())
        .filter(|()| !trade.range.closing(online.world()))
        .filter(|()| online.world().loot_continuation().automatic())
        .and(online.world().loot())
        .filter(|loot| loot.listed)
        .map(|loot| {
            let automatic = trade.automatic.active == Some((session_id, loot.corpse_id));
            // Taking all asks nothing: a NO DROP item the click would ask
            // about stays for its own click (checklist 6.487).
            let asks = |item| no_drop::asks(online.world(), loot.corpse_id, item, loot_no_drop);
            let place = loot
                .items
                .iter()
                .find(|(_, item)| (!automatic || !is_no_drop(item)) && !asks(item))
                .map(|(place, _)| *place);
            let held = loot.items.values().any(asks);
            (loot.corpse_id, place, held)
        });
    match next {
        Some((corpse_id, place, _)) if !loot_clicks::cursor_empty(online.world()) => {
            if place.is_some() {
                trade.wait_for_cursor((session_id, corpse_id), &mut chat);
            }
        }
        Some((_, None, true)) => {
            trade.loot_all = false;
            chat.history.push(super::chat::system_line(ASKS_FIRST));
        }
        Some((corpse_id, Some(place), _)) => {
            take_loot(
                &mut online,
                &outbox,
                stamp,
                (corpse_id, own_id, place, true),
            );
        }
        Some((corpse_id, None, false))
            if send(
                online.world(),
                ClientCommand::Looting(Stamp::now(session_id).on(LootCommand::End { corpse_id })),
            ) =>
        {
            online.close_loot();
            trade.loot_all = false;
            trade.changed();
        }
        Some(_) | None => (),
    }
    // Explicit input has priority over starting another automatic corpse.
    if !keys.pressed(super::keys::Act::Loot)
        && !keys.pressed(super::keys::Act::Trade)
        && buttons.iter().next().is_none()
        && matches!(*escape, super::escape::Escape::Unused)
    {
        trade.open_automatic(&mut online, &outbox, stamp, &mut chat);
    }
}

/// What the loot and merchant windows were last drawn from: the revisions of
/// the choices and the inventory, the open corpse and the open shop.
type Drawn = ([u64; 2], Option<u16>, Option<u16>);

/// Rebuilds the loot and merchant windows' contents whenever they change, keeping
/// each list's scroll offset so a sale does not jump back to the top. A window
/// stays the same window while it is open, so one being dragged keeps
/// following the pointer as its rows change.
pub(super) fn present(
    mut commands: Commands,
    (trade, skinned): (Res<TradeState>, Res<crate::skinned::Skinned>),
    online: Res<super::online::OnlineState>,
    panels: Query<(Entity, &Panel)>,
    lists: Query<(&Rows, &ScrollPosition)>,
    mut shown: Local<Option<Drawn>>,
) {
    let inventory = online.world().inventory();
    // A reset of the world closes the corpse and the shop without other news.
    let signature = (
        [trade.revision, inventory.revision()],
        online.world().loot().map(|loot| loot.corpse_id),
        online.world().merchant().map(|shop| shop.merchant_id),
    );
    if *shown == Some(signature) {
        return;
    }
    *shown = Some(signature);
    let offset = |kind: Rows| {
        lists
            .iter()
            .find(|(list, _)| **list == kind)
            .map_or(0.0, |(_, position)| position.y)
    };
    let (loot_offset, merchant_offset) = (offset(Rows::Loot), offset(Rows::Merchant));
    let mut open: Vec<(Rows, Entity)> = panels
        .iter()
        .map(|(entity, panel)| (panel.0, entity))
        .collect();
    let mut frame = |kind: Rows| {
        open.iter()
            .position(|(shown, _)| *shown == kind)
            .map(|index| open.swap_remove(index).1)
    };
    // A local request keeps its cancellation state without drawing a window.
    // The received grant opens even an empty corpse or a delayed item list.
    let loot = online.world().loot().filter(|loot| loot.granted);
    let merchant = online.world().merchant();
    let (loot_frame, merchant_frame) = (
        loot.and_then(|_| frame(Rows::Loot)),
        merchant.and_then(|_| frame(Rows::Merchant)),
    );
    // Windows that closed.
    for (_, entity) in open {
        commands.entity(entity).despawn();
    }
    // The skin's loot window, once the skin draws it, needs only its frame:
    // its places show the corpse's items (`crate::item_slots::loot`).
    if loot.is_some() && skinned.has(windows::WindowId::Loot) {
        if loot_frame.is_none() {
            let frame = windows::frame(&mut commands, windows::WindowId::Loot, Node::default());
            commands.entity(frame).insert(Panel(Rows::Loot));
        }
    } else if let Some(contents) = loot {
        let rows: Vec<(Action, String)> = contents
            .items
            .iter()
            .map(|(place, item)| {
                (
                    Action::Take {
                        place: *place,
                        auto: false,
                    },
                    item_label(item),
                )
            })
            .collect();
        let status = if contents.listed && rows.is_empty() {
            "No items listed"
        } else if contents.listed {
            "Click an item to take it"
        } else {
            "Opening..."
        };
        let actions: &[(Action, &str)] = if online.world().loot_continuation().automatic() {
            &[(Action::TakeAll, "Loot all"), (Action::EndLoot, "Done")]
        } else {
            &[(Action::EndLoot, "Done")]
        };
        show_panel(
            &mut commands,
            loot_frame,
            &format!("{}: {status}", contents.name),
            (Rows::Loot, &rows, loot_offset),
            actions,
        );
    }
    // As the loot window, the skin's merchant window needs only its frame.
    if merchant.is_some() && skinned.has(windows::WindowId::Merchant) {
        if merchant_frame.is_none() {
            let frame = windows::frame(&mut commands, windows::WindowId::Merchant, Node::default());
            commands.entity(frame).insert(Panel(Rows::Merchant));
        }
    } else if let Some(shop) = merchant {
        let rows = merchant_rows(&trade, online.world(), shop, inventory);
        let coins = online
            .world()
            .coins()
            .map_or_else(|| "--".into(), |coins| coin_text(coins.total_copper()));
        show_panel(
            &mut commands,
            merchant_frame,
            &format!("{}   Your coin: {coins}", shop.name),
            (Rows::Merchant, &rows, merchant_offset),
            &[(Action::EndShop, "Done")],
        );
    }
}

/// The client's own merchant window's rows: a Buy row for each ware, then a
/// Sell row for each carried item a merchant takes.
fn merchant_rows(
    trade: &TradeState,
    world: &ClientWorld,
    stock: &eq_client_core::world::Merchant,
    inventory: &eq_client_core::inventory::Inventory,
) -> Vec<(Action, String)> {
    let wares = stock.stock.values().map(|entry| {
        (
            Action::Buy(entry.slot),
            format!(
                "Buy  {}  {}",
                item_label(&entry.item),
                coin_text(u64::from(trade.ware_price(world, entry.price)))
            ),
        )
    });
    let sales = inventory
        .items()
        .values()
        .filter(|item| {
            item.slot.is_carried() && !is_no_drop(item) && !holds_items(item, inventory.items())
        })
        .map(|item| {
            (
                Action::Sell(item.slot.0),
                format!("Sell {}", item_label(item)),
            )
        });
    wares.chain(sales).collect()
}

/// The refusal the installed client says for a buy of `quantity` of a ware
/// the coins on the player don't cover, where its rule is read; None where
/// they cover it, or nothing says.
fn short_of(trade: &TradeState, world: &ClientWorld, slot: u32, quantity: u32) -> Option<u32> {
    let prices = trade.prices?;
    let merchant = world.merchant()?;
    let ware = merchant.stock.get(&slot)?;
    let coins = world.coins()?.total_copper();
    (prices.buy_total(ware.price, merchant.rate, quantity) > coins)
        .then_some(prices.short[usize::from(quantity > 1)])
}

/// The Titanium program's buy lines (read R49-35 a): something on the
/// cursor, and coins short of one of the ware.
const CURSOR_ITEM_LINE: u32 = 0x2164;
const CURSOR_ITEM_COLOUR: u32 = 0x114;
const SHORT_LINE: u32 = 0x2f1c;
const SHORT_COLOUR: u32 = 0x111;

/// Says why a merchant trade didn't go: nothing where the program says
/// nothing, its lines where it has them, and this client's words for its
/// own guards.
fn say_refused(
    chat: &mut super::chat::ChatState,
    messages: &super::hud::messages::Messages,
    world: &ClientWorld,
    refused: TradeRefused,
) {
    match refused {
        TradeRefused::Silent => (),
        TradeRefused::SaleHeld => {
            chat.history
                .push(crate::chat::system_line(crate::notices::held_sale_line(
                    shop_name(world),
                    Some(messages),
                )));
        }
        TradeRefused::CursorItem => chat.refuse(
            messages
                .said_text(CURSOR_ITEM_LINE, "Place the cursor item before trading")
                .typed(CURSOR_ITEM_COLOUR),
        ),
        TradeRefused::Short(slot) => chat.refuse(
            messages
                .said(SHORT_LINE, &short_names(world, slot))
                .typed(SHORT_COLOUR),
        ),
        TradeRefused::Words(words) => chat.refuse(words.to_owned()),
    }
}

/// The name of the merchant whose shop is open, empty where none is.
pub(crate) fn shop_name(world: &ClientWorld) -> &str {
    world
        .merchant()
        .map(|merchant| merchant.name.as_str())
        .unwrap_or_default()
}

/// What the refusal of a buy the coins don't cover names: the merchant
/// (`%1`) and the ware (`%2`), as the string's placeholders take them.
fn short_names(world: &ClientWorld, slot: u32) -> [String; 2] {
    let merchant = shop_name(world).to_owned();
    let ware = world
        .merchant()
        .and_then(|merchant| merchant.stock.get(&slot))
        .map(|ware| ware.item.details.name.clone())
        .unwrap_or_default();
    [merchant, ware]
}

/// Display pricing only; submission eligibility is checked separately.
/// Native sale eligibility precedes the price getter (0x5e1690). Augment
/// prices are not retained, so their sum remains unknown (6.570 G2).
fn sale_base(
    prices: eq_client_assets::merchants::MerchantPrices,
    item: &InventoryItem,
) -> Option<u32> {
    if item.augmented() {
        return None;
    }
    if prices.says_sale
        && item
            .details
            .flags
            .iter()
            .any(|flag| flag == "NO RENT" || flag == "NO DROP")
    {
        return Some(0);
    }
    item.details.price
}

fn item_label(item: &InventoryItem) -> String {
    match crate::inventory::displayed_stack_count(item) {
        Some(count) => format!("{} x{count}", item.details.name),
        None => item.details.name.clone(),
    }
}

/// A window whose item list scrolls between a fixed status line and footer, so
/// the closing buttons stay reachable however long the list is. An open window
/// keeps its frame and only its contents are rebuilt.
fn show_panel(
    commands: &mut Commands,
    frame: Option<Entity>,
    status: &str,
    (list, rows, offset): (Rows, &[(Action, String)], f32),
    footer: &[(Action, &str)],
) {
    // The window keeps its id for every corpse and merchant, and so its place.
    let id = match list {
        Rows::Loot => windows::WindowId::Loot,
        Rows::Merchant => windows::WindowId::Merchant,
    };
    let frame = if let Some(frame) = frame {
        commands.entity(frame).despawn_children();
        commands
            .entity(frame)
            .with_children(|parent| windows::title_bar(parent, frame, id));
        frame
    } else {
        let frame = windows::frame(
            commands,
            id,
            Node {
                width: px(300),
                padding: UiRect::all(px(6)),
                row_gap: px(4),
                flex_direction: FlexDirection::Column,
                ..default()
            },
        );
        commands.entity(frame).insert(Panel(list));
        frame
    };
    commands.entity(frame).with_children(|parent| {
        parent.spawn((
            Text::new(status),
            theme::font(Size::Body),
            TextColor(theme::INK),
        ));
        parent
            .spawn((
                list,
                windows::pointer::TakesWheel,
                ScrollPosition(Vec2::new(0.0, offset)),
                Node {
                    flex_direction: FlexDirection::Column,
                    row_gap: px(4),
                    max_height: px(320),
                    overflow: Overflow::scroll_y(),
                    ..default()
                },
            ))
            .with_children(|list| {
                for (action, label) in rows {
                    button(list, *action, label);
                }
            });
        parent
            .spawn(Node {
                column_gap: px(6),
                ..default()
            })
            .with_children(|row| {
                for (action, label) in footer {
                    button(row, *action, label);
                }
            });
    });
}

fn button(parent: &mut ChildSpawnerCommands, action: Action, label: &str) {
    theme::button_with(
        parent,
        (action, crate::outbox::Needs::Capability(needs(action))),
        label,
        Size::Label,
    );
}

/// How the loot and merchant windows bind their skins' buttons: the loot
/// window's Done ends the loot, Loot all ([`loot_all`]) takes everything and
/// Link All composes item links; the merchant window's Buy and Sell act on
/// what is chosen, one shown at a time, and its box for the chosen item shows
/// that item's picture. Every other button is one the client lacks.
pub(crate) struct Skin;

impl crate::skinned::SkinWindow for Skin {
    /// The original has no Loot all, so its skins' loot windows gain one.
    fn adapt(&self, screen: &mut eq_client_assets::sidl::Screen) -> bool {
        if Some(screen.name.as_str()) == crate::windows::WindowId::Loot.official() {
            loot_all::add(screen);
        }
        true
    }

    /// A loot place shows the corpse's item there; a merchant place is a
    /// cell of the catalog. Any other slot in the merchant window is the
    /// player's own.
    fn slot(
        &self,
        window: &mut ChildSpawnerCommands,
        art: &mut crate::sheets::Art,
        slot: &eq_client_assets::sidl::InvSlot,
        inside: &eq_client_assets::ui::Area,
        owner: crate::windows::WindowId,
    ) -> bool {
        use crate::skinned::{at, picture};
        if owner == crate::windows::WindowId::Loot {
            crate::item_slots::loot_slot(window, art, slot, inside);
            return true;
        }
        let Some(place) = slot.slot.and_then(MerchantSlot::from_eq_type) else {
            return false;
        };
        let area = slot.area_in(inside.width, inside.height);
        window
            .spawn((
                Button,
                place,
                at(
                    inside.x + area.x,
                    inside.y + area.y,
                    area.width,
                    area.height,
                ),
            ))
            .with_children(|cell| {
                if let Some(piece) = &slot.background {
                    picture(cell, art, piece, at(0.0, 0.0, area.width, area.height));
                }
            });
        true
    }

    /// The loot and merchant windows close as their Done buttons do,
    /// ending the loot or the shopping.
    fn close(
        &self,
        owner: crate::windows::WindowId,
        drawn: &mut bevy::ecs::system::EntityCommands<'_>,
    ) -> bool {
        drawn.insert(if owner == crate::windows::WindowId::Loot {
            Action::EndLoot
        } else {
            Action::EndShop
        });
        true
    }

    fn list(&self, id: &str, owner: crate::windows::WindowId) -> Option<crate::skinned::Listed> {
        (owner == crate::windows::WindowId::Merchant && id == "ItemList")
            .then(|| crate::skinned::Listed::carries(MerchantRows::new))
    }

    fn label(
        &self,
        name: &str,
        owner: crate::windows::WindowId,
    ) -> Option<crate::skinned::Labelled> {
        use crate::skinned::Shows;
        use crate::windows::WindowId;
        Some(crate::skinned::Labelled::carries(match (owner, name) {
            (WindowId::Loot, "LW_CorpseName") => Shows::Corpse,
            (WindowId::Merchant, "MW_MerchantName") => Shows::Merchant,
            (WindowId::Merchant, "MW_SelectedItemLabel") => Shows::ChosenName,
            (WindowId::Merchant, "MW_SelectedPriceLabel") => Shows::ChosenPrice,
            _ => return None,
        }))
    }

    fn button(&self, id: &str, owner: crate::windows::WindowId) -> Option<crate::skinned::Bound> {
        use crate::skinned::{Bound, Shows, SkinButton};
        use crate::windows::WindowId;
        let acts = |action: Action| {
            Bound::carries(action).and(crate::outbox::Needs::Capability(needs(action)))
        };
        Some(match (owner, id) {
            (WindowId::Loot, "BroadcastButton") => Bound::new("LinkLoot", |drawn, site| {
                drawn.insert((
                    Button,
                    crate::chat::loot_links::LinkAll,
                    SkinButton(site.button.look.clone()),
                ));
            }),
            (WindowId::Loot, "DoneButton") => acts(Action::EndLoot),
            (WindowId::Loot, loot_all::ADDED | loot_all::AUTHORED) => acts(Action::TakeAll),
            (WindowId::Merchant, "MW_Buy_Button") => {
                acts(Action::BuyChosen).twin(Some(Shows::WhileSelling(false)))
            }
            (WindowId::Merchant, "MW_Sell_Button") => {
                acts(Action::SellChosen).twin(Some(Shows::WhileSelling(true)))
            }
            (WindowId::Merchant, "MW_Done_Button" | "DoneButton") => acts(Action::EndShop),
            // The item's picture is drawn over the box, where the skin's
            // sample sits; hovering it names the item.
            (WindowId::Merchant, "MW_SelectedItem") => Bound::new("Chosen", |drawn, site| {
                let (x, y, size) = crate::skinned::decal_place(site.button, site.area);
                drawn.insert((ChosenPicture { x, y, size }, Interaction::default()));
            })
            .inside(|_, _, _| ())
            .sets_picture(),
            _ => return None,
        })
    }
}

#[cfg(test)]
mod tests;
