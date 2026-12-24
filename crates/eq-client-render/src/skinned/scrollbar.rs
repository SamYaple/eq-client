//! The skin's vertical scrollbars, beside the boxes that scroll: the chat's
//! output and the lists. Its arrows, its gutter and its thumb scroll the box
//! as the wheel does: each press becomes this frame's wheel for the surface
//! that takes the wheel for the box, which scrolls it its own way. Each is a
//! button, so it keeps the press: the window frame beneath, which a press
//! drags, never gets it.
use super::{
    Area, SkinButton, WindowId, at,
    pixel_edges::{Grid, Relations, grid},
    to_f32,
};
use crate::changes::{SetField, Show};
use crate::controls_base::{Button, Interaction};
use crate::windows::pointer::{LINE_PIXELS, Point, Pointer, TakesWheel, Wheel};
use bevy::{
    prelude::*,
    ui::{IgnoreScroll, RelativeCursorPosition, ui_surface::UiSurface},
};
use eq_client_assets::sidl::{Piece, ScrollbarLook};
use std::time::Duration;

/// How long an arrow is held before it scrolls again, and how often it then
/// scrolls; the official client's timing is not checked yet.
const REPEAT_AFTER: Duration = Duration::from_millis(400);
const REPEAT_EVERY: Duration = Duration::from_millis(60);

/// A scrollbar, and the box whose content it scrolls.
#[derive(Component, Clone, Copy, Debug)]
pub(crate) struct Scrollbar {
    scrolled: Entity,
}

/// The scrollbar of a page under tabs that wrap. It fills its page's right
/// side, and shows only while the page scrolls.
#[derive(Component)]
pub(crate) struct PageBar;

/// An arrow at an end of a scrollbar.
#[derive(Component, Clone, Copy, Debug)]
pub(crate) struct ScrollArrow {
    bar: Entity,
    /// The window its scrollbar is drawn in; none on a screen that is no
    /// window, as the login screens are.
    pub(crate) window: Option<WindowId>,
    /// Whether it scrolls toward the top.
    pub(crate) up: bool,
}

/// The gutter between a scrollbar's arrows, where its thumb runs.
#[derive(Component, Clone, Copy, Debug)]
pub(crate) struct Gutter {
    bar: Entity,
}

/// A scrollbar's thumb, as long as the part of the box in view and as far
/// down the gutter as the view is down the box.
#[derive(Component, Clone, Copy, Debug)]
pub(crate) struct Thumb {
    bar: Entity,
    /// The shortest it gets: its two ends.
    ends: f32,
}

/// One of the pictures a thumb is drawn with, from its top to its bottom.
#[derive(Component)]
pub(crate) struct ThumbPiece;

/// The scrollbar's width: its arrows'.
pub(crate) fn width(look: &ScrollbarLook) -> f32 {
    look.up
        .normal
        .as_ref()
        .or(look.down.normal.as_ref())
        .map_or(12.0, |piece| to_f32(piece.width))
}

/// How a page's own scrollbar looks: as its skin draws it, or else plain.
pub(super) fn page_look(
    page: &eq_client_assets::sidl::Page,
) -> std::borrow::Cow<'_, ScrollbarLook> {
    page.template
        .as_ref()
        .and_then(|template| template.scrollbar.as_ref())
        .map_or_else(std::borrow::Cow::default, std::borrow::Cow::Borrowed)
}

/// How much of a page's right its scrollbar covers while the page scrolls.
pub(crate) fn page_width(page: &eq_client_assets::sidl::Page) -> f32 {
    width(&page_look(page))
}

/// Draws a scrollbar down the right of a box's inside, for the content of
/// `scrolled`: an arrow at each end and the gutter between them, with the
/// thumb in it.
pub(crate) fn spawn(
    parent: &mut ChildSpawnerCommands,
    art: &mut crate::sheets::Art,
    look: &ScrollbarLook,
    inside: &Area,
    (scrolled, window): (Entity, Option<WindowId>),
) {
    draw(parent, art, look, inside, (scrolled, window), None);
}

pub(crate) fn retained(
    parent: &mut ChildSpawnerCommands,
    art: &mut crate::sheets::Art,
    look: &ScrollbarLook,
    inside: &Area,
    target: (Entity, Option<WindowId>),
    parent_size: Vec2,
) {
    draw(parent, art, look, inside, target, Some(parent_size));
}

/// Draws the normal scrollbar in the tab page it scrolls. The page can change
/// height as its tabs wrap, so the layout itself keeps the bar as high as the
/// page, and the bar stays in place as the page scrolls.
pub(super) fn page(
    page: &mut ChildSpawnerCommands,
    art: &mut crate::sheets::Art,
    look: &ScrollbarLook,
    inside: &Area,
    window: WindowId,
) {
    let target = (page.target_entity(), Some(window));
    let bar = draw(page, art, look, inside, target, None);
    page.commands().entity(bar).insert((
        PageBar,
        IgnoreScroll(BVec2::TRUE),
        Node {
            position_type: PositionType::Absolute,
            top: px(0),
            bottom: px(0),
            right: px(0),
            width: px(width(look)),
            ..default()
        },
    ));
}

fn draw(
    parent: &mut ChildSpawnerCommands,
    art: &mut crate::sheets::Art,
    look: &ScrollbarLook,
    inside: &Area,
    (scrolled, window): (Entity, Option<WindowId>),
    parent_size: Option<Vec2>,
) -> Entity {
    let width = width(look);
    let height = |piece: Option<&Piece>| piece.map_or(width, |piece| to_f32(piece.height));
    let up = height(look.up.normal.as_ref());
    let down = height(look.down.normal.as_ref());
    let mut outer = parent.spawn((
        Scrollbar { scrolled },
        at(
            inside.x + inside.width - width,
            inside.y,
            width,
            inside.height,
        ),
    ));
    if let Some(parent_size) = parent_size {
        // Both horizontal edges follow the right edge, keeping the bar narrow.
        outer.insert(super::reflow::Geometry(eq_client_assets::sidl::Anchors {
            left: eq_client_assets::sidl::Anchor::End(
                parent_size.x - inside.x - inside.width + width,
            ),
            top: eq_client_assets::sidl::Anchor::Start(inside.y),
            right: eq_client_assets::sidl::Anchor::End(parent_size.x - inside.x - inside.width),
            bottom: eq_client_assets::sidl::Anchor::End(parent_size.y - inside.y - inside.height),
        }));
    }
    outer.with_children(|bar| {
        let id = bar.target_entity();
        let arrow = |bar: &mut ChildSpawnerCommands,
                     art: &mut crate::sheets::Art,
                     look: &eq_client_assets::sidl::ButtonLook,
                     (node, up): (Node, bool)| {
            let mut arrow = bar.spawn((
                Button,
                SkinButton(look.clone()),
                ScrollArrow {
                    bar: id,
                    window,
                    up,
                },
                node,
            ));
            if let Some(image) = look.normal.as_ref().and_then(|piece| art.cut(piece)) {
                arrow.insert(image);
            } else {
                arrow.insert(BackgroundColor(crate::theme::INSET));
            }
        };
        arrow(bar, art, &look.up, (at(0.0, 0.0, width, up), true));
        gutter(
            bar,
            art,
            look,
            (id, width, up, (inside.height - up - down).max(0.0)),
        );
        arrow(
            bar,
            art,
            &look.down,
            (
                Node {
                    top: Val::Auto,
                    bottom: px(0),
                    ..at(0.0, inside.height - down, width, down)
                },
                false,
            ),
        );
    });
    outer.id()
}

/// A scrollbar's gutter, this far down it and this long, with its thumb.
fn gutter(
    bar: &mut ChildSpawnerCommands,
    art: &mut crate::sheets::Art,
    look: &ScrollbarLook,
    (id, width, top, length): (Entity, f32, f32, f32),
) {
    let height = |piece: Option<&Piece>| piece.map_or(width, |piece| to_f32(piece.height));
    let mut gutter = bar.spawn((
        Gutter { bar: id },
        Button,
        RelativeCursorPosition::default(),
        Node {
            height: Val::Auto,
            bottom: px(height(look.down.normal.as_ref())),
            ..at(0.0, top, width, length)
        },
    ));
    if let Some(image) = look.gutter.as_deref().and_then(|file| art.texture(file)) {
        gutter.insert(ImageNode {
            image,
            color: look
                .gutter_tint
                .map_or(Color::WHITE, |[r, g, b]| Color::srgb_u8(r, g, b)),
            image_mode: NodeImageMode::Tiled {
                tile_x: true,
                tile_y: true,
                stretch_value: 1.0,
            },
            ..default()
        });
    }
    let [top, middle, bottom] = &look.thumb;
    let ends = height(top.as_ref()) + height(bottom.as_ref());
    gutter.with_children(|gutter| {
        gutter
            .spawn((
                Thumb { bar: id, ends },
                BackgroundColor(if look.thumb.iter().all(Option::is_none) {
                    crate::theme::INK_BRIGHT
                } else {
                    Color::NONE
                }),
                Button,
                Node {
                    position_type: PositionType::Absolute,
                    left: px(0),
                    top: px(0),
                    width: px(width),
                    height: px(ends),
                    flex_direction: FlexDirection::Column,
                    display: Display::None,
                    ..default()
                },
            ))
            .with_children(|thumb| {
                for (piece, grows) in [(top, false), (middle, true), (bottom, false)] {
                    let Some(image) = piece.as_ref().and_then(|piece| art.cut(piece)) else {
                        continue;
                    };
                    let node = Node {
                        width: px(width),
                        height: if grows {
                            Val::Auto
                        } else {
                            px(height(piece.as_ref()))
                        },
                        flex_grow: if grows { 1.0 } else { 0.0 },
                        flex_shrink: 0.0,
                        ..default()
                    };
                    thumb.spawn((ThumbPiece, image, node));
                }
            });
    });
}

/// Where a box's view is: how far it scrolls, how far down it is and how
/// much of it shows, in the UI's pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
struct View {
    travel: f32,
    down: f32,
    shown: f32,
}

impl View {
    fn of(node: &ComputedNode, position: &ScrollPosition) -> Self {
        let scale = node.inverse_scale_factor();
        let shown = node.size().y * scale;
        let travel = (node.content_size().y * scale - shown).max(0.0);
        Self {
            travel,
            down: position.y.clamp(0.0, travel),
            shown,
        }
    }

    /// The thumb's length and its top in a gutter this long, or None while
    /// all of the box shows.
    fn thumb(self, gutter: f32, ends: f32) -> Option<(f32, f32)> {
        if self.travel <= 0.0 {
            return None;
        }
        let length = (gutter * self.shown / (self.shown + self.travel))
            .max(ends)
            .min(gutter);
        Some((length, (gutter - length) * self.down / self.travel))
    }
}

type NoThumb = (Without<Thumb>, Without<ThumbPiece>);

/// Where the layout put the parts of the thumbs.
type Laid<'w, 's> = Query<
    'w,
    's,
    (&'static mut ComputedNode, &'static mut UiGlobalTransform),
    Or<(With<Thumb>, With<ThumbPiece>)>,
>;

/// The thumbs, each with the pictures it is drawn with.
type Thumbs<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static Thumb,
        &'static ChildOf,
        &'static mut Node,
        Option<&'static Children>,
    ),
    Without<ThumbPiece>,
>;

/// Places every scrollbar's thumb for the part of its box in view, and hides
/// it while all of the box shows. How long it is follows from how high the
/// layout made the box's content, so this runs once the layout has, and puts
/// a thumb that changes where the next layout will leave it.
pub(crate) fn place(
    bars: Query<&Scrollbar>,
    boxes: Query<(&ComputedNode, &ScrollPosition), NoThumb>,
    gutters: Query<(&ComputedNode, &UiGlobalTransform), (With<Gutter>, NoThumb)>,
    mut thumbs: Thumbs,
    pieces: Query<(Entity, &Node), With<ThumbPiece>>,
    mut laid: Laid,
    (relations, mut surface): (Relations, ResMut<UiSurface>),
) {
    for (entity, thumb, parent, mut node, children) in &mut thumbs {
        let Ok((gutter, at)) = gutters.get(parent.parent()) else {
            continue;
        };
        let length = gutter.size().y * gutter.inverse_scale_factor();
        let placed = bars
            .get(thumb.bar)
            .ok()
            .and_then(|bar| boxes.get(bar.scrolled).ok())
            .and_then(|(node, position)| View::of(node, position).thumb(length, thumb.ends));
        let Some((height, top)) = placed else {
            node.show(false);
            continue;
        };
        if node.display == Display::Flex && (node.height, node.top) == (px(height), px(top)) {
            continue;
        }
        node.display = Display::Flex;
        node.height = px(height);
        node.top = px(top);
        let Some(grid) = grid(parent.parent(), gutter, at, &relations, &mut surface) else {
            continue;
        };
        let mut put = |entity: Entity, grid: Grid, area: Rect| {
            let (rect, inside) = grid.child(area);
            if let Ok((mut node, mut transform)) = laid.get_mut(entity) {
                node.set_field(|node| &mut node.size, rect.size());
                transform.set_if_neq(UiGlobalTransform::from_translation(rect.center()));
            }
            inside
        };
        let width = pixels(node.width);
        let grid = put(entity, grid, Rect::new(0.0, top, width, top + height));
        // Its ends keep their height, and the middle takes the rest.
        let shown = || pieces.iter_many(children.into_iter().flatten()).flatten();
        let ends: f32 = shown().map(|(_, piece)| pixels(piece.height)).sum();
        let mut from = 0.0;
        for (piece, node) in shown() {
            let to = match node.height {
                Val::Auto => from + height - ends,
                height => from + pixels(height),
            };
            put(piece, grid, Rect::new(0.0, from, pixels(node.width), to));
            from = to;
        }
    }
}

/// A length given in the UI's pixels; none for one the layout decides.
fn pixels(length: Val) -> f32 {
    if let Val::Px(length) = length {
        length
    } else {
        0.0
    }
}

/// Shows a page's scrollbar while the page scrolls. The bar is laid out
/// either way, so it is whole in the frame that shows it.
pub(crate) fn show_page_bars(
    boxes: Query<(&ComputedNode, &ScrollPosition)>,
    insides: Query<(&super::pages::Inside, &Node)>,
    mut bars: Query<(&Scrollbar, &mut Visibility), With<PageBar>>,
) {
    // A page's pieces follow a new height one layout later. What they reach
    // past the page until then is not there to scroll to.
    let late = |page: Entity, shown: f32| {
        insides.iter().any(|(inside, node)| {
            inside.page == page && pixels(node.height) > inside.height(shown) + 0.5
        })
    };
    for (bar, mut visibility) in &mut bars {
        let scrolls = boxes.get(bar.scrolled).is_ok_and(|(page, position)| {
            let view = View::of(page, position);
            view.travel > 0.5 && !late(bar.scrolled, view.shown)
        });
        visibility.set_if_neq(if scrolls {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
    }
}

/// The scrollbars follow the layout before the frame's visibility is known
/// and its clipping worked out.
pub(super) fn register(app: &mut App) {
    app.add_systems(
        PostUpdate,
        (place, show_page_bars)
            .chain()
            .in_set(super::Fitted)
            .after(super::pixel_edges::snap)
            .before(bevy::camera::visibility::VisibilitySystems::VisibilityPropagate)
            .before(bevy::ui::UiSystems::PostLayout),
    );
}

/// An arrow held down, and when it next scrolls; a thumb being dragged, by
/// where in it the pointer took it and whether that pointer is a script's.
#[derive(Default)]
pub(crate) struct Held {
    arrow: Option<(Entity, Duration)>,
    thumb: Option<(Entity, f32, bool)>,
}

/// The parts of a gutter a press and its span are read from.
type GutterParts = (
    &'static Gutter,
    Ref<'static, Interaction>,
    &'static RelativeCursorPosition,
    &'static ComputedNode,
    &'static UiGlobalTransform,
);

/// The boxes scrollbars scroll, and how to find what takes the wheel for
/// one: the box, or the nearest of its ancestors that does.
type Boxes<'w, 's> = (
    Query<'w, 's, (&'static ComputedNode, &'static ScrollPosition)>,
    Query<'w, 's, &'static ChildOf>,
    Query<'w, 's, (), With<TakesWheel>>,
);

/// The parts of the scrollbars a press reaches.
type Parts<'w, 's> = (
    Query<'w, 's, (Entity, &'static ScrollArrow, &'static Interaction)>,
    Query<'w, 's, GutterParts>,
    Query<
        'w,
        's,
        (
            Entity,
            &'static Thumb,
            Ref<'static, Interaction>,
            &'static Node,
        ),
    >,
);

/// Turns a press on a scrollbar into this frame's wheel for its box: an
/// arrow scrolls a line, and again while it is held; the gutter pages toward
/// the press; the thumb, dragged, puts the view where it is dragged.
pub(crate) fn scroll(
    (time, mouse): (Res<Time<Real>>, Res<ButtonInput<MouseButton>>),
    pointer: Pointer,
    bars: Query<&Scrollbar>,
    (boxes, parents, surfaces): Boxes,
    (arrows, gutters, thumbs): Parts,
    mut held: Local<Held>,
    mut wheel: ResMut<Wheel>,
) {
    let now = time.elapsed();
    // The box a part of a scrollbar scrolls, and where its view is.
    let view = |bar: Entity| {
        let bar = bars.get(bar).ok()?;
        let (node, position) = boxes.get(bar.scrolled).ok()?;
        Some((bar.scrolled, View::of(node, position)))
    };
    let mut turn = None;
    // An arrow scrolls as it is pressed, then again while it is held.
    let pressed = arrows
        .iter()
        .find(|(_, _, interaction)| **interaction == Interaction::Pressed);
    match (pressed, held.arrow) {
        (Some((entity, arrow, _)), Some((held_arrow, next))) if entity == held_arrow => {
            if now >= next {
                held.arrow = Some((entity, now + REPEAT_EVERY));
                turn = Some((arrow.bar, line(arrow.up)));
            }
        }
        (Some((entity, arrow, _)), _) => {
            held.arrow = Some((entity, now + REPEAT_AFTER));
            turn = Some((arrow.bar, line(arrow.up)));
        }
        (None, _) => held.arrow = None,
    }
    // The gutter pages toward where it is pressed: above the thumb up, below
    // it down.
    for (gutter, interaction, cursor, node, _) in &gutters {
        if !interaction.is_changed() || *interaction != Interaction::Pressed {
            continue;
        }
        let (Some(at), Some((_, view))) = (cursor.normalized, view(gutter.bar)) else {
            continue;
        };
        let length = node.size().y * node.inverse_scale_factor();
        let Some((thumb, top)) = view.thumb(length, 0.0) else {
            continue;
        };
        let pressed = (at.y + 0.5) * length;
        let page = view.shown.max(LINE_PIXELS);
        if pressed < top {
            turn = Some((gutter.bar, page));
        } else if pressed > top + thumb {
            turn = Some((gutter.bar, -page));
        }
    }
    // The thumb follows the pointer that took it while it is dragged.
    let point = pointer.point();
    for (entity, thumb, interaction, node) in &thumbs {
        if interaction.is_changed()
            && *interaction == Interaction::Pressed
            && let (Some(point), Val::Px(top)) = (point, node.top)
            && let Some((along, _)) = along_gutter(&gutters, thumb.bar, point)
        {
            held.thumb = Some((entity, along - top, point.scripted));
        }
    }
    if !mouse.pressed(MouseButton::Left)
        || held
            .thumb
            .is_some_and(|(.., scripted)| point.is_some_and(|point| point.scripted != scripted))
    {
        held.thumb = None;
    }
    if let Some((entity, grab, _)) = held.thumb
        && let Ok((_, thumb, _, node)) = thumbs.get(entity)
        && let (Some(point), Val::Px(length)) = (point, node.height)
        && let Some((along, gutter_length)) = along_gutter(&gutters, thumb.bar, point)
        && let Some((_, view)) = view(thumb.bar)
    {
        let room = (gutter_length - length).max(1.0);
        let fraction = ((along - grab) / room).clamp(0.0, 1.0);
        let wanted = fraction * view.travel;
        if (wanted - view.down).abs() >= 0.5 {
            turn = Some((thumb.bar, view.down - wanted));
        }
    }
    // The box takes it as it takes the wheel.
    if let Some((bar, pixels)) = turn
        && let Some((scrolled, _)) = view(bar)
        && let Some(surface) = wheel_surface(scrolled, &parents, &surfaces)
    {
        *wheel = Wheel {
            pixels,
            lines: 0.0,
            surface: Some(surface),
        };
    }
}

/// A line's scroll toward the top or the bottom, as the wheel turns it.
const fn line(up: bool) -> f32 {
    if up { LINE_PIXELS } else { -LINE_PIXELS }
}

/// How far down a scrollbar's gutter a point is, and the gutter's length, in
/// the UI's pixels.
fn along_gutter(
    gutters: &Query<'_, '_, GutterParts>,
    bar: Entity,
    point: Point,
) -> Option<(f32, f32)> {
    gutters
        .iter()
        .find(|(gutter, ..)| gutter.bar == bar)
        .map(|(_, _, _, node, transform)| {
            let scale = node.inverse_scale_factor();
            let length = node.size().y * scale;
            (
                (point.at.y - transform.translation.y).mul_add(scale, length / 2.0),
                length,
            )
        })
}

/// What takes the wheel for a box: the box itself, or the nearest of its
/// ancestors that does, as the chat's window does for its lines.
fn wheel_surface(
    scrolled: Entity,
    parents: &Query<&ChildOf>,
    surfaces: &Query<(), With<TakesWheel>>,
) -> Option<Entity> {
    let mut next = Some(scrolled);
    while let Some(entity) = next {
        if surfaces.contains(entity) {
            return Some(entity);
        }
        next = parents.get(entity).ok().map(ChildOf::parent);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::window::PrimaryWindow;

    #[test]
    fn the_thumb_is_as_long_as_the_view_and_as_far_down() {
        let view = View {
            travel: 300.0,
            down: 150.0,
            shown: 100.0,
        };
        // A quarter of the box shows, halfway down.
        assert_eq!(view.thumb(200.0, 8.0), Some((50.0, 75.0)));
        // Never shorter than its ends, nor longer than the gutter.
        let long = View {
            travel: 100_000.0,
            ..view
        };
        assert_eq!(long.thumb(200.0, 8.0).map(|(length, _)| length), Some(8.0));
        // All of the box shows: no thumb.
        let all = View {
            travel: 0.0,
            down: 0.0,
            shown: 100.0,
        };
        assert_eq!(all.thumb(200.0, 8.0), None);
    }

    /// An app that runs the scrollbars' input, with the chat's lines showing
    /// a quarter of their content in a box 100 pixels high, the chat's window
    /// taking the wheel for them, and their scrollbar.
    fn scrolling() -> (App, Entity, Entity) {
        let mut app = crate::testing::app();
        app.init_resource::<Wheel>()
            .init_resource::<Time<Real>>()
            .add_systems(Update, scroll);
        let window = app.world_mut().spawn(TakesWheel).id();
        let lines = app
            .world_mut()
            .spawn((
                ComputedNode {
                    size: Vec2::new(100.0, 100.0),
                    content_size: Vec2::new(100.0, 400.0),
                    inverse_scale_factor: 1.0,
                    ..default()
                },
                ScrollPosition::default(),
                ChildOf(window),
            ))
            .id();
        let bar = app.world_mut().spawn(Scrollbar { scrolled: lines }).id();
        (app, window, bar)
    }

    /// A gutter 200 pixels long from the top of the screen, pressed this far
    /// from its middle, as a fraction of its length.
    fn gutter(bar: Entity, pressed: Option<f32>) -> impl Bundle {
        (
            Gutter { bar },
            if pressed.is_some() {
                Interaction::Pressed
            } else {
                Interaction::None
            },
            RelativeCursorPosition {
                cursor_over: pressed.is_some(),
                normalized: pressed.map(|y| Vec2::new(0.0, y)),
            },
            ComputedNode {
                size: Vec2::new(12.0, 200.0),
                inverse_scale_factor: 1.0,
                ..default()
            },
            UiGlobalTransform::from_xy(6.0, 100.0),
        )
    }

    #[test]
    fn every_part_of_a_scrollbar_keeps_its_press_from_the_window_beneath() {
        use bevy::ui::FocusPolicy;
        let mut app = crate::testing::app();
        app.init_resource::<crate::sheets::Sheets>()
            .init_resource::<super::super::super::skin::UiSkin>()
            .add_systems(
                Update,
                |mut commands: Commands, mut art: crate::sheets::Art| {
                    let look = ScrollbarLook::default();
                    let inside = Area {
                        x: 0.0,
                        y: 0.0,
                        width: 100.0,
                        height: 100.0,
                    };
                    let scrolled = commands.spawn(Node::default()).id();
                    commands.spawn(Node::default()).with_children(|frame| {
                        spawn(
                            frame,
                            &mut art,
                            &look,
                            &inside,
                            (scrolled, Some(WindowId::Chat)),
                        );
                    });
                },
            );
        app.update();
        let mut parts = app
            .world_mut()
            .query_filtered::<&FocusPolicy, Or<(With<ScrollArrow>, With<Gutter>, With<Thumb>)>>();
        let policies: Vec<_> = parts.iter(app.world()).copied().collect();
        assert_eq!(policies, [FocusPolicy::Block; 4]);
    }

    #[test]
    fn the_gutter_pages_toward_where_it_is_pressed() {
        let (mut app, window, bar) = scrolling();
        // Pressed below the thumb, which is at the top: a view down.
        app.world_mut().spawn(gutter(bar, Some(0.4)));
        app.update();
        let wheel = app.world().resource::<Wheel>();
        assert_eq!((wheel.pixels, wheel.surface), (-100.0, Some(window)));
    }

    #[test]
    fn a_dragged_thumb_puts_the_view_where_it_is_dragged() {
        let (mut app, window, bar) = scrolling();
        let gutter = app.world_mut().spawn(gutter(bar, None)).id();
        app.world_mut().spawn((
            Thumb { bar, ends: 8.0 },
            Interaction::Pressed,
            Node {
                top: px(0),
                height: px(50),
                ..default()
            },
            ChildOf(gutter),
        ));
        app.world_mut()
            .resource_mut::<ButtonInput<MouseButton>>()
            .press(MouseButton::Left);
        let point = |app: &mut App, y: f32| {
            let mut windows = app
                .world_mut()
                .query_filtered::<&mut Window, With<PrimaryWindow>>();
            windows
                .single_mut(app.world_mut())
                .unwrap()
                .set_cursor_position(Some(Vec2::new(6.0, y)));
        };
        // Taken 10 pixels down the thumb, then dragged halfway down the
        // gutter's room, it puts the view halfway down.
        point(&mut app, 10.0);
        app.update();
        assert_eq!(app.world().resource::<Wheel>().surface, None);
        point(&mut app, 85.0);
        app.update();
        let wheel = app.world().resource::<Wheel>();
        assert_eq!((wheel.pixels, wheel.surface), (-150.0, Some(window)));
        // A script's pointer never carries on what the player's took.
        *app.world_mut().resource_mut::<Wheel>() = Wheel::default();
        app.insert_resource(crate::script::AuthoredInput::pressing(MouseButton::Right))
            .insert_resource(crate::script::ScriptPointer(Vec2::new(6.0, 40.0)));
        app.update();
        assert_eq!(app.world().resource::<Wheel>().surface, None);
        app.world_mut()
            .remove_resource::<crate::script::AuthoredInput>();
        point(&mut app, 60.0);
        app.update();
        assert_eq!(app.world().resource::<Wheel>().surface, None);
    }

    #[test]
    fn an_arrow_scrolls_its_box_as_the_wheel_does() {
        let (mut app, window, bar) = scrolling();
        app.world_mut().spawn((
            ScrollArrow {
                bar,
                window: Some(WindowId::Chat),
                up: false,
            },
            Interaction::Pressed,
        ));
        app.update();
        let wheel = app.world().resource::<Wheel>();
        assert_eq!((wheel.pixels, wheel.surface), (-LINE_PIXELS, Some(window)));
        // Held down, it waits before it scrolls again.
        *app.world_mut().resource_mut::<Wheel>() = Wheel::default();
        app.update();
        assert_eq!(app.world().resource::<Wheel>().surface, None);
    }
}
