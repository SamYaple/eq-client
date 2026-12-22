//! Shared window resize geometry and saved dimensions.
use bevy::prelude::*;

/// The least any resizable window may be: this client's usability minimum, not
/// a native constant. [`super::Frame::sizing`] takes a window's own floor, which
/// may be more, such as the size the skin gives it.
pub(super) const MINIMUM: Vec2 = Vec2::new(160.0, 100.0);
/// How far the resize border reaches into the frame, in logical pixels. It lies
/// over the window's contents and under its title bar's buttons.
const BAND: f32 = 6.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Size {
    pub scope: u64,
    pub dimensions: Vec2,
}

impl Size {
    pub(super) fn valid(self) -> bool {
        self.dimensions.is_finite()
            // A vertical drag can keep an initially narrow width. Only the
            // matching live frame knows whether that width is its own.
            && self.dimensions.x > 0.0
            && self.reaches(MINIMUM).y
            && (self.dimensions.x + self.dimensions.y).is_finite()
    }

    /// The axes on which it is no less than this. A size dragged to its
    /// floor is the difference of two rounded edges, so it may miss the
    /// floor by that rounding.
    pub(super) fn reaches(self, floor: Vec2) -> BVec2 {
        const ROUNDING: f32 = 0.01;
        (self.dimensions + ROUNDING).cmpge(floor)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Edges {
    pub x: i8,
    pub y: i8,
}

impl Edges {
    /// Try the middle of the requested band first, then clear stretches
    /// along it. The same edge test as a real press must accept the point.
    pub(crate) fn points(self, size: Vec2) -> impl Iterator<Item = Vec2> {
        [0.5, 0.25, 0.75, 0.1, 0.9]
            .into_iter()
            .take(if self.x != 0 && self.y != 0 { 1 } else { 5 })
            .filter_map(move |fraction| {
                let axis = |side, extent: f32| match side {
                    -1 => BAND * 0.5,
                    1 => extent - BAND * 0.5,
                    _ => fraction * extent,
                };
                let at = Vec2::new(axis(self.x, size.x), axis(self.y, size.y));
                (Self::at(at, size) == Some(self)).then_some(at)
            })
    }

    /// A selected axis starts at measured bounds. Preserve an untouched explicit
    /// logical axis: rounded physical edges can normalize below its minimum,
    /// and retained child layout consumes that explicit size, not the UI minimum.
    pub(super) fn start_size(self, measured: Vec2, node: &Node) -> Vec2 {
        let mut size = measured;
        for (axis, side, declared) in [(0, self.x, node.width), (1, self.y, node.height)] {
            if side == 0
                && let Val::Px(value) = declared
                && value.is_finite()
                && value > 0.0
            {
                size[axis] = value;
            }
        }
        size
    }

    /// Corners select both axes. Points beyond the frame never start a resize.
    pub(crate) fn at(point: Vec2, size: Vec2) -> Option<Self> {
        if !point.is_finite()
            || !size.is_finite()
            || point.cmplt(Vec2::ZERO).any()
            || point.cmpgt(size).any()
        {
            return None;
        }
        let axis = |point: f32, length: f32| {
            if point <= BAND.min(length * 0.5) {
                -1
            } else {
                i8::from(point >= length - BAND.min(length * 0.5))
            }
        };
        let edges = Self {
            x: axis(point.x, size.x),
            y: axis(point.y, size.y),
        };
        (edges.x != 0 || edges.y != 0).then_some(edges)
    }

    /// Changes selected edges only, including when the pointer crosses its
    /// opposite edge. Keep the selected top/left reachable on screen.
    pub(super) fn dragged(self, start: Rect, delta: Vec2, minimum: Vec2) -> Rect {
        let mut result = start;
        for (axis, side) in [(0, self.x), (1, self.y)] {
            if side < 0 {
                result.min[axis] = (start.min[axis] + delta[axis])
                    .clamp(0.0, (start.max[axis] - minimum[axis]).max(0.0));
            } else if side > 0 {
                result.max[axis] =
                    (start.max[axis] + delta[axis]).max(start.min[axis] + minimum[axis]);
            }
        }
        result
    }
}

#[cfg(test)]
mod tests;
