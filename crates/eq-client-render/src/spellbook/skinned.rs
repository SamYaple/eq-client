//! The skin's spellbook window (`SpellBookWnd`): two pages of the book's
//! places as the server keeps them, eight to a page, used through the
//! cursor and the gems as the installed client's own strings describe it
//! (inferred until a recording shows it): a left click puts a spell on the
//! cursor, and a click on a gem then memorizes it there; with a scroll on
//! the cursor, a left click on an empty place scribes it there. A right
//! click chooses a spell, a right click on another place then swaps the
//! two, and the Delete key deletes the chosen spell, each where the session
//! offers it; the client asks first unless the player turned that off
//! ([`Fix::AskBeforeDeletingSpells`]).
use super::{BookView, ScribeRefusal, SpellNames, action_pending, note, prepare_scribe};
use crate::chat::{ChatState, Said, system_line};
use crate::confirm::{Asked, Question};
use crate::hud::action_bar::{ActionRequests, BookChange};
use crate::outbox::BookEditReceipt;
use crate::windows::WindowId;
use bevy::prelude::*;
use eq_client_core::{
    BookActionStatus, Capability, ClientCommand, inventory::InventorySlot, qol::Fix,
};
use eq_client_core::{SpellbookCommand, stamp::Stamped};

pub(crate) use eq_client_core::BOOK_PLACES as PLACES;

/// A place on the open pages, by its number there (`SBW_Spell0` to
/// `SBW_Spell15`): the left page's eight, then the right's.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct BookPlace(pub(crate) u8);

/// One of the skin's arrows that turn the book's pages: forward (true) or
/// back.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct TurnsPages(pub(crate) bool);

/// The mark on a place whose spell a right click chose: the client's own,
/// as how the official client shows the choice is not known.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ChosenMark(pub(crate) u8);

/// A spell in the skin's book: its place in the book and the spell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Entry {
    pub(crate) slot: usize,
    pub(crate) spell: u32,
}

/// What the player does with the skin's book.
#[derive(Resource, Default)]
pub(crate) struct BookHand {
    /// The spell picked up from the book, which rides the cursor until a
    /// gem takes it, a click on an empty place drops it or the book closes.
    pub(crate) held: Option<Entry>,
    /// The spell a right click chose, which a right click on another place
    /// swaps with that place and the Delete key deletes.
    pub(crate) chosen: Option<Entry>,
    editing: Option<PendingEdit>,
}

/// A local edit awaiting a worker result in the admission where it was sent.
struct PendingEdit {
    kind: Edit,
    receipt: BookEditReceipt,
}

/// A change to the book's entries in flight.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Edit {
    Deleting,
    Moving,
}

impl Entry {
    /// The question whether to delete it.
    const fn deleting(self) -> Question {
        Question::DeleteSpell {
            slot: self.slot,
            spell: self.spell,
        }
    }

    /// Whether the book still keeps this spell in this place.
    pub(super) fn kept(self, book: Option<&eq_client_core::SpellBook>) -> bool {
        book.and_then(|book| book.slots().get(self.slot))
            .copied()
            .flatten()
            == Some(self.spell)
    }
}

impl BookView {
    /// The book's place a button on the open pages shows.
    pub(crate) const fn slot(&self, place: u8) -> usize {
        self.spread * PLACES + place as usize
    }

    /// The spell in the place a button on the open pages shows.
    pub(crate) fn spell(&self, book: Option<&eq_client_core::SpellBook>, place: u8) -> Option<u32> {
        self.entry(book, place).map(|entry| entry.spell)
    }

    fn entry(&self, book: Option<&eq_client_core::SpellBook>, place: u8) -> Option<Entry> {
        if self.search.active() {
            let &(slot, spell) = self
                .search
                .entries
                .get(self.search.page * PLACES + usize::from(place))?;
            let entry = Entry { slot, spell };
            return entry.kept(book).then_some(entry);
        }
        let slot = self.slot(place);
        let spell = book?.slots().get(slot).copied().flatten()?;
        Some(Entry { slot, spell })
    }
}

/// The places on the skin's book's open pages, under the pointer or not.
type Places<'w, 's> = Query<'w, 's, (&'static Interaction, &'static BookPlace)>;

/// The skin's book's arrows, as they are clicked.
type Arrows<'w, 's> = crate::clicks::Clicks<'w, 's, TurnsPages>;

/// The skin's book under the player's clicks: its arrows turn its pages, a
/// left click on a spell puts the spell on the cursor and one on an empty
/// place takes it off, and with a scroll on the cursor a left click on an
/// empty place scribes the scroll there. A right click chooses a spell or
/// swaps the chosen one with the place clicked, and the Delete key deletes
/// the chosen spell, asking first where the player wants that, only while
/// no box takes the keyboard.
#[allow(clippy::needless_pass_by_value, clippy::too_many_lines)]
#[expect(
    clippy::match_same_arms,
    reason = "each RoF2 arm stays its own until a read of its program replaces it (6.489)"
)]
pub(crate) fn clicks(
    (keys, mouse, real): (
        crate::keys::Keys,
        Res<ButtonInput<MouseButton>>,
        crate::real_clock::RealClock,
    ),
    (shown, skinned): (Res<crate::windows::Shown>, Res<crate::skinned::Skinned>),
    (online, outbox): (
        Res<crate::online::OnlineState>,
        ResMut<crate::outbox::Outbox>,
    ),
    (names, messages): (Res<SpellNames>, Res<crate::hud::messages::Messages>),
    (mut view, mut hand, mut chat): (ResMut<BookView>, ResMut<BookHand>, ResMut<ChatState>),
    (mut requests, mut asked, options): (
        Option<ResMut<ActionRequests>>,
        ResMut<Asked>,
        Res<crate::options::OptionsState>,
    ),
    (places, arrows, inspection): (Places, Arrows, Option<Res<crate::spell_info::Gesture>>),
) {
    let world = online.world();
    let book = world.spell_book();
    answer(&mut hand, world, &messages, &mut chat);
    let open = skinned.has(WindowId::Spellbook) && shown.is_open(WindowId::Spellbook);
    // A spell the book no longer keeps in its place leaves the cursor, and
    // is no longer chosen, as both do when the book closes.
    if !open || hand.held.is_some_and(|held| !held.kept(book)) {
        hand.held = None;
    }
    let searching = view.search.active();
    if !open || searching || hand.chosen.is_some_and(|chosen| !chosen.kept(book)) {
        hand.chosen = None;
    }
    follow_deleting(
        (&mut hand, &mut asked),
        (world, &outbox),
        (requests.as_deref_mut(), &mut chat),
    );
    if !open {
        return;
    }
    // An item or coins taken onto the cursor take the place of a spell from
    // the book, so a gem can no longer memorize it; what the official client
    // does is not checked yet.
    let cursor = world.inventory().items().get(&InventorySlot::CURSOR);
    let cursor_busy = cursor.is_some() || crate::coins::on_cursor(world).is_some();
    if cursor_busy {
        hand.held = None;
    }
    let spreads = if searching {
        view.search.entries.len().div_ceil(PLACES).max(1)
    } else {
        book.map_or(1, |book| book.slots().len().div_ceil(PLACES).max(1))
    };
    let view = &mut *view;
    let page = if searching {
        &mut view.search.page
    } else {
        &mut view.spread
    };
    let old_page = *page;
    *page = (*page).min(spreads - 1);
    if !keys.focused()
        || view.search.changed
        || inspection
            .as_deref()
            .is_some_and(|gesture| gesture.left || gesture.right)
    {
        return;
    }
    for TurnsPages(forward) in arrows.iter() {
        *page = if *forward {
            (*page + 1).min(spreads - 1)
        } else {
            page.saturating_sub(1)
        };
    }
    if searching {
        if view.search.page == old_page
            && mouse.just_pressed(MouseButton::Left)
            && !cursor_busy
            && let Some((_, place)) = places
                .iter()
                .find(|(interaction, _)| **interaction == Interaction::Pressed)
        {
            hand.held = view.entry(book, place.0);
        }
        return;
    }
    if keys.input.just_pressed(KeyCode::Delete) {
        delete_key(
            (&mut hand, &mut asked),
            (world, &outbox),
            (requests.as_deref_mut(), &mut chat),
            &options.options.qol,
        );
    }
    // A right click lands on the place under the pointer.
    let right_place = if let Some(gesture) = inspection.as_deref().filter(|g| g.handles_book) {
        gesture.book_tap
    } else {
        places
            .iter()
            .find(|(interaction, _)| {
                mouse.just_pressed(MouseButton::Right) && **interaction != Interaction::None
            })
            .map(|(_, place)| place.0)
    };
    if let Some(place) = right_place {
        let entry = (view.slot(place), view.spell(book, place));
        let said = choose(
            entry,
            &mut hand,
            (world, &outbox),
            (&messages, requests.as_deref_mut()),
        );
        for said in said {
            if said.1 {
                chat.refuse(said.0);
            } else {
                chat.history.push(system_line(said.0));
            }
        }
        return;
    }
    if !mouse.just_pressed(MouseButton::Left) {
        return;
    }
    let Some(place) = places
        .iter()
        .find(|(interaction, _)| **interaction == Interaction::Pressed)
        .map(|(_, place)| place.0)
    else {
        return;
    };
    let slot = view.slot(place);
    let in_place = view.spell(book, place);
    // The Titanium program's press takes any item on the cursor and refuses
    // one that is not a usable scroll (R27 check 4); the Mac-era program is
    // unread, so another item there leaves the book as it is.
    let titanium = match online.world().generation() {
        eq_client_core::GameDialect::Titanium => true,
        // Titanium's, inferred for RoF2 (6.489).
        eq_client_core::GameDialect::Rof2 => true,
        eq_client_core::GameDialect::EqMac => false,
    };
    match (cursor, in_place) {
        (Some(item), _) if item.scroll_spell.is_some() || titanium => {
            let refusal = scribe(
                (&online, &outbox),
                (slot, in_place, item.scroll_spell),
                (&names, &messages),
                requests.as_deref_mut(),
                real.now(),
            );
            if let Some(said) = refusal {
                chat.refuse(said);
            }
        }
        (Some(_), _) => (),
        (None, Some(spell)) => hand.held = Some(Entry { slot, spell }),
        (None, None) => hand.held = None,
    }
}

/// Names the spell in each place of the skin's book under the pointer, with
/// its base mana, cast time and range, as the client's own list does, and
/// marks the place of the spell a right click chose.
#[allow(clippy::needless_pass_by_value)] // Bevy system parameters are value wrappers.
pub(crate) fn present(
    online: Res<crate::online::OnlineState>,
    (view, names, hand): (Res<BookView>, Res<SpellNames>, Res<BookHand>),
    mut places: Query<(&BookPlace, &mut crate::tooltip::Tooltip, &mut Node), Without<ChosenMark>>,
    mut marks: Query<(&ChosenMark, &mut Node)>,
) {
    let book = online.world().spell_book();
    let searching = view.search.active();
    for (place, mut tooltip, mut node) in &mut places {
        let entry = view.entry(book, place.0);
        let wanted = entry.map_or_else(String::new, |Entry { slot, spell }| {
            if searching {
                return format!(
                    "{} · Book slot {}\n{}",
                    names.label(spell),
                    slot + 1,
                    names.details(spell)
                );
            }
            format!("{}\n{}", names.label(spell), names.details(spell))
        });
        let display = if searching && entry.is_none() {
            Display::None
        } else {
            Display::Flex
        };
        if node.display != display {
            node.display = display;
        }
        if tooltip.0 != wanted {
            tooltip.0 = wanted;
        }
    }
    for (ChosenMark(place), mut node) in &mut marks {
        let selection = if searching { hand.held } else { hand.chosen };
        let chosen = selection.is_some() && selection == view.entry(book, *place);
        let display = if chosen { Display::Flex } else { Display::None };
        if node.display != display {
            node.display = display;
        }
    }
}

/// Replaces the XML's sample button background as the book program does:
/// an empty slot uses `A_SpellBookSlot`; occupied slots use the beneficial
/// or detrimental background (`EQMac` 0x4352ff, 0x409520). Skin-defined hover
/// and disabled states still take precedence over that normal background.
/// Only the Mac-era draw is read; that Titanium's book swaps the same two
/// backgrounds by its file's column 83 is inferred from the shared skin
/// pieces (recording checklist 6.376).
#[allow(clippy::needless_pass_by_value)] // Bevy system parameters.
pub(crate) fn frames(
    online: Res<crate::online::OnlineState>,
    (view, names): (Res<BookView>, Res<SpellNames>),
    mut art: crate::sheets::Art,
    mut places: Query<(
        &BookPlace,
        &crate::skinned::SkinButton,
        &Interaction,
        Has<crate::skinned::Greyed>,
        &mut ImageNode,
    )>,
) {
    for (place, crate::skinned::SkinButton(look), interaction, greyed, mut image) in &mut places {
        let state = if greyed {
            look.disabled.as_ref()
        } else if *interaction != Interaction::None {
            look.flyby.as_ref()
        } else {
            None
        };
        let normal = match view.spell(online.world().spell_book(), place.0) {
            None => Some("A_SpellBookSlot"),
            Some(spell) => names.beneficial(spell).map(|beneficial| {
                if beneficial {
                    "BlueIconBackground"
                } else {
                    "RedIconBackground"
                }
            }),
        };
        let wanted = state
            .and_then(|piece| art.cut(piece))
            .or_else(|| normal.and_then(|name| art.named(name)))
            .or_else(|| look.normal.as_ref().and_then(|piece| art.cut(piece)));
        // Assign only on a change: a write every frame would mark every
        // slot's node changed and redo its extraction.
        if let Some(wanted) = wanted
            && (image.image != wanted.image || image.rect != wanted.rect)
        {
            *image = wanted;
        }
    }
}

/// What the chat says while a memorization, a scribe or another change to
/// the book is under way, which a move or a deletion waits for, as the
/// session refuses one meanwhile.
const BUSY: &str = "Wait for the current spell action";

/// A right click on a place: with no spell chosen, chooses the place's
/// spell, as the official client says how to swap and delete it; on the
/// chosen spell, unchooses it; on another place, swaps the chosen spell with
/// whatever is there, unless another change to the book is under way. What
/// the chat says, each line marked when it refuses.
fn choose(
    (slot, in_place): (usize, Option<u32>),
    hand: &mut BookHand,
    (world, outbox): (&eq_client_core::world::ClientWorld, &crate::outbox::Outbox),
    (messages, requests): (&crate::hud::messages::Messages, Option<&mut ActionRequests>),
) -> Vec<(Said, bool)> {
    let offered = |capability| crate::outbox::offered(world, capability);
    match hand.chosen.take() {
        Some(chosen) if chosen.slot == slot => Vec::new(),
        Some(chosen) => {
            if action_pending(world) {
                hand.chosen = Some(chosen);
                return vec![(Said::own(BUSY), true)];
            }
            let (Ok(from), Ok(to)) = (u16::try_from(chosen.slot), u16::try_from(slot)) else {
                return Vec::new();
            };
            // The outbox says why a move it holds back did not go.
            let sent = outbox.post_book_edit(world, |stamp| {
                ClientCommand::Spellbook(stamp.on(SpellbookCommand::Swap {
                    from,
                    to,
                    from_spell: chosen.spell,
                    to_spell: in_place,
                }))
            });
            let Ok(receipt) = sent else {
                return Vec::new();
            };
            hand.editing = Some(PendingEdit {
                kind: Edit::Moving,
                receipt,
            });
            if let Some(requests) = requests {
                // The move is the book's change now, not a memorization or a
                // scribe for the gauges and the chat's lines to follow.
                requests.book = None;
            }
            vec![(messages.said_text(1388, "Moving the spell."), false)]
        }
        None => {
            let Some(spell) = in_place else {
                return Vec::new();
            };
            let (moving, deleting) = (
                offered(Capability::MovingSpells),
                offered(Capability::DeletingSpells),
            );
            if !moving && !deleting {
                return vec![(Said::own(crate::outbox::UNAVAILABLE), true)];
            }
            hand.chosen = Some(Entry { slot, spell });
            let mut said = Vec::new();
            if moving {
                let fallback = "Right-click another place to swap the two.";
                said.push((messages.said_text(12046, fallback), false));
            }
            if deleting {
                let fallback = "The Delete key deletes the chosen spell for good.";
                said.push((messages.said_text(4027, fallback), false));
            }
            said
        }
    }
}

/// The Delete key: asks whether to delete the chosen spell where the player
/// wants to be asked and the session deletes spells at all, or else deletes
/// it. The chat says why either waits, and the outbox why a deletion it
/// holds back did not go.
fn delete_key(
    (hand, asked): (&mut BookHand, &mut Asked),
    (world, outbox): (&eq_client_core::world::ClientWorld, &crate::outbox::Outbox),
    (requests, chat): (Option<&mut ActionRequests>, &mut ChatState),
    qol: &eq_client_core::qol::Settings,
) {
    let refusal = if qol.on(Fix::AskBeforeDeletingSpells)
        && crate::outbox::offered(world, Capability::DeletingSpells)
    {
        ask_deleting(hand, world, asked)
    } else {
        delete(hand, world, outbox, requests)
    };
    if let Some(refusal) = refusal {
        chat.refuse(refusal);
    }
}

/// The Delete key where the player is asked first: asks whether to delete
/// the spell a right click chose, unless another change to the book is
/// under way; what the chat says if it waits.
fn ask_deleting(
    hand: &BookHand,
    world: &eq_client_core::world::ClientWorld,
    asked: &mut Asked,
) -> Option<Said> {
    let chosen = hand.chosen?;
    if action_pending(world) {
        return Some(Said::own(BUSY));
    }
    // A question already waiting stays: this one, as when Delete is pressed
    // again, or another, which the dialog shows until it is answered.
    let _ = asked.ask(chosen.deleting());
    None
}

/// Follows the question whether to delete the chosen spell: takes it back
/// once that spell is no longer the chosen one, as when the book closes,
/// and once it is answered, Yes deletes the spell, unless another change to
/// the book is under way, which the chat then says, and No keeps it, no
/// longer chosen.
fn follow_deleting(
    (hand, asked): (&mut BookHand, &mut Asked),
    (world, outbox): (&eq_client_core::world::ClientWorld, &crate::outbox::Outbox),
    (requests, chat): (Option<&mut ActionRequests>, &mut ChatState),
) {
    if let Some(question @ Question::DeleteSpell { .. }) = asked.question()
        && hand.chosen.map(Entry::deleting) != Some(question)
    {
        asked.withdraw();
    }
    match hand
        .chosen
        .and_then(|chosen| asked.answer(chosen.deleting()))
    {
        Some(true) => {
            if let Some(refusal) = delete(hand, world, outbox, requests) {
                chat.refuse(refusal);
            }
        }
        Some(false) => hand.chosen = None,
        None => (),
    }
}

/// The Delete key: deletes the spell a right click chose, unless another
/// change to the book is under way; what the chat says if it waits. Its
/// answer is said once the server gives it (`answer`).
fn delete(
    hand: &mut BookHand,
    world: &eq_client_core::world::ClientWorld,
    outbox: &crate::outbox::Outbox,
    requests: Option<&mut ActionRequests>,
) -> Option<Said> {
    let chosen = hand.chosen?;
    if action_pending(world) {
        return Some(Said::own(BUSY));
    }
    hand.chosen = None;
    let slot = u16::try_from(chosen.slot).ok()?;
    // The outbox says why a deletion it holds back did not go.
    let sent = outbox.post_book_edit(world, |stamp| {
        ClientCommand::Spellbook(stamp.on(SpellbookCommand::Delete {
            slot,
            spell_id: chosen.spell,
        }))
    });
    if let Ok(receipt) = sent {
        hand.editing = Some(PendingEdit {
            kind: Edit::Deleting,
            receipt,
        });
        if let Some(requests) = requests {
            // The deletion is the book's change now, not a memorization or a
            // scribe for the gauges and the chat's lines to follow.
            requests.book = None;
        }
    }
    None
}

/// Says how the server answered a deletion or a move, once it has: a
/// deletion is done or the spell stays, in the official words; a move the
/// session refused says why, in its words, as the official client's line
/// for a move was said as it went.
fn answer(
    hand: &mut BookHand,
    world: &eq_client_core::world::ClientWorld,
    messages: &crate::hud::messages::Messages,
    chat: &mut ChatState,
) {
    let Some(edit) = hand.editing.as_ref() else {
        return;
    };
    if world.ended() || !edit.receipt.belongs_to(world.session_id()) {
        hand.editing = None;
        return;
    }
    match (edit.kind, edit.receipt.outcome()) {
        (_, Some(BookActionStatus::Rejected(reason)))
            if reason == eq_client_core::abilities::PENDING_ASK_REASON => {}
        (Edit::Deleting, Some(BookActionStatus::Confirmed)) => chat.history.push(system_line(
            messages.said_text(4028, "The spell is gone from the book."),
        )),
        (Edit::Deleting, Some(BookActionStatus::Rejected(_) | BookActionStatus::Cancelled(_))) => {
            chat.history.push(system_line(
                messages.said_text(4029, "The spell stays in the book."),
            ));
        }
        (
            Edit::Moving,
            Some(BookActionStatus::Rejected(reason) | BookActionStatus::Cancelled(reason)),
        ) => {
            chat.refuse(Said::own(reason));
        }
        (Edit::Moving, Some(BookActionStatus::Confirmed)) => (),
        (_, Some(BookActionStatus::Unconfirmed)) => {
            chat.refuse("Spellbook change unconfirmed.");
        }
        _ => return,
    }
    hand.editing = None;
}

/// Scribes the scroll on the cursor into this empty place of the book; what
/// the chat says if it does not.
#[expect(
    clippy::match_same_arms,
    reason = "each RoF2 arm stays its own until a read of its program replaces it (6.489)"
)]
fn scribe(
    (online, outbox): (&crate::online::OnlineState, &crate::outbox::Outbox),
    (slot, in_place, scroll): (usize, Option<u32>, Option<u32>),
    (names, messages): (&SpellNames, &crate::hud::messages::Messages),
    requests: Option<&mut ActionRequests>,
    now: std::time::Instant,
) -> Option<Said> {
    let world = online.world();
    let book = world.spell_book();
    // Titanium's press tests these in its own order (R27), in
    // `prepare_scribe`; the Mac-era press keeps this client's earlier order.
    match world.generation() {
        eq_client_core::GameDialect::Titanium => {}
        // Titanium's, inferred for RoF2 (6.489).
        eq_client_core::GameDialect::Rof2 => {}
        eq_client_core::GameDialect::EqMac => {
            let scroll = scroll?;
            if in_place.is_some() {
                return ScribeRefusal::PlaceTaken.said(messages);
            }
            if book.is_some_and(|book| book.slots().contains(&Some(scroll))) {
                return ScribeRefusal::AlreadyScribed(names.label(scroll)).said(messages);
            }
            if action_pending(world) {
                return Some(Said::own(ScribeRefusal::Busy.to_string()));
            }
        }
    }
    // The outbox says why a scribe it holds back did not go.
    let stamp = outbox.stamp(world).ok()?;
    let command = match prepare_scribe(Some(online), book, Some(stamp), Some(slot), names) {
        Ok(command) => command,
        Err(refusal) => return refusal.said(messages),
    };
    let eq_client_core::ClientCommand::Spellbook(Stamped {
        command: SpellbookCommand::Scribe {
            spell_id: scroll, ..
        },
        ..
    }) = command
    else {
        return None;
    };
    let receipt = outbox.send_book_edit(world, command).ok()?;
    note(
        requests,
        (BookChange::Scribe, scroll, receipt),
        format!("Scribing {}", names.label(scroll)),
        now,
    );
    None
}

/// Memorizes the spell picked up from the book into the gem the player
/// clicked; what the chat says if it does not. A spell memorized already
/// stays where it is, as the official client refuses it.
pub(crate) fn memorize(
    held: Entry,
    gem: u8,
    (online, outbox): (&crate::online::OnlineState, &crate::outbox::Outbox),
    (names, messages): (&SpellNames, &crate::hud::messages::Messages),
    requests: Option<&mut ActionRequests>,
    now: std::time::Instant,
) -> Option<Said> {
    let world = online.world();
    if !held.kept(world.spell_book()) {
        return Some(Said::own("That spell is no longer in its book slot."));
    }
    if world.gems().contains(&Some(held.spell)) {
        return Some(messages.said_text(12052, "That spell is in a gem already."));
    }
    if super::memorize_pending(world) {
        return Some(Said::own("Wait for the current spell action"));
    }
    // The outbox says why a memorization it holds back did not go.
    let (spell, receipt) = super::request_memorize(
        Some(online),
        world.spell_book(),
        Some(outbox),
        (Some(held.spell), Some(held.slot)),
        gem,
        names,
    )
    .ok()?;
    note(
        requests,
        (BookChange::Memorize, spell, receipt),
        format!("Memorizing {} into gem {}", names.label(spell), gem + 1),
        now,
    );
    None
}

/// How the spellbook binds its skin's buttons: its places show the open
/// pages' spells, each the spell's picture where the skin puts its sample
/// and the mark that shows a right click chose it ([`present`]); its arrows
/// turn the pages. Its Mem. This Page and Meditate buttons, which the skin
/// parks at a pixel's size, are left out.
pub(crate) struct Skin;

impl crate::skinned::SkinWindow for Skin {
    fn footer(&self) -> f32 {
        crate::spellbook::search::FOOTER_HEIGHT
    }

    fn frame_extras(
        &self,
        window: &mut ChildSpawnerCommands<'_>,
        frame: Entity,
        screen: &eq_client_assets::sidl::Screen,
    ) {
        if screen.area.width <= 0.0 || screen.area.height <= 0.0 {
            return;
        }
        let base_height = screen.area.height + crate::spellbook::search::FOOTER_HEIGHT;
        crate::spellbook::search::spawn(
            window,
            crate::skinned::at(
                0.0,
                screen.area.height,
                screen.area.width,
                crate::spellbook::search::FOOTER_HEIGHT,
            ),
        );
        crate::spellbook::sets::ui::spawn(window, Some((frame, screen.area.width, base_height)));
    }

    fn label(
        &self,
        name: &str,
        _owner: crate::windows::WindowId,
    ) -> Option<crate::skinned::Labelled> {
        use crate::skinned::{Labelled, Shows};
        match name {
            "SBW_LeftPageNum" => Some(Labelled::carries(Shows::BookPage(false))),
            "SBW_RightPageNum" => Some(Labelled::carries(Shows::BookPage(true))),
            _ => name
                .strip_prefix("SBW_SpellName")
                .and_then(|place| place.parse::<u8>().ok())
                .filter(|place| usize::from(*place) < crate::spellbook::PLACES)
                .map(|place| Labelled::carries(Shows::BookName(place)).at_top()),
        }
    }

    fn button(&self, id: &str, _owner: WindowId) -> Option<crate::skinned::Bound> {
        use crate::skinned::{Bound, Look, SkinButton, at};
        Some(match id {
            "SBW_PageUp_Button" => Bound::carries(TurnsPages(true)),
            "SBW_PageDown_Button" => Bound::carries(TurnsPages(false)),
            _ => {
                let Some(place) = id
                    .strip_prefix("SBW_Spell")
                    .and_then(|place| place.parse::<u8>().ok())
                    .filter(|place| usize::from(*place) < crate::spellbook::PLACES)
                else {
                    return Some(Bound::nothing());
                };
                Bound::new(BookPlace(place), move |drawn, site| {
                    drawn.insert((
                        Button,
                        BookPlace(place),
                        SkinButton(site.button.look.clone()),
                        crate::outbox::Needs::Capability(eq_client_core::Capability::Spellbook),
                        crate::tooltip::Tooltip::default(),
                    ));
                })
                .look(Look::Named("A_SpellBookSlot"))
                .sets_picture()
                .inside(move |inner, site, _| {
                    let (x, y, size) = crate::skinned::decal_place(site.button, site.area);
                    inner.spawn(crate::spell_icons::artwork_at(
                        crate::spell_icons::Source::BookPlace(place),
                        (x, y),
                        size,
                    ));
                    inner.spawn((
                        ChosenMark(place),
                        Node {
                            border: UiRect::all(px(2)),
                            display: Display::None,
                            ..at(0.0, 0.0, site.area.width, site.area.height)
                        },
                        BorderColor::all(crate::theme::EDGE_HOVER),
                        bevy::ui::FocusPolicy::Pass,
                    ));
                })
            }
        })
    }

    fn leaves_out(&self, id: &str) -> bool {
        matches!(
            id,
            "SBW_MemPage0_Button" | "SBW_MemPage1_Button" | "MeditateButton"
        )
    }
}

#[cfg(test)]
mod tests;
