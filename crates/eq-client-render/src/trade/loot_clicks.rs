//! Loot cells retain which button chose the destination until submission.
use super::Action;
use crate::inventory::right_button::Action as Right;
use bevy::{ecs::system::SystemParam, prelude::*};
use eq_client_core::{inventory::InventorySlot, world::ClientWorld};

#[cfg(test)]
mod tests;

#[derive(Clone, Copy, PartialEq, Eq)]
struct Target {
    entity: Entity,
    session: u64,
    corpse: u16,
    place: u16,
    item: u32,
}

/// Right release belongs to this original control, admission, corpse and item.
#[derive(Default)]
pub(super) struct Press(crate::inventory::right_button::Press<Target>);

impl Press {
    pub(super) fn cancel_target(&mut self, entity: Entity) {
        self.0.cancel_if(|target| target.entity == entity);
    }
}

pub(super) fn cursor_empty(world: &ClientWorld) -> bool {
    !world
        .inventory()
        .items()
        .contains_key(&InventorySlot::CURSOR)
}

/// Freeze the original cell's admission, corpse and item identity.
fn target(world: &ClientWorld, entity: Entity, action: Action) -> Option<Target> {
    let session = world.session_id()?;
    let loot = world.loot()?;
    let Action::Take { place, .. } = action else {
        return None;
    };
    Some(Target {
        entity,
        session,
        corpse: loot.corpse_id,
        place,
        item: loot.items.get(&place)?.details.id,
    })
}

/// Reads the same hit-tested controls for ordinary and skinned loot windows.
#[derive(SystemParam)]
pub(crate) struct Buttons<'w, 's> {
    items: Option<ResMut<'w, crate::items::ItemState>>,
    keys: Option<Res<'w, ButtonInput<KeyCode>>>,
    mouse: Option<Res<'w, ButtonInput<MouseButton>>>,
    controls: Query<
        'w,
        's,
        (
            Entity,
            &'static Action,
            &'static Interaction,
            Has<crate::tooltip::ScriptPressed>,
        ),
    >,
}

impl Buttons<'_, '_> {
    /// The second result identifies only this frame's real right-button take;
    /// the wire destination flag alone is not input provenance.
    pub(super) fn actions(
        &mut self,
        world: &ClientWorld,
        pressed: &mut Press,
        now: std::time::Instant,
    ) -> (Vec<Action>, bool) {
        let Some(mouse) = self.mouse.as_deref() else {
            pressed.0.cancel_if(|_| true);
            return (Vec::new(), false);
        };
        // Only a fresh manual take uses this choice; hold inspection still runs.
        let take_allowed = !world.casting().holds_courtesy();
        if mouse.pressed(MouseButton::Left) || mouse.just_released(MouseButton::Left) {
            pressed.0.cancel_if(|_| true);
            let actions = if mouse.just_pressed(MouseButton::Left) && take_allowed {
                self.controls
                    .iter()
                    .filter_map(|(_, action, interaction, _)| match action {
                        Action::Take { place, .. } if *interaction == Interaction::Pressed => {
                            Some(Action::Take {
                                place: *place,
                                auto: false,
                            })
                        }
                        _ => None,
                    })
                    .collect()
            } else {
                Vec::new()
            };
            return (actions, false);
        }
        let hovered = if mouse.just_pressed(MouseButton::Right) {
            self.controls
                .iter()
                .find(|(_, action, interaction, scripted)| {
                    matches!(action, Action::Take { .. })
                        && *scripted
                        && **interaction == Interaction::Pressed
                })
                .or_else(|| {
                    self.controls.iter().find(|(_, action, interaction, _)| {
                        matches!(action, Action::Take { .. })
                            && **interaction == Interaction::Hovered
                    })
                })
        } else {
            pressed
                .0
                .started()
                .and_then(|start| self.controls.get(start.entity).ok())
                .filter(|(_, _, i, _)| **i != Interaction::None)
        };
        let over = hovered.and_then(|(entity, action, ..)| target(world, entity, *action));
        match pressed.0.action(mouse, now, over) {
            Some(Right::Tap(start))
                if take_allowed
                    && !self.keys.as_deref().is_some_and(|keys| {
                        keys.any_pressed([
                            KeyCode::ShiftLeft,
                            KeyCode::ShiftRight,
                            KeyCode::AltLeft,
                            KeyCode::AltRight,
                            KeyCode::ControlLeft,
                            KeyCode::ControlRight,
                        ])
                    }) =>
            {
                return (
                    vec![Action::Take {
                        place: start.place,
                        auto: true,
                    }],
                    true,
                );
            }
            Some(Right::Inspect(start)) => {
                if let Some(items) = self.items.as_deref_mut()
                    && let Some(item) = world.loot().and_then(|loot| loot.items.get(&start.place))
                {
                    items.open_received(item.details.clone());
                }
            }
            Some(Right::Close(start)) => {
                if let Some(items) = self.items.as_deref_mut() {
                    items.close_held(start.item);
                }
            }
            _ => {}
        }
        (Vec::new(), false)
    }
}
