//! Shared world-input blocking using the renderer's visible UI geometry, and the
//! one reader of the mouse wheel.
use bevy::{
    ecs::{message::MessageCursor, system::SystemParam},
    input::mouse::{MouseScrollUnit, MouseWheel},
    prelude::*,
    ui::ComputedStackIndex,
    window::{CursorMoved, PrimaryWindow, WindowEvent},
};

/// Pixels one wheel line scrolls.
pub(crate) const LINE_PIXELS: f32 = 24.0;

/// A surface the mouse wheel scrolls when it is the topmost under the pointer:
/// a scrolling list, a window that scrolls as a whole, or the chat.
#[derive(Component, Default)]
pub(crate) struct TakesWheel;

/// Where the pointer is this frame, and whose it is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Point {
    /// In physical window pixels.
    pub(crate) at: Vec2,
    /// A running script's own pointer, not the player's.
    pub(crate) scripted: bool,
}

impl Point {
    /// Whether a press by `presser` may dismiss what this point opened (see
    /// [`yields`]).
    pub(crate) fn yields_to(self, presser: Option<Self>) -> bool {
        yields(
            self.scripted,
            presser.is_some_and(|presser| presser.scripted),
        )
    }
}

/// Whether input by a script or the player may dismiss what one of them
/// opened: the player's always does, a script's only what a script opened.
pub(crate) const fn yields(opened_by_script: bool, script: bool) -> bool {
    opened_by_script || !script
}

/// The one answer to where the pointer is. A script's pointer and the
/// player's stay two separate sources: the script's counts only while the
/// script points and the player gives no input, and nothing moves the
/// player's. A press begun by one is never carried on by the other, so a
/// system that keeps a press keeps its [`Point::scripted`] with it.
#[derive(SystemParam)]
pub(crate) struct Pointer<'w, 's> {
    windows: Query<'w, 's, &'static Window, With<PrimaryWindow>>,
    script: Option<Res<'w, crate::script::Script>>,
    authored: Option<Res<'w, crate::script::AuthoredInput>>,
    placed: Option<Res<'w, crate::script::ScriptPointer>>,
    native: Option<Res<'w, crate::script::BackgroundInput>>,
}

impl Pointer<'_, '_> {
    /// The pointer, or none outside the window.
    pub(crate) fn point(&self) -> Option<Point> {
        let window = self.windows.single().ok()?;
        // The player decides first: in the frame they take over, the script
        // still lets go of what it held, and that is no pointing of its own.
        let scripted = !self.native.as_ref().is_some_and(|native| native.busy())
            && (self.authored.as_ref().is_some_and(|input| input.points())
                || self.script.as_ref().is_some_and(|script| script.points()));
        let at = match self.placed.as_ref().filter(|_| scripted) {
            Some(placed) => placed.0 * window.scale_factor(),
            None if scripted => return None,
            None => window.physical_cursor_position()?,
        };
        Some(Point { at, scripted })
    }
}

/// Gives the pointer its place back when it is over the window again without
/// having moved.
///
/// Another window that opens over a resting pointer takes it from ours. Once
/// that window is gone, winit tells that the pointer entered, but not where,
/// because it is where it last was, and Bevy knows no place for it until it
/// moves. Until then the wheel, hovering and tooltips would do nothing.
fn come_back(
    mut windows: Query<(Entity, &mut Window), With<PrimaryWindow>>,
    mut events: ResMut<Messages<WindowEvent>>,
    mut moves: MessageWriter<CursorMoved>,
    mut read: Local<MessageCursor<WindowEvent>>,
    mut last: Local<Option<Vec2>>,
) {
    let Ok((entity, mut window)) = windows.single_mut() else {
        return;
    };
    let mut entered = false;
    for event in read.read(&events) {
        match event {
            WindowEvent::CursorMoved(to) if to.window == entity => {
                *last = Some(to.position);
                entered = false;
            }
            WindowEvent::CursorEntered(at) if at.window == entity => entered = true,
            WindowEvent::CursorLeft(left) if left.window == entity => entered = false,
            _ => (),
        }
    }
    let Some(position) = last.filter(|_| entered && window.physical_cursor_position().is_none())
    else {
        return;
    };
    let at = (position * window.scale_factor()).as_dvec2();
    // Unmarked, because Bevy moves the player's mouse to a place written here.
    window
        .bypass_change_detection()
        .set_physical_cursor_position(Some(at));
    let back = CursorMoved {
        window: entity,
        position,
        delta: None,
    };
    events.write(back.clone().into());
    moves.write(back);
}

/// This frame's wheel turn and the one surface it belongs to.
#[derive(Resource, Default)]
pub(crate) struct Wheel {
    /// Pixels to scroll, upward positive.
    pub(crate) pixels: f32,
    /// The same turn in wheel lines, for zooming the camera.
    pub(crate) lines: f32,
    /// The topmost visible surface under the pointer that takes the wheel;
    /// with none, the wheel zooms the camera.
    pub(crate) surface: Option<Entity>,
}

/// The surfaces that take the wheel, with where they are drawn and how high.
type WheelSurfaces<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static UiGlobalTransform,
        &'static ComputedNode,
        &'static ComputedStackIndex,
        Option<&'static InheritedVisibility>,
    ),
    With<TakesWheel>,
>;

/// Reads the wheel once, the script's turn in a frame it makes one and the
/// player's otherwise, and gives it to the topmost surface under the pointer
/// that takes it, so one turn scrolls one thing. One that another window
/// covers there is not under the pointer: the turn does nothing on a window
/// with nothing to scroll.
pub(crate) fn wheel(
    mut events: MessageReader<MouseWheel>,
    scripted: Option<Res<crate::script::WorldInput>>,
    pointer: Pointer,
    surfaces: WheelSurfaces,
    ui: PointerUi,
    mut wheel: ResMut<Wheel>,
) {
    let (mut pixels, mut lines) = (0.0, 0.0);
    for event in events.read() {
        match event.unit {
            MouseScrollUnit::Line => {
                lines += event.y;
                pixels += event.y * LINE_PIXELS;
            }
            MouseScrollUnit::Pixel => {
                lines += event.y / LINE_PIXELS;
                pixels += event.y;
            }
        }
    }
    if let Some(turn) = scripted.and_then(|input| input.wheel) {
        lines = turn;
        pixels = turn * LINE_PIXELS;
    }
    *wheel = Wheel {
        pixels,
        lines,
        surface: pointer.point().and_then(|Point { at: cursor, .. }| {
            let top = (pixels != 0.0).then(|| ui.top_at(cursor)).flatten();
            surfaces
                .iter()
                .filter(|(entity, transform, node, stack, visibility)| {
                    visibility.is_none_or(|visibility| visibility.get())
                        && super::contains(cursor, transform, node)
                        && !top.is_some_and(|top| ui.buries(top, *entity, stack))
                })
                .max_by_key(|(_, _, _, stack, ..)| stack.0)
                .map(|(entity, ..)| entity)
        }),
    };
}

/// Scrolls after everything that turns the wheel or takes the turn away: the
/// wheel itself and a scrollbar's press.
pub(crate) fn register(app: &mut App) {
    app.add_message::<WindowEvent>()
        .add_message::<CursorMoved>()
        .add_systems(
            PreUpdate,
            come_back
                .in_set(crate::InputPhase::Devices)
                .before(crate::script::pointer::remember_pointer),
        )
        .add_systems(
            Update,
            scroll
                .after(wheel)
                .after(crate::skinned::scrollbar::scroll)
                .in_set(crate::Stage::Typing),
        );
}

/// Scrolls the surface the wheel turns, for every surface whose content
/// scrolls up and down. One that does something else with the wheel, as the
/// map zooms and the chat pages its lines, does not scroll its own content,
/// and reads [`Wheel`] itself.
pub(crate) fn scroll(
    wheel: Res<Wheel>,
    mut surfaces: Query<(&Node, &ComputedNode, &mut ScrollPosition), With<TakesWheel>>,
) {
    if let Some(surface) = wheel.surface
        && let Ok((node, computed, mut position)) = surfaces.get_mut(surface)
        && node.overflow.y == OverflowAxis::Scroll
    {
        super::scroll_by(&mut position, computed, wheel.pixels);
    }
}

type Surfaces<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static UiGlobalTransform,
        &'static ComputedNode,
        Option<&'static InheritedVisibility>,
        Option<&'static ComputedStackIndex>,
    ),
    Or<(super::PointerSurface, With<super::KeepsPress>)>,
>;

#[derive(SystemParam)]
pub(crate) struct PointerUi<'w, 's> {
    script: Option<Res<'w, crate::script::Script>>,
    drag: Option<Res<'w, super::DragState>>,
    geometry: WorldUi<'w, 's>,
}

/// Read-only world hit geometry, reusable without borrowing script ownership.
#[derive(SystemParam)]
pub(crate) struct WorldUi<'w, 's> {
    surfaces: Surfaces<'w, 's>,
    clips: Query<'w, 's, Option<&'static CalculatedClip>>,
    parents: Query<'w, 's, &'static ChildOf, Without<bevy::ui::OverrideClip>>,
}

impl PointerUi<'_, '_> {
    /// Blocks native world input while the script owns it, otherwise matching
    /// UI hit testing, including rounded corners and ancestor scroll clipping.
    pub fn contains(&self, cursor: Vec2) -> bool {
        // A semantic UI click must not also target the world under the idle
        // physical pointer. Native activity hands ownership back before focus.
        self.script
            .as_ref()
            .is_some_and(|script| script.background_owns_input())
            || self.covers(cursor)
    }

    /// Whether a window or a drag covers this point, whoever points: what a
    /// script's own scene click checks, since it owns the input it points
    /// with (checklist 6.587).
    pub fn covers(&self, cursor: Vec2) -> bool {
        self.drag.as_ref().is_some_and(|drag| drag.active.is_some())
            || self.top_at(cursor).is_some()
    }

    /// Whether the hit surface belongs to this window or is the window itself.
    pub(crate) fn descends_from(&self, mut entity: Entity, ancestor: Entity) -> bool {
        while entity != ancestor {
            let Ok(parent) = self.geometry.parents.get(entity) else {
                return false;
            };
            entity = parent.parent();
        }
        true
    }

    /// Whether `top`, the hit surface, belongs to another window than
    /// `below` and is drawn over it.
    fn buries(&self, top: Entity, below: Entity, stack: &ComputedStackIndex) -> bool {
        let over = self
            .geometry
            .surfaces
            .get(top)
            .is_ok_and(|(.., top)| top.is_some_and(|top| top.0 > stack.0));
        over && self.window_of(top) != self.window_of(below)
    }

    /// The window a node is drawn in: the root of its tree.
    fn window_of(&self, entity: Entity) -> Entity {
        self.geometry
            .parents
            .iter_ancestors(entity)
            .last()
            .unwrap_or(entity)
    }

    /// The frontmost control or blocking panel at an event's original position.
    /// This also works when several pointer events arrive in one rendered frame.
    pub(crate) fn top_at(&self, cursor: Vec2) -> Option<Entity> {
        self.geometry.top_at(cursor)
    }
}

impl WorldUi<'_, '_> {
    /// The frontmost visible blocking world-input surface.
    pub(crate) fn top_at(&self, cursor: Vec2) -> Option<Entity> {
        self.surfaces
            .iter()
            .filter(|(entity, transform, node, visibility, _)| {
                visibility.is_none_or(|visibility| visibility.get())
                    && node.size().cmpgt(Vec2::ZERO).all()
                    && node.contains_point(**transform, cursor)
                    && self
                        .clips
                        .get(*entity)
                        .is_ok_and(|clip| clip.is_none_or(|clip| clip.contains_point(cursor)))
            })
            .max_by_key(|(.., stack)| stack.map_or(0, |stack| stack.0))
            .map(|(entity, ..)| entity)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::controls_base::Button;

    #[derive(Resource, Default)]
    struct Hit(bool);

    #[test]
    fn the_wheel_scrolls_only_the_chat_under_the_frontmost_surface() {
        let mut app = App::new();
        app.init_resource::<Wheel>()
            .add_message::<MouseWheel>()
            .add_systems(Update, wheel);
        let mut window = Window::default();
        window.set_physical_cursor_position(Some(bevy::math::DVec2::splat(50.0)));
        let window = app.world_mut().spawn((window, PrimaryWindow)).id();
        let mut panel = |stack| {
            app.world_mut()
                .spawn((
                    crate::chat::Panel,
                    super::super::Frame::default(),
                    TakesWheel,
                    ComputedNode {
                        size: Vec2::splat(200.0),
                        ..default()
                    },
                    UiGlobalTransform::from_translation(Vec2::splat(50.0)),
                    ComputedStackIndex(stack),
                    InheritedVisibility::VISIBLE,
                ))
                .id()
        };
        let back = panel(1);
        let front = panel(2);
        let child = app
            .world_mut()
            .spawn((
                Button,
                ChildOf(front),
                ComputedNode {
                    size: Vec2::splat(40.0),
                    ..default()
                },
                UiGlobalTransform::from_translation(Vec2::splat(50.0)),
                ComputedStackIndex(3),
                InheritedVisibility::VISIBLE,
            ))
            .id();
        let cover = app
            .world_mut()
            .spawn((
                super::super::Frame::default(),
                ComputedNode {
                    size: Vec2::splat(60.0),
                    ..default()
                },
                UiGlobalTransform::from_translation(Vec2::splat(50.0)),
                ComputedStackIndex(4),
                InheritedVisibility::VISIBLE,
            ))
            .id();
        let turn = |app: &mut App| {
            app.world_mut().write_message(MouseWheel {
                unit: MouseScrollUnit::Line,
                phase: bevy::input::touch::TouchPhase::Moved,
                x: 0.0,
                y: 1.0,
                window,
            });
            app.update();
            app.world().resource::<Wheel>().surface
        };
        assert_eq!(turn(&mut app), None);
        app.world_mut().despawn(cover);
        assert_eq!(turn(&mut app), Some(front));
        app.world_mut().despawn(child);
        app.world_mut().despawn(front);
        assert_eq!(turn(&mut app), Some(back));
    }

    #[test]
    fn a_window_over_a_list_keeps_the_wheel_from_it() {
        let mut app = App::new();
        app.init_resource::<Wheel>()
            .add_message::<MouseWheel>()
            .add_systems(Update, wheel);
        let mut window = Window::default();
        window.set_physical_cursor_position(Some(bevy::math::DVec2::splat(50.0)));
        let window = app.world_mut().spawn((window, PrimaryWindow)).id();
        let shown = |stack| {
            (
                ComputedNode {
                    size: Vec2::splat(100.0),
                    ..default()
                },
                UiGlobalTransform::from_translation(Vec2::splat(50.0)),
                ComputedStackIndex(stack),
                InheritedVisibility::VISIBLE,
            )
        };
        let world = app.world_mut();
        let panel = world.spawn((super::super::Frame::default(), shown(1))).id();
        // A press on the list's box stays there, and its rows lie inside it.
        let frame = world
            .spawn((super::super::KeepsPress, shown(2), ChildOf(panel)))
            .id();
        let list = world.spawn((TakesWheel, shown(3), ChildOf(frame))).id();
        let row = world.spawn((Button, shown(4), ChildOf(list))).id();
        let beneath = world.spawn((super::super::Frame::default(), shown(0))).id();
        let turn = |app: &mut App| {
            app.world_mut().write_message(MouseWheel {
                unit: MouseScrollUnit::Line,
                phase: bevy::input::touch::TouchPhase::Moved,
                x: 0.0,
                y: 1.0,
                window,
            });
            app.update();
            app.world().resource::<Wheel>().surface
        };
        assert_eq!(turn(&mut app), Some(list), "over a row");
        app.world_mut().despawn(row);
        assert_eq!(turn(&mut app), Some(list), "between the rows");
        // The other window comes to the front, with nothing in it to scroll.
        app.world_mut()
            .entity_mut(beneath)
            .insert(ComputedStackIndex(5));
        assert_eq!(turn(&mut app), None, "under another window");
    }

    #[test]
    fn only_a_surface_that_scrolls_its_content_is_scrolled() {
        let mut app = App::new();
        app.init_resource::<Wheel>().add_systems(Update, scroll);
        let mut surface = |overflow| {
            app.world_mut()
                .spawn((
                    TakesWheel,
                    Node {
                        overflow,
                        ..default()
                    },
                    ComputedNode {
                        size: Vec2::splat(100.0),
                        content_size: Vec2::splat(300.0),
                        inverse_scale_factor: 1.0,
                        ..default()
                    },
                ))
                .id()
        };
        let list = surface(Overflow::scroll_y());
        let other = surface(Overflow::scroll_y());
        let map = surface(Overflow::clip());
        let mut turn = |surface, pixels| {
            *app.world_mut().resource_mut::<Wheel>() = Wheel {
                pixels,
                lines: 0.0,
                surface,
            };
            app.update();
            [list, other, map].map(|entity| app.world().get::<ScrollPosition>(entity).unwrap().y)
        };
        assert_eq!(turn(Some(list), -72.0), [72.0, 0.0, 0.0]);
        assert_eq!(turn(Some(map), -72.0), [72.0, 0.0, 0.0]);
        assert_eq!(turn(None, -72.0), [72.0, 0.0, 0.0]);
        // No further than the content's last page, nor above its first.
        assert_eq!(turn(Some(list), -900.0), [200.0, 0.0, 0.0]);
        assert_eq!(turn(Some(list), 900.0), [0.0, 0.0, 0.0]);
    }

    #[test]
    fn clipped_and_hidden_controls_do_not_block_world_input() {
        let mut app = App::new();
        app.init_resource::<Hit>().add_systems(
            Update,
            (
                bevy::ui::update::update_clipping_system,
                |ui: PointerUi, mut hit: ResMut<Hit>| {
                    hit.0 = ui.contains(Vec2::splat(50.0));
                },
            )
                .chain(),
        );
        let parent = app
            .world_mut()
            .spawn((
                Node {
                    overflow: Overflow::clip(),
                    ..default()
                },
                ComputedNode {
                    size: Vec2::splat(40.0),
                    ..default()
                },
                UiGlobalTransform::default(),
            ))
            .id();
        let button = app
            .world_mut()
            .spawn((
                Button,
                InheritedVisibility::VISIBLE,
                ComputedNode {
                    size: Vec2::splat(200.0),
                    ..default()
                },
                UiGlobalTransform::default(),
                ChildOf(parent),
            ))
            .id();
        app.update();
        assert!(!app.world().resource::<Hit>().0);
        app.world_mut().get_mut::<Node>(parent).unwrap().overflow = Overflow::visible();
        app.update();
        assert!(app.world().resource::<Hit>().0);
        app.world_mut()
            .entity_mut(button)
            .insert(InheritedVisibility::HIDDEN);
        app.update();
        assert!(!app.world().resource::<Hit>().0);
        app.world_mut()
            .entity_mut(button)
            .insert(InheritedVisibility::VISIBLE);
        app.world_mut()
            .get_mut::<ComputedNode>(button)
            .unwrap()
            .size = Vec2::ZERO;
        app.update();
        assert!(!app.world().resource::<Hit>().0);
    }
}
