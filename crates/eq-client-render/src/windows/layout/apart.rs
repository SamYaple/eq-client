//! Keep untouched windows apart using their measured physical rectangles.
use super::super::{Layer, WindowId, menu::Launcher};
use super::Frames;
use bevy::prelude::*;

pub(super) type Launchers<'w, 's> = Query<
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

pub(super) type PackSlots<'w, 's> = Query<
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

struct Seen {
    id: WindowId,
    rect: Rect,
    entity: Entity,
    inverse: f32,
    placed: bool,
    minimized: bool,
    anchor: Option<Anchor>,
    /// Where an untouched window opened. The pass clears it at the window's
    /// own turn: only a window arranged later can give its place back.
    opening: Option<Rect>,
}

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

    fn destination(
        &self,
        viewport: Vec2,
        rect: Rect,
        seen: &[Seen],
        launcher: Option<Rect>,
        packs: &[Rect],
        preferred: Option<Vec2>,
    ) -> Option<Vec2> {
        // Off-screen Songs still requires Group. Each visible trigger can
        // independently displace Actions when the others are hidden.
        let mut needed = false;
        for trigger in self.off {
            needed |= match trigger {
                Avoid::Required(id) => {
                    overlaps(rect, seen.iter().rfind(|other| other.id == *id)?.rect)
                }
                Avoid::IfVisible(id) => seen
                    .iter()
                    .any(|other| other.id == *id && overlaps(rect, other.rect)),
                // Any mover avoiding the launcher needs its measured bounds,
                // even when another visible trigger is the reason to move.
                Avoid::Launcher => overlaps(rect, launcher?),
                Avoid::PackSlots => packs.iter().any(|&slot| overlaps(rect, slot)),
                Avoid::OffScreen => !on_screen(rect, viewport),
            };
        }
        if !needed && preferred.is_none() {
            return None;
        }
        let obstacles = |bounds: fn(&Seen) -> Rect| -> Vec<Rect> {
            seen.iter()
                .filter(|other| other.id != self.id && self.obstacles.includes(other))
                .map(bounds)
                .chain(launcher.filter(|_| matches!(self.obstacles, Obstacles::EveryWindow)))
                .map(|obstacle| self.padded(obstacle))
                .collect()
        };
        let current = obstacles(|other| other.rect);
        if let Some(position) = preferred {
            let candidate = Rect::from_corners(position, position + rect.size());
            if on_screen(candidate, viewport)
                && !current
                    .iter()
                    .any(|obstacle| overlaps(candidate, *obstacle))
            {
                return Some(position);
            }
        }
        if !needed {
            return None;
        }
        // A later window may have been moved into the only gap. Then it gives
        // that gap back, so a window that reopens finds the room it had when
        // it first opened.
        free_position(viewport, rect, &current).or_else(|| {
            let opened = obstacles(|other| other.opening.unwrap_or(other.rect));
            free_position(viewport, rect, &opened)
        })
    }

    /// An obstacle with the room this window keeps from it.
    fn padded(&self, obstacle: Rect) -> Rect {
        let gap = Vec2::splat(self.gap);
        Rect::from_corners(obstacle.min - gap, obstacle.max + gap)
    }

    fn apply(
        &self,
        viewport: Vec2,
        frame: &Seen,
        seen: &[Seen],
        launcher: Option<Rect>,
        packs: &[Rect],
        frames: &mut Frames,
    ) -> bool {
        let Ok((_, mut node, _, mut state, ..)) = frames.get_mut(frame.entity) else {
            return false;
        };
        let remember = self.remember_scale_origin && launcher.is_some();
        let triggers = if remember {
            self.trigger_rects(seen, launcher)
        } else {
            Vec::new()
        };
        let preferred = if remember {
            state
                .position_fit
                .as_ref()
                .and_then(|fit| fit.preferred_arrangement(&node, &triggers))
                .filter(|&position| position != frame.rect.min)
        } else {
            None
        };
        let destination = self.destination(viewport, frame.rect, seen, launcher, packs, preferred);
        let mut moved = false;
        if let Some(position) = destination {
            let node = &mut *node;
            let (edge, x) = match self.anchor {
                Anchor::RightTop => (
                    &mut node.right,
                    viewport.x - position.x - frame.rect.width(),
                ),
                Anchor::LeftTop => (&mut node.left, position.x),
            };
            let side = px(x * frame.inverse);
            let top = px(position.y * frame.inverse);
            moved = *edge != side || node.top != top;
            *edge = side;
            node.top = top;
        }
        if remember
            && !moved
            && let Some(fit) = &mut state.position_fit
        {
            // Wait for fresh measurements before committing a new trigger's
            // settled projection. Canonical intent and Saved stay untouched.
            fit.remember_triggered_arrangement(&node, &triggers);
        }
        if let Some(position) = destination.filter(|_| moved) {
            let taken = Rect::from_corners(position, position + frame.rect.size());
            for other in seen
                .iter()
                .filter(|other| other.opening.is_some() && overlaps(taken, self.padded(other.rect)))
            {
                if let Ok((_, mut node, _, mut state, ..)) = frames.get_mut(other.entity)
                    && let Some(fit) = &mut state.position_fit
                {
                    fit.reopen(&mut node);
                }
            }
        }
        moved
    }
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

pub(super) fn arrange(
    viewport: Vec2,
    launchers: &Launchers,
    slots: &PackSlots,
    parents: &Query<&ChildOf>,
    frames: &mut Frames,
) {
    let launcher =
        launchers
            .single()
            .ok()
            .and_then(|(node, measured, transform, inherited, visibility)| {
                visible_rect(node, measured, transform, inherited, visibility)
            });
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
        seen.push(Seen {
            id,
            rect,
            entity,
            inverse: measured.inverse_scale_factor(),
            placed: state.placed(),
            minimized: state.minimized(),
            anchor: if drawn { anchor(node) } else { None },
            opening: state
                .position_fit
                .as_ref()
                .filter(|_| !state.placed())
                .and_then(|fit| fit.opening(node))
                .map(|corner| Rect::from_corners(corner, corner + rect.size())),
        });
    }

    let packs = pack_rects(&seen, slots, parents);
    for mover in movers(!packs.is_empty()) {
        for frame in seen.iter_mut().filter(|frame| frame.id == mover.id) {
            frame.opening = None;
        }
        let Some(frame) = seen.iter().rfind(|frame| {
            frame.id == mover.id
                && !frame.placed
                && (mover.while_minimized || !frame.minimized)
                && frame.anchor == Some(mover.anchor)
        }) else {
            continue;
        };
        if !frame.inverse.is_finite() || frame.inverse <= 0.0 {
            continue;
        }
        let moved = mover.apply(viewport, frame, &seen, launcher, &packs, frames);
        if moved {
            // Wait for the next measurement before choosing another gap.
            return;
        }
    }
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

/// Boundary candidates suffice for axis-aligned windows: a nearest available
/// rectangle touches the viewport, an obstacle, or the current position.
pub(super) fn free_position(viewport: Vec2, songs: Rect, obstacles: &[Rect]) -> Option<Vec2> {
    let size = songs.size();
    let maximum = viewport - size;
    if !maximum.is_finite() || maximum.min_element() < 0.0 {
        return None;
    }
    let current = songs.min.clamp(Vec2::ZERO, maximum);
    let mut xs = vec![0.0, maximum.x, current.x];
    let mut ys = vec![0.0, maximum.y, current.y];
    for obstacle in obstacles {
        xs.extend([obstacle.min.x - size.x, obstacle.max.x]);
        ys.extend([obstacle.min.y - size.y, obstacle.max.y]);
    }
    xs.retain(|x| x.is_finite() && *x >= 0.0 && *x <= maximum.x);
    ys.retain(|y| y.is_finite() && *y >= 0.0 && *y <= maximum.y);
    xs.sort_by(f32::total_cmp);
    ys.sort_by(f32::total_cmp);
    xs.dedup();
    ys.dedup();
    let mut best: Option<(f32, Vec2)> = None;
    for y in ys {
        for &x in &xs {
            let position = Vec2::new(x, y);
            let rect = Rect::from_corners(position, position + size);
            if obstacles.iter().any(|obstacle| overlaps(rect, *obstacle)) {
                continue;
            }
            let distance = position.distance_squared(songs.min);
            // Sorted axes make equal-distance choices deterministic.
            if best.is_none_or(|(previous, _)| distance < previous) {
                best = Some((distance, position));
            }
        }
    }
    best.map(|(_, position)| position)
}
