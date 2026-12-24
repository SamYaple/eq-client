//! The skin's quantity window: how many of a pile or of a kind of coins to
//! pick up, by its slider, its number box and its Accept button.
use super::{InventoryState, SplitAction};
use crate::controls_base::{Button, Interaction};
use crate::keys::{Holder, Typing};
use crate::skinned::{self, SkinSlider, Skinned};
use crate::theme::{self, Size};
use crate::windows::{Shown, WindowId};
use bevy::input::keyboard::KeyboardInput;
use bevy::prelude::*;

/// The window's slider, and the box that shows its number.
const QUANTITY_SLIDER: &str = "QTYW_Slider";
const AMOUNT_BOX: &str = "QTYW_SliderInput";

/// The window's slider, which sets how many to pick up.
#[derive(Component, Clone, Copy)]
pub(crate) struct AmountSlider;

/// Sets how many to pick up from a press on the slider, and puts its thumb
/// where the number is.
pub(crate) fn slide(
    mut state: ResMut<InventoryState>,
    mut sliders: Query<&mut SkinSlider, With<AmountSlider>>,
) {
    for mut slider in &mut sliders {
        if let Some(along) = slider.pressed() {
            state.slide_amount(along);
        }
        SkinSlider::stand(&mut slider, state.amount_along().unwrap_or(0.0));
    }
}

/// Opens the skin's quantity window while the player chooses how many of a
/// stack or of a kind of coins to pick up from the skinned inventory, and
/// closes it once they have; closing it, as its close box does, takes
/// nothing. The client's own inventory keeps its own picker.
pub(crate) fn window(
    mut shown: ResMut<Shown>,
    mut state: ResMut<InventoryState>,
    skinned: Res<Skinned>,
    mut opened: Local<bool>,
) {
    let open = shown.is_open(WindowId::Quantity);
    if *opened && !open {
        state.cancel_split();
    }
    let wanted =
        state.splitting() && (state.picking_merchant() || skinned.has(WindowId::Inventory));
    if wanted && !open {
        shown.open(WindowId::Quantity);
    } else if !wanted && open {
        shown.close(WindowId::Quantity);
    }
    *opened = wanted;
}

/// The quantity window's number box, which a click gives the keyboard.
#[derive(Component)]
pub(crate) struct AmountBox;

/// The quantity window's number, in its box.
#[derive(Component)]
pub(crate) struct Amount;

/// The digit a key types, from the row above the letters or the keypad.
const fn digit(key: KeyCode) -> Option<u32> {
    Some(match key {
        KeyCode::Digit0 | KeyCode::Numpad0 => 0,
        KeyCode::Digit1 | KeyCode::Numpad1 => 1,
        KeyCode::Digit2 | KeyCode::Numpad2 => 2,
        KeyCode::Digit3 | KeyCode::Numpad3 => 3,
        KeyCode::Digit4 | KeyCode::Numpad4 => 4,
        KeyCode::Digit5 | KeyCode::Numpad5 => 5,
        KeyCode::Digit6 | KeyCode::Numpad6 => 6,
        KeyCode::Digit7 | KeyCode::Numpad7 => 7,
        KeyCode::Digit8 | KeyCode::Numpad8 => 8,
        KeyCode::Digit9 | KeyCode::Numpad9 => 9,
        _ => return None,
    })
}

/// The quantity window's number box. It has the keyboard as soon as the
/// window opens, as Titanium's open (0x54d976) gives `QTYW_SliderInput`
/// the focus (0x54daf3), with the number selected so that the first digit
/// replaces it and Backspace empties it (Adam 12-09: Titanium leaves the
/// caret at the end, 0x5b9f90). A click on the box puts the caret at the
/// end. A digit then adds to the number (past the most, the most) and
/// Backspace takes the last one away; other keys type nothing. Enter
/// accepts the number, as Accept does (0x54d8ab). Escape closes the window
/// and takes nothing, as Titanium's Close Top Window does; the same press
/// there also clears the target, which this client's Escape leaves alone.
/// Presses count in the order they came, a script's too: several can fall
/// into one frame.
pub(crate) fn type_amount(
    input: Res<ButtonInput<KeyCode>>,
    mut keyboard: MessageReader<KeyboardInput>,
    (mut online, outbox): (
        ResMut<crate::online::OnlineState>,
        ResMut<crate::outbox::Outbox>,
    ),
    mut typing: ResMut<Typing>,
    mut state: ResMut<InventoryState>,
    boxes: Query<&Interaction, (With<AmountBox>, Changed<Interaction>)>,
    mut was_open: Local<bool>,
) {
    // A press that another field took back is no longer just pressed.
    let presses: Vec<_> = keyboard
        .read()
        .filter(|event| {
            event.state.is_pressed() && !event.repeat && input.just_pressed(event.key_code)
        })
        .map(|event| event.key_code)
        .collect();
    if typing.has(Holder::Script) {
        typing.set(Holder::Quantity, false);
        return;
    }
    if state.picked().is_none() {
        *was_open = false;
        if typing.has(Holder::Quantity) {
            typing.set(Holder::Quantity, false);
        }
        return;
    }
    if !std::mem::replace(&mut *was_open, true) {
        typing.set(Holder::Quantity, true);
        typing.composing = false;
        typing.amount_selected = true;
    } else if boxes
        .iter()
        .any(|interaction| *interaction == Interaction::Pressed)
    {
        typing.set(Holder::Quantity, true);
        typing.composing = false;
        typing.amount_selected = false;
    }
    if !typing.has(Holder::Quantity) {
        return;
    }
    for key in presses {
        if let Some(digit) = digit(key) {
            if std::mem::take(&mut typing.amount_selected) {
                state.clear_amount();
            }
            state.type_digit(digit);
        }
        match key {
            KeyCode::Backspace if std::mem::take(&mut typing.amount_selected) => {
                state.clear_amount();
            }
            KeyCode::Backspace => state.erase_digit(),
            KeyCode::Enter | KeyCode::NumpadEnter => {
                typing.set(Holder::Quantity, false);
                state.split_action(SplitAction::Confirm, &mut online, &outbox);
            }
            KeyCode::Escape => {
                typing.set(Holder::Quantity, false);
                typing.take_escape();
                state.cancel_split();
            }
            _ => (),
        }
    }
    if state.picked().is_none() {
        *was_open = false;
    }
    if !typing.has(Holder::Quantity) {
        typing.amount_selected = false;
    }
}

/// Writes the quantity window's number in its box, with the caret after it
/// while the box has the keyboard; a number typed away leaves the box empty.
pub(crate) fn show_amount(
    mut commands: Commands,
    state: Res<InventoryState>,
    typing: Res<Typing>,
    mut numbers: Query<(Entity, &mut Text, Has<bevy::text::TextBackgroundColor>), With<Amount>>,
) {
    let Some((amount, _)) = state.picked() else {
        return;
    };
    let mut words = if amount == 0 {
        String::new()
    } else {
        amount.to_string()
    };
    let selected = typing.has(Holder::Quantity) && typing.amount_selected;
    if typing.has(Holder::Quantity) && !selected {
        words.push('|');
    }
    for (entity, mut text, highlighted) in &mut numbers {
        if text.0 != words {
            text.0.clone_from(&words);
        }
        if selected && !highlighted {
            commands
                .entity(entity)
                .insert(bevy::text::TextBackgroundColor(SELECTED_AMOUNT));
        } else if !selected && highlighted {
            commands
                .entity(entity)
                .remove::<bevy::text::TextBackgroundColor>();
        }
    }
}

/// The highlight behind the quantity window's selected number.
const SELECTED_AMOUNT: Color = Color::srgba(0.2, 0.4, 0.85, 0.93);

/// How the quantity window binds its Accept button.
pub(crate) struct Skin;

impl skinned::SkinWindow for Skin {
    fn text_box(&self, id: Option<&str>, _owner: WindowId, boxed: &mut EntityCommands<'_>) {
        if id == Some(AMOUNT_BOX) {
            boxed.insert((Button, AmountBox));
        }
    }
    /// The number stays on one line, in the middle of the box's height.
    fn text_line(
        &self,
        id: Option<&str>,
        _owner: WindowId,
        frame: &mut ChildSpawnerCommands<'_>,
        client: eq_client_assets::ui::Area,
        ink: Color,
    ) -> bool {
        if id != Some(AMOUNT_BOX) {
            return false;
        }
        let node = Node {
            align_items: AlignItems::Center,
            ..skinned::at(
                client.x + 3.0,
                client.y,
                (client.width - 6.0).max(0.0),
                client.height,
            )
        };
        let words = (Amount, theme::text("", Size::Body, ink));
        skinned::aligned(frame, node, eq_client_assets::sidl::Align::Left, words);
        true
    }

    fn slider(&self, id: &str, _owner: WindowId) -> Option<skinned::Sets> {
        (id == QUANTITY_SLIDER).then(|| skinned::Sets::carries(AmountSlider))
    }

    fn button(&self, id: &str, _owner: WindowId) -> Option<skinned::Bound> {
        (id == "QTYW_Accept_Button").then(|| skinned::Bound::carries(SplitAction::Confirm))
    }
}
