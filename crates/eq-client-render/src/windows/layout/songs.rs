//! Separate only the client's untouched Songs arrangement after UI measurement.
use super::super::{Layer, WindowId};
use super::Frames;
use bevy::prelude::*;

pub(super) fn arrange(viewport: Vec2, frames: &mut Frames) -> bool {
    let mut songs = None;
    let mut group = None;
    let mut obstacles = Vec::new();
    for (entity, node, measured, state, id, transform, inherited, visibility, drawn) in
        frames.iter()
    {
        let (Some(id), Some(transform)) = (id, transform) else {
            continue;
        };
        if node.display == Display::None
            || visibility == Some(&Visibility::Hidden)
            || inherited.is_some_and(|visible| !visible.get())
            || measured.size().min_element() <= 0.0
        {
            continue;
        }
        let rect = Rect::from_center_size(transform.translation, measured.size());
        if !rect.min.is_finite() || !rect.max.is_finite() {
            continue;
        }
        if *id == WindowId::ShortEffects {
            // Explicit defaults are TopLeft; saved, scripted and dragged places
            // set Frame::placed. Only the responsive arrangement is ours to move.
            if drawn
                && !state.placed()
                && node.position_type == PositionType::Absolute
                && node.left == Val::Auto
                && matches!(node.right, Val::Px(_))
                && matches!(node.top, Val::Px(_))
                && node.bottom == Val::Auto
                && node.margin == UiRect::ZERO
            {
                songs = Some((entity, rect, measured.inverse_scale_factor()));
            }
            continue;
        }
        if !matches!(id.describe().layer, Layer::Hud | Layer::Floating) {
            continue;
        }
        if *id == WindowId::Group {
            group = Some(rect);
        }
        let neighbor = *id == WindowId::ActionsWindow || id.arranged(|_| Vec2::ZERO).is_some();
        if matches!(id, WindowId::Group | WindowId::Effects) || neighbor && !state.placed() {
            obstacles.push(rect);
        }
    }
    let (Some((entity, rect, inverse)), Some(group)) = (songs, group) else {
        return false;
    };
    if !inverse.is_finite() || inverse <= 0.0 || !overlaps(rect, group) && on_screen(rect, viewport)
    {
        return false;
    }
    let Some(position) = free_position(viewport, rect, &obstacles) else {
        // No free full-size rectangle: do not resize or move somebody else's UI.
        return false;
    };
    let Ok((_, mut node, _, _, _, _, _, _, _)) = frames.get_mut(entity) else {
        return false;
    };
    let right = px((viewport.x - position.x - rect.width()) * inverse);
    let top = px(position.y * inverse);
    let moved = node.right != right || node.top != top;
    node.right = right;
    node.top = top;
    moved
}

fn on_screen(rect: Rect, viewport: Vec2) -> bool {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_reported_overlap_fits_beside_group_and_clear_of_untouched_neighbors() {
        let songs = Rect::from_corners(Vec2::new(853.0, 394.0), Vec2::new(1000.0, 597.0));
        let obstacles = [
            Rect::from_corners(Vec2::new(853.0, 288.0), Vec2::new(1000.0, 492.0)),
            Rect::from_corners(Vec2::new(777.0, 0.0), Vec2::new(910.0, 394.0)),
            Rect::from_corners(Vec2::new(853.0, 665.0), Vec2::new(1000.0, 709.0)),
        ];
        let position = free_position(Vec2::new(1000.0, 900.0), songs, &obstacles).unwrap();
        let result = Rect::from_corners(position, position + songs.size());
        assert!(on_screen(result, Vec2::new(1000.0, 900.0)));
        assert!(obstacles.iter().all(|other| !overlaps(result, *other)));
        assert_eq!(result.size(), songs.size());
    }

    #[test]
    fn a_small_viewport_uses_free_space_without_shrinking_the_song_slots() {
        let viewport = Vec2::new(640.0, 480.0);
        let songs = Rect::from_corners(Vec2::new(493.0, 394.0), Vec2::new(640.0, 597.0));
        let obstacles = [
            Rect::from_corners(Vec2::new(493.0, 250.0), Vec2::new(640.0, 454.0)),
            Rect::from_corners(Vec2::new(507.0, 0.0), Vec2::new(640.0, 394.0)),
        ];
        let position = free_position(viewport, songs, &obstacles).unwrap();
        let result = Rect::from_corners(position, position + songs.size());
        assert!(on_screen(result, viewport));
        assert!(obstacles.iter().all(|other| !overlaps(result, *other)));
        assert_eq!(result.size(), songs.size());
    }

    #[test]
    fn a_clear_position_stays_put_and_an_impossible_fit_invents_no_space() {
        let songs = Rect::from_corners(Vec2::new(400.0, 100.0), Vec2::new(547.0, 303.0));
        assert_eq!(
            free_position(Vec2::new(1000.0, 900.0), songs, &[]),
            Some(songs.min)
        );
        assert!(free_position(Vec2::new(100.0, 100.0), songs, &[]).is_none());
    }
}
