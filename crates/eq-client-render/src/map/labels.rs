//! Adding, editing, moving, removing and saving the map's labels, as the
//! original's map toolbar does (program read eq-3cc, Titanium):
//!
//! - Add Label opens the label dialog empty, black, and its Done puts the
//!   label at the player's feet on the layer being edited.
//! - A click within 3 pixels of a label selects it. Edit Label opens the
//!   dialog with the selected label's words, size and colour, and Done
//!   changes those, keeping where it is and its layer; with nothing
//!   selected it does nothing. Move Label To Me puts the selected label at
//!   the player's feet. Remove Label deletes it at once, without asking.
//! - Nothing is written until Save Map, which writes layers 1 to 3 to their
//!   files (never the base map) and says eqstr 12322. Leaving the zone's
//!   map saves it first too; this client only does so when a label changed,
//!   so a map it was never asked to change is never written.
use super::{MapMotion, MapView, Projection};
use crate::controls_base::Interaction;
use crate::keys::{Holder, Keyboard};
use crate::{
    chat::ChatState,
    clicks::Clicks,
    keys::{Typing, search},
    online::OnlineState,
    windows::{Shown, Stack, WindowId},
};
use bevy::{
    clipboard::{Clipboard, ClipboardRead},
    input::keyboard::{Key, KeyboardInput},
    prelude::*,
};
use eq_client_assets::maps::{MapLabel, MapLayer, ZoneMap};

const WINDOW: WindowId = WindowId::EditLabel;
/// The longest label the dialog takes, as Save Map writes at most 255
/// characters of it.
const LONGEST: usize = 255;

/// How near the pointer a label's point must be to select it, in pixels.
const SELECT_REACH: f32 = 3.0;

/// The line after Save Map: "%1 saved." (eqstr 12322).
pub(super) const SAVED: u32 = 12322;
/// This client's words for it, where the installation lacks the line.
pub(super) const SAVED_WORDS: &str = "%1 saved.";

/// What the label dialog's Done does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Target {
    /// Adds a label at the player's feet.
    Add,
    /// Changes the label at this index of the map's labels.
    Edit(usize),
}

/// The label dialog's fields while it is open.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Draft {
    /// What its Done does.
    pub(crate) target: Target,
    /// The label's words.
    pub(crate) text: String,
    /// Small 1, Medium 2 or Large 3.
    pub(crate) size: u8,
    /// Its colour.
    pub(crate) color: [u8; 3],
}

impl Draft {
    /// Add Label's dialog: empty and black (0xff000000). Its size is the
    /// smallest; the program leaves the size buttons as the dialog last had
    /// them (unread), so this is a stand-in.
    pub(crate) const fn add() -> Self {
        Self {
            target: Target::Add,
            text: String::new(),
            size: 1,
            color: [0, 0, 0],
        }
    }

    /// Edit Label's dialog for this label.
    pub(crate) fn edit(index: usize, label: &MapLabel) -> Self {
        Self {
            target: Target::Edit(index),
            text: label.text.clone(),
            size: label.size.clamp(1, 3),
            color: label.color,
        }
    }
}

/// The label dialog: open while it holds a draft.
#[derive(Resource, Default, Debug)]
pub(crate) struct Dialog {
    /// The fields being edited.
    pub(crate) draft: Option<Draft>,
    /// Whether its text box has the keyboard.
    pub(crate) focus: bool,
    /// Opened this frame, so its window is opened and raised.
    opening: bool,
}

impl Dialog {
    /// Opens the dialog with these fields, replacing any it had: the program
    /// keeps one label dialog.
    pub(crate) fn open(&mut self, draft: Draft) {
        self.draft = Some(draft);
        self.focus = true;
        self.opening = true;
    }

    /// Whether a size button shows as chosen.
    pub(crate) fn checked(&self, control: Control) -> Option<bool> {
        match control {
            Control::Size(size) => {
                Some(self.draft.as_ref().is_some_and(|draft| draft.size == size))
            }
            _ => None,
        }
    }
}

/// A control of the skin's label dialog (`EQUI_EditLabelWnd.xml`).
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
#[require(crate::skinned::Stands(control_stands))]
pub(crate) enum Control {
    /// Opens the colour picker for the label's colour.
    ChooseColor,
    /// Large 3, Medium 2 or Small 1.
    Size(u8),
    /// Closes the dialog, changing nothing.
    Cancel,
    /// Adds or changes the label, and closes the dialog (its Ok).
    Done,
}

/// The label's size is on.
fn control_stands(world: &World, button: Entity) -> crate::skinned::Standing {
    let on = world
        .get::<Control>(button)
        .zip(world.get_resource::<Dialog>())
        .and_then(|(control, label)| label.checked(*control));
    crate::skinned::Standing::on(on.unwrap_or(false))
}

impl Control {
    /// The control a skin's button is, by its screen ID.
    pub(crate) fn of(id: &str) -> Option<Self> {
        Some(match id {
            "ELW_ChooseColorButton" => Self::ChooseColor,
            "ELW_LabelLargeButton" => Self::Size(3),
            "ELW_LabelMediumButton" => Self::Size(2),
            "ELW_LabelSmallButton" => Self::Size(1),
            "ELW_CancelButton" => Self::Cancel,
            "ELW_DoneButton" => Self::Done,
            _ => return None,
        })
    }
}

/// The dialog's text box, which a click gives the keyboard.
#[derive(Component)]
pub(crate) struct TextBox;

/// The words shown in the dialog's text box.
#[derive(Component)]
pub(crate) struct Words;

/// The skin's text box of the label dialog: marks it for clicks and its
/// words for [`show`].
pub(crate) fn bind_box(owner: WindowId, id: Option<&str>) -> bool {
    owner == WINDOW && id == Some("ELW_LabelTextEditbox")
}

/// Opens the dialog's window when a button asked for it, and drops the
/// draft when the window was closed by its close box or Escape.
pub(super) fn follow(
    mut dialog: ResMut<Dialog>,
    (mut shown, mut stack): (ResMut<Shown>, ResMut<Stack>),
    online: Res<OnlineState>,
) {
    if !online.in_world() {
        dialog.draft = None;
    }
    if std::mem::take(&mut dialog.opening) && dialog.draft.is_some() {
        shown.open(WINDOW);
        stack.raise(WINDOW);
    } else if !shown.is_open(WINDOW) {
        dialog.draft = None;
    }
    if dialog.draft.is_none() {
        dialog.focus = false;
        if shown.is_open(WINDOW) {
            shown.close(WINDOW);
        }
    }
}

/// The dialog's buttons: a size, Cancel and Ok. Ok adds the label at the
/// player's feet or changes the one being edited.
fn buttons(
    clicks: Clicks<Control>,
    mut dialog: ResMut<Dialog>,
    mut view: ResMut<MapView>,
    (online, motion): (Res<OnlineState>, Res<MapMotion>),
    mut picker: ResMut<super::picker::Picker>,
) {
    for control in clicks.iter() {
        let Some(draft) = dialog.draft.as_mut() else {
            return;
        };
        match *control {
            Control::Size(size) => draft.size = size,
            Control::ChooseColor => picker.open(draft.color),
            Control::Cancel => dialog.draft = None,
            Control::Done => {
                let world = online.world();
                let at = world
                    .player()
                    .zip(motion.player(world))
                    .map(|(player, position)| feet(position, player.race, player.size));
                if let Some(draft) = dialog.draft.take() {
                    view.finish(draft, at);
                }
            }
        }
    }
}

/// A click in the text box gives it the keyboard; a click anywhere else
/// takes it back.
pub(super) fn focus(
    mouse: Res<ButtonInput<MouseButton>>,
    boxes: Query<&Interaction, With<TextBox>>,
    shown: Res<Shown>,
    mut dialog: ResMut<Dialog>,
    mut typing: ResMut<Typing>,
) {
    if dialog.draft.is_none() || !shown.displayed(WINDOW) {
        dialog.focus = false;
    } else if mouse.any_just_pressed([MouseButton::Left, MouseButton::Right]) {
        dialog.focus = boxes
            .iter()
            .any(|interaction| *interaction == Interaction::Pressed);
    }
    typing.set(Holder::MapLabel, dialog.focus);
    if dialog.focus {
        typing.composing = false;
        typing.set(Holder::Quantity, false);
        typing.set(Holder::MapSearch, false);
    }
}

/// Typing in the text box, while it has the keyboard; Enter or Escape
/// gives it back.
pub(super) fn keyboard(
    mut events: MessageReader<KeyboardInput>,
    mut dialog: ResMut<Dialog>,
    mut typing: ResMut<Typing>,
    keys: Res<ButtonInput<Key>>,
    clipboard: Option<ResMut<Clipboard>>,
    mut paste: Local<Option<ClipboardRead>>,
) {
    let dialog = &mut *dialog;
    let Some(draft) = dialog.draft.as_mut().filter(|_| dialog.focus) else {
        events.clear();
        *paste = None;
        return;
    };
    let typed: Vec<_> = events
        .read_with_id()
        .filter(|(_, id)| !typing.spell_search_captured(*id))
        .map(|(event, _)| event.clone())
        .collect();
    if let Some(finish) = search::edit_up_to(
        &mut draft.text,
        LONGEST,
        &typed,
        &keys,
        clipboard.map(ResMut::into_inner),
        &mut paste,
    ) {
        dialog.focus = false;
        typing.take_escape_if(finish == search::Finish::Escape);
    }
}

/// The text box's words, with a caret while it has the keyboard.
fn show(dialog: Res<Dialog>, mut words: Query<&mut Text, With<Words>>) {
    let Some(draft) = &dialog.draft else {
        return;
    };
    let mut wanted = draft.text.clone();
    if dialog.focus {
        wanted.push('|');
    }
    for mut text in &mut words {
        if text.0 != wanted {
            text.0.clone_from(&wanted);
        }
    }
}

/// Save Map's line: "%1 saved." with the zone's name (eqstr 12322).
fn say_saved(
    mut view: ResMut<MapView>,
    mut chat: ResMut<ChatState>,
    messages: Option<Res<crate::hud::messages::Messages>>,
) {
    let Some(zone) = view.saved.take() else {
        return;
    };
    let fallback = SAVED_WORDS.replace("%1", &zone);
    let line = messages.as_deref().map_or_else(
        || crate::chat::Said::own(fallback.as_str()),
        |messages| messages.said_or(SAVED, &[zone], &fallback),
    );
    chat.history.push(crate::chat::system_line(line));
}

/// Registers the label dialog's systems.
pub(super) fn install(app: &mut App) {
    app.add_systems(Update, focus.in_set(Keyboard::Claims(Holder::MapLabel)))
        .add_systems(Update, keyboard.in_set(Keyboard::Reads(Holder::MapLabel)))
        .add_systems(
            Update,
            (buttons, follow)
                .chain()
                .after(super::buttons)
                .in_set(crate::Slot::Buttons),
        )
        .add_systems(Update, (show, say_saved).in_set(crate::Slot::Fill));
}

/// The point a label added or moved by the player goes to: the player's
/// map x and y, and their feet, 0.625 × their size under their reported
/// height, as the program places it.
pub(crate) fn feet(position: eq_client_core::WorldPosition, race: u32, size: f32) -> [f32; 3] {
    let size = eq_client_core::size_or_default(race, size);
    [-position.x, -position.y, position.z - 0.625 * size]
}

/// Installed labels and extra layers can be selected but never edited.
pub(super) fn editable(label: &MapLabel) -> bool {
    matches!(label.layer, MapLayer::Local(0..=3))
}

impl MapView {
    fn map_for_edit(&mut self, index: usize) -> Option<&mut ZoneMap> {
        let map = self.zone.as_mut()?.1.as_mut()?;
        map.labels.get(index).is_some_and(editable).then_some(map)
    }

    /// The map to add a label to: the zone's, or an empty one for a zone
    /// the installation has no map for, so its labels can still be saved.
    fn map_or_new(&mut self) -> Option<&mut ZoneMap> {
        if self.load_failed {
            return None;
        }
        self.zone
            .as_mut()
            .map(|(_, map)| map.get_or_insert_with(ZoneMap::default))
    }

    /// The label within reach of this canvas point, if labels show: the
    /// first in the map's order, as the program searches its list.
    pub(super) fn label_at(&self, point: Vec2) -> Option<usize> {
        let projection = self.projection?;
        let (_, map) = self.zone.as_ref()?;
        let map = map.as_ref()?;
        label_at(
            map,
            projection,
            |layer| self.shows(map, layer),
            self.labels,
            point,
        )
    }

    /// A unique visible anchor where the ordinary first-hit rule picks
    /// the intended label, even if other labels are nearby.
    pub(crate) fn label_point(&self, canvas: Entity, name: &str) -> Option<Vec2> {
        let projection = self.projection?;
        let drawn = self.drawn.as_ref()?;
        if drawn.canvas != canvas || !drawn.labels || drawn.layers != self.layers {
            return None;
        }
        let map = self.zone.as_ref()?.1.as_ref()?;
        let mut matches = map.labels.iter().enumerate().filter_map(|(index, label)| {
            if label.text != name || !self.shows(map, label.layer) {
                return None;
            }
            let at = projection.place(Vec2::new(label.at[0], label.at[1]));
            Rect::from_corners(Vec2::ZERO, projection.size)
                .contains(at)
                .then_some((index, at))
        });
        let (index, at) = matches.next()?;
        (matches.next().is_none() && self.label_at(at) == Some(index)).then_some(at)
    }

    /// The selected label, while it still exists.
    pub(crate) fn selected_label(&self) -> Option<(usize, &MapLabel)> {
        let index = self.label?;
        let (_, map) = self.zone.as_ref()?;
        map.as_ref()?.labels.get(index).map(|label| (index, label))
    }

    /// Done on the label dialog: adds the label at `feet` on the layer being
    /// edited, or changes the one it was opened for.
    pub(crate) fn finish(&mut self, draft: Draft, feet: Option<[f32; 3]>) {
        let layer = MapLayer::Local(u32::from(self.editing));
        let Draft {
            target,
            text,
            size,
            color,
        } = draft;
        match target {
            Target::Add => {
                let Some(at) = feet else { return };
                let Some(map) = self.map_or_new() else { return };
                // The program puts a new label at the head of its list.
                map.labels.insert(
                    0,
                    MapLabel {
                        at,
                        color,
                        size,
                        text,
                        layer,
                    },
                );
                self.label = self.label.map(|index| index + 1);
            }
            Target::Edit(index) => {
                let Some(label) = self
                    .map_for_edit(index)
                    .and_then(|map| map.labels.get_mut(index))
                else {
                    return;
                };
                label.text = text;
                label.size = size;
                label.color = color;
            }
        }
        self.changed();
    }

    /// Move Label To Me: the selected label goes to `feet`.
    pub(crate) fn move_label(&mut self, feet: [f32; 3]) {
        let Some(index) = self.label else { return };
        let Some(label) = self
            .map_for_edit(index)
            .and_then(|map| map.labels.get_mut(index))
        else {
            return;
        };
        label.at = feet;
        self.changed();
    }

    /// Remove Label: the selected label is deleted, without asking.
    pub(crate) fn remove_label(&mut self) {
        let Some(index) = self.label else {
            return;
        };
        let Some(map) = self.map_for_edit(index) else {
            return;
        };
        map.labels.remove(index);
        self.label = None;
        self.changed();
    }

    /// Save Map: writes layers 1 to 3, and gives the zone's name for the
    /// line that follows. Preserve conventional save feedback. A failed
    /// player-layer write in pack mode stays dirty while this map is open.
    pub(crate) fn save(&mut self, eq_directory: Option<&std::path::Path>) -> Option<String> {
        if self.load_failed {
            return None;
        }
        let (zone, map) = self.zone.as_ref()?;
        let empty = ZoneMap::default();
        if let Some(folder) = eq_directory
            && let Err(error) = map.as_ref().unwrap_or(&empty).save(folder, zone)
        {
            warn!("Could not save the map of {zone}: {error}");
            if map.as_ref().is_some_and(|map| map.installed.is_some()) {
                return None;
            }
        }
        let mut letters = zone.chars();
        let named = letters
            .next()
            .map(|first| first.to_uppercase().chain(letters).collect())
            .unwrap_or_default();
        self.unsaved = false;
        Some(named)
    }

    /// A label changed: the picture is drawn again, and the map is saved
    /// before it is left.
    fn changed(&mut self) {
        self.drawn = None;
        self.unsaved = true;
    }
}

/// The first label of `map` drawn within reach of `point` on the canvas.
fn label_at(
    map: &ZoneMap,
    projection: Projection,
    layer_visible: impl Fn(MapLayer) -> bool,
    shown: bool,
    point: Vec2,
) -> Option<usize> {
    if !shown {
        return None;
    }
    map.labels.iter().position(|label| {
        layer_visible(label.layer)
            && projection
                .place(Vec2::new(label.at[0], label.at[1]))
                .distance(point)
                <= SELECT_REACH
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn label(x: f32, layer: u32, text: &str) -> MapLabel {
        MapLabel {
            at: [x, 0.0, 0.0],
            color: [1, 2, 3],
            size: 2,
            text: text.into(),
            layer: MapLayer::Local(layer),
        }
    }

    fn view(labels: Vec<MapLabel>) -> MapView {
        MapView {
            zone: Some((
                "qeynos2".into(),
                Some(ZoneMap {
                    labels,
                    ..ZoneMap::default()
                }),
            )),
            projection: Projection::new(
                (Vec2::splat(-100.0), Vec2::splat(100.0)),
                Vec2::splat(200.0),
                0,
                Vec2::ZERO,
            ),
            ..default()
        }
    }

    fn labels(view: &MapView) -> Vec<(String, [f32; 3], u32)> {
        view.zone
            .as_ref()
            .unwrap()
            .1
            .as_ref()
            .unwrap()
            .labels
            .iter()
            .map(|label| {
                (
                    label.text.clone(),
                    label.at,
                    match label.layer {
                        MapLayer::Local(n) => n,
                        MapLayer::Installed(_) => panic!("expected local label"),
                    },
                )
            })
            .collect()
    }

    #[test]
    fn sparse_labels_can_be_selected_but_never_edited_as_a_toolbar_layer() {
        let mut view = view(vec![label(0.0, 1, "Hidden"), label(0.0, 10, "Extra")]);
        view.layers = [false; 3];
        let point = view.projection.unwrap().place(Vec2::ZERO);
        view.label = view.label_at(point);
        assert_eq!(view.label, Some(1));
        let before = labels(&view);
        let mut draft = Draft::edit(1, view.selected_label().unwrap().1);
        draft.text = "Replacement".into();
        view.finish(draft, None);
        view.move_label([1.0; 3]);
        view.remove_label();
        assert_eq!(labels(&view), before);
        assert_eq!(view.label, Some(1));
        assert!(!view.unsaved);
        view.labels = false;
        assert_eq!(view.label_at(point), None);
    }

    #[test]
    fn a_click_selects_the_first_shown_label_within_three_pixels() {
        let mut view = view(vec![label(0.0, 2, "hidden"), label(0.0, 1, "shown")]);
        let projection = view.projection.unwrap();
        let at = projection.place(Vec2::ZERO);
        view.layers = [true, false, true];
        assert_eq!(view.label_at(at), Some(1));
        assert_eq!(view.label_at(at + Vec2::new(2.9, 0.0)), Some(1));
        assert_eq!(view.label_at(at + Vec2::new(3.2, 0.0)), None);
        view.layers = [true; 3];
        assert_eq!(view.label_at(at), Some(0));
        view.labels = false;
        assert_eq!(view.label_at(at), None);
    }

    #[test]
    fn add_edit_move_and_remove_change_only_what_the_original_changes() {
        let mut view = view(vec![label(5.0, 0, "Bank")]);
        view.editing = 2;
        view.label = Some(0);
        let mut draft = Draft::add();
        draft.text = "Camp spot".into();
        view.finish(draft, Some([1.0, 2.0, 3.0]));
        assert_eq!(
            labels(&view),
            [
                ("Camp spot".into(), [1.0, 2.0, 3.0], 2),
                ("Bank".into(), [5.0, 0.0, 0.0], 0)
            ]
        );
        // The selection follows its label down the list.
        assert_eq!(view.selected_label().unwrap().1.text, "Bank");
        assert!(view.unsaved && view.drawn.is_none());

        let mut draft = Draft::edit(1, view.selected_label().unwrap().1);
        assert_eq!((draft.size, draft.color), (2, [1, 2, 3]));
        draft.text = "Old bank".into();
        draft.size = 3;
        view.finish(draft, Some([9.0; 3]));
        let (_, edited) = view.selected_label().unwrap();
        assert_eq!(
            (edited.text.as_str(), edited.size, edited.at, edited.layer),
            ("Old bank", 3, [5.0, 0.0, 0.0], MapLayer::Local(0))
        );

        view.move_label([7.0, 8.0, 9.0]);
        assert_eq!(view.selected_label().unwrap().1.at, [7.0, 8.0, 9.0]);
        view.remove_label();
        assert_eq!(labels(&view).len(), 1);
        assert_eq!(view.label, None);
        // With nothing selected, Move and Remove do nothing.
        view.move_label([0.0; 3]);
        view.remove_label();
        assert_eq!(labels(&view), [("Camp spot".into(), [1.0, 2.0, 3.0], 2)]);
    }

    #[test]
    fn a_zone_without_a_map_gets_one_for_its_first_label_and_save_names_the_zone() {
        let mut view = view(Vec::new());
        view.zone.as_mut().unwrap().1 = None;
        view.finish(Draft::add(), Some([0.0; 3]));
        assert_eq!(labels(&view).len(), 1);
        assert_eq!(view.save(None).as_deref(), Some("Qeynos2"));
        assert!(!view.unsaved);
    }

    #[test]
    fn the_skins_label_dialog_buttons_and_size_radios() {
        assert_eq!(Control::of("ELW_LabelLargeButton"), Some(Control::Size(3)));
        assert_eq!(Control::of("ELW_LabelSmallButton"), Some(Control::Size(1)));
        assert_eq!(Control::of("ELW_DoneButton"), Some(Control::Done));
        assert_eq!(Control::of("ELW_LabelTextEditbox"), None);
        let mut dialog = Dialog::default();
        assert_eq!(dialog.checked(Control::Size(1)), Some(false));
        dialog.open(Draft::add());
        assert_eq!(dialog.checked(Control::Size(1)), Some(true));
        assert_eq!(dialog.checked(Control::Size(2)), Some(false));
        assert_eq!(dialog.checked(Control::Done), None);
        assert!(bind_box(WindowId::EditLabel, Some("ELW_LabelTextEditbox")));
        assert!(!bind_box(WindowId::Map, Some("ELW_LabelTextEditbox")));
    }

    #[test]
    fn ok_adds_the_label_at_the_players_feet_and_the_close_box_cancels() {
        use crate::{clicks::testing as click, online::testing};
        let mut app = App::new();
        click::install(&mut app);
        let mut online = OnlineState::new(true);
        let mut player = testing::player(7);
        player.position.x = 10.0;
        player.size = 6.0;
        testing::admit(&mut online, 1, player);
        app.insert_resource(online)
            .insert_resource(view(Vec::new()))
            .init_resource::<MapMotion>()
            .init_resource::<Shown>()
            .init_resource::<Stack>()
            .init_resource::<Dialog>()
            .init_resource::<super::super::picker::Picker>()
            .add_systems(Update, (buttons, follow).chain());
        let control =
            |app: &mut App, control| app.world_mut().spawn((control, Interaction::None)).id();
        let large = control(&mut app, Control::Size(3));
        let ok = control(&mut app, Control::Done);
        let mut draft = Draft::add();
        draft.text = "Camp".into();
        app.world_mut().resource_mut::<Dialog>().open(draft);
        app.update();
        assert!(app.world().resource::<Shown>().is_open(WINDOW));
        click::press(&mut app, Some(large));
        click::release(&mut app, Some(large));
        click::press(&mut app, Some(ok));
        click::release(&mut app, Some(ok));
        assert!(!app.world().resource::<Shown>().is_open(WINDOW));
        let view = app.world().resource::<MapView>();
        let map = view.zone.as_ref().unwrap().1.as_ref().unwrap();
        assert_eq!(map.labels.len(), 1);
        let label = map.labels[0].clone();
        assert_eq!(
            (label.text.as_str(), label.size, label.layer),
            ("Camp", 3, MapLayer::Local(1))
        );
        assert_eq!(label.at, [-10.0, 0.0, -3.75]);

        // Closed by its close box, the dialog changes nothing.
        app.world_mut()
            .resource_mut::<Dialog>()
            .open(Draft::edit(0, &label));
        app.update();
        app.world_mut().resource_mut::<Shown>().close(WINDOW);
        app.update();
        assert_eq!(app.world().resource::<Dialog>().draft, None);
        // Its Ok, clicked once the dialog is gone, does nothing.
        click::press(&mut app, Some(ok));
        click::release(&mut app, Some(ok));
        assert_eq!(
            labels(app.world().resource::<MapView>()),
            [("Camp".into(), [-10.0, 0.0, -3.75], 1)]
        );
    }

    #[test]
    fn a_label_goes_to_the_players_feet() {
        let position = eq_client_core::WorldPosition {
            x: 10.0,
            y: -20.0,
            z: 5.0,
            ..Default::default()
        };
        // A human of size 6: 0.625 × 6 under the reported height.
        assert_eq!(feet(position, 1, 6.0), [-10.0, 20.0, 5.0 - 3.75]);
    }
}
