//! The button marker and pointer state our controls are built on. Bevy 0.20
//! deprecates its own; these keep one place to change when it drops them.
use bevy::{prelude::*, ui::FocusPolicy};

/// Whether the pointer is over a control or presses it.
#[expect(deprecated, reason = "our controls read it until they move to picking")]
pub type Interaction = bevy::ui::Interaction;

/// A control the pointer can press.
#[derive(Component, Clone, Copy, Debug, Default)]
#[require(Node, FocusPolicy::Block, Interaction)]
pub struct Button;

/// The upright world rectangle a node's inherited clips leave, for tests.
#[cfg(test)]
pub trait ClipRect {
    fn clip_rect(&self) -> Rect;
}

#[cfg(test)]
impl ClipRect for CalculatedClip {
    fn clip_rect(&self) -> Rect {
        self.rects().map_or(Rect::default(), |rects| {
            rects
                .iter()
                .map(|clip| {
                    let world = clip.world_to_clip_local.inverse();
                    Rect::from_corners(
                        world.transform_point2(clip.rect.min),
                        world.transform_point2(clip.rect.max),
                    )
                })
                .reduce(|all, clip| all.intersect(clip))
                .unwrap_or(Rect {
                    min: Vec2::NEG_INFINITY,
                    max: Vec2::INFINITY,
                })
        })
    }
}
