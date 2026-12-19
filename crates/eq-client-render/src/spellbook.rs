//! Paged view of the server's indexed spellbook: the skin's book where the
//! installation has one (`skinned`), or else the client's own list.
use crate::hud::action_bar::BookChange;
use crate::theme::{self, Size};
use bevy::prelude::*;
use eq_client_core::{SpellbookCommand, stamp::Stamped};
mod lines;
mod scribe;
pub(crate) mod search;
mod seat;
pub(crate) mod sets;
pub(crate) mod skinned;
pub(super) use lines::say as say_book_lines;
pub(super) use scribe::presentation as scribe_presentation;
pub(super) use seat::{cadence, seat};
#[cfg(test)]
pub(crate) use skinned::Entry;
pub(crate) use skinned::{BookHand, BookPlace, PLACES, TurnsPages};
pub(super) use skinned::{
    clicks as book_clicks, frames as book_frames, memorize as memorize_held,
    present as book_present,
};

/// Keeps an open book above the bottom HUD at the default viewport size.
pub(super) const ROWS_PER_PAGE: usize = 8;

#[derive(Component)]
pub(super) struct BookFrame;
#[derive(Component)]
pub(super) struct BookText;
#[derive(Component)]
pub(super) struct GemHint;
#[derive(Component)]
pub(super) struct PageButton(bool);
#[derive(Component)]
pub(super) struct BookEntry(pub(super) usize);
#[derive(Component)]
pub(super) struct GemChoice(pub(super) u8);
#[derive(Component)]
pub(super) struct ScribeCursor;

#[derive(Resource, Default)]
pub(super) struct BookView {
    /// The client's own list's page.
    pub(super) page: usize,
    /// The skin's book's open pages: the first two are 0, the next two 1.
    pub(crate) spread: usize,
    search: search::Search,
}

impl BookView {
    /// The original skin spread or the independently paged search results.
    pub(crate) fn displayed_spread(&self) -> usize {
        if self.search.active() {
            self.search.page
        } else {
            self.spread
        }
    }

    pub(super) fn row_spell(
        &self,
        book: Option<&eq_client_core::SpellBook>,
        row: usize,
    ) -> Option<u32> {
        if self.search.active() {
            let &(slot, spell) = self
                .search
                .entries
                .get(self.search.page * ROWS_PER_PAGE + row)?;
            return skinned::Entry { slot, spell }.kept(book).then_some(spell);
        }
        book?
            .slots()
            .iter()
            .flatten()
            .nth(self.page * ROWS_PER_PAGE + row)
            .copied()
    }
}

type BookRows<'w, 's> = Query<
    'w,
    's,
    (
        Ref<'static, Interaction>,
        &'static BookEntry,
        &'static mut Text,
        &'static mut Node,
        &'static mut BackgroundColor,
    ),
    (Without<BookText>, Without<BookFrame>),
>;

/// The spell chosen in the book and what the book says about it; a new
/// admission or a camp starts it over.
#[derive(Resource, Default)]
pub(super) struct BookSelection {
    deletion: super::book_delete::Confirmation,
    selected: Option<u32>,
    /// Searches preserve the exact slot as well as the ID, even for duplicate IDs.
    search_slot: Option<usize>,
    location: Option<(u32, usize)>,
    message: String,
    reply_revision: u64,
}

impl BookSelection {
    /// Follows a selected spell only when a book update changes its displayed position.
    fn relocated_page(&mut self, entries: &[(usize, u32)]) -> Option<usize> {
        let location = self.selected.and_then(|id| {
            entries
                .iter()
                .position(|(_, spell)| *spell == id)
                .map(|index| (id, index))
        });
        let page = match (self.location, location) {
            (Some((old_id, old_index)), Some((id, index)))
                if old_id == id && old_index != index =>
            {
                Some(index / ROWS_PER_PAGE)
            }
            _ => None,
        };
        self.location = location;
        page
    }
    /// Releases queued UI state when the worker or server publishes action progress.
    fn receive_reply(&mut self, revision: u64) {
        if self.reply_revision != revision {
            self.deletion = super::book_delete::Confirmation::default();
            self.message.clear();
            self.reply_revision = revision;
        }
    }
}

use eq_client_core::world::ClientWorld;
pub(crate) use eq_client_state::spell_names::{DisciplineSpell, SpellNames};

/// Builds a compact movable book; empty and unavailable books remain distinct.
pub(super) fn spawn(commands: &mut Commands) {
    let frame = super::windows::frame(
        commands,
        super::windows::WindowId::Spellbook,
        Node {
            width: px(310),
            display: Display::None,
            flex_direction: FlexDirection::Column,
            padding: UiRect::all(px(8)),
            row_gap: px(4),
            ..default()
        },
    );
    commands
        .entity(frame)
        .insert((BookFrame, super::hud::HudRoot));
    commands.entity(frame).with_children(|parent| {
        parent
            .spawn(Node {
                flex_direction: FlexDirection::Column,
                row_gap: px(4),
                ..default()
            })
            .with_children(spawn_body);
    });
}

/// Keeps refreshed rows inside one collapsible container beneath the title bar.
fn spawn_body(parent: &mut ChildSpawnerCommands) {
    search::spawn(parent, Node::default());
    sets::ui::spawn(parent, None);
    super::book_delete::spawn(parent);
    parent.spawn((
        Text::new(""),
        theme::font(Size::Heading),
        TextColor(theme::INK_BRIGHT),
        BookText,
    ));
    parent
        .spawn((
            Button,
            ScribeCursor,
            crate::outbox::Needs::Capability(eq_client_core::Capability::Spellbook),
            Node {
                padding: UiRect::all(px(6)),
                ..default()
            },
            BackgroundColor(theme::BUTTON),
        ))
        .with_child((
            scribe::Label,
            Text::new("Scribe cursor scroll"),
            TextColor(theme::INK_BRIGHT),
            theme::font(Size::Label),
        ));
    for index in 0..ROWS_PER_PAGE {
        parent
            .spawn((
                Button,
                BookEntry(index),
                Text::new(""),
                theme::font(Size::Heading),
                Node {
                    min_height: px(26),
                    padding: UiRect {
                        left: px(32),
                        ..UiRect::all(px(4))
                    },
                    ..default()
                },
                BackgroundColor(theme::INSET),
            ))
            .with_child(super::spell_icons::artwork(
                super::spell_icons::Source::Book(index),
                22.0,
            ));
    }
    gem_choices(parent);
    parent
        .spawn(Node {
            column_gap: px(8),
            ..default()
        })
        .with_children(|row| {
            for (next, label) in [(false, "Previous"), (true, "Next")] {
                theme::button_with(row, PageButton(next), label, Size::Label);
            }
        });
}

/// Browses known spells and requests gem assignments without predicting server state.
#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
pub(super) fn update(
    shown: Res<super::windows::Shown>,
    (keys, inspection): (crate::keys::Keys, Option<Res<crate::spell_info::Gesture>>),
    names: Res<SpellNames>,
    mut frames: Query<&mut Node, With<BookFrame>>,
    mut text: BookLabels,
    buttons: crate::clicks::Clicks<PageButton>,
    mut state: ResMut<BookView>,
    mut rows: BookRows,
    (mut gems, gem_clicks): (GemChoices, crate::clicks::Clicks<GemChoice>),
    online: Option<Res<super::online::OnlineState>>,
    outbox: Option<ResMut<crate::outbox::Outbox>>,
    mut selection: ResMut<BookSelection>,
    actions: BookActions,
    real: crate::real_clock::RealClock,
) {
    let (scribe, (mut deletion, deletion_clicks), mut requests, options) = actions;
    // Asking before a deletion, unless the player turned it off.
    let asks = options.is_none_or(|options| {
        options
            .options
            .qol
            .on(eq_client_core::qol::Fix::AskBeforeDeletingSpells)
    });
    let world = super::online::world(online.as_deref());
    selection.receive_reply(world.book_action_revision());
    let accepts_input = keys.focused();
    let open = shown.is_open(super::windows::WindowId::Spellbook);
    for mut node in &mut frames {
        node.display = if open { Display::Flex } else { Display::None };
    }
    if !open {
        selection.deletion.cancel();
        return;
    }
    let pending = scribe_pending(world) || selection.deletion.queued;
    if !pending && accepts_input && scribe.any() {
        selection.message = match request_scribe(
            online.as_deref(),
            world.spell_book(),
            outbox.as_deref(),
            &names,
        ) {
            Ok((spell, receipt)) => {
                note(
                    requests.as_deref_mut(),
                    (BookChange::Scribe, spell, receipt),
                    format!("Scribing {}", names.label(spell)),
                    real.now(),
                );
                String::new()
            }
            Err(error) => crate::outbox::window_line(&error),
        };
    }
    let state = &mut *state;
    let searching = state.search.active();
    let ordinary = (!searching).then(|| known_entries(world.spell_book()));
    let entries = ordinary.as_deref().unwrap_or(&state.search.entries);
    if selection.selected.is_some_and(|selected| {
        searching != selection.search_slot.is_some()
            || !entries.iter().any(|(slot, id)| {
                *id == selected && selection.search_slot.is_none_or(|picked| picked == *slot)
            })
    }) {
        selection.selected = None;
        selection.search_slot = None;
        selection.location = None;
    }
    let pages = entries.len().div_ceil(ROWS_PER_PAGE).max(1);
    if !searching && let Some(page) = selection.relocated_page(entries) {
        state.page = page;
    }
    let page = if searching {
        &mut state.search.page
    } else {
        &mut state.page
    };
    let old_page = *page;
    turn_page(&buttons, page, accepts_input);
    *page = (*page).min(pages - 1);
    let row_clicks = accepts_input
        && !inspection.as_deref().is_some_and(|g| g.left)
        && !state.search.changed
        && (!searching || *page == old_page);
    refresh_rows(
        &mut rows,
        entries,
        *page,
        &mut selection,
        &names,
        (row_clicks, searching),
    );
    if searching {
        selection.deletion.cancel();
    } else {
        let edit_pending = book_edit_pending(world) || selection.deletion.queued;
        delete_input(
            &deletion_clicks,
            &mut selection,
            (world, outbox.as_deref()),
            &names,
            (accepts_input && !edit_pending, asks),
        );
    }
    refresh_actions(
        &mut deletion,
        &selection.deletion,
        !searching && !book_edit_pending(world),
    );
    let clicked_gems: Vec<u8> = gem_clicks.iter().map(|GemChoice(gem)| *gem).collect();
    let (requested, gem_hint) = refresh_gems(
        (&mut gems, &clicked_gems),
        world,
        selection.selected,
        &names,
        memorize_pending(world) || selection.deletion.queued,
        accepts_input,
    );
    if let Some(gem) = requested {
        let queued = request_memorize(
            online.as_deref(),
            world.spell_book(),
            outbox.as_deref(),
            (selection.selected, selection.search_slot),
            gem,
            &names,
        );
        selection.message = match queued {
            Ok((spell, receipt)) => {
                let label = format!("Memorizing {} into gem {}", names.label(spell), gem + 1);
                note(
                    requests.as_deref_mut(),
                    (BookChange::Memorize, spell, receipt),
                    label,
                    real.now(),
                );
                String::new()
            }
            Err(error) => crate::outbox::window_line(&error),
        };
    }
    let label = book_label(
        world,
        &names,
        &selection,
        entries,
        (*page, pages),
        searching,
    );
    refresh_labels(&mut text, &label, gem_hint.as_deref());
}

/// Names the queued book change for the action bar, and says what it does
/// and to which spell, for the skin's book's gauges and the chat's lines.
fn note(
    requests: Option<&mut super::hud::action_bar::ActionRequests>,
    (change, spell, receipt): (BookChange, u32, crate::outbox::BookEditReceipt),
    label: String,
    now: std::time::Instant,
) {
    if let Some(requests) = requests {
        requests.book = Some(super::hud::action_bar::BookRequest {
            since: now,
            label,
            change,
            spell,
            receipt,
            began: false,
        });
    }
}

/// Updates book status and hover details without rebuilding the controls.
fn refresh_labels(text: &mut BookLabels, label: &str, gem_hint: Option<&str>) {
    for (mut value, hint) in text.iter_mut() {
        let content = if hint.is_some() {
            gem_hint.unwrap_or("Hover a gem to inspect its current spell")
        } else {
            label
        };
        if value.0 != content {
            value.0 = content.into();
        }
    }
}

/// Applies fresh page clicks only while the book accepts keyboard and pointer input.
fn turn_page(buttons: &crate::clicks::Clicks<PageButton>, page: &mut usize, enabled: bool) {
    for PageButton(next) in buttons.iter() {
        if enabled {
            *page = if *next {
                page.saturating_add(1)
            } else {
                page.saturating_sub(1)
            };
        }
    }
}

type BookActions<'w, 's> = (
    crate::clicks::Clicks<'w, 's, ScribeCursor>,
    (
        DeleteControls<'w, 's>,
        crate::clicks::Clicks<'w, 's, super::book_delete::Action>,
    ),
    Option<ResMut<'w, super::hud::action_bar::ActionRequests>>,
    Option<Res<'w, crate::options::OptionsState>>,
);

type DeleteControls<'w, 's> = Query<
    'w,
    's,
    (&'static super::book_delete::Action, &'static mut Node),
    (Without<BookFrame>, Without<BookEntry>),
>;

/// Replaces editing controls with confirmation controls for the pending selection.
fn refresh_actions(
    buttons: &mut DeleteControls,
    confirmation: &super::book_delete::Confirmation,
    visible: bool,
) {
    for (action, mut node) in buttons.iter_mut() {
        node.display = if visible && confirmation.visible(*action) {
            Display::Flex
        } else {
            Display::None
        };
    }
}

/// Processes deletion confirmation separately from gem assignment and
/// scribing; Delete spell asks for it unless the player turned that off.
fn delete_input(
    buttons: &crate::clicks::Clicks<super::book_delete::Action>,
    selection: &mut BookSelection,
    (world, outbox): (&ClientWorld, Option<&crate::outbox::Outbox>),
    names: &SpellNames,
    (enabled, asks): (bool, bool),
) {
    let session = outbox
        .and_then(|outbox| outbox.peek(world))
        .map(|stamp| stamp.session_id);
    selection
        .deletion
        .validate(session, selection.selected, world.spell_book());
    if !enabled {
        if !selection.deletion.queued {
            selection.deletion = super::book_delete::Confirmation::default();
        }
        return;
    }
    let Some(action) = buttons
        .iter()
        .find(|action| selection.deletion.visible(**action))
    else {
        return;
    };
    let result = selection.deletion.act(
        *action,
        (session, selection.selected, world.spell_book()),
        asks,
    );
    selection.message = match result {
        Err(error) => error.to_string(),
        // A change sent says nothing until the server answers; the outbox
        // says why one did not leave.
        Ok(Some(command)) => {
            if outbox.is_some_and(|outbox| outbox.send(world, command).is_ok()) {
                selection.deletion.queued = true;
            }
            String::new()
        }
        Ok(None) => match action {
            super::book_delete::Action::Select => format!(
                "Delete {} from the book? Confirm or Cancel.",
                names.label(selection.selected.unwrap_or(0))
            ),
            _ => "Deletion cancelled".into(),
        },
    };
}

/// Book actions wait for outstanding casts or server assignment confirmation.
pub(crate) fn action_pending(world: &ClientWorld) -> bool {
    world.casting().cast.is_some()
        || world.casting().pending.is_some()
        || book_answer_pending(world)
}

/// A memorization waits as other book actions do, except on the song a
/// Bard is singing ([I], read R49-48 a): the program's answer leaves the
/// song alone (R49-21c).
pub(crate) fn memorize_pending(world: &ClientWorld) -> bool {
    world.holds_spellbook(eq_client_core::SpellbookAction::Memorize) || book_answer_pending(world)
}

/// Book-slot edits retain independent request/answer holds, not an active cast.
pub(crate) fn book_edit_pending(world: &ClientWorld) -> bool {
    world.casting().pending.is_some() || book_answer_pending(world)
}

/// Scribing retains its stricter song rule with either option setting.
pub(crate) fn scribe_pending(world: &ClientWorld) -> bool {
    world.holds_spellbook(eq_client_core::SpellbookAction::Scribe) || book_answer_pending(world)
}

/// Titanium's update-driven memorization remains active while standing or
/// casting another gem. The worker progress distinguishes it from scribing.
pub(crate) fn titanium_memorizing(world: &ClientWorld) -> bool {
    let titanium = crate::generations::dialect(world.generation()).update_driven_memorizing;
    titanium
        && world.memorization_progress().is_some()
        && matches!(
            world.book_action(),
            Some(eq_client_core::BookActionStatus::Preparing)
        )
}

/// A book change the server hasn't settled yet.
fn book_answer_pending(world: &ClientWorld) -> bool {
    world.ability_reply_pending()
        || matches!(
            world.book_action(),
            Some(
                eq_client_core::BookActionStatus::Preparing
                    | eq_client_core::BookActionStatus::Submitted
                    | eq_client_core::BookActionStatus::AwaitingReply
            )
        )
}

type BookLabels<'w, 's> = Query<
    'w,
    's,
    (&'static mut Text, Option<&'static GemHint>),
    (Or<(With<BookText>, With<GemHint>)>, Without<BookEntry>),
>;

type GemChoices<'w, 's> = Query<
    'w,
    's,
    (
        Ref<'static, Interaction>,
        &'static GemChoice,
        &'static mut BackgroundColor,
    ),
    Without<BookEntry>,
>;

/// Styles current gem occupants and collects at most one fresh assignment click.
fn refresh_gems(
    (gems, clicked): (&mut GemChoices, &[u8]),
    world: &ClientWorld,
    selected: Option<u32>,
    names: &SpellNames,
    pending: bool,
    accepts_input: bool,
) -> (Option<u8>, Option<String>) {
    let mut gem_hint = None;
    let mut requested = None;
    for (interaction, GemChoice(gem), mut background) in gems.iter_mut() {
        let available = !pending && selected.is_some() && world.gem(usize::from(*gem)) != selected;
        background.0 = theme::button(available, false, *interaction);
        if *interaction != Interaction::None {
            gem_hint = Some(gem_description(
                *gem,
                &world.gems(),
                selected,
                names,
                pending,
            ));
        }
        if available && accepts_input && clicked.contains(gem) {
            requested = Some(*gem);
        }
    }
    (requested, gem_hint)
}

/// Applies selection before styling, and removes empty rows from layout and hit testing.
fn refresh_rows(
    rows: &mut BookRows,
    entries: &[(usize, u32)],
    page: usize,
    selection: &mut BookSelection,
    names: &SpellNames,
    (accepts_input, searching): (bool, bool),
) {
    for (interaction, row, _, _, _) in rows.iter() {
        if accepts_input && interaction.is_changed() && *interaction == Interaction::Pressed {
            let entry = entries.get(page * ROWS_PER_PAGE + row.0);
            selection.selected = entry.map(|(_, id)| *id);
            selection.search_slot = entry.filter(|_| searching).map(|(slot, _)| *slot);
        }
    }
    for (interaction, row, mut value, mut node, mut background) in rows.iter_mut() {
        if let Some((slot, id)) = entries.get(page * ROWS_PER_PAGE + row.0) {
            node.display = Display::Flex;
            value.0 = format!("{} | {}", slot + 1, names.label(*id));
            background.0 = if selection.selected == Some(*id)
                && selection.search_slot.is_none_or(|picked| picked == *slot)
            {
                theme::BUTTON_ON
            } else if *interaction == Interaction::Hovered {
                theme::BUTTON_HOVER
            } else {
                theme::INSET
            };
        } else {
            value.0.clear();
            node.display = Display::None;
        }
    }
}

/// Lists populated slots while preserving their original book indexes.
fn known_entries(book: Option<&eq_client_core::SpellBook>) -> Vec<(usize, u32)> {
    book.map(|book| {
        book.slots()
            .iter()
            .enumerate()
            .filter_map(|(slot, id)| id.map(|id| (slot, id)))
            .collect()
    })
    .unwrap_or_default()
}

fn book_label(
    world: &ClientWorld,
    names: &SpellNames,
    selection: &BookSelection,
    entries: &[(usize, u32)],
    (page, pages): (usize, usize),
    searching: bool,
) -> String {
    let mut label = if world.spell_book().is_none() {
        "Spellbook unavailable".into()
    } else if searching {
        if entries.is_empty() {
            "No matching spells".into()
        } else {
            format!("{} matches · Page {} / {}", entries.len(), page + 1, pages)
        }
    } else if entries.is_empty() {
        "No scribed spells".into()
    } else {
        format!("Page {} / {}", page + 1, pages)
    };
    if let Some(id) = selection.selected {
        use std::fmt::Write;
        let _ = write!(label, "\n{} | choose gem 1-8", names.label(id));
        let _ = write!(label, "\n{}", names.details(id));
    }
    if world.casting().pending.is_some() {
        label.push_str("\nWaiting for cast acknowledgement");
    } else if world.casting().cast.is_some() && memorize_pending(world) {
        label.push_str(
            "\nFinish or interrupt casting before memorizing; book edits remain available",
        );
    } else if !selection.message.is_empty() {
        label.push('\n');
        label.push_str(&selection.message);
    } else if let Some(status) = &world.book_action() {
        use eq_client_core::BookActionStatus;
        use std::fmt::Write;
        label.push('\n');
        match status {
            BookActionStatus::Preparing => label.push_str("Preparing spellbook action..."),
            BookActionStatus::Submitted => label.push_str("Submitted; waiting for server update"),
            BookActionStatus::AwaitingReply => {
                label.push_str("Waiting for matching server reply...");
            }
            BookActionStatus::Unconfirmed => {
                label.push_str("Spellbook change unconfirmed. Try a different edit.");
            }
            BookActionStatus::Confirmed => label.push_str("Server confirmed spellbook action"),
            BookActionStatus::Cancelled(reason) => {
                let _ = write!(label, "Cancelled: {reason}");
            }
            BookActionStatus::Rejected(reason)
                if reason == eq_client_core::abilities::PENDING_ASK_REASON => {}
            BookActionStatus::Rejected(reason) => {
                let _ = write!(label, "Rejected: {reason}");
            }
        }
    }
    label
}

/// Reserves hover space so buttons never shift beneath the pointer.
fn gem_hint() -> impl Bundle {
    (
        GemHint,
        Text::new("Hover a gem to inspect its current spell"),
        theme::font(Size::Body),
        TextColor(theme::INK),
        Node {
            height: px(44),
            flex_shrink: 0.0,
            overflow: Overflow::clip(),
            ..default()
        },
    )
}

fn gem_choices(parent: &mut ChildSpawnerCommands) {
    parent
        .spawn(Node {
            column_gap: px(4),
            ..default()
        })
        .with_children(|row| {
            for gem in 0..8u8 {
                row.spawn((
                    Button,
                    GemChoice(gem),
                    crate::outbox::Needs::Capability(eq_client_core::Capability::Spellbook),
                    Text::new(format!("{}", gem + 1)),
                    theme::font(Size::Heading),
                    Node {
                        width: px(32),
                        height: px(42),
                        padding: UiRect::top(px(26)),
                        justify_content: JustifyContent::Center,
                        ..default()
                    },
                    BackgroundColor(theme::BUTTON),
                ))
                .with_child(super::spell_icons::artwork(
                    super::spell_icons::Source::Gem(usize::from(gem)),
                    24.0,
                ));
            }
        });
    parent.spawn(gem_hint());
}

/// Identifies the authoritative current occupant before requesting a replacement.
fn gem_description(
    gem: u8,
    spells: &[Option<u32>; 8],
    selected: Option<u32>,
    names: &SpellNames,
    pending: bool,
) -> String {
    let current = spells.get(usize::from(gem)).copied().flatten();
    let occupant = current.map_or_else(|| "Empty".into(), |id| names.label(id));
    let action = match (selected, current) {
        _ if pending => "Wait for the current spell action",
        (Some(selected), Some(current)) if selected == current => "Already memorized here",
        (Some(_), Some(_)) => "Click to replace this spell",
        (Some(_), None) => "Click to memorize here",
        (None, _) => "Select a spell first",
    };
    format!("Gem {}: {occupant}\n{action}", gem + 1)
}

/// Validates a gem click and sends it without predicting the resulting spell state.
fn request_memorize(
    online: Option<&super::online::OnlineState>,
    book: Option<&eq_client_core::SpellBook>,
    outbox: Option<&crate::outbox::Outbox>,
    (selected, slot): (Option<u32>, Option<usize>),
    gem: u8,
    names: &SpellNames,
) -> anyhow::Result<(u32, crate::outbox::BookEditReceipt)> {
    use anyhow::{Context, ensure};
    let spell_id = selected.context("Select a spell first")?;
    ensure!(gem < 8, "Choose a gem from 1 to 8");
    let (online, outbox) = online.zip(outbox).context("Connect to memorize a spell")?;
    let slots = book.context("Spellbook unavailable")?.slots();
    ensure!(
        slot.map_or_else(
            || slots.contains(&Some(spell_id)),
            |slot| slots.get(slot) == Some(&Some(spell_id)),
        ),
        "The selected spell is no longer in the spellbook"
    );
    let receipt = outbox.post_book_edit(online.world(), |stamp| {
        eq_client_core::ClientCommand::Spellbook(stamp.on(SpellbookCommand::Memorize {
            preparation: Some(memorization_inputs(online.world(), names, spell_id)),
            gem,
            spell_id,
        }))
    })?;
    Ok((spell_id, receipt))
}

/// Installed facts for the worker's shared countdown. No verified effective
/// Bard stat provider exists here yet; retain its explicitly approximate path
/// rather than substituting profile attributes or a resource-capacity estimate.
pub(crate) fn memorization_inputs(
    world: &ClientWorld,
    names: &SpellNames,
    spell: u32,
) -> eq_client_core::MemorizationInputs {
    eq_client_core::MemorizationInputs {
        spell_level: world
            .player()
            .and_then(|player| player.class)
            .and_then(|class| names.class_level(spell, class)),
        bard: None,
    }
}

/// Sends the current cursor scroll without consuming or inserting it locally.
fn request_scribe(
    online: Option<&super::online::OnlineState>,
    book: Option<&eq_client_core::SpellBook>,
    outbox: Option<&crate::outbox::Outbox>,
    names: &SpellNames,
) -> anyhow::Result<(u32, crate::outbox::BookEditReceipt)> {
    use anyhow::Context;
    let (state, outbox) = online.zip(outbox).context("Connect to scribe a scroll")?;
    let stamp = outbox.stamp(state.world())?;
    let command = prepare_scribe(online, book, Some(stamp), None, names)?;
    let eq_client_core::ClientCommand::Spellbook(Stamped {
        command: SpellbookCommand::Scribe { spell_id, .. },
        ..
    }) = command
    else {
        anyhow::bail!("Scribe request was not a scribe");
    };
    let receipt = outbox.send_book_edit(state.world(), command)?;
    Ok((spell_id, receipt))
}

/// The item type the Titanium program takes as a scroll at the scribe
/// press (R27, 0x5572da; that type 20 means a scroll is inferred).
const SCROLL_ITEM_TYPE: u8 = 20;

/// Why a scroll is not scribed. On Titanium the program's own refusals come
/// in the order its scribe press tests them (program read R27, recording
/// checklist 6.463), each said by its string id; the rest are this
/// client's own guards for its model and say our words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum ScribeRefusal {
    /// A spell action is in flight. The program returns without a line
    /// while a memorization or scribe is in progress (R27 check 2); the
    /// cast test here is ours, kept silent the same way.
    Busy,
    /// Not a scroll, or one the player's class cannot use (R27 check 4,
    /// 181). The usability test 0x4192aa skips the race mask for a scroll
    /// (read R49-34 a); its deity and level tests need item fields this
    /// client doesn't have yet.
    NotUsable,
    /// The place clicked holds a spell (R27 check 5, 12051).
    PlaceTaken,
    /// The book holds the spell (R27 check 6, 12050), naming the cursor
    /// item (read R49-34 i, which corrects R27's spell name).
    AlreadyScribed(String),
    /// The player's class has no level for the spell, 255 (R27 check 7,
    /// 12047), naming the cursor item (read R49-34 i, which corrects R27's
    /// "no arguments").
    NoClassLevel(String),
    /// The spell's level for the player's class is above the player's
    /// (R27 check 7, 12048: the level, then the spell's name).
    Level { required: u8, spell: String },
    /// A stack of two or more on the cursor (R27 check 8, 6192).
    Stack,
    /// This client's own words.
    Own(String),
}

impl std::fmt::Display for ScribeRefusal {
    /// This client's words, where the installation lacks the program's.
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Busy => formatter.write_str("Wait for the current spell action"),
            Self::NotUsable => formatter.write_str("That is not a scroll you can scribe."),
            Self::PlaceTaken => {
                formatter.write_str("That place in the book holds a spell already.")
            }
            Self::AlreadyScribed(_) => formatter.write_str("The book has that spell already."),
            Self::NoClassLevel(_) => formatter.write_str("Your class cannot scribe that spell."),
            Self::Level { required, spell } => {
                write!(formatter, "You need level {required} to scribe {spell}.")
            }
            Self::Stack => formatter.write_str("Scribe one scroll, not a stack."),
            Self::Own(words) => formatter.write_str(words),
        }
    }
}

impl std::error::Error for ScribeRefusal {}

impl ScribeRefusal {
    /// What the chat says, in the installed client's words where it has
    /// them; nothing for the press's silent return.
    pub(super) fn said(
        &self,
        messages: &crate::hud::messages::Messages,
    ) -> Option<crate::chat::Said> {
        let fallback = self.to_string();
        Some(match self {
            Self::Busy => return None,
            Self::NotUsable => messages.said_text(181, &fallback),
            Self::PlaceTaken => messages.said_text(12051, &fallback),
            Self::AlreadyScribed(item) => {
                messages.said_or(12050, std::slice::from_ref(item), &fallback)
            }
            Self::NoClassLevel(item) => {
                messages.said_or(12047, std::slice::from_ref(item), &fallback)
            }
            Self::Level { required, spell } => {
                messages.said_or(12048, &[required.to_string(), spell.clone()], &fallback)
            }
            Self::Stack => messages.said_text(6192, &fallback),
            Self::Own(words) => crate::chat::Said::own(words.clone()),
        })
    }
}

/// Shares admission, cursor and book validation between presentation and
/// submission; the stamp is the one the outbox gives a command made now. The
/// scroll goes into the book's first empty place, or into the place given.
fn prepare_scribe(
    online: Option<&super::online::OnlineState>,
    book: Option<&eq_client_core::SpellBook>,
    stamp: Option<crate::outbox::Stamp>,
    place: Option<usize>,
    names: &SpellNames,
) -> Result<eq_client_core::ClientCommand, ScribeRefusal> {
    let own = |words: &str| ScribeRefusal::Own(words.into());
    let online = online.ok_or_else(|| own("Connect to scribe a scroll"))?;
    let stamp = stamp.ok_or_else(|| own("Connect to scribe a scroll"))?;
    let world = online.world();
    if crate::generations::dialect(world.generation()).scribe_press_read {
        titanium_press(world, book, place, names)?;
    }
    if world.inventory_moves_pending() {
        return Err(own("Wait for queued item moves before scribing"));
    }
    let inventory = world.inventory();
    if !inventory.received() || inventory.stale() {
        return Err(own("Inventory awaiting refresh"));
    }
    let book = book.ok_or_else(|| own("Spellbook unavailable"))?;
    let spell_id = inventory
        .items()
        .get(&eq_client_core::inventory::InventorySlot::CURSOR)
        .ok_or_else(|| own("Put a scroll on the cursor first"))?
        .scroll_spell
        .ok_or_else(|| own("The cursor item is not a spell scroll"))?;
    let slot = match place {
        Some(place) => place,
        None => book
            .slots()
            .iter()
            .position(Option::is_none)
            .ok_or_else(|| own("Spellbook is full"))?,
    };
    let slot = u16::try_from(slot).map_err(|error| own(&error.to_string()))?;
    book.scribe_packet(inventory, inventory.revision(), slot, spell_id)
        .map_err(|error| own(&error.to_string()))?;
    Ok(eq_client_core::ClientCommand::Spellbook(stamp.on(
        SpellbookCommand::Scribe {
            revision: inventory.revision(),
            slot,
            spell_id,
        },
    )))
}

/// The Titanium program's own tests at the scribe press, in its order (R27,
/// 0x55721c). Check 1 uses the outstanding reply count. Checks 3 and 9
/// are unread and retain the client's earlier behaviour.
/// The Mac-era program is unread: its press keeps this client's earlier
/// rules, with none of these.
fn titanium_press(
    world: &ClientWorld,
    book: Option<&eq_client_core::SpellBook>,
    place: Option<usize>,
    names: &SpellNames,
) -> Result<(), ScribeRefusal> {
    if scribe_pending(world) {
        return Err(ScribeRefusal::Busy);
    }
    // Check 3 is unread: with nothing on the cursor the later guards answer.
    let Some(item) = world
        .inventory()
        .items()
        .get(&eq_client_core::inventory::InventorySlot::CURSOR)
    else {
        return Ok(());
    };
    let player = world.player().filter(|player| player.level > 0);
    // The program's usability test skips the race mask for a scroll (read
    // R49-34 a), so only the class mask counts here.
    let usable = player
        .and_then(|player| player.class)
        .filter(|class| (1..=16).contains(class))
        .map(|class| item.details.classes & (1 << (class - 1)) != 0);
    if item.rules.item_type != SCROLL_ITEM_TYPE || usable == Some(false) {
        return Err(ScribeRefusal::NotUsable);
    }
    // A scroll that teaches no spell is left to the later guards (check 9
    // is unread).
    let Some(spell_id) = item.scroll_spell else {
        return Ok(());
    };
    if let Some(book) = book {
        if place.is_some_and(|place| book.slots().get(place).is_some_and(Option::is_some)) {
            return Err(ScribeRefusal::PlaceTaken);
        }
        if book.slots().contains(&Some(spell_id)) {
            return Err(ScribeRefusal::AlreadyScribed(item.details.name.clone()));
        }
    }
    // The spell's level for the player's class against the player's level,
    // from the installed spell data the program reads too; without that
    // data or the player's class and level the server decides.
    if let Some(player) = player
        && let Some(level) = player
            .class
            .and_then(|class| names.installed_scribe_level(spell_id, class))
    {
        if level == u8::MAX {
            return Err(ScribeRefusal::NoClassLevel(item.details.name.clone()));
        }
        if level > player.level {
            return Err(ScribeRefusal::Level {
                required: level,
                spell: names.label(spell_id),
            });
        }
    }
    if item.stack_count.is_some_and(|count| count >= 2) {
        return Err(ScribeRefusal::Stack);
    }
    Ok(())
}

#[cfg(test)]
mod tests;
