//! The public note comes from the guild roster. Personal notes and the offline
//! filter belong to the viewing character's local profile.
use super::management::{self, Selection};
use crate::controls_base::{Button, Interaction};
use crate::keys::Holder;
use crate::{
    keys::{Typing, search},
    online::OnlineState,
    outbox::Outbox,
    profile_files::{self, Store},
    theme::{self, Size},
    windows::{Frame, Shown, WindowId},
};
use bevy::{
    clipboard::{Clipboard, ClipboardRead},
    input::keyboard::{Key, KeyboardInput},
    prelude::*,
};
use eq_client_core::{ClientCommand, guild::GuildCommand, stamp::Stamp, world::ClientWorld};
use std::{collections::BTreeMap, time::Instant};

#[cfg(test)]
mod tests;

#[derive(Clone, Copy, Component, PartialEq, Eq)]
pub(crate) enum Field {
    Public,
    Personal,
}

#[derive(Clone, Copy, Component)]
pub(crate) enum Action {
    Public,
    Personal,
    Offline,
}

#[derive(Default)]
struct Editor {
    member: Option<Selection>,
    public: String,
    received: Option<String>,
    personal: String,
    focus: Option<Field>,
    status: String,
}

/// The file prefix the personal notes are saved under.
const FILE: &str = "guild-notes";

#[derive(Resource)]
pub(crate) struct State {
    editor: Editor,
    store: Store,
    personal: BTreeMap<String, String>,
    show_offline: bool,
}

impl AsMut<crate::profile_files::Store> for State {
    fn as_mut(&mut self) -> &mut crate::profile_files::Store {
        &mut self.store
    }
}

impl Default for State {
    fn default() -> Self {
        Self {
            editor: Editor::default(),
            store: Store::default(),
            personal: BTreeMap::new(),
            show_offline: true,
        }
    }
}

impl State {
    pub(crate) const fn show_offline(&self) -> bool {
        self.show_offline
    }

    /// The player's own note on a member, where they wrote one.
    pub(crate) fn personal(&self, member: &str) -> Option<&str> {
        self.personal
            .get(&member.to_ascii_lowercase())
            .map(String::as_str)
    }

    pub(super) fn status(&self) -> &str {
        if !self.readable() {
            return "Could not read personal notes for this profile.";
        }
        &self.editor.status
    }

    fn follow(&mut self, world: &ClientWorld, settings: &crate::ViewerSettings, now: Instant) {
        self.store.retry(now);
        if !self.store.loaded {
            self.store.open(settings.0.settings_directory.as_ref());
        }
        let profile = profile_files::playing(world);
        if self.store.profile == profile {
            return;
        }
        self.store.profile = profile;
        self.editor = Editor::default();
        self.personal.clear();
        self.show_offline = true;
        let Some(profile) = self.store.profile.as_ref() else {
            return;
        };
        let file = profile_files::exact_name(FILE, profile);
        match self.store.load(&file) {
            Ok(Some(text)) => match serde_json::from_str::<(bool, BTreeMap<String, String>)>(&text)
            {
                Ok((show, personal)) => {
                    self.show_offline = show;
                    self.personal = personal;
                    self.store.loaded_text(text);
                }
                Err(error) => self.store.protect(&file, &error.to_string()),
            },
            Ok(None) => self.store.loaded_text(String::new()),
            Err(_) => {}
        }
    }

    /// Whether the profile's personal notes loaded, so an edit can be saved.
    fn readable(&self) -> bool {
        self.store.profile.as_ref().is_none_or(|profile| {
            !self
                .store
                .protected(&profile_files::exact_name(FILE, profile))
        })
    }

    fn persist(&mut self, now: Instant) {
        if let Some(profile) = &self.store.profile {
            let file = profile_files::exact_name(FILE, profile);
            if let Ok(text) = serde_json::to_string(&(self.show_offline, &self.personal)) {
                self.store.save(file, text, now);
            }
        }
    }

    fn select(&mut self, world: &ClientWorld, member: Option<&Selection>) {
        let selected = member.filter(|value| value.current(world));
        let received = selected.and_then(|value| world.guild_member_note(&value.member));
        if self.editor.member.as_ref() != selected {
            self.editor = Editor {
                member: selected.cloned(),
                public: received.unwrap_or_default().to_owned(),
                received: received.map(str::to_owned),
                personal: selected
                    .and_then(|s| self.personal.get(&s.member.to_ascii_lowercase()))
                    .cloned()
                    .unwrap_or_default(),
                ..default()
            };
        } else if received != self.editor.received.as_deref() {
            self.editor.received = received.map(str::to_owned);
            received
                .unwrap_or_default()
                .clone_into(&mut self.editor.public);
            if self.editor.focus == Some(Field::Public) {
                self.editor.focus = None;
            }
            self.editor.status = "Public note updated by the server.".into();
        }
    }

    fn enabled(&self, field: Field, world: &ClientWorld) -> bool {
        self.editor.member.as_ref().is_some_and(|s| {
            s.current(world)
                && match field {
                    Field::Public => s.can_edit_public_note(world),
                    Field::Personal => self.readable() && self.store.profile.is_some(),
                }
        })
    }

    fn save(&mut self, field: Field, world: &ClientWorld, outbox: &Outbox, now: Instant) {
        if !self.enabled(field, world) {
            return;
        }
        let Some(selected) = self.editor.member.as_ref() else {
            return;
        };
        self.editor.focus = None;
        match field {
            Field::Public => {
                let command = GuildCommand::SetPublicNote {
                    guild_id: selected.guild,
                    name: selected.member.clone(),
                    note: self.editor.public.clone(),
                };
                self.editor.status = if outbox
                    .send(
                        world,
                        ClientCommand::Guild(Stamp::now(selected.session).on(command)),
                    )
                    .is_ok()
                {
                    "Public note sent. The roster shows the last server update."
                } else {
                    "Public note could not be sent."
                }
                .into();
            }
            Field::Personal => {
                let key = selected.member.to_ascii_lowercase();
                if self.editor.personal.is_empty() {
                    self.personal.remove(&key);
                } else {
                    self.personal.insert(key, self.editor.personal.clone());
                }
                self.persist(now);
                self.editor.status = "Personal note updated locally.".into();
            }
        }
    }
}

pub(crate) fn update(
    mut state: ResMut<State>,
    managed: Res<management::State>,
    shown: Res<Shown>,
    online: Res<OnlineState>,
    outbox: ResMut<Outbox>,
    clicks: crate::clicks::Clicks<Action>,
    (settings, real): (Res<crate::ViewerSettings>, crate::real_clock::RealClock),
) {
    let world = online.world();
    let now = real.now();
    state.follow(world, &settings, now);
    let visible = shown.displayed(WindowId::Guild);
    state.select(world, managed.selected.as_ref().filter(|_| visible));
    if !visible {
        return;
    }
    for action in clicks.iter() {
        match action {
            Action::Offline => {
                state.show_offline = !state.show_offline;
                state.persist(now);
            }
            Action::Public => state.save(Field::Public, world, &outbox, now),
            Action::Personal => state.save(Field::Personal, world, &outbox, now),
        }
    }
}

/// Give the active edit box the shared text-input capture before chat and gameplay.
pub(crate) fn focus(
    mut state: Option<ResMut<State>>,
    mut typing: ResMut<Typing>,
    (shown, mouse): (Res<Shown>, Res<ButtonInput<MouseButton>>),
    frames: Query<(&WindowId, &Frame)>,
    fields: Query<(&Field, &Interaction)>,
    online: Option<Res<OnlineState>>,
) {
    let was = typing.has(Holder::GuildNote);
    typing.set(Holder::GuildNote, false);
    let Some(state) = state.as_mut() else {
        return;
    };
    let available = shown.displayed(WindowId::Guild)
        && frames
            .iter()
            .any(|(id, f)| *id == WindowId::Guild && !f.minimized())
        && !typing.has(Holder::Rebinding)
        && !typing.has(Holder::Login)
        && !typing.has(Holder::CharacterCreate)
        && !typing.has(Holder::Script);
    if !available {
        state.editor.focus = None;
    } else if mouse.any_just_pressed([MouseButton::Left, MouseButton::Right]) {
        state.editor.focus = fields.iter().find_map(|(f, i)| {
            (mouse.just_pressed(MouseButton::Left)
                && *i == Interaction::Pressed
                && online
                    .as_ref()
                    .is_some_and(|o| state.enabled(*f, o.world())))
            .then_some(*f)
        });
    }
    typing.set(Holder::GuildNote, state.editor.focus.is_some());
    if typing.has(Holder::GuildNote) {
        typing.composing = false;
        typing.set(Holder::MapSearch, false);
        typing.set(Holder::SpellSearch, false);
        typing.set(Holder::SpellSetName, false);
        typing.set(Holder::Quantity, false);
    }
    typing.spell_search_claimed |= was || typing.has(Holder::GuildNote);
}

pub(crate) fn edit(
    mut state: Option<ResMut<State>>,
    mut typing: ResMut<Typing>,
    mut keyboard: MessageReader<KeyboardInput>,
    keys: Res<ButtonInput<Key>>,
    mut clipboard: Option<ResMut<Clipboard>>,
    mut pending: Local<Option<ClipboardRead>>,
    mut previous: Local<Option<(Selection, Field)>>,
) {
    let Some((state, field)) = state
        .as_deref_mut()
        .and_then(|s| s.editor.focus.map(|f| (s, f)))
    else {
        keyboard.clear();
        *pending = None;
        *previous = None;
        return;
    };
    if previous.as_ref().map(|(member, kind)| (member, *kind))
        != state.editor.member.as_ref().map(|member| (member, field))
    {
        *pending = None;
        *previous = state.editor.member.clone().map(|member| (member, field));
    }
    let draft = match field {
        Field::Public => &mut state.editor.public,
        Field::Personal => &mut state.editor.personal,
    };
    let events: Vec<_> = keyboard.read().cloned().collect();
    if let Some(finish) = search::edit_up_to(
        draft,
        255,
        &events,
        &keys,
        clipboard.as_deref_mut(),
        &mut pending,
    ) {
        typing.take_escape_if(finish == search::Finish::Escape);
        typing.set(Holder::GuildNote, false);
        state.editor.focus = None;
        *pending = None;
    }
}

pub(super) fn controls(parent: &mut ChildSpawnerCommands, width: f32, height: f32) {
    let button_width = (width * 0.32).min(170.0);
    let input_width = (width - button_width - 20.0).max(1.0);
    for (field, action, input, update, y, caption) in [
        (
            Field::Public,
            Action::Public,
            "PublicInput",
            "UpdatePublicButton",
            height - 148.0,
            "Update public note",
        ),
        (
            Field::Personal,
            Action::Personal,
            "PersonalInput",
            "UpdatePersonalButton",
            height - 124.0,
            "Save personal note",
        ),
    ] {
        parent.spawn((
            Button,
            field,
            crate::inventory::cursor::TextCursor,
            crate::skinned::SkinId {
                window: WindowId::Guild,
                id: input.into(),
            },
            crate::skinned::at(8., y, input_width, 22.),
            BackgroundColor(theme::INSET),
            theme::text("", Size::Small, theme::INK_BRIGHT),
            TextLayout::new(Justify::Left, LineBreak::NoWrap),
        ));
        parent.spawn((
            Button,
            action,
            crate::skinned::SkinId {
                window: WindowId::Guild,
                id: update.into(),
            },
            crate::skinned::at(12. + input_width, y, button_width, 22.),
            BackgroundColor(theme::BUTTON_OFF),
            theme::text(caption, Size::Small, theme::INK_BRIGHT),
        ));
    }
    parent.spawn((
        Button,
        Action::Offline,
        crate::skinned::SkinId {
            window: WindowId::Guild,
            id: "ShowOfflineButton".into(),
        },
        crate::skinned::at(width - 134., 23., 126., 21.),
        BackgroundColor(theme::BUTTON_OFF),
        theme::text("Show offline", Size::Small, theme::INK_BRIGHT),
    ));
}

pub(crate) fn present(
    state: Res<State>,
    online: Res<OnlineState>,
    mut fields: Query<(&Field, &mut Text, &mut TextColor), Without<Action>>,
    mut actions: Query<(&Action, &Interaction, &mut BackgroundColor, &mut Text)>,
) {
    for (field, mut text, mut color) in &mut fields {
        let (label, draft) = match field {
            Field::Public => ("Public", &state.editor.public),
            Field::Personal => ("Personal", &state.editor.personal),
        };
        let caret = if state.editor.focus == Some(*field) {
            "|"
        } else {
            ""
        };
        let words = format!("{label}: {draft}{caret}");
        if text.0 != words {
            text.0 = words;
        }
        color.set_if_neq(TextColor(if state.enabled(*field, online.world()) {
            theme::INK_BRIGHT
        } else {
            theme::INK_DIM
        }));
    }
    for (action, interaction, mut color, mut text) in &mut actions {
        let enabled = match action {
            Action::Public => state.enabled(Field::Public, online.world()),
            Action::Personal => state.enabled(Field::Personal, online.world()),
            Action::Offline => {
                let words = if state.show_offline {
                    "[x] Show offline"
                } else {
                    "[ ] Show offline"
                };
                if text.0 != words {
                    words.clone_into(&mut text.0);
                }
                true
            }
        };
        color.set_if_neq(BackgroundColor(theme::button(enabled, false, *interaction)));
    }
}
