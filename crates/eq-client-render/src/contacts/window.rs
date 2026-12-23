//! The installed Friends window uses the same per-character lists as chat.
use super::{Asked, answer};
use crate::controls_base::{Button, Interaction};
use crate::keys::{Holder, Keyboard};
use crate::{
    chat::{
        ChatState,
        commands::{Runner, SlashCommands},
        system_line,
    },
    clicks::Clicks,
    hud::messages::Messages,
    keys::{Typing, search},
    online::OnlineState,
    options::OptionsState,
    outbox::Outbox,
    profile_files::{CharacterProfile, Profile},
    skinned::{Greyed, SkinId},
    theme,
    windows::{Shown, WindowId},
};
use bevy::{
    clipboard::{Clipboard, ClipboardRead},
    ecs::system::EntityCommands,
    input::keyboard::{Key, KeyboardInput},
    prelude::*,
};
use eq_client_core::contacts::{Contacts, ENTRY_LIMIT, NameList};
use eq_client_state::asks::Asks;

/// The edited field also identifies its page.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Page {
    Friends,
    Ignore,
}

impl Page {
    pub(crate) fn field(window: WindowId, id: Option<&str>) -> Option<Self> {
        match (window, id) {
            (WindowId::Friends, Some("NameInput")) => Some(Self::Friends),
            (WindowId::Friends, Some("IgnoreNameInput")) => Some(Self::Ignore),
            _ => None,
        }
    }

    fn index(self) -> usize {
        match self {
            Self::Friends => 0,
            Self::Ignore => 1,
        }
    }

    fn list(self, contacts: &Contacts) -> &NameList {
        match self {
            Self::Friends => &contacts.friends,
            Self::Ignore => &contacts.ignored,
        }
    }

    fn toggle(self, name: String) -> Asked {
        match self {
            Self::Friends => Asked::Friends(Some(name)),
            Self::Ignore => Asked::Ignore(Some(name)),
        }
    }

    fn row_id(self, index: usize) -> String {
        let prefix = match self {
            Self::Friends => "FriendRow",
            Self::Ignore => "IgnoreRow",
        };
        format!("{prefix}_{}", index + 1)
    }
}

/// Bind the skin's actual edit control for both pointer and scripted input.
pub(crate) fn bind_field(
    field: &mut EntityCommands,
    owner: WindowId,
    id: Option<&str>,
) -> Option<Page> {
    let id = id?;
    let page = Page::field(owner, Some(id))?;
    field.insert((
        Button,
        page,
        SkinId {
            window: owner,
            id: id.into(),
        },
    ));
    Some(page)
}

#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Action {
    Add(Page),
    Delete(Page),
    Who,
    Contact,
}

impl Action {
    pub(crate) fn named(id: &str) -> Option<Self> {
        Some(match id {
            "AddButton" => Self::Add(Page::Friends),
            "DeleteButton" => Self::Delete(Page::Friends),
            "IgnoreAddButton" => Self::Add(Page::Ignore),
            "IgnoreDeleteButton" => Self::Delete(Page::Ignore),
            "WhoButton" => Self::Who,
            "ContactButton" => Self::Contact,
            _ => return None,
        })
    }
}

#[derive(Default)]
struct Choice {
    draft: String,
    selected: Vec<String>,
    anchor: Option<String>,
}

impl Choice {
    fn choose(&mut self, name: &str, list: &[String], control: bool, shift: bool) {
        let Some(index) = list.iter().position(|entry| entry == name) else {
            return;
        };
        if shift
            && let Some(start) = list
                .iter()
                .position(|entry| Some(entry) == self.anchor.as_ref())
        {
            if !control {
                self.selected.clear();
            }
            for entry in &list[start.min(index)..=start.max(index)] {
                if !self.selected.contains(entry) {
                    self.selected.push(entry.clone());
                }
            }
        } else {
            if !control {
                self.selected.clear();
            }
            if let Some(i) = self.selected.iter().position(|entry| entry == name) {
                self.selected.remove(i);
            } else {
                self.selected.push(name.to_owned());
            }
            self.anchor = Some(name.to_owned());
        }
    }

    /// Native list notifications enumerate selected rows in display order.
    fn selected(&self, list: &NameList) -> Vec<String> {
        list.names()
            .iter()
            .filter(|name| self.selected.contains(name))
            .cloned()
            .collect()
    }
}

#[derive(Resource, Default)]
struct WindowState {
    pages: [Choice; 2],
    editing: Option<Page>,
    submit: Option<Page>,
    profile: Option<CharacterProfile>,
}

#[derive(Component)]
pub(crate) struct Draft(pub(crate) Page);

#[derive(Component)]
struct Row(Page, String);

#[derive(Component)]
pub(crate) struct Rows {
    page: Page,
    names: Vec<String>,
}

impl Rows {
    pub(crate) const fn new(page: Page) -> Self {
        Self {
            page,
            names: Vec::new(),
        }
    }
}

fn apply_name(
    page: Page,
    name: String,
    chat: &mut ChatState,
    online: &OnlineState,
    messages: &Messages,
) {
    let (lines, changed) = answer(
        page.toggle(name),
        &mut chat.contacts.lists,
        online.world(),
        messages,
    );
    chat.contacts.changed |= changed;
    for line in lines {
        chat.history.push(system_line(line));
    }
}

impl WindowState {
    fn enabled(&self, action: Action, contacts: &Contacts) -> bool {
        match action {
            Action::Who => true,
            Action::Add(page) => !self.pages[page.index()].draft.is_empty(),
            Action::Delete(page) => self.pages[page.index()]
                .selected
                .iter()
                .any(|name| page.list(contacts).contains(name)),
            Action::Contact => self.pages[0]
                .selected
                .iter()
                .any(|name| contacts.friends.contains(name)),
        }
    }

    fn apply(
        &mut self,
        action: Action,
        (chat, online, typing): (&mut ChatState, &mut OnlineState, &mut Typing),
        (asks, commands): (&mut Asks, &SlashCommands),
        outbox: &Outbox,
        options: &OptionsState,
        messages: &Messages,
    ) {
        if !self.enabled(action, &chat.contacts.lists) || !online.world().in_world() {
            return;
        }
        match action {
            Action::Add(page) => {
                let choice = &mut self.pages[page.index()];
                apply_name(
                    page,
                    std::mem::take(&mut choice.draft),
                    chat,
                    online,
                    messages,
                );
                choice.selected.clear();
                choice.anchor = None;
            }
            Action::Delete(page) => {
                let choice = &mut self.pages[page.index()];
                for name in choice.selected(page.list(&chat.contacts.lists)) {
                    apply_name(page, name, chat, online, messages);
                }
                choice.selected.clear();
                choice.anchor = None;
            }
            Action::Contact => {
                if let Some(name) = self.pages[0].selected(&chat.contacts.lists.friends).first() {
                    let tell = messages.text(13_974, "/tell");
                    let written: Result<(), &str> =
                        chat.write_line(typing, outbox.scripted(), |chat| {
                            chat.contact_draft(&tell, name);
                            Ok(())
                        });
                    if let Err(reason) = written {
                        chat.refuse(reason);
                    }
                }
            }
            Action::Who => {
                let selected = self.pages[0].selected(&chat.contacts.lists.friends);
                let line = match selected.as_slice() {
                    [name] => format!("/who all {name}"),
                    _ => "/who all friends".to_owned(),
                };
                if let Err(error) = (Runner {
                    chat,
                    asks,
                    commands,
                    online,
                    outbox,
                    qol: &options.options.qol,
                })
                .typed(&line)
                {
                    chat.refuse(error);
                }
            }
        }
    }
}

fn focus(
    profile: Res<Profile>,
    shown: Res<Shown>,
    mouse: Res<ButtonInput<MouseButton>>,
    fields: Query<(&Interaction, &Page)>,
    mut state: ResMut<WindowState>,
    mut typing: ResMut<Typing>,
) {
    if state.profile != profile.key() {
        *state = WindowState {
            profile: profile.key(),
            ..default()
        };
    }
    if !shown.displayed(WindowId::Friends) {
        state.editing = None;
        state.submit = None;
        for page in &mut state.bypass_change_detection().pages {
            page.selected.clear();
            page.anchor = None;
        }
    } else if mouse.any_just_pressed([MouseButton::Left, MouseButton::Right]) {
        state.editing = fields
            .iter()
            .find_map(|(touch, page)| (*touch == Interaction::Pressed).then_some(*page));
        if state.editing.is_some() {
            typing.composing = false;
            typing.set(Holder::Quantity, false);
            typing.set(Holder::MapSearch, false);
        }
    }
    typing.set(Holder::Contacts, state.editing.is_some());
}

fn edit(
    mut events: MessageReader<KeyboardInput>,
    keys: Res<ButtonInput<Key>>,
    mut clipboard: Option<ResMut<Clipboard>>,
    mut pending: Local<Option<ClipboardRead>>,
    mut state: ResMut<WindowState>,
    mut typing: ResMut<Typing>,
) {
    let Some(page) = state.editing else {
        events.clear();
        *pending = None;
        return;
    };
    let events: Vec<_> = events.read().cloned().collect();
    let finish = search::edit_up_to(
        &mut state.pages[page.index()].draft,
        ENTRY_LIMIT,
        &events,
        &keys,
        clipboard.as_deref_mut(),
        &mut pending,
    );
    match finish {
        Some(search::Finish::Enter) => {
            state.submit = Some(page);
        }
        Some(search::Finish::Escape) => {
            state.editing = None;
            typing.take_escape();
        }
        None => {}
    }
}

fn input(
    (rows, actions, tabs): (Clicks<Row>, Clicks<Action>, Clicks<crate::skinned::SkinTab>),
    (shown, keys, options, messages): (
        Res<Shown>,
        Res<ButtonInput<KeyCode>>,
        Res<OptionsState>,
        Res<Messages>,
    ),
    mut state: ResMut<WindowState>,
    (mut chat, mut asks, commands): (ResMut<ChatState>, ResMut<Asks>, Res<SlashCommands>),
    mut online: ResMut<OnlineState>,
    outbox: ResMut<Outbox>,
    mut typing: ResMut<Typing>,
) {
    if !shown.displayed(WindowId::Friends) {
        return;
    }
    if tabs.iter().any(|tab| tab.window == WindowId::Friends) {
        for page in &mut state.pages {
            page.selected.clear();
            page.anchor = None;
        }
        state.editing = None;
    }
    for Row(page, name) in rows.iter() {
        state.pages[page.index()].choose(
            name,
            page.list(&chat.contacts.lists).names(),
            keys.any_pressed([KeyCode::ControlLeft, KeyCode::ControlRight]),
            keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]),
        );
    }
    let submitted = state.submit.take().map(Action::Add);
    for action in submitted.into_iter().chain(actions.iter().copied()) {
        state.apply(
            action,
            (&mut chat, &mut online, &mut typing),
            (&mut asks, &commands),
            &outbox,
            &options,
            &messages,
        );
    }
}

fn fill(
    mut commands: Commands,
    chat: Res<ChatState>,
    state: Res<WindowState>,
    mut lists: Query<(Entity, &mut Rows)>,
    mut drafts: Query<(&Draft, &mut Text)>,
    mut rows: Query<(&Row, &mut BackgroundColor)>,
    buttons: Query<(Entity, &Action, Has<Greyed>)>,
) {
    for (entity, mut list) in &mut lists {
        let page = list.page;
        let names = page.list(&chat.contacts.lists).names();
        if list.names == names {
            continue;
        }
        names.clone_into(&mut list.names);
        commands
            .entity(entity)
            .despawn_children()
            .with_children(|ui| {
                for (index, name) in names.iter().enumerate() {
                    ui.spawn((
                        Button,
                        Row(page, name.clone()),
                        SkinId {
                            window: WindowId::Friends,
                            id: page.row_id(index),
                        },
                        Node {
                            width: percent(100),
                            min_height: px(18),
                            padding: UiRect::left(px(3)),
                            flex_shrink: 0.0,
                            ..default()
                        },
                        BackgroundColor(Color::NONE),
                    ))
                    .with_child((
                        theme::text(name.as_str(), theme::Size::Small, theme::INK_BRIGHT),
                        bevy::ui::FocusPolicy::Pass,
                    ));
                }
            });
    }
    for (Draft(page), mut text) in &mut drafts {
        let value = &state.pages[page.index()].draft;
        if &text.0 != value {
            text.0.clone_from(value);
        }
    }
    for (Row(page, name), mut color) in &mut rows {
        color.set_if_neq(BackgroundColor(
            if state.pages[page.index()].selected.contains(name) {
                theme::BUTTON_ON
            } else {
                Color::NONE
            },
        ));
    }
    for (entity, action, greyed) in &buttons {
        let enabled = state.enabled(*action, &chat.contacts.lists);
        if enabled && greyed {
            commands.entity(entity).remove::<Greyed>();
        }
        if !enabled && !greyed {
            commands.entity(entity).insert(Greyed);
        }
    }
}

pub(super) fn install(app: &mut App) {
    app.init_resource::<WindowState>()
        .add_systems(
            Update,
            (focus, edit)
                .chain()
                .in_set(Keyboard::Claims(Holder::Contacts)),
        )
        .add_systems(
            Update,
            input
                .in_set(crate::Slot::Buttons)
                .after(crate::inventory::ground_drop::input),
        )
        .add_systems(Update, fill.in_set(crate::Slot::Fill));
}

/// How the Friends window binds its skin's buttons.
pub(crate) struct Skin;

impl crate::skinned::SkinWindow for Skin {
    fn tabs(&self) -> Option<crate::skinned::TabRules> {
        Some(crate::skinned::TabRules {
            named: true,
            ..Default::default()
        })
    }

    fn text_box(
        &self,
        id: Option<&str>,
        owner: crate::windows::WindowId,
        boxed: &mut bevy::ecs::system::EntityCommands<'_>,
    ) {
        bind_field(boxed, owner, id);
    }
    fn text_words(
        &self,
        id: Option<&str>,
        owner: crate::windows::WindowId,
        words: &mut bevy::ecs::system::EntityCommands<'_>,
    ) {
        if let Some(page) = Page::field(owner, id) {
            words.insert(Draft(page));
        }
    }

    fn list(&self, id: &str, _owner: crate::windows::WindowId) -> Option<crate::skinned::Listed> {
        let page = match id {
            "FriendsList" => Page::Friends,
            "IgnoreList" => Page::Ignore,
            _ => return None,
        };
        Some(crate::skinned::Listed::carries(move |_| Rows::new(page)))
    }

    fn button(&self, id: &str, _owner: crate::windows::WindowId) -> Option<crate::skinned::Bound> {
        Action::named(id).map(crate::skinned::Bound::carries)
    }
}

#[cfg(test)]
mod tests;
