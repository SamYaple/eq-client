//! Keep untouched windows apart using their measured physical rectangles.
//!
//! The windows of a login are arranged together while the loading screen
//! hides them. From then on each keeps its place ([`Kept`]) until the player
//! moves it or the screen, its scale or the skin changes: a window that opens
//! looks for room between the others, and moves none of them. A change of
//! those makes the layout anew, as a login on them would ([`stays_open`]).
use super::super::{Layer, WindowId, menu::Launcher};
use super::{
    Frames,
    position::{Position, whole_rect},
};
use bevy::{ecs::system::SystemParam, prelude::*};
use std::collections::BTreeMap;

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
        &'static super::super::SlotButton,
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
    kept: Local<'s, BTreeMap<WindowId, Kept>>,
    /// The screen, its scale and the skin the layout is made for.
    made_for: Local<'s, (Vec2, u32, String)>,
    /// The layout is not made yet for these.
    remaking: Local<'s, bool>,
    skin: Option<Res<'w, crate::skin::UiSkin>>,
    covered: Option<Res<'w, super::Covered>>,
}

/// Where an untouched window stays once the player has seen it there, also
/// for when it opens again or a new zone builds it again.
struct Kept {
    /// The frame that shows there; `None` while the window is closed.
    entity: Option<Entity>,
    /// Where it opened. Another place asks for a new arrangement.
    opening: Position,
    corner: Vec2,
    /// Whether that is another place than where it opened.
    moved: bool,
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
    /// Every other one of these that shows.
    Any(&'static [WindowId]),
    /// The EQ button, which has to be measured.
    Launcher,
    PackSlots,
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
    /// These alone: the window may lie over the rest, as it does where the
    /// skin puts it.
    Only(&'static [WindowId]),
}

/// The windows a first login opens. The official first-run places put some of
/// them over each other, and which ones differs with the skin, the screen and
/// the installation.
const FIRST_LOGIN: [WindowId; 9] = [
    WindowId::Player,
    WindowId::Actions,
    WindowId::Group,
    WindowId::Spells,
    WindowId::Target,
    WindowId::Chat,
    WindowId::ActionsWindow,
    WindowId::Effects,
    WindowId::Compass,
];

/// A window that leaves any other of a first login, and the EQ button.
const fn leaves_all(id: WindowId, remember_scale_origin: bool) -> Mover {
    Mover {
        id,
        anchor: Anchor::LeftTop,
        off: &[Avoid::Any(&FIRST_LOGIN), Avoid::Launcher],
        obstacles: Obstacles::EveryWindow,
        // Independently rounded UI edges need one physical pixel.
        gap: 1.0,
        while_minimized: false,
        remember_scale_origin,
    }
}

/// The inventory and the windows it opens with ([`crate::inventory::alongside`]).
/// Items are dragged from one to the other, so none may cover the other. The
/// inventory stays where it opens if the other finds room.
const ITEMS: [WindowId; 6] = [
    WindowId::Inventory,
    WindowId::Merchant,
    WindowId::Bank,
    WindowId::Give,
    WindowId::Trade,
    WindowId::Loot,
];

const fn beside_items(id: WindowId) -> Mover {
    Mover {
        id,
        anchor: Anchor::LeftTop,
        off: &[Avoid::Any(&ITEMS)],
        obstacles: Obstacles::Only(&ITEMS),
        gap: 1.0,
        while_minimized: false,
        remember_scale_origin: false,
    }
}

/// The windows that may move, in priority order. Only one move can use the
/// current measured rectangles. The player window and the first hotbar stay.
const MOVERS: [Mover; 8] = [
    leaves_all(WindowId::Group, true),
    leaves_all(WindowId::Spells, true),
    // With no gap wide enough for the chat, the target makes room first.
    leaves_all(WindowId::Target, true),
    leaves_all(WindowId::Chat, true),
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
    leaves_all(WindowId::ActionsWindow, true),
    // The client's own arrangement anchors Effects at the right: it stays.
    leaves_all(WindowId::Effects, true),
    leaves_all(WindowId::Compass, false),
];

fn movers() -> impl Iterator<Item = Mover> {
    MOVERS.into_iter().chain((22..=29).map(|slot| Mover {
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
    /// The player placed it.
    placed: bool,
    minimized: bool,
    anchor: Option<Anchor>,
    /// Where an untouched window opened, before the pass moved it.
    opening: Option<Rect>,
    /// Whether the pass moved it from there.
    moved: bool,
    /// That opening as the frame's own edges.
    intent: Option<Position>,
}

/// What the pass measured. A search tries other places for the windows.
#[derive(PartialEq)]
struct Measured {
    viewport: Vec2,
    seen: Vec<Seen>,
    launcher: Option<Rect>,
    packs: Vec<Rect>,
    /// The loading screen hides the windows.
    covered: bool,
    /// The whole layout is made anew, not one window opened.
    remaking: bool,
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
            Self::Only(ids) => ids.contains(&other.id),
            Self::DefaultNeighbours { always, extra } => {
                always.contains(&other.id)
                    || !other.placed
                        && (extra.contains(&other.id)
                            || other.id.arranged(|_| Vec2::ZERO).is_some())
            }
        }
    }
}

/// Whether a window stays open between logins. The player opens any other for
/// a while, such as Options to set the scale: a layout made anew leaves it out,
/// so that no window stands aside for one that has closed.
fn stays_open(id: WindowId) -> bool {
    let window = id.describe();
    window.layer == Layer::Hud || window.keeps_show || matches!(id, WindowId::ChatGroup(_))
}

impl Mover {
    /// Whether the mover may not cover this window.
    fn avoids(&self, other: &Seen, measured: &Measured) -> bool {
        self.obstacles.includes(other)
            && !(measured.remaking && stays_open(self.id) && !stays_open(other.id))
    }

    // Preserve trigger identity/order and absence. A temporary window may
    // block a destination without becoming a reason to replace its origin.
    fn trigger_rects(&self, seen: &[Seen], launcher: Option<Rect>) -> Vec<Option<Rect>> {
        let shown = |id| {
            seen.iter()
                .rfind(|other| other.id == id && id != self.id)
                .map(|other| other.rect)
        };
        let mut rects = Vec::new();
        for trigger in self.off {
            match trigger {
                Avoid::Required(id) => rects.push(shown(*id)),
                Avoid::Any(ids) => rects.extend(ids.iter().map(|&id| shown(id))),
                Avoid::Launcher => rects.push(launcher),
                Avoid::PackSlots | Avoid::OffScreen => rects.push(None),
            }
        }
        rects
    }

    /// Whether the mover has to leave this place; `None` while something it
    /// keeps clear of is not measured. Only a window without a place yet is
    /// asked to: one on the screen stays under what the player drops on it
    /// ([`keep_places`]).
    fn needed(&self, own: usize, at: &[Rect], measured: &Measured) -> Option<bool> {
        let rect = at[own];
        let shown = |id| {
            measured
                .seen
                .iter()
                .zip(at)
                .rfind(|(other, _)| other.id == id)
        };
        let covers = |(_, at): (&Seen, &Rect)| overlaps(rect, *at);
        // Off-screen Songs still requires Group. Each visible trigger can
        // independently displace Actions when the others are hidden.
        let mut needed = false;
        for trigger in self.off {
            needed |= match trigger {
                Avoid::Required(id) => covers(shown(*id)?),
                Avoid::Any(ids) => ids
                    .iter()
                    .filter(|id| **id != self.id)
                    .filter_map(|&id| shown(id))
                    .any(covers),
                // The launcher's measured bounds are needed even when a
                // window is the reason to move.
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
                    && self.avoids(other, measured)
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

    /// Whether that is another place. An edge drawn at the same pixel already
    /// keeps its own value.
    fn put(&self, node: &mut Node, viewport: Vec2, rect: Rect, inverse: f32) -> bool {
        let (side, x) = match self.anchor {
            Anchor::RightTop => (&mut node.right, viewport.x - rect.max.x),
            Anchor::LeftTop => (&mut node.left, rect.min.x),
        };
        let mut moved = false;
        for (edge, to) in [(side, x), (&mut node.top, rect.min.y)] {
            let there =
                matches!(*edge, Val::Px(at) if ((at / inverse).round() - to.round()).abs() < 0.5);
            if !there {
                *edge = px(to * inverse);
                moved = true;
            }
        }
        moved
    }
}

/// Where the first of these turns should move its window. The windows of the
/// later turns give way: they are at their openings in `at`, and each will
/// look for its own place next. So take the nearest place that leaves room for
/// all of them, or else for the most, and never one that a later window would
/// be left lying on.
fn search(turns: &[Turn], at: &[Rect], measured: &Measured) -> Option<Rect> {
    let (&turn, later) = turns.split_first()?;
    let own = turn.1;
    let places = places(turn, later, at, measured);
    let trial = |place| {
        let mut trial = at.to_vec();
        trial[own] = place;
        trial
    };
    let mut budget = ALL_TRIES;
    for &place in &places {
        let tries = budget.min(TRIES);
        let left = all_clear(turns, &trial(place), measured, tries);
        budget -= tries - left.unwrap_or(0);
        if left.is_some() {
            return Some(place);
        }
    }
    let mut best: Option<(usize, Rect)> = None;
    for place in places {
        if let Some(clear) = left_clear(turn, later, &mut trial(place), measured)
            && best.is_none_or(|(most, _)| clear > most)
        {
            best = Some((clear, place));
        }
    }
    best.map(|(_, place)| place)
}

/// The places for this turn's window, the nearest first. The later windows
/// don't block one, but it may touch one that has to stay.
fn places((mover, own): Turn, later: &[Turn], at: &[Rect], measured: &Measured) -> Vec<Rect> {
    let touching: Vec<_> = later
        .iter()
        .map(|&(_, index)| mover.padded(at[index]))
        .collect();
    let blocked = mover.obstacles(own, at, measured, later);
    free_places(measured.viewport, at[own], &blocked, &touching)
}

/// How many places one look ahead tries, and all those of one search. Most
/// layouts take a few tries. A crowded screen without room for every window
/// uses all of them, some milliseconds, once for each change on it.
const TRIES: usize = 20;
const ALL_TRIES: usize = 1000;

/// Whether the later windows can all be clear of the first and each other,
/// with this one where it lies in `at`: the tries left when they can.
fn all_clear(turns: &[Turn], at: &[Rect], measured: &Measured, mut tries: usize) -> Option<usize> {
    let (_, later) = turns.split_first()?;
    fit_all(turns, later, &mut at.to_vec(), measured, &mut tries).then_some(tries)
}

/// Find places for the windows still to move, going back on one that leaves a
/// later window without room.
fn fit_all(
    turns: &[Turn],
    left: &[Turn],
    at: &mut [Rect],
    measured: &Measured,
    tries: &mut usize,
) -> bool {
    let Some((&(mover, own), later)) = left.split_first() else {
        return turns.iter().enumerate().all(|(turn, &(mover, own))| {
            turns[turn + 1..].iter().all(|&(_, index)| {
                !mover.avoids(&measured.seen[index], measured)
                    || !overlaps(at[own], mover.padded(at[index]))
            })
        });
    };
    if mover.needed(own, at, measured) != Some(true) {
        return fit_all(turns, later, at, measured, tries);
    }
    let from = at[own];
    for place in places((mover, own), later, at, measured) {
        if *tries == 0 {
            break;
        }
        *tries -= 1;
        at[own] = place;
        if fit_all(turns, later, at, measured, tries) {
            return true;
        }
        at[own] = from;
    }
    false
}

/// How many of the later windows find a clear place around this turn's;
/// `None` where one would be left under it.
fn left_clear(
    (mover, own): Turn,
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
        if mover.avoids(&measured.seen[index], measured)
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
    turns.iter().any(|&(_, index)| {
        index != own
            && mover.avoids(&measured.seen[index], measured)
            && overlaps(at[own], mover.padded(at[index]))
    }) || all_clear(&turns[turn..], at, measured, TRIES).is_none()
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
    remember_place(mover, frame, measured, frames);
    false
}

/// Note a place a window stays at, for the scale it was arranged at. Wait for
/// fresh measurements before committing a new trigger's settled projection.
/// Canonical intent and Saved stay untouched.
fn remember_place(mover: &Mover, frame: &Seen, measured: &Measured, frames: &mut Frames) {
    if mover.remember_scale_origin
        && measured.launcher.is_some()
        && let Ok((_, node, _, mut state, ..)) = frames.get_mut(frame.entity)
        && let Some(fit) = &mut state.position_fit
    {
        let triggers = mover.trigger_rects(&measured.seen, measured.launcher);
        fit.remember_triggered_arrangement(&node, &triggers);
    }
}

impl Kept {
    /// Where the window's frame lies there, on this screen.
    fn rect(&self, size: Vec2, viewport: Vec2) -> Rect {
        let corner = self
            .corner
            .clamp(Vec2::ZERO, (viewport - size).max(Vec2::ZERO));
        Rect::from_corners(corner, corner + size)
    }
}

/// Leave the windows on screen in their places, and put one that opened or was
/// built again back in its own. The turns left over have no place yet; whether
/// any window moved.
fn keep_places<'a>(
    turns: Vec<Turn<'a>>,
    kept: &mut BTreeMap<WindowId, Kept>,
    measured: &Measured,
    frames: &mut Frames,
) -> (Vec<Turn<'a>>, bool) {
    kept.retain(|id, kept| {
        // One not drawn yet does not lie where it will open.
        let drawn = |frame: &&Seen| frame.id == *id && frame.anchor.is_some();
        let Some(frame) = measured.seen.iter().rfind(drawn) else {
            kept.entity = None;
            return true;
        };
        !frame.placed && frame.intent == Some(kept.opening)
    });
    // One without a place is no reason for another to leave its own.
    let nowhere = Rect {
        min: Vec2::NEG_INFINITY,
        max: Vec2::NEG_INFINITY,
    };
    let mut at: Vec<_> = measured.seen.iter().map(|frame| frame.rect).collect();
    for &(mover, own) in &turns {
        at[own] = kept.get(&mover.id).map_or(nowhere, |kept| {
            kept.rect(measured.seen[own].rect.size(), measured.viewport)
        });
    }
    let mut left = Vec::new();
    let mut moved = false;
    for (mover, own) in turns {
        let frame = &measured.seen[own];
        let Some(place) = kept.get_mut(&mover.id) else {
            left.push((mover, own));
            continue;
        };
        let reopened = place.entity != Some(frame.entity);
        if reopened && mover.needed(own, &at, measured) == Some(true) {
            // Something else took its place meanwhile.
            kept.remove(&mover.id);
            at[own] = nowhere;
            left.push((mover, own));
            continue;
        }
        place.entity = Some(frame.entity);
        // A frame drawn again is back where it opened.
        if place.moved
            && !frame.moved
            && let Ok((_, mut node, ..)) = frames.get_mut(frame.entity)
            && mover.put(&mut node, measured.viewport, at[own], frame.inverse)
        {
            moved = true;
            continue;
        }
        remember_place(mover, frame, measured, frames);
    }
    (left, moved)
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

/// Forget the places kept for another screen, scale, skin or login.
fn start_afresh(viewport: Vec2, seen: &[Seen], around: &mut Around) {
    let skin = around.skin.as_ref().map_or("", |skin| skin.0.as_str());
    let scale = seen
        .first()
        .map_or(around.made_for.1, |frame| frame.inverse.to_bits());
    // The button shows in a world only: the next one is a login of its own.
    let left = around
        .launchers
        .iter()
        .all(|(node, ..)| node.display == Display::None);
    let (screen, made_scale, made_skin) = &*around.made_for;
    if left || *screen != viewport || *made_scale != scale || made_skin != skin {
        *around.made_for = (viewport, scale, skin.to_owned());
        *around.remaking = true;
        around.kept.clear();
    }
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
        // One kept back takes its place before it is drawn there.
        let (inherited, visibility) = if state.picture == super::Picture::KeptBack {
            (None, None)
        } else {
            (inherited, visibility)
        };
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
            intent: fit.map(|fit| fit.intent(node)),
        });
    }

    start_afresh(viewport, &seen, around);
    let packs = pack_rects(&seen, &around.slots, &around.parents);
    let measured = Measured {
        viewport,
        seen,
        launcher,
        packs,
        covered: around.covered.as_ref().is_some_and(|covered| covered.0),
        remaking: *around.remaking,
    };
    if around.settled.as_ref() == Some(&measured) {
        return;
    }
    let seen = &measured.seen;
    let movers: Vec<_> = movers().chain(ITEMS.map(beside_items)).collect();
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
    let (turns, returned) = keep_places(turns, &mut around.kept, &measured, frames);
    // The windows of ITEMS are arranged among themselves: they are in the way
    // of the others, but don't make room for them.
    let items = turns.partition_point(|(mover, _)| !matches!(mover.obstacles, Obstacles::Only(_)));
    let (others, items) = turns.split_at(items);
    // Wait for the next measurement before choosing another gap.
    let moved = returned
        || [others, items]
            .into_iter()
            .any(|turns| (0..turns.len()).any(|turn| take_turn(turns, turn, &measured, frames)));
    // The player sees them there from now on. Without the EQ button's place,
    // the arrangement is not done.
    if !moved && !measured.covered && measured.launcher.is_some() {
        *around.remaking = false;
        for (mover, own) in turns {
            let frame = &seen[own];
            let Some(opening) = frame.intent else {
                continue;
            };
            around.kept.insert(
                mover.id,
                Kept {
                    entity: Some(frame.entity),
                    opening,
                    corner: frame.rect.min,
                    moved: frame.moved,
                },
            );
        }
    }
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
    // The rectangle asserts its radius before returning. Reject NaN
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
    let rect = whole_rect(node, measured, transform.translation);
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
