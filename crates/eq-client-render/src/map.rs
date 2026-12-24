//! A local map on every server: installed map lines, the player and all
//! known entities. Entity inspection never sends a game command.
use crate::changes::SetField;
use crate::controls_base::Button;
mod controls;
mod entities;
pub(crate) mod find;
mod items;
mod labels;
mod landmarks;
mod motion;
mod navigation;
pub(crate) mod panel;
mod picker;
mod presentation;
#[cfg(test)]
mod preview;
mod target;
pub(crate) mod travel;
pub(crate) mod walk;
mod watch;
mod window;

pub(crate) use controls::{actions as control_actions, focus as search_focus};
pub(crate) use controls::{input as search_input, update as update_controls};
pub(crate) use entities::{finite as placeable, inspect, update as update_entities};
pub(crate) use items::update as update_items;
pub(crate) use labels::{
    Control as LabelControl, TextBox as LabelBox, Words as LabelWords, bind_box as label_box,
};
pub(crate) use landmarks::{
    Landmarks, actions as landmark_actions, draw as draw_landmarks, follow as follow_landmarks,
    present as present_landmarks,
};
pub(crate) use motion::{MapMotion, draw as draw_movement, sample as sample_movement};
pub(crate) use navigation::input as navigate;
pub(crate) use picker::{
    ChannelBox as PickerBox, ChannelWords as PickerWords, Control as PickerControl,
    Paint as PickerPaint, Picker, Preset as PickerPreset, channel_box as picker_box,
    slider as picker_slider,
};
pub(crate) use presentation::{
    Backdrop, OUTLINES_TOOLTIP, OutlineCheckbox, Presentation, actions as presentation_actions,
    persist as persist_presentation, update as present,
};
pub(crate) use target::{input as target_input, show as show_target};
pub(crate) use watch::{WatchState, alert as watch_alert, persist as persist_watches};
pub(crate) use window::ensure_window;
#[cfg(test)]
pub(crate) use {
    controls::{Control, chrome as control_chrome},
    entities::Action as MarkerAction,
};

use crate::online::OnlineState;
use bevy::{
    asset::RenderAssetUsages,
    prelude::*,
    render::render_resource::{Extent3d, TextureDimension, TextureFormat},
};
use eq_client_assets::maps::{MapLayer, ZoneMap};
use std::collections::BTreeSet;

/// Shared accent for tracked names on the map and in the scene.
pub(crate) const TRACKED_INK: Color = Color::srgb(1.0, 0.7, 0.1);

/// The skin's area the map draws in.
#[derive(Component)]
#[require(Button, crate::windows::pointer::TakesWheel)]
pub(crate) struct MapCanvas;

/// The arrow that shows where the player is and the way they face.
#[derive(Component)]
pub(crate) struct PlayerArrow;

/// How wide and tall the player's arrow is, in pixels.
const ARROW: u32 = 17;
/// Give the local player's facing arrow a modest lift in size and depth.
const OWN_ARROW_SIZE: f32 = 20.0;
const OWN_ARROW_DEPTH: i32 = 7;
/// The arrow's corners, pointing up: its point, a wing, the notch at its
/// back and the other wing. Longer than it is wide and notched at the back,
/// so the point cannot be mistaken once the arrow turns.
const DART: [(f32, f32); 4] = [(8.5, 1.0), (13.0, 15.5), (8.5, 12.0), (4.0, 15.5)];
/// The arrow's colour.
const ARROW_FILL: [u8; 4] = [180, 85, 245, 255];
/// The arrow's darker edge, which keeps it clear of the map's lines.
const ARROW_EDGE: [u8; 4] = [60, 10, 10, 255];

/// A label's words on the map.
#[derive(Component)]
pub(crate) struct LabelText;

pub use crate::script::{MapButton, MapControl};

/// What of the map's controls a node is, for [`is_control`].
pub(crate) type MapParts = (
    Option<&'static controls::Control>,
    Option<&'static controls::SearchBox>,
    Option<&'static entities::Action>,
    Has<target::TargetButton>,
    Option<&'static landmarks::Action>,
    Option<&'static presentation::Action>,
);

/// One node's [`MapParts`], as a query gives them.
pub(crate) type MapPartsOf<'a> = (
    Option<&'a controls::Control>,
    Option<&'a controls::SearchBox>,
    Option<&'a entities::Action>,
    bool,
    Option<&'a landmarks::Action>,
    Option<&'a presentation::Action>,
);

/// Whether a node with these parts is the control a script names.
pub(crate) fn is_control(
    named: MapControl,
    (control, search, marker, target, landmark, style): MapPartsOf<'_>,
) -> bool {
    use MapControl as Named;
    use controls::Control;
    use presentation::Action as Style;
    match named {
        Named::Search(landmark) => search.is_some_and(|search| {
            *search
                == if landmark {
                    controls::SearchBox::Landmark
                } else {
                    controls::SearchBox::Names
                }
        }),
        Named::ClearSearch => matches!(control, Some(Control::ClearSearch)),
        Named::Track => matches!(control, Some(Control::WatchQuery)),
        Named::TrackSelected => matches!(control, Some(Control::WatchSelected)),
        Named::WatchList => matches!(control, Some(Control::ToggleList)),
        Named::Pack(wanted) => {
            matches!(control, Some(Control::Pack { id, .. }) if id == wanted)
        }
        Named::RemoveWatch(wanted) => {
            matches!(control, Some(Control::Remove(name)) if name == wanted)
        }
        Named::Marker { id, .. } => {
            matches!(marker, Some(entities::Action::Select(marker)) if *marker == id)
        }
        Named::ClearInspector => matches!(marker, Some(entities::Action::Clear)),
        Named::Target => target,
        Named::Landmarks => matches!(landmark, Some(landmarks::Action::Toggle)),
        Named::SaveLandmark => matches!(landmark, Some(landmarks::Action::Save)),
        Named::RemoveLandmark => matches!(landmark, Some(landmarks::Action::Remove)),
        Named::Locate(wanted) => {
            matches!(landmark, Some(landmarks::Action::Locate(name)) if name == wanted)
        }
        Named::Less => matches!(style, Some(Style::Less)),
        Named::More => matches!(style, Some(Style::More)),
        Named::Style => matches!(style, Some(Style::Style)),
        Named::Lock => matches!(style, Some(Style::Lock)),
        Named::Outlines => matches!(style, Some(Style::Outlines)),
    }
}

/// A map button, on for a box that is checked and for the layer being edited.
fn bound(button: MapButton) -> crate::skinned::Bound {
    crate::skinned::Bound::carries(button).and(crate::skinned::Stands(|world, button| {
        let on = world
            .get::<MapButton>(button)
            .zip(world.get_resource::<MapView>())
            .and_then(|(button, view)| view.checked(*button));
        crate::skinned::Standing::on(on.unwrap_or(false))
    }))
}

/// The map toolbar action of a skin's button, by screen ID, in the map window.
pub(crate) fn button_for_screen(id: &str) -> Option<MapButton> {
    use MapButton as Button;
    Some(match id {
        "MVW_ZoomInButton" => Button::ZoomIn,
        "MVW_ZoomOutButton" => Button::ZoomOut,
        "MVW_PanUpButton" => Button::Pan(0, -1),
        "MVW_PanDownButton" => Button::Pan(0, 1),
        "MVW_PanLeftButton" => Button::Pan(-1, 0),
        "MVW_PanRightButton" => Button::Pan(1, 0),
        "MVW_PanResetButton" => Button::Nearby,
        "MVW_LabelsToggleButton" => Button::Labels,
        "MVW_Layer1Button" => Button::Layer(1),
        "MVW_Layer2Button" => Button::Layer(2),
        "MVW_Layer3Button" => Button::Layer(3),
        "MVW_ToolbarButton" => Button::Toolbar,
        "MVW_Layer1ActiveButton" => Button::ActiveLayer(1),
        "MVW_Layer2ActiveButton" => Button::ActiveLayer(2),
        "MVW_Layer3ActiveButton" => Button::ActiveLayer(3),
        "MTW_AddLabelButton" => Button::AddLabel,
        "MTW_EditLabelButton" => Button::EditLabel,
        "MTW_MoveLabelToMeButton" => Button::MoveLabelToMe,
        "MTW_RemoveLabelButton" => Button::RemoveLabel,
        "MTW_SaveMapButton" => Button::SaveMap,
        _ => return None,
    })
}

impl MapView {
    fn shows(&self, map: &ZoneMap, layer: MapLayer) -> bool {
        if !self.hidden_packs.is_empty()
            && let MapLayer::Installed(index) = layer
            && let Some(id) = map
                .installed
                .as_ref()
                .and_then(|rows| rows.get(index))
                .and_then(|row| row.pack.as_ref())
            && self.hidden_packs.contains(id)
        {
            return false;
        }
        map.layer_visible(layer, self.layers)
    }

    // The loader groups each selected pack's layers in selection order.
    // Neither the conventional fallback nor personal labels are a pack.
    fn pack_ids(&self) -> impl Iterator<Item = &str> {
        let mut previous = None;
        self.zone
            .as_ref()
            .and_then(|(_, map)| map.as_ref()?.installed.as_ref())
            .into_iter()
            .flatten()
            .filter_map(|layer| layer.pack.as_deref())
            .filter(move |&id| previous.replace(id) != Some(id))
    }

    fn toggle_pack(&mut self, id: &str) {
        if !self.pack_ids().any(|candidate| candidate == id) {
            return;
        }
        if !self.hidden_packs.remove(id) {
            self.hidden_packs.insert(id.to_owned());
        }
        if let Some((_, label)) = self.selected_label()
            && let Some((_, Some(map))) = &self.zone
            && !self.shows(map, label.layer)
        {
            self.label = None;
        }
        self.drawn = None;
    }

    /// A map of the 150 units around the zone's middle, `size` pixels wide,
    /// with this character pinned.
    #[cfg(test)]
    pub(crate) fn centred_for_test(
        world: &eq_client_core::world::ClientWorld,
        size: f32,
        pinned: u16,
    ) -> Self {
        let edge = Vec2::splat(75.0);
        Self {
            admission: world.session_id(),
            projection: Projection::new((-edge, edge), Vec2::splat(size), 0, Vec2::ZERO),
            selected: entities::entity(world, pinned).map(entities::Known::identity),
            ..default()
        }
    }

    #[cfg(test)]
    pub(crate) fn with_test_map(map: ZoneMap) -> Self {
        Self {
            zone: Some(("qeynos2".into(), Some(map))),
            ..default()
        }
    }

    /// Where the canvas shows these world coordinates, in its own pixels, if
    /// it does.
    pub(crate) fn spot_point(&self, [x, y]: [f32; 2]) -> Option<Vec2> {
        let projection = self.projection?;
        let at = projection.place(-Vec2::new(x, y));
        Rect::from_corners(Vec2::ZERO, projection.size)
            .contains(at)
            .then_some(at)
    }

    /// Whether a map button shows as on: a check box's state, or the
    /// active layer's radio button; None for a push button.
    pub(crate) const fn checked(&self, button: MapButton) -> Option<bool> {
        match button {
            MapButton::Labels => Some(self.labels),
            MapButton::Layer(layer @ 1..=3) => Some(self.layers[layer as usize - 1]),
            MapButton::ActiveLayer(layer) => Some(self.editing == layer),
            _ => None,
        }
    }
}

/// How much each zoom step enlarges the map.
const ZOOM_STEP: f32 = 1.5;
/// How far the view may zoom in or out, in steps.
const ZOOM_STEPS: i32 = 8;

/// The zone's map and how the player looks at it.
#[derive(Resource)]
pub(crate) struct MapView {
    /// The zone whose map is loaded, and its map if the installation has one.
    zone: Option<(String, Option<ZoneMap>)>,
    /// A refused pack must never redirect a later label save to conventional maps.
    load_failed: bool,
    /// Zone admission, so reconnecting to the same zone drops old selections.
    admission: Option<u64>,
    /// Stable extent chosen by Nearby or Fit all, independent of moving spawns.
    bounds: Option<(Vec2, Vec2)>,
    /// The transform actually used by the current canvas.
    projection: Option<Projection>,
    /// An entity pinned for inspection; scoped to this admission.
    selected: Option<entities::Identity>,
    /// A name substring; unmatched markers stay on the map but become subdued.
    query: String,
    /// Which of the map's text inputs last claimed keyboard focus.
    field: controls::SearchBox,
    /// Zoom steps from the whole map.
    zoom: i32,
    /// Where the view's centre is moved to, in map units.
    pan: Vec2,
    /// Whether labels show.
    labels: bool,
    /// Visibility switches last for this map load. Never change the selected
    /// sources or their label indices when hiding a pack.
    hidden_packs: BTreeSet<String>,
    /// Numbered toolbar switches apply across all visible packs.
    layers: [bool; 3],
    /// What was last drawn, so the picture is drawn again only on a change.
    drawn: Option<Drawn>,
    /// The label a click selected, by its index in the map's labels.
    label: Option<usize>,
    /// The layer, 1 to 3, that added labels go to.
    editing: u8,
    /// Whether a label changed since the map was loaded or saved.
    unsaved: bool,
    /// The zone named by the last save, for its line in chat.
    saved: Option<String>,
}

impl Default for MapView {
    fn default() -> Self {
        Self {
            zone: None,
            load_failed: false,
            admission: None,
            bounds: None,
            projection: None,
            selected: None,
            query: String::new(),
            field: controls::SearchBox::Names,
            zoom: 0,
            pan: Vec2::ZERO,
            labels: true,
            layers: [true; 3],
            hidden_packs: default(),
            drawn: None,
            label: None,
            editing: 1,
            unsaved: false,
            saved: None,
        }
    }
}

/// What a drawn picture shows.
#[derive(Clone, PartialEq)]
struct Drawn {
    canvas: Entity,
    zone: String,
    size: UVec2,
    zoom: i32,
    pan: Vec2,
    labels: bool,
    layers: [bool; 3],
    bounds: (Vec2, Vec2),
    inspecting: bool,
    plain: bool,
    /// The drawn find route's and walk's revisions.
    routes: [u64; 2],
    label: Option<usize>,
}

/// How map units reach the canvas: its scale and the map point at its
/// centre.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Projection {
    scale: f32,
    centre: Vec2,
    size: Vec2,
    offset: Vec2,
}

impl Projection {
    /// The whole map fits the canvas at zoom 0, with a margin, and each step
    /// enlarges it; panning moves the centre.
    fn new((min, max): (Vec2, Vec2), size: Vec2, zoom: i32, pan: Vec2) -> Option<Self> {
        if !min.is_finite() || !max.is_finite() || !size.is_finite() || size.min_element() <= 0.0 {
            return None;
        }
        let extent = (max - min).max(Vec2::splat(1.0));
        if !extent.is_finite() || !pan.is_finite() {
            return None;
        }
        let fit = (size.x / extent.x).min(size.y / extent.y) * 0.95;
        Some(Self {
            scale: fit * ZOOM_STEP.powi(zoom),
            centre: min + (max - min) / 2.0 + pan,
            size,
            offset: size / 2.0,
        })
    }

    /// Keep the fitted entities clear of search/legend and the pinned inspector.
    fn for_canvas(
        bounds: (Vec2, Vec2),
        size: Vec2,
        zoom: i32,
        pan: Vec2,
        inspecting: bool,
    ) -> Option<Self> {
        let top = 142.0_f32.min(size.y * 0.4);
        let bottom = if inspecting {
            96.0_f32.min(size.y * 0.3)
        } else {
            12.0
        };
        let inset = Vec2::new(10.0_f32.min(size.x * 0.1), top);
        let drawable = size - Vec2::new(inset.x * 2.0, top + bottom);
        let mut projection = Self::new(bounds, drawable, zoom, pan)?;
        projection.offset += inset;
        projection.size = size;
        Some(projection)
    }

    /// Where a map point falls on the canvas, in its pixels.
    fn place(self, point: Vec2) -> Vec2 {
        (point - self.centre) * self.scale + self.offset
    }

    /// The map point at a place on the canvas: [`Self::place`] undone.
    fn point(self, at: Vec2) -> Vec2 {
        (at - self.offset) / self.scale + self.centre
    }
}

/// Where the player is on the map: the world's x and y negated.
fn map_point(position: eq_client_core::WorldPosition) -> Vec2 {
    Vec2::new(-position.x, -position.y)
}

/// Loads geometry on admission and starts near the player. Remote server helpers
/// remain inspectable but cannot shrink the default view or rescale it mid-drag.
pub(crate) fn load(
    settings: Res<crate::ViewerSettings>,
    online: Res<OnlineState>,
    motion: Res<MapMotion>,
    mut view: ResMut<MapView>,
) {
    let world = online.world();
    let zone = world.zone();
    let directory = settings.0.eq_directory.as_deref();
    // The map being left is saved first when a label changed.
    let leaving = |view: &mut MapView| {
        let saved = view.unsaved.then(|| view.save(directory)).flatten();
        saved.or(view.saved.take())
    };
    if zone.is_empty() {
        if view.zone.is_some() {
            let saved = leaving(&mut view);
            *view = MapView { saved, ..default() };
        }
        return;
    }
    if view.admission != world.session_id()
        || view.zone.as_ref().is_none_or(|(loaded, _)| loaded != zone)
    {
        let saved = leaving(&mut view);
        let (map, load_failed) = match directory {
            Some(root) => match ZoneMap::load_with_packs(root, zone, &settings.0.map_packs) {
                Ok(map) => (map, false),
                Err(error) => {
                    warn!("Could not load map for {zone}: {error}");
                    (None, true)
                }
            },
            None => (None, !settings.0.map_packs.is_empty()),
        };
        *view = MapView {
            zone: Some((zone.to_owned(), map)),
            load_failed,
            admission: world.session_id(),
            saved,
            ..default()
        };
    }
    if view.bounds.is_none() {
        view.bounds = motion
            .player(world)
            .map(|position| nearby_bounds(map_point(position)));
    }
}

/// A 1,200-unit neighborhood is readable without depending on zone size.
fn nearby_bounds(centre: Vec2) -> (Vec2, Vec2) {
    (centre - Vec2::splat(600.0), centre + Vec2::splat(600.0))
}

/// Finite map bounds, in the same coordinate frame as entity markers.
fn map_bounds(map: &ZoneMap) -> Option<(Vec2, Vec2)> {
    map.bounds()
        .map(|(min, max)| (Vec2::from(min), Vec2::from(max)))
        .filter(|(min, max)| min.is_finite() && max.is_finite())
}

/// Expand with breathing room so an NPC walking at the edge does not
/// rescale the map every frame. Invalid coordinates never affect the view.
fn expand(bounds: &mut Option<(Vec2, Vec2)>, point: Vec2) {
    if !point.is_finite() {
        return;
    }
    let margin = Vec2::splat(64.0);
    match bounds {
        Some((min, max)) => {
            if point.cmplt(*min).any() || point.cmpgt(*max).any() {
                *min = min.min(point - margin);
                *max = max.max(point + margin);
            }
        }
        None => *bounds = Some((point - margin, point + margin)),
    }
}

/// Carries out the toolbar's buttons.
pub(crate) fn buttons(
    mut view: ResMut<MapView>,
    (online, settings): (Res<OnlineState>, Res<crate::ViewerSettings>),
    (motion, landmarks): (Res<MapMotion>, Res<Landmarks>),
    mut dialog: ResMut<labels::Dialog>,
    (mut shown, mut stack): (ResMut<crate::windows::Shown>, ResMut<crate::windows::Stack>),
    buttons: crate::clicks::Clicks<MapButton>,
    canvases: Query<&ComputedNode, With<MapCanvas>>,
) {
    let feet = || {
        let world = online.world();
        let player = world.player()?;
        let position = motion.player(world)?;
        Some(labels::feet(position, player.race, player.size))
    };
    let size = canvases
        .iter()
        .next()
        .map_or(Vec2::new(472.0, 360.0), |node| {
            node.size() * node.inverse_scale_factor()
        });
    for button in buttons.iter() {
        let scale = view
            .bounds
            .and_then(|bounds| {
                Projection::for_canvas(bounds, size, view.zoom, view.pan, view.selected.is_some())
            })
            .map_or(1.0, |projection| projection.scale);
        match *button {
            MapButton::ZoomIn => view.zoom = (view.zoom + 1).min(ZOOM_STEPS),
            MapButton::ZoomOut => view.zoom = (view.zoom - 1).max(-ZOOM_STEPS),
            MapButton::Pan(x, y) => {
                view.pan += Vec2::new(f32::from(x), f32::from(y)) * size / 4.0 / scale;
            }
            MapButton::Reset => {
                view.zoom = 0;
                view.pan = Vec2::ZERO;
                view.bounds = view
                    .zone
                    .as_ref()
                    .and_then(|(_, map)| map.as_ref())
                    .and_then(map_bounds);
                for position in motion.player(online.world()).into_iter().chain(
                    online
                        .world()
                        .spawns()
                        .values()
                        .map(|spawn| spawn.state.position),
                ) {
                    expand(&mut view.bounds, map_point(position));
                }
                for point in landmarks.points() {
                    expand(&mut view.bounds, point);
                }
            }
            MapButton::Nearby => {
                view.zoom = 0;
                view.pan = Vec2::ZERO;
                view.bounds = motion
                    .player(online.world())
                    .map(|position| nearby_bounds(map_point(position)));
            }
            MapButton::Labels => view.labels = !view.labels,
            MapButton::Layer(layer) => {
                if let Some(shows) = view.layers.get_mut(usize::from(layer.saturating_sub(1))) {
                    *shows = !*shows;
                }
            }
            // It only opens the toolbar (eqgame.exe 0x536a97 calls its
            // Show); the toolbar's close box closes it.
            MapButton::Toolbar => {
                shown.open(crate::windows::WindowId::MapToolbar);
                stack.raise(crate::windows::WindowId::MapToolbar);
            }
            MapButton::ActiveLayer(layer) => {
                if (1..=3).contains(&layer) {
                    view.editing = layer;
                }
            }
            MapButton::AddLabel => {
                if view.zone.is_some() && !view.load_failed {
                    dialog.open(labels::Draft::add());
                }
            }
            MapButton::EditLabel => {
                if let Some((index, label)) = view.selected_label()
                    && labels::editable(label)
                {
                    dialog.open(labels::Draft::edit(index, label));
                }
            }
            MapButton::MoveLabelToMe => {
                if let Some(feet) = feet() {
                    view.move_label(feet);
                }
            }
            MapButton::RemoveLabel => view.remove_label(),
            MapButton::SaveMap => {
                view.saved = view.save(settings.0.eq_directory.as_deref());
            }
        }
    }
}

/// What draws a way over the map: `/find`, and a walk.
type Ways<'w> = (Option<Res<'w, find::Guide>>, Option<Res<'w, walk::MapWalk>>);

/// The ways to draw, each with the count of its changes.
fn routes<'a>((guide, walk): &'a Ways) -> ([u64; 2], [&'a [Vec2]; 2]) {
    let (found, find) = guide
        .as_deref()
        .map_or((0, &[][..]), |guide| (guide.revision(), guide.points()));
    let (walked, walk) = walk
        .as_deref()
        .map_or((0, &[][..]), |walk| (walk.revision(), walk.points()));
    ([found, walked], [find, walk])
}

/// Draws the map in its canvas when what it shows changes, its labels with
/// it, and keeps the player's arrow where the player is, facing their way.
pub(crate) fn draw(
    mut commands: Commands,
    (online, motion, presentation, ways): (
        Res<OnlineState>,
        Res<MapMotion>,
        Res<Presentation>,
        Ways,
    ),
    mut view: ResMut<MapView>,
    mut images: ResMut<Assets<Image>>,
    mut canvases: Query<(Entity, &ComputedNode, &mut ImageNode), With<MapCanvas>>,
    mut arrows: Query<(&mut Node, &mut UiTransform, &mut Visibility), With<PlayerArrow>>,
    labels: Query<Entity, With<LabelText>>,
) {
    let Ok((canvas, node, mut image)) = canvases.single_mut() else {
        view.drawn = None;
        view.projection = None;
        return;
    };
    let size = node.size() * node.inverse_scale_factor();
    if size.x < 1.0 || size.y < 1.0 {
        view.projection = None;
        return;
    }
    let bounds = view
        .bounds
        .unwrap_or((Vec2::splat(-64.0), Vec2::splat(64.0)));
    let Some(projection) =
        Projection::for_canvas(bounds, size, view.zoom, view.pan, view.selected.is_some())
    else {
        view.projection = None;
        return;
    };
    view.projection = Some(projection);
    let empty = ZoneMap::default();
    let (zone, map) = view.zone.as_ref().map_or(("", &empty), |(zone, map)| {
        (zone.as_str(), map.as_ref().unwrap_or(&empty))
    });
    let (revisions, routes) = routes(&ways);
    let wanted = Drawn {
        canvas,
        zone: zone.to_owned(),
        size: size.as_uvec2(),
        zoom: view.zoom,
        pan: view.pan,
        labels: view.labels,
        layers: view.layers,
        bounds,
        inspecting: view.selected.is_some(),
        plain: presentation.plain(),
        routes: revisions,
        label: view.label,
    };
    if view.drawn.as_ref() != Some(&wanted) {
        image.image = images.add(picture(
            map,
            projection,
            |layer| view.shows(map, layer),
            wanted.size,
            wanted.plain,
            routes,
        ));
        for label in &labels {
            commands.entity(label).despawn();
        }
        if view.labels {
            draw_labels(
                &mut commands,
                canvas,
                map,
                (projection, |layer| view.shows(map, layer), view.label),
                wanted.plain,
            );
        }
        view.drawn = Some(wanted);
    }
    // The player's arrow, which only exists once the canvas has its first
    // picture.
    let player = motion.player(online.world());
    if arrows.is_empty() {
        commands.entity(canvas).with_child((
            PlayerArrow,
            bevy::ui::FocusPolicy::Pass,
            ImageNode::new(images.add(arrow())),
            // Above every entity and label, below the canvas's controls.
            ZIndex(OWN_ARROW_DEPTH),
            Node {
                position_type: PositionType::Absolute,
                width: px(OWN_ARROW_SIZE),
                height: px(OWN_ARROW_SIZE),
                ..default()
            },
            UiTransform::default(),
            Visibility::Hidden,
        ));
        return;
    }
    for (mut arrow, mut transform, mut visibility) in &mut arrows {
        let at = player.map(|position| (projection.place(map_point(position)), position.heading));
        let wanted = match at {
            Some((at, heading))
                if heading.is_finite() && at.cmpge(Vec2::ZERO).all() && at.cmple(size).all() =>
            {
                let corner = at - Vec2::splat(OWN_ARROW_SIZE / 2.0);
                arrow.set_field(|arrow| &mut arrow.left, px(corner.x));
                arrow.set_field(|arrow| &mut arrow.top, px(corner.y));
                let rotation = facing(heading);
                if transform.rotation != rotation {
                    transform.rotation = rotation;
                }
                Visibility::Inherited
            }
            _ => Visibility::Hidden,
        };
        visibility.set_if_neq(wanted);
    }
}

/// Rebuild local geometry labels only when the map image changes.
fn draw_labels(
    commands: &mut Commands,
    canvas: Entity,
    map: &ZoneMap,
    (projection, shows, selected): (Projection, impl Fn(MapLayer) -> bool, Option<usize>),
    plain: bool,
) {
    commands.entity(canvas).with_children(|canvas| {
        for (index, label) in map.labels.iter().enumerate() {
            if !shows(label.layer) {
                continue;
            }
            let at = projection.place(Vec2::new(label.at[0], label.at[1]));
            if !at.is_finite() || at.cmplt(Vec2::ZERO).any() || at.cmpgt(projection.size).any() {
                continue;
            }
            let [r, g, b] = presentation::ink(label.color, plain);
            // The three sizes the label dialog offers. Which fonts the
            // program draws them in is unread.
            let size = match label.size {
                0 | 1 => crate::theme::Size::Small,
                2 => crate::theme::Size::Label,
                _ => crate::theme::Size::Heading,
            };
            // The selected label is backed so the player sees which one the
            // toolbar's buttons act on; how the program marks it is unread.
            let backing = if selected == Some(index) {
                Color::srgba(1.0, 0.85, 0.3, 0.7)
            } else {
                Color::NONE
            };
            canvas.spawn((
                LabelText,
                Text::new(label.text.clone()),
                crate::theme::font(size),
                TextColor(Color::srgb_u8(r, g, b)),
                BackgroundColor(backing),
                bevy::ui::FocusPolicy::Pass,
                Node {
                    position_type: PositionType::Absolute,
                    left: px(at.x + 2.0),
                    top: px(at.y - 6.0),
                    ..default()
                },
            ));
        }
    });
}

/// How far the arrow, drawn pointing north, turns for a heading. EQ headings
/// run 0 to 512 from north towards the west; on the map, north is up and
/// the west to the left, and the UI turns clockwise for a positive angle.
fn facing(heading: f32) -> Rot2 {
    Rot2::radians(-heading.rem_euclid(512.0) / 512.0 * std::f32::consts::TAU)
}

/// Whether a point lies inside the arrow's outline.
fn in_dart(x: f32, y: f32) -> bool {
    let mut inside = false;
    for (index, &(ax, ay)) in DART.iter().enumerate() {
        let (bx, by) = DART[(index + 1) % DART.len()];
        if (ay > y) != (by > y) && x < ax + (y - ay) / (by - ay) * (bx - ax) {
            inside = !inside;
        }
    }
    inside
}

/// The player's arrow: a purple dart pointing up, edged dark, on a clear
/// background.
fn arrow() -> Image {
    arrow_picture(ARROW_FILL, ARROW_EDGE)
}

/// One shared facing silhouette; remote players tint a white copy per entity.
#[allow(clippy::cast_precision_loss)] // A few pixels.
fn arrow_picture(fill: [u8; 4], edge: [u8; 4]) -> Image {
    let filled = |x: u32, y: u32| in_dart(x as f32 + 0.5, y as f32 + 0.5);
    let mut pixels = vec![0u8; (ARROW * ARROW * 4) as usize];
    for y in 0..ARROW {
        for x in 0..ARROW {
            let color = if filled(x, y) {
                fill
            } else if (y.saturating_sub(1)..=(y + 1).min(ARROW - 1)).any(|near| {
                (x.saturating_sub(1)..=(x + 1).min(ARROW - 1)).any(|across| filled(across, near))
            }) {
                edge
            } else {
                continue;
            };
            let at = ((y * ARROW + x) * 4) as usize;
            pixels[at..at + 4].copy_from_slice(&color);
        }
    }
    Image::new(
        Extent3d {
            width: ARROW,
            height: ARROW,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        pixels,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    )
}

/// The map's lines drawn into a picture of the canvas's size, on a clear
/// background so the skin's parchment shows through.
fn picture(
    map: &ZoneMap,
    projection: Projection,
    shows: impl Fn(MapLayer) -> bool,
    size: UVec2,
    plain: bool,
    routes: [&[Vec2]; 2],
) -> Image {
    let (width, height) = (size.x.max(1), size.y.max(1));
    let mut pixels = vec![0u8; (width * height * 4) as usize];
    for line in &map.lines {
        if !shows(line.layer) {
            continue;
        }
        let from = projection.place(Vec2::new(line.from[0], line.from[1]));
        let to = projection.place(Vec2::new(line.to[0], line.to[1]));
        let [r, g, b] = presentation::ink(line.color, plain);
        stroke(&mut pixels, (width, height), from, to, [r, g, b, 255]);
    }
    for pair in routes.into_iter().flat_map(|route| route.windows(2)) {
        let from = projection.place(pair[0]);
        let to = projection.place(pair[1]);
        stroke(&mut pixels, (width, height), from, to, [199, 126, 24, 255]);
        stroke(
            &mut pixels,
            (width, height),
            from + Vec2::ONE,
            to + Vec2::ONE,
            [255, 218, 75, 255],
        );
    }
    Image::new(
        Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        pixels,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    )
}

/// One line, a pixel wide, cut to the picture.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss
)] // Bounded first, and steps are few.
fn stroke(pixels: &mut [u8], (width, height): (u32, u32), from: Vec2, to: Vec2, color: [u8; 4]) {
    let steps = (to - from).abs().max_element().ceil().min(4096.0) as u32;
    for step in 0..=steps {
        let t = if steps == 0 {
            0.0
        } else {
            step as f32 / steps as f32
        };
        let point = from.lerp(to, t);
        if point.x < 0.0 || point.y < 0.0 {
            continue;
        }
        let (x, y) = (point.x as u32, point.y as u32);
        if x >= width || y >= height {
            continue;
        }
        let at = ((y * width + x) * 4) as usize;
        pixels[at..at + 4].copy_from_slice(&color);
    }
}

/// The map's state, without its systems.
pub(crate) fn state(app: &mut App) {
    app.init_resource::<MapView>()
        .init_resource::<Presentation>()
        .init_resource::<WatchState>()
        .init_resource::<MapMotion>()
        .init_resource::<find::Guide>()
        .init_resource::<walk::MapWalk>()
        .init_resource::<Landmarks>()
        .init_resource::<panel::OpenPanel>()
        .init_resource::<travel::Travel>()
        .init_resource::<labels::Dialog>();
}

/// Registers the map window: its buttons, what it loads and saves before its
/// frame is drawn, and its drawing. The search box's typing, the keys that
/// move the map and the window's own frame follow named systems, so they
/// keep their places in the frame's listing.
pub(crate) struct MapPlugin;

impl Plugin for MapPlugin {
    fn build(&self, app: &mut App) {
        labels::install(app);
        picker::install(app);
        app.add_systems(
            Update,
            (
                (
                    buttons,
                    presentation_actions,
                    inspect,
                    control_actions,
                    landmark_actions,
                    target_input,
                    walk::actions,
                    travel::actions,
                    walk::pick,
                )
                    .chain()
                    .in_set(crate::Slot::Buttons),
                (
                    (sample_movement, load).chain(),
                    (persist_watches, watch_alert).chain(),
                    persist_presentation,
                    find::update,
                    walk::update,
                )
                    .in_set(crate::Slot::Opening),
                (
                    draw,
                    find::present,
                    draw_landmarks,
                    update_entities,
                    update_items,
                    draw_movement,
                    update_controls,
                    show_target,
                    present,
                    present_landmarks,
                    travel::present,
                    walk::present,
                )
                    .chain()
                    .in_set(crate::Slot::Fill),
            ),
        );
    }
}

/// How the map and its toolbar bind their skins' buttons. The toolbar's
/// line tools, Auto Map and clearing buttons are not built yet.
pub(crate) struct Skin;

impl crate::skinned::SkinWindow for Skin {
    fn resizing(&self) -> Option<crate::skinned::Resizing> {
        Some(crate::skinned::Resizing::Free(Vec2::new(400.0, 340.0)))
    }

    fn always_drawn(&self) -> bool {
        true
    }

    fn backdrop(&self, backdrop: &mut bevy::ecs::system::EntityCommands<'_>) {
        backdrop.insert(Backdrop::Artwork);
    }

    fn picture(&self, _id: Option<&str>, picture: &mut bevy::ecs::system::EntityCommands<'_>) {
        picture.insert(Backdrop::Artwork);
    }

    /// The map draws in its render area, over the skin's parchment.
    fn draws_in(&self, view: &str) -> bool {
        view == "MVW_MapRenderArea"
    }

    fn canvas(&self, canvas: &mut bevy::ecs::system::EntityCommands<'_>) {
        canvas.insert(MapCanvas);
    }

    fn stretches_pages(&self) -> bool {
        true
    }

    fn button(&self, id: &str, _owner: crate::windows::WindowId) -> Option<crate::skinned::Bound> {
        button_for_screen(id).map(bound)
    }
}

/// How the map's toolbar binds its skin: its buttons are the map's.
pub(crate) struct ToolbarSkin;

impl crate::skinned::SkinWindow for ToolbarSkin {
    fn button(&self, id: &str, _owner: crate::windows::WindowId) -> Option<crate::skinned::Bound> {
        button_for_screen(id).map(bound)
    }
}

/// How the map's label dialog binds its skin's buttons.
pub(crate) struct LabelSkin;

impl crate::skinned::SkinWindow for LabelSkin {
    fn text_box(
        &self,
        id: Option<&str>,
        owner: crate::windows::WindowId,
        boxed: &mut bevy::ecs::system::EntityCommands<'_>,
    ) {
        if label_box(owner, id) {
            boxed.insert((Button, LabelBox));
        }
    }
    fn text_words(
        &self,
        id: Option<&str>,
        _owner: crate::windows::WindowId,
        words: &mut bevy::ecs::system::EntityCommands<'_>,
    ) {
        if id == Some("ELW_LabelTextEditbox") {
            words.insert(LabelWords);
        }
    }

    fn button(&self, id: &str, _owner: crate::windows::WindowId) -> Option<crate::skinned::Bound> {
        LabelControl::of(id).map(crate::skinned::Bound::carries)
    }
}

/// How the colour picker binds its skin's buttons: a preset keeps the
/// colour the skin gives it, and a preset or the swatch is painted inside.
pub(crate) struct PickerSkin;

impl crate::skinned::SkinWindow for PickerSkin {
    fn text_box(
        &self,
        id: Option<&str>,
        owner: crate::windows::WindowId,
        boxed: &mut bevy::ecs::system::EntityCommands<'_>,
    ) {
        if let Some(channel) = picker_box(owner, id) {
            boxed.insert((Button, PickerBox(channel)));
        }
    }
    fn text_words(
        &self,
        id: Option<&str>,
        owner: crate::windows::WindowId,
        words: &mut bevy::ecs::system::EntityCommands<'_>,
    ) {
        if let Some(channel) = picker_box(owner, id) {
            words.insert(PickerWords(channel));
        }
    }

    fn slider(&self, id: &str, owner: crate::windows::WindowId) -> Option<crate::skinned::Sets> {
        picker_slider(owner, id)
            .map(|channel| crate::skinned::Sets::carries(picker::ChannelSlider(channel)))
    }

    fn button(&self, id: &str, _owner: crate::windows::WindowId) -> Option<crate::skinned::Bound> {
        use crate::skinned::{Bound, SkinButton, at};
        let control = PickerControl::of(id)?;
        let bound = Bound::new(control, move |drawn, site| {
            if let PickerControl::Preset(_) = control {
                let [r, g, b] = site.button.text_color.unwrap_or([0, 0, 0]);
                drawn.insert(PickerPreset([r, g, b]));
            }
            drawn.insert((Button, control, SkinButton(site.button.look.clone())));
        });
        Some(
            if matches!(control, PickerControl::Preset(_) | PickerControl::Swatch) {
                bound.inside(move |inner, site, _| {
                    let [r, g, b] = site.button.text_color.unwrap_or([0, 0, 0]);
                    inner.spawn((
                        PickerPaint(control),
                        BackgroundColor(Color::srgb_u8(r, g, b)),
                        bevy::ui::FocusPolicy::Pass,
                        at(
                            2.0,
                            2.0,
                            (site.area.width - 4.0).max(0.0),
                            (site.area.height - 4.0).max(0.0),
                        ),
                    ));
                })
            } else {
                bound
            },
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eq_client_assets::maps::MapLine;

    fn square() -> ZoneMap {
        let line = |from: [f32; 3], to: [f32; 3], layer| MapLine {
            from,
            to,
            color: [0, 0, 0],
            layer: eq_client_assets::maps::MapLayer::Local(layer),
        };
        ZoneMap {
            lines: vec![
                line([-100.0, -50.0, 0.0], [100.0, -50.0, 0.0], 0),
                line([100.0, 50.0, 0.0], [-100.0, 50.0, 0.0], 2),
            ],
            labels: Vec::new(),
            ..ZoneMap::default()
        }
    }

    fn geometry_scene(
        root: &std::path::Path,
        capabilities: Vec<eq_client_core::Capability>,
        choices: Vec<eq_client_core::Capability>,
    ) -> (App, Entity) {
        use crate::online::testing as session;
        use eq_client_core::WorldEvent;
        let mut online = OnlineState::new(true);
        session::news(
            &mut online,
            [WorldEvent::Entered {
                capabilities,
                choices,
                session_id: 1,
                zone: "gfaydark".into(),
                player: Box::new(session::player(1)),
                far_clip: None,
                server: eq_client_core::server_rules::Server::EqEmu,
                zone_id: 54,
            }],
        );
        let mut app = App::new();
        app.insert_resource(online)
            .init_resource::<crate::ViewerSettings>()
            .init_resource::<Assets<Image>>()
            .init_resource::<MapView>()
            .init_resource::<MapMotion>()
            .init_resource::<Presentation>()
            .add_systems(Update, (load, draw).chain());
        app.world_mut()
            .resource_mut::<crate::ViewerSettings>()
            .0
            .eq_directory = Some(root.to_owned());
        let canvas = app
            .world_mut()
            .spawn((
                MapCanvas,
                ImageNode::default(),
                ComputedNode {
                    size: Vec2::splat(500.0),
                    ..default()
                },
            ))
            .id();

        (app, canvas)
    }

    fn pack_scene(root: &std::path::Path, ids: &[&str]) -> (App, Entity) {
        let (mut app, canvas) = geometry_scene(root, Vec::new(), Vec::new());
        app.world_mut()
            .resource_mut::<crate::ViewerSettings>()
            .0
            .map_packs = ids.iter().map(|id| (*id).to_owned()).collect();
        app.update();
        (app, canvas)
    }

    fn has_ink(app: &App, canvas: Entity, color: [u8; 4]) -> bool {
        let world = app.world();
        let image = &world.get::<ImageNode>(canvas).unwrap().image;
        world
            .resource::<Assets<Image>>()
            .get(image)
            .unwrap()
            .data
            .as_ref()
            .unwrap()
            .as_chunks::<4>()
            .0
            .contains(&color)
    }

    fn pack_root() -> std::path::PathBuf {
        for counter in 0.. {
            let root = std::env::temp_dir()
                .join(format!("map-selection-{}-{counter}", std::process::id()));
            match std::fs::create_dir(&root) {
                Ok(()) => return root,
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(error) => panic!("{error}"),
            }
        }
        unreachable!()
    }

    fn visible_labels(app: &mut App) -> BTreeSet<String> {
        let world = app.world_mut();
        world
            .query_filtered::<&Text, With<LabelText>>()
            .iter(world)
            .map(|text| text.0.clone())
            .collect()
    }

    fn pack_button(app: &mut App, caption: &str) -> Entity {
        let world = app.world_mut();
        let matches: Vec<_> = world
            .query_filtered::<(Entity, &Text), With<Button>>()
            .iter(world)
            .filter(|(_, text)| text.0 == caption)
            .map(|(entity, _)| entity)
            .collect();
        assert_eq!(matches.len(), 1, "expected one {caption} control");
        matches[0]
    }

    fn pack_controls(app: &mut App) {
        crate::clicks::testing::install(app);
        app.init_resource::<WatchState>()
            .init_resource::<Landmarks>()
            .init_resource::<panel::OpenPanel>()
            .init_resource::<crate::keys::Typing>()
            .add_systems(Update, control_actions.before(load))
            .add_systems(Update, update_controls.after(draw));
        app.world_mut()
            .commands()
            .spawn(Node::default())
            .with_children(controls::chrome);
        app.world_mut().flush();
        app.update();
        let world = app.world_mut();
        let toggle = world
            .query::<(Entity, &controls::Control)>()
            .iter(world)
            .find(|(_, c)| matches!(c, controls::Control::ToggleList))
            .unwrap()
            .0;
        crate::clicks::testing::click(app, toggle);
        assert!(
            app.world()
                .resource::<panel::OpenPanel>()
                .is(panel::Panel::Tracked)
        );
    }

    #[test]
    fn pack_visibility_switches_redraw_lines_and_repick_overlaps_without_editing_files() {
        use crate::clicks::testing::{click, press, release};
        use std::fs;
        let root = pack_root();
        let maps = root.join("maps");
        for (id, color) in [("Atlas", 17), ("Trails", 65)] {
            let pack = maps.join("packs").join(id);
            fs::create_dir_all(&pack).unwrap();
            fs::write(
                pack.join("gfaydark_1.txt"),
                format!("L -100,0,0,100,0,0,{color},45,93\nP 0,0,0,1,2,3,1,{id}"),
            )
            .unwrap();
        }
        fs::write(
            maps.join("packs/Atlas/gfaydark_10.txt"),
            "L -100,100,0,100,100,0,75,45,93\nP 0,100,0,1,2,3,1,Extra",
        )
        .unwrap();
        fs::write(
            maps.join("packs/Trails/gfaydark.txt"),
            "P 0,-100,0,1,2,3,1,Base",
        )
        .unwrap();
        fs::create_dir_all(maps.join("player")).unwrap();
        let file = maps.join("player/gfaydark_2.txt");
        let personal = "P 100,0,0,1,2,3,1,Mine";
        fs::write(&file, personal).unwrap();
        let (mut app, canvas) = pack_scene(&root, &["Atlas", "Trails"]);
        pack_controls(&mut app);
        let point = {
            let mut view = app.world_mut().resource_mut::<MapView>();
            let point = view.label_point(canvas, "Atlas").unwrap();
            view.label = view.label_at(point);
            point
        };
        let hide = pack_button(&mut app, "Hide Atlas");
        press(&mut app, Some(hide));
        assert!(has_ink(&app, canvas, [75, 45, 93, 255]));
        release(&mut app, Some(hide));
        assert_eq!(
            visible_labels(&mut app),
            BTreeSet::from(["Base".into(), "Trails".into(), "Mine".into()])
        );
        assert!(!has_ink(&app, canvas, [75, 45, 93, 255]));
        assert!(has_ink(&app, canvas, [65, 45, 93, 255]));
        let view = app.world().resource::<MapView>();
        assert!(view.selected_label().is_none());
        assert_eq!(view.label_point(canvas, "Trails"), Some(point));
        assert_eq!(view.label_point(canvas, "Atlas"), None);
        assert_eq!(view.label_point(canvas, "Extra"), None);
        let hide = pack_button(&mut app, "Hide Trails");
        click(&mut app, hide);
        assert_eq!(visible_labels(&mut app), BTreeSet::from(["Mine".into()]));
        let view = app.world().resource::<MapView>();
        assert_eq!(view.label_at(point), None);
        assert_eq!(view.label_point(canvas, "Base"), None);
        assert!(view.label_point(canvas, "Mine").is_some());
        assert!(!has_ink(&app, canvas, [65, 45, 93, 255]));
        let show = pack_button(&mut app, "Show Atlas");
        click(&mut app, show);
        assert!(has_ink(&app, canvas, [17, 45, 93, 255]));
        assert!(has_ink(&app, canvas, [75, 45, 93, 255]));
        app.world_mut().resource_mut::<MapView>().layers[0] = false;
        let show = pack_button(&mut app, "Show Trails");
        click(&mut app, show);
        assert!(!has_ink(&app, canvas, [65, 45, 93, 255]));
        let view = app.world().resource::<MapView>();
        assert_eq!(view.label_at(point), None);
        assert!(view.label_point(canvas, "Base").is_some());
        assert!(!view.unsaved);
        assert_eq!(fs::read_to_string(file).unwrap(), personal);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn pack_visibility_does_not_turn_fallback_maps_into_named_packs() {
        use std::fs;
        let root = pack_root();
        let maps = root.join("maps");
        fs::create_dir_all(maps.join("packs/Elsewhere")).unwrap();
        fs::write(maps.join("gfaydark_8.txt"), "P 0,0,0,1,2,3,1,Local").unwrap();
        for ids in [&["Elsewhere"][..], &[]] {
            let (mut app, canvas) = pack_scene(&root, ids);
            pack_controls(&mut app);
            pack_button(&mut app, "Tracked (0)");
            assert!(
                app.world()
                    .resource::<MapView>()
                    .label_point(canvas, "Local")
                    .is_some()
            );
            let world = app.world_mut();
            assert!(
                !world
                    .query::<&controls::Control>()
                    .iter(world)
                    .any(|c| matches!(c, controls::Control::Pack { .. }))
            );
        }
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn selected_packs_share_draw_and_pick_order_but_only_player_labels_are_writable() {
        use std::fs;
        let root = pack_root();
        let maps = root.join("maps");
        for (name, label, r) in [("z", "First", 17), ("a", "Second", 65)] {
            let pack = maps.join("packs").join(name);
            fs::create_dir_all(&pack).unwrap();
            fs::write(
                pack.join("gfaydark_1.txt"),
                format!("L -100,0,0,100,0,0,{r},45,93\nP 0,0,0,1,2,3,1,{label}"),
            )
            .unwrap();
        }
        fs::write(
            maps.join("packs/a/gfaydark_10.txt"),
            "L -100,100,0,100,100,0,75,45,93\nP 0,100,0,1,2,3,1,Extra",
        )
        .unwrap();
        let (mut app, canvas) = pack_scene(&root, &["z", "a"]);
        // The later line paints last. Label picking keeps the ordinary first-hit rule.
        assert!(has_ink(&app, canvas, [65, 45, 93, 255]));
        assert!(!has_ink(&app, canvas, [17, 45, 93, 255]));
        {
            let mut view = app.world_mut().resource_mut::<MapView>();
            let point = view.label_point(canvas, "First").unwrap();
            assert_eq!(view.label_point(canvas, "Second"), None);
            view.label = view.label_at(point);
            assert_eq!(view.label, Some(0));
            let mut draft = labels::Draft::edit(0, view.selected_label().unwrap().1);
            draft.text = "Changed".into();
            view.finish(draft, None);
            view.remove_label();
            view.move_label([10.; 3]);
            assert!(!view.unsaved);
            assert_eq!(view.label_point(canvas, "First"), Some(point));
            view.layers[0] = false;
        }
        app.update();
        assert!(!has_ink(&app, canvas, [65, 45, 93, 255]));
        assert!(has_ink(&app, canvas, [75, 45, 93, 255]));
        {
            let mut view = app.world_mut().resource_mut::<MapView>();
            assert_eq!(view.label_point(canvas, "First"), None);
            assert!(view.label_point(canvas, "Extra").is_some());
            let mut draft = labels::Draft::add();
            draft.text = "Mine".into();
            view.finish(draft, Some([-100., 0., 0.]));
            fs::write(maps.join("player"), b"obstruction").unwrap();
            assert_eq!(view.save(Some(&root)), None);
            assert!(view.unsaved);
            fs::remove_file(maps.join("player")).unwrap();
            assert!(view.save(Some(&root)).is_some());
        }
        assert!(!maps.join("gfaydark_1.txt").exists());
        assert!(maps.join("player/gfaydark_1.txt").is_file());
        let (other, canvas) = pack_scene(&root, &["a", "z"]);
        assert!(has_ink(&other, canvas, [17, 45, 93, 255]));
        let view = other.world().resource::<MapView>();
        assert!(view.label_point(canvas, "Second").is_some());
        assert!(view.label_point(canvas, "Mine").is_some());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn unavailable_pack_cannot_redirect_a_save_to_the_conventional_folder() {
        let root = pack_root();
        let maps = root.join("maps");
        std::fs::create_dir_all(maps.join("packs")).unwrap();
        let file = maps.join("gfaydark_1.txt");
        std::fs::write(&file, b"preserved").unwrap();
        let (mut app, _) = pack_scene(&root, &["gone"]);
        let mut view = app.world_mut().resource_mut::<MapView>();
        assert!(view.load_failed);
        view.finish(labels::Draft::add(), Some([0.; 3]));
        assert!(!view.unsaved);
        assert_eq!(view.save(Some(&root)), None);
        assert_eq!(std::fs::read(&file).unwrap(), b"preserved");
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn local_geometry_draws_whether_the_session_offers_the_map_or_leaves_it_to_the_player() {
        use eq_client_core::Capability;

        let root = std::env::temp_dir().join(format!("eq-map-capability-{}", std::process::id()));
        let folder = root.join("maps");
        std::fs::create_dir(&root).unwrap();
        std::fs::create_dir(&folder).unwrap();
        std::fs::write(folder.join("gfaydark.txt"), "L -100,0,0,100,0,0,17,45,93\n").unwrap();

        // The map is a choice on P99, offered on EQEmu. Also cover a
        // session which doesn't announce a map capability at all.
        for (capabilities, choices) in [
            (vec![], vec![Capability::Map]),
            (vec![Capability::Map], vec![]),
            (vec![], vec![]),
        ] {
            let (mut app, canvas) = geometry_scene(&root, capabilities, choices);
            app.update();
            assert!(has_ink(&app, canvas, [17, 45, 93, 255]));
        }
        std::fs::remove_file(folder.join("gfaydark.txt")).unwrap();
        std::fs::remove_dir(folder).unwrap();
        std::fs::remove_dir(root).unwrap();
    }

    #[test]
    fn the_whole_map_fits_and_zoom_and_pan_move_it() {
        let size = Vec2::new(400.0, 200.0);
        let whole = Projection::new(map_bounds(&square()).unwrap(), size, 0, Vec2::ZERO).unwrap();
        // The map's centre is the canvas's, and its width nearly fills it.
        assert_eq!(whole.place(Vec2::ZERO), size / 2.0);
        assert!((whole.place(Vec2::new(100.0, 0.0)).x - 390.0).abs() < 1.0);
        let closer = Projection::new(map_bounds(&square()).unwrap(), size, 1, Vec2::ZERO).unwrap();
        assert!((closer.scale / whole.scale - ZOOM_STEP).abs() < 1e-4);
        let moved = Projection::new(
            map_bounds(&square()).unwrap(),
            size,
            0,
            Vec2::new(10.0, 0.0),
        )
        .unwrap();
        assert_eq!(moved.place(Vec2::new(10.0, 0.0)), size / 2.0);
        // The player at world (50, -20) is at map (-50, 20).
        assert_eq!(
            map_point(eq_client_core::WorldPosition {
                x: 50.0,
                y: -20.0,
                ..Default::default()
            }),
            Vec2::new(-50.0, 20.0)
        );
    }

    #[test]
    fn the_arrow_turns_west_at_a_quarter_heading() {
        // North points up, unturned; west, a quarter of the way round
        // anticlockwise, is a quarter turn back for the clockwise UI.
        assert!((facing(0.0).as_radians()).abs() < 1e-6);
        assert!((facing(128.0).as_radians() + std::f32::consts::FRAC_PI_2).abs() < 1e-5);
        assert!((facing(640.0).as_radians() + std::f32::consts::FRAC_PI_2).abs() < 1e-5);
        // The arrow points up: its point is at the top in the middle, edged
        // above, and the notch leaves the middle of its back clear.
        let picture = arrow();
        let pixels = picture.data.as_ref().unwrap();
        let at = |x: u32, y: u32| &pixels[((y * ARROW + x) * 4) as usize..][..4];
        let middle = ARROW / 2;
        assert_eq!(at(middle, 1), ARROW_FILL);
        assert_eq!(at(middle, 0), ARROW_EDGE);
        assert_eq!(at(middle, ARROW - 2)[3], 0);
        assert_eq!(at(0, 0)[3], 0);
    }

    #[test]
    fn local_facing_stays_above_a_pinned_overlap_inside_the_canvas() {
        use crate::online::testing as session;
        let mut app = crate::testing::app();
        let canvas = app
            .world_mut()
            .spawn((
                MapCanvas,
                ImageNode::default(),
                ComputedNode {
                    size: Vec2::splat(500.0),
                    ..default()
                },
            ))
            .id();
        let mut online = OnlineState::new(true);
        session::admit(&mut online, 1, session::player(1));
        let mut npc = session::pet(2, 1);
        npc.position = online.world().player().unwrap().position;
        session::spawns(&mut online, vec![npc]);
        app.insert_resource(online)
            .add_systems(Update, (draw, update_entities, update_items).chain());
        app.update();
        app.world_mut()
            .resource_scope(|world, mut view: Mut<MapView>| {
                view.admission = Some(1);
                entities::select_preview(&mut view, world.resource::<OnlineState>().world(), 2);
            });
        app.update();
        let scale = app.world().resource::<MapView>().projection.unwrap().scale;
        let mut online = app.world_mut().resource_mut::<OnlineState>();
        let mut position = online.world().player().unwrap().position;
        position.x -= 7.0 / scale;
        session::news(
            &mut online,
            [eq_client_core::WorldEvent::Objects(
                eq_client_core::ground::ObjectUpdate::Spawn(eq_client_core::ground::GroundObject {
                    drop_id: 70_000,
                    model: "IT63_ACTORDEF".into(),
                    position,
                    object_type: 0,
                }),
            )],
        );
        app.update();
        let world = app.world_mut();
        let (arrow, node, transform, visible, facing_depth, parent) = world
            .query_filtered::<(Entity, &Node, &UiTransform, &Visibility, &ZIndex, &ChildOf), With<PlayerArrow>>()
            .single(world)
            .unwrap();
        assert_eq!(*visible, Visibility::Inherited);
        assert_eq!(parent.parent(), canvas);
        assert!(world.get::<GlobalZIndex>(arrow).is_none());
        assert_eq!(
            world.get::<bevy::ui::FocusPolicy>(arrow),
            Some(&bevy::ui::FocusPolicy::Pass)
        );
        let (left, top, width) = (node.left, node.top, node.width);
        let facing_depth = facing_depth.0;
        assert_eq!(transform.rotation, facing(0.0));
        let (_, npc, depth) = world
            .query::<(&entities::Marker, &Node, &ZIndex)>()
            .iter(world)
            .find(|(marker, _, _)| marker.0 == 2)
            .unwrap();
        let centre = |start, width| match (start, width) {
            (Val::Px(start), Val::Px(width)) => start + width / 2.0,
            _ => unreachable!("absolute marker placement uses pixels"),
        };
        assert_eq!(centre(left, width), centre(npc.left, npc.width));
        assert_eq!(centre(top, width), centre(npc.top, npc.height));
        assert!(centre(px(0), width) > centre(px(0), npc.width));
        assert!(facing_depth > depth.0);
        let right = |node: &Node| centre(node.left, node.width) + centre(px(0), node.width);
        let npc_right = right(npc);
        let (_, own, own_depth) = world
            .query::<(&entities::Marker, &Node, &ZIndex)>()
            .iter(world)
            .find(|(marker, _, _)| marker.0 == 1)
            .unwrap();
        let own_right = right(own);
        assert!(facing_depth > own_depth.0);
        let (item, hit_policy) = world
            .query_filtered::<(&Node, &bevy::ui::FocusPolicy), With<items::ItemMarker>>()
            .single(world)
            .unwrap();
        assert_eq!(*hit_policy, bevy::ui::FocusPolicy::Block);
        // The item extends past both blocking markers and is inspectable
        // through the larger, pointer-pass local arrow.
        let hit = centre(item.left, item.width) + 2.0;
        let arrow_right = centre(left, width) + centre(px(0), width);
        assert!(hit > own_right && hit > npc_right && hit < arrow_right && hit < right(item));
        let controls_depth = world
            .query_filtered::<&ZIndex, With<entities::Legend>>()
            .single(world)
            .unwrap();
        assert!(facing_depth < controls_depth.0);
    }

    #[test]
    fn sparse_layers_draw_outside_the_three_toolbar_switches() {
        let size = UVec2::new(100, 60);
        let projection = Projection::new(
            map_bounds(&square()).unwrap(),
            size.as_vec2(),
            0,
            Vec2::ZERO,
        )
        .unwrap();
        let mut map = ZoneMap::default();
        map.read("L -50,0,0,50,0,0,255,0,0", 10);
        let image = picture(
            &map,
            projection,
            |layer| map.layer_visible(layer, [false; 3]),
            size,
            false,
            [&[]; 2],
        );
        assert!(
            image
                .data
                .unwrap()
                .as_chunks::<4>()
                .0
                .iter()
                .any(|p| p[3] == 255)
        );
    }

    #[test]
    fn hidden_layers_leave_their_lines_out() {
        let size = UVec2::new(100, 60);
        let projection = Projection::new(
            map_bounds(&square()).unwrap(),
            size.as_vec2(),
            0,
            Vec2::ZERO,
        )
        .unwrap();
        let drawn = |layers| {
            let map = square();
            picture(
                &map,
                projection,
                |layer| map.layer_visible(layer, layers),
                size,
                false,
                [&[]; 2],
            )
            .data
            .unwrap()
            .chunks(4)
            .filter(|pixel| pixel[3] == 255)
            .count()
        };
        let all = drawn([true; 3]);
        let without_two = drawn([true, false, true]);
        assert!(without_two > 0 && without_two < all);
    }

    #[test]
    fn the_skins_toolbar_buttons_are_known_by_name() {
        assert_eq!(
            button_for_screen("MVW_ZoomInButton"),
            Some(MapButton::ZoomIn)
        );
        assert_eq!(
            button_for_screen("MVW_Layer2Button"),
            Some(MapButton::Layer(2))
        );
        assert_eq!(button_for_screen("MVW_ZFilterButton"), None);
    }

    #[test]
    fn remote_helpers_do_not_shrink_default_view_and_readmission_resets_it() {
        use crate::online::testing as session;
        let mut app = App::new();
        let mut online = OnlineState::new(true);
        session::admit(&mut online, 1, session::player(1));
        let mut spawn = session::pet(2, 1);
        spawn.position.x = 10000.0;
        session::spawns(&mut online, vec![spawn]);
        app.insert_resource(online)
            .init_resource::<crate::ViewerSettings>()
            .init_resource::<MapView>()
            .init_resource::<MapMotion>()
            .add_systems(Update, load);
        app.update();
        let view = app.world().resource::<MapView>();
        let bounds = view.bounds.unwrap();
        assert_eq!(
            bounds,
            nearby_bounds(map_point(session::player(1).position))
        );
        assert!(Projection::new(bounds, Vec2::splat(500.0), 0, Vec2::ZERO).is_some());
        app.world_mut().resource_mut::<MapView>().query = "old zone".into();
        session::admit(
            &mut app.world_mut().resource_mut::<OnlineState>(),
            2,
            session::player(1),
        );
        app.update();
        assert_eq!(app.world().resource::<MapView>().query, "");
        assert_eq!(app.world().resource::<MapView>().bounds.unwrap(), bounds);
    }
}
