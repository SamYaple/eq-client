//! Destruction captures one exact cursor instance. Fast Item Destroy skips the item
//! question. Scripts and physical clicks use the same validation and submission path.
//!
//! With coins on the cursor and no item, the same control destroys the coins
//! (checklist 6.512), as the Titanium program's Destroy button does
//! (`eqgame.exe` 0x517dc3 and 0x4be5fe, read R49-11):
//! - It asks first, with the installation's string 0x80d, for 10 s; no
//!   answer in that time is a No. The program skips the question when its
//!   ini `Destroy` key is set; this client keeps the coin question separate from Fast Item Destroy.
//! - On Yes it destroys the first kind on the cursor, in the order platinum,
//!   gold, silver, copper, whole: one command, as the program sends one move.
//! - Departure, labelled (6.512c): the program then clears every kind on its
//!   cursor, kinds it never told the server about included. This client
//!   keeps those shown, as the server still holds them.
use super::InventoryState;
use crate::{
    confirm::{Asked, Question},
    online::OnlineState,
    outbox::Outbox,
};
use anyhow::Context;
use bevy::prelude::*;
use eq_client_core::{
    Capability, ClientCommand, Coins,
    inventory::{InventoryCommand, InventoryDestroy, InventorySlot},
    money::{Coin, CoinDestroy, CoinPlace},
    world::ClientWorld,
};
use eq_client_core::{
    money::CoinCommand,
    stamp::{Stamp, Stamped},
};
use std::time::{Duration, Instant};

#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Action {
    Select,
    Confirm,
    Cancel,
}

#[derive(Default)]
pub(super) struct Destruction {
    selected: Option<Stamped<InventoryDestroy>>,
    /// The coins on the cursor the player was asked about, in this admission.
    coins: Option<CursorCoins>,
    pending: Option<(u64, u64)>,
}

/// Coins on the cursor, frozen when the player is asked to destroy them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct CursorCoins {
    session_id: u64,
    coins: Coins,
    /// When the question was asked, for its timeout ([`QUESTION_WAIT`]).
    asked_at: Instant,
}

/// How long the program's destroy question waits for an answer: a timed
/// dialog of 10 s (`eqgame.exe` 0x548460, read R49-11 b).
const QUESTION_WAIT: Duration = Duration::from_secs(10);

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
fn cursor_coins(world: &ClientWorld, now: Instant) -> Option<CursorCoins> {
    let coins = world.coins_in(CoinPlace::Cursor)?;
    let item = world
        .inventory()
        .items()
        .contains_key(&InventorySlot::CURSOR);
    (!item && !coins.is_empty()).then_some(CursorCoins {
        session_id: world.session_id()?,
        coins,
        asked_at: now,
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
}

fn question(request: &Stamped<InventoryDestroy>) -> Question {
    Question::DestroyItem {
        session_id: request.stamp.session_id,
        revision: request.command.revision,
        item_id: request.command.item.details.id,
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
        if self
            .destruction
            .selected
            .take()
            .is_some_and(|request| asked.question() == Some(question(&request)))
        {
            asked.withdraw();
        }
        if self
            .destruction
            .coins
            .take()
            .is_some_and(|coins| asked.question() == Some(coins.question()))
        {
            asked.withdraw();
        }
    }

    /// Asks about the coins on the cursor, where the server takes it.
    fn ask_coin_destroy(
        &mut self,
        coins: CursorCoins,
        online: &OnlineState,
        asked: &mut Asked,
    ) -> anyhow::Result<()> {
        anyhow::ensure!(
            online.world().can(Capability::DestroyingCoins),
            COINS_UNOFFERED
        );
        anyhow::ensure!(
            asked.ask(coins.question()),
            "Answer the current confirmation first"
        );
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
        if asked.question() == Some(coins.question()) {
            asked.withdraw();
        }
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
        use anyhow::ensure;
        if action == Action::Cancel {
            self.cancel_destruction(asked);
            self.actions.message.clear();
            return Ok(());
        }
        // An extra press is not consent for an item that arrives later.
        // Keep the in-process command hold quiet and never replay it.
        if self.destruction.pending.is_some()
            || self.ground_drop.waiting()
            || online.world().inventory_moves_pending()
        {
            return Ok(());
        }
        match action {
            Action::Select => {
                self.cancel_destruction(asked);
                if let Some(coins) = cursor_coins(online.world(), now) {
                    return self.ask_coin_destroy(coins, online, asked);
                }
                if !online
                    .world()
                    .inventory()
                    .items()
                    .contains_key(&InventorySlot::CURSOR)
                {
                    self.actions.message.clear();
                    return Ok(());
                }
                if !online
                    .world()
                    .inventory()
                    .cursor_destruction_custody_known()
                {
                    self.actions.message.clear();
                    return Ok(());
                }
                let request = online.world().prepare_cursor_destruction()?;
                ensure!(
                    asked.ask(question(&request)),
                    "Answer the current confirmation first"
                );
                self.actions.auto_store = false;
                self.actions.split = None;
                self.actions.message.clear();
                self.destruction.selected = Some(request);
            }
            Action::Confirm => {
                if let Some(coins) = self.destruction.coins.take() {
                    return self.confirm_coins(coins, online, outbox, asked);
                }
                let mut request = self
                    .destruction
                    .selected
                    .take()
                    .context("Select Destroy cursor item first")?;
                if asked.question() == Some(question(&request)) {
                    asked.withdraw();
                }
                request.stamp.created = std::time::Instant::now();
                online.world().check_cursor_destruction(&request)?;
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
    keys: crate::keys::Keys,
    options: Option<Res<crate::options::OptionsState>>,
    clicks: crate::clicks::Clicks<Action>,
    mut buttons: Query<(&Action, &mut Node)>,
    real: crate::real_clock::RealClock,
) {
    if state.destruction.selected.is_none()
        && matches!(asked.question(), Some(Question::DestroyItem { .. }))
        || state.destruction.coins.is_none()
            && matches!(asked.question(), Some(Question::DestroyCoins { .. }))
    {
        asked.withdraw();
    }
    // Any revision change cancels consent, even a same-definition replacement.
    let invalid = state
        .destruction
        .selected
        .as_ref()
        .is_some_and(|request| online.world().check_cursor_destruction(request).is_err())
        || state
            .destruction
            .coins
            .is_some_and(|coins| !coins.current(online.world()))
        || !shown.is_open(crate::windows::WindowId::Inventory)
        || !keys.window_focused()
        || *escape == crate::escape::Escape::Inventory;
    if invalid && state.destruction.selecting() {
        state.cancel_destruction(&mut asked);
        state.actions.message =
            "Destroy confirmation canceled; select the current cursor item again".into();
        state.revision = state.revision.wrapping_add(1);
    }
    let mut action = clicks.iter().next().copied();
    if let Some(request) = &state.destruction.selected
        && let Some(yes) = asked.answer(question(request))
    {
        action = Some(if yes { Action::Confirm } else { Action::Cancel });
    }
    if let Some(coins) = state.destruction.coins {
        if let Some(yes) = asked.answer(coins.question()) {
            action = Some(if yes { Action::Confirm } else { Action::Cancel });
        } else if action.is_none()
            && real.now().saturating_duration_since(coins.asked_at) >= QUESTION_WAIT
        {
            // The program's dialog closes unanswered after 10 s, as a No.
            action = Some(Action::Cancel);
        }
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
        node.display = if matches!(action, Action::Select) == selecting {
            Display::None
        } else {
            Display::Flex
        };
    }
}

#[cfg(test)]
mod tests;
