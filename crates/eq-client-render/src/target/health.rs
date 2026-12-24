//! Left release on an installed health gauge uses its seat, never a name
//! search or a party key's second-press pet cycle.
use super::OnlineState;
use crate::controls_base::Interaction;
use bevy::{ecs::system::SystemParam, prelude::*};

/// A health gauge and its place among the other members, or the player.
#[derive(Component, Clone, Copy)]
pub(crate) struct Health(pub(crate) Option<u8>);

#[derive(PartialEq, Eq)]
struct Press {
    session: u64,
    name: String,
    selected: Option<u16>,
    incarnation: Option<u64>,
}

impl Health {
    fn current(self, online: &OnlineState) -> Option<Press> {
        let world = online.world();
        let (name, selected) = if let Some(place) = self.0 {
            let name = world.group_place(usize::from(place))?;
            let member = world.group_member(name);
            (name, member.map(|spawn| spawn.state.spawn_id))
        } else {
            let own = world.player()?;
            (own.name.as_str(), Some(own.spawn_id))
        };
        if name.is_empty() || selected.is_some_and(|id| super::unavailable(online, id).is_some()) {
            return None;
        }
        Some(Press {
            session: world.session_id()?,
            name: name.to_owned(),
            selected,
            incarnation: selected
                .and_then(|id| world.spawn(id))
                .map(|spawn| spawn.incarnation),
        })
    }
}

pub(super) struct Selection(pub(super) Option<u16>);

/// Keep the same actor (or the same absent member) through a real click.
/// The shared left button owns release, cancellation and redraw.
#[derive(SystemParam)]
pub(crate) struct Input<'w, 's> {
    left: Option<Res<'w, crate::clicks::LeftButton>>,
    controls: Query<'w, 's, (Entity, &'static Health, Ref<'static, Interaction>)>,
    down: Local<'s, Option<(Entity, Press)>>,
}

impl Input<'_, '_> {
    pub(super) fn take(
        &mut self,
        online: &OnlineState,
        mouse: &ButtonInput<MouseButton>,
        blocked: bool,
    ) -> Option<Selection> {
        let world = online.world();
        if blocked
            || !world.in_world()
            || world.is_dead()
            || world.is_stunned()
            || world.is_unconscious()
            || world.casting().holds_courtesy()
        {
            *self.down = None;
            return None;
        }
        if mouse.just_pressed(MouseButton::Left) {
            *self.down = self.controls.iter().find_map(|(entity, health, state)| {
                if state.is_changed() && *state == Interaction::Pressed {
                    Some((entity, health.current(online)?))
                } else {
                    None
                }
            });
        }
        if !mouse.just_released(MouseButton::Left) {
            return None;
        }
        let (entity, press) = self.down.take()?;
        if !self.left.as_ref()?.clicked(entity) {
            return None;
        }
        let (_, health, _) = self.controls.get(entity).ok()?;
        // An occupied seat whose member is in another zone clears the target.
        (health.current(online)? == press).then_some(Selection(press.selected))
    }
}

/// The Player window otherwise uses the plain skin controls.
pub(crate) struct Player;

impl crate::skinned::SkinWindow for Player {
    fn client_controls(
        &self,
        frame: Entity,
        area: &mut ChildSpawnerCommands,
        pieces: &[(String, eq_client_assets::sidl::Element)],
    ) {
        draw(frame, area, pieces, None);
    }
}

/// A pet or mana gauge can overlap the bottom of a health bar. Only a
/// visible gauge takes those rows away from the health control.
#[derive(Component)]
pub(crate) struct BarLimit {
    top: f32,
    bottom: f32,
    guards: Vec<(crate::skinned::Shows, f32)>,
}

impl BarLimit {
    pub(crate) fn height(&self, shown: impl Fn(crate::skinned::Shows) -> bool) -> Val {
        let end = self
            .guards
            .iter()
            .filter(|(binding, _)| shown(*binding))
            .map(|(_, y)| *y)
            .fold(self.bottom, f32::min);
        Val::Px((end - self.top).max(0.))
    }
}

/// The visible name and the bar are on the same gauge. A separate name
/// label also passes clicks to that gauge. Velious stacks multiple fills
/// over one backing gauge, so only the outer gauge owns the two hit areas.
pub(crate) fn draw(
    frame: Entity,
    parent: &mut ChildSpawnerCommands,
    pieces: &[(String, eq_client_assets::sidl::Element)],
    member: Option<u8>,
) {
    use crate::skinned::Shows;
    use eq_client_assets::sidl::Element;
    let kind = member.map_or(1, |index| 11 + u32::from(index));
    let Some(gauge) = pieces
        .iter()
        .filter_map(|(_, element)| match element {
            Element::Gauge(gauge) if gauge.eq_type == Some(kind) && gauge.bar_left >= 0.0 => {
                Some(gauge)
            }
            _ => None,
        })
        .max_by(|a, b| a.area.height.total_cmp(&b.area.height))
    else {
        return;
    };
    let a = gauge.area;
    let window = if member.is_some() {
        crate::windows::WindowId::Group
    } else {
        crate::windows::WindowId::Player
    };
    let (_, mut bottom) = crate::skinned::gauge_rows(gauge);
    let mut guards = Vec::new();
    for (_, element) in pieces {
        let (next, start, binding) = match element {
            Element::Gauge(other) if other.eq_type != Some(kind) => {
                let (start, end) = crate::skinned::gauge_rows(other);
                if start >= end {
                    continue;
                }
                (
                    other.area,
                    start,
                    other
                        .eq_type
                        .and_then(|id| crate::skinned::gauge_visibility(window, id)),
                )
            }
            Element::Button(button) => (button.area, button.area.y, None),
            _ => continue,
        };
        if next.x < a.x + a.width && next.x + next.width > a.x && next.y >= a.y && start < bottom {
            if let Some(binding) = binding {
                guards.push((binding, start));
            } else {
                bottom = start;
            }
        }
    }
    let split = a.y
        + if gauge.bar_offset > 0.0 {
            gauge.bar_offset
        } else {
            12.0
        };
    // Bevy excludes points exactly on either edge. Overlap the two
    // controls for the same seat by one pixel so the seam takes clicks.
    for (name, top, end) in [
        (true, a.y, split.min(bottom)),
        (false, (split - 1.).max(a.y), bottom),
    ] {
        if end <= top || a.width <= 0.0 {
            continue;
        }
        let limit = BarLimit {
            top,
            bottom: end,
            guards: guards.iter().copied().filter(|(_, y)| *y < end).collect(),
        };
        let mut node = crate::skinned::at(a.x, top, a.width, end - top);
        node.height = limit.height(|_| true);
        let mut control = parent.spawn((
            Health(member),
            crate::windows::DragHandle(frame),
            crate::windows::ClickableHandle,
            crate::script::Named(crate::script::ClickTarget::Health { member, name }),
            Interaction::None,
            bevy::ui::FocusPolicy::Block,
            node,
        ));
        if !limit.guards.is_empty() {
            control.insert(limit);
        }
        if member.is_some() {
            control.insert((Shows::Gauge(kind), Visibility::Hidden));
        }
    }
}
