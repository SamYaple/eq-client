//! Explicit ground drop from the ordinary inventory panel.
use super::InventoryState;
use crate::{
    confirm::{Answer, Asked, Question},
    online::OnlineState,
    outbox::{DropPublication, DropReceipt, Outbox},
};
use bevy::prelude::*;
use eq_client_core::options::NoSafeDrop;
use eq_client_core::{
    Capability,
    inventory::{InventoryDrop, NoDrop},
    stamp::Stamped,
};

struct Selection {
    request: Stamped<InventoryDrop>,
    question: Question,
    from_world: bool,
    coins: Option<eq_client_core::Coins>,
    cursor_coins: Option<eq_client_core::Coins>,
    weight: u64,
}

struct Queued {
    identity: (u64, u64),
    _receipt: DropReceipt,
}

#[derive(Component)]
pub(crate) struct DropButton;

/// Said for a world click aboard a boat, where nothing is dropped. The
/// program asks only for the rider's link (actor +0x158), which boats alone
/// set, so a lift's rider may drop an item.
const ON_CARRIER: &str = "Items can't be dropped while a boat carries you";

/// A world click with an item on the cursor.
enum WorldClick {
    Drop(Box<Stamped<InventoryDrop>>),
    /// The item can't be dropped, and why.
    Refused(anyhow::Error),
}

#[derive(Default)]
pub(super) struct State {
    selected: Option<Selection>,
    // Only a No qualifies, not the question ending in another way.
    declined: Option<Question>,
    queued: Option<Queued>,
    requested: Option<WorldClick>,
    next_id: u64,
}

impl State {
    pub(super) const fn selecting(&self) -> bool {
        self.selected.is_some()
    }

    pub(super) const fn waiting(&self) -> bool {
        self.queued.is_some()
    }
}

fn question(request: &Stamped<InventoryDrop>, request_id: u64) -> Question {
    Question::DropItem {
        request_id,
        session_id: request.stamp.session_id,
        revision: request.command.revision,
        item_id: request.command.item.details.id,
    }
}

pub(super) fn spawn(panel: &mut ChildSpawnerCommands) {
    crate::theme::button_with(
        panel,
        DropButton,
        "Drop cursor item",
        crate::theme::Size::Body,
    );
}

impl InventoryState {
    pub(crate) fn declined_drop(&self, question: Question) -> bool {
        self.ground_drop.declined == Some(question) && !self.ground_drop.waiting()
    }
    /// Queue an owned world release for the same controller as the fallback button.
    pub(crate) fn request_world_drop(&mut self, request: Stamped<InventoryDrop>) {
        self.world_click(WorldClick::Drop(Box::new(request)));
    }

    /// The same controller says why a world click dropped nothing.
    pub(crate) fn refuse_world_drop(&mut self, why: anyhow::Error) {
        self.world_click(WorldClick::Refused(why));
    }

    fn world_click(&mut self, click: WorldClick) {
        if self.ground_drop.selected.is_none()
            && self.ground_drop.queued.is_none()
            && self.ground_drop.requested.is_none()
            && !self.destruction.waiting()
        {
            self.ground_drop.requested = Some(click);
        }
    }

    /// Hide staged presentation until the worker supplies its local projection
    /// or a definite pre-send refusal. Projected inventory owns absence after it.
    pub(crate) fn cursor_drop_hidden(&self, _world: &eq_client_core::world::ClientWorld) -> bool {
        self.ground_drop.waiting()
    }

    pub(super) fn ground_drop_result(
        &mut self,
        session: u64,
        revision: u64,
        error: Option<&str>,
    ) -> bool {
        if self
            .ground_drop
            .queued
            .as_ref()
            .map(|queued| queued.identity)
            != Some((session, revision))
        {
            return false;
        }
        self.ground_drop.queued = None;
        self.actions.message.clear();
        if let Some(error) = error {
            self.refuse(format!("Drop refused: {error}"));
        }
        self.revision = self.revision.wrapping_add(1);
        true
    }

    fn submit_ground_drop(
        &mut self,
        online: &OnlineState,
        outbox: &Outbox,
        request: Stamped<InventoryDrop>,
        fast: bool,
        chat: &mut crate::chat::ChatState,
        messages: Option<&crate::hud::messages::Messages>,
    ) -> anyhow::Result<()> {
        let (publication, line) =
            self.stage_ground_drop(online, outbox, request, fast, chat, messages)?;
        if let Err(error) = publication.publish() {
            self.ground_drop.queued = None;
            if let Some(line) = line {
                let _ = chat.history.withdraw(line);
            }
            self.actions.message.clear();
            self.revision = self.revision.wrapping_add(1);
            outbox.refused(error);
            return Err(error.into());
        }
        Ok(())
    }

    fn stage_ground_drop(
        &mut self,
        online: &OnlineState,
        outbox: &Outbox,
        mut request: Stamped<InventoryDrop>,
        fast: bool,
        chat: &mut crate::chat::ChatState,
        messages: Option<&crate::hud::messages::Messages>,
    ) -> anyhow::Result<(DropPublication, Option<u64>)> {
        online.world().check_cursor_drop(&request)?;
        request.stamp.created = std::time::Instant::now();
        let identity = (request.stamp.session_id, request.command.revision);
        let name = request.command.item.details.name.clone();
        let (publication, receipt) = outbox.prepare_cursor_drop(online.world(), request)?;
        let before = chat.history.revision();
        if fast {
            drop_line(
                chat,
                messages,
                0x2362,
                Some(0x0f),
                &name,
                "Item drop submitted.",
            );
        }
        let line = (chat.history.revision() != before).then_some(chat.history.revision());
        self.ground_drop.queued = Some(Queued {
            identity,
            _receipt: receipt,
        });
        self.actions.auto_store = false;
        self.actions.split = None;
        self.actions.message = "Drop queued once. Waiting for the submission result.".into();
        self.revision = self.revision.wrapping_add(1);
        Ok((publication, line))
    }
}

#[allow(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    clippy::type_complexity
)] // One controller owns selection, answers and submission.
pub(crate) fn input(
    mut state: ResMut<InventoryState>,
    online: Res<OnlineState>,
    outbox: ResMut<Outbox>,
    mut asked: ResMut<Asked>,
    shown: Res<crate::windows::Shown>,
    escape: Res<crate::escape::Escape>,
    keys: crate::keys::Keys,
    clicks: crate::clicks::Clicks<DropButton>,
    mut buttons: Query<&mut Node, With<DropButton>>,
    (options, messages, mut chat, controls): (
        Option<Res<crate::options::OptionsState>>,
        Option<Res<crate::hud::messages::Messages>>,
        ResMut<crate::chat::ChatState>,
        Option<Res<crate::motion::Controls>>,
    ),
    real: crate::real_clock::RealClock,
) {
    if state.ground_drop.declined.is_some() {
        state.ground_drop.declined = None;
    }
    let on_carrier = controls
        .as_ref()
        .is_some_and(|controls| controls.carrier_support().is_some());
    let visible = online.enabled
        && online.in_world()
        && online.world().can(Capability::GroundDropping)
        && state.ground_drop.queued.is_none()
        && !state.destruction.waiting()
        && !on_carrier;
    for mut node in &mut buttons {
        node.display = if visible {
            Display::Flex
        } else {
            Display::None
        };
    }
    let open = shown.is_open(crate::windows::WindowId::Inventory)
        && *escape != crate::escape::Escape::Inventory;
    if let Some(selected) = state.ground_drop.selected.as_ref() {
        let prompt = selected.question;
        if !online.enabled
            || on_carrier
            || !selected.from_world && !open
            || online.world().check_cursor_drop(&selected.request).is_err()
            || online.world().coins().copied() != selected.coins
            || online
                .world()
                .coins_in(eq_client_core::money::CoinPlace::Cursor)
                != selected.cursor_coins
            || online.world().movement_weight().ok() != Some(selected.weight)
            || keys.input.just_pressed(KeyCode::Escape)
        {
            state.ground_drop.selected = None;
            asked.withdraw(prompt);
        } else if let Some(answer) = asked.answer(prompt) {
            let selected = state.ground_drop.selected.take().expect("selected drop");
            if answer == Answer::No {
                state.ground_drop.declined = Some(prompt);
            }
            if answer == Answer::Yes
                && let Err(error) = state.submit_ground_drop(
                    &online,
                    &outbox,
                    selected.request,
                    false,
                    &mut chat,
                    messages.as_deref(),
                )
            {
                state.refuse(crate::outbox::window_line(&error));
            }
        }
        return;
    }
    let requested = state.ground_drop.requested.take();
    let from_world = requested.is_some();
    if from_world && on_carrier {
        state.refuse(ON_CARRIER.into());
    }
    if !visible || asked.busy() {
        return;
    }
    let request = match requested {
        Some(WorldClick::Drop(request)) => online
            .world()
            .check_cursor_drop(&request)
            .map(|()| *request),
        Some(WorldClick::Refused(why)) => Err(why),
        None if open && clicks.iter().next().is_some() => online.world().prepare_cursor_drop(),
        None => return,
    };
    let request = match request {
        Ok(request) => request,
        Err(why) => {
            if !no_drop_line(&online, &mut chat, messages.as_deref()) {
                state.refuse(crate::outbox::window_line(&why));
            }
            return;
        }
    };
    let Ok(weight) = online.world().movement_weight() else {
        return;
    };
    let coins = online.world().coins().copied();
    let cursor_coins = online
        .world()
        .coins_in(eq_client_core::money::CoinPlace::Cursor);
    let mode = options
        .as_ref()
        .map_or(NoSafeDrop::Ask, |options| options.options.no_safe_drop);
    match mode {
        NoSafeDrop::Never => drop_line(
            &mut chat,
            messages.as_deref(),
            0x3020,
            None,
            &request.command.item.details.name,
            "Dropping items is disabled.",
        ),
        NoSafeDrop::Fast => {
            if let Err(error) = state.submit_ground_drop(
                &online,
                &outbox,
                request,
                true,
                &mut chat,
                messages.as_deref(),
            ) {
                state.refuse(crate::outbox::window_line(&error));
            }
        }
        NoSafeDrop::Ask => {
            let Some(request_id) = state.ground_drop.next_id.checked_add(1) else {
                return;
            };
            let prompt = question(&request, request_id);
            if asked.ask(prompt, online.world(), real.now()).is_ok() {
                state.ground_drop.next_id = request_id;
                state.actions.auto_store = false;
                state.actions.split = None;
                state.ground_drop.selected = Some(Selection {
                    request,
                    question: prompt,
                    from_world,
                    coins,
                    cursor_coins,
                    weight,
                });
            }
        }
    }
}

/// The drop check's own refusal (`eqgame.exe` 0x4b1ee3), said before the
/// `/fastdrop` choice is looked at. Returns whether it was the reason.
fn no_drop_line(
    online: &OnlineState,
    chat: &mut crate::chat::ChatState,
    messages: Option<&crate::hud::messages::Messages>,
) -> bool {
    let inventory = online.world().inventory();
    let (id, fallback) = match inventory.cursor_no_drop() {
        Some(NoDrop::Item) => (0x3279, "That item is no drop."),
        Some(NoDrop::Contents) => (0x327a, "That container holds a no drop item."),
        None => return false,
    };
    let name = inventory
        .items()
        .get(&eq_client_core::inventory::InventorySlot::CURSOR)
        .map_or("", |item| &item.details.name);
    drop_line(chat, messages, id, Some(0x0f), name, fallback);
    true
}

fn drop_line(
    chat: &mut crate::chat::ChatState,
    messages: Option<&crate::hud::messages::Messages>,
    id: u32,
    colour: Option<u32>,
    name: &str,
    fallback: &str,
) {
    let said = messages.map_or_else(
        || crate::chat::Said::own(fallback),
        |messages| messages.said_or(id, &[name.to_owned()], fallback),
    );
    let said = if let Some(colour) = colour {
        said.typed(colour)
    } else {
        said
    };
    chat.history.push(crate::chat::system_line(said));
}

#[cfg(test)]
mod tests;
