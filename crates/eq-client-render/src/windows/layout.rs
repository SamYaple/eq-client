//! In-memory layout continuity across zone-driven HUD reconstruction.
use super::{DragHandle, Frame, LayoutKey, MinimizeLabel, TitleBar, collapse};
use bevy::prelude::*;
use std::collections::BTreeMap;

mod apart;
mod position;
pub(super) use position::Fit;
mod first;
pub(super) use first::Picture;
pub(crate) use first::keep_back;

type Frames<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static mut Node,
        &'static ComputedNode,
        &'static mut Frame,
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

/// Whether the loading screen hides every window, so that they may still be
/// arranged together: the player has seen none of them in its place yet.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Covered(pub(crate) bool);

/// The windows stand inside the screen, at the place this frame draws them.
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct Constrained;

/// Consume current inherited visibility, including a frame's first visible
/// update, without changing the existing post-layout projection contract.
pub(super) fn install_constraint(app: &mut App) {
    app.add_systems(
        PostUpdate,
        (constrain, carry)
            .chain()
            .in_set(Constrained)
            .after(bevy::ui::UiSystems::Layout)
            .after(crate::skinned::Fitted)
            .after(bevy::camera::visibility::VisibilitySystems::VisibilityPropagate)
            // What a window clips goes where the window goes.
            .before(bevy::ui::UiSystems::PostLayout),
    );
}

/// Draws the windows [`constrain`] moved where it put them, a frame before the
/// layout does. A window that opens would otherwise be seen to jump.
pub(super) fn carry(
    mut frames: Query<(Entity, &mut Frame)>,
    children: Query<&Children>,
    mut laid: Query<&mut UiGlobalTransform>,
) {
    for (entity, mut frame) in &mut frames {
        if frame.carried == Vec2::ZERO {
            continue;
        }
        let by = std::mem::take(&mut frame.carried);
        let nodes = std::iter::once(entity).chain(children.iter_descendants(entity));
        super::move_laid(nodes, by, &mut laid);
    }
}

/// Keeps explicitly placed panels reachable after resizing or UI scale
/// changes, and untouched ones apart.
pub(crate) fn constrain(
    windows: Query<&Window, With<bevy::window::PrimaryWindow>>,
    mut frames: Frames,
    drag: Option<Res<super::DragState>>,
    options: Option<Res<crate::options::OptionsState>>,
    mut around: apart::Around,
) {
    let Ok(window) = windows.single() else {
        return;
    };
    let viewport = window.physical_size().as_vec2();
    if viewport.min_element() <= 0.0 {
        return;
    }
    let before: Vec<_> = frames
        .iter()
        .map(|(entity, node, ..)| (entity, position::Position::read(node)))
        .collect();
    let apart = options.is_some_and(|options| {
        options
            .options
            .qol
            .on(eq_client_core::qol::Fix::WindowsApart)
    });
    place(
        viewport,
        &mut frames,
        drag.as_deref(),
        apart.then_some(&mut around),
    );
    for (entity, before) in before {
        if let Ok((_, node, measured, mut frame, _, Some(laid), ..)) = frames.get_mut(entity)
            && position::Position::read(&node) != before
            && let Some(corner) = frame
                .position_fit
                .as_ref()
                .and_then(|fit| fit.corner(&node))
        {
            // The layout rounds a window's place to whole pixels.
            frame.carried = corner.round() - (laid.translation - measured.size() * 0.5);
        }
    }
}

fn place(
    viewport: Vec2,
    frames: &mut Frames,
    drag: Option<&super::DragState>,
    around: Option<&mut apart::Around>,
) {
    let mut changed = false;
    for (entity, mut node, computed, mut state, _, _, inherited, visible, _) in frames.iter_mut() {
        if drag.is_some_and(|drag| {
            drag.active
                .as_ref()
                .is_some_and(|active| active.frame == entity)
        }) || node.display == Display::None
            || (state.picture == Picture::Drawn
                && (visible == Some(&Visibility::Hidden)
                    || inherited.is_some_and(|visible| !visible.get())))
            || !computed.size().is_finite()
            || computed.size().min_element() <= 0.0
            || !computed.inverse_scale_factor().is_finite()
            || computed.inverse_scale_factor() <= 0.0
        {
            continue;
        }
        let fit = state.position_fit.get_or_insert_with(|| Fit::new(&node));
        // The projection tells whether it moved the frame, so a frame at rest
        // is not laid out again.
        if fit.project(node.bypass_change_detection(), computed, viewport) {
            node.set_changed();
            changed = true;
        }
    }
    // The transforms still describe the previous projection. Measure it before
    // any overlap policy uses the new positions as physical obstacles.
    if changed {
        return;
    }
    if let Some(around) = around
        && drag.is_none_or(|drag| drag.active.is_none())
    {
        apart::arrange(viewport, around, frames);
    }
    for (_, node, _, mut state, ..) in frames.iter_mut() {
        if let Some(fit) = &mut state.position_fit {
            fit.record(&node);
        }
    }
}

/// Restores replacement frames before layout, saving subsequent user changes.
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
                frame.position_fit = None;
            }
            frame.placed |= saved.placed;
            frame.restore_size(saved.size.filter(|size| size.valid()));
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
        let position = frame
            .position_fit
            .as_ref()
            .map_or_else(|| position::Position::read(&node), |fit| fit.intent(&node));
        if !position.valid() {
            continue;
        }
        layouts.0.insert(
            key.0,
            Saved {
                entity: handle.0,
                edges: position.edges,
                margin: position.margin,
                position_type: position.kind,
                minimized: frame.minimized,
                placed: frame.placed,
                size: frame.size,
            },
        );
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod adaptive_tests;

#[cfg(test)]
pub(super) mod visibility_tests;

#[cfg(test)]
pub(super) use adaptive_tests::installed_position_round_trips_preserve_children_choices_and_the_full_window_launcher;
