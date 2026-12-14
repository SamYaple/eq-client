//! Client layout policy for untouched Actions beside the client's EQ launcher.
use super::super::{Layer, WindowId, menu::Launcher};
use super::{Frames, songs};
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

pub(super) fn arrange(viewport: Vec2, launchers: &Launchers, frames: &mut Frames) {
    let Ok((node, measured, transform, inherited, visibility)) = launchers.single() else {
        return;
    };
    let Some(launcher) = visible_rect(node, measured, transform, inherited, visibility) else {
        return;
    };
    let mut actions = None;
    let mut obstacles = vec![launcher];
    for (entity, node, measured, state, id, transform, inherited, visibility, drawn) in
        frames.iter()
    {
        let (Some(id), Some(transform)) = (id, transform) else {
            continue;
        };
        let Some(rect) = visible_rect(node, measured, transform, inherited, visibility) else {
            continue;
        };
        if *id == WindowId::ActionsWindow {
            // Saved/imported placements, completed drags and script moves win.
            // The first-run INI/skin location remains unplaced and may reflow.
            if drawn
                && !state.placed()
                && !state.minimized()
                && node.position_type == PositionType::Absolute
                && matches!(node.left, Val::Px(_))
                && matches!(node.top, Val::Px(_))
                && node.right == Val::Auto
                && node.bottom == Val::Auto
                && node.margin == UiRect::ZERO
            {
                actions = Some((entity, rect, measured.inverse_scale_factor()));
            }
        } else if matches!(id.describe().layer, Layer::Hud | Layer::Floating) {
            // Other windows are obstacles, including the player's placements.
            obstacles.push(rect);
        }
    }
    let Some((entity, rect, inverse)) = actions else {
        return;
    };
    if !inverse.is_finite() || inverse <= 0.0 || !songs::overlaps(rect, launcher) {
        return;
    }
    // Leave one physical pixel for independently rounded UI edges. This does
    // not depend on ideal authored sizes, DPI or the user's UI scale.
    for obstacle in &mut obstacles {
        obstacle.min -= Vec2::ONE;
        obstacle.max += Vec2::ONE;
    }
    let Some(position) = songs::free_position(viewport, rect, &obstacles) else {
        return;
    };
    let Ok((_, mut node, ..)) = frames.get_mut(entity) else {
        return;
    };
    node.left = px(position.x * inverse);
    node.top = px(position.y * inverse);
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
