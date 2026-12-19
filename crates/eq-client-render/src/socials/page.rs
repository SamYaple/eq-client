//! The Actions window's ten pages of twelve social buttons.
use super::{Request, State};
use crate::{
    clicks::Clicks,
    hud::hotbar::{Action, Pickable, Source},
    online::OnlineState,
};
use bevy::prelude::*;
use eq_client_assets::sidl::{Element, Screen};

#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Control {
    Slot(u8),
    Turn(bool),
}

impl Control {
    pub(crate) fn of(id: &str) -> Option<Self> {
        match id {
            "ASP_SocialPageLeftButton" => Some(Self::Turn(false)),
            "ASP_SocialPageRightButton" => Some(Self::Turn(true)),
            _ => id
                .strip_prefix("ASP_SocialButton")?
                .parse::<u8>()
                .ok()?
                .checked_sub(1)
                .filter(|slot| *slot < 12)
                .map(Self::Slot),
        }
    }
}

#[derive(Component)]
pub(crate) struct Caption(pub(crate) u8);
#[derive(Component, Clone, Debug)]
pub(crate) struct Number;

impl State {
    fn cell(&self, slot: u8) -> Option<(u32, &str, u8)> {
        self.catalog.at(self.page * 12 + slot)
    }
    fn turn(&mut self, forward: bool) {
        self.page = (self.page + if forward { 1 } else { 9 }) % 10;
    }
}

pub(crate) fn turn(clicks: Clicks<Control>, mut state: ResMut<State>) {
    if let Some(Control::Turn(forward)) = clicks.iter().find(|c| matches!(c, Control::Turn(_))) {
        state.turn(*forward);
    }
}

pub(crate) fn pickables(
    mut commands: Commands,
    state: Res<State>,
    controls: Query<(Entity, &Control, Option<&Pickable>)>,
) {
    for (entity, control, pickable) in &controls {
        let Control::Slot(slot) = control else {
            continue;
        };
        let source = state
            .cell(*slot)
            .map(|(id, ..)| Source::Fixed(Action::Social(id)));
        if source != pickable.map(|p| p.0) {
            let mut entity = commands.entity(entity);
            if let Some(source) = source {
                entity.insert(Pickable(source));
            } else {
                entity.remove::<Pickable>();
            }
        }
    }
}

pub(crate) fn press(
    clicks: Clicks<Control>,
    state: Res<State>,
    online: Res<OnlineState>,
    mut chat: ResMut<crate::chat::ChatState>,
    script: Option<Res<crate::script::Script>>,
    authored: Option<Res<crate::script::AuthoredInput>>,
) {
    let Some(id) = clicks.iter().find_map(|control| match control {
        Control::Slot(slot) => state.cell(*slot).map(|(id, ..)| id),
        Control::Turn(_) => None,
    }) else {
        return;
    };
    let owner = if authored
        .as_ref()
        .is_some_and(|authored| authored.left_button)
    {
        let Some(script) = script.as_deref() else {
            return;
        };
        let owner = script.social_click_owner();
        if script.social_dispatch(&owner, &online).is_none() {
            return;
        }
        Some(owner)
    } else {
        None
    };
    if let Err(error) = chat.queue_social(Request::PlayId(id), owner) {
        chat.refuse(error);
    }
}

type Palette = [Option<[u8; 3]>; 20];
fn palette(screen: Option<&Screen>) -> Palette {
    let mut palette = Palette::default();
    if let Some(screen) = screen {
        for (_, piece) in &screen.pieces {
            let Element::Button(button) = piece else {
                continue;
            };
            if let Some(index) = button
                .id
                .as_deref()
                .and_then(|id| id.strip_prefix("SEW_TC"))
                .and_then(|id| id.strip_suffix("Button"))
                .and_then(|n| n.parse::<usize>().ok())
                && let Some(color) = palette.get_mut(index)
            {
                *color = button.text_color;
            }
        }
    }
    palette
}

type Captions<'w, 's> = Query<
    'w,
    's,
    (
        &'static Caption,
        &'static mut Text,
        &'static mut TextColor,
        Has<crate::skinned::actions_main::Caption>,
    ),
>;

pub(crate) fn present(
    state: Res<State>,
    (settings, skin): (Res<crate::ViewerSettings>, Res<crate::skin::UiSkin>),
    mut screens: ResMut<crate::skinned::Screens>,
    mut cached: Local<Option<(String, Palette)>>,
    mut captions: Captions,
    mut numbers: Query<&mut Text, (With<Number>, Without<Caption>)>,
) {
    if captions.is_empty() && numbers.is_empty() {
        return;
    }
    if cached.as_ref().is_none_or(|(name, _)| name != &skin.0) {
        let edit = settings.0.eq_directory.as_deref().and_then(|dir| {
            screens.screen(dir, &skin.0, ("EQUI_SocialEditWnd.xml", "SocialEditWnd"))
        });
        *cached = Some((skin.0.clone(), palette(edit)));
    }
    let colors = &cached.as_ref().expect("palette was loaded").1;
    for (caption, mut text, mut ink, actions) in &mut captions {
        let (_, name, index) = state.cell(caption.0).unwrap_or((0, "", 0));
        if text.0 != name {
            name.clone_into(&mut text.0);
        }
        let rgb = colors
            .get(usize::from(index))
            .copied()
            .flatten()
            .unwrap_or([96; 3]);
        let color = if actions {
            crate::skinned::actions_main::Caption::social_ink(rgb)
        } else {
            crate::skinned::rgb(rgb)
        };
        ink.set_if_neq(TextColor(color));
    }
    for mut number in &mut numbers {
        let value = (state.page + 1).to_string();
        if number.0 != value {
            number.0 = value;
        }
    }
}

#[cfg(test)]
mod tests;
