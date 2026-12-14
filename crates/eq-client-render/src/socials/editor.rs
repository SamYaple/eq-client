//! The skinned editor stages changes to one character's fixed social slot.
use super::{State, page};
use crate::keys::Holder;
use crate::{
    clicks::Clicks,
    keys::{Typing, search},
    online::OnlineState,
    profile_files::CharacterProfile,
    windows::{Shown, Stack, WindowId},
};
use bevy::{
    clipboard::{Clipboard, ClipboardRead},
    input::keyboard::{Key, KeyboardInput},
    prelude::*,
};

const WINDOW: WindowId = WindowId::SocialEdit;

#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Field {
    Name,
    Line(usize),
}
impl Field {
    pub(crate) fn of(id: &str) -> Option<Self> {
        if id == "SEW_NameInput" {
            return Some(Self::Name);
        }
        id.strip_prefix("SEW_Line")?
            .strip_suffix("Input")?
            .parse::<usize>()
            .ok()
            .filter(|n| *n < 5)
            .map(Self::Line)
    }
    // The supported English Titanium UI sets the name edit to eight and each
    // command to 255. The native East Asian UI-language branch sets five.
    const fn limit(self) -> usize {
        match self {
            Self::Name => 8,
            Self::Line(_) => 255,
        }
    }
}
pub(crate) fn bind_field(
    owner: WindowId,
    id: Option<&str>,
    boxed: &mut bevy::ecs::system::EntityCommands,
) -> Option<Field> {
    let id = id.filter(|_| owner == WINDOW)?;
    let field = Field::of(id)?;
    boxed.insert((
        Button,
        field,
        crate::skinned::SkinId {
            window: owner,
            id: id.to_owned(),
        },
    ));
    Some(field)
}

#[derive(Component)]
pub(crate) struct Words(pub(crate) Field);
#[derive(Component)]
pub(crate) struct Ink(pub(crate) Color);
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Control {
    Accept,
    Clear,
    Color(u8),
}
impl Control {
    pub(crate) fn of(id: &str) -> Option<Self> {
        match id {
            "SEW_Accept_Button" => Some(Self::Accept),
            "SEW_Clear_Button" => Some(Self::Clear),
            _ => id
                .strip_prefix("SEW_TC")?
                .strip_suffix("Button")?
                .parse::<u8>()
                .ok()
                .filter(|n| *n < 20)
                .map(Self::Color),
        }
    }
}
#[derive(Default, Debug, Clone, PartialEq, Eq)]
pub(super) struct Fields {
    pub(super) name: String,
    pub(super) color: u8,
    pub(super) lines: [String; 5],
}
impl Fields {
    fn clear(&mut self) {
        self.name.clear();
        for line in &mut self.lines {
            line.clear();
        }
    }
    fn text(&self, field: Field) -> &str {
        match field {
            Field::Name => &self.name,
            Field::Line(n) => &self.lines[n],
        }
    }
    fn text_mut(&mut self, field: Field) -> &mut String {
        match field {
            Field::Name => &mut self.name,
            Field::Line(n) => &mut self.lines[n],
        }
    }
}

struct Draft {
    slot: u8,
    profile: CharacterProfile,
    admission: u64,
    initial: Option<(u32, Fields)>,
    fields: Fields,
    focus: Option<Field>,
}
impl Draft {
    fn open(state: &State, slot: u8, admission: u64) -> Option<Self> {
        let initial = state.catalog.fields(slot);
        Some(Self {
            slot,
            profile: state.file.profile.clone()?,
            admission,
            fields: initial
                .as_ref()
                .map_or_else(Fields::default, |(_, fields)| fields.clone()),
            initial,
            focus: None,
        })
    }
    fn current(&self, state: &State, online: &OnlineState) -> bool {
        state.file.profile.as_ref() == Some(&self.profile)
            && online.world().session_id() == Some(self.admission)
            && online.in_world()
    }
    fn accept(self, state: &mut State, now: std::time::Instant) -> Result<(), String> {
        state.require_profile()?;
        if state.catalog.fields(self.slot) != self.initial {
            return Err("The social changed while it was being edited.".into());
        }
        if let Some(id) = state.catalog.edit(self.slot, self.fields)? {
            state.changed(id, now);
        }
        Ok(())
    }
}
#[derive(Resource, Default)]
struct Editor(Option<Draft>);

#[allow(clippy::needless_pass_by_value)]
fn open(
    (mouse, keys): (Res<ButtonInput<MouseButton>>, crate::keys::Keys),
    state: Res<State>,
    online: Res<OnlineState>,
    targets: Query<(
        Entity,
        &page::Control,
        &Interaction,
        Has<crate::tooltip::ScriptPressed>,
    )>,
    (mut shown, mut stack): (ResMut<Shown>, ResMut<Stack>),
    mut editor: ResMut<Editor>,
    mut held: Local<Option<(Entity, u8, u64)>>,
) {
    if editor
        .0
        .as_ref()
        .is_some_and(|draft| !shown.is_open(WINDOW) || !draft.current(&state, &online))
    {
        editor.0 = None;
    }
    if editor.0.is_none() && shown.is_open(WINDOW) {
        shown.close(WINDOW);
    }
    let Some(admission) = online.world().session_id().filter(|_| {
        keys.window_focused() && online.in_world() && shown.displayed(WindowId::ActionsWindow)
    }) else {
        *held = None;
        return;
    };
    if !mouse.just_pressed(MouseButton::Right) && !mouse.just_released(MouseButton::Right) {
        if !mouse.pressed(MouseButton::Right) {
            *held = None;
        }
        return;
    }
    let hovered = targets
        .iter()
        .filter_map(|(entity, control, interaction, scripted)| {
            let page::Control::Slot(cell) = control else {
                return None;
            };
            (*interaction != Interaction::None)
                .then_some((scripted, (entity, state.page * 12 + cell, admission)))
        })
        .max_by_key(|(scripted, _)| *scripted)
        .map(|(_, target)| target);
    if mouse.just_pressed(MouseButton::Right) {
        *held = hovered;
    }
    if mouse.just_released(MouseButton::Right)
        && let Some((_, slot, _)) = held.take().filter(|target| Some(*target) == hovered)
        && state.require_profile().is_ok()
        && let Some(draft) = Draft::open(&state, slot, admission)
    {
        editor.0 = Some(draft);
        shown.open(WINDOW);
        stack.raise(WINDOW);
    }
}

#[allow(clippy::needless_pass_by_value)]
fn buttons(
    clicks: Clicks<Control>,
    mut editor: ResMut<Editor>,
    mut state: ResMut<State>,
    mut shown: ResMut<Shown>,
    mut chat: ResMut<crate::chat::ChatState>,
    real: crate::real_clock::RealClock,
) {
    let Some(draft) = editor.0.as_mut() else {
        return;
    };
    match clicks.iter().next().copied() {
        Some(Control::Color(index)) => draft.fields.color = index,
        Some(Control::Clear) => draft.fields.clear(),
        Some(Control::Accept) => {
            let draft = editor.0.take().expect("the editor is open");
            if let Err(error) = draft.accept(&mut state, real.now()) {
                chat.refuse(error);
            }
            shown.close(WINDOW);
        }
        None => {}
    }
}

#[allow(clippy::needless_pass_by_value)]
fn focus(
    mouse: Res<ButtonInput<MouseButton>>,
    boxes: Query<(&Field, &Interaction)>,
    shown: Res<Shown>,
    mut editor: ResMut<Editor>,
    mut typing: ResMut<Typing>,
) {
    let active = if let Some(draft) = editor.0.as_mut() {
        if !shown.displayed(WINDOW) {
            draft.focus = None;
        } else if mouse.any_just_pressed([MouseButton::Left, MouseButton::Right]) {
            draft.focus = boxes
                .iter()
                .find_map(|(field, i)| (*i == Interaction::Pressed).then_some(*field));
        }
        draft.focus.is_some()
    } else {
        false
    };
    typing.set(Holder::Social, active);
    if active {
        typing.composing = false;
        typing.set(Holder::Quantity, false);
        typing.set(Holder::MapSearch, false);
    }
}

#[allow(clippy::needless_pass_by_value)]
fn keyboard(
    mut events: MessageReader<KeyboardInput>,
    mut editor: ResMut<Editor>,
    mut typing: ResMut<Typing>,
    keys: Res<ButtonInput<Key>>,
    clipboard: Option<ResMut<Clipboard>>,
    mut paste: Local<Option<ClipboardRead>>,
    mut destination: Local<Option<(u64, u8, Field)>>,
) {
    let Some((draft, field)) = editor
        .0
        .as_mut()
        .and_then(|draft| draft.focus.map(|field| (draft, field)))
    else {
        events.clear();
        *destination = None;
        *paste = None;
        return;
    };
    let target = Some((draft.admission, draft.slot, field));
    if *destination != target {
        *paste = None;
        *destination = target;
    }
    let keys_in: Vec<_> = events
        .read_with_id()
        .filter(|(_, id)| !typing.spell_search_captured(*id))
        .map(|(event, _)| event.clone())
        .collect();
    if let Some(finish) = search::edit_up_to(
        draft.fields.text_mut(field),
        field.limit(),
        &keys_in,
        &keys,
        clipboard.map(ResMut::into_inner),
        &mut paste,
    ) {
        draft.focus = None;
        typing.escape_consumed |= finish == search::Finish::Escape;
    }
}

#[allow(clippy::needless_pass_by_value)]
fn show(
    editor: Res<Editor>,
    palette: Query<(&Control, &Ink)>,
    mut words: Query<(&Words, &mut Text, &mut TextColor)>,
) {
    let Some(draft) = &editor.0 else {
        return;
    };
    let color = palette
        .iter()
        .find_map(|(control, ink)| {
            (*control == Control::Color(draft.fields.color)).then_some(ink.0)
        })
        .unwrap_or_else(|| Color::srgb_u8(96, 96, 96));
    for (Words(field), mut text, mut ink) in &mut words {
        let mut next = draft.fields.text(*field).to_owned();
        if draft.focus == Some(*field) {
            next.push('|');
        }
        if text.0 != next {
            text.0 = next;
        }
        if *field == Field::Name {
            ink.set_if_neq(TextColor(color));
        }
    }
}

pub(crate) fn install(app: &mut App) {
    app.init_resource::<Editor>()
        .add_systems(
            Update,
            focus
                .in_set(crate::Stage::Typing)
                .before(crate::chat::input),
        )
        .add_systems(
            Update,
            keyboard
                .in_set(crate::Stage::Typing)
                .after(crate::chat::input),
        )
        .add_systems(
            Update,
            (open, buttons)
                .chain()
                .in_set(crate::Stage::Route)
                .after(super::prepare),
        )
        .add_systems(Update, show.in_set(crate::Stage::Present));
}

/// How the social editor binds its skin's buttons: each keeps the skin's
/// ink for its words.
pub(crate) struct Skin;

impl crate::skinned::SkinWindow for Skin {
    fn text_box(
        &self,
        id: Option<&str>,
        owner: crate::windows::WindowId,
        boxed: &mut bevy::ecs::system::EntityCommands<'_>,
    ) {
        bind_field(owner, id, boxed);
    }
    fn text_words(
        &self,
        id: Option<&str>,
        owner: crate::windows::WindowId,
        words: &mut bevy::ecs::system::EntityCommands<'_>,
    ) {
        if let Some(field) = id.filter(|_| owner == WINDOW).and_then(Field::of) {
            words.insert(Words(field));
        }
    }

    fn button(&self, id: &str, _owner: crate::windows::WindowId) -> Option<crate::skinned::Bound> {
        let control = Control::of(id)?;
        Some(crate::skinned::Bound::new(control, move |drawn, site| {
            drawn.insert((
                Button,
                control,
                crate::skinned::SkinButton(site.button.look.clone()),
                Ink(site
                    .button
                    .text_color
                    .map_or(crate::theme::INK_BRIGHT, crate::skinned::rgb)),
            ));
        }))
    }
}

#[cfg(test)]
mod tests;
