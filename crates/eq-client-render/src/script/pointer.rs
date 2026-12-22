//! The script pointer: where a running script's clicks and hovers point, so
//! a recording of a script shows where each one lands. A step that clicks or
//! hovers a control glides the script pointer there first, hovering what it
//! crosses, and the click goes to the control under it as the glide ends.
//! A control a list the wheel scrolls has scrolled out of view is first
//! scrolled into it: the pointer glides to the list and turns the wheel a
//! notch a frame, as a player scrolls the list before clicking the row.
//! The real pointer is never moved. The script pointer runs while the real one
//! is outside, or while explicit background ownership isolates native hit
//! testing, and is drawn as an arrow of its own: the
//! skin's `arrow.cur`, or this client's own arrow when the skin has none.
use std::{collections::HashMap, time::Duration};

use bevy::{
    ecs::system::SystemParam,
    prelude::*,
    ui::{ComputedStackIndex, FocusPolicy},
    window::{PrimaryWindow, SystemCursorIcon},
};

use crate::windows::{
    DragHandle, DragState, Frame, PositionLocked, WindowId,
    pointer::{LINE_PIXELS, TakesWheel, Wheel},
    resize::Edges,
};

/// How long the script pointer takes to glide to a control.
pub(super) const GLIDE: Duration = Duration::from_millis(250);

/// Where a running script points, in the window's logical pixels. It is set
/// while the real pointer is outside or explicit background input owns the UI, starts at the
/// window's middle and stays where the last glide left it; it is forgotten
/// once the script ends.
#[derive(Resource, Clone, Copy, Debug, PartialEq)]
pub(crate) struct ScriptPointer(pub(crate) Vec2);

/// A glide of the script pointer: where it set out from, when, and the
/// control it heads for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Glide {
    pub(super) from: Vec2,
    pub(super) began: Duration,
    pub(super) target: Entity,
    /// Where it ends in place of the control's middle: just inside the edge
    /// of a list the wheel is to scroll.
    pub(super) at: Option<Vec2>,
}

/// How far inside a list's edge the script pointer rests to turn the wheel.
pub(super) const EDGE: f32 = 4.0;

/// The wheel turning over a list until the target is reachable. Retain the
/// last two offsets to detect an unchanged notch or an alternating edge.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Scrolling {
    pub(super) list: Entity,
    pub(super) before: Option<f32>,
    pub(super) previous: Option<f32>,
}

impl Scrolling {
    /// Remember a fresh offset, refusing a stationary or alternating wheel.
    pub(super) fn stalled(&mut self, at: f32) -> bool {
        if [self.before, self.previous]
            .into_iter()
            .flatten()
            .any(|before| before.to_bits() == at.to_bits())
        {
            return true;
        }
        self.previous = self.before;
        self.before = Some(at);
        false
    }
}

/// Where a glide from `from` to `to` has reached `elapsed` into it: slow to
/// start and to stop, and at `to` once [`GLIDE`] is over.
pub(super) fn glide_at(from: Vec2, to: Vec2, elapsed: Duration) -> Vec2 {
    if elapsed >= GLIDE {
        return to;
    }
    let t = elapsed.as_secs_f32() / GLIDE.as_secs_f32();
    from.lerp(to, t * t * (3.0 - 2.0 * t))
}

/// The UI nodes the script pointer may rest on, with where they are drawn
/// and how high. Nodes that take no input are left out: the tooltip, the
/// item on the cursor and the script pointer's own arrow.
type Nodes<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static UiGlobalTransform,
        &'static ComputedNode,
        Option<&'static ComputedStackIndex>,
        Option<&'static InheritedVisibility>,
        Option<&'static FocusPolicy>,
        Has<Interaction>,
    ),
    (
        Without<crate::tooltip::TooltipBox>,
        Without<crate::inventory::cursor::Overlay>,
        Without<PointerArt>,
    ),
>;

/// The script pointer as a step glides it, and what lies under it.
#[derive(SystemParam)]
pub(crate) struct Aim<'w, 's> {
    pointer: Option<ResMut<'w, ScriptPointer>>,
    pub(super) map: Option<Res<'w, crate::map::MapView>>,
    windows: Query<'w, 's, &'static Window, With<PrimaryWindow>>,
    cameras: Query<'w, 's, &'static Camera, With<crate::OrbitCamera>>,
    nodes: Nodes<'w, 's>,
    frames: Query<'w, 's, (Entity, &'static WindowId, &'static Frame), Without<PositionLocked>>,
    handles: Query<'w, 's, (Entity, &'static DragHandle)>,
    pub(super) drag: Option<Res<'w, DragState>>,
    world_ui: crate::windows::pointer::WorldUi<'w, 's>,
    clipping: Query<
        'w,
        's,
        (
            &'static ComputedNode,
            &'static UiGlobalTransform,
            &'static Node,
        ),
    >,
    parents: Query<'w, 's, &'static ChildOf, Without<bevy::ui::OverrideClip>>,
    ancestors: Query<'w, 's, &'static ChildOf>,
    lists: Query<'w, 's, Option<&'static ScrollPosition>, With<TakesWheel>>,
    owners: Query<
        'w,
        's,
        (
            Option<&'static crate::windows::WindowId>,
            Option<&'static Name>,
        ),
    >,
}

impl Aim<'_, '_> {
    /// Whether this handle still drags this window.
    pub(super) fn owns(&self, handle: Entity, frame: Entity) -> bool {
        self.handles
            .get(handle)
            .is_ok_and(|(_, owner)| owner.0 == frame)
    }

    /// Resolve a press on the measured frame, allowing a border handle that
    /// belongs to that same frame. Both ends are in physical canvas pixels.
    pub(super) fn drag_path(
        &self,
        id: WindowId,
        edges: Option<Edges>,
        target: Vec2,
    ) -> Option<super::resize::DragPath> {
        let mut candidates = self.frames.iter().filter(|(_, window, _)| **window == id);
        let (frame, _, state) = candidates.next()?;
        if candidates.next().is_some() || self.drag.as_ref()?.dragging() {
            return None;
        }
        let (_, transform, node, _, visibility, ..) = self.nodes.get(frame).ok()?;
        let inverse = node.inverse_scale_factor();
        if !visibility?.get() || !inverse.is_finite() || inverse <= 0.0 {
            return None;
        }
        let bounds = self.windows.single().ok()?.physical_size().as_vec2();
        let inside = |p: Vec2| p.cmpge(Vec2::ZERO).all() && p.cmplt(bounds).all();
        let Some(edge) = edges else {
            // Match the move owner's measured origin and screen clamp. A real
            // drag surface must be reachable away from any resize band.
            let origin = (transform.translation - node.size() * 0.5) * inverse;
            let room = ((bounds - node.size()) * inverse).max(Vec2::ZERO);
            let travel = (target.clamp(Vec2::ZERO, room) - origin) / inverse;
            let local = transform.try_inverse()?;
            return self
                .handles
                .iter()
                .filter(|(_, owner)| owner.0 == frame)
                .find_map(|(handle, _)| {
                    let point = self.reachable(handle, |at| {
                        let from = at * self.scale();
                        let press = (local.transform_point2(from) + node.size() * 0.5) * inverse;
                        inside(from)
                            && inside(from + travel)
                            && (!state.resizable()
                                || Edges::at(press, node.size() * inverse).is_none())
                    })?;
                    let from = point * self.scale();
                    let to = from + travel;
                    Some(super::resize::DragPath {
                        frame,
                        handle,
                        edges,
                        from,
                        to,
                    })
                });
        };
        if !state.resizable() {
            return None;
        }
        edge.points(node.size() * inverse).find_map(|local| {
            let from = transform.transform_point2(local / inverse - node.size() * 0.5);
            let to = from + transform.matrix2 * (target / inverse);
            if !inside(from) || !inside(to) {
                return None;
            }
            let handle = self.under(from / self.scale())?;
            let (_, owner) = self.handles.get(handle).ok()?;
            (owner.0 == frame).then_some(super::resize::DragPath {
                frame,
                handle,
                edges,
                from,
                to,
            })
        })
    }

    /// A visible world point, using the same blocking geometry as native
    /// world input. Prefer the center, then a small finite viewport grid.
    pub(super) fn world_at(&self) -> Option<Vec2> {
        let bounds = if self.cameras.is_empty() {
            Rect::from_corners(Vec2::ZERO, self.windows.single().ok()?.size())
        } else {
            let camera = self.cameras.single().ok()?;
            if !camera.is_active {
                return None;
            }
            camera.logical_viewport_rect()?
        };
        if bounds.width() <= 0.0 || bounds.height() <= 0.0 {
            return None;
        }
        for y in [0.5, 0.25, 0.75, 0.1, 0.9] {
            for x in [0.5, 0.25, 0.75, 0.1, 0.9] {
                let at = bounds.min + bounds.size() * Vec2::new(x, y);
                if self.world_ui.top_at(at * self.scale()).is_none() {
                    return Some(at);
                }
            }
        }
        None
    }

    /// Physical pixels to the window's logical pixel.
    fn scale(&self) -> f32 {
        self.windows.single().map_or(1.0, Window::scale_factor)
    }

    /// Where the script pointer is: where the last glide left it, or the
    /// window's middle before the first.
    pub(super) fn at(&self) -> Vec2 {
        self.pointer.as_ref().map_or_else(
            || {
                self.windows
                    .single()
                    .map_or(Vec2::ZERO, |window| window.size() / 2.0)
            },
            |pointer| pointer.0,
        )
    }

    /// Puts the script pointer at `at`.
    pub(super) fn place(&mut self, commands: &mut Commands, at: Vec2) {
        if let Some(pointer) = self.pointer.as_mut() {
            pointer.set_if_neq(ScriptPointer(at));
        } else {
            commands.insert_resource(ScriptPointer(at));
        }
    }

    /// Convert a control's local point into window coordinates for the
    /// usual glide and topmost hit test.
    pub(super) fn local_point(&self, entity: Entity, at: Vec2) -> Option<Vec2> {
        let (_, transform, node, ..) = self.nodes.get(entity).ok()?;
        let local = at / node.inverse_scale_factor() - node.size() * 0.5;
        let point = transform.transform_point2(local) / self.scale();
        point.is_finite().then_some(point)
    }

    /// The point this far across a control, from -0.5 at its left edge to
    /// 0.5 at its right, and halfway down it. It stays just inside the ends,
    /// because a point on the edge itself is off the control.
    pub(super) fn across(&self, entity: Entity, across: f32) -> Option<Vec2> {
        let across = across.clamp(-0.499, 0.499);
        let (_, transform, node, ..) = self.nodes.get(entity).ok()?;
        let point = transform.transform_point2(node.size() * Vec2::new(across, 0.0)) / self.scale();
        point.is_finite().then_some(point)
    }

    /// Where the script pointer is over a control, as Bevy's UI focus says
    /// where the real one is.
    pub(super) fn relative(&self, entity: Entity) -> bevy::ui::RelativeCursorPosition {
        let point = self.at() * self.scale();
        self.nodes.get(entity).map_or_else(
            |_| default(),
            |(_, transform, node, ..)| bevy::ui::RelativeCursorPosition {
                cursor_over: self.covers(entity, point),
                normalized: node.normalize_point(*transform, point),
            },
        )
    }

    /// The middle of a laid-out control, in the window's logical pixels.
    pub(super) fn middle(&self, entity: Entity) -> Option<Vec2> {
        let (_, transform, ..) = self.nodes.get(entity).ok()?;
        Some(transform.translation / self.scale())
    }

    /// Where the pointer goes to click a laid-out control: its middle, or
    /// where another control covers the middle, a point of it that shows,
    /// as a player clicks the part of a button they can see. The middle
    /// again when no tried point of it shows, so the click stops as covered.
    pub(super) fn clickable(&self, entity: Entity) -> Option<Vec2> {
        self.reachable(entity, |_| true)
            .or_else(|| self.middle(entity))
    }

    fn reachable(&self, entity: Entity, accepts: impl Fn(Vec2) -> bool) -> Option<Vec2> {
        const TRIED: [f32; 4] = [0.25, 0.75, 0.1, 0.9];
        let mut rect = self.rect(entity)?;
        // A row taller than its wheel viewport can never fit whole. Try the
        // visible slice, still subject to the ordinary topmost/clipping test.
        if let Some(view) = self.wheel_list(entity).and_then(|list| self.rect(list))
            && rect.height() > view.height() + 1.0
        {
            rect = rect.intersect(view);
        }
        if rect.width() <= 0.0 || rect.height() <= 0.0 {
            return None;
        }
        let shows = |at: &Vec2| accepts(*at) && self.under(*at) == Some(entity);
        if shows(&rect.center()) {
            return Some(rect.center());
        }
        TRIED
            .into_iter()
            .flat_map(|y| [0.5, 0.25, 0.75, 0.1, 0.9].map(|x| Vec2::new(x, y)))
            .chain(TRIED.map(|x| Vec2::new(x, 0.5)))
            .map(|part| rect.min + rect.size() * part)
            .find(shows)
    }

    /// Where a laid-out node is drawn, in the window's logical pixels.
    pub(super) fn rect(&self, entity: Entity) -> Option<Rect> {
        let (_, transform, node, ..) = self.nodes.get(entity).ok()?;
        let scale = self.scale();
        Some(Rect::from_center_size(
            transform.translation / scale,
            node.size() / scale,
        ))
    }

    /// The nearest node above `entity` that the wheel scrolls.
    pub(super) fn wheel_list(&self, entity: Entity) -> Option<Entity> {
        self.ancestors
            .iter_ancestors(entity)
            .find(|ancestor| self.lists.contains(*ancestor))
    }

    /// How far down a list the wheel scrolls is scrolled.
    pub(super) fn scrolled(&self, list: Entity) -> f32 {
        self.lists
            .get(list)
            .ok()
            .flatten()
            .map_or(0.0, |position| position.y)
    }

    /// The topmost control under `at`, in the window's logical pixels, that
    /// takes the pointer as Bevy's UI focus gives it: a node that blocks the
    /// pointer and takes no input itself, as a window's frame, hides what is
    /// under it. The geometry is the one [`crate::windows::pointer::PointerUi`]
    /// tests: visibility, rounded corners and the clipping of the nodes above.
    pub(super) fn under(&self, at: Vec2) -> Option<Entity> {
        self.top(at)
            .filter(|(_, interactive)| *interactive)
            .map(|(entity, _)| entity)
    }

    /// A delivery check needs the placed pointer inside the actual window.
    /// The initial glide's default starting point is not a delivered edge.
    pub(super) fn hit_point(&self, entity: Entity) -> Option<Vec2> {
        let point = self.pointer.as_ref()?.0;
        let bounds = self.windows.single().ok()?.size();
        (point.cmpge(Vec2::ZERO).all()
            && point.cmplt(bounds).all()
            && self.under(point) == Some(entity))
        .then_some(point)
    }

    /// Records UI identities and geometry when a click is refused. The
    /// outside-click shield and a window's frame can otherwise both look
    /// like an unexplained invisible blocker in a screenshot.
    pub(super) fn report_cover(&self, wanted: Entity) {
        let at = self.at();
        let blocker = self.top(at).map(|(entity, _)| entity);
        let owner = |entity| {
            std::iter::once(entity)
                .chain(self.ancestors.iter_ancestors(entity))
                .find_map(|entity| self.owners.get(entity).ok()?.0.copied())
        };
        let blocker_name = blocker
            .and_then(|entity| self.owners.get(entity).ok()?.1)
            .map(Name::as_str);
        debug!(?wanted, wanted_window = ?owner(wanted), wanted_rect = ?self.rect(wanted),
            ?blocker, blocker_window = ?blocker.and_then(owner), blocker_name,
            blocker_rect = ?blocker.and_then(|entity| self.rect(entity)), ?at,
            "Script click refused by UI hit test");
    }

    /// Test-only observation of the normal spatial aim and clipping path.
    #[cfg(test)]
    pub(crate) fn measurement_hit(
        &self,
        entity: Entity,
        at: Vec2,
    ) -> (Option<Rect>, Option<Entity>, Option<Entity>, bool) {
        (
            self.rect(entity),
            self.top(at).map(|(entity, _)| entity),
            self.under(at),
            bevy::ui::clip_check_recursive(
                at * self.scale(),
                entity,
                &self.clipping,
                &self.parents,
            ),
        )
    }

    /// Whether a node is drawn at a physical point, unclipped.
    fn covers(&self, entity: Entity, point: Vec2) -> bool {
        self.nodes
            .get(entity)
            .is_ok_and(|(_, transform, node, _, visibility, ..)| {
                visibility.is_none_or(|visibility| visibility.get())
                    && node.size().cmpgt(Vec2::ZERO).all()
                    && node.contains_point(*transform, point)
                    && bevy::ui::clip_check_recursive(point, entity, &self.clipping, &self.parents)
            })
    }

    fn top(&self, at: Vec2) -> Option<(Entity, bool)> {
        let point = at * self.scale();
        self.nodes
            .iter()
            .filter(|(entity, _, _, _, _, focus, interactive)| {
                (*interactive || focus.is_none_or(|focus| *focus == FocusPolicy::Block))
                    && self.covers(*entity, point)
            })
            .max_by_key(|(_, _, _, stack, ..)| stack.map_or(0, |stack| stack.0))
            .map(|(entity, .., interactive)| (entity, interactive))
    }
}

/// Turns the wheel the notch a script's step asks for this frame over the
/// list it scrolls. It runs after the real wheel is read and before the
/// lists take the turn, so the list scrolls as a real wheel scrolls it.
pub(crate) fn turn(script: Option<ResMut<super::Script>>, mut wheel: ResMut<Wheel>) {
    let Some(mut script) = script.filter(|script| script.notch.is_some()) else {
        return;
    };
    if let Some((list, pixels)) = script.notch.take() {
        *wheel = Wheel {
            pixels,
            lines: pixels / LINE_PIXELS,
            surface: Some(list),
        };
    }
}

/// The arrow drawn at the script pointer while a script runs, with this
/// client's own arrow for when the skin has no cursor.
#[derive(Component)]
pub(crate) struct PointerArt {
    own: Handle<Image>,
}

/// The arrow's size in logical pixels; its tip, the point it points with,
/// is its top left corner.
const ARROW: Vec2 = Vec2::new(12.0, 19.0);

/// Pixels of the arrow's picture to each of its logical pixels, so it stays
/// sharp on a high-density display.
const ARROW_DENSITY: u8 = 2;

/// Cursors read from the active skin and its default fallback.
/// Missing images fall back to the matching window-system cursor.
#[derive(Resource, Default)]
pub(crate) struct SkinCursors(HashMap<SystemCursorIcon, SkinCursor>);

impl SkinCursors {
    pub(crate) fn native_icon(&self, shape: SystemCursorIcon) -> Option<bevy::window::CursorIcon> {
        let cursor = self.0.get(&shape)?;
        Some(
            bevy::window::CustomCursor::Image(bevy::window::CustomCursorImage {
                handle: cursor.image.clone(),
                hotspot: cursor.hotspot,
                ..default()
            })
            .into(),
        )
    }
}

/// Last observed in-window position in logical pixels. Used only for drawing.
#[derive(Resource, Default)]
pub(crate) struct LastPointer {
    window: Option<Entity>,
    position: Option<Vec2>,
    focused: bool,
}

impl LastPointer {
    pub(crate) fn parked(&self, window: Entity, state: &Window) -> Option<Vec2> {
        self.position
            .filter(|_| !state.focused && self.window == Some(window))
            .map(|at| at.clamp(Vec2::ZERO, state.size()))
    }
}

/// Consume movement and focus events in order so a final move and Alt-Tab
/// in the same frame preserve the last position before focus changed.
pub(crate) fn remember_pointer(
    windows: Query<(Entity, &Window), With<PrimaryWindow>>,
    mut events: MessageReader<bevy::window::WindowEvent>,
    mut last: ResMut<LastPointer>,
) {
    use bevy::window::WindowEvent;
    let Ok((entity, window)) = windows.single() else {
        return;
    };
    if last.window != Some(entity) {
        *last = LastPointer {
            window: Some(entity),
            focused: window.focused,
            position: None,
        };
    }
    for event in events.read() {
        match event {
            WindowEvent::WindowFocused(focus) if focus.window == entity => {
                last.focused = focus.focused;
            }
            WindowEvent::CursorMoved(moved)
                if moved.window == entity
                    && last.focused
                    && moved.position.cmpge(Vec2::ZERO).all()
                    && moved.position.cmplt(window.size()).all() =>
            {
                last.position = Some(moved.position);
            }
            _ => (),
        }
    }
    last.focused = window.focused;
    if window.focused
        && let Some(at) = window.cursor_position()
    {
        last.position = Some(at);
    }
}

/// A cursor's picture, its size in its own pixels and the pixel in it that
/// points.
pub(crate) struct SkinCursor {
    image: Handle<Image>,
    size: Vec2,
    hotspot: (u16, u16),
}

/// Reloads each cursor shape when the active skin changes.
pub(crate) fn read_cursors(
    skin: Res<crate::skin::UiSkin>,
    settings: Res<crate::ViewerSettings>,
    mut images: ResMut<Assets<Image>>,
    mut cursors: ResMut<SkinCursors>,
) {
    if !skin.is_changed() {
        return;
    }
    cursors.0.clear();
    let Some(directory) = settings.0.eq_directory.as_deref() else {
        return;
    };
    for (shape, file) in [
        (SystemCursorIcon::Default, "arrow.cur"),
        (SystemCursorIcon::EwResize, "ew.cur"),
        (SystemCursorIcon::NsResize, "ns.cur"),
        (SystemCursorIcon::NwseResize, "nwse.cur"),
        (SystemCursorIcon::NeswResize, "nesw.cur"),
        (SystemCursorIcon::Move, "move.cur"),
        (SystemCursorIcon::Text, "ibeam.cur"),
    ] {
        let Ok(cursor) = eq_client_assets::ui::cursor(directory, &skin.0, file) else {
            continue;
        };
        let (width, height) = cursor.pixels.dimensions();
        if u32::from(cursor.hotspot.0) >= width || u32::from(cursor.hotspot.1) >= height {
            continue;
        }
        let mut image = crate::sheets::image(cursor.pixels);
        // Winit needs the CPU pixels to install a native cursor.
        image.asset_usage |= bevy::asset::RenderAssetUsages::MAIN_WORLD;
        #[allow(clippy::cast_precision_loss, reason = "a cursor is small")]
        let size = Vec2::new(width as f32, height as f32);
        cursors.0.insert(
            shape,
            SkinCursor {
                image: images.add(image),
                size,
                hotspot: cursor.hotspot,
            },
        );
    }
}

/// Spawns the hidden arrow above every window and the tooltip. It takes no
/// input: it has no `Interaction`, is no pointer surface and lets the
/// pointer pass.
pub(crate) fn spawn(mut commands: Commands, mut images: ResMut<Assets<Image>>) {
    let own = images.add(crate::sheets::image(arrow()));
    commands.spawn((
        PointerArt { own: own.clone() },
        ImageNode::new(own),
        FocusPolicy::Pass,
        GlobalZIndex(2000),
        Node {
            position_type: PositionType::Absolute,
            width: px(ARROW.x),
            height: px(ARROW.y),
            display: Display::None,
            ..default()
        },
    ));
}

pub(crate) fn install(app: &mut App) {
    app.init_resource::<SkinCursors>()
        .init_resource::<LastPointer>()
        .add_systems(Startup, spawn)
        .add_systems(PreUpdate, remember_pointer)
        .add_systems(
            Update,
            read_cursors
                .before(draw)
                .before(crate::inventory::cursor::update),
        );
}

#[derive(SystemParam)]
pub(crate) struct PointerView<'w, 's> {
    windows: Query<'w, 's, (Entity, &'static Window), With<PrimaryWindow>>,
    scale: Option<Res<'w, UiScale>>,
    settings: Res<'w, crate::ViewerSettings>,
    last: Option<Res<'w, LastPointer>>,
    skin: Option<Res<'w, SkinCursors>>,
}

/// Draw the scripted or parked arrow at its hotspot. The focused native
/// pointer is presented by the window system.
pub(crate) fn draw(
    mut commands: Commands,
    script: Option<Res<super::Script>>,
    pointer: Option<Res<ScriptPointer>>,
    view: PointerView,
    mut arrows: Query<(&mut Node, &mut ImageNode, &PointerArt)>,
) {
    if script.is_none() && pointer.is_some() {
        commands.remove_resource::<ScriptPointer>();
    }
    let factor = view.scale.as_ref().map_or(1.0, |scale| scale.0);
    let window = view.windows.single().ok();
    let scripted = script
        .as_ref()
        .is_some_and(|script| script.background_owns_input())
        && pointer.is_some();
    let at = if scripted {
        pointer
            .filter(|_| !view.settings.0.hide_script_pointer)
            .map(|pointer| pointer.0)
    } else {
        window.and_then(|(entity, win)| view.last.as_ref()?.parked(entity, win))
    }
    .map(|position| position / factor);
    // The skin's cursor in the UI's pixels: its own pixels are the
    // display's, not the window's logical ones.
    let pixel = 1.0 / (window.map_or(1.0, |(_, win)| win.scale_factor()) * factor);
    let cursor = view
        .skin
        .as_ref()
        .and_then(|skin| skin.0.get(&SystemCursorIcon::Default));
    for (mut node, mut picture, art) in &mut arrows {
        let (image, size, hotspot) = cursor.map_or((&art.own, ARROW, Vec2::ZERO), |cursor| {
            let (x, y) = cursor.hotspot;
            (
                &cursor.image,
                cursor.size * pixel,
                Vec2::new(f32::from(x), f32::from(y)) * pixel,
            )
        });
        if picture.image != *image {
            picture.image = image.clone();
        }
        if node.width != px(size.x) || node.height != px(size.y) {
            node.width = px(size.x);
            node.height = px(size.y);
        }
        let display = if at.is_some() {
            Display::Flex
        } else {
            Display::None
        };
        if node.display != display {
            node.display = display;
        }
        if let Some(at) = at.map(|at| at - hotspot)
            && (node.left != px(at.x) || node.top != px(at.y))
        {
            node.left = px(at.x);
            node.top = px(at.y);
        }
    }
}

/// This client's own arrow, drawn in code rather than read from any skin,
/// for a skin that has no `arrow.cur` or one that does not decode. It is
/// white with a black edge, its tip at the top left.
fn arrow() -> image::RgbaImage {
    // The outline in logical pixels, from the tip round the left edge, the
    // tail and back up the right edge.
    const OUTLINE: [Vec2; 7] = [
        Vec2::new(0.0, 0.0),
        Vec2::new(0.0, 16.0),
        Vec2::new(4.0, 12.5),
        Vec2::new(7.0, 18.5),
        Vec2::new(9.5, 17.5),
        Vec2::new(6.5, 11.5),
        Vec2::new(11.5, 11.5),
    ];
    let density = f32::from(ARROW_DENSITY);
    let (width, height) = (
        to_pixels(ARROW.x) * u32::from(ARROW_DENSITY),
        to_pixels(ARROW.y) * u32::from(ARROW_DENSITY),
    );
    // Whether a picture pixel's middle lies within the outline.
    let inside = |x: i64, y: i64| {
        let (Ok(x), Ok(y)) = (u16::try_from(x), u16::try_from(y)) else {
            return false;
        };
        let point = (Vec2::new(f32::from(x), f32::from(y)) + 0.5) / density;
        within(&OUTLINE, point)
    };
    image::RgbaImage::from_fn(width, height, |x, y| {
        let (x, y) = (i64::from(x), i64::from(y));
        if !inside(x, y) {
            return image::Rgba([0, 0, 0, 0]);
        }
        let reach = i64::from(ARROW_DENSITY);
        let edge = (-reach..=reach).any(|dx| (-reach..=reach).any(|dy| !inside(x + dx, y + dy)));
        if edge {
            image::Rgba([0, 0, 0, 255])
        } else {
            image::Rgba([255, 255, 255, 255])
        }
    })
}

/// A whole number of pixels, as the arrow's size is.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the arrow's size is small, whole and positive"
)]
const fn to_pixels(length: f32) -> u32 {
    length as u32
}

/// Whether a point lies within a polygon, by the even-odd rule.
fn within(polygon: &[Vec2], point: Vec2) -> bool {
    let mut inside = false;
    let mut previous = polygon[polygon.len() - 1];
    for &corner in polygon {
        if (corner.y > point.y) != (previous.y > point.y)
            && point.x
                < (previous.x - corner.x) * (point.y - corner.y) / (previous.y - corner.y)
                    + corner.x
        {
            inside = !inside;
        }
        previous = corner;
    }
    inside
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_glide_eases_from_where_the_pointer_rests_to_the_control() {
        let (from, to) = (Vec2::new(100.0, 100.0), Vec2::new(300.0, 200.0));
        let at = |ms| glide_at(from, to, Duration::from_millis(ms));
        assert_eq!(at(0), from);
        // Halfway through its time it is halfway there, having started slowly.
        assert!((at(125) - Vec2::new(200.0, 150.0)).length() < 0.01);
        assert!(at(25).distance(from) < from.distance(to) * 0.1 / 2.0);
        // It never overshoots, and rests on the control once its time is up.
        let mut last = 0.0;
        for ms in (0..=250).step_by(10) {
            let gone = at(ms).distance(from);
            assert!(gone >= last && gone <= from.distance(to) + 0.01);
            last = gone;
        }
        assert_eq!(at(250), to);
        assert_eq!(at(400), to);
    }

    #[test]
    fn the_skins_cursor_points_with_its_hotspot_else_the_own_arrow_with_its_tip() {
        let mut app = crate::testing::app();
        let mut script = super::super::Script::new(Vec::new());
        script.owns_input = true;
        app.init_resource::<SkinCursors>()
            .insert_resource(script)
            .insert_resource(ScriptPointer(Vec2::new(100.0, 50.0)))
            .add_systems(Startup, spawn)
            .add_systems(Update, draw);
        let skin = app
            .world_mut()
            .resource_mut::<Assets<Image>>()
            .add(crate::sheets::image(image::RgbaImage::new(32, 32)));
        app.world_mut().resource_mut::<SkinCursors>().0.insert(
            SystemCursorIcon::Default,
            SkinCursor {
                image: skin.clone(),
                size: Vec2::splat(32.0),
                hotspot: (3, 5),
            },
        );
        let arrow = |app: &mut App| {
            let world = app.world_mut();
            let mut arrows = world.query::<(&Node, &ImageNode, &PointerArt)>();
            let (node, picture, art) = arrows.single(world).unwrap();
            (
                (node.display, node.left, node.top, node.width, node.height),
                picture.image.clone(),
                art.own.clone(),
            )
        };
        app.update();
        let (placed, image, _) = arrow(&mut app);
        assert_eq!(placed, (Display::Flex, px(97), px(45), px(32), px(32)));
        assert_eq!(image, skin);
        let icon = app
            .world()
            .resource::<SkinCursors>()
            .native_icon(SystemCursorIcon::Default);
        assert!(matches!(icon, Some(bevy::window::CursorIcon::Custom(
            bevy::window::CustomCursor::Image(cursor)
        )) if cursor.handle == skin && cursor.hotspot == (3, 5)));
        // Without the skin's cursor, this client's own arrow points with its
        // tip at the top left.
        app.world_mut()
            .resource_mut::<SkinCursors>()
            .0
            .remove(&SystemCursorIcon::Default);
        app.update();
        let (placed, image, own) = arrow(&mut app);
        assert_eq!(
            placed,
            (Display::Flex, px(100), px(50), px(ARROW.x), px(ARROW.y))
        );
        assert_eq!(image, own);
    }

    #[test]
    fn the_os_cursor_uses_the_skin_only_while_the_game_is_focused() {
        use bevy::window::{CursorIcon, PrimaryWindow};
        let mut app = crate::testing::app();
        app.world_mut().spawn((
            crate::inventory::cursor::Overlay,
            Node::default(),
            BackgroundColor::default(),
        ));
        app.insert_resource(SkinCursors(HashMap::from([(
            SystemCursorIcon::Default,
            SkinCursor {
                image: Handle::default(),
                size: Vec2::splat(32.0),
                hotspot: (3, 5),
            },
        )])))
        .add_systems(Update, crate::inventory::cursor::update);
        let window = app
            .world_mut()
            .query_filtered::<Entity, With<PrimaryWindow>>()
            .single(app.world())
            .unwrap();
        for focused in [true, false, true] {
            app.world_mut().get_mut::<Window>(window).unwrap().focused = focused;
            app.update();
            let icon = app.world().get::<CursorIcon>(window).unwrap();
            if focused {
                assert!(matches!(icon, CursorIcon::Custom(_)));
            } else {
                assert_eq!(*icon, CursorIcon::default());
            }
        }
        // A skin may supply some shapes and leave the others to the OS.
        app.world_mut()
            .spawn((crate::inventory::cursor::TextCursor, Interaction::Hovered));
        app.update();
        assert_eq!(
            app.world().get::<CursorIcon>(window),
            Some(&CursorIcon::System(SystemCursorIcon::Text))
        );
        for shape in [
            SystemCursorIcon::EwResize,
            SystemCursorIcon::NsResize,
            SystemCursorIcon::NwseResize,
            SystemCursorIcon::NeswResize,
            SystemCursorIcon::Move,
        ] {
            app.world_mut()
                .resource_mut::<crate::windows::DragState>()
                .cursor = Some(shape);
            app.update();
            assert_eq!(
                app.world().get::<CursorIcon>(window),
                Some(&CursorIcon::System(shape))
            );
            app.world_mut().resource_mut::<SkinCursors>().0.insert(
                shape,
                SkinCursor {
                    image: Handle::default(),
                    size: Vec2::splat(24.0),
                    hotspot: (10, 12),
                },
            );
            app.update();
            let expected = app
                .world()
                .resource::<SkinCursors>()
                .native_icon(shape)
                .unwrap();
            assert_eq!(app.world().get::<CursorIcon>(window), Some(&expected));
        }
        app.world_mut().get_mut::<Window>(window).unwrap().focused = false;
        app.update();
        assert_eq!(
            app.world().get::<CursorIcon>(window),
            Some(&CursorIcon::default())
        );
    }

    #[test]
    fn the_arrow_is_white_inside_a_black_edge_with_its_tip_at_the_corner() {
        let arrow = arrow();
        assert_eq!(
            (arrow.width(), arrow.height()),
            (12 * u32::from(ARROW_DENSITY), 19 * u32::from(ARROW_DENSITY))
        );
        // The tip is drawn, as edge, and the far corner is left clear.
        assert_eq!(arrow.get_pixel(0, 1).0, [0, 0, 0, 255]);
        assert_eq!(arrow.get_pixel(23, 0).0[3], 0);
        // The body is white.
        assert_eq!(arrow.get_pixel(6, 16).0, [255, 255, 255, 255]);
    }
}
