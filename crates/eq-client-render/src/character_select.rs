//! Pre-zone entry uses server slots; deletion captures an explicitly named identity.
//! Occupied slots select a character; available empty slots start creation
//! in the installed skin's list or the client's fallback list.
use super::{online::OnlineState, outbox::Outbox, windows::WindowId};
use crate::theme::{self, Size};
use bevy::prelude::*;
use eq_client_core::{CharacterChoice, ClientCommand};

pub(super) struct Selection {
    id: u64,
    connection_id: u64,
    deletion: Option<eq_client_core::deletion::Rules>,
    held: bool,
    unavailable: Vec<(String, std::time::Instant)>,
    entries: Vec<CharacterChoice>,
    selected: Option<u8>,
    submitted: bool,
    message: String,
    creation: Option<eq_client_core::creation::Rules>,
    /// Last creation answer consumed by a list, so later lists do not replay it.
    creation_count: Option<u64>,
}

impl Selection {
    /// A list as it arrives, with its first character highlighted, so the
    /// screen shows a character at once (inferred, 6.255).
    pub fn new(id: u64, entries: Vec<CharacterChoice>) -> Self {
        Self {
            id,
            connection_id: 0,
            deletion: None,
            held: false,
            unavailable: Vec::new(),
            selected: entries.first().map(|entry| entry.slot),
            entries,
            submitted: false,
            message: String::new(),
            creation: None,
            creation_count: None,
        }
    }

    /// Identity the server list was published with.
    pub(super) const fn id(&self) -> u64 {
        self.id
    }

    /// The shared receiver's refreshed list, including creation outside the
    /// editor. A fresh success selects by name, never by returned row order.
    pub(super) fn from_list(
        list: &eq_client_core::world::CharacterList,
        previous: Option<&Self>,
        answer: Option<&eq_client_core::world::Creation>,
    ) -> Self {
        let mut selection = Self::new(list.selection_id, list.characters.clone())
            .with_creation(list.creation)
            .with_deletion(list.scope(), list.deletion);
        selection.creation_count = answer.map(|answer| answer.count);
        if let Some(answer) = answer.filter(|answer| {
            answer.outcome == eq_client_core::creation::CreationOutcome::Created
                && previous.is_some_and(|previous| {
                    previous.connection_id == list.connection_id
                        && previous.id != list.selection_id
                        && !previous.entering()
                        && previous.creation_count != Some(answer.count)
                })
        }) {
            let matches = list
                .characters
                .iter()
                .filter(|entry| entry.name.eq_ignore_ascii_case(&answer.name))
                .count();
            if matches == 1 {
                selection.created(&answer.name);
            }
        }
        selection
    }

    pub(super) fn with_creation(
        mut self,
        creation: Option<eq_client_core::creation::Rules>,
    ) -> Self {
        self.creation = creation;
        self
    }

    pub(super) fn with_deletion(
        mut self,
        scope: eq_client_core::deletion::Scope,
        rules: Option<eq_client_core::deletion::Rules>,
    ) -> Self {
        self.connection_id = scope.connection_id;
        self.deletion = rules;
        self
    }

    pub(super) const fn scope(&self) -> eq_client_core::deletion::Scope {
        eq_client_core::deletion::Scope {
            connection_id: self.connection_id,
            selection_id: self.id,
        }
    }

    pub(super) fn choose_exact(&mut self, name: &str) -> bool {
        if self.submitted || self.held {
            return false;
        }
        let mut entries = self.entries.iter().filter(|entry| entry.name == name);
        let Some(entry) = entries.next() else {
            return false;
        };
        if entries.next().is_some() {
            return false;
        }
        self.selected = Some(entry.slot);
        true
    }

    pub(super) fn can_create(&self) -> Option<eq_client_core::creation::Rules> {
        self.creation
            .filter(|rules| !self.submitted && !self.held && self.entries.len() < rules.slots())
    }

    /// Whether this empty slot can start a character draft under the list's policy.
    fn can_create_at(&self, slot: u8) -> bool {
        self.entry(slot).is_none()
            && self
                .can_create()
                .is_some_and(|rules| usize::from(slot) < rules.slots())
    }

    /// Whether every slot the list's policy offers is occupied.
    fn full(&self) -> bool {
        self.creation
            .is_some_and(|rules| self.entries.len() >= rules.slots())
    }

    pub(super) fn created(&mut self, name: &str) {
        self.choose_named(name);
        self.message = format!("{name} was created. Select Enter World when ready.");
    }

    /// The slot of the character chosen, if any.
    pub(crate) const fn chosen(&self) -> Option<u8> {
        self.selected
    }

    /// The listed character in a slot, if any.
    pub(crate) fn entry(&self, slot: u8) -> Option<&CharacterChoice> {
        self.entries.iter().find(|entry| entry.slot == slot)
    }

    /// The long name of the zone the highlighted character is in; None when
    /// the server's list carries no zone for it (eq-network keeps a list's
    /// zones only where the server type's list is checked to carry them) or
    /// our zone table has no long name for its number. The number is taken
    /// to its low 16 bits first, and the short name is never shown, as the
    /// official client names a zone (from the program, 0x5fa1c0).
    pub(crate) fn chosen_zone(&self) -> Option<&'static str> {
        let zone = self.entry(self.selected?)?.zone_id? & 0xffff;
        eq_client_core::zones::long_name(eq_client_core::zones::short_name(zone)?)
            .filter(|long| !long.is_empty())
    }

    /// Whether Enter World has been asked for with this list.
    pub(crate) const fn entering(&self) -> bool {
        self.submitted
    }

    /// Highlights a listed character by exact server spelling, ignoring case.
    pub(super) fn choose_named(&mut self, name: &str) -> bool {
        if self.held {
            return false;
        }
        let slot = self
            .entries
            .iter()
            .find(|entry| entry.name.eq_ignore_ascii_case(name))
            .map(|entry| entry.slot);
        if slot.is_some() && !self.submitted {
            self.selected = slot;
        }
        slot.is_some()
    }

    /// Shows what the session's news says of this list on its guidance
    /// line, where the player looks: a refused character creation, in the
    /// status line's words, until the next key or click on the list or the
    /// world's next answer (inferred, 6.278).
    pub(super) fn hear(
        &mut self,
        notice: &eq_client_core::world::Notice,
        messages: Option<&crate::hud::messages::Messages>,
        now: std::time::Instant,
    ) {
        if let eq_client_core::world::Notice::EntryRefused { selection_id, slot } = notice {
            self.refused_entry(*selection_id, *slot, messages, now);
        }
        if let eq_client_core::world::Notice::CreationRefused { name, outcome } = notice {
            self.message = crate::notices::creation_refusal(name, *outcome);
        }
    }

    /// The program shows installed strings in a timed character-select dialog.
    /// Its type is a window code, so these lines have no in-world chat colour.
    pub(super) fn refused_entry(
        &mut self,
        selection_id: u64,
        slot: u8,
        messages: Option<&crate::hud::messages::Messages>,
        now: std::time::Instant,
    ) {
        let Some(entry) = self.entry(slot).filter(|_| self.id == selection_id) else {
            return;
        };
        let zone = entry.zone_id.map(|id| id & 0xffff);
        self.selected = Some(slot);
        self.unavailable.clear();
        let mut show = |id, seconds| {
            if let Some(text) = messages.and_then(|messages| messages.argument_free(id)) {
                self.unavailable.push((
                    text.to_owned(),
                    now + std::time::Duration::from_secs(seconds),
                ));
            }
        };
        if matches!(zone, Some(188 | 189)) {
            show(5866, 6);
        }
        if zone == Some(345) {
            show(6113, 6);
        } else {
            show(1954, 4);
        }
    }

    fn expire_refusal(&mut self, now: std::time::Instant) {
        self.unavailable.retain(|(_, until)| now < *until);
    }

    /// Asks once; a refused request leaves the choice available for another
    /// click, and the outbox says why. Before the choice it gives the
    /// session the character's saved server filters (`filters`, by name),
    /// so their first zone-in carries them; once the choice is sent it
    /// returns what was given.
    fn enter(
        &mut self,
        outbox: &Outbox,
        world: &eq_client_core::world::ClientWorld,
        saved: impl FnOnce(
            &str,
        ) -> (
            Option<eq_client_core::filters::ServerFilters>,
            eq_client_core::exchange::PlayerTrade,
        ),
    ) -> Option<Entered> {
        if self.submitted || self.held {
            return None;
        }
        let slot = self.selected?;
        let name = self
            .entries
            .iter()
            .find(|entry| entry.slot == slot)?
            .name
            .clone();
        let (filters, player_trade) = saved(&name);
        let given = filters.filter(|filters| {
            outbox.tell(
                world,
                ClientCommand::ChooseServerFilters {
                    selection_id: self.id,
                    filters: filters.clone(),
                },
            )
        });
        let command = ClientCommand::SelectCharacter {
            selection_id: self.id,
            slot,
            player_trade,
        };
        match outbox.send(world, command) {
            Ok(()) => {
                self.submitted = true;
                self.message = "Entering world...".into();
                Some(Entered { filters: given })
            }
            Err(refusal) => {
                self.message = refusal.text().into();
                None
            }
        }
    }
}

/// A sent character choice: the server filters given before it, if any.
#[derive(Debug, PartialEq)]
struct Entered {
    filters: Option<eq_client_core::filters::ServerFilters>,
}

#[cfg(test)]
impl Selection {
    /// This list with Enter World asked for.
    pub(crate) const fn asked_to_enter(mut self) -> Self {
        self.submitted = true;
        self
    }
}

#[derive(Component)]
pub(super) struct Root;
#[derive(Component)]
pub(super) enum Action {
    Choose(u8),
    Enter,
    Delete,
    /// The skin's Quit: back to the login screen, or out of the game in a
    /// run without one (`login::quit`).
    Quit,
}

/// The words on a skin's character button: the name of the character in its
/// slot, in the skin's colour, or the skin's own words for an empty slot.
#[derive(Component)]
pub(crate) struct SlotName {
    pub(crate) slot: u8,
    pub(crate) empty: String,
    pub(crate) ink: Color,
}

/// Applies selection input, shows the skin's list while the character list
/// is up, and rebuilds the cover and the client's own panel only when their
/// state changes.
#[allow(clippy::needless_pass_by_value, clippy::too_many_arguments)]
#[allow(
    clippy::too_many_lines,
    reason = "one selection frame orders confirmation, selection input and panel refresh"
)]
pub(super) fn update(
    mut commands: Commands,
    mut online: ResMut<OnlineState>,
    mut editor: ResMut<crate::character_create::Editor>,
    mut asked: ResMut<crate::confirm::Asked>,
    lines: Res<crate::notices::Lines>,
    outbox: ResMut<Outbox>,
    keys: crate::keys::Keys,
    navigation: Res<super::navigation::NavigationKeys>,
    buttons: crate::clicks::Clicks<Action>,
    roots: Query<Entity, With<Root>>,
    mut previous: Local<String>,
    (mut shown, skinned, front, screen): (
        ResMut<super::windows::Shown>,
        Res<crate::skinned::Skinned>,
        Res<crate::login::FrontEnd>,
        Res<crate::loading::Screen>,
    ),
    (preview, messages, clock): (
        Res<crate::select_preview::Preview>,
        Res<crate::hud::messages::Messages>,
        crate::real_clock::RealClock,
    ),
    (mut options, settings): (
        ResMut<crate::options::OptionsState>,
        Res<crate::ViewerSettings>,
    ),
) {
    let focused = keys.focused();
    let keys = navigation.sample(&keys.input);
    // The world's characters, or the preview's, until a character is in.
    let visible = front.screen(&online) == crate::login::Screen::Characters && !editor.active();
    if visible != shown.is_open(WindowId::CharacterSelect) {
        if visible {
            shown.open(WindowId::CharacterSelect);
        } else {
            shown.close(WindowId::CharacterSelect);
        }
    }
    // Invalidate only this owner's stale dialog; other confirmation questions
    // keep their own answer lifecycle.
    if let Some(question @ crate::confirm::Question::DeleteCharacter { .. }) = asked.question()
        && (!visible
            || online
                .deletion
                .prompt()
                .map(crate::character_delete::question)
                != Some(question))
    {
        asked.withdraw();
    }
    if let Some(request) = online.deletion.prompt().cloned() {
        if !visible {
            online.deletion.cancel(&request);
        } else if let Some(yes) = asked.answer(crate::character_delete::question(&request)) {
            if yes {
                if let Err(error) =
                    online.submit_character_deletion(&request, request.name(), &outbox)
                {
                    online.deletion.cancel(&request);
                    if let Some(selection) = online.selection.as_mut() {
                        selection.message = error;
                    }
                }
            } else {
                online.deletion.cancel(&request);
                if let Some(selection) = online.selection.as_mut() {
                    selection.message.clear();
                }
            }
        }
    }
    let blocked = online.deletion.blocked();
    let deletion_message = online.deletion.message();
    if let Some(selection) = online.selection.as_mut() {
        selection.expire_refusal(clock.now());
        selection.held = blocked;
        if let Some(message) = deletion_message {
            selection.message = message;
        }
    }
    let mut ask_delete = false;
    let mut entered = None;
    let (choosing, world) = online.choosing();
    // The character's saved filters, for the generation the world speaks.
    let saved = |name: &str| {
        let Some(world_name) = world.world_name() else {
            return (None, eq_client_core::exchange::PlayerTrade::Everyone);
        };
        let profile = crate::profile_files::CharacterProfile {
            world: world_name.to_owned(),
            character: name.to_owned(),
        };
        let saved = options.saved_options(settings.0.settings_directory.as_ref(), Some(&profile));
        (
            Some(saved.chat_filters.for_session(world.generation())),
            saved.player_trade,
        )
    };
    if visible
        && focused
        && let Some(selection) = choosing
        && !selection.submitted
        && !blocked
    {
        for action in buttons.iter() {
            if editor.active() {
                break;
            }
            match action {
                // An empty slot starts a draft when the session offers creation.
                Action::Choose(slot) => {
                    selection.message.clear();
                    if selection.entries.iter().any(|entry| entry.slot == *slot) {
                        selection.selected = Some(*slot);
                    } else if selection.can_create_at(*slot) {
                        editor.open(selection, world);
                    }
                }
                Action::Enter => entered = selection.enter(&outbox, world, saved).or(entered),
                Action::Delete => {
                    ask_delete = selection.deletion.is_some() && selection.selected.is_some();
                }
                Action::Quit => (),
            }
        }
        if keys.just_pressed(KeyCode::ArrowDown) || keys.just_pressed(KeyCode::ArrowUp) {
            selection.message.clear();
            let index = selection
                .entries
                .iter()
                .position(|entry| Some(entry.slot) == selection.selected);
            let count = selection.entries.len();
            if count != 0 {
                let next = index.map_or(0, |index| {
                    if keys.just_pressed(KeyCode::ArrowUp) {
                        (index + count - 1) % count
                    } else {
                        (index + 1) % count
                    }
                });
                selection.selected = Some(selection.entries[next].slot);
            }
        }
        // The Delete key as a shortcut to the confirmation is this client's
        // own (inferred, recording checklist 6.383).
        if keys.just_pressed(KeyCode::Delete) && selection.deletion.is_some() {
            ask_delete = true;
        }
        if keys.just_pressed(KeyCode::KeyC) {
            editor.open(selection, world);
        }
        if !editor.active() && keys.just_pressed(KeyCode::Enter) {
            entered = selection.enter(&outbox, world, saved).or(entered);
        }
    }
    if let Some(Entered { filters }) = entered {
        options.choose_filters(filters);
    }
    if ask_delete && !editor.active() {
        match online.prepare_character_deletion() {
            Ok(request) => {
                if !asked.ask(crate::character_delete::question(&request)) {
                    online.deletion.cancel(&request);
                }
            }
            Err(error) => {
                if let Some(selection) = online.selection.as_mut() {
                    selection.message = error;
                }
            }
        }
    }
    let status = lines.status.text();
    let fallback_confirmation = !skinned.has(WindowId::Confirmation);
    let skinned = skinned.has(WindowId::CharacterSelect);
    let showing = preview.showing();
    let mode = options
        .options
        .presentation
        .selected(eq_client_core::options::DisplayChoice::LoadingScreen);
    let revision = screen.revision();
    let signature = format!(
        "{visible}:{skinned}:{fallback_confirmation}:{showing}:{status}:{mode}:{revision}:{:?}",
        online.selection.as_ref().map(|s| (
            s.id,
            s.selected,
            s.submitted,
            &s.message,
            &s.unavailable,
            s.creation,
            s.deletion,
            s.held,
            s.entries.len()
        ))
    );
    if *previous == signature {
        return;
    }
    *previous = signature;
    for root in &roots {
        commands.entity(root).despawn();
    }
    if !visible {
        return;
    }
    if fallback_confirmation && let Some(request) = online.deletion.prompt() {
        deletion_confirmation(&mut commands, request);
    }
    // Once Enter World is asked for, the loading screen covers the list
    // until the zone admits the character and the zone's own cover takes
    // over, so the two read as one (inferred, 6.222). It also covers the
    // screen while the world has sent no list, as after a camp, while a new
    // world connection logs in and the server lists the characters again;
    // the list kept from before is never shown, being one the server has not
    // sent (inferred, 6.331).
    if online.selection.as_ref().is_none_or(Selection::entering) {
        crate::loading::cover(&mut commands, &screen, Root, Display::Flex, mode);
    } else {
        if let Some(selection) = online
            .selection
            .as_ref()
            .filter(|s| !s.unavailable.is_empty())
        {
            unavailable_dialog(&mut commands, selection);
        }
        let line = character_line(online.selection.as_ref(), &messages);
        spawn(
            &mut commands,
            online.selection.as_ref(),
            (status, line.as_deref()),
            (skinned, showing),
        );
    }
}

/// Writes each character's name on the skin's character buttons, and the
/// skin's own words on empty slots, dimmed only when creation is unavailable.
/// Hovering names the character's level or explains the empty slot's action.
#[allow(clippy::needless_pass_by_value)] // Bevy system parameters are value wrappers.
pub(super) fn names(
    online: Res<OnlineState>,
    mut words: Query<(&SlotName, &mut Text, &mut TextColor)>,
    mut tips: Query<(&Action, &mut crate::tooltip::Tooltip)>,
) {
    let entries = online
        .selection
        .as_ref()
        .map_or(&[][..], |selection| &selection.entries[..]);
    let entry = |slot: u8| entries.iter().find(|entry| entry.slot == slot);
    for (name, mut text, mut color) in &mut words {
        let empty_ink = if online
            .selection
            .as_ref()
            .is_some_and(|selection| selection.can_create_at(name.slot))
        {
            name.ink
        } else {
            theme::INK_DIM
        };
        let (wanted, ink) = entry(name.slot).map_or((name.empty.as_str(), empty_ink), |entry| {
            (entry.name.as_str(), name.ink)
        });
        if text.0 != wanted {
            wanted.clone_into(&mut text.0);
        }
        if color.0 != ink {
            color.0 = ink;
        }
    }
    for (action, mut tip) in &mut tips {
        let Action::Choose(slot) = action else {
            continue;
        };
        let wanted = match (&online.selection, entry(*slot)) {
            (_, Some(entry)) => entry
                .level
                .map_or_else(String::new, |level| format!("Level {level}")),
            (Some(selection), None) if selection.can_create_at(*slot) => {
                "Create a character".to_owned()
            }
            (Some(_), None) => "No character available in this slot".to_owned(),
            (None, None) => String::new(),
        };
        if tip.0 != wanted {
            tip.0 = wanted;
        }
    }
}

/// What the list says under it: the session's state, its messages, or how
/// to use it.
fn guidance<'a>(selection: Option<&'a Selection>, status: &'a str) -> &'a str {
    match selection {
        None => status,
        Some(selection) if !selection.message.is_empty() => &selection.message,
        Some(selection) if selection.entries.is_empty() => {
            if selection.can_create().is_some() {
                "Choose an empty character slot to create a character."
            } else {
                "No characters available on this server."
            }
        }
        Some(_) => "Select a character | Up/Down: browse | Enter: connect",
    }
}

/// The official client's string for a character's line in explore mode:
/// its name, level, class and zone (from the program, 0x5000ba).
const CHARACTER_LINE: u32 = 6681;

/// The highlighted character's line under the list. The installed client's
/// words for it in explore mode, which the official client shows only there
/// (from the program; under the list is this client's place for it, 6.109),
/// with the name, the level, the class's name and the zone's long name in
/// that order, when all four are known; the zone's long name alone when the
/// level or the class is unknown or the installation lacks the string; and
/// nothing when the zone is unknown.
fn character_line(
    selection: Option<&Selection>,
    messages: &crate::hud::messages::Messages,
) -> Option<String> {
    let selection = selection?;
    let entry = selection.entry(selection.chosen()?)?;
    let zone = selection.chosen_zone()?;
    let class = entry.look.and_then(|look| {
        let id = eq_client_core::classes::select_name_string(look.class);
        let name = messages.argument_free(id);
        if name.is_none() {
            debug!(
                "The installed string table lacks string {id} for class {}",
                look.class
            );
        }
        name
    });
    let (Some(level), Some(class)) = (entry.level, class) else {
        return Some(zone.to_owned());
    };
    let arguments = [
        entry.name.clone(),
        level.to_string(),
        class.to_owned(),
        zone.to_owned(),
    ];
    Some(
        messages
            .formatted(CHARACTER_LINE, &arguments)
            .unwrap_or_else(|| {
                debug!("The installed string table lacks string {CHARACTER_LINE}");
                zone.to_owned()
            }),
    )
}

/// Covers the scene behind the screen until a character has completed zone
/// admission: under the skin's list, with the list's guidance at its foot,
/// or with the client's own panel on it. While the highlighted character
/// stands in the scene (`showing`), the cover is clear and lets the pointer
/// through to the camera, and the client's own panel moves to the left.
#[allow(clippy::too_many_lines, reason = "one character-selection panel tree")]
fn spawn(
    commands: &mut Commands,
    selection: Option<&Selection>,
    (status, line): (&str, Option<&str>),
    (skinned, showing): (bool, bool),
) {
    let backdrop = BackgroundColor(if showing { Color::NONE } else { theme::COVER });
    if skinned {
        let mut root = commands.spawn((
            Root,
            // Under the skin's list, which is drawn at the screen's layer.
            GlobalZIndex(super::windows::Layer::Screen.base() - 1),
            Node {
                position_type: PositionType::Absolute,
                width: percent(100),
                height: percent(100),
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                justify_content: JustifyContent::FlexEnd,
                row_gap: px(6),
                padding: UiRect::bottom(px(40)),
                ..default()
            },
            backdrop,
        ));
        if !showing {
            root.insert(Button);
        }
        root.with_children(|root| {
            if let Some(line) = line {
                theme::label(root, line, Size::Label);
            }
            theme::label(root, guidance(selection, status), Size::Label);
        });
        return;
    }
    let mut root = commands.spawn((
        Root,
        GlobalZIndex(super::windows::Layer::Screen.base() - 1),
        Node {
            position_type: PositionType::Absolute,
            width: percent(100),
            height: percent(100),
            align_items: AlignItems::Center,
            justify_content: if showing {
                JustifyContent::FlexStart
            } else {
                JustifyContent::Center
            },
            padding: UiRect::left(px(if showing { 40 } else { 0 })),
            ..default()
        },
        backdrop,
    ));
    if !showing {
        root.insert(Button);
    }
    root.with_children(|root| {
        root.spawn((
            Node {
                width: px(440),
                max_width: percent(95),
                padding: UiRect::all(px(24)),
                flex_direction: FlexDirection::Column,
                row_gap: px(12),
                border_radius: BorderRadius::all(px(8)),
                ..default()
            },
            BackgroundColor(theme::TITLE_BAR),
        ))
        .with_children(|panel| {
            theme::label(panel, "CHARACTER SELECT", Size::Display);
            button(panel, Action::Quit, "Back / Disconnect", false);
            let Some(selection) = selection else {
                theme::label(panel, guidance(selection, status), Size::Large);
                return;
            };
            for entry in &selection.entries {
                let detail = entry
                    .level
                    .map_or_else(String::new, |level| format!("  |  Level {level}"));
                button(
                    panel,
                    Action::Choose(entry.slot),
                    &format!("{}{detail}", entry.name),
                    selection.selected == Some(entry.slot),
                );
            }
            if let Some(rules) = selection.can_create() {
                for slot in (0..=u8::MAX).take(rules.slots()) {
                    if selection.can_create_at(slot) {
                        button(panel, Action::Choose(slot), "Create New Character", false);
                    }
                }
            } else if selection.full() {
                theme::label(panel, "All character slots are occupied.", Size::Label);
            }
            if selection.selected.is_some() && !selection.submitted && !selection.held {
                button(panel, Action::Enter, "Enter World", true);
                if selection.deletion.is_some() {
                    button(panel, Action::Delete, "Delete Character", false);
                }
            }
            if let Some(line) = line {
                theme::label(panel, line, Size::Label);
            }
            theme::label(panel, guidance(Some(selection), status), Size::Label);
        });
    });
}

fn unavailable_dialog(commands: &mut Commands, selection: &Selection) {
    commands
        .spawn((
            Root,
            GlobalZIndex(super::windows::Layer::Tool.base() + 100),
            Node {
                position_type: PositionType::Absolute,
                left: px(0),
                right: px(0),
                top: px(0),
                bottom: px(0),
                margin: UiRect::all(auto()),
                width: px(440),
                max_width: percent(95),
                height: Val::Auto,
                max_height: px(140),
                padding: UiRect::all(px(16)),
                flex_direction: FlexDirection::Column,
                justify_content: JustifyContent::Center,
                ..default()
            },
            BackgroundColor(theme::TITLE_BAR),
        ))
        .with_children(|panel| {
            for (line, _) in &selection.unavailable {
                theme::label(panel, line, Size::Large);
            }
        });
}

/// A skin without the confirmation window still offers the same explicit
/// Yes/No question. Both buttons feed the ordinary confirmation owner.
fn deletion_confirmation(commands: &mut Commands, request: &eq_client_core::deletion::Request) {
    commands
        .spawn((
            Root,
            GlobalZIndex(super::windows::Layer::Tool.base() + 100),
            Button,
            Node {
                position_type: PositionType::Absolute,
                width: percent(100),
                height: percent(100),
                align_items: AlignItems::Center,
                justify_content: JustifyContent::Center,
                ..default()
            },
            BackgroundColor(theme::COVER),
        ))
        .with_children(|root| {
            root.spawn((
                Node {
                    width: px(440),
                    max_width: percent(95),
                    padding: UiRect::all(px(24)),
                    flex_direction: FlexDirection::Column,
                    row_gap: px(12),
                    ..default()
                },
                BackgroundColor(theme::TITLE_BAR),
            ))
            .with_children(|panel| {
                theme::label(
                    panel,
                    &format!(
                        "Delete character {}? This may permanently remove the character.",
                        request.name()
                    ),
                    Size::Large,
                );
                theme::button_with(
                    panel,
                    crate::confirm::AnswerButton(true),
                    "Yes, delete this character",
                    Size::Large,
                );
                theme::button_with(
                    panel,
                    crate::confirm::AnswerButton(false),
                    "No, keep this character",
                    Size::Large,
                );
                button(panel, Action::Quit, "Back / Disconnect", false);
            });
        });
}

fn button(parent: &mut ChildSpawnerCommands, action: Action, text: &str, selected: bool) {
    theme::button_with(parent, action, text, Size::Large).insert((
        Node {
            padding: UiRect::all(px(10)),
            ..default()
        },
        BackgroundColor(theme::button(true, selected, Interaction::None)),
    ));
}

/// How the character list binds its skin's buttons: its eight character
/// buttons show the slots of the server's list in order, each with the
/// character's name or the skin's words for an empty slot, which opens
/// creation; Enter World enters with the chosen one, Delete asks first and
/// Quit leaves the game. Rotating characters, the tutorial, exploring and
/// returning home are not in this client yet.
pub(crate) struct Skin;

impl crate::skinned::SkinWindow for Skin {
    fn button(&self, id: &str, _owner: WindowId) -> Option<crate::skinned::Bound> {
        use crate::skinned::{Bound, SkinButton, aligned, at};
        use crate::theme::{self, Size};
        use eq_client_assets::sidl::Align;
        let does = |name: &'static str, action: fn() -> Action| {
            Bound::new(name, move |drawn, site| {
                drawn.insert((Button, action(), SkinButton(site.button.look.clone())));
            })
        };
        Some(match id {
            "Enter_World_Button" => does("EntersWorld", || Action::Enter),
            "Delete_Button" => does("DeletesCharacter", || Action::Delete),
            "Quit_Button" => does("Quits", || Action::Quit),
            _ => {
                let Some(slot) = id
                    .strip_prefix("Char")
                    .and_then(|rest| rest.strip_suffix("_Button"))
                    .and_then(|number| number.parse::<u8>().ok())
                    .filter(|number| (1..=8).contains(number))
                    .map(|number| number - 1)
                else {
                    return Some(Bound::nothing());
                };
                Bound::new(("CharacterSlot", slot), move |drawn, site| {
                    drawn.insert((
                        Button,
                        Action::Choose(slot),
                        SkinButton(site.button.look.clone()),
                        crate::tooltip::Tooltip::default(),
                    ));
                })
                .inside(move |inner, site, ink| {
                    let empty = site.button.text.clone().unwrap_or_default();
                    aligned(
                        inner,
                        at(0.0, (site.area.height - 12.0) / 2.0, site.area.width, 12.0),
                        Align::Center,
                        (
                            theme::text(empty.as_str(), Size::Small, ink),
                            SlotName { slot, empty, ink },
                        ),
                    );
                })
            }
        })
    }
}

#[cfg(test)]
mod tests;
