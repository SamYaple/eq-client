use super::SlotButton;
use crate::controls_base::Interaction;
use crate::online::OnlineState;
use bevy::{ecs::system::SystemParam, prelude::*};
use eq_client_core::inventory::InventorySlot;
use std::time::Instant;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Target {
    pub(super) entity: Entity,
    pub(super) slot: InventorySlot,
    session: Option<u64>,
    pub(super) item: u32,
    revision: u64,
}

pub(crate) struct Press<T>(Option<(T, Instant, bool)>);

impl<T> Default for Press<T> {
    fn default() -> Self {
        Self(None)
    }
}

pub(crate) enum Action<T> {
    Tap(T),
    Inspect(T),
    Close(T),
}

impl<T: Copy + Eq> Press<T> {
    pub(crate) fn started(&self) -> Option<T> {
        self.0.map(|(target, ..)| target)
    }

    pub(crate) fn cancel_if(&mut self, matches: impl FnOnce(T) -> bool) {
        if self.0.is_some_and(|(target, ..)| matches(target)) {
            self.0 = None;
        }
    }

    pub(crate) fn action(
        &mut self,
        mouse: &ButtonInput<MouseButton>,
        now: Instant,
        over: Option<T>,
    ) -> Option<Action<T>> {
        if mouse.just_pressed(MouseButton::Right) {
            self.0 = over.map(|target| (target, now, false));
        }
        let (start, since, held) = self.0?;
        if mouse.pressed(MouseButton::Left) || mouse.just_released(MouseButton::Left) {
            self.0 = None;
            return None;
        }
        if mouse.just_released(MouseButton::Right) {
            self.0 = None;
            return (over == Some(start)).then_some(if held {
                Action::Close(start)
            } else {
                Action::Tap(start)
            });
        }
        if !mouse.pressed(MouseButton::Right) {
            self.0 = None;
        } else if !held && now.saturating_duration_since(since) > crate::hud::hotbar::carry::HOLD {
            // Titanium polls the hold once; its slot handler requires the pointer inside.
            self.0 = over
                .filter(|target| *target == start)
                .map(|target| (target, since, true));
            return self.0.map(|_| Action::Inspect(start));
        }
        None
    }
}

pub(super) type SlotPress = Press<Target>;
#[derive(SystemParam)]
pub(crate) struct Buttons<'w, 's> {
    clock: crate::real_clock::RealClock<'w>,
    mouse: Res<'w, ButtonInput<MouseButton>>,
    controls: Query<'w, 's, (Entity, &'static Interaction, &'static SlotButton)>,
}

impl Buttons<'_, '_> {
    pub(super) fn action(
        &self,
        press: &mut SlotPress,
        online: &OnlineState,
    ) -> Option<Action<Target>> {
        let inventory = online.world().inventory();
        let hovered = if self.mouse.just_pressed(MouseButton::Right) {
            self.controls
                .iter()
                .find(|(_, i, _)| **i == Interaction::Hovered)
        } else {
            press
                .started()
                .and_then(|start| self.controls.get(start.entity).ok())
                .filter(|(_, i, _)| **i != Interaction::None)
        };
        let over = hovered.and_then(|(entity, _, slot)| {
            inventory.items().get(&slot.0).map(|item| Target {
                entity,
                slot: slot.0,
                item: item.details.id,
                revision: inventory.revision(),
                session: online.world().session_id(),
            })
        });
        press.action(&self.mouse, self.clock.now(), over)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn holds_off_the_origin_or_after_replacement_never_use_either_slot() {
        let now = Instant::now();
        for outside in [None, Some(2)] {
            let mut mouse = ButtonInput::default();
            let mut press = Press::default();
            mouse.press(MouseButton::Right);
            assert!(press.action(&mouse, now, Some(1)).is_none());
            mouse.clear();
            assert!(
                press
                    .action(&mouse, now + Duration::from_secs(1), outside)
                    .is_none()
            );
            mouse.release(MouseButton::Right);
            assert!(
                press
                    .action(&mouse, now + Duration::from_secs(2), Some(1))
                    .is_none()
            );
        }
    }
}
