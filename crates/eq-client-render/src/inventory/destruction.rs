//! Destruction captures one exact cursor instance. Fast Item Destroy skips the item
//! question. Scripts and physical clicks use the same validation and submission path.
//!
//! A press made while the last moves have yet to settle is kept, for that item alone,
//! and carried out once they have ([`SETTLE_WAIT`]). The question that it opens stays
//! while the item does.
//!
//! With coins on the cursor and no item, the same control destroys the coins
//! (checklist 6.512), as the Titanium program's Destroy button does
//! (`eqgame.exe` 0x517dc3 and 0x4be5fe, read R49-11):
//! - It asks first, with the installation's string 0x80d, for 10 s
//!   ([`Question::wait`]); no answer in that time is a No. The program skips the question when its
//!   ini `Destroy` key is set; this client keeps the coin question separate from Fast Item Destroy.
//! - On Yes it destroys the first kind on the cursor, in the order platinum,
//!   gold, silver, copper, whole: one command, as the program sends one move.
//! - Labelled departure `destroyed-coins-shown` (6.512c): the program then clears every kind on its
//!   cursor, kinds it never told the server about included. This client
//!   keeps those shown, as the server still holds them.
use super::InventoryState;
use crate::changes::Show;
use crate::{
    confirm::{Answer, Asked, Question},
    online::OnlineState,
    outbox::Outbox,
};
// Hides Bevy's trait of this name, whose `context` would clash.
use anyhow::Context as ContextExt;
use bevy::prelude::*;
use eq_client_core::{
    Capability, ClientCommand, Coins,
    inventory::{InventoryCommand, InventoryDestroy, InventorySlot},
    money::{Coin, CoinDestroy, CoinPlace},
    world::{ClientWorld, ItemChoice},
};
use eq_client_core::{
    money::CoinCommand,
    stamp::{Stamp, Stamped},
};
use std::time::{Duration, Instant};

/// How long a press waits for moves to settle. The session gives the server
/// 2 s to refuse a move, and 2 s more after a trade or a container closed.
const SETTLE_WAIT: Duration = Duration::from_secs(5);

#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Action {
    Select,
    Confirm,
    Cancel,
}

#[derive(Default)]
pub(super) struct Destruction {
    selected: Option<CursorItem>,
    /// The item a press waits to ask about, and since when.
    held: Option<(ItemChoice, Instant)>,
    /// The coins on the cursor the player was asked about, in this admission.
    coins: Option<CursorCoins>,
    pending: Option<(u64, u64)>,
}

/// The item on the cursor the player was asked about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct CursorItem {
    session_id: u64,
    choice: ItemChoice,
    item_id: u32,
}

impl CursorItem {
    const fn question(self) -> Question {
        Question::DestroyItem {
            session_id: self.session_id,
            choice: self.choice,
            item_id: self.item_id,
        }
    }

    /// The destroy the player agreed to, of the very item they were asked
    /// about.
    fn request(self, world: &ClientWorld) -> anyhow::Result<Stamped<InventoryDestroy>> {
        anyhow::ensure!(
            world.choice_stands(self.choice),
            "The cursor item changed; select Destroy again"
        );
        world.prepare_cursor_destruction()
    }
}

/// Coins on the cursor, frozen when the player is asked to destroy them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct CursorCoins {
    session_id: u64,
    coins: Coins,
}

/// The kind the program destroys from these coins, whole: the first one
/// there, the most valuable first (`eqgame.exe` 0x4be5fe, read R49-11 d).
fn destroyed_kind(coins: Coins) -> Option<CoinDestroy> {
    Coin::ALL
        .into_iter()
        .map(|coin| CoinDestroy {
            coin,
            amount: coins.of(coin),
        })
        .find(|destroy| destroy.amount > 0)
}

impl CursorCoins {
    fn question(self) -> Question {
        Question::DestroyCoins {
            session_id: self.session_id,
            coins: self.coins,
        }
    }

    /// The coins still on the cursor, with no item there, in the same
    /// admission: what the player agreed to destroy.
    fn current(self, world: &ClientWorld) -> bool {
        world.session_id() == Some(self.session_id)
            && world.coins_in(CoinPlace::Cursor) == Some(self.coins)
            && !world
                .inventory()
                .items()
                .contains_key(&InventorySlot::CURSOR)
    }
}

/// The coins on the cursor when no item is there: what the Destroy control
/// destroys instead of an item. None with an item on the cursor (it goes as
/// it always has) or no coins.
fn cursor_coins(world: &ClientWorld) -> Option<CursorCoins> {
    let coins = world.coins_in(CoinPlace::Cursor)?;
    let item = world
        .inventory()
        .items()
        .contains_key(&InventorySlot::CURSOR);
    (!item && !coins.is_empty()).then_some(CursorCoins {
        session_id: world.session_id()?,
        coins,
    })
}

/// The coins in words, the most valuable kind first: "3 platinum and 2 gold".
pub(crate) fn coins_text(coins: Coins) -> String {
    let parts: Vec<String> = Coin::ALL
        .into_iter()
        .filter(|coin| coins.of(*coin) > 0)
        .map(|coin| format!("{} {}", coins.of(coin), coin_name(coin)))
        .collect();
    match parts.as_slice() {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

const fn coin_name(coin: Coin) -> &'static str {
    match coin {
        Coin::Platinum => "platinum",
        Coin::Gold => "gold",
        Coin::Silver => "silver",
        Coin::Copper => "copper",
    }
}

/// This client's words for the coin destroy question, where the installation
/// lacks the program's own (0x80d): what the destroy takes, and what stays.
pub(crate) fn coins_question(coins: Coins) -> String {
    let Some(destroy) = destroyed_kind(coins) else {
        return String::new();
    };
    let mut taken = Coins::default();
    *taken.of_mut(destroy.coin) = destroy.amount;
    let mut kept = coins;
    *kept.of_mut(destroy.coin) = 0;
    if kept.is_empty() {
        format!("Destroy {}? This cannot be undone.", coins_text(taken))
    } else {
        format!(
            "Destroy {}? This cannot be undone. {} stays on the cursor.",
            coins_text(taken),
            coins_text(kept)
        )
    }
}

/// The program's question before a coin destroy, with no arguments
/// (`eqgame.exe` 0x517dc3, read R49-11 b).
pub(crate) const COINS_QUESTION: u32 = 0x80d;

/// Installed question for destroying the current item, with its name as %1.
pub(crate) const ITEM_QUESTION: u32 = 2043;

/// What a server that doesn't take destroying coins answers the control.
const COINS_UNOFFERED: &str = "This server does not take destroying coins.";

impl Destruction {
    pub(super) const fn selecting(&self) -> bool {
        self.selected.is_some() || self.coins.is_some()
    }

    pub(super) const fn waiting(&self) -> bool {
        self.pending.is_some()
    }

    /// Whether a press waits for moves to settle.
    pub(super) const fn held(&self) -> bool {
        self.held.is_some()
    }
}

pub(super) fn spawn(parent: &mut ChildSpawnerCommands) {
    parent
        .spawn(Node {
            column_gap: px(6),
            ..default()
        })
        .with_children(|row| {
            for (action, label) in [
                (Action::Select, "Destroy cursor item"),
                (Action::Confirm, "Confirm destruction"),
                (Action::Cancel, "Cancel destruction"),
            ] {
                crate::theme::button_with(row, action, label, crate::theme::Size::Body);
            }
        });
}

impl InventoryState {
    fn cancel_destruction(&mut self, asked: &mut Asked) {
        self.destruction.held = None;
        if let Some(item) = self.destruction.selected.take() {
            asked.withdraw(item.question());
        }
        if let Some(coins) = self.destruction.coins.take() {
            asked.withdraw(coins.question());
        }
    }

    /// Keeps a press on Destroy for the item on the cursor. Pressing again
    /// for the same item waits no longer than the first press does.
    fn hold_destroy(&mut self, choice: ItemChoice, now: Instant) {
        if self.destruction.held.is_none_or(|(held, _)| held != choice) {
            self.destruction.held = Some((choice, now));
        }
        self.actions.auto_store = false;
        self.actions.split = None;
        self.actions.message = "Destroy waits for the last move to settle".into();
    }

    /// The press on Destroy kept, once the moves it waited for have settled
    /// with its item still on the cursor. `closed` says the player left the
    /// inventory window, which takes the press back.
    fn held_destroy(&mut self, world: &ClientWorld, closed: bool, now: Instant) -> Option<Action> {
        let (choice, since) = self.destruction.held?;
        let stands = world.choice_stands(choice);
        if !closed && stands && world.cursor_destruction_waits() {
            if now.saturating_duration_since(since) < SETTLE_WAIT {
                return None;
            }
            self.destruction.held = None;
            self.refuse("The last move has not settled; press Destroy again".into());
            self.revision = self.revision.wrapping_add(1);
            return None;
        }
        self.destruction.held = None;
        if closed || !stands {
            self.actions.message = if closed {
                String::new()
            } else {
                "Destroy canceled; the item on the cursor changed".into()
            };
            self.revision = self.revision.wrapping_add(1);
            return None;
        }
        Some(Action::Select)
    }

    /// Asks about the coins on the cursor, where the server takes it.
    fn ask_coin_destroy(
        &mut self,
        coins: CursorCoins,
        online: &OnlineState,
        asked: &mut Asked,
        now: Instant,
    ) -> anyhow::Result<()> {
        anyhow::ensure!(
            online.world().can(Capability::DestroyingCoins),
            COINS_UNOFFERED
        );
        asked.ask(coins.question(), online.world(), now)?;
        self.actions.auto_store = false;
        self.actions.split = None;
        self.actions.message = coins_question(coins.coins);
        self.destruction.coins = Some(coins);
        Ok(())
    }

    /// Destroys the first kind of the coins the player agreed to, whole, in
    /// one command, as the program sends one move (read R49-11 c, d). The
    /// session takes it from the cursor; any other kinds stay there, shown
    /// as the server holds them (6.512c). A refusal is said by the outbox or
    /// the session.
    fn confirm_coins(
        &mut self,
        coins: CursorCoins,
        online: &OnlineState,
        outbox: &Outbox,
        asked: &mut Asked,
    ) -> anyhow::Result<()> {
        asked.withdraw(coins.question());
        anyhow::ensure!(
            coins.current(online.world()),
            "The coins on the cursor changed; select them again"
        );
        let destroy = destroyed_kind(coins.coins).context("No coins on the cursor")?;
        outbox
            .post(online.world(), |stamp| {
                ClientCommand::Coins(
                    Stamp {
                        session_id: stamp.session_id,
                        created: stamp.created,
                    }
                    .on(CoinCommand::Destroy { destroy }),
                )
            })
            .map_err(|refusal| anyhow::anyhow!("{}; nothing was destroyed", refusal.text()))?;
        let mut sent = Coins::default();
        *sent.of_mut(destroy.coin) = destroy.amount;
        self.actions.message = format!("Destroy sent for {}", coins_text(sent));
        Ok(())
    }

    /// A refusal or submission result only drains this exact local intent.
    /// Submission never claims that the server destroyed anything.
    pub(super) fn destruction_result(
        &mut self,
        session: u64,
        revision: u64,
        error: Option<&str>,
    ) -> bool {
        if self.destruction.pending != Some((session, revision)) {
            return false;
        }
        self.destruction.pending = None;
        if let Some(error) = error {
            self.refuse(format!("Destroy refused: {error}"));
        } else {
            self.actions.message.clear();
        }
        self.revision = self.revision.wrapping_add(1);
        true
    }

    fn destroy_action(
        &mut self,
        action: Action,
        online: &OnlineState,
        outbox: &Outbox,
        asked: &mut Asked,
        now: Instant,
    ) -> anyhow::Result<()> {
        if action == Action::Cancel {
            self.cancel_destruction(asked);
            self.actions.message.clear();
            return Ok(());
        }
        // An extra press is not consent for an item that arrives later.
        // While the item itself is on its way out, say nothing and keep
        // nothing.
        if self.destruction.pending.is_some() || self.ground_drop.waiting() {
            return Ok(());
        }
        match action {
            Action::Select => {
                self.cancel_destruction(asked);
                if let Some(coins) = cursor_coins(online.world()) {
                    return self.ask_coin_destroy(coins, online, asked, now);
                }
                let Some(choice) = online.world().choose_item(InventorySlot::CURSOR) else {
                    self.actions.message.clear();
                    return Ok(());
                };
                if online.world().cursor_destruction_waits() {
                    self.hold_destroy(choice, now);
                    return Ok(());
                }
                let request = online.world().prepare_cursor_destruction()?;
                let item = CursorItem {
                    session_id: request.stamp.session_id,
                    choice,
                    item_id: request.command.item.details.id,
                };
                asked.ask(item.question(), online.world(), now)?;
                self.actions.auto_store = false;
                self.actions.split = None;
                self.actions.message.clear();
                self.destruction.selected = Some(item);
            }
            Action::Confirm => {
                if let Some(coins) = self.destruction.coins.take() {
                    return self.confirm_coins(coins, online, outbox, asked);
                }
                let item = self
                    .destruction
                    .selected
                    .take()
                    .context("Select Destroy cursor item first")?;
                asked.withdraw(item.question());
                let request = item.request(online.world())?;
                outbox.send(
                    online.world(),
                    ClientCommand::Inventory(
                        request
                            .clone()
                            .map(|request| InventoryCommand::Destroy(Box::new(request))),
                    ),
                )?;
                self.destruction.pending =
                    Some((request.stamp.session_id, request.command.revision));
                self.actions.message.clear();
            }
            Action::Cancel => unreachable!(),
        }
        Ok(())
    }
}

#[allow(clippy::too_many_arguments)] // Bevy system parameters.
pub(crate) fn input(
    mut state: ResMut<InventoryState>,
    online: Res<OnlineState>,
    outbox: ResMut<Outbox>,
    mut asked: ResMut<Asked>,
    shown: Res<crate::windows::Shown>,
    escape: Res<crate::escape::Escape>,
    options: Option<Res<crate::options::OptionsState>>,
    clicks: crate::clicks::Clicks<Action>,
    mut buttons: Query<(&Action, &mut Node)>,
    real: crate::real_clock::RealClock,
) {
    let closed = !shown.is_open(crate::windows::WindowId::Inventory)
        || *escape == crate::escape::Escape::Inventory;
    // Any change of the item cancels consent, even a same-definition replacement.
    let invalid = state
        .destruction
        .selected
        .is_some_and(|item| item.request(online.world()).is_err())
        || state
            .destruction
            .coins
            .is_some_and(|coins| !coins.current(online.world()))
        || closed;
    if invalid && state.destruction.selecting() {
        state.cancel_destruction(&mut asked);
        state.actions.message =
            "Destroy confirmation canceled; select the current cursor item again".into();
        state.revision = state.revision.wrapping_add(1);
    }
    let held = state.held_destroy(online.world(), closed, real.now());
    let mut action = clicks.iter().next().copied().or(held);
    let open = match (state.destruction.selected, state.destruction.coins) {
        (Some(item), _) => Some(item.question()),
        (None, coins) => coins.map(CursorCoins::question),
    };
    if let Some(answer) = open.and_then(|question| asked.answer(question)) {
        // The program's dialog closes unanswered after its time, as a No.
        action = Some(match answer {
            Answer::Yes => Action::Confirm,
            Answer::No | Answer::TimedOut | Answer::SessionEnded => Action::Cancel,
        });
    }
    if !invalid && let Some(action) = action {
        let result = state.destroy_action(action, &online, &outbox, &mut asked, real.now());
        let fast_item = action == Action::Select
            && options.is_some_and(|o| o.options.fast_item_destroy)
            && state.destruction.selected.is_some();
        let result = result.and_then(|()| {
            if fast_item {
                state.destroy_action(Action::Confirm, &online, &outbox, &mut asked, real.now())
            } else {
                Ok(())
            }
        });
        if let Err(error) = result {
            state.refuse(crate::outbox::window_line(&error));
        }
        state.revision = state.revision.wrapping_add(1);
    }
    let selecting = state.destruction.selecting();
    for (action, mut node) in &mut buttons {
        node.show(matches!(action, Action::Select) != selecting);
    }
}

#[cfg(test)]
mod tests;
