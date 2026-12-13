//! The skin's sliders, drop-downs and lists, drawn with its own pieces and
//! tied to what the client keeps: the Options window's Far Clip Plane, Max
//! FPS, Mouselook Sensitivity and Sound Volume sliders, its key list with the filter above
//! it, and the quantity window's slider and number box. A control the client
//! keeps nothing for is drawn greyed out, as its buttons are.
use super::{Area, WindowId, at, border, picture, to_f32};
use crate::inventory::{InventoryState, SplitAction};
use crate::keys::{Chord, KeyGroup, KeyMap, Typing};
use crate::options::OptionsState;
use crate::theme::{self, Size};
use bevy::{prelude::*, ui::RelativeCursorPosition};
use eq_client_assets::sidl::{Combobox, Listbox, Slider};
use eq_client_core::options::{DisplayChoice, Level, UiFont};

/// The quality-of-life page's interface scale slider and the label that shows its
/// value, cut from the skin's own.
pub(super) const UI_SCALE_SLIDER: &str = "EQC_QoL_UiScaleSlider";
pub(super) const UI_SCALE_VALUE: &str = "EQC_QoL_UiScaleValueLabel";
pub(super) const RUN_SPEED_SLIDER: &str = "EQC_QoL_RunSpeedSlider";
pub(super) const RUN_SPEED_VALUE: &str = "EQC_QoL_RunSpeedValueLabel";

/// The Options window's sliders this client keeps settings for, with the
/// labels that show their values, by screen ID.
const LEVEL_SLIDERS: [(&str, &str, Level); 17] = [
    (
        "ODP_FadeDelaySlider",
        "ODP_FadeDelayValueLabel",
        Level::FadeDelay,
    ),
    (
        "ODP_FadeDurationSlider",
        "ODP_FadeDurationValueLabel",
        Level::FadeDuration,
    ),
    (
        "ODP_WindowAlphaSlider",
        "ODP_WindowAlphaValueLabel",
        Level::WindowAlpha,
    ),
    (
        "ODP_FadeToAlphaSlider",
        "ODP_FadeToAlphaValueLabel",
        Level::FadeToAlpha,
    ),
    (
        "ODP_ClipPlaneSlider",
        "ODP_ClipPlaneValueLabel",
        Level::ClipPlane,
    ),
    (
        "ODP_MaxFPSSlider",
        "ODP_MaxFPSSliderValueLabel",
        Level::MaxFps,
    ),
    (
        "OMP_MouseSensitivitySlider",
        "OMP_MouseSensitivityValueLabel",
        Level::MouseSensitivity,
    ),
    (
        "ODP_SpellParticlesOpacitySlider",
        "ODP_SpellParticlesOpacityValueLabel",
        Level::SpellParticleOpacity,
    ),
    (
        "ODP_EnvironmentParticlesOpacitySlider",
        "ODP_EnvironmentParticlesOpacityValueLabel",
        Level::EnvironmentParticleOpacity,
    ),
    (
        "ODP_ActorParticlesOpacitySlider",
        "ODP_ActorParticlesOpacityValueLabel",
        Level::ActorParticleOpacity,
    ),
    ("ODP_GammaSlider", "ODP_GammaValueLabel", Level::Gamma),
    (
        "ODP_LODBiasSlider",
        "ODP_LODBiasSliderValueLabel",
        Level::LodBias,
    ),
    (UI_SCALE_SLIDER, UI_SCALE_VALUE, Level::UiScale),
    (RUN_SPEED_SLIDER, RUN_SPEED_VALUE, Level::RunSpeed),
    (
        "OGP_SoundVolumeSlider",
        "OGP_SoundVolumeValueLabel",
        Level::SoundVolume,
    ),
    (
        "OGP_SoundRealismSlider",
        "OGP_SoundRealismValueLabel",
        Level::SoundRealism,
    ),
    (
        "OGP_MusicVolumeSlider",
        "OGP_MusicVolumeValueLabel",
        Level::MusicVolume,
    ),
];

/// The Keyboard page's list of key assignments, and the drop-down that
/// filters it.
const KEY_LIST: &str = "OKP_KeyboardAssignmentList";
const KEY_FILTER: &str = "OKP_KeyboardFilterCombobox";

/// The quantity window's slider, and the box that shows its number.
const QUANTITY_SLIDER: &str = "QTYW_Slider";
pub(super) const AMOUNT_BOX: &str = "QTYW_SliderInput";

/// How tall a list's heading and each of its rows are.
const ROW_HEIGHT: f32 = 15.0;

/// What a skin's slider sets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Sets {
    /// One of the Options window's settings.
    Level(Level),
    /// How many the quantity window picks up.
    Quantity,
    /// One channel of the colour picker's colour: 0 red, 1 green, 2 blue.
    Channel(usize),
    /// The Music Player's playlist volume.
    SongVolume,
}

/// What a slider sets, if the client keeps something for it.
pub(super) fn slider_sets(id: Option<&str>, owner: WindowId) -> Option<Sets> {
    let id = id?;
    match owner {
        WindowId::Options => LEVEL_SLIDERS
            .iter()
            .find(|(slider, _, _)| *slider == id)
            .map(|(_, _, level)| Sets::Level(*level)),
        WindowId::AdvancedDisplay => match id {
            "ADOW_ActorClipPlaneSlider" => Some(Sets::Level(Level::ActorClipPlane)),
            "ADOW_ShadowClipPlaneSlider" => Some(Sets::Level(Level::ShadowClipPlane)),
            _ => None,
        },
        WindowId::Quantity => (id == QUANTITY_SLIDER).then_some(Sets::Quantity),
        WindowId::ColorPicker => crate::map::picker_slider(owner, id).map(Sets::Channel),
        WindowId::MusicPlayer => (id == "Volume").then_some(Sets::SongVolume),
        _ => None,
    }
}

/// What a slider's value label shows: the setting, if the client keeps one
/// for the slider, or nothing.
pub(super) enum ValueLabel {
    Shows(Level),
    /// The mode of one kind of server filter, on the Filters page.
    Filter(eq_client_core::filters::FilterCategory),
    /// The Filters page's note on when a change reaches the server.
    FilterNote,
    Blank,
}

/// What a label shows, if it is one of the Options window's sliders' value
/// labels; a slider the client keeps nothing for shows no value, rather
/// than the skin's sample.
pub(super) fn value_label(name: &str, owner: WindowId) -> Option<ValueLabel> {
    if owner == WindowId::Options && name == super::filters::NOTE_ID {
        return Some(ValueLabel::FilterNote);
    }
    if owner != WindowId::Options || !name.ends_with("ValueLabel") {
        return None;
    }
    if let Some(category) = super::filters::filter_value(name) {
        return Some(ValueLabel::Filter(category));
    }
    Some(
        LEVEL_SLIDERS
            .iter()
            .find(|(_, label, _)| *label == name)
            .map(|(_, _, level)| *level)
            .map_or(ValueLabel::Blank, ValueLabel::Shows),
    )
}

/// A slider the client keeps something for: pressing or dragging along it
/// sets it.
#[derive(Component, Clone, Copy, Debug)]
pub(crate) struct SkinSlider {
    pub(crate) sets: Sets,
    /// The slider's width.
    width: f32,
    /// The thumb's width.
    thumb: f32,
    /// What a press chooses for a setting that rescales the layout
    /// ([`Level::rescales_layout`]), shown by the thumb and value label and
    /// set only once the press ends. A slider taken away mid-drag, with its
    /// window closed, takes its choice with it, and the setting stays.
    held: Option<u16>,
}

impl SkinSlider {
    /// A semantic channel target for scripts using the original option keys.
    pub(crate) const fn channel(level: Level) -> Self {
        Self {
            sets: Sets::Level(level),
            width: 1.0,
            thumb: 0.0,
            held: None,
        }
    }

    #[cfg(test)]
    pub(crate) const fn test_level(level: Level) -> Self {
        Self {
            sets: Sets::Level(level),
            width: 150.0,
            thumb: 15.0,
            held: None,
        }
    }

    /// The setting's place along the slider for the pointer at this point
    /// across it, from -0.5 at its left edge to 0.5 at its right: the
    /// thumb's middle follows the pointer.
    fn fraction(&self, across: f32) -> f32 {
        let travel = (self.width - self.thumb).max(1.0);
        ((across + 0.5) * self.width - self.thumb / 2.0) / travel
    }

    /// Where across the slider the pointer puts the setting at this place
    /// along it, for a script's press.
    pub(crate) fn across(&self, fraction: f32) -> f32 {
        let travel = (self.width - self.thumb).max(1.0);
        (fraction * travel + self.thumb / 2.0) / self.width.max(1.0) - 0.5
    }
}

/// A slider's thumb, which sits where its setting does along the track.
#[derive(Component, Clone, Copy, Debug)]
pub(crate) struct SliderThumb {
    sets: Sets,
    /// How far the thumb travels from the track's left.
    travel: f32,
}

/// A label that shows a slider's setting.
#[derive(Component, Clone, Copy, Debug)]
pub(crate) struct LevelValue(pub(crate) Level);

/// A slider: its track between its end caps, and its thumb where its
/// setting is.
pub(super) fn slider(
    window: &mut ChildSpawnerCommands,
    art: &mut crate::sheets::Art,
    slider: &Slider,
    inside: &Area,
    owner: WindowId,
) {
    let area = slider.area;
    let look = &slider.look;
    let sets = slider_sets(slider.id.as_deref(), owner);
    let size = |piece: Option<&eq_client_assets::sidl::Piece>| {
        piece.map_or((0.0, 0.0), |piece| {
            (to_f32(piece.width), to_f32(piece.height))
        })
    };
    let thumb_piece = if sets.is_some() {
        look.thumb.normal.as_ref()
    } else {
        look.thumb.disabled.as_ref().or(look.thumb.normal.as_ref())
    };
    let (thumb_width, thumb_height) = size(thumb_piece);
    let travel = (area.width - thumb_width).max(0.0);
    let mut node = window.spawn(at(
        inside.x + area.x,
        inside.y + area.y,
        area.width,
        area.height,
    ));
    if let Some(sets) = sets {
        node.insert((
            Button,
            SkinSlider {
                sets,
                width: area.width,
                thumb: thumb_width,
                held: None,
            },
            RelativeCursorPosition::default(),
        ));
        if let Sets::Level(level) = sets
            && let Some(capability) = level.needs()
        {
            node.insert(crate::outbox::Needs::Capability(capability));
        }
        if sets == Sets::Level(Level::RunSpeed) {
            node.insert(crate::tooltip::Tooltip(
                "Scale forward running from 1.00x to 1.40x. Use 1.00x for ordinary speed."
                    .to_owned(),
            ));
        }
        if sets == Sets::Level(Level::UiScale) {
            node.insert(crate::tooltip::Tooltip(
                "Draw this client's windows from 50 % to 200 % of the desktop's size. \
                 The new size takes effect when you let go. Right-click for 100 %, \
                 or type /uiscale 100."
                    .to_owned(),
            ));
        }
    } else {
        node.insert(super::missing());
    }
    node.with_children(|track| {
        let (left, left_height) = size(look.cap_left.as_ref());
        let (right, right_height) = size(look.cap_right.as_ref());
        let (_, height) = size(look.background.as_ref());
        let middle = |height: f32| (area.height - height) / 2.0;
        if let Some(piece) = &look.cap_left {
            picture(
                track,
                art,
                piece,
                at(0.0, middle(left_height), left, left_height),
            );
        }
        if let Some(piece) = &look.background {
            let width = (area.width - left - right).max(0.0);
            picture(track, art, piece, at(left, middle(height), width, height));
        }
        if let Some(piece) = &look.cap_right {
            picture(
                track,
                art,
                piece,
                at(
                    area.width - right,
                    middle(right_height),
                    right,
                    right_height,
                ),
            );
        }
        if let Some(image) = thumb_piece.and_then(|piece| art.cut(piece)) {
            let mut thumb = track.spawn((
                image,
                at(0.0, middle(thumb_height), thumb_width, thumb_height),
            ));
            if let Some(sets) = sets {
                thumb.insert(SliderThumb { sets, travel });
            }
        }
    });
}

type SliderInputs<'w, 's> = Query<
    'w,
    's,
    (
        &'static Interaction,
        &'static mut SkinSlider,
        &'static RelativeCursorPosition,
        Has<super::color_picker::ScriptChannel>,
        Has<crate::tooltip::ScriptPressed>,
    ),
>;

/// Sets a slider's setting from where the pointer presses or drags it.
///
/// A setting that rescales the layout ([`Level::rescales_layout`]) is held
/// on the slider while the press lasts and set once as it ends, by the
/// mouse's release or a script's one-frame press. Set each frame, the new
/// scale would move the window and the slider under a pointer that holds
/// still, the pointer would then read near one end, and the scale would
/// swing between its ends frame after frame. A right-click on such a
/// slider returns the setting to its default.
#[allow(clippy::needless_pass_by_value)] // Bevy system parameters are value wrappers.
pub(crate) fn slide(
    mut sliders: SliderInputs,
    online: Res<crate::online::OnlineState>,
    mouse: Option<Res<ButtonInput<MouseButton>>>,
    mut state: ResMut<OptionsState>,
    mut inventory: ResMut<InventoryState>,
    (mut colors, mut playlist): (
        Option<ResMut<crate::map::Picker>>,
        Option<ResMut<crate::music_player::Playlist>>,
    ),
) {
    let down = |button| mouse.as_ref().is_some_and(|mouse| mouse.pressed(button));
    let left = down(MouseButton::Left);
    // A right-click, the player's or a script's (which also marks the
    // control pressed), and not part of a left drag.
    let right_click = !left
        && mouse
            .as_ref()
            .is_some_and(|mouse| mouse.just_pressed(MouseButton::Right));
    let right_held = !left && down(MouseButton::Right);
    for (interaction, mut slider, cursor, picker, scripted) in &mut sliders {
        if picker && !scripted {
            continue;
        }

        let pressed = (*interaction == Interaction::Pressed)
            .then_some(cursor.normalized)
            .flatten()
            .map(|at| slider.fraction(at.x));
        let level = match slider.sets {
            Sets::Level(level)
                if level.needs().is_none_or(|capability| {
                    crate::outbox::offered(online.world(), capability)
                }) =>
            {
                level
            }
            Sets::Level(_) => continue,
            Sets::Quantity => {
                if let Some(along) = pressed {
                    inventory.slide_amount(along);
                }
                continue;
            }
            Sets::Channel(channel) => {
                if let (Some(along), Some(colors)) = (pressed, colors.as_mut()) {
                    colors.slide(channel, along);
                }
                continue;
            }
            Sets::SongVolume => {
                if let (Some(along), Some(playlist)) = (pressed, playlist.as_mut()) {
                    playlist.set_volume(along);
                }
                continue;
            }
        };
        let value = if level.rescales_layout() {
            if right_click && *interaction != Interaction::None {
                if slider.held.is_some() {
                    slider.held = None;
                }
                Some(eq_client_core::options::Options::default().level(level))
            } else if *interaction == Interaction::Pressed && !right_held {
                if let Some(along) = pressed {
                    let value = level.at(along);
                    if slider.held != Some(value) {
                        slider.held = Some(value);
                    }
                }
                continue;
            } else if slider.held.is_some() && left {
                // The left button still holds the press the slider took.
                continue;
            } else if slider.held.is_some() {
                slider.held.take()
            } else {
                None
            }
        } else {
            pressed.map(|along| level.at(along))
        };
        if let Some(value) = value
            && state.options.level(level) != value
        {
            state.options.set_level(level, value);
        }
    }
}

/// Puts each slider's thumb where its setting is, and each value label's
/// words to it.
#[allow(clippy::needless_pass_by_value)] // Bevy system parameters are value wrappers.
pub(crate) fn show_sliders(
    state: Res<OptionsState>,
    inventory: Res<InventoryState>,
    (picker, playlist): (
        Option<Res<crate::map::Picker>>,
        Option<Res<crate::music_player::Playlist>>,
    ),
    sliders: Query<&SkinSlider>,
    mut thumbs: Query<(&SliderThumb, &mut Node)>,
    mut labels: Query<(&LevelValue, &mut Text)>,
) {
    // What a press holds shows in place of the setting, which waits for
    // the press to end.
    let shown = |level: Level| {
        sliders
            .iter()
            .find_map(|slider| slider.held.filter(|_| slider.sets == Sets::Level(level)))
            .unwrap_or_else(|| state.options.level(level))
    };
    for (thumb, mut node) in &mut thumbs {
        let along = match thumb.sets {
            Sets::Level(level) => level.fraction(shown(level)),
            Sets::Quantity => inventory.amount_along().unwrap_or(0.0),
            Sets::Channel(channel) => picker.as_ref().map_or(0.0, |picker| picker.along(channel)),
            Sets::SongVolume => playlist.as_ref().map_or(1.0, |list| list.volume()),
        };
        let left = px(along * thumb.travel);
        if node.left != left {
            node.left = left;
        }
    }
    for (LevelValue(level), mut text) in &mut labels {
        let words = level.words(shown(*level));
        if text.0 != words {
            text.0 = words;
        }
    }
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
/// It reads keys as they are pressed, so a script's keys type too.
#[allow(clippy::needless_pass_by_value)] // Bevy system parameters are value wrappers.
pub(crate) fn type_amount(
    input: Res<ButtonInput<KeyCode>>,
    (mut online, outbox): (
        ResMut<crate::online::OnlineState>,
        ResMut<crate::outbox::Outbox>,
    ),
    mut typing: ResMut<Typing>,
    mut state: ResMut<InventoryState>,
    boxes: Query<&Interaction, (With<AmountBox>, Changed<Interaction>)>,
    mut was_open: Local<bool>,
) {
    if typing.editing_script {
        typing.counting = false;
        return;
    }
    if state.picked().is_none() {
        *was_open = false;
        if typing.counting {
            typing.counting = false;
        }
        return;
    }
    if !std::mem::replace(&mut *was_open, true) {
        typing.counting = true;
        typing.composing = false;
        typing.amount_selected = true;
    } else if boxes
        .iter()
        .any(|interaction| *interaction == Interaction::Pressed)
    {
        typing.counting = true;
        typing.composing = false;
        typing.amount_selected = false;
    }
    if !typing.counting {
        return;
    }
    for key in input.get_just_pressed() {
        if let Some(digit) = digit(*key) {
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
                typing.counting = false;
                state.split_action(SplitAction::Confirm, &mut online, &outbox);
            }
            KeyCode::Escape => {
                typing.counting = false;
                typing.escape_consumed = true;
                state.cancel_split();
            }
            _ => (),
        }
    }
    if state.picked().is_none() {
        *was_open = false;
    }
    if !typing.counting {
        typing.amount_selected = false;
    }
}

/// Writes the quantity window's number in its box, with the caret after it
/// while the box has the keyboard; a number typed away leaves the box empty.
#[allow(clippy::needless_pass_by_value)] // Bevy system parameters are value wrappers.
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
    let selected = typing.counting && typing.amount_selected;
    if typing.counting && !selected {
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
const SELECTED_AMOUNT: Color = Color::srgba(0.2, 0.4, 0.85, 0.85);

/// What a drop-down the client keeps a choice for chooses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Choosing {
    /// A read-only Bazaar form criterion.
    Bazaar(crate::bazaar::Filter),
    /// Which keys the Keyboard page lists.
    KeyFilter,
    /// The explicit native raid leader loot-rule choice.
    RaidLoot,
    /// A sort or player-list choice in the Tracking window.
    Track(crate::tracking::skin::Select),
    /// Stock dropdown whose selected index is stored in the character options.
    OptionLevel(Level),
    ItemDropping,
    Display(DisplayChoice),
    Font,
    /// Which incoming player trade requests to take.
    PlayerTrade,
    FilterMode(Option<eq_client_core::filters::FilterCategory>),
    /// The bug report's category.
    BugType,
    /// The Music Player's song: its list is the playlist, in playing order.
    Song,
    /// The file window's folder: its list is the folders from the top down
    /// to the one shown.
    Folder,
}

/// The Keyboard page's filter: the choice its drop-down shows, by name.
#[derive(Resource, Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct KeyFilter(pub(crate) Option<String>);

/// A drop-down the client keeps a choice for: a click opens its list of
/// choices, and another closes it.
#[derive(Component, Debug)]
pub(crate) struct DropDown {
    choosing: Choosing,
    choices: Vec<String>,
    /// How tall the open list may grow.
    list_height: f32,
    filter_labels: Vec<String>,
    /// The open list.
    open: Option<Entity>,
    /// How the skin draws its box, which its open list is drawn in too.
    look: Option<eq_client_assets::sidl::WindowTemplate>,
}

/// The words a drop-down shows: what is chosen.
#[derive(Component, Clone, Copy, Debug)]
pub(crate) struct ChosenWords;

/// One of an open drop-down's choices.
#[derive(Component, Clone, Debug)]
pub(crate) struct DropDownChoice {
    drop_down: Entity,
    choosing: Choosing,
    choice: String,
    /// Its place in the list, from zero.
    pub(crate) index: usize,
}

impl DropDown {
    /// Retire an open Bazaar list when its admission/connection changes.
    pub(crate) fn clear_bazaar(&mut self, commands: &mut Commands) {
        if matches!(self.choosing, Choosing::Bazaar(_)) {
            if let Some(list) = self.open.take() {
                commands.entity(list).despawn();
            }
            self.choices.clear();
        }
    }

    /// What the drop-down chooses.
    pub(crate) const fn choosing(&self) -> Choosing {
        self.choosing
    }
}

/// The same dropdown behavior when no authored Bazaar screen is installed.
pub(crate) fn bazaar_combo(
    parent: &mut ChildSpawnerCommands,
    filter: crate::bazaar::Filter,
    node: Node,
) {
    parent
        .spawn((
            Button,
            super::SkinId {
                window: WindowId::BazaarSearch,
                id: filter.id().into(),
            },
            DropDown {
                choosing: Choosing::Bazaar(filter),
                choices: Vec::new(),
                list_height: 220.0,
                filter_labels: Vec::new(),
                open: None,
                look: None,
            },
            node,
            BackgroundColor(theme::INSET),
        ))
        .with_child((ChosenWords, theme::text("", Size::Small, theme::INK_BRIGHT)));
}

/// What the drop-downs whose lists change choose from: the bug report's
/// categories, the fonts, the playlist and the file window's folders.
type ChoiceLists<'w> = (
    ResMut<'w, crate::report_windows::ReportWindows>,
    Option<ResMut<'w, theme::FontChoice>>,
    Option<ResMut<'w, crate::music_player::Playlist>>,
    Option<ResMut<'w, crate::file_window::FileWindow>>,
);

/// What [`show_choices`] reads the fonts, song and folder from.
type ShownLists<'w> = (
    Option<Res<'w, theme::FontChoice>>,
    Option<Res<'w, crate::music_player::Playlist>>,
    Option<Res<'w, crate::file_window::FileWindow>>,
);

/// The choices of a drop-down whose list changes, as it opens.
fn refresh_choices(
    drop_down: &mut DropDown,
    playlist: Option<&crate::music_player::Playlist>,
    files: Option<&crate::file_window::FileWindow>,
) {
    match drop_down.choosing {
        Choosing::Song => {
            drop_down.choices = playlist
                .map(crate::music_player::Playlist::names)
                .unwrap_or_default();
        }
        Choosing::Folder => {
            drop_down.choices = files
                .map(crate::file_window::FileWindow::chain)
                .unwrap_or_default();
        }
        _ => {}
    }
}

type ChoiceInput<'w> = (
    ResMut<'w, KeyFilter>,
    Option<ResMut<'w, crate::chat::ChatState>>,
    Option<Res<'w, crate::hud::messages::Messages>>,
    Option<ResMut<'w, crate::bazaar::Form>>,
);

/// What a drop-down chooses, if the client keeps a choice for it.
fn choosing(id: Option<&str>, owner: WindowId) -> Option<Choosing> {
    if let Some(filter) = crate::bazaar::Filter::of(owner, id) {
        return Some(Choosing::Bazaar(filter));
    }
    match (owner, id) {
        (WindowId::RaidOptions, Some("RAIDOPTIONS_SetLootTypeCombo")) => Some(Choosing::RaidLoot),
        (WindowId::Tracking, Some("TRW_TrackPlayersCombobox")) => {
            Some(Choosing::Track(crate::tracking::skin::Select::Players))
        }
        (WindowId::Tracking, Some("TRW_TrackSortCombobox")) => {
            Some(Choosing::Track(crate::tracking::skin::Select::Sort))
        }
        (WindowId::Options, Some("OGP_ItemDroppingCombobox")) => Some(Choosing::ItemDropping),
        (WindowId::Options, Some("OGP_FontSelector")) => Some(Choosing::Font),
        (WindowId::Options, Some("ODP_SkyCombobox")) => Some(Choosing::Display(DisplayChoice::Sky)),
        (WindowId::Options, Some("ODP_LoadScreenCombobox")) => {
            Some(Choosing::Display(DisplayChoice::LoadingScreen))
        }
        (WindowId::AdvancedDisplay, Some("ADOW_SkyReflectionSizeCombobox")) => {
            Some(Choosing::Display(DisplayChoice::SkyReflectionSize))
        }
        (WindowId::AdvancedDisplay, Some("ADOW_SkyUpdateIntervalCombobox")) => {
            Some(Choosing::Display(DisplayChoice::SkyUpdateInterval))
        }
        (WindowId::Options, Some("OGP_PlayerTradeCombobox")) => Some(Choosing::PlayerTrade),
        (WindowId::MusicPlayer, Some("SongSelector" | "MPW_SongSelector")) => Some(Choosing::Song),
        (WindowId::FileSelection, Some("DirHistory")) => Some(Choosing::Folder),
        (WindowId::Options, Some("FilterComboBox" | "OFP_FilterComboBox")) => {
            Some(Choosing::FilterMode(None))
        }
        (WindowId::Options, Some("ODP_SpellParticlesDensityCombobox")) => {
            Some(Choosing::OptionLevel(Level::SpellParticleDensity))
        }
        (WindowId::Options, Some("ODP_EnvironmentParticlesDensityCombobox")) => {
            Some(Choosing::OptionLevel(Level::EnvironmentParticleDensity))
        }
        (WindowId::Options, Some("ODP_ActorParticlesDensityCombobox")) => {
            Some(Choosing::OptionLevel(Level::ActorParticleDensity))
        }
        (WindowId::Options, Some("ODP_SpellParticlesNearClipCombobox")) => {
            Some(Choosing::OptionLevel(Level::SpellParticleNearClip))
        }
        (WindowId::Options, Some("ODP_EnvironmentParticlesNearClipCombobox")) => {
            Some(Choosing::OptionLevel(Level::EnvironmentParticleNearClip))
        }
        (WindowId::Options, Some("ODP_ActorParticlesNearClipCombobox")) => {
            Some(Choosing::OptionLevel(Level::ActorParticleNearClip))
        }
        (WindowId::Options, Some("ODP_SpellParticlesFilterCombobox")) => {
            Some(Choosing::OptionLevel(Level::SpellParticleFilter))
        }
        (WindowId::Options, Some("ODP_ActorParticlesFilterCombobox")) => {
            Some(Choosing::OptionLevel(Level::ActorParticleFilter))
        }
        (WindowId::Options, Some(KEY_FILTER)) => Some(Choosing::KeyFilter),
        (WindowId::Options, Some(id)) => {
            super::filters::authored(id).map(|c| Choosing::FilterMode(Some(c)))
        }
        (WindowId::BugReport, Some("BugTypes")) => Some(Choosing::BugType),
        _ => None,
    }
}

fn raid_choices(authored: &[String]) -> Vec<String> {
    ["1", "2", "3"]
        .into_iter()
        .enumerate()
        .map(|(index, number)| {
            authored
                .get(index)
                .filter(|label| !label.trim().is_empty())
                .cloned()
                .unwrap_or_else(|| number.to_owned())
        })
        .collect()
}

fn raid_label(raid: &eq_client_core::world::Raid, choices: &[String]) -> Option<String> {
    let mode = raid
        .requested_loot_type
        .map(eq_client_core::raid::LootType::value)
        .or(raid.loot_type)?;
    let index = usize::try_from(mode.checked_sub(1)?).ok()?;
    choices.get(index).cloned()
}

fn stock_choices(choosing: Choosing, combobox: &Combobox) -> Vec<String> {
    match choosing {
        Choosing::KeyFilter | Choosing::OptionLevel(_) => combobox.choices.clone(),
        Choosing::RaidLoot => raid_choices(&combobox.choices),
        Choosing::FilterMode(_)
        | Choosing::Font
        | Choosing::Track(_)
        | Choosing::Bazaar(_)
        | Choosing::Song
        | Choosing::Folder => Vec::new(),
        Choosing::ItemDropping | Choosing::PlayerTrade if combobox.choices.len() == 3 => {
            combobox.choices.clone()
        }
        Choosing::ItemDropping => ["With confirmation", "Without confirmation", "Never"]
            .map(str::to_owned)
            .into(),
        Choosing::PlayerTrade => ["Everyone", "Party members only", "No one"]
            .map(str::to_owned)
            .into(),
        Choosing::BugType => crate::report_windows::category_names(),
        Choosing::Display(kind) => kind
            .labels()
            .iter()
            .map(|label| (*label).to_owned())
            .collect(),
    }
}

/// A drop-down: its frame, the choice in it and the button beside it.
pub(super) fn combobox(
    window: &mut ChildSpawnerCommands,
    art: &mut crate::sheets::Art,
    combobox: &Combobox,
    inside: &Area,
    owner: WindowId,
) {
    // The Tip of the Day window hides its history, which only the context
    // tips show (read eq-1dl follow-up 4).
    if owner == WindowId::Tips && combobox.id.as_deref() == Some("History") {
        return;
    }
    let area = combobox.anchors.map_or(combobox.area, |anchors| {
        anchors.within(inside.width, inside.height)
    });
    let choosing = choosing(combobox.id.as_deref(), owner);
    let mut node = window.spawn(at(
        inside.x + area.x,
        inside.y + area.y,
        area.width,
        area.height,
    ));
    if let Some(choosing) = choosing {
        if choosing == Choosing::RaidLoot {
            node.insert(crate::outbox::Needs::RaidLeader);
        }
        if let Some(id) = &combobox.id {
            node.insert(super::SkinId {
                window: owner,
                id: id.clone(),
            });
        }
        node.insert((
            Button,
            DropDown {
                choosing,
                // The program fills the bug categories itself; this client
                // lists them in its own words.
                choices: stock_choices(choosing, combobox),
                list_height: combobox.list_height,
                filter_labels: if matches!(choosing, Choosing::FilterMode(Some(_))) {
                    combobox.choices.clone()
                } else {
                    Vec::new()
                },
                open: None,
                look: combobox.template.clone(),
            },
        ));
    } else {
        node.insert((BackgroundColor(theme::INSET), super::missing()));
    }
    node.with_children(|frame| {
        let mut client = Area {
            x: 0.0,
            y: 0.0,
            width: area.width,
            height: area.height,
        };
        if let Some(template) = &combobox.template {
            client = border(frame, art, &template.border, (area.width, area.height));
        }
        let look = &combobox.button;
        let arrow = if choosing.is_some() {
            look.normal.as_ref()
        } else {
            look.disabled.as_ref().or(look.normal.as_ref())
        };
        let (arrow_width, arrow_height) = arrow.map_or((0.0, 0.0), |piece| {
            (to_f32(piece.width), to_f32(piece.height))
        });
        if let Some(piece) = arrow {
            picture(
                frame,
                art,
                piece,
                at(
                    client.x + client.width - arrow_width,
                    client.y + (client.height - arrow_height) / 2.0,
                    arrow_width,
                    arrow_height,
                ),
            );
        }
        // One the client keeps no choice for shows none, rather than a
        // choice it would not make.
        let mut text = frame.spawn((
            theme::text("", Size::Small, theme::INK_BRIGHT),
            TextLayout::new(Justify::Left, LineBreak::NoWrap),
            Node {
                position_type: PositionType::Absolute,
                left: px(client.x + 4.0),
                top: px(client.y + (client.height - 13.0) / 2.0),
                ..default()
            },
        ));
        if choosing.is_some() {
            text.insert(ChosenWords);
        }
    });
}

fn select_player_trade(options: Option<&mut OptionsState>, index: usize) {
    use eq_client_core::exchange::PlayerTrade;
    if let Some(options) = options
        && let Some(policy) = [
            PlayerTrade::Everyone,
            PlayerTrade::PartyOnly,
            PlayerTrade::NoOne,
        ]
        .get(index)
    {
        options.options.player_trade = *policy;
    }
}

/// Opens and closes drop-downs, and takes a choice from an open one. An
/// open list is drawn in its box's skin: its background and border, with
/// the choices inside.
#[allow(clippy::needless_pass_by_value)] // Bevy system parameters are value wrappers.
pub(crate) fn drop_downs(
    mut commands: Commands,
    mut art: crate::sheets::Art,
    mut drop_downs: Query<(Entity, Ref<Interaction>, &mut DropDown, &ComputedNode)>,
    choices: Query<(&Interaction, &DropDownChoice), Changed<Interaction>>,
    (mut options, selected, online): super::option_lists::ChoiceData,
    (mut filter, mut chat, messages, mut bazaar): ChoiceInput,
    (mut reports, mut fonts, mut playlist, mut files): ChoiceLists,
) {
    for (interaction, choice) in &choices {
        if *interaction != Interaction::Pressed {
            continue;
        }
        match choice.choosing {
            Choosing::Bazaar(filter) => {
                if let Some((form, online)) = bazaar.as_deref_mut().zip(online.as_deref()) {
                    form.choose(filter, choice.index, online.world());
                }
            }
            Choosing::FilterMode(category) => {
                select_filter(
                    options.as_deref_mut(),
                    selected.as_deref().zip(online.as_deref()),
                    category,
                    &choice.choice,
                );
            }
            Choosing::ItemDropping => {
                use eq_client_core::options::NoSafeDrop;
                if let Some(options) = options.as_deref_mut()
                    && let Some(mode) =
                        [NoSafeDrop::Ask, NoSafeDrop::Fast, NoSafeDrop::Never].get(choice.index)
                {
                    options.options.no_safe_drop = *mode;
                }
            }
            Choosing::OptionLevel(level) => {
                if let (Some(o), Ok(index)) = (options.as_deref_mut(), u16::try_from(choice.index))
                    && level.accepts(index)
                {
                    o.options.set_level(level, index);
                    if level == Level::SpellParticleDensity {
                        commands.insert_resource(crate::local_settings::ParticleDensity::default());
                    }
                }
            }
            Choosing::PlayerTrade => select_player_trade(options.as_deref_mut(), choice.index),
            Choosing::Track(select) => {
                if online
                    .as_deref()
                    .is_some_and(|o| select.available(o.world()))
                    && let Some(chat) = chat.as_deref_mut()
                {
                    chat.track_option = select.action(choice.index, messages.as_deref());
                }
            }
            Choosing::RaidLoot => {
                if let (Some(chat), Some(choice)) = (
                    chat.as_deref_mut(),
                    crate::raid::details::loot_choice(choice.index),
                ) {
                    chat.queue_raid(crate::raid::details::Asked::Loot(choice), None);
                }
            }
            Choosing::KeyFilter => filter.0 = Some(choice.choice.clone()),
            Choosing::BugType => reports.bug.category = choice.index,
            Choosing::Song => crate::music_player::choose(playlist.as_deref_mut(), choice.index),
            Choosing::Folder => {
                if let Some(files) = files.as_deref_mut() {
                    files.jump(choice.index);
                }
            }
            Choosing::Display(kind) => {
                if let Some(options) = options.as_deref_mut() {
                    options.options.presentation.select(kind, choice.index);
                }
            }
            Choosing::Font => select_font(fonts.as_deref_mut(), choice),
        }
        if let Ok((_, _, mut drop_down, _)) = drop_downs.get_mut(choice.drop_down)
            && let Some(list) = drop_down.open.take()
        {
            commands.entity(list).despawn();
        }
    }
    for (entity, interaction, mut drop_down, node) in &mut drop_downs {
        if !interaction.is_changed() || *interaction != Interaction::Pressed {
            continue;
        }
        prepare_choices(
            &mut drop_down,
            (playlist.as_deref(), files.as_deref()),
            bazaar.as_deref_mut().zip(online.as_deref()),
            messages.as_deref(),
        );
        toggle_choices(
            &mut commands,
            &mut art,
            entity,
            (&mut drop_down, node),
            (selected.as_deref(), online.as_deref()),
            (fonts.as_deref(), messages.as_deref()),
        );
    }
}

fn select_font(fonts: Option<&mut theme::FontChoice>, choice: &DropDownChoice) {
    if let Some(fonts) = fonts {
        fonts.pending = UiFont::named(if choice.index == 0 {
            ""
        } else {
            &choice.choice
        });
    }
}

fn prepare_choices(
    drop_down: &mut DropDown,
    (playlist, files): (
        Option<&crate::music_player::Playlist>,
        Option<&crate::file_window::FileWindow>,
    ),
    bazaar: Option<(&mut crate::bazaar::Form, &crate::online::OnlineState)>,
    messages: Option<&crate::hud::messages::Messages>,
) {
    refresh_choices(drop_down, playlist, files);
    if drop_down.open.is_none()
        && let Choosing::Bazaar(filter) = drop_down.choosing
        && let Some((form, online)) = bazaar
    {
        drop_down.choices = form.open_choices(filter, online.world(), messages);
    }
}

fn toggle_choices(
    commands: &mut Commands,
    art: &mut crate::sheets::Art,
    entity: Entity,
    (drop_down, node): (&mut DropDown, &ComputedNode),
    (selected, online): (
        Option<&super::option_lists::Selection>,
        Option<&crate::online::OnlineState>,
    ),
    (fonts, messages): (
        Option<&theme::FontChoice>,
        Option<&crate::hud::messages::Messages>,
    ),
) {
    if let Some(list) = drop_down.open.take() {
        commands.entity(list).despawn();
        return;
    }
    if let Choosing::Track(select) = drop_down.choosing {
        if !online.is_some_and(|o| select.available(o.world())) {
            return;
        }
        drop_down.choices = select.choices(messages);
    }
    let Some(chosen) = choices_for_open(drop_down, selected.zip(online), fonts) else {
        return;
    };
    drop_down.open = Some(open_choices(
        commands,
        art,
        entity,
        (drop_down, chosen),
        (node.size() * node.inverse_scale_factor()).into(),
    ));
}

fn select_filter(
    options: Option<&mut OptionsState>,
    source: Option<(&super::option_lists::Selection, &crate::online::OnlineState)>,
    category: Option<eq_client_core::filters::FilterCategory>,
    choice: &str,
) {
    if let (Some(options), Some((selected, online))) = (options, source) {
        let category = category.unwrap_or(selected.filter);
        if let Some(mode) = category
            .modes(online.world().generation())
            .into_iter()
            .find(|m| super::filters::matches_mode(*m, choice))
        {
            options.options.chat_filters.set(category, mode);
        }
    }
}

fn choices_for_open(
    drop_down: &mut DropDown,
    source: Option<(&super::option_lists::Selection, &crate::online::OnlineState)>,
    fonts: Option<&theme::FontChoice>,
) -> Option<Choosing> {
    let mut chosen = drop_down.choosing;
    if let Choosing::FilterMode(category) = chosen
        && let Some((s, online)) = source
    {
        let category = category.unwrap_or(s.filter);
        chosen = Choosing::FilterMode(Some(category));
        drop_down.choices = category
            .modes(online.world().generation())
            .into_iter()
            .map(|mode| super::filters::mode_label(&drop_down.filter_labels, mode).to_owned())
            .collect();
    }
    if chosen == Choosing::Font {
        let fonts = fonts?;
        drop_down.choices.clone_from(&fonts.families);
    }
    Some(chosen)
}

fn open_choices(
    commands: &mut Commands,
    art: &mut crate::sheets::Art,
    entity: Entity,
    (drop_down, chosen): (&DropDown, Choosing),
    (width, height): (f32, f32),
) -> Entity {
    let rows = f32::from(u16::try_from(drop_down.choices.len()).unwrap_or(u16::MAX));
    let list_height = (rows * ROW_HEIGHT + 4.0).min(drop_down.list_height);
    let insets = drop_down
        .look
        .as_ref()
        .map(|look| super::border_insets(&look.border));
    let padding = insets.map_or(UiRect::all(px(2)), |insets| UiRect {
        left: px(insets.left + 2.0),
        right: px(insets.right + 2.0),
        top: px(insets.top + 2.0),
        bottom: px(insets.bottom + 2.0),
    });
    let mut list = commands.spawn((
        Node {
            position_type: PositionType::Absolute,
            left: px(0),
            top: px(height),
            width: percent(100),
            height: px(list_height),
            flex_direction: FlexDirection::Column,
            padding,
            // Without the skin's box, the client's own edge.
            border: if drop_down.look.is_none() {
                UiRect::all(px(1))
            } else {
                UiRect::ZERO
            },
            overflow: Overflow::scroll_y(),
            ..default()
        },
        ScrollPosition::default(),
        super::ScrolledView,
        crate::windows::pointer::TakesWheel,
        GlobalZIndex(100),
        ChildOf(entity),
    ));
    dress(
        &mut list,
        art,
        drop_down.look.as_ref(),
        (width, list_height),
    );
    let list = list.id();
    for (index, choice) in drop_down.choices.iter().enumerate() {
        commands.spawn((
            Button,
            DropDownChoice {
                drop_down: entity,
                choosing: chosen,
                choice: choice.clone(),
                index,
            },
            Node {
                height: px(ROW_HEIGHT),
                flex_shrink: 0.0,
                padding: UiRect::horizontal(px(3)),
                ..default()
            },
            BackgroundColor(Color::NONE),
            ChildOf(list),
            children![(
                theme::text(choice.as_str(), Size::Small, theme::INK_BRIGHT),
                TextLayout::new(Justify::Left, LineBreak::NoWrap),
            )],
        ));
    }
    list
}

/// Draws an open drop-down's list in its box's skin, background and
/// border, over the client's fill: a skin's background may let what lies
/// beneath show through, as the Velious skin's do, and an open list covers
/// other words. Without the skin's box it keeps the client's own look.
fn dress(
    list: &mut EntityCommands,
    art: &mut crate::sheets::Art,
    look: Option<&eq_client_assets::sidl::WindowTemplate>,
    size: (f32, f32),
) {
    list.insert(BackgroundColor(theme::INSET));
    let Some(look) = look else {
        list.insert(BorderColor::all(theme::EDGE));
        return;
    };
    if let Some(image) = look
        .background
        .as_deref()
        .and_then(|file| art.texture(file))
    {
        list.insert(ImageNode {
            image,
            image_mode: NodeImageMode::Tiled {
                tile_x: true,
                tile_y: true,
                stretch_value: 1.0,
            },
            ..default()
        });
    }
    list.with_children(|list| {
        border(list, art, &look.border, size);
    });
}

/// Lights the choice under the pointer in an open drop-down.
pub(crate) fn light_choices(
    mut choices: Query<(&Interaction, &mut BackgroundColor), With<DropDownChoice>>,
) {
    for (interaction, mut background) in &mut choices {
        let wanted = if *interaction == Interaction::None {
            Color::NONE
        } else {
            theme::BUTTON
        };
        if background.0 != wanted {
            background.0 = wanted;
        }
    }
}

/// Shows each drop-down's choice: the key filter's, or the skin's last
/// choice, "All", until one is made.
#[allow(clippy::needless_pass_by_value)] // Bevy system parameters are value wrappers.
pub(crate) fn show_choices(
    (density, messages): (
        Option<Res<crate::local_settings::ParticleDensity>>,
        Option<Res<crate::hud::messages::Messages>>,
    ),
    (options, selected): (
        Option<Res<OptionsState>>,
        Option<Res<super::option_lists::Selection>>,
    ),
    filter: Res<KeyFilter>,
    (online, reports, bazaar): (
        Option<Res<crate::online::OnlineState>>,
        Res<crate::report_windows::ReportWindows>,
        Option<Res<crate::bazaar::Form>>,
    ),
    (fonts, playlist, files): ShownLists,
    drop_downs: Query<(&DropDown, &Children)>,
    mut words: Query<(&ChosenWords, &mut Text)>,
) {
    for (drop_down, children) in &drop_downs {
        let shown = match drop_down.choosing {
            Choosing::Bazaar(filter) => bazaar
                .as_deref()
                .zip(online.as_deref())
                .map(|(form, online)| form.chosen(filter, online.world(), messages.as_deref())),
            Choosing::FilterMode(category) => {
                selected.as_deref().zip(options.as_deref()).map(|(s, o)| {
                    super::filters::mode_label(
                        &drop_down.filter_labels,
                        o.options.chat_filters.get(category.unwrap_or(s.filter)),
                    )
                    .to_owned()
                })
            }
            Choosing::ItemDropping => options.as_deref().and_then(|s| {
                use eq_client_core::options::NoSafeDrop;
                let n = match s.options.no_safe_drop {
                    NoSafeDrop::Ask => 0,
                    NoSafeDrop::Fast => 1,
                    NoSafeDrop::Never => 2,
                };
                drop_down.choices.get(n).cloned()
            }),
            Choosing::OptionLevel(level) => options.as_deref().and_then(|state| {
                let index = if level == Level::SpellParticleDensity {
                    density.as_deref().and_then(|d| d.0).map(u16::from)
                } else {
                    None
                };
                drop_down
                    .choices
                    .get(usize::from(
                        index.unwrap_or_else(|| state.options.level(level)),
                    ))
                    .cloned()
            }),
            Choosing::PlayerTrade => options.as_deref().and_then(|s| {
                use eq_client_core::exchange::PlayerTrade;
                let n = match s.options.player_trade {
                    PlayerTrade::Everyone => 0,
                    PlayerTrade::PartyOnly => 1,
                    PlayerTrade::NoOne => 2,
                };
                drop_down.choices.get(n).cloned()
            }),
            Choosing::Track(select) => select.selected(
                crate::tracking::Choices::of(options.as_deref()),
                messages.as_deref(),
            ),
            Choosing::RaidLoot => online
                .as_ref()
                .and_then(|online| online.world().raid())
                .and_then(|raid| raid_label(raid, &drop_down.choices)),
            Choosing::KeyFilter => filter
                .0
                .clone()
                .or_else(|| drop_down.choices.last().cloned()),
            Choosing::BugType => Some(reports.bug.category().name().to_owned()),
            Choosing::Song => playlist
                .as_deref()
                .and_then(crate::music_player::Playlist::current_name),
            Choosing::Folder => files
                .as_deref()
                .map(crate::file_window::FileWindow::current),
            Choosing::Display(kind) => options.as_deref().and_then(|options| {
                drop_down
                    .choices
                    .get(options.options.presentation.selected(kind))
                    .cloned()
            }),
            Choosing::Font => options.as_deref().map(|options| {
                let active = options.options.presentation.ui_font;
                let name = fonts
                    .as_deref()
                    .and_then(|fonts| fonts.pending)
                    .unwrap_or(active);
                theme::font_caption(&name).to_owned()
            }),
        }
        .unwrap_or_default();
        for child in children {
            if let Ok((ChosenWords, mut text)) = words.get_mut(*child)
                && text.0 != shown
            {
                text.0.clone_from(&shown);
            }
        }
    }
}

/// What a list shows, if the client fills it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Listing {
    /// Received read-only search rows; never a purchase control.
    Bazaar,
    FilterCategories,
    ChatColors,
    InstalledSkins,
    /// The client's key assignments, as the key filter chooses.
    Keys,
    /// The skills a guildmaster teaches.
    Training,
    /// Ranks for one received AA category.
    Advancement(u32),
    /// The spawns Tracking finds.
    Tracking,
    /// What an Actions window ability button can hold.
    SkillSelect,
    /// The player's skills.
    Skills,
    /// A merchant's wares.
    Merchant,
    /// The members of the player's raid in a raid group, or in none.
    Raid(crate::raid::RaidList),
    /// The received guild roster.
    Guild,
    /// Friends or Ignore names in native list order.
    Contacts(crate::contacts::window::Page),
    /// The installation's storyline articles.
    Story,
    /// The file window's folders and files.
    Files,
}

/// A list's rows, which the client fills and the wheel scrolls.
#[derive(Component, Clone, Debug)]
pub(crate) struct ListRows {
    listing: Listing,
    /// Each column's width, from the left.
    columns: Vec<f32>,
    /// Whether the rows were filled yet.
    filled: bool,
    /// The key filter the rows were last filled for.
    filter: Option<String>,
}

/// What a list shows, if the client fills it.
fn listing(id: Option<&str>, owner: WindowId) -> Option<Listing> {
    match (owner, id) {
        (WindowId::BazaarSearch, Some("BZR_ItemList")) => Some(Listing::Bazaar),
        (WindowId::Options, Some("ColorChooseList" | "OCP_ColorChooseList")) => {
            Some(Listing::ChatColors)
        }
        (WindowId::Options, Some("FilterList" | "OFP_FilterList")) => {
            Some(Listing::FilterCategories)
        }
        (WindowId::Options, Some(KEY_LIST)) => Some(Listing::Keys),
        (WindowId::AlternateAdvancement, Some(id)) => {
            crate::purchases::aa_skin::list_kind(id).map(Listing::Advancement)
        }
        (WindowId::Training, Some("SkillList")) => Some(Listing::Training),
        (WindowId::Tracking, Some("TRW_TrackingList")) => Some(Listing::Tracking),
        (WindowId::SkillSelect, Some("SKSW_SkillSelectorList")) => Some(Listing::SkillSelect),
        (WindowId::LoadSkin, Some("SkinList")) => Some(Listing::InstalledSkins),
        (WindowId::Skills, Some("SkillList")) => Some(Listing::Skills),
        (WindowId::Friends, Some("FriendsList")) => {
            Some(Listing::Contacts(crate::contacts::window::Page::Friends))
        }
        (WindowId::Friends, Some("IgnoreList")) => {
            Some(Listing::Contacts(crate::contacts::window::Page::Ignore))
        }
        (WindowId::Guild, Some("MemberList")) => Some(Listing::Guild),
        (WindowId::Story, Some("StoryList")) => Some(Listing::Story),
        (WindowId::FileSelection, Some("FileList")) => Some(Listing::Files),
        (WindowId::Merchant, Some("ItemList")) => Some(Listing::Merchant),
        (WindowId::Raid, Some("RAID_PlayerList")) => {
            Some(Listing::Raid(crate::raid::RaidList::Grouped))
        }
        (WindowId::Raid, Some("RAID_NoteList")) => {
            Some(Listing::Raid(crate::raid::RaidList::Notes))
        }
        (WindowId::RaidOptions, Some("RAIDOPTIONS_LooterList")) => {
            Some(Listing::Raid(crate::raid::RaidList::Looters))
        }
        (WindowId::Raid, Some("RAID_NotInGroupPlayerList")) => {
            Some(Listing::Raid(crate::raid::RaidList::Ungrouped))
        }
        _ => None,
    }
}

/// A list: its frame, its columns' headings, and its rows under them.
pub(super) fn listbox(
    window: &mut ChildSpawnerCommands,
    art: &mut crate::sheets::Art,
    list: &Listbox,
    inside: &Area,
    owner: WindowId,
) {
    let area = list
        .anchors
        .map(|anchors| anchors.within(inside.width, inside.height))
        .or(list.area)
        .unwrap_or(Area {
            x: 0.0,
            y: 0.0,
            width: inside.width,
            height: inside.height,
        });
    let listing = listing(list.id.as_deref(), owner);
    // A press anywhere on the list stays on it, its rows and headings
    // included, rather than dragging its window. Nothing of it draws outside
    // its box, as columns wider than the skin makes it would.
    let mut drawn = window.spawn((
        Node {
            overflow: Overflow::clip(),
            ..at(
                inside.x + area.x,
                inside.y + area.y,
                area.width,
                area.height,
            )
        },
        BackgroundColor(theme::INSET),
        crate::windows::KeepsPress,
    ));
    if owner.is_chat() || owner == WindowId::BazaarSearch {
        if let Some(anchors) = list.anchors {
            drawn.insert(super::reflow::Geometry(anchors));
        } else if list.area.is_none() {
            drawn.insert(super::reflow::Geometry::inset(0.0, 0.0, 0.0, 0.0));
        }
    }
    if listing.is_none() {
        drawn.insert(super::missing());
    }
    drawn.with_children(|frame| {
        let mut client = Area {
            x: 0.0,
            y: 0.0,
            width: area.width,
            height: area.height,
        };
        if let Some(template) = &list.template {
            client = border(frame, art, &template.border, (area.width, area.height));
        }
        let ink = if listing.is_some() {
            theme::INK_BRIGHT
        } else {
            theme::INK_DIM
        };
        // A list the client fills scrolls, with the skin's scrollbar down
        // its right where the skin gives it one.
        let bar = list.scrollbar.as_ref().filter(|_| listing.is_some());
        let bar_width = bar.map_or(0.0, super::scrollbar::width);
        let heading = headings(frame, art, list, (&client, ink));
        let mut rows = frame.spawn((
            Node {
                flex_direction: FlexDirection::Column,
                overflow: Overflow::scroll_y(),
                ..at(
                    client.x + 2.0,
                    client.y + heading + 2.0,
                    (client.width - 4.0 - bar_width).max(0.0),
                    (client.height - heading - 4.0).max(0.0),
                )
            },
            ScrollPosition::default(),
        ));
        if owner.is_chat() || owner == WindowId::BazaarSearch {
            let insets = list
                .template
                .as_ref()
                .map_or_else(super::frame::Insets::default, |template| {
                    super::border_insets(&template.border)
                });
            rows.insert(super::reflow::Geometry::inset(
                client.x + 2.0,
                client.y + heading + 2.0,
                insets.right + 2.0 + bar_width,
                insets.bottom + 2.0,
            ));
        }
        let scrolled = rows.id();
        if let Some(listing) = listing {
            let columns = list.columns.iter().map(|column| column.width).collect();
            filled_by(&mut rows, listing, columns);
        }
        if let Some(look) = bar {
            list_scrollbar(
                frame,
                art,
                look,
                &client,
                (scrolled, owner),
                Vec2::new(area.width, area.height),
            );
        }
    });
}

fn list_scrollbar(
    frame: &mut ChildSpawnerCommands,
    art: &mut crate::sheets::Art,
    look: &eq_client_assets::sidl::ScrollbarLook,
    client: &Area,
    (scrolled, owner): (Entity, WindowId),
    size: Vec2,
) {
    if owner == WindowId::BazaarSearch {
        super::scrollbar::retained(frame, art, look, client, (scrolled, Some(owner)), size);
    } else {
        super::scrollbar::spawn(frame, art, look, client, (scrolled, Some(owner)));
    }
}

/// Marks a list's rows for what fills them, with each column's width, and
/// lets the wheel scroll them.
fn filled_by(rows: &mut EntityCommands, listing: Listing, columns: Vec<f32>) {
    let wheel = crate::windows::pointer::TakesWheel;
    match listing {
        Listing::Bazaar => rows.insert((crate::bazaar::Rows::new(columns), wheel)),
        Listing::FilterCategories => {
            rows.insert((super::option_lists::FilterRows::new(&columns), wheel))
        }
        Listing::ChatColors => {
            super::option_lists::chat_rows(rows, &columns);
            rows.insert((super::option_lists::ColorRows, wheel))
        }
        Listing::Keys => rows.insert((
            ListRows {
                listing,
                columns,
                filled: false,
                filter: None,
            },
            wheel,
        )),
        Listing::Advancement(kind) => {
            rows.insert((crate::purchases::aa_skin::Rows::new(kind, columns), wheel))
        }
        Listing::Training => rows.insert((crate::training::SkillRows::new(columns), wheel)),
        Listing::Tracking => rows.insert((crate::tracking::TrackRows::new(columns), wheel)),
        Listing::SkillSelect => {
            rows.insert((crate::abilities::picker::PickRows::new(columns), wheel))
        }
        Listing::InstalledSkins => rows.insert((crate::skin::browser::List, wheel)),
        Listing::Skills => rows.insert((crate::skills::SkillsList::new(columns), wheel)),
        Listing::Merchant => rows.insert((crate::trade::MerchantRows::new(columns), wheel)),
        Listing::Raid(list) => rows.insert((crate::raid::RaidRows::new(list, columns), wheel)),
        Listing::Contacts(page) => rows.insert((crate::contacts::window::Rows::new(page), wheel)),
        Listing::Guild => rows.insert((crate::guild::roster::GuildRows::new(columns), wheel)),
        Listing::Story => rows.insert((crate::story::StoryRows::new(columns), wheel)),
        Listing::Files => rows.insert((crate::file_window::FileRows::default(), wheel)),
    };
}

/// Each of a list's column headings across the top of its inside, on the
/// skin's heading frame where it has one; returns how high they are, which
/// is the frame's height.
pub(crate) fn headings(
    frame: &mut ChildSpawnerCommands,
    art: &mut crate::sheets::Art,
    list: &Listbox,
    (client, ink): (&Area, Color),
) -> f32 {
    let header = list.header.as_deref();
    let height = header
        .and_then(super::frame::heading_height)
        .unwrap_or(ROW_HEIGHT);
    let mut x = client.x;
    for column in &list.columns {
        frame
            .spawn(at(x, client.y, column.width, height))
            .with_children(|cell| {
                if let Some(look) = header {
                    super::frame::heading(cell, art, look);
                }
                // A column headed by a picture, as a price's coins are,
                // shows it in the middle of its heading.
                if let Some(piece) = column.header.as_ref().and_then(|look| look.middle.as_ref()) {
                    let (wide, tall) = (to_f32(piece.width), to_f32(piece.height));
                    picture(
                        cell,
                        art,
                        piece,
                        at(
                            ((column.width - wide) / 2.0).max(0.0),
                            ((height - tall) / 2.0).max(0.0),
                            wide.min(column.width),
                            tall.min(height),
                        ),
                    );
                    return;
                }
                cell.spawn((
                    theme::text(column.heading.as_str(), Size::Small, ink),
                    TextLayout::new(Justify::Left, LineBreak::NoWrap),
                    at(
                        2.0,
                        (height - ROW_HEIGHT) / 2.0 + 1.0,
                        column.width - 4.0,
                        ROW_HEIGHT,
                    ),
                ));
            });
        x += column.width;
    }
    height
}

/// Fills each list the client fills, again whenever what it shows changes:
/// the key list with the keys the filter chooses.
#[allow(clippy::needless_pass_by_value)] // Bevy system parameters are value wrappers.
pub(crate) fn fill_lists(
    mut commands: Commands,
    filter: Res<KeyFilter>,
    keys: Res<KeyMap>,
    bindings: Res<crate::keys::bindings::Bindings>,
    messages: Option<Res<crate::hud::messages::Messages>>,
    mut lists: Query<(Entity, &mut ListRows, Option<&Children>)>,
) {
    for (entity, mut rows, children) in &mut lists {
        let wanted = match rows.listing {
            Listing::Keys => filter.0.clone(),
            // The Training, Skills, merchant, Raid and Guild windows' lists fill
            // themselves.
            Listing::ChatColors
            | Listing::Bazaar
            | Listing::FilterCategories
            | Listing::Advancement(_)
            | Listing::Training
            | Listing::Tracking
            | Listing::SkillSelect
            | Listing::Skills
            | Listing::InstalledSkins
            | Listing::Merchant
            | Listing::Contacts(_)
            | Listing::Guild
            | Listing::Story
            | Listing::Files
            | Listing::Raid(_) => continue,
        };
        if rows.filled && rows.filter == wanted && !keys.is_changed() && !bindings.is_changed() {
            continue;
        }
        if let Some(children) = children {
            for child in children {
                commands.entity(*child).despawn();
            }
        }
        let group = wanted.as_deref().and_then(KeyGroup::named);
        for (act, chords) in keys.assignments() {
            if group.is_some_and(|group| act.group() != group) {
                continue;
            }
            let cells = [
                act.command_label(messages.as_deref()),
                chords[0].map(Chord::label).unwrap_or_default(),
                chords[1].map(Chord::label).unwrap_or_default(),
            ];
            let row = commands
                .spawn((
                    Node {
                        height: px(ROW_HEIGHT),
                        flex_shrink: 0.0,
                        ..default()
                    },
                    ChildOf(entity),
                ))
                .id();
            for (column, (mut words, width)) in cells.into_iter().zip(&rows.columns).enumerate() {
                let assignment = crate::keys::bindings::Assignment {
                    act,
                    slot: column.saturating_sub(1),
                };
                if column > 0 && bindings.active == Some(assignment) {
                    "Press key...".clone_into(&mut words);
                }
                let mut cell = commands.spawn((
                    theme::text(words, Size::Small, theme::INK_BRIGHT),
                    TextLayout::new(Justify::Left, LineBreak::NoWrap),
                    Node {
                        width: px(*width),
                        flex_shrink: 0.0,
                        overflow: Overflow::clip(),
                        ..default()
                    },
                    ChildOf(row),
                ));
                if column > 0 {
                    cell.insert((
                        Button,
                        assignment,
                        crate::tooltip::Tooltip(
                            "Click to assign a key. Escape cancels; Delete clears.".to_owned(),
                        ),
                    ));
                }
            }
        }
        rows.filled = true;
        rows.filter = wanted;
    }
}

/// The lists the wheel scrolls: those the client fills, and the text boxes.
type ScrolledList = Or<(
    With<ListRows>,
    With<super::option_lists::FilterRows>,
    With<super::option_lists::ColorRows>,
    With<crate::training::SkillRows>,
    With<crate::skills::SkillsList>,
    With<crate::trade::MerchantRows>,
    With<crate::raid::RaidRows>,
    With<crate::guild::roster::GuildRows>,
    With<crate::bazaar::Rows>,
    With<super::ScrolledView>,
    With<super::ScrolledText>,
)>;

/// Scrolls the list or text box the wheel turns.
#[allow(clippy::needless_pass_by_value)] // Bevy system parameters are value wrappers.
pub(crate) fn scroll_lists(
    wheel: Res<crate::windows::pointer::Wheel>,
    mut lists: Query<(&ComputedNode, &mut ScrollPosition), ScrolledList>,
) {
    if let Some((node, mut position)) = wheel.surface.and_then(|list| lists.get_mut(list).ok()) {
        crate::windows::scroll_by(&mut position, node, wheel.pixels);
    }
}

impl KeyGroup {
    /// The group a key filter's choice names; None for "All" and for a
    /// name the client has no group for.
    fn named(choice: &str) -> Option<Self> {
        Some(match choice {
            "Movement" => Self::Movement,
            "Commands" => Self::Commands,
            "Spell casting" => Self::SpellCasting,
            "Target" => Self::Target,
            "Camera" => Self::Camera,
            "Chat" => Self::Chat,
            "UI" => Self::Ui,
            "Hotbar 1" => Self::Hotbar(1),
            "Hotbar 2" => Self::Hotbar(2),
            "Hotbar 3" => Self::Hotbar(3),
            "Hotbar 4" => Self::Hotbar(4),
            _ => return None,
        })
    }
}

#[cfg(test)]
mod tests;
