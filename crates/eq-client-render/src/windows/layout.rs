//! In-memory layout continuity across zone-driven HUD reconstruction.
use super::{DragHandle, Frame, LayoutKey, MinimizeLabel, TitleBar, collapse};
use bevy::prelude::*;
use std::collections::BTreeMap;

mod actions;
mod songs;

type Frames<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static mut Node,
        &'static ComputedNode,
        &'static Frame,
        Option<&'static super::WindowId>,
        Option<&'static UiGlobalTransform>,
        Option<&'static InheritedVisibility>,
        Option<&'static Visibility>,
        Has<crate::skinned::Drawn>,
    ),
>;

/// A window's placement, and the frame it was last seen on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Saved {
    /// A different frame with the same key takes this placement.
    pub entity: Entity,
    pub edges: [Val; 4],
    pub margin: UiRect,
    pub position_type: PositionType,
    pub minimized: bool,
    /// Moved or minimized by the player; only these are kept between runs.
    pub placed: bool,
    pub size: Option<super::resize::Size>,
}

/// Window placements by window, kept through scene despawns.
#[derive(Resource, Default)]
pub(crate) struct Layouts(pub(super) BTreeMap<super::WindowId, Saved>);

impl Layouts {
    /// Place a newly detached group at the drop, replacing the saved layout
    /// of any previous group that used this slot.
    pub(crate) fn place_chat_group(&mut self, id: super::WindowId, position: Vec2) {
        self.0.insert(
            id,
            Saved {
                entity: Entity::PLACEHOLDER,
                edges: [
                    px(position.x.max(0.0)),
                    px(position.y.max(0.0)),
                    Val::Auto,
                    Val::Auto,
                ],
                margin: UiRect::ZERO,
                position_type: PositionType::Absolute,
                minimized: false,
                placed: true,
                size: None,
            },
        );
    }
}

/// Keeps explicitly placed panels reachable after resizing or UI scale changes.
#[allow(clippy::needless_pass_by_value)]
pub(crate) fn constrain(
    windows: Query<&Window, With<bevy::window::PrimaryWindow>>,
    mut frames: Frames,
    drag: Option<Res<super::DragState>>,
    options: Option<Res<crate::options::OptionsState>>,
    launchers: actions::Launchers,
) {
    let Ok(window) = windows.single() else {
        return;
    };
    let viewport = window.physical_size().as_vec2();
    if viewport.min_element() <= 0.0 {
        return;
    }
    for (entity, mut node, computed, ..) in &mut frames {
        if drag.as_ref().is_some_and(|drag| {
            drag.active
                .as_ref()
                .is_some_and(|active| active.frame == entity)
        }) {
            continue;
        }
        // Leave responsive default anchors and hidden/unlaid-out panels alone.
        let (Val::Px(left), Val::Px(top)) = (node.left, node.top) else {
            continue;
        };
        if node.position_type != PositionType::Absolute
            || node.right != Val::Auto
            || node.bottom != Val::Auto
            || node.margin != UiRect::ZERO
            || computed.size().min_element() <= 0.0
        {
            continue;
        }
        let maximum =
            ((viewport - computed.size()) * computed.inverse_scale_factor()).max(Vec2::ZERO);
        let position = Vec2::new(left, top).clamp(Vec2::ZERO, maximum);
        if position != Vec2::new(left, top) {
            node.left = px(position.x);
            node.top = px(position.y);
        }
    }
    // If Songs moved, its transform still describes the previous layout.
    // Let it be measured before Actions chooses a gap beside its neighbors.
    if options.as_ref().is_some_and(|options| {
        options
            .options
            .qol
            .on(eq_client_core::qol::Fix::WindowsApart)
    }) && drag.as_ref().is_none_or(|drag| drag.active.is_none())
        && !songs::arrange(viewport, &mut frames)
    {
        actions::arrange(viewport, &launchers, &mut frames);
    }
}

/// Restores replacement frames before layout, saving subsequent user changes.
#[allow(clippy::needless_pass_by_value, clippy::too_many_arguments)]
pub(crate) fn remember(
    keys: Query<(&LayoutKey, &DragHandle)>,
    mut frames: Query<(&mut Node, &mut Frame, Has<crate::skinned::Drawn>)>,
    children: Query<&Children>,
    titles: Query<(), With<TitleBar>>,
    mut body: Query<&mut Node, Without<Frame>>,
    mut labels: Query<(&MinimizeLabel, &mut Text)>,
    mut layouts: ResMut<Layouts>,
) {
    for (key, handle) in &keys {
        let Ok((mut node, mut frame, skinned)) = frames.get_mut(handle.0) else {
            continue;
        };
        if let Some(saved) = layouts
            .0
            .get(&key.0)
            .filter(|saved| saved.entity != handle.0)
        {
            // An unplaced fallback snapshot has no authority over a newly
            // loaded skin's location. Explicit choices still win, and windows
            // retaining fallback chrome keep their in-memory continuity.
            if saved.placed || !skinned {
                [node.left, node.top, node.right, node.bottom] = saved.edges;
                node.margin = saved.margin;
                node.position_type = saved.position_type;
            }
            frame.placed |= saved.placed;
            frame.size = saved.size.filter(|size| size.valid());
            if let Some(size) = frame.preferred_size() {
                node.width = px(size.x);
                node.height = px(size.y);
            }
            if saved.minimized && key.0.can_minimize() {
                frame.minimized = true;
                collapse(
                    &mut node,
                    &mut frame,
                    children.get(handle.0).ok(),
                    &titles,
                    &mut body,
                );
                for (label, mut text) in &mut labels {
                    if label.0 == handle.0 {
                        text.0 = "+".into();
                    }
                }
            }
        }
        layouts.0.insert(
            key.0,
            Saved {
                entity: handle.0,
                edges: [node.left, node.top, node.right, node.bottom],
                margin: node.margin,
                position_type: node.position_type,
                minimized: frame.minimized,
                placed: frame.placed,
                size: frame.size,
            },
        );
    }
}

#[cfg(test)]
mod tests;
