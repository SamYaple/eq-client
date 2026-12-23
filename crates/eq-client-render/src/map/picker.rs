//! The skin's colour picker (`EQUI_ColorPickerWnd.xml`), as the label
//! dialog's Choose Color opens it (program read eq-3cc, Titanium
//! 0x4f83ac..0x4f898e):
//!
//! - It opens with the dialog's colour. Its fifteen preset buttons take
//!   their colours from the skin's text colour for each button, so another
//!   skin has other presets; a click on one sets the colour and leaves the
//!   picker open. The sixteenth button shows the colour and does nothing.
//! - Red, green and blue each have a slider from 0 to 255 and a box of up
//!   to three digits. Moving a slider writes its box; a number typed in a
//!   box is cut to 255 and moves its slider when Enter is pressed or
//!   Accept is clicked.
//! - Accept gives the dialog the colour and closes the picker; its close
//!   box closes it and changes nothing.
use super::labels::Dialog;
use crate::controls_base::Interaction;
use crate::keys::{Holder, Keyboard};
use crate::skinned::SkinSlider;
use crate::{
    clicks::Clicks,
    keys::Typing,
    windows::{Shown, Stack, WindowId},
};
use bevy::{
    input::{
        ButtonState,
        keyboard::{Key, KeyboardInput},
    },
    prelude::*,
};

const WINDOW: WindowId = WindowId::ColorPicker;
/// The longest number a channel's box takes.
const DIGITS: usize = 3;

/// A control of the colour picker.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Control {
    /// One of the fifteen presets, by its number.
    Preset(u8),
    /// The button that shows the colour.
    Swatch,
    /// Gives the colour to the dialog and closes.
    Accept,
}

impl Control {
    /// The control a skin's button is, by its screen ID.
    pub(crate) fn of(id: &str) -> Option<Self> {
        if id == "CPW_Accept_Button" {
            return Some(Self::Accept);
        }
        let number: u8 = id
            .strip_prefix("CPW_TC")?
            .strip_suffix("Button")?
            .parse()
            .ok()?;
        match number {
            0..15 => Some(Self::Preset(number)),
            15 => Some(Self::Swatch),
            _ => None,
        }
    }
}

/// A preset's colour, from the skin's text colour for its button.
#[derive(Component, Clone, Copy, Debug)]
pub(crate) struct Preset(pub(crate) [u8; 3]);

/// The colour painted inside a preset or the swatch.
#[derive(Component, Clone, Copy, Debug)]
pub(crate) struct Paint(pub(crate) Control);

/// One of the channel boxes, 0 red, 1 green, 2 blue: a click gives it the
/// keyboard.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ChannelBox(pub(crate) usize);

/// The slider of a channel.
#[derive(Component, Clone, Copy)]
pub(super) struct ChannelSlider(pub(super) usize);

/// The words in a channel box.
#[derive(Component, Clone, Copy, Debug)]
pub(crate) struct ChannelWords(pub(crate) usize);

/// The channel a skin's slider sets, by its screen ID.
pub(crate) fn slider(owner: WindowId, id: &str) -> Option<usize> {
    (owner == WINDOW).then(|| channel(id.strip_suffix("Slider")?))?
}

/// The channel a skin's box shows, by its screen ID.
pub(crate) fn channel_box(owner: WindowId, id: Option<&str>) -> Option<usize> {
    (owner == WINDOW).then(|| channel(id?.strip_suffix("SliderInput")?))?
}

fn channel(name: &str) -> Option<usize> {
    match name {
        "CPW_Red" => Some(0),
        "CPW_Green" => Some(1),
        "CPW_Blue" => Some(2),
        _ => None,
    }
}

/// The owner of an accept/cancel color draft.
#[derive(Debug, Default)]
enum Receiver {
    #[default]
    MapLabel,
    RaidClass {
        index: u8,
        admission: u64,
        profile: Option<crate::profile_files::CharacterProfile>,
    },
}

/// The picker's colour, its boxes and which box has the keyboard.
#[derive(Resource, Debug, Default)]
pub(crate) struct Picker {
    receiver: Receiver,
    /// Open for the current draft receiver.
    open: bool,
    /// The colour, as the sliders and swatch show it.
    pub(crate) rgb: [u8; 3],
    /// What each box holds.
    boxes: [String; 3],
    /// The box that has the keyboard.
    focus: Option<usize>,
    /// Opened this frame, so its window is opened and raised.
    opening: bool,
}

impl Picker {
    /// Opens the picker with this colour.
    pub(crate) fn open(&mut self, rgb: [u8; 3]) {
        self.receiver = Receiver::MapLabel;
        self.open = true;
        self.opening = true;
        self.focus = None;
        self.set(rgb);
    }

    /// Opens a separate Raid-class draft; no preference changes until Accept.
    pub(crate) fn open_raid(
        &mut self,
        index: u8,
        rgb: [u8; 3],
        online: &crate::online::OnlineState,
    ) {
        let Some(admission) = online.world().session_id() else {
            return;
        };
        if index >= 16 {
            return;
        }
        self.open(rgb);
        self.receiver = Receiver::RaidClass {
            index,
            admission,
            profile: crate::profile_files::playing(online.world()),
        };
    }

    fn current(
        &self,
        dialog: &Dialog,
        shown: &Shown,
        online: Option<&crate::online::OnlineState>,
    ) -> bool {
        match &self.receiver {
            Receiver::MapLabel => dialog.draft.is_some(),
            Receiver::RaidClass {
                admission, profile, ..
            } => {
                shown.is_open(WindowId::RaidOptions)
                    && online.is_some_and(|online| {
                        online.world().session_id() == Some(*admission)
                            && online.world().can(eq_client_core::Capability::Raiding)
                            && crate::profile_files::playing(online.world()) == *profile
                    })
            }
        }
    }

    /// Sets the colour, its sliders and its boxes.
    pub(crate) fn set(&mut self, rgb: [u8; 3]) {
        self.rgb = rgb;
        self.boxes = rgb.map(|value| value.to_string());
    }

    /// A slider moved: its channel and its box.
    pub(crate) fn slide(&mut self, channel: usize, along: f32) {
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // Clamped first.
        let value = (along.clamp(0.0, 1.0) * 255.0).round() as u8;
        if let (Some(rgb), Some(words)) = (self.rgb.get_mut(channel), self.boxes.get_mut(channel)) {
            *rgb = value;
            *words = value.to_string();
        }
    }

    /// Where a channel's slider sits, from 0 to 1.
    pub(crate) fn along(&self, channel: usize) -> f32 {
        self.rgb
            .get(channel)
            .map_or(0.0, |value| f32::from(*value) / 255.0)
    }

    /// A box's number becomes its channel's value: Enter in the box, or
    /// Accept for every box.
    fn commit(&mut self, channel: usize) {
        let value = self.boxes[channel].parse::<u16>().unwrap_or(0).min(255);
        self.rgb[channel] = u8::try_from(value).unwrap_or(u8::MAX);
        self.boxes[channel] = value.to_string();
    }

    /// A key typed in a box: a digit, up to three, cut to 255 as typed.
    fn type_key(&mut self, channel: usize, key: &Key) -> Option<Typed> {
        let words = &mut self.boxes[channel];
        match key {
            Key::Enter => return Some(Typed::Enter),
            Key::Escape => return Some(Typed::Escape),
            Key::Backspace => {
                words.pop();
            }
            Key::Character(typed) => {
                for digit in typed.chars().filter(char::is_ascii_digit) {
                    if words.len() < DIGITS {
                        words.push(digit);
                    }
                }
                if words.parse::<u16>().is_ok_and(|value| value > 255) {
                    "255".clone_into(words);
                }
            }
            _ => {}
        }
        None
    }
}

/// How typing in a box ended.
enum Typed {
    Enter,
    Escape,
}

/// Opens the picker's window when Choose Color asked for it, and forgets
/// it when its close box or the dialog closed it.
fn follow(
    mut picker: ResMut<Picker>,
    dialog: Res<Dialog>,
    online: Option<Res<crate::online::OnlineState>>,
    (mut shown, mut stack): (ResMut<Shown>, ResMut<Stack>),
) {
    if std::mem::take(&mut picker.opening) && picker.open {
        shown.open(WINDOW);
        stack.raise(WINDOW);
    } else if !shown.is_open(WINDOW) {
        picker.open = false;
    }
    if !picker.current(&dialog, &shown, online.as_deref()) {
        picker.open = false;
    }
    if !picker.open {
        picker.focus = None;
        if shown.is_open(WINDOW) {
            shown.close(WINDOW);
        }
    }
}

/// The presets and Accept.
fn buttons(
    clicks: Clicks<Control>,
    presets: Query<(&Control, &Preset)>,
    mut picker: ResMut<Picker>,
    mut dialog: ResMut<Dialog>,
    shown: Res<Shown>,
    online: Option<Res<crate::online::OnlineState>>,
    mut options: Option<ResMut<crate::options::OptionsState>>,
) {
    for control in clicks.iter() {
        if !picker.open
            || !shown.is_open(WINDOW)
            || !picker.current(&dialog, &shown, online.as_deref())
        {
            picker.open = false;
            return;
        }
        match *control {
            Control::Preset(_) => {
                if let Some((_, Preset(rgb))) = presets.iter().find(|(each, _)| *each == control) {
                    picker.set(*rgb);
                }
            }
            Control::Swatch => {}
            Control::Accept => {
                for channel in 0..3 {
                    picker.commit(channel);
                }
                match &picker.receiver {
                    Receiver::MapLabel => {
                        if let Some(draft) = dialog.draft.as_mut() {
                            draft.color = picker.rgb;
                        }
                    }
                    Receiver::RaidClass { index, .. } => {
                        if let Some(slot) = options.as_mut().and_then(|state| {
                            state.options.raid_class_colors.get_mut(usize::from(*index))
                        }) {
                            *slot = picker.rgb;
                        }
                    }
                }
                picker.open = false;
            }
        }
    }
}

/// A click in a box gives it the keyboard; a click anywhere else takes it
/// back.
fn focus(
    mouse: Res<ButtonInput<MouseButton>>,
    boxes: Query<(&ChannelBox, &Interaction)>,
    mut picker: ResMut<Picker>,
    mut typing: ResMut<Typing>,
) {
    if !picker.open {
        picker.focus = None;
    } else if mouse.any_just_pressed([MouseButton::Left, MouseButton::Right]) {
        let pressed = boxes.iter().find_map(|(ChannelBox(channel), interaction)| {
            (*interaction == Interaction::Pressed).then_some(*channel)
        });
        if let Some(left) = picker.focus.filter(|left| pressed != Some(*left)) {
            picker.commit(left);
        }
        picker.focus = pressed;
    }
    if picker.focus.is_some() {
        typing.set(Holder::MapLabel, true);
    }
    if picker.focus.is_some() {
        typing.composing = false;
        typing.set(Holder::Quantity, false);
        typing.set(Holder::MapSearch, false);
    }
}

/// Typing in the box that has the keyboard.
fn keyboard(
    mut events: MessageReader<KeyboardInput>,
    mut picker: ResMut<Picker>,
    mut typing: ResMut<Typing>,
) {
    let Some(channel) = picker.focus else {
        events.clear();
        return;
    };
    for event in events.read() {
        if event.state != ButtonState::Pressed {
            continue;
        }
        match picker.type_key(channel, &event.logical_key) {
            Some(Typed::Enter) => {
                picker.commit(channel);
                picker.focus = None;
                break;
            }
            Some(Typed::Escape) => {
                picker.focus = None;
                typing.take_escape();
                break;
            }
            None => {}
        }
    }
}

/// The boxes' numbers and the colours painted in the presets and swatch.
fn show(
    picker: Res<Picker>,
    presets: Query<(&Control, &Preset)>,
    mut paints: Query<(&Paint, &mut BackgroundColor)>,
    mut words: Query<(&ChannelWords, &mut Text)>,
) {
    if !picker.open {
        return;
    }
    for (Paint(control), mut background) in &mut paints {
        let rgb = match control {
            Control::Swatch => Some(picker.rgb),
            Control::Preset(_) => presets
                .iter()
                .find_map(|(each, Preset(rgb))| (each == control).then_some(*rgb)),
            Control::Accept => None,
        };
        if let Some([r, g, b]) = rgb {
            background.set_if_neq(BackgroundColor(Color::srgb_u8(r, g, b)));
        }
    }
    for (ChannelWords(channel), mut text) in &mut words {
        let mut wanted = picker.boxes[*channel].clone();
        if picker.focus == Some(*channel) {
            wanted.push('|');
        }
        if text.0 != wanted {
            text.0 = wanted;
        }
    }
}

/// Sets a channel from a press on its slider, and puts its thumb where the
/// channel is.
fn slide(mut picker: ResMut<Picker>, mut sliders: Query<(&ChannelSlider, &mut SkinSlider)>) {
    for (&ChannelSlider(channel), mut slider) in &mut sliders {
        if let Some(along) = slider.pressed() {
            picker.slide(channel, along);
        }
        SkinSlider::stand(&mut slider, picker.along(channel));
    }
}

/// Registers the picker's systems.
pub(super) fn install(app: &mut App) {
    app.init_resource::<Picker>()
        .add_systems(
            Update,
            focus
                .in_set(Keyboard::Claims(Holder::MapLabel))
                .after(super::labels::focus),
        )
        .add_systems(
            Update,
            keyboard
                .in_set(Keyboard::Reads(Holder::MapLabel))
                .after(super::labels::keyboard),
        )
        .add_systems(
            Update,
            (buttons, follow)
                .chain()
                .after(super::labels::follow)
                .in_set(crate::Slot::Buttons),
        )
        .add_systems(Update, slide.in_set(crate::skinned::Slid))
        .add_systems(Update, show.in_set(crate::Slot::Fill));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_skins_picker_controls() {
        assert_eq!(Control::of("CPW_TC0Button"), Some(Control::Preset(0)));
        assert_eq!(Control::of("CPW_TC14Button"), Some(Control::Preset(14)));
        assert_eq!(Control::of("CPW_TC15Button"), Some(Control::Swatch));
        assert_eq!(Control::of("CPW_TC16Button"), None);
        assert_eq!(Control::of("CPW_Accept_Button"), Some(Control::Accept));
        assert_eq!(slider(WindowId::ColorPicker, "CPW_GreenSlider"), Some(1));
        assert_eq!(slider(WindowId::Options, "CPW_GreenSlider"), None);
        assert_eq!(
            channel_box(WindowId::ColorPicker, Some("CPW_BlueSliderInput")),
            Some(2)
        );
    }

    #[test]
    fn sliders_write_their_boxes_and_typed_numbers_are_cut_to_255() {
        let mut picker = Picker::default();
        picker.open([10, 20, 30]);
        picker.slide(0, 1.0);
        assert_eq!(
            (picker.rgb, picker.boxes[0].as_str()),
            ([255, 20, 30], "255")
        );
        picker.boxes[1].clear();
        for key in ["9", "9", "9", "9"] {
            picker.type_key(1, &Key::Character(key.into()));
        }
        // Over 255 is cut as it is typed; the value waits for Enter.
        assert_eq!((picker.boxes[1].as_str(), picker.rgb[1]), ("255", 20));
        picker.type_key(1, &Key::Backspace);
        picker.type_key(1, &Key::Character("a".into()));
        assert!(matches!(
            picker.type_key(1, &Key::Enter),
            Some(Typed::Enter)
        ));
        picker.commit(1);
        assert_eq!(picker.rgb, [255, 25, 30]);
        assert!((picker.along(1) - 25.0 / 255.0).abs() < 1e-6);
    }
}

#[cfg(test)]
mod raid_tests {
    use super::*;
    use crate::controls_base::Button;
    use crate::{
        clicks::testing::click,
        online::{OnlineState, testing},
        options::OptionsState,
    };
    fn setup() -> (App, Entity, Entity) {
        let mut app = crate::testing::app();
        let mut online = OnlineState::new(true);
        testing::admit(&mut online, 1, testing::player(7));
        app.insert_resource(online)
            .init_resource::<Picker>()
            .init_resource::<Dialog>()
            .init_resource::<Shown>()
            .init_resource::<Stack>()
            .init_resource::<OptionsState>();
        app.world_mut()
            .resource_mut::<Shown>()
            .open(WindowId::RaidOptions);
        app.world_mut()
            .resource_mut::<OptionsState>()
            .options
            .raid_class_colors[13] = [10, 20, 30];
        let swatch = app
            .world_mut()
            .spawn((Button, Interaction::None, crate::raid::colors::Swatch(13)))
            .id();
        let accept = app
            .world_mut()
            .spawn((Button, Interaction::None, Control::Accept))
            .id();
        app.add_systems(
            Update,
            (crate::raid::colors::buttons, buttons, follow).chain(),
        );
        (app, swatch, accept)
    }
    fn saved(app: &App) -> [u8; 3] {
        app.world()
            .resource::<OptionsState>()
            .options
            .raid_class_colors[13]
    }
    #[test]
    fn raid_swatch_actual_click_and_picker_accept_commit_only_the_chosen_class() {
        let (mut app, swatch, accept) = setup();
        click(&mut app, swatch);
        assert!(app.world().resource::<Shown>().is_open(WINDOW));
        assert_eq!(app.world().resource::<Picker>().rgb, [10, 20, 30]);
        app.world_mut().resource_mut::<Picker>().slide(0, 1.0);
        assert_eq!(saved(&app), [10, 20, 30]);
        click(&mut app, accept);
        assert_eq!(saved(&app), [255, 20, 30]);
        assert_eq!(
            app.world()
                .resource::<OptionsState>()
                .options
                .raid_class_colors[0],
            [255; 3]
        );
        assert!(!app.world().resource::<Shown>().is_open(WINDOW));
        assert!(app.world().resource::<Dialog>().draft.is_none());
    }
    #[test]
    fn closed_or_replaced_raid_picker_cannot_commit_a_late_accept() {
        for replaced in [false, true] {
            let (mut app, swatch, accept) = setup();
            click(&mut app, swatch);
            app.world_mut().resource_mut::<Picker>().slide(1, 1.0);
            if replaced {
                testing::admit(
                    &mut app.world_mut().resource_mut::<OnlineState>(),
                    2,
                    testing::player(8),
                );
            } else {
                app.world_mut().resource_mut::<Shown>().close(WINDOW);
            }
            click(&mut app, accept);
            assert_eq!(saved(&app), [10, 20, 30]);
            assert!(!app.world().resource::<Shown>().is_open(WINDOW));
        }
    }
    #[test]
    fn raid_picker_never_changes_a_map_label_and_map_accept_keeps_its_receiver() {
        let (mut app, swatch, accept) = setup();
        let mut draft = super::super::labels::Draft::add();
        draft.color = [1, 2, 3];
        app.world_mut().resource_mut::<Dialog>().open(draft);
        click(&mut app, swatch);
        app.world_mut().resource_mut::<Picker>().slide(2, 1.0);
        click(&mut app, accept);
        assert_eq!(
            app.world()
                .resource::<Dialog>()
                .draft
                .as_ref()
                .unwrap()
                .color,
            [1, 2, 3]
        );
        app.world_mut().resource_mut::<Picker>().open([44, 55, 66]);
        app.update();
        click(&mut app, accept);
        assert_eq!(
            app.world()
                .resource::<Dialog>()
                .draft
                .as_ref()
                .unwrap()
                .color,
            [44, 55, 66]
        );
        assert_eq!(saved(&app), [10, 20, 255]);
    }
    #[test]
    fn held_raid_capability_cannot_open_the_class_picker() {
        let (mut app, swatch, _) = setup();
        testing::enter_with(
            &mut app.world_mut().resource_mut::<OnlineState>(),
            1,
            testing::player(7),
            None,
            Vec::new(),
        );
        click(&mut app, swatch);
        assert!(!app.world().resource::<Shown>().is_open(WINDOW));
        assert_eq!(saved(&app), [10, 20, 30]);
    }
}
