//! Bounded semantic world and selection-preview gestures. No OS pointer or camera pose is changed.
use std::time::Duration;

use bevy::prelude::*;

use super::super::{ExpectedWorld, Script};
use crate::{camera::MouseLook, online::OnlineState};

/// What the script does this frame with its pointer apart from its buttons:
/// the camera's right-button look, and the wheel.
#[derive(Default, Resource)]
pub(crate) struct WorldInput {
    pub(crate) active: bool,
    pub(crate) held: bool,
    pub(crate) delta: Vec2,
    /// Wheel lines the script turns, upward positive. While it has a gesture
    /// this is set even with no turn, so the player's wheel stays out of it.
    pub(crate) wheel: Option<f32>,
    /// Selection key and hit-tested logical UI point; never a world gesture.
    pub(crate) preview: Option<(crate::select_preview::Listed, Vec2)>,
}

/// Owned by the executor, so all ordinary release/cancel paths withdraw it.
pub(in crate::script) struct WorldGesture {
    scope: Option<ExpectedWorld>,
    preview: Option<(crate::select_preview::Listed, Vec2)>,
    pub(in crate::script) held: bool,
    pub(in crate::script) delta: Vec2,
    pub(in crate::script) scroll: f32,
    sampled: Duration,
}

impl WorldGesture {
    pub(in crate::script) fn new(online: &OnlineState, held: bool, scroll: f32) -> Self {
        Self {
            scope: crate::script::scope::current(online),
            preview: None,
            held,
            delta: Vec2::ZERO,
            scroll,
            sampled: Duration::ZERO,
        }
    }

    pub(in crate::script) fn for_preview(
        listed: crate::select_preview::Listed,
        point: Vec2,
        scroll: f32,
    ) -> Self {
        Self {
            scope: None,
            preview: Some((listed, point)),
            held: false,
            delta: Vec2::ZERO,
            scroll,
            sampled: Duration::ZERO,
        }
    }

    pub(in crate::script) fn refusal(&self, online: &OnlineState) -> Option<String> {
        if let Some((listed, _)) = self.preview {
            return (crate::select_preview::current_listed(online) != Some(listed))
                .then(|| "Preview gesture lost its selected character".to_owned());
        }
        match &self.scope {
            Some(scope) => crate::script::scope::refusal(scope, online),
            None if online.enabled => Some("World gesture lost its offline input scope".into()),
            None => None,
        }
    }

    /// Keeps the final displacement held for one input frame before release.
    /// The sum is independent of frame cadence, including a delayed frame.
    pub(in crate::script) fn sample(
        &mut self,
        total: Vec2,
        duration: Duration,
        elapsed: Duration,
    ) -> bool {
        if self.sampled >= duration {
            return true;
        }
        let until = elapsed.min(duration);
        self.delta =
            total * (until.saturating_sub(self.sampled).as_secs_f32() / duration.as_secs_f32());
        self.sampled = until;
        false
    }

    pub(in crate::script) fn clear_frame(&mut self) {
        self.delta = Vec2::ZERO;
        self.scroll = 0.0;
    }
}

/// Shares the existing right-press arbitration, after fresh admission guards
/// and before the wheel is read and the character and camera move. Script
/// deltas remain separate from native device messages, avoiding replay and
/// self-takeover.
pub(crate) fn apply(
    script: Option<Res<Script>>,
    online: Res<OnlineState>,
    mut input: ResMut<WorldInput>,
    mut look: ResMut<MouseLook>,
    mut aim: ResMut<crate::camera::MouseAim>,
    mouse: Res<ButtonInput<MouseButton>>,
) {
    let was_held = input.held;
    *input = WorldInput {
        wheel: script
            .as_ref()
            .filter(|script| script.background_owns_input())
            .and_then(|script| script.notch),
        ..default()
    };
    let gesture = script
        .filter(|script| script.background_owns_input())
        .and_then(|script| {
            script
                .world_gesture
                .as_ref()
                .filter(|gesture| {
                    gesture.refusal(&online).is_none()
                        && (gesture.preview.is_some()
                            || (online.selection.is_none()
                                && !online.world().is_dead()
                                && !online.world().is_unconscious()
                                && (!online.enabled || online.in_world())))
                })
                .map(|gesture| (gesture.held, gesture.delta, gesture.scroll, gesture.preview))
        });
    if let Some((held, delta, scroll, preview)) = gesture {
        input.active = true;
        input.held = held;
        input.delta = delta;
        input.wheel = Some(scroll);
        input.preview = preview;
        if preview.is_some() && was_held && !mouse.pressed(MouseButton::Right) {
            look.right(false, false, false);
            aim.interrupted = true;
        }
        if held {
            // The executor already hit-tested the drawn script pointer over
            // visible world space. Once captured, ordinary look stays held.
            look.right(true, true, true);
            if !was_held {
                aim.acquired = true;
            }
            aim.interrupted = false;
        }
    } else if was_held && !mouse.pressed(MouseButton::Right) {
        // A real right press belongs to native look now and survives takeover.
        look.right(false, false, false);
        aim.interrupted = true;
    }
}

/// What [`apply`] writes, for a hand-built test app that runs it.
#[cfg(test)]
pub(crate) fn resources(app: &mut App) {
    app.init_resource::<WorldInput>()
        .init_resource::<MouseLook>()
        .init_resource::<crate::camera::MouseAim>();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn displacement_is_bounded_and_final_motion_precedes_release() {
        let mut gesture = WorldGesture::new(&OnlineState::new(false), true, 0.0);
        let total = Vec2::new(120.0, -40.0);
        let duration = Duration::from_millis(100);
        let mut sum = Vec2::ZERO;
        for ms in [10, 30, 300] {
            gesture.clear_frame();
            assert!(!gesture.sample(total, duration, Duration::from_millis(ms)));
            sum += gesture.delta;
        }
        assert!((sum - total).length() < 0.0001);
        gesture.clear_frame();
        assert!(gesture.sample(total, duration, Duration::from_millis(301)));
        assert_eq!(gesture.delta, Vec2::ZERO);
    }
}
