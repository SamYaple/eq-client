//! A window's first picture. The pages under its tabs are placed from how
//! large the last frame laid it out, so in the frame that opens it they are
//! not where they belong yet.
use super::{super::WindowId, Frame};
use crate::skinned::MeasuredPart;
use bevy::prelude::*;
use std::collections::BTreeSet;

/// Whether a window that shows is drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(in crate::windows) enum Picture {
    #[default]
    Drawn,
    /// Kept back until it has been laid out ([`keep_back`]).
    KeptBack,
}

/// Draws a window that holds measured parts once it has been laid out, a
/// frame after it opens. Any other window is drawn at once, and so is one
/// that takes the place of a window drawn in the last frame, which would
/// otherwise blink.
pub(crate) fn keep_back(
    mut frames: Query<(
        Entity,
        &WindowId,
        &Node,
        &ComputedNode,
        &mut Frame,
        &mut Visibility,
    )>,
    children: Query<&Children>,
    parts: Query<(), MeasuredPart>,
    mut shown: Local<BTreeSet<WindowId>>,
) {
    let before = std::mem::take(&mut *shown);
    for (entity, id, node, computed, mut frame, mut visibility) in &mut frames {
        if node.display == Display::None {
            continue;
        }
        shown.insert(*id);
        let laid_out = computed.size().min_element() > 0.0;
        if frame.picture == Picture::KeptBack {
            if laid_out {
                frame.picture = Picture::Drawn;
                *visibility = Visibility::Inherited;
            }
        } else if !laid_out
            && !before.contains(id)
            && *visibility == Visibility::Inherited
            && children
                .iter_descendants(entity)
                .any(|part| parts.contains(part))
        {
            frame.picture = Picture::KeptBack;
            *visibility = Visibility::Hidden;
        }
    }
}
