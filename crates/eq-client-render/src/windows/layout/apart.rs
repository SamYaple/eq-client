//! Keep untouched windows apart using their measured physical rectangles.
use super::super::{Layer, WindowId, menu::Launcher};
use super::{Frames, position::Position};
use bevy::{ecs::system::SystemParam, prelude::*};

type Launchers<'w, 's> = Query<
    'w,
    's,
    (
        &'static Node,
        &'static ComputedNode,
        &'static UiGlobalTransform,
        Option<&'static InheritedVisibility>,
        Option<&'static Visibility>,
    ),
    (With<Launcher>, Without<super::Frame>),
>;

type PackSlots<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static crate::inventory::SlotButton,
        &'static Node,
        &'static ComputedNode,
        &'static UiGlobalTransform,
        Option<&'static InheritedVisibility>,
        Option<&'static Visibility>,
    ),
    Without<super::Frame>,
>;

/// What the pass reads besides the frames.
#[derive(SystemParam)]
pub(crate) struct Around<'w, 's> {
    launchers: Launchers<'w, 's>,
    slots: PackSlots<'w, 's>,
    parents: Query<'w, 's, &'static ChildOf>,
    /// The last measurements that moved nothing: the same ones again would
    /// only repeat the search.
    settled: Local<'s, Option<Measured>>,
}

/// One window the pass may move while the player has not placed it.
struct Mover {
    id: WindowId,
    anchor: Anchor,
    off: &'static [Avoid],
    obstacles: Obstacles,
    /// Physical pixels reserved around each obstacle.
    gap: f32,
    while_minimized: bool,
    /// Keep the latest settled origin for matching original-scale triggers.
    remember_scale_origin: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum Anchor {
    RightTop,
    LeftTop,
}

enum Avoid {
    Required(WindowId),
    IfVisible(WindowId),
    PackSlots,
    Launcher,
    OffScreen,
}

enum Obstacles {
    /// The Songs fix (#1092) keeps the default arrangement together but
    /// lets player placements outside the fixed pair overlap it.
    DefaultNeighbours {
        always: &'static [WindowId],
        extra: &'static [WindowId],
    },
    /// The Actions fix (#1111) also keeps clear of the player's placements
    /// and the launcher itself.
    EveryWindow,
}

// Priority order. Only one move can use the current measured rectangles.
fn movers(protect_packs: bool) -> impl Iterator<Item = Mover> {
    [
        // On a small screen the official first-run places put the chat over
        // the hotbar and target windows. With no gap wide enough for the chat,
        // the target has to make room first.
        Mover {
            id: WindowId::Target,
            anchor: Anchor::LeftTop,
            off: &[Avoid::IfVisible(WindowId::Chat)],
            obstacles: Obstacles::EveryWindow,
            gap: 1.0,
            while_minimized: false,
            remember_scale_origin: true,
        },
        Mover {
            id: WindowId::Chat,
            anchor: Anchor::LeftTop,
            off: &[
                Avoid::IfVisible(WindowId::Actions),
                Avoid::IfVisible(WindowId::Target),
            ],
            obstacles: Obstacles::EveryWindow,
            gap: 1.0,
            while_minimized: false,
            remember_scale_origin: true,
        },
        Mover {
            id: WindowId::ShortEffects,
            anchor: Anchor::RightTop,
            off: &[Avoid::Required(WindowId::Group), Avoid::OffScreen],
            obstacles: Obstacles::DefaultNeighbours {
                always: &[WindowId::Group, WindowId::Effects],
                extra: &[WindowId::ActionsWindow],
            },
            gap: 0.0,
            while_minimized: true,
            remember_scale_origin: false,
        },
        Mover {
            id: WindowId::ActionsWindow,
            anchor: Anchor::LeftTop,
            off: &[
                Avoid::Launcher,
                Avoid::IfVisible(WindowId::Player),
                Avoid::IfVisible(WindowId::Group),
            ],
            obstacles: Obstacles::EveryWindow,
            // Independently rounded UI edges need one physical pixel.
            gap: 1.0,
            while_minimized: false,
            remember_scale_origin: true,
        },
        // First-run positions can put the Effects column over other HUD
        // windows. Keep the arranged right anchor alone.
        Mover {
            id: WindowId::Effects,
            anchor: Anchor::LeftTop,
            off: &[
                Avoid::Launcher,
                Avoid::IfVisible(WindowId::Group),
                Avoid::IfVisible(WindowId::Chat),
                Avoid::IfVisible(WindowId::Target),
            ],
            obstacles: Obstacles::EveryWindow,
            gap: 1.0,
            while_minimized: false,
            remember_scale_origin: true,
        },
        // Some skins open the compass over the spell bar's first gem.
        Mover {
            id: WindowId::Compass,
            anchor: Anchor::LeftTop,
            off: &[Avoid::IfVisible(WindowId::Spells)],
            obstacles: Obstacles::EveryWindow,
            gap: 1.0,
            while_minimized: false,
            remember_scale_origin: false,
        },
    ]
    .into_iter()
    .chain((22..=29).filter(move |_| protect_packs).map(|slot| Mover {
        id: WindowId::Bag(slot),
        anchor: Anchor::LeftTop,
        off: &[Avoid::PackSlots],
        obstacles: Obstacles::EveryWindow,
        gap: 1.0,
        while_minimized: false,
        remember_scale_origin: false,
    }))
}

#[derive(PartialEq)]
struct Seen {
    id: WindowId,
    rect: Rect,
    entity: Entity,
    inverse: f32,
    placed: bool,
    minimized: bool,
    anchor: Option<Anchor>,
    /// Where an untouched window opened, before the pass moved it.
    opening: Option<Rect>,
    /// Whether the pass moved it from there.
    moved: bool,
}

/// What the pass measured. A search tries other places for the windows.
#[derive(PartialEq)]
struct Measured {
    viewport: Vec2,
    seen: Vec<Seen>,
    launcher: Option<Rect>,
    packs: Vec<Rect>,
}

/// A mover and the frame it moves, by its place in [`Measured::seen`].
type Turn<'a> = (&'a Mover, usize);

fn anchor(node: &Node) -> Option<Anchor> {
    if node.position_type != PositionType::Absolute
        || !matches!(node.top, Val::Px(_))
        || node.bottom != Val::Auto
        || node.margin != UiRect::ZERO
    {
        return None;
    }
    match (node.left, node.right) {
        (Val::Auto, Val::Px(_)) => Some(Anchor::RightTop),
        (Val::Px(_), Val::Auto) => Some(Anchor::LeftTop),
        _ => None,
    }
}

impl Obstacles {
    fn includes(&self, other: &Seen) -> bool {
        match self {
            Self::EveryWindow => true,
            Self::DefaultNeighbours { always, extra } => {
                always.contains(&other.id)
                    || !other.placed
                        && (extra.contains(&other.id)
                            || other.id.arranged(|_| Vec2::ZERO).is_some())
            }
        }
    }
}

impl Mover {
    // Preserve trigger identity/order and absence. A temporary window may
    // block a destination without becoming a reason to replace its origin.
    fn trigger_rects(&self, seen: &[Seen], launcher: Option<Rect>) -> Vec<Option<Rect>> {
        self.off
            .iter()
            .map(|trigger| match trigger {
                Avoid::Required(id) | Avoid::IfVisible(id) => seen
                    .iter()
                    .rfind(|other| other.id == *id)
                    .map(|other| other.rect),
                Avoid::Launcher => launcher,
                Avoid::PackSlots | Avoid::OffScreen => None,
            })
            .collect()
    }

    /// Whether the mover has to leave this place; `None` while something it
    /// keeps clear of is not measured.
    fn needed(&self, own: usize, at: &[Rect], measured: &Measured) -> Option<bool> {
        let rect = at[own];
        let shown = |id| {
            measured
                .seen
                .iter()
                .zip(at)
                .rfind(move |(other, _)| other.id == id)
                .map(|(_, rect)| *rect)
        };
        // Off-screen Songs still requires Group. Each visible trigger can
        // independently displace Actions when the others are hidden.
        let mut needed = false;
        for trigger in self.off {
            needed |= match trigger {
                Avoid::Required(id) => overlaps(rect, shown(*id)?),
                Avoid::IfVisible(id) => shown(*id).is_some_and(|other| overlaps(rect, other)),
                // Any mover avoiding the launcher needs its measured bounds,
                // even when another visible trigger is the reason to move.
                Avoid::Launcher => overlaps(rect, measured.launcher?),
                Avoid::PackSlots => measured.packs.iter().any(|&slot| overlaps(rect, slot)),
                Avoid::OffScreen => !on_screen(rect, measured.viewport),
            };
        }
        Some(needed)
    }

    /// What the mover may not cover, the windows of `later` turns left out.
    fn obstacles(&self, own: usize, at: &[Rect], measured: &Measured, later: &[Turn]) -> Vec<Rect> {
        let launcher = measured
            .launcher
            .filter(|_| matches!(self.obstacles, Obstacles::EveryWindow));
        measured
            .seen
            .iter()
            .zip(at)
            .enumerate()
            .filter(|(index, (other, _))| {
                *index != own
                    && other.id != self.id
                    && self.obstacles.includes(other)
                    && later.iter().all(|(_, later)| later != index)
            })
            .map(|(_, (_, rect))| *rect)
            .chain(launcher)
            .map(|obstacle| self.padded(obstacle))
            .collect()
    }

    /// An obstacle with the room this window keeps from it.
    fn padded(&self, obstacle: Rect) -> Rect {
        let gap = Vec2::splat(self.gap);
        Rect::from_corners(obstacle.min - gap, obstacle.max + gap)
    }

    fn put(&self, node: &mut Node, viewport: Vec2, rect: Rect, inverse: f32) -> bool {
        let (edge, x) = match self.anchor {
            Anchor::RightTop => (&mut node.right, viewport.x - rect.max.x),
            Anchor::LeftTop => (&mut node.left, rect.min.x),
        };
        let side = px(x * inverse);
        let top = px(rect.min.y * inverse);
        let moved = *edge != side || node.top != top;
        *edge = side;
        node.top = top;
        moved
    }
}

/// Where the first of these turns should move its window. The windows of the
/// later turns give way: they are at their openings in `at`, and each will
/// look for its own place next. So take the nearest place that leaves the most
/// of them clear, and never one that a later window would be left lying on.
fn search(turns: &[Turn], at: &[Rect], measured: &Measured) -> Option<Rect> {
    let (&(mover, own), later) = turns.split_first()?;
    let blocked = mover.obstacles(own, at, measured, later);
    // A place may also touch a later window that has to stay.
    let touching: Vec<_> = later
        .iter()
        .map(|&(_, index)| mover.padded(at[index]))
        .collect();
    let mut best: Option<(usize, Rect)> = None;
    for place in free_places(measured.viewport, at[own], &blocked, &touching) {
        let mut trial = at.to_vec();
        trial[own] = place;
        let Some(clear) = left_clear(mover, own, later, &mut trial, measured) else {
            continue;
        };
        if clear == later.len() {
            return Some(place);
        }
        if best.is_none_or(|(most, _)| clear > most) {
            best = Some((clear, place));
        }
    }
    best.map(|(_, place)| place)
}

/// How many of the later windows find a clear place around the mover's;
/// `None` where one would be left under it.
fn left_clear(
    mover: &Mover,
    own: usize,
    later: &[Turn],
    trial: &mut [Rect],
    measured: &Measured,
) -> Option<usize> {
    let mut clear = 0;
    for (turn, &(other, index)) in later.iter().enumerate() {
        if other.needed(index, trial, measured) == Some(true) {
            let blocked = other.obstacles(index, trial, measured, &later[turn + 1..]);
            if let Some(corner) = free_position(measured.viewport, trial[index], &blocked) {
                trial[index] = Rect::from_corners(corner, corner + trial[index].size());
                clear += 1;
            }
        } else {
            clear += 1;
        }
        if mover.obstacles.includes(&measured.seen[index])
            && overlaps(trial[own], mover.padded(trial[index]))
        {
            return None;
        }
    }
    Some(clear)
}

/// Whether this turn's window needs a place: it has to leave where it lies, or
/// it was moved there and is now in the way of another automatic window.
/// `None` while something it keeps clear of is not measured.
fn needs_place(turns: &[Turn], turn: usize, at: &[Rect], measured: &Measured) -> Option<bool> {
    let (mover, own) = turns[turn];
    Some(
        mover.needed(own, at, measured)?
            || measured.seen[own].moved && in_the_way(turns, turn, at, measured),
    )
}

/// Whether this turn's window shares its place with another automatic window,
/// or leaves a later one that has to move without a clear place.
fn in_the_way(turns: &[Turn], turn: usize, at: &[Rect], measured: &Measured) -> bool {
    let (mover, own) = turns[turn];
    let later = &turns[turn + 1..];
    turns.iter().any(|&(_, index)| {
        index != own
            && mover.obstacles.includes(&measured.seen[index])
            && overlaps(at[own], mover.padded(at[index]))
    }) || left_clear(mover, own, later, &mut at.to_vec(), measured) != Some(later.len())
}

/// The place this turn's window had when its triggers last lay as they do now,
/// where it is still clear and in no other's way.
fn preferred(
    turns: &[Turn],
    turn: usize,
    at: &[Rect],
    measured: &Measured,
    corner: Vec2,
) -> Option<Rect> {
    let (mover, own) = turns[turn];
    let place = Rect::from_corners(corner, corner + at[own].size());
    let mut trial = at.to_vec();
    trial[own] = place;
    (on_screen(place, measured.viewport)
        && !mover
            .obstacles(own, at, measured, &[])
            .into_iter()
            .any(|obstacle| overlaps(place, obstacle))
        && !in_the_way(turns, turn, &trial, measured))
    .then_some(place)
}

/// Move this turn's window where it needs a place, and with it the later ones
/// that had been moved. Each is planned from where it opened, so the layout
/// depends on which windows are open, not on the order they were opened in.
/// Whether any moved: the next measurement comes before the next turn.
fn take_turn(turns: &[Turn], turn: usize, measured: &Measured, frames: &mut Frames) -> bool {
    let (mover, own) = turns[turn];
    let mut at: Vec<_> = measured.seen.iter().map(|frame| frame.rect).collect();
    let frame = &measured.seen[own];
    let Ok((_, mut node, _, state, ..)) = frames.get_mut(frame.entity) else {
        return false;
    };
    let remember = mover.remember_scale_origin && measured.launcher.is_some();
    let triggers = if remember {
        mover.trigger_rects(&measured.seen, measured.launcher)
    } else {
        Vec::new()
    };
    let needed = needs_place(turns, turn, &at, measured);
    if let Some(place) = state
        .position_fit
        .as_ref()
        .filter(|_| remember && needed.is_some())
        .and_then(|fit| fit.preferred_arrangement(&node, &triggers))
        .filter(|&corner| corner != frame.rect.min)
        .and_then(|corner| preferred(turns, turn, &at, measured, corner))
    {
        if mover.put(&mut node, measured.viewport, place, frame.inverse) {
            return true;
        }
    } else if needed == Some(true) {
        for &(_, index) in &turns[turn..] {
            at[index] = measured.seen[index].opening.unwrap_or(at[index]);
        }
        if plan(&turns[turn..], &mut at, measured, frames) {
            for later in turn + 1..turns.len() {
                // One still at its opening moves in its own turn.
                if measured.seen[turns[later].1].moved {
                    plan(&turns[later..], &mut at, measured, frames);
                }
            }
            return true;
        }
    }
    if remember
        && let Ok((_, node, _, mut state, ..)) = frames.get_mut(frame.entity)
        && let Some(fit) = &mut state.position_fit
    {
        // Wait for fresh measurements before committing a new trigger's
        // settled projection. Canonical intent and Saved stay untouched.
        fit.remember_triggered_arrangement(&node, &triggers);
    }
    false
}

/// Put the first of these turns' windows where it belongs, starting from its
/// opening in `at`. Whether that is another place than it has.
fn plan(turns: &[Turn], at: &mut [Rect], measured: &Measured, frames: &mut Frames) -> bool {
    let Some(&(mover, own)) = turns.first() else {
        return false;
    };
    let place = (mover.needed(own, at, measured) == Some(true))
        .then(|| search(turns, at, measured))
        .flatten();
    let frame = &measured.seen[own];
    let Ok((_, mut node, _, state, ..)) = frames.get_mut(frame.entity) else {
        return false;
    };
    let before = Position::read(&node);
    if frame.moved
        && let Some(fit) = &state.position_fit
    {
        fit.reopen(&mut node);
    }
    if let Some(place) = place {
        at[own] = place;
        mover.put(&mut node, measured.viewport, place, frame.inverse);
    }
    Position::read(&node) != before
}

/// Only the inventory's own visible pack buttons trigger a bag move.
/// Other windows can also draw buttons for the same inventory slots.
fn pack_rects(seen: &[Seen], slots: &PackSlots, parents: &Query<&ChildOf>) -> Vec<Rect> {
    let Some(inventory) = seen
        .iter()
        .find(|frame| frame.id == WindowId::Inventory && !frame.minimized)
    else {
        return Vec::new();
    };
    if !seen
        .iter()
        .any(|frame| matches!(frame.id, WindowId::Bag(22..=29)) && !frame.placed)
    {
        return Vec::new();
    }
    slots
        .iter()
        .filter_map(
            |(entity, slot, node, measured, transform, inherited, visibility)| {
                if !matches!(slot.0, eq_client_core::inventory::InventorySlot(22..=29))
                    || !parents
                        .iter_ancestors(entity)
                        .any(|id| id == inventory.entity)
                {
                    return None;
                }
                let rect = visible_rect(node, measured, transform, inherited, visibility)?;
                let visible = inventory.rect.intersect(rect);
                (visible.size().min_element() > 0.0).then_some(visible)
            },
        )
        .collect()
}

/// Moves the windows of one turn at most, and waits for them to be measured.
pub(super) fn arrange(viewport: Vec2, around: &mut Around, frames: &mut Frames) {
    let launcher = around.launchers.single().ok().and_then(
        |(node, measured, transform, inherited, visibility)| {
            visible_rect(node, measured, transform, inherited, visibility)
        },
    );
    let mut seen = Vec::new();
    for (entity, node, measured, state, id, transform, inherited, visibility, drawn) in
        frames.iter()
    {
        let (Some(&id), Some(transform)) = (id, transform) else {
            continue;
        };
        if !matches!(id.describe().layer, Layer::Hud | Layer::Floating) {
            continue;
        }
        let Some(rect) = visible_rect(node, measured, transform, inherited, visibility) else {
            continue;
        };
        let fit = state.position_fit.as_ref().filter(|_| !state.placed());
        seen.push(Seen {
            id,
            rect,
            entity,
            inverse: measured.inverse_scale_factor(),
            placed: state.placed(),
            minimized: state.minimized(),
            anchor: if drawn { anchor(node) } else { None },
            opening: fit
                .and_then(|fit| fit.opening(node))
                .map(|corner| Rect::from_corners(corner, corner + rect.size())),
            moved: fit.is_some_and(|fit| fit.moved(node)),
        });
    }

    let packs = pack_rects(&seen, &around.slots, &around.parents);
    let measured = Measured {
        viewport,
        seen,
        launcher,
        packs,
    };
    if around.settled.as_ref() == Some(&measured) {
        return;
    }
    let seen = &measured.seen;
    let movers: Vec<_> = movers(!measured.packs.is_empty()).collect();
    let turns: Vec<Turn> = movers
        .iter()
        .filter_map(|mover| {
            let own = seen.iter().rposition(|frame| {
                frame.id == mover.id
                    && !frame.placed
                    && (mover.while_minimized || !frame.minimized)
                    && frame.anchor == Some(mover.anchor)
            })?;
            (seen[own].inverse.is_finite() && seen[own].inverse > 0.0).then_some((mover, own))
        })
        .collect();
    // Wait for the next measurement before choosing another gap.
    let moved = (0..turns.len()).any(|turn| take_turn(&turns, turn, &measured, frames));
    *around.settled = (!moved).then_some(measured);
}

fn visible_rect(
    node: &Node,
    measured: &ComputedNode,
    transform: &UiGlobalTransform,
    inherited: Option<&InheritedVisibility>,
    visibility: Option<&Visibility>,
) -> Option<Rect> {
    let size = measured.size();
    // Rect::from_center_size asserts its radius before returning. Reject NaN
    // on either axis before construction, rather than inspecting the result.
    if !size.is_finite()
        || !transform.translation.is_finite()
        || node.display == Display::None
        || visibility == Some(&Visibility::Hidden)
        || inherited.is_some_and(|visible| !visible.get())
        || size.min_element() <= 0.0
    {
        return None;
    }
    let rect = Rect::from_center_size(transform.translation, size);
    (rect.min.is_finite() && rect.max.is_finite()).then_some(rect)
}

pub(super) fn on_screen(rect: Rect, viewport: Vec2) -> bool {
    rect.min.cmpge(Vec2::ZERO).all() && rect.max.cmple(viewport).all()
}

pub(super) fn overlaps(a: Rect, b: Rect) -> bool {
    a.min.x < b.max.x && a.max.x > b.min.x && a.min.y < b.max.y && a.max.y > b.min.y
}

/// The nearest place where a window lies on screen and clear of these.
pub(super) fn free_position(viewport: Vec2, songs: Rect, obstacles: &[Rect]) -> Option<Vec2> {
    nearest(viewport, songs, obstacles).map(|place| place.min)
}

fn nearest(viewport: Vec2, rect: Rect, obstacles: &[Rect]) -> Option<Rect> {
    free_places(viewport, rect, obstacles, &[])
        .into_iter()
        .next()
}

/// The clear places on screen, the nearest first. Boundary candidates suffice
/// for axis-aligned windows: a nearest available rectangle touches the
/// viewport, an obstacle, or the current position. One may also touch
/// `touching`, which do not block.
fn free_places(viewport: Vec2, rect: Rect, obstacles: &[Rect], touching: &[Rect]) -> Vec<Rect> {
    let size = rect.size();
    let maximum = viewport - size;
    if !maximum.is_finite() || maximum.min_element() < 0.0 {
        return Vec::new();
    }
    let current = rect.min.clamp(Vec2::ZERO, maximum);
    let mut xs = vec![0.0, maximum.x, current.x];
    let mut ys = vec![0.0, maximum.y, current.y];
    for edge in obstacles.iter().chain(touching) {
        xs.extend([edge.min.x - size.x, edge.max.x]);
        ys.extend([edge.min.y - size.y, edge.max.y]);
    }
    xs.retain(|x| x.is_finite() && *x >= 0.0 && *x <= maximum.x);
    ys.retain(|y| y.is_finite() && *y >= 0.0 && *y <= maximum.y);
    xs.sort_by(f32::total_cmp);
    ys.sort_by(f32::total_cmp);
    xs.dedup();
    ys.dedup();
    let mut places: Vec<_> = ys
        .iter()
        .flat_map(|&y| xs.iter().map(move |&x| Vec2::new(x, y)))
        .map(|corner| Rect::from_corners(corner, corner + size))
        .filter(|place| !obstacles.iter().any(|obstacle| overlaps(*place, *obstacle)))
        .collect();
    // Sorted axes and a stable sort make equal-distance choices deterministic.
    places.sort_by(|a, b| {
        a.min
            .distance_squared(rect.min)
            .total_cmp(&b.min.distance_squared(rect.min))
    });
    places
}
