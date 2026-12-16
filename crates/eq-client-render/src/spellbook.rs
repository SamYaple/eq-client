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

use eq_client_core::world::{ClientWorld, SpellTiming};

/// The installed spell data answers the world's questions about spells.
impl eq_client_core::world::SpellCatalog for SpellNames {
    fn begin_spell(&self, spell: u32) -> Option<eq_client_core::world::BeginSpell<'_>> {
        let record = self.spell(spell)?;
        Some(eq_client_core::world::BeginSpell {
            name: record.name.as_deref()?,
            bard_text: record.other_cast_text.as_deref(),
            affect_index: record.cast_affect_index?,
        })
    }

    fn impact(&self, spell: u32) -> Option<eq_client_core::world::SpellImpact<'_>> {
        let definition = self.spell(spell)?;
        Some(eq_client_core::world::SpellImpact {
            on_you: definition.on_you.as_deref(),
            on_other: definition.on_other.as_deref(),
            discipline: definition.discipline(),
        })
    }

    fn p99_gem_start(&self) -> bool {
        self.0.p99_gem_start()
    }

    fn cast_duration(&self, spell: u32) -> Option<std::time::Duration> {
        self.spell(spell)?
            .cast_ms
            .map(|ms| std::time::Duration::from_millis(u64::from(ms)))
    }
    fn timing(&self, spell: u32) -> Option<SpellTiming> {
        Self::timing(self, spell)
    }

    fn instant_effect(&self, spell: u32) -> bool {
        Self::instant_effect(self, spell)
    }

    fn buff_band(&self, spell: u32) -> Option<eq_client_core::buffs::Band> {
        let definition = self.spell(spell)?;
        let (short, last) = definition.buff_band?;
        Some(eq_client_core::buffs::Band {
            beneficial: definition.beneficial?,
            short: short || (!last && !self.0.has_short_buff_flags && short_bard_pulse(definition)),
            last,
        })
    }

    fn effect_ids(&self, spell: u32) -> Option<[u32; 12]> {
        Some(self.mechanics(spell)?.effects.map(|slot| slot.id))
    }

    fn placement_effects(
        &self,
        spell: u32,
    ) -> Option<[eq_client_core::buffs::placement::Effect; 12]> {
        Some(
            self.mechanics(spell)?
                .effects
                .map(|slot| eq_client_core::buffs::placement::Effect {
                    id: slot.id,
                    base: slot.base,
                    formula: slot.formula,
                    max: slot.maximum,
                }),
        )
    }

    fn bard_level(&self, spell: u32) -> Option<bool> {
        const BARD: u32 = 8;
        // The class level the program tests (0x44e755(8)): 255 for none.
        self.installed_scribe_level(spell, BARD)
            .map(|level| level != u8::MAX)
    }

    fn target_type(&self, spell: u32) -> Option<u32> {
        self.spell(spell)?.target_type
    }

    fn feigns(&self, spell: u32) -> bool {
        const FEIGN: u32 = 74;
        self.mechanics(spell)
            .is_some_and(|mechanics| mechanics.effects.iter().any(|effect| effect.id == FEIGN))
    }
}

/// A discipline's spell record, as [`SpellNames::discipline`] reads it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct DisciplineSpell {
    /// Field 1, the spell's name, which lines and the typed word use.
    pub(crate) name: String,
    /// Field 168, the discipline flag (spell +0x1c4).
    pub(crate) flagged: bool,
    /// Fields 104-119, the level each class gets it at; 255 for none.
    pub(crate) class_levels: [Option<u8>; 16],
    /// Field 167, its reuse timer slot (spell +0x1c0).
    pub(crate) timer: u32,
    /// A duration (field 16) and target type 6: such a discipline waits
    /// for the discipline slot to be free (0x4bb039).
    pub(crate) timed_self: bool,
}

/// The installed client's spells, with the client's words for them.
#[derive(Resource)]
pub(super) struct SpellNames(super::spell_provider::Provider);

// Some Titanium spell tables leave the entire short-window column clear.
// Estimate the first window only when the whole short column is empty.
// In the local EQEmu spell table, beneficial Bard pulses through level
// 70 use the short band except movement speed and invulnerability.
// Titanium itself uses flags. A received slot always wins this estimate.
fn short_bard_pulse(spell: &eq_client_assets::spells::Definition) -> bool {
    const BARD: usize = 7;
    spell.beneficial == Some(true)
        && matches!(spell.class_levels[BARD], Some(1..=70))
        && spell
            .class_levels
            .iter()
            .enumerate()
            .all(|(index, level)| index == BARD || *level == Some(u8::MAX))
        && spell.mana == Some(0)
        && spell
            .timing
            .is_some_and(|t| t.recast_ms == 0 && t.recovery_ms == 0)
        && spell.mechanics.as_ref().is_some_and(|data| {
            data.duration_formula == 5
                && data.duration_cap == 3
                && data.effects.iter().any(|effect| effect.id != 254)
                && !data.effects.iter().any(|effect| {
                    // Speed and Divine Aura stay long. A damaging HP pulse
                    // conflicts with the beneficial flag.
                    matches!(effect.id, 3 | 40) || (effect.id == 0 && effect.base <= 0)
                })
        })
}

impl Default for SpellNames {
    fn default() -> Self {
        Self::from_definitions(std::sync::Arc::default())
    }
}

impl SpellNames {
    pub(super) fn from_definitions(
        definitions: std::sync::Arc<eq_client_assets::spells::Definitions>,
    ) -> Self {
        use eq_client_core::spell_tables::{Binding, Policy};
        Self(super::spell_provider::Provider::new(
            Binding::new(Policy::Installed),
            definitions,
        ))
    }

    pub(super) fn bind(&mut self, binding: eq_client_core::spell_tables::Binding) {
        self.0.bind(binding);
    }

    /// True only on the first failure transition in this provider lifetime.
    pub(super) fn receive(&mut self, fact: &eq_client_core::spell_tables::Envelope) -> bool {
        self.0.receive(fact)
    }

    pub(super) fn ready(&self) -> bool {
        self.0.ready()
    }
    /// Loads labels and timing from the user's installation; assets are never bundled.
    pub fn load(config: &crate::ViewerConfig) -> Self {
        let layout = config.installed_client.spell_file();
        Self::from_definitions(
            config
                .eq_directory
                .as_deref()
                .and_then(|path| eq_client_assets::spells::Definitions::read(path, &layout).ok())
                .unwrap_or_default()
                .into(),
        )
    }

    /// Spells from the text of a spell file.
    #[cfg(test)]
    pub(super) fn parse(text: &str) -> Self {
        Self::parse_for(text, eq_client_assets::ui::InstalledClient::Titanium)
    }

    /// Synthetic spell data through the same generation layout as loading.
    #[cfg(test)]
    pub(super) fn parse_for(text: &str, client: eq_client_assets::ui::InstalledClient) -> Self {
        Self::from_definitions(
            eq_client_assets::spells::Definitions::parse(text, &client.spell_file()).into(),
        )
    }

    pub(super) fn spell(&self, id: u32) -> Option<&eq_client_assets::spells::Definition> {
        self.0.get(id)
    }

    /// The level this class casts the spell at, 255 for a class that
    /// can't, from the installed spell table only.
    pub(crate) fn class_level(&self, id: u32, class: u32) -> Option<u8> {
        self.installed_scribe_level(id, class)
    }

    /// Class requirements are known only for the installed spell table.
    fn installed_scribe_level(&self, id: u32, class: u32) -> Option<u8> {
        if !matches!(
            self.0.readiness(),
            crate::spell_provider::Readiness::Installed
        ) {
            return None;
        }
        let index = usize::try_from(class.checked_sub(1)?).ok()?;
        self.spell(id)?.class_levels.get(index).copied().flatten()
    }

    /// Read R49-21b's song test for an item's spell, from the installed
    /// spell data: the player's class has a level for it that is neither 0
    /// nor 255. `None` without installed definitions or without this
    /// spell's class levels in them, where the session falls back to its
    /// memorized test (6.542).
    ///
    /// This legacy item/song classification remains level-only. The verified
    /// input exception additionally requires the installed discipline flag
    /// to be known clear; see `installed_bard_cast_exempt`.
    pub(crate) fn installed_class_spell(&self, id: u32, class: u32) -> Option<bool> {
        if !matches!(
            self.0.readiness(),
            crate::spell_provider::Readiness::Installed
        ) {
            return None;
        }
        let index = usize::try_from(class.checked_sub(1)?).ok()?;
        let level = (*self.spell(id)?.class_levels.get(index)?)?;
        Some(level != 0 && level != u8::MAX)
    }

    /// The installed spell qualifies for the input-specific class-8 exception.
    /// The caller must also verify the actor's class. Missing metadata grants
    /// no exemption and does not change the legacy item/song classifier.
    pub(crate) fn installed_bard_cast_exempt(&self, id: u32) -> bool {
        self.installed_class_spell(id, 8) == Some(true)
            && self
                .spell(id)
                .and_then(eq_client_assets::spells::Definition::discipline)
                == Some(false)
    }

    /// Group from an installed definition. Replayed definitions have no
    /// verified mapping for this field.
    pub(super) fn linked_timer(&self, id: u32) -> Option<u32> {
        if !matches!(
            self.0.readiness(),
            crate::spell_provider::Readiness::Installed
        ) {
            return None;
        }
        self.spell(id)?.linked_timer
    }

    /// What Titanium's 0x4bb39d reads of a discipline's spell record (reads
    /// R48 and R48b c): its name, flag, class levels, timer slot and whether
    /// it is timed and self-targeted. Only the installed spell table gives
    /// these, so a replayed or Mac-era table gives none.
    pub(crate) fn discipline(&self, id: u32) -> Option<DisciplineSpell> {
        if !matches!(
            self.0.readiness(),
            crate::spell_provider::Readiness::Installed
        ) {
            return None;
        }
        let spell = self.spell(id)?;
        Some(DisciplineSpell {
            name: spell.name.clone()?,
            flagged: spell.discipline()?,
            class_levels: spell.class_levels,
            timer: spell.discipline_timer?,
            timed_self: spell.timed_self()?,
        })
    }

    pub(super) fn timing(&self, id: u32) -> Option<SpellTiming> {
        self.spell(id)?.timing.map(|timing| SpellTiming {
            recovery_ms: timing.recovery_ms,
            recast_ms: timing.recast_ms,
        })
    }

    /// Looks up local mechanics by the server's exact spell ID, never by display name.
    pub(super) fn mechanics(&self, id: u32) -> Option<&eq_client_assets::spells::Mechanics> {
        self.spell(id)?.mechanics.as_ref()
    }

    /// Only an explicit zero duration is an instant effect; unknown rules stay unresolved.
    pub(super) fn instant_effect(&self, id: u32) -> bool {
        self.mechanics(id)
            .is_some_and(eq_client_assets::spells::Mechanics::instant)
    }

    /// The particle effect the installed client draws for a spell.
    pub(super) fn effect(&self, id: u32) -> Option<u32> {
        self.spell(id)?.effect
    }

    /// What the client says when the spell fades from the player.
    pub(super) fn fades(&self, id: u32) -> Option<&str> {
        self.0.text(id)?.fades.as_deref()
    }

    /// Effective mana cost after the selected policy's complete replay. Only
    /// tests read it: no cast is held back for mana here, as the program
    /// holds back none (read R49-34 g).
    #[cfg(test)]
    pub(super) fn mana(&self, id: u32) -> Option<u32> {
        self.spell(id)?.mana
    }

    /// Whether the ready provider can identify an absent buff definition for display.
    pub(super) fn missing_buff_definition(&self, id: u32) -> bool {
        self.0.missing_buff_definition(id)
    }

    pub(super) fn icon(&self, id: u32) -> Option<u32> {
        self.spell(id)?.icon
    }

    /// Which of the book's two occupied-slot backgrounds the spell uses.
    pub(super) fn beneficial(&self, id: u32) -> Option<bool> {
        self.spell(id)?.beneficial
    }

    /// The spell's cell in the skin's gem icons.
    pub(super) fn gem_icon(&self, id: u32) -> Option<u32> {
        self.spell(id)?.gem_icon
    }

    /// The colour, as ARGB, that tints a gem's background while it holds
    /// the spell, where the installed data gives one.
    pub(super) fn gem_tint(&self, id: u32) -> Option<u32> {
        self.spell(id)?.gem_tint
    }

    /// The tint field's value as the spell file gives it, before it
    /// resolves to a colour.
    pub(super) fn gem_tint_field(&self, id: u32) -> Option<u32> {
        self.spell(id)?.gem_tint_field
    }

    /// The motion a spell's caster plays while casting, as the servers'
    /// animation number, from the installed spell data.
    pub(super) fn casting_animation(&self, id: u32) -> Option<u16> {
        self.spell(id)?.casting_animation
    }

    pub fn label(&self, id: u32) -> String {
        self.0
            .text(id)
            .and_then(|spell| spell.name.clone())
            .unwrap_or_else(|| format!("Spell {id}"))
    }

    /// Effective local values; other server adjustments can still apply.
    pub(super) fn details(&self, id: u32) -> String {
        let Some(spell) = self.spell(id) else {
            use super::spell_provider::Readiness;
            match self.0.readiness() {
                Readiness::AwaitingRegistration => return "Awaiting spell registration".into(),
                Readiness::AwaitingReplay => return "Awaiting this zone's spell replay".into(),
                Readiness::Unavailable(_) => return "Server spell data unavailable".into(),
                Readiness::Installed | Readiness::Ready { .. } => (),
            }
            return "Local spell details unavailable".into();
        };
        let basis = if matches!(
            self.0.readiness(),
            super::spell_provider::Readiness::Installed
        ) {
            "Base"
        } else {
            "Effective"
        };
        format!(
            "{basis}: {} mana | {}s cast | {} range",
            spell
                .mana
                .map_or_else(|| "--".into(), |value| value.to_string()),
            spell.cast_ms.map_or_else(
                || "--".into(),
                |value| format!("{:.1}", f64::from(value) / 1000.0)
            ),
            spell
                .range
                .map_or_else(|| "--".into(), |value| format!("{value:.0}"))
        )
    }
}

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
    world.casting().holds_courtesy() || book_answer_pending(world)
}

/// Book-slot edits retain independent request/answer holds, not an active cast.
pub(crate) fn book_edit_pending(world: &ClientWorld) -> bool {
    world.casting().pending.is_some() || book_answer_pending(world)
}

/// Scribing retains its stricter song rule with either option setting.
pub(crate) fn scribe_pending(world: &ClientWorld) -> bool {
    let casting = world.casting();
    let song = casting
        .cast
        .is_some_and(|(spell, ..)| casting.singing == Some(u32::from(spell)));
    song || casting.holds_courtesy() || book_answer_pending(world)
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
