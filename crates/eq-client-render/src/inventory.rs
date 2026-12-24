//! Compact inventory drawer with validated slot moves and local item inspection.
use crate::changes::Show;
use crate::controls_base::Interaction;
pub(crate) use crate::windows::SlotButton;
pub(crate) mod alongside;
pub(crate) mod auto;
pub(crate) mod colors;
pub(super) mod cursor;
pub(crate) mod destruction;
pub(super) mod ground_drop;
mod interaction;
mod layout;
#[cfg(test)]
pub(crate) mod move_testing;
pub(crate) mod quantity;
#[cfg(test)]
mod reading_tests;
pub(crate) mod right_button;

pub(crate) use interaction::{Handed, SplitAction};

use crate::theme::{self, Size};
use bevy::prelude::*;
use eq_client_core::food::FoodCommand;
use eq_client_core::inventory::{Inventory, InventorySlot, InventoryUpdate};
use eq_client_core::poisons::PoisonCommand;
use eq_client_core::world::ClientWorld;

/// A stack count is presentation metadata, not capacity or usable charges.
pub(crate) fn displayed_stack_count(
    item: &eq_client_core::inventory::InventoryItem,
) -> Option<u32> {
    item.stack_count.filter(|count| *count > 0)
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(super) enum Tab {
    #[default]
    Inventory,
    Bank,
}

/// The inventory window: what it shows and the actions under way. The items
/// themselves are the world's.
#[derive(Resource, Default)]
pub(super) struct InventoryState {
    colors: colors::Colors,
    pub hovered: bool,
    /// The offline preview's inventory, whose moves settle here.
    demo: bool,
    tab: Tab,
    revision: u64,
    next_use_id: u64,
    /// Who keeps the offline preview's bank, if it shows one.
    demo_banker: Option<&'static str>,
    /// Whether the bank was open when the window last looked, to notice it
    /// open or close.
    bank_seen: bool,
    actions: interaction::Actions,
    destruction: destruction::Destruction,
    ground_drop: ground_drop::State,
    right_button: right_button::SlotPress,
    /// Refusals of the player's actions, on their way to the chat.
    refused: Vec<String>,
    /// The original's own line for the last refusal that has one, on its way
    /// to the chat.
    refused_line: Option<ProgramLine>,
    /// The slot of a script's item use that a cast held back.
    held_back: Option<InventorySlot>,
    /// What the player's actions said besides, such as a buff's fade, on
    /// their way to the chat.
    said: Vec<eq_client_core::chat::ChatLine>,
    /// Moves the offline preview settled itself, on their way to the world.
    demo_news: Vec<InventoryUpdate>,
}

/// What the inventory window draws: its own state, and the items as the
/// world has them.
#[derive(Clone, Copy)]
pub(super) struct View<'a> {
    pub state: &'a InventoryState,
    pub inventory: &'a Inventory,
    pub warning_color: [u8; 3],
}

impl InventoryState {
    pub(crate) fn cancel_right_press(&mut self, entity: Entity) {
        self.right_button
            .cancel_if(|target| target.entity == entity);
    }

    /// Shows the offline preview's inventory, on the bank's tab if asked.
    pub(crate) fn preview(&mut self, bank: bool) {
        self.demo = true;
        self.demo_banker = bank.then_some("Preview banker");
        self.bank_seen = bank;
        self.tab = if bank { Tab::Bank } else { Tab::Inventory };
    }

    /// Whether a stack is being split, so the quantity picker shows.
    pub(crate) const fn splitting(&self) -> bool {
        self.actions.split.is_some()
    }

    /// Opens the quantity picker for coins of one kind in a place, with the
    /// cursor empty; a shifted click takes them all instead.
    pub(crate) fn select_coins(
        &mut self,
        place: eq_client_core::money::CoinPlace,
        coin: eq_client_core::money::Coin,
        available: u32,
    ) {
        self.actions.auto_store = false;
        self.actions.split = (available > 0).then_some(interaction::SplitSelection {
            picked: interaction::Picked::Coins(place, coin),
            amount: available,
            available,
        });
        self.revision = self.revision.wrapping_add(1);
    }

    /// The coins the quantity picker took, once, for the coins system to move.
    pub(crate) fn take_coins(&mut self) -> Option<eq_client_core::money::CoinTransfer> {
        self.actions.coins.take()
    }

    /// Whether the bank can be used: a banker is in reach.
    pub(crate) fn bank_open(&self, world: &ClientWorld) -> bool {
        if self.demo {
            self.demo_banker.is_some()
        } else {
            world.banker_in_reach().is_some()
        }
    }

    /// The banker in reach, by the name players see; empty while none is.
    pub(crate) fn banker(&self, world: &ClientWorld) -> String {
        if let Some(banker) = self.demo_banker.filter(|_| self.demo) {
            return banker.into();
        }
        world
            .banker_in_reach()
            .map(|banker| eq_client_core::entities::display_name(&banker.name))
            .unwrap_or_default()
    }

    /// A controller can still change what a test would find on its cursor.
    pub(crate) fn cursor_unsettled(&self) -> bool {
        self.action_under_way()
            || self.destruction.waiting()
            || self.ground_drop.waiting()
            || self.actions.pending.is_some()
    }

    /// Whether Escape can cancel a pending cursor action or split.
    pub(super) const fn action_under_way(&self) -> bool {
        self.actions.auto_store
            || self.actions.split.is_some()
            || self.destruction.selecting()
            || self.destruction.held()
            || self.ground_drop.selecting()
    }

    /// Uses the same item controller for action-bar and inventory activation,
    /// and gives the same target for [`crate::target::after_cast`].
    #[must_use]
    pub(crate) fn activate_shortcut(
        &mut self,
        slot: InventorySlot,
        online: (
            &super::online::OnlineState,
            &crate::spellbook::SpellNames,
            &eq_client_core::qol::Settings,
        ),
        sender: &crate::outbox::Outbox,
        target: Option<u16>,
        before: impl FnOnce() -> Vec<eq_client_core::chat::ChatLine>,
    ) -> Option<eq_client_core::world::TargetMove> {
        self.use_slot(slot, online, sender, target, before)
    }
    /// Ends the split, and the bank's tab with the bank, as the bank opens or
    /// closes.
    fn follow_bank(&mut self, world: &ClientWorld) {
        let open = self.bank_open(world);
        if self.bank_seen != open {
            self.bank_seen = open;
            self.actions.split = None;
            if !open && self.tab == Tab::Bank {
                self.tab = Tab::Inventory;
            }
            self.revision = self.revision.wrapping_add(1);
        }
    }

    /// Follows a change to the world's inventory: one gone stale ends the
    /// split and the automatic storage under way.
    pub fn refresh(&mut self, stale: bool) {
        if stale {
            self.actions.auto_store = false;
            self.actions.split = None;
        }
        self.revision = self.revision.wrapping_add(1);
    }

    /// Forgets the window's state along with the inventory the world forgot.
    pub fn forget(&mut self) {
        self.cancel_actions();
        self.right_button = right_button::Press::default();
        self.destruction = destruction::Destruction::default();
        self.ground_drop = ground_drop::State::default();
        self.demo_news.clear();
        self.demo = false;
        self.demo_banker = None;
        self.bank_seen = false;
        // The bank tab closes with the bank; a stale choice would show no slots.
        self.tab = Tab::Inventory;
        self.revision = self.revision.wrapping_add(1);
        self.hovered = false;
    }
}
#[derive(Component)]
pub(super) struct Panel;
#[derive(Component)]
pub(super) struct Rows;
#[derive(Component)]
pub(super) struct Status;
#[derive(Component)]
pub(super) struct HoverLabel;
#[derive(Component)]
pub(super) struct TabButton(Tab);

/// The equipment layout of the skin in use, read again when the skin changes.
#[derive(Default)]
pub(super) struct SkinLayout {
    skin: Option<String>,
    layout: Option<eq_client_assets::ui::EquipmentLayout>,
}

impl SkinLayout {
    /// Reads `skin`'s layout, or the default skin's when that fails, unless this
    /// skin's is the one already read. True when the layout was read again.
    fn follow(&mut self, directory: Option<&std::path::Path>, skin: &str) -> bool {
        use eq_client_assets::ui::{DEFAULT_SKIN, equipment_layout};
        if self.skin.as_deref() == Some(skin) {
            return false;
        }
        self.skin = Some(skin.to_owned());
        self.layout = directory.and_then(|directory| {
            equipment_layout(directory, skin)
                .or_else(|error| {
                    if skin == DEFAULT_SKIN {
                        return Err(error);
                    }
                    warn!("Inventory layout of skin {skin} unavailable: {error}");
                    equipment_layout(directory, DEFAULT_SKIN)
                })
                .inspect_err(|error| warn!("Inventory skin layout unavailable: {error}"))
                .ok()
        });
        true
    }
}
#[derive(Component)]
pub(super) struct StoreCursor;
#[derive(Component)]
pub(super) struct SplitStack(InventorySlot);

#[derive(Clone, Copy, Eq, PartialEq)]
pub(super) struct RenderStamp {
    revision: u64,
    tab: Tab,
    open: bool,
    bank_open: bool,
    root: Entity,
    warning_color: [u8; 3],
    /// The world inventory's revision.
    inventory: u64,
}

/// Creates the inventory window, closed; the selector and its key open it.
pub(super) fn spawn(commands: &mut Commands) {
    cursor::spawn(commands);
    let frame = super::windows::frame(
        commands,
        super::windows::WindowId::Inventory,
        Node {
            width: px(600),
            max_width: percent(95),
            // Clear of the chat window below it on a 720-line screen.
            max_height: percent(55),
            overflow: Overflow::scroll_y(),
            padding: UiRect::all(px(8)),
            flex_direction: FlexDirection::Column,
            row_gap: px(6),
            display: Display::None,
            ..default()
        },
    );
    commands.entity(frame).insert((
        super::hud::HudRoot,
        Panel,
        super::windows::pointer::TakesWheel,
        ScrollPosition::default(),
    ));
    commands.entity(frame).with_children(|panel| {
        panel
            .spawn(Node {
                column_gap: px(6),
                ..default()
            })
            .with_children(|tabs| {
                for (tab, name) in [(Tab::Inventory, "Inventory"), (Tab::Bank, "Bank")] {
                    theme::button_with(tabs, TabButton(tab), name, Size::Label);
                }
            });
        panel.spawn((
            Status,
            Text::new("Inventory not received"),
            theme::font(Size::Body),
            TextColor(theme::INK),
        ));
        panel.spawn((
            HoverLabel,
            Text::new(SLOT_HELP),
            theme::font(Size::Body),
            TextColor(theme::INK_WARM),
            Node {
                min_height: px(14),
                ..default()
            },
        ));
        destruction::spawn(panel);
        ground_drop::spawn(panel);
        panel.spawn((
            Rows,
            Node {
                flex_direction: FlexDirection::Column,
                row_gap: px(3),
                ..default()
            },
        ));
    });
}

/// What the inventory's mouse does, shown until a slot is hovered.
const SLOT_HELP: &str = "Click a stack: quantity | Shift-click: whole stack | Ctrl-click: one | Right-click: use | Hold right: inspect | Ctrl+right-click: client chat link";

/// A line of the Titanium program's own string table.
#[derive(Clone, Copy)]
struct ProgramLine {
    string_id: u32,
    /// What it says where the install's table is missing.
    words: &'static str,
    colour: u32,
}

/// Said to a Bard who uses an item while a song is up (0x51a306).
const STOP_SINGING: ProgramLine = ProgramLine {
    string_id: 12082,
    words: "You must stop singing to cast this spell!",
    colour: 264,
};

/// Says the inventory's refusals in the chat, where the official client
/// says them; a skinned window has no line of its own for them.
pub(super) fn say_refusals(
    mut state: ResMut<InventoryState>,
    mut chat: ResMut<super::chat::ChatState>,
    messages: Option<Res<super::hud::messages::Messages>>,
    script: Option<ResMut<super::script::Script>>,
) {
    if state.held_back.is_some()
        && let Some(slot) = state.held_back.take()
        && let Some(mut script) = script
    {
        script.note(format!(
            "Item use in slot {} not sent: a cast or song is under way",
            slot.0
        ));
    }
    if state.refused.is_empty() && state.said.is_empty() && state.refused_line.is_none() {
        return;
    }
    if let Some(line) = state.refused_line.take() {
        let empty = super::hud::messages::Messages::default();
        let messages = messages.as_deref().unwrap_or(&empty);
        chat.refuse(
            messages
                .said_text(line.string_id, line.words)
                .typed(line.colour),
        );
    }
    for line in std::mem::take(&mut state.said) {
        chat.history.push(line);
    }
    for refusal in std::mem::take(&mut state.refused) {
        chat.refuse(refusal);
    }
}

/// The put-away button. On a client that runs R46's forms it runs
/// `/autoinventory`'s routine for an item (0x51881c calls 0x47477f, read
/// R49-8 b). Its coin path is the window's own (0x517ebb), taken here as the
/// same purse move (inferred, checklist 6.490). Its sound 0x92 isn't played:
/// this client has no sound for it yet (6.490). Elsewhere it stores the
/// cursor item as before.
fn put_away(
    state: &mut InventoryState,
    settings: &crate::ViewerSettings,
    online: &mut super::online::OnlineState,
    sender: &crate::outbox::Outbox,
) {
    state.actions.split = None;
    if settings.0.installed_client.runs_r46_forms() {
        match state.auto_inventory(online, sender) {
            Ok(true) => (),
            Ok(false) => state.refuse("There is no room for that item.".into()),
            Err(error) => state.refuse(crate::outbox::window_line(&error)),
        }
    } else {
        state.actions.auto_store = true;
    }
}

/// Left-click moves items. Right-tap uses an item and a hold inspects it.
#[allow(clippy::too_many_arguments)]
pub(super) fn input(
    mut keys: ParamSet<(crate::keys::Keys, ResMut<super::keys::Typing>)>,
    right: right_button::Buttons,
    mut online: ResMut<super::online::OnlineState>,
    sender: ResMut<crate::outbox::Outbox>,
    (mut shown, skinned, mut trade): (
        ResMut<super::windows::Shown>,
        Res<crate::skinned::Skinned>,
        ResMut<crate::trade::TradeState>,
    ),
    (spells, settings, options): (
        Res<crate::spellbook::SpellNames>,
        Res<crate::ViewerSettings>,
        Option<Res<crate::options::OptionsState>>,
    ),
    tabs: crate::clicks::Clicks<TabButton>,
    clicks: crate::clicks::Clicks<SlotButton>,
    (store, split_buttons): (
        crate::clicks::Clicks<StoreCursor>,
        crate::clicks::Clicks<interaction::SplitAction>,
    ),
    stack_counts: Query<(&Interaction, &SplitStack), Changed<Interaction>>,
    mut state: ResMut<InventoryState>,
    mut items: ResMut<super::items::ItemState>,
    escape: Res<super::escape::Escape>,
    mut chat: Option<ResMut<super::chat::ChatState>>,
) {
    state.follow_bank(online.world());
    let (alt, ctrl, shift, focused) = {
        let keys = keys.p0();
        (
            keys.input
                .any_pressed([KeyCode::AltLeft, KeyCode::AltRight]),
            keys.input
                .any_pressed([KeyCode::ControlLeft, KeyCode::ControlRight]),
            keys.input
                .any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]),
            keys.has_keyboard(),
        )
    };
    if *escape == super::escape::Escape::Inventory {
        state.actions.auto_store = false;
        state.cancel_split();
        if state.actions.pending.is_none() {
            state.actions.message.clear();
        }
        state.revision = state.revision.wrapping_add(1);
    }
    // A closed inventory ends its own actions; slots in an open bag or bank
    // still take clicks.
    if !shown.is_open(super::windows::WindowId::Inventory) && !state.picking_merchant() {
        state.actions.auto_store = false;
        state.actions.split = None;
    }
    // A nested quantity button consumes the click before its enclosing item slot.
    if let Some((_, stack)) = stack_counts
        .iter()
        .find(|(interaction, _)| **interaction == Interaction::Pressed)
    {
        state.left_click_slot(stack.0, shift, ctrl, &mut online, &sender);
        return;
    }
    if store.any() {
        put_away(&mut state, &settings, &mut online, &sender);
    }
    state.store_cursor(&mut online, &sender);
    for action in split_buttons.iter() {
        state.split_action(*action, &mut online, &sender);
    }
    for tab in tabs.iter() {
        if tab.0 != Tab::Bank || state.bank_open(online.world()) {
            state.tab = tab.0;
        }
    }
    match right.action(&mut state.right_button, &online) {
        Some(right_button::Action::Inspect(slot)) => {
            if let Some(item) = online.world().inventory().items().get(&slot.slot) {
                items.open_received(item.details.clone());
            }
        }
        Some(right_button::Action::Close(id)) => items.close_held(id.item),
        Some(right_button::Action::Tap(slot)) if ctrl && !shift && !alt => {
            if let Some(chat) = chat.as_deref_mut() {
                let written = chat.write_line(&mut keys.p1(), sender.scripted(), |chat| {
                    chat.compose_owned_link(slot.slot, &online)
                });
                if let Err(reason) = written {
                    chat.refuse(reason);
                }
            }
        }
        Some(right_button::Action::Tap(slot)) if focused && !alt && !ctrl && !shift => {
            let mut moved = None;
            right_click(
                slot.slot,
                &online,
                &sender,
                &mut shown,
                &mut state,
                |state| {
                    moved = use_clicked(
                        state,
                        (slot.slot, online.world().target().selected),
                        (&online, &sender),
                        &spells,
                        &settings,
                        &options.map_or_else(Default::default, |options| options.options.qol),
                    );
                },
            );
            super::target::after_cast(&mut online, &sender, moved);
        }
        _ => {}
    }
    // A slot a hold picks up from is clicked when its quick press is let go
    // (`crate::clicks::Clicks`).
    if let Some(SlotButton(slot)) = clicks.iter().next() {
        if skinned.has(super::windows::WindowId::Merchant)
            && !online
                .world()
                .inventory()
                .items()
                .contains_key(&InventorySlot::CURSOR)
            && trade.offer(slot.0)
        {
            // Choosing a sale item precedes the pickup shortcuts. Only
            // the separate Sell action can request a sale.
            return;
        }
        state.left_click_slot(*slot, shift, ctrl, &mut online, &sender);
    }
}

/// Uses the item in a slot, on right-button release, on the target. Gives
/// what [`InventoryState::use_slot`] does.
#[must_use]
fn use_clicked(
    state: &mut InventoryState,
    (slot, target): (InventorySlot, Option<u16>),
    (online, sender): (&super::online::OnlineState, &crate::outbox::Outbox),
    spells: &crate::spellbook::SpellNames,
    settings: &crate::ViewerSettings,
    qol: &eq_client_core::qol::Settings,
) -> Option<eq_client_core::world::TargetMove> {
    state.use_slot(slot, (online, spells, qol), sender, target, || {
        super::invisibility::drop_before_cast(
            online.world(),
            sender,
            spells,
            settings.0.installed_client,
        )
    })
}

/// Breaks a song off for an item clicked while singing, then uses the item
/// once the song has stopped (`Fix::UseItemsWhileSinging`). Singing again is
/// the melody's step ([`super::hud::melody::melody`]).
pub(super) fn song_break(
    mut state: ResMut<InventoryState>,
    mut online: ResMut<super::online::OnlineState>,
    sender: ResMut<crate::outbox::Outbox>,
    (spells, settings, options): (
        Res<crate::spellbook::SpellNames>,
        Res<crate::ViewerSettings>,
        Option<Res<crate::options::OptionsState>>,
    ),
    real: crate::real_clock::RealClock,
) {
    let now = real.now();
    // Where the stop can't be sent the outbox says why, and the song goes on.
    if let Some(item) = state.take_song_break()
        && online.world().song_to_break().is_some()
        && super::hud::melody::stop_song(&online, &sender)
    {
        online.break_song(item, now);
    }
    if let Some(item) = online.take_song_break_item(now) {
        let moved = use_clicked(
            &mut state,
            (item.slot, item.target),
            (&online, &sender),
            &spells,
            &settings,
            &options.map_or_else(Default::default, |options| options.options.qol),
        );
        super::target::after_cast(&mut online, &sender, moved);
    }
}

/// Right-clicking a carried item: with the skin's bag windows, a bag opens
/// a book or note requests its text. Top-level items can activate their
/// poison, meal or click effect.
fn right_click(
    slot: InventorySlot,
    online: &super::online::OnlineState,
    sender: &crate::outbox::Outbox,
    shown: &mut super::windows::Shown,
    state: &mut InventoryState,
    click_effect: impl FnOnce(&mut InventoryState),
) {
    if online.world().ability_reply_pending() {
        return;
    }
    let Some(item) = online.world().inventory().items().get(&slot) else {
        return;
    };
    let casting = online.world().casting();
    let top_level = (0..32).contains(&slot.0);
    let poison = top_level && item.rules.item_type == eq_client_core::poisons::POISON_ITEM_TYPE;
    let meal =
        top_level && eq_client_core::food::Meal::of_item_type(item.rules.item_type).is_some();
    let held = if item.bag_slots > 0 || item.book.is_some() {
        casting.holds_courtesy()
    } else if poison || meal {
        casting.holds_actions()
    } else {
        // A click effect meets its own hold in `InventoryState::use_slot`,
        // which answers for it.
        false
    };
    if held && sender.scripted() {
        state.held_back = Some(slot);
    }
    if held || (8000..=8031).contains(&slot.0) {
        return;
    }
    if item.bag_slots > 0 {
        crate::item_slots::toggle_bag(shown, slot);
    } else if item.book.is_some() {
        // Outbox owns posting refusals and shows them in chat. A successful
        // post opens nothing; the book or note waits for the server's text.
        state.read_slot(slot, online, sender);
    } else if poison {
        // A poison goes on the weapon from a top-level slot, the cursor
        // included: the program's item use passes only slots below 0x20
        // (read R49-1 a), so one in a bag falls to the ordinary use. The
        // session sits the player and waits; the server's own record takes
        // the poison out (6.493).
        let _ = sender.post(online.world(), |stamp| {
            eq_client_core::ClientCommand::Poison(stamp.on(PoisonCommand::Apply { slot }))
        });
    } else if meal {
        let _ = sender.post(online.world(), |stamp| {
            eq_client_core::ClientCommand::Food(stamp.on(FoodCommand::Consume { slot }))
        });
    } else if top_level && item.activation.effect.is_some() {
        click_effect(state);
    }
}

fn visible_slots(inventory: &Inventory, tab: Tab) -> Vec<InventorySlot> {
    let roots: Vec<_> = match tab {
        Tab::Inventory => (0..31).map(InventorySlot).collect(),
        Tab::Bank => (2000..=2007).map(InventorySlot).collect(),
    };
    let mut slots = Vec::new();
    for root in roots {
        slots.push(root);
        if let Some(item) = inventory.items().get(&root) {
            slots.extend((0..item.bag_slots).filter_map(|index| root.child(index)));
        }
    }
    // Preserve unusual addresses and partial child-only updates visibly.
    if tab == Tab::Inventory {
        for slot in inventory.items().keys() {
            if !slot.is_equipment() && slot.0 < 2000 && !slots.contains(slot) {
                slots.push(*slot);
            }
        }
    }
    slots
}

/// Rebuilds rows only when contents or the selected tab change.
#[allow(clippy::too_many_arguments)]
pub(super) fn update(
    mut commands: Commands,
    (state, shown, options): (
        Res<InventoryState>,
        Res<super::windows::Shown>,
        Res<super::options::OptionsState>,
    ),
    online: Res<super::online::OnlineState>,
    settings: Res<super::ViewerSettings>,
    mut art: super::sheets::Art,
    skin: Res<super::skin::UiSkin>,
    mut skin_layout: Local<SkinLayout>,
    figure: Option<Res<super::paperdoll::PaperdollImage>>,
    mut previous: Local<Option<RenderStamp>>,
    mut panels: Query<&mut Node, (With<Panel>, Without<TabButton>)>,
    rows: Query<Entity, With<Rows>>,
    mut statuses: Query<&mut Text, With<Status>>,
    mut tabs: Query<(&TabButton, &mut BackgroundColor, &mut Node), Without<Panel>>,
) {
    for mut panel in &mut panels {
        panel.show(shown.is_open(super::windows::WindowId::Inventory));
    }
    let Ok(root) = rows.single() else {
        return;
    };
    let directory = settings.0.eq_directory.as_deref();
    // Equipment follows the skin's inventory window; without one, a labeled grid.
    if skin_layout.follow(directory, &skin.0) {
        *previous = None;
    }
    let inventory = online.world().inventory();
    let bank_open = state.bank_open(online.world());
    let stamp = RenderStamp {
        revision: state.revision,
        tab: state.tab,
        open: shown.is_open(super::windows::WindowId::Inventory),
        bank_open,
        root,
        inventory: inventory.revision(),
        warning_color: options.options.bag_warning_color,
    };
    if *previous == Some(stamp) {
        return;
    }
    *previous = Some(stamp);
    for mut status in &mut statuses {
        status.0 = if state.demo {
            "Offline demo: moves settle here, not on a server".into()
        } else if inventory.awaiting_correction() {
            "Server corrected the inventory; waiting for the remaining slots".into()
        } else if inventory.stale() {
            "Contents may be outdated - awaiting refresh".into()
        } else if !inventory.received() {
            "Inventory not received in full".into()
        } else if inventory.ground_drop_projected() {
            "Drop submitted. Its inventory change is not confirmed.".into()
        } else {
            String::new()
        };
    }
    for mut status in &mut statuses {
        if inventory.bandage_stock_pending() {
            status.0 = "Bandage stock is awaiting a server update".into();
        } else if inventory.received() && !inventory.stale() && !state.actions.message.is_empty() {
            status.0.clone_from(&state.actions.message);
        } else if inventory.predicted() && !inventory.stale() && !state.demo {
            status.0 = "Move sent; contents include local prediction".into();
        }
    }
    if !bank_open && state.tab == Tab::Bank {
        return;
    }
    for (tab, mut color, mut node) in &mut tabs {
        node.display = if tab.0 == Tab::Bank && !bank_open {
            Display::None
        } else {
            Display::Flex
        };
        color.0 = theme::button(true, tab.0 == state.tab, Interaction::None);
    }
    commands.entity(root).despawn_children();
    commands.entity(root).with_children(|list| {
        layout::contents(
            list,
            View {
                state: &state,
                inventory,
                warning_color: stamp.warning_color,
            },
            skin_layout.layout.as_ref().map(|layout| layout::Paperdoll {
                layout,
                figure: figure.as_deref(),
            }),
            &mut art,
        );
    });
}

/// Highlights squares and shows full names without crowding the slot grid.
pub(super) fn feedback(
    online: Res<super::online::OnlineState>,
    trade: Res<crate::trade::TradeState>,
    mut slots: Query<(&SlotButton, &Interaction, &mut BorderColor)>,
    mut skin_slots: Query<(&SlotButton, &mut Outline)>,
    mut labels: Query<&mut Text, With<HoverLabel>>,
) {
    let mut description = SLOT_HELP.to_owned();
    let inventory = online.world().inventory();
    for (slot, interaction, mut border) in &mut slots {
        let item = inventory.items().get(&slot.0);
        let hovered = *interaction != Interaction::None;
        let tint = if trade.selected_sale(online.world(), slot.0.0)
            || (slot.0 == InventorySlot::CURSOR && item.is_some())
        {
            theme::FOCUS
        } else if hovered {
            theme::EDGE_HOVER
        } else if item.is_some() {
            theme::EDGE_HELD
        } else {
            theme::EDGE
        };
        border.set_if_neq(BorderColor::all(tint));
        if hovered {
            let value = item.map_or_else(
                || {
                    if inventory.received() && !inventory.stale() {
                        "Empty".into()
                    } else {
                        "Unknown".into()
                    }
                },
                |item| {
                    let count =
                        displayed_stack_count(item).map_or_else(String::new, |n| format!(" x{n}"));
                    let charges = if item.stack_count.is_none() && item.charges > 0 {
                        format!(", {} charges", item.charges)
                    } else {
                        String::new()
                    };
                    format!("{}{count}{charges}", item.details.name)
                },
            );
            description = if inventory.bandage_stock_uncertain(slot.0) {
                format!("{}: {value} (bandage stock unconfirmed)", slot.0.label())
            } else {
                format!("{}: {value}", slot.0.label())
            };
            if (0..32).contains(&slot.0.0)
                && let Some(effect) = item.and_then(|item| item.activation.effect.as_ref())
            {
                use std::fmt::Write;
                let _ = write!(
                    description,
                    "\nRight-click: use spell {} (level {})",
                    effect.spell_id, effect.required_level
                );
            }
        }
    }
    // Skinned slots have no layout border. Outline selection without
    // changing their icon size or pointer geometry (native checked bit0x51a891).
    for (slot, mut outline) in &mut skin_slots {
        let width = px(if trade.selected_sale(online.world(), slot.0.0) {
            1.0
        } else {
            0.0
        });
        if outline.width != width {
            outline.width = width;
        }
    }
    for mut text in &mut labels {
        if text.0 != description {
            text.0.clone_from(&description);
        }
    }
}

/// Whether the pointer is over the drawer, which keeps the camera still.
pub(super) fn hover(
    pointer: super::windows::pointer::Pointer,
    panels: Query<(&UiGlobalTransform, &ComputedNode), With<Panel>>,
    shown: Res<super::windows::Shown>,
    mut state: ResMut<InventoryState>,
) {
    state.hovered = false;
    if !shown.is_open(super::windows::WindowId::Inventory) {
        return;
    }
    let Some(cursor) = pointer.point().map(|point| point.at) else {
        return;
    };
    for (transform, node) in &panels {
        if super::windows::contains(cursor, transform, node) {
            state.hovered = true;
        }
    }
}

/// The offline preview settles its own moves, as a server would: they
/// reach the world as news. Only the preview runs this.
pub(crate) fn settle(
    mut state: ResMut<InventoryState>,
    mut online: ResMut<super::online::OnlineState>,
    real: crate::real_clock::RealClock,
) {
    tell(&mut state, &mut online, real.now());
}

/// Gives the world the demo's news and follows what it changed.
fn tell(
    state: &mut InventoryState,
    online: &mut super::online::OnlineState,
    now: std::time::Instant,
) {
    use eq_client_core::{WorldEvent, WorldUpdate, world::NoSpells};
    for update in std::mem::take(&mut state.demo_news) {
        let news = WorldUpdate::Game(WorldEvent::Inventory(update));
        if online.tell(&news, now, &NoSpells).inventory {
            state.refresh(online.world().inventory().stale());
        }
    }
}

/// How the inventory binds its own buttons: Destroy, the alternate
/// advancement and Skills buttons, and the purse's coin boxes.
pub(crate) struct Skin;

/// The inventory's figure: the paperdoll in the skin's frame. An item
/// dropped on it goes where it fits, as the skin's tooltip says.
fn figure(
    window: &mut ChildSpawnerCommands,
    view: &eq_client_assets::sidl::View,
    inside: &eq_client_assets::ui::Area,
) {
    let area = view.area;
    let mut node = crate::skinned::at(
        inside.x + area.x,
        inside.y + area.y,
        area.width,
        area.height,
    );
    node.justify_content = JustifyContent::Center;
    node.align_items = AlignItems::Center;
    node.overflow = Overflow::clip();
    let mut figure = window.spawn((
        crate::controls_base::Button,
        StoreCursor,
        // The figure takes the cursor's item as the press begins, as a place
        // does.
        crate::clicks::OnPress,
        node,
        BackgroundColor(theme::WELL),
    ));
    if let Some(tooltip) = &view.tooltip {
        figure.insert(crate::tooltip::Tooltip(tooltip.clone()));
    }
    let figure = figure.id();
    window.commands().queue(move |world: &mut World| {
        let Some(paperdoll) = world.get_resource::<crate::paperdoll::PaperdollImage>() else {
            return;
        };
        // The figure keeps its proportions inside the frame.
        let scale = (area.width / paperdoll.size.x).min(area.height / paperdoll.size.y);
        let picture = (
            ImageNode::new(paperdoll.handle.clone()),
            Node {
                width: px(paperdoll.size.x * scale),
                height: px(paperdoll.size.y * scale),
                ..default()
            },
        );
        if let Ok(mut figure) = world.get_entity_mut(figure) {
            figure.with_child(picture);
        }
    });
}

impl crate::skinned::SkinWindow for Skin {
    fn draws_view(
        &self,
        window: &mut ChildSpawnerCommands<'_>,
        view: &eq_client_assets::sidl::View,
        inside: &eq_client_assets::ui::Area,
    ) -> bool {
        let ours = view.name == "IW_CharacterView";
        if ours {
            figure(window, view, inside);
        }
        ours
    }

    fn button(&self, id: &str, _owner: crate::windows::WindowId) -> Option<crate::skinned::Bound> {
        match id {
            "IW_Destroy" => Some(crate::skinned::Bound::carries(destruction::Action::Select)),
            "IW_AltAdvBtn" => Some(crate::skinned::toggles(
                crate::windows::WindowId::AlternateAdvancement,
            )),
            "IW_Skills" => Some(crate::skinned::toggles(crate::windows::WindowId::Skills)),
            _ => crate::coins::skin_box(id),
        }
    }
}

#[cfg(test)]
mod tests;
