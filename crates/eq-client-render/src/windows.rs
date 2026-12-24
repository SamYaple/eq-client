//! What every window shares: the registry that describes each one, its frame,
//! title bar, dragging and minimizing, the stack that orders the floating
//! windows, and the placements kept between runs.

use crate::changes::SetField;
use crate::controls_base::{Button, Interaction};
use crate::theme::{self, Size};
use bevy::{math::Affine2, prelude::*, ui::FocusPolicy, window::PrimaryWindow};
pub(crate) mod context;
#[cfg(test)]
mod defaults_tests;
#[cfg(test)]
mod dialog_tests;
pub(crate) mod groups;
mod latency;
mod layout;
pub(super) mod menu;
pub(super) mod pointer;
mod registry;
pub(crate) mod resize;
pub(crate) mod selector;
pub(crate) mod show;
#[cfg(test)]
mod skin_tests;
mod stack;
pub(crate) use groups::{Groups, HoldsGroups};
mod store;
pub(super) use layout::Layouts;
#[cfg(test)]
pub(crate) use layout::keep_back;
pub(crate) use layout::{Constrained, Covered};
pub(crate) use registry::{Layer, Opening, Placement, Toggle, WindowId};
pub(crate) use show::ShownFiles;
pub(crate) use stack::{SelectorButton, Shown, Stack, Toggled};
#[cfg(test)]
pub(crate) use stack::{raise, raise_opened, restack, toggle};
pub(crate) use store::Store as LayoutFiles;

/// A part of a window a press lands on and stays on, though it is no button
/// and reacts to no pointer: a list, so a press on its rows or headings never
/// drags its window.
#[derive(Component)]
pub(crate) struct KeepsPress;

/// An item's place: a press on it picks the item up or puts the cursor's
/// down as it begins, unless a hold picks up from it.
#[derive(Clone, Component)]
#[require(crate::clicks::OnPress)]
pub(crate) struct SlotButton(pub(crate) eq_client_core::inventory::InventorySlot);

/// The close button of a chat window other than the main one.
#[derive(Component)]
pub(crate) struct CloseGroup(pub(crate) WindowId);

/// Prevents pointer dragging without disabling the window's contents.
#[derive(Component)]
pub(crate) struct PositionLocked;

/// Restores saved positions before layout and constrains measured frames afterward;
/// placements persist between runs per character. Orders the floating windows,
/// opens and closes the toggled ones and hides the ones the player hid. `Chat`
/// holds the chat windows, whose tabs are kept with their places.
pub(super) fn register_layout<Chat>(app: &mut App)
where
    Chat: HoldsGroups + Component<Mutability = bevy::ecs::component::Mutable>,
{
    app.init_resource::<ShownFiles>()
        .init_resource::<LayoutFiles>()
        .init_resource::<Covered>();
    latency::install(app);
    menu::install(app);
    context::install(app);
    app.add_systems(
        Update,
        (
            stack::raise,
            stack::toggle,
            stack::hide,
            stack::light_selector,
        )
            .chain()
            .after(super::escape::Routed)
            .in_set(super::Stage::Route),
    );
    app.add_systems(
        PostUpdate,
        (stack::raise_opened, stack::restack)
            .chain()
            .before(layout::remember)
            .before(bevy::ui::UiSystems::Stack),
    );
    app.add_systems(Update, store::persist::<Chat>.in_set(super::Slot::Ahead));
    // Once the profile follows the character playing and before anything
    // opens a window this frame, so a character's windows start as they
    // were left and a pet arriving with the character still opens its own.
    app.add_systems(
        Update,
        show::persist
            .after(crate::profile_files::follow)
            .in_set(super::Stage::Settings),
    );
    app.add_systems(
        PostUpdate,
        block_clicks.after(layout::keep_back).before(Constrained),
    );
    // Restore saved placement before reflowing a rebuilt window.
    app.add_systems(
        PostUpdate,
        (
            layout::remember,
            layout::keep_back,
            crate::skinned::fit_pages,
            crate::skinned::reflow_layout,
        )
            .chain()
            .before(bevy::ui::UiSystems::Layout),
    );
    app.configure_sets(
        PostUpdate,
        bevy::camera::visibility::VisibilitySystems::VisibilityPropagate.after(layout::keep_back),
    );
    layout::install_constraint(app);
}

/// The window a drag surface belongs to, which keys its saved placement.
#[derive(Component)]
pub(super) struct LayoutKey(WindowId);

/// Gives a passive panel its window's identity, which survives HUD
/// reconstruction and keys its saved placement.
pub(super) fn identify(commands: &mut Commands, frame: Entity, id: WindowId) {
    commands.entity(frame).insert((LayoutKey(id), id));
}

/// A node where the registry says this window opens.
pub(crate) fn placed(id: WindowId, mut node: Node) -> Node {
    id.describe().placement.apply(&mut node);
    node
}

/// Spawns a window's frame where the registry says it opens, in its layer,
/// with its id and background and, for a titled window, its title bar; the
/// caller adds its own markers and body after the title bar.
pub(crate) fn frame(commands: &mut Commands, id: WindowId, mut node: Node) -> Entity {
    let description = id.describe();
    description.placement.apply(&mut node);
    node.border = UiRect::all(px(1));
    let frame = commands
        .spawn((
            node,
            theme::surface(),
            GlobalZIndex(description.layer.base()),
            Frame::default(),
            id,
        ))
        .id();
    if !description.title.is_empty() {
        commands
            .entity(frame)
            .with_children(|parent| title_bar(parent, frame, id));
    }
    frame
}

/// Gives a native frame the shared resize behavior and a stable layout scope.
/// The title bar still owns the frame's placement key.
pub(crate) fn resizable_frame(
    commands: &mut Commands,
    id: WindowId,
    mut node: Node,
    authored: Vec2,
    scope: u64,
) -> Entity {
    node.width = px(authored.x);
    node.height = px(authored.y);
    let least = |value| match value {
        Val::Px(value) if value.is_finite() => value,
        _ => 0.0,
    };
    let floor = Vec2::new(least(node.min_width), least(node.min_height));
    let entity = frame(commands, id, node);
    let mut state = Frame::default();
    state.sizing(Some(scope), authored, floor);
    commands
        .entity(entity)
        .insert((state, Button, DragHandle(entity)));
    entity
}

/// How high the resize border lies among a frame's own children. The title
/// bar's buttons lie above it and keep their presses.
pub(crate) const RESIZE_BORDER: i32 = 100;

/// The resize border sits above what a resizable window holds, so an edge
/// press resizes it where a scrollbar, a list or the map reaches the edge.
pub(crate) fn resize_border(parent: &mut ChildSpawnerCommands, frame: Entity) {
    for (left, top, right, bottom, width, height) in [
        (px(0), px(0), Val::Auto, px(0), px(6), Val::Auto),
        (Val::Auto, px(0), px(0), px(0), px(6), Val::Auto),
        (px(6), px(0), px(6), Val::Auto, Val::Auto, px(6)),
        (px(6), Val::Auto, px(6), px(0), Val::Auto, px(6)),
    ] {
        parent.spawn((
            Button,
            DragHandle(frame),
            ZIndex(RESIZE_BORDER),
            Node {
                position_type: PositionType::Absolute,
                left,
                top,
                right,
                bottom,
                width,
                height,
                ..default()
            },
        ));
    }
}

/// Visible windows and standalone controls consume pointer input before the world.
pub(super) type PointerSurface = Or<(With<Frame>, With<Button>)>;

/// The layout rectangle in logical pixels for an axis-aligned UI node.
pub(super) fn logical_rect(node: &ComputedNode, transform: &UiGlobalTransform) -> Rect {
    let scale = node.inverse_scale_factor();
    Rect::from_center_size(transform.translation * scale, node.size() * scale)
}

/// Whether a physical cursor position lies inside a laid-out UI node.
pub(super) fn contains(cursor: Vec2, transform: &UiGlobalTransform, node: &ComputedNode) -> bool {
    transform.try_inverse().is_some_and(|inverse| {
        inverse
            .transform_point2(cursor)
            .abs()
            .cmple(node.size() * 0.5)
            .all()
    })
}

#[derive(Component, Default)]
pub(super) struct Frame {
    minimized: bool,
    /// Moved or minimized by the player, so its placement is worth keeping.
    placed: bool,
    /// How far the constraint moved it after this frame's layout, in physical
    /// pixels ([`layout::carry`]).
    carried: Vec2,
    /// Whether it is drawn yet, once it shows.
    picture: layout::Picture,
    restored_display: Vec<(Entity, Display)>,
    restored_height: Option<(Val, Val)>,
    /// How tall a window drawn from the skin is when minimized: the bottom
    /// of its title bar, below which it is cut off.
    title_bottom: Option<f32>,
    /// Only an eligible effective layout may use this preference.
    size: Option<resize::Size>,
    resize_scope: Option<u64>,
    /// The scope an earlier version saved this layout's size under.
    former_scope: Option<u64>,
    layout_revision: u64,
    authored_size: Option<Vec2>,
    /// The least a resize leaves of the window, and the least saved size
    /// that is restored.
    floor: Vec2,
    /// Canonical position versus the last temporary measured projection.
    position_fit: Option<layout::Fit>,
    /// Screen and canvas used by this instance's cached automatic skin position.
    placement_canvas: Option<[UVec2; 2]>,
}

/// Minimum travel in logical pixels before a clickable surface starts dragging.
pub(crate) const DRAG_THRESHOLD: f32 = 6.0;

/// Drag handles which also act on a click leave a small motion to the click.
#[derive(Component)]
pub(crate) struct ClickableHandle;

#[derive(Component)]
pub(super) struct DragHandle(pub(crate) Entity);

impl Frame {
    pub(crate) fn resizable(&self) -> bool {
        !self.minimized && self.resize_scope.is_some()
    }
    pub(crate) fn full_height(&self, current: f32) -> f32 {
        match self.restored_height {
            Some((Val::Px(height), _)) if self.minimized => height,
            _ => current,
        }
    }
    /// Says whether the player may resize the window, the size it opens at
    /// and the least it may be left at.
    pub(crate) fn sizing(&mut self, scope: Option<u64>, authored: Vec2, floor: Vec2) {
        self.resize_scope = scope;
        self.former_scope = None;
        self.floor = floor.max(resize::MINIMUM);
        self.authored_size = scope.map(|_| authored);
        self.layout_revision = self.layout_revision.wrapping_add(1);
    }

    /// Takes over a size saved under this layout's `former` scope.
    pub(crate) fn formerly_scoped(&mut self, former: u64) {
        self.former_scope = Some(former);
        self.restore_size(self.size);
    }

    /// Takes a saved size, under the present scope where it was saved under
    /// the former one.
    fn restore_size(&mut self, size: Option<resize::Size>) {
        self.size = size.map(|mut size| {
            if Some(size.scope) == self.former_scope {
                size.scope = self.resize_scope.unwrap_or(size.scope);
            }
            size
        });
    }

    fn clear_size(&mut self, node: &mut Node) {
        self.size = None;
        if let Some(size) = self.authored_size {
            node.width = px(size.x);
            if self.minimized {
                let minimum = self
                    .restored_height
                    .map_or(Val::Auto, |(_, minimum)| minimum);
                self.restored_height = Some((px(size.y), minimum));
            } else {
                node.height = px(size.y);
            }
        }
    }

    pub(crate) fn preferred_size(&self) -> Option<Vec2> {
        self.size
            .filter(|size| Some(size.scope) == self.resize_scope && size.valid())
            .filter(|size| {
                let reached = size.reaches(self.floor);
                // A drag of one axis leaves the other as authored, which may
                // be less than the floor.
                let authored = self
                    .authored_size
                    .is_some_and(|original| original.x.to_bits() == size.dimensions.x.to_bits());
                (reached.x || authored) && reached.y
            })
            .map(|size| size.dimensions)
    }
    /// Whether only this frame's title bar is currently shown.
    pub(crate) const fn minimized(&self) -> bool {
        self.minimized
    }
    /// Whether the player moved or minimized the window, or its placement
    /// was restored, so it is not left where it opens.
    pub(crate) const fn placed(&self) -> bool {
        self.placed
    }

    /// Notes the screen and the canvas the skin's defaults are read for.
    /// Whether an untouched window takes its default again, on another screen
    /// size or scale. The windows then make room for each other as at a login.
    pub(crate) fn takes_default_again(
        &mut self,
        id: WindowId,
        [screen, canvas]: [Option<UVec2>; 2],
    ) -> bool {
        let (Some(screen), Some(canvas)) = (screen, canvas) else {
            return false;
        };
        let Some([old_screen, old_canvas]) = self.placement_canvas.replace([screen, canvas]) else {
            return false;
        };
        // Options hosts the slider. Keep its opening position during scale
        // edits; a newly opened frame uses the current logical viewport.
        let rescaled = old_canvas != canvas && id != WindowId::Options;
        !self.placed() && (old_screen != screen || rescaled)
    }

    pub(crate) fn refresh_position_fit(&mut self, node: &Node) {
        if let Some(fit) = &mut self.position_fit {
            fit.refresh_default(node);
        }
    }

    /// Notes where a window just drawn from the skin is cut off when
    /// minimized, and cuts it off there if it is minimized already.
    pub(crate) fn drawn_from_skin(&mut self, node: &mut Node, title_bottom: Option<f32>) {
        if self.placed
            && let Some(fit) = self.position_fit.take()
        {
            fit.restore(node);
        }
        self.position_fit = None;
        self.title_bottom = title_bottom;
        self.restored_height = None;
        if self.minimized {
            collapse_skinned(node, self);
        }
    }
}

/// Lets the player move a window by dragging anywhere on it that is not a
/// control, as the official client's windows move. The frame keys its own
/// placement, as its title bar did, so where it is dragged is kept.
pub(crate) fn drag_anywhere(commands: &mut Commands, frame: Entity, id: WindowId) {
    commands
        .entity(frame)
        .insert((Button, DragHandle(frame), LayoutKey(id)));
}

/// Direct placement requests for layout fixtures only.
#[cfg(test)]
#[derive(Resource, Default)]
pub(crate) struct Moves(pub(crate) Vec<(WindowId, Vec2)>);

/// Puts a frame at a place on screen, in logical pixels, kept within the
/// room the screen leaves it, as a drag leaves it: the player has placed it.
fn put(node: &mut Node, frame: &mut Frame, position: Vec2, room: Vec2) {
    let position = position.clamp(Vec2::ZERO, room.max(Vec2::ZERO));
    node.position_type = PositionType::Absolute;
    node.left = px(position.x);
    node.top = px(position.y);
    node.right = Val::Auto;
    node.bottom = Val::Auto;
    node.margin = UiRect::ZERO;
    frame.placed = true;
    frame.position_fit = None;
}

/// Seed a manual placement without the pointer in layout tests.
#[cfg(test)]
fn scripted_moves(
    mut moves: ResMut<Moves>,
    windows: Query<&Window, With<PrimaryWindow>>,
    mut frames: Query<(&WindowId, &mut Node, &ComputedNode, &mut Frame)>,
) {
    if moves.0.is_empty() {
        return;
    }
    let Ok(window) = windows.single() else {
        return;
    };
    moves.0.retain(|(id, to)| {
        let mut placed = false;
        for (_, mut node, computed, mut frame) in
            frames.iter_mut().filter(|(frame, ..)| *frame == id)
        {
            let room = (window.physical_size().as_vec2() - computed.size())
                * computed.inverse_scale_factor();
            put(&mut node, &mut frame, *to, room);
            placed = true;
        }
        !placed
    });
}

#[derive(Component)]
pub(super) struct TitleBar;

/// Forget the character's customized geometry for skinnable windows. Removing
/// Drawn makes even a reload of the same skin reapply its authored bounds.
pub(crate) fn reset_skin_placements(world: &mut World) {
    if let Some(mut layouts) = world.get_resource_mut::<Layouts>() {
        layouts.0.retain(|id, _| id.official().is_none());
    }
    let mut rebuild = Vec::new();
    for (entity, id, mut frame, mut node) in world
        .query::<(Entity, &WindowId, &mut Frame, &mut Node)>()
        .iter_mut(world)
    {
        if id.official().is_some() {
            frame.placed = false;
            frame.position_fit = None;
            frame.placement_canvas = None;
            frame.clear_size(&mut node);
            id.describe().placement.apply(&mut node);
            rebuild.push(entity);
        }
    }
    for entity in rebuild {
        world.entity_mut(entity).remove::<crate::skinned::Drawn>();
    }
}

/// A button that minimizes its window, or restores it.
#[derive(Component)]
pub(crate) struct Minimize(pub(crate) Entity);

#[derive(Component)]
pub(super) struct MinimizeLabel(Entity);

#[derive(Resource, Default)]
pub(super) struct DragState {
    /// The press and its original geometry, before it becomes a drag.
    waiting: Option<(Entity, ActiveDrag)>,
    active: Option<ActiveDrag>,
    /// The drag let go of this frame, if it was not ended early.
    dropped: Option<Dropped>,
    pub(crate) cursor: Option<bevy::window::SystemCursorIcon>,
}

/// A window drag that ended with its button's release.
#[derive(Clone, Copy)]
pub(crate) struct Dropped {
    pub(crate) frame: Entity,
    pub(crate) edges: Option<resize::Edges>,
    /// Whether it moved or resized the window.
    pub(crate) changed: bool,
}

impl DragState {
    /// The window under a drag, and the edges it moves, if not the whole.
    pub(crate) fn held(&self) -> Option<(Entity, Option<resize::Edges>)> {
        self.active.as_ref().map(|drag| (drag.frame, drag.edges))
    }

    pub(crate) const fn dropped(&self) -> Option<Dropped> {
        self.dropped
    }

    pub(crate) fn dragging(&self) -> bool {
        self.active.is_some()
    }
}

impl ActiveDrag {
    fn valid(&self, computed: &ComputedNode, frame: &Frame) -> bool {
        computed.inverse_scale_factor().to_bits() == self.inverse_scale.to_bits()
            && frame.layout_revision == self.layout_revision
            && frame.resize_scope == self.resize_scope
            && frame.minimized == self.minimized
    }
}

fn drag_cursor(edges: Option<resize::Edges>) -> bevy::window::SystemCursorIcon {
    use bevy::window::SystemCursorIcon;
    edges.map_or(SystemCursorIcon::Move, |edges| match (edges.x, edges.y) {
        (0, _) => SystemCursorIcon::NsResize,
        (_, 0) => SystemCursorIcon::EwResize,
        (-1, -1) | (1, 1) => SystemCursorIcon::NwseResize,
        _ => SystemCursorIcon::NeswResize,
    })
}

struct ActiveDrag {
    frame: Entity,
    cursor: Vec2,
    origin: Vec2,
    inverse_scale: f32,
    inverse: bevy::math::Affine2,
    cursor_physical: Vec2,
    /// Which pointer holds it.
    scripted: bool,
    basis: Mat2,
    size: Vec2,
    edges: Option<resize::Edges>,
    layout_revision: u64,
    resize_scope: Option<u64>,
    minimized: bool,
}

/// Marks a passive panel so its entire surface can be used to move it.
pub(super) fn passive(commands: &mut Commands, entity: Entity) {
    commands
        .entity(entity)
        .insert((Frame::default(), Button, DragHandle(entity)));
}

/// Converts a passive frame to a title-bar-driven interactive window.
pub(super) fn titled(commands: &mut Commands, entity: Entity, id: WindowId) {
    commands.entity(entity).remove::<(Button, DragHandle)>();
    commands.entity(entity).insert(id);
    commands
        .entity(entity)
        .with_children(|parent| title_bar(parent, entity, id));
}

/// Adds a compact drag bar and its minimize or close control.
pub(super) fn title_bar(parent: &mut ChildSpawnerCommands, frame: Entity, id: WindowId) {
    title_bar_with_label(parent, frame, id, id.describe().title);
}

/// Shared chrome for windows whose title comes from received content.
pub(crate) fn title_bar_with_label(
    parent: &mut ChildSpawnerCommands,
    frame: Entity,
    id: WindowId,
    title: &str,
) {
    parent
        .spawn((
            Button,
            DragHandle(frame),
            LayoutKey(id),
            TitleBar,
            Node {
                width: percent(100),
                min_height: px(22),
                padding: UiRect::horizontal(px(5)),
                justify_content: JustifyContent::SpaceBetween,
                align_items: AlignItems::Center,
                flex_shrink: 0.0,
                ..default()
            },
            BackgroundColor(theme::TITLE_BAR),
        ))
        .with_children(|bar| {
            bar.spawn(theme::text(title, Size::Small, theme::INK));
            // LargeDialogWindow has neither native title-box control. Its
            // offer-scoped response row remains the only dismissal surface.
            if id == WindowId::ServerDialog {
                return;
            }
            let mut button = bar.spawn((
                Button,
                crate::skinned::TitleBox {
                    window: id,
                    close: !id.can_minimize(),
                },
                Node {
                    width: px(20),
                    height: px(18),
                    justify_content: JustifyContent::Center,
                    align_items: AlignItems::Center,
                    ..default()
                },
                BackgroundColor(theme::BUTTON),
            ));
            if id.can_minimize() {
                button.insert(Minimize(frame)).with_children(|button| {
                    button.spawn((
                        MinimizeLabel(frame),
                        theme::text("_", Size::Body, theme::INK_BRIGHT),
                    ));
                });
            } else if matches!(id, WindowId::ChatGroup(_)) {
                button
                    .insert((CloseGroup(id), id.close_tooltip()))
                    .with_children(|button| {
                        button.spawn(theme::text("×", Size::Body, theme::INK_BRIGHT));
                    });
            } else {
                button
                    .insert((crate::skinned::Closes(id), id.close_tooltip()))
                    .with_children(|button| {
                        button.spawn(theme::text("×", Size::Body, theme::INK_BRIGHT));
                    });
            }
        });
}

/// Moves windows from their drag surfaces and collapses interactive window bodies.
#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
pub(super) fn input(
    mouse: Res<ButtonInput<MouseButton>>,
    windows: Query<&Window, With<PrimaryWindow>>,
    pointer: pointer::Pointer,
    handles: Query<(Entity, &Interaction, &DragHandle, Has<ClickableHandle>)>,
    mut clicks: ParamSet<(
        crate::clicks::Clicks<Minimize>,
        Option<ResMut<crate::clicks::LeftButton>>,
    )>,
    children: Query<&Children>,
    title_bars: Query<(), With<TitleBar>>,
    mut frames: Query<(&mut Node, &ComputedNode, &UiGlobalTransform, &mut Frame)>,
    mut child_nodes: Query<&mut Node, Without<Frame>>,
    mut labels: Query<(&MinimizeLabel, &mut Text)>,
    mut drag: ResMut<DragState>,
    locked: Query<(), With<PositionLocked>>,
    profile: Option<Res<crate::profile_files::Profile>>,
    skin: Option<Res<crate::skin::UiSkin>>,
    holds: Option<Res<crate::clicks::Holds>>,
    scale: Option<Res<UiScale>>,
) {
    drag.dropped = None;
    drag.cursor = None;
    // A press below the threshold neither owns placement nor produces a
    // drop on release. Recheck it like any other drag while still held.
    let mut click = None;
    if let Some((entity, pending)) = drag.waiting.take()
        && mouse.pressed(MouseButton::Left)
        && !mouse.just_pressed(MouseButton::Left)
        && handles.contains(entity)
    {
        click = Some(entity);
        drag.active = Some(pending);
    }
    if profile.as_ref().is_some_and(DetectChanges::is_changed)
        || skin.as_ref().is_some_and(DetectChanges::is_changed)
        || scale.as_ref().is_some_and(DetectChanges::is_changed)
    {
        drag.active = None;
    }
    let Ok(window) = windows.single() else {
        drag.active = None;
        return;
    };
    for Minimize(frame) in clicks.p0().iter() {
        let Ok((mut node, _, _, mut state)) = frames.get_mut(*frame) else {
            continue;
        };
        state.minimized = !state.minimized;
        state.placed = true;
        collapse(
            &mut node,
            &mut state,
            children.get(*frame).ok(),
            &title_bars,
            &mut child_nodes,
        );
        for (label, mut text) in &mut labels {
            if label.0 == *frame {
                text.0 = if state.minimized { "+" } else { "_" }.into();
            }
        }
    }

    let point = pointer.point();
    if mouse.just_released(MouseButton::Left) || !mouse.pressed(MouseButton::Left) {
        drag.dropped = drag
            .active
            .take()
            .filter(|_| mouse.just_released(MouseButton::Left))
            .and_then(|active| {
                let (_, computed, _, frame) = frames.get(active.frame).ok()?;
                active.valid(computed, frame).then(|| Dropped {
                    frame: active.frame,
                    edges: active.edges,
                    changed: match active.edges {
                        Some(_) => frame
                            .preferred_size()
                            .is_some_and(|size| size != active.size),
                        None => frame.placed,
                    },
                })
            });
    }
    // One pointer never carries on a drag the other began.
    if drag
        .active
        .as_ref()
        .zip(point)
        .is_some_and(|(active, point)| active.scripted != point.scripted)
    {
        drag.active = None;
    }
    let cursor = point.map(|point| point.at);
    if drag.active.is_none()
        && !mouse.pressed(MouseButton::Left)
        && let Some(cursor) = cursor
        && let Some((_, _, handle, _)) = handles
            .iter()
            .find(|(_, interaction, _, _)| **interaction == Interaction::Hovered)
        && !locked.contains(handle.0)
        && let Ok((_, computed, transform, state)) = frames.get(handle.0)
        && let Some(inverse) = transform.try_inverse()
    {
        let local = (inverse.transform_point2(cursor) + computed.size() * 0.5)
            * computed.inverse_scale_factor();
        let edges = state
            .resizable()
            .then(|| resize::Edges::at(local, computed.size() * computed.inverse_scale_factor()))
            .flatten();
        drag.cursor = Some(drag_cursor(edges));
    }
    if mouse.just_pressed(MouseButton::Left)
        && !holds.as_ref().is_some_and(|holds| holds.taken)
        && let Some(pointer::Point {
            at: cursor,
            scripted,
        }) = point
        && let Some((entity, _, &DragHandle(frame), clickable)) = handles
            .iter()
            .find(|(_, interaction, _, _)| **interaction == Interaction::Pressed)
        && let Ok((node, computed, transform, state)) = frames.get(frame)
        && !locked.contains(frame)
        && let Some(inverse) = transform.try_inverse()
    {
        let local = (inverse.transform_point2(cursor) + computed.size() * 0.5)
            * computed.inverse_scale_factor();
        let size = computed.size() * computed.inverse_scale_factor();
        let edges = state
            .resizable()
            .then(|| resize::Edges::at(local, size))
            .flatten();
        let size = edges.map_or(size, |edges| edges.start_size(size, node));
        click = clickable.then_some(entity);
        drag.active = Some(ActiveDrag {
            frame,
            cursor: inverse.transform_point2(cursor) * computed.inverse_scale_factor(),
            origin: match (edges, node.left, node.top) {
                (Some(_), Val::Px(left), Val::Px(top)) if node.margin == UiRect::ZERO => {
                    Vec2::new(left, top)
                }
                _ => {
                    (transform.translation - computed.size() * 0.5)
                        * computed.inverse_scale_factor()
                }
            },
            inverse_scale: computed.inverse_scale_factor(),
            inverse,
            cursor_physical: cursor,
            scripted,
            basis: transform.matrix2,
            size,
            edges,
            layout_revision: state.layout_revision,
            resize_scope: state.resize_scope,
            minimized: state.minimized,
        });
    }
    let Some(active) = drag.active.as_ref() else {
        return;
    };
    if locked.contains(active.frame) {
        drag.active = None;
        return;
    }
    let Some(cursor) = cursor else {
        drag.active = None;
        return;
    };
    if let Ok((mut node, computed, _, mut frame)) = frames.get_mut(active.frame) {
        if !active.valid(computed, &frame) {
            drag.active = None;
            return;
        }
        if let Some(entity) = click {
            if cursor.distance(active.cursor_physical) * active.inverse_scale < DRAG_THRESHOLD {
                drag.waiting = drag.active.take().map(|press| (entity, press));
                return;
            }
            // Claim this control once. Returning to the starting point is
            // still a drag and does not give the release back to the click.
            if let Some(mut left) = clicks.p1() {
                left.claim(entity);
            }
        }
        let delta = active.inverse.transform_point2(cursor) * active.inverse_scale - active.cursor;
        let edges = active.edges;
        // The feedback comes from this same owner, even off the frame.
        // Set it after using `active`, to keep the state borrow disjoint.
        if let Some(edges) = edges {
            let resized = edges.dragged(
                Rect::from_corners(active.origin, active.origin + active.size),
                delta,
                frame.floor,
            );
            // The UI transform acts about the frame's center. Compensate that
            // center's size change so the opposite rendered edges stay put.
            let half_change = (resized.size() - active.size) * 0.5;
            let position = active.origin
                + active.basis * (resized.min - active.origin + half_change)
                - half_change;
            if (node.left, node.top, node.width, node.height)
                != (
                    px(position.x),
                    px(position.y),
                    px(resized.width()),
                    px(resized.height()),
                )
            {
                node.position_type = PositionType::Absolute;
                node.left = px(position.x);
                node.top = px(position.y);
                node.right = Val::Auto;
                node.bottom = Val::Auto;
                node.margin = UiRect::ZERO;
                node.width = px(resized.width());
                node.height = px(resized.height());
                frame.size = active.resize_scope.map(|scope| resize::Size {
                    scope,
                    dimensions: resized.size(),
                });
                frame.placed = true;
                frame.position_fit = None;
            }
        } else {
            let position = active.origin + (cursor - active.cursor_physical) * active.inverse_scale;
            let room = (window.physical_size().as_vec2() - computed.size()) * active.inverse_scale;
            put(&mut node, &mut frame, position, room);
        }
        drag.cursor = Some(drag_cursor(edges));
    } else {
        drag.active = None;
    }
}

type NewSurface = Or<(
    Added<Frame>,
    Added<Button>,
    Added<Interaction>,
    Added<KeepsPress>,
)>;

/// Window frames and controls keep the clicks that land on them, so nothing drawn
/// beneath (such as another window's buttons, or a skinned window's frame, which a
/// press drags) is pressed through them. Every node that reacts to the pointer is
/// a control, as is a part marked to keep its press. A node passes clicks on by
/// default, and a button added to an existing node keeps that.
pub(crate) fn block_clicks(mut policies: Query<&mut FocusPolicy, NewSurface>) {
    for mut policy in &mut policies {
        if *policy != FocusPolicy::Block {
            *policy = FocusPolicy::Block;
        }
    }
}

/// Scrolls a node's content by `delta` logical pixels (positive scrolls up),
/// within its content: Bevy clamps only the drawn offset, so an unclamped position
/// would leave dead travel to scroll back through.
pub(super) fn scroll_by(position: &mut ScrollPosition, node: &ComputedNode, delta: f32) {
    let maximum = ((node.content_size().y - node.size().y) * node.inverse_scale_factor()).max(0.0);
    let y = (position.y - delta).clamp(0.0, maximum);
    if y.to_bits() != position.y.to_bits() {
        position.y = y;
    }
}

/// Draws what a node scrolls where this position has it, for a position known
/// only once the layout ran: moves it as far as the next layout will.
pub(super) fn draw_scrolled(
    entity: Entity,
    (node, position): (&mut Mut<ComputedNode>, f32),
    children: &Query<&Children>,
    laid: &mut Query<&mut UiGlobalTransform>,
) {
    // As the layout takes it: within the content, in whole pixels.
    let most = (node.content_size().y - node.size().y).max(0.0);
    let to = (position * node.inverse_scale_factor().recip())
        .clamp(0.0, most)
        .floor();
    let down = node.scroll_position.y - to;
    if !node.set_field(|node| &mut node.scroll_position.y, to) {
        return;
    }
    move_laid(
        children.iter_descendants(entity),
        Vec2::new(0.0, down),
        laid,
    );
}

/// Moves nodes from where the layout put them, in physical pixels.
fn move_laid(
    nodes: impl Iterator<Item = Entity>,
    by: Vec2,
    laid: &mut Query<&mut UiGlobalTransform>,
) {
    let moved = Affine2::from_translation(by);
    for node in nodes {
        if let Ok(mut transform) = laid.get_mut(node) {
            *transform = (moved * Affine2::from(*transform)).into();
        }
    }
}

/// Applies minimized state using the current entity's body and original dimensions.
fn collapse(
    node: &mut Node,
    state: &mut Frame,
    children: Option<&Children>,
    title_bars: &Query<(), With<TitleBar>>,
    child_nodes: &mut Query<&mut Node, Without<Frame>>,
) {
    if state.title_bottom.is_some() {
        collapse_skinned(node, state);
        return;
    }
    if state.minimized {
        state.restored_height = Some((node.height, node.min_height));
        node.height = Val::Auto;
        node.min_height = Val::Auto;
        if let Some(children) = children {
            for child in children {
                if !title_bars.contains(*child)
                    && let Ok(mut node) = child_nodes.get_mut(*child)
                {
                    state.restored_display.push((*child, node.display));
                    node.display = Display::None;
                }
            }
        }
    } else {
        if let Some((height, min_height)) = state.restored_height.take() {
            node.height = height;
            node.min_height = min_height;
        }
        for (child, display) in state.restored_display.drain(..) {
            if let Ok(mut node) = child_nodes.get_mut(child) {
                node.display = display;
            }
        }
    }
}

/// Minimizes a window drawn from the skin to its title bar, cutting off
/// what lies below, or restores it; its own pieces stay as they are.
fn collapse_skinned(node: &mut Node, state: &mut Frame) {
    let Some(bottom) = state.title_bottom else {
        return;
    };
    if state.minimized {
        if state.restored_height.is_none() {
            state.restored_height = Some((node.height, node.min_height));
        }
        node.height = px(bottom);
        node.min_height = Val::Auto;
        node.overflow = Overflow::clip();
    } else {
        if let Some((height, min_height)) = state.restored_height.take() {
            node.height = height;
            node.min_height = min_height;
        }
        node.overflow = Overflow::visible();
    }
}

#[cfg(test)]
mod tests;
