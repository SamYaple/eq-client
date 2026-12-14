//! Titanium chooses these sample numbers when a switch changes state
//! (0x48fc2e). Installing a definition, clicking a door, or sampling a
//! stationary model does not play a sound.
use super::{Acoustics, Sounds};
use crate::{doors::DoorEntity, online::OnlineState, real_clock::RealClock};
use bevy::prelude::*;
use eq_client_core::{
    WorldEvent, WorldUpdate,
    doors::{Door, DoorUpdate, titanium},
    render_position,
    world::ClientWorld,
};
use std::{collections::BTreeMap, time::Instant};

const fn sample(kind: u8, state: u8) -> Option<u32> {
    let id = match (kind, state) {
        (0 | 5 | 35 | 36, 2) => 135,
        (0 | 5, 3) => 136,
        (35 | 36, 3) => 189,
        (1 | 6, 2) => 176,
        (1 | 6, 3) => 175,
        (2 | 7 | 8 | 140 | 145 | 146 | 150..=152, 2) => 179,
        (2 | 7 | 8 | 140 | 145 | 146 | 150..=152, 3) => 178,
        (10..=12 | 15..=17 | 20..=22 | 25..=27 | 62 | 67 | 72 | 77..=81, 2) => 184,
        (10..=12 | 15..=17 | 20..=22 | 25..=27 | 62 | 67 | 72 | 77..=81, 3) => 183,
        (60 | 61 | 65 | 66 | 70 | 71 | 75 | 76, 2 | 3) => 181,
        (60..=62 | 65..=67 | 70..=72 | 75..=77, 0) => 182,
        (30, 2 | 3) => 173,
        (30, 0) => 174,
        (40, 2 | 3) => 180,
        (59, 2 | 3) => 185,
        (110, 2) => 172,
        (120, 2) => 187,
        (125, 2) => 188,
        (115 | 116 | 130 | 135, 2 | 3) => 119,
        _ => return None,
    };
    Some(id)
}

fn titanium(world: &ClientWorld) -> bool {
    crate::generations::dialect(world.generation()).door_sounds
}

#[derive(Default)]
pub(super) struct Switches(BTreeMap<u8, Switch>);

struct Switch {
    state: u8,
    last_action: Option<u8>,
    angle: f32,
    last: Instant,
    drawn: Option<Vec3>,
}

impl Switch {
    fn new(door: &Door, now: Instant) -> Self {
        let state = door
            .action
            .or_else(|| titanium::spawned_state(door))
            .unwrap_or(0);
        Self {
            state,
            last_action: door.action,
            angle: 0.0,
            last: now,
            drawn: None,
        }
    }

    fn change(&mut self, kind: u8, next: u8) -> Option<u32> {
        if self.state == next {
            return None;
        }
        self.state = next;
        sample(kind, next)
    }

    fn settle(&mut self, kind: u8, offset: Option<f32>, now: Instant) -> Option<u32> {
        let elapsed = now.saturating_duration_since(self.last).as_secs_f32();
        self.last = now;
        if kind == 30 {
            // The drawbridge pitch traverses 128 heading units. Both moving
            // branches use 10 times the elapsed 50 ms steps (0x436f1a).
            match self.state {
                2 => self.angle = (self.angle + 200.0 * elapsed).min(128.0),
                3 => self.angle = (self.angle - 200.0 * elapsed).max(0.0),
                _ => return None,
            }
            if self.state == 2 && self.angle >= 128.0 {
                self.state = 1;
            }
            if self.state == 3 && self.angle <= 0.0 {
                return self.change(kind, 0);
            }
        } else if self.state == 3 && offset.is_some_and(|height| height.abs() <= f32::EPSILON) {
            return self.change(kind, 0);
        }
        None
    }
}

#[derive(Clone, Copy)]
struct Cue {
    number: u32,
    at: Vec3,
}

fn position(door: &Door, lift: Option<f32>, drawn: Option<Vec3>) -> Vec3 {
    if let Some(at) = drawn {
        return at;
    }
    let mut position = door.position;
    position.z += lift.unwrap_or_default();
    Vec3::from_array(render_position(position))
}

impl Sounds {
    pub(crate) fn door_news(&mut self, world: &ClientWorld, update: &WorldUpdate, now: Instant) {
        let WorldUpdate::Game(WorldEvent::Doors(news)) = update else {
            return;
        };
        if !titanium(world) {
            return;
        }
        match news {
            DoorUpdate::RemoveAll => self.switches.0.clear(),
            DoorUpdate::Spawn(doors) => {
                for door in doors {
                    self.switches.0.remove(&door.id);
                    if door.id != u8::MAX && sample(door.open_type, 2).is_some() {
                        self.switches.0.insert(door.id, Switch::new(door, now));
                    }
                }
            }
            DoorUpdate::Move { id, action } => {
                let Some(door) = world.doors().entries().get(id) else {
                    return;
                };
                if *id == u8::MAX || sample(door.open_type, 2).is_none() {
                    return;
                }
                let switch = self.switches.0.entry(*id).or_insert_with(|| {
                    let mut placed = door.clone();
                    placed.action = None;
                    Switch::new(&placed, now)
                });
                if switch.last_action == Some(*action) {
                    return;
                }
                let lift = world.doors().lift_offset(*id, now);
                let at = position(door, lift, switch.drawn);
                let finish = switch.settle(door.open_type, lift, now);
                switch.last_action = Some(*action);
                let start = switch.change(door.open_type, *action);
                for number in [finish, start].into_iter().flatten() {
                    self.switch_cue(Cue { number, at });
                }
            }
        }
    }

    fn switch_cue(&mut self, cue: Cue) {
        if let Some(name) = self.numbers.name(cue.number).map(str::to_owned) {
            // The positional switch call uses 5 and 80 units (0x4395e2).
            self.play_at(
                &name,
                Some(cue.at),
                Acoustics {
                    near: 5.0,
                    far: 80.0,
                    gain: 1.0,
                },
            );
        }
    }
}

/// Observe local return actions and the closed endpoint, including a settle
/// between two server actions. A newly seen or replaced definition is quiet.
#[allow(clippy::needless_pass_by_value)] // Bevy system parameters.
pub(crate) fn tick(
    online: Option<Res<OnlineState>>,
    mut sounds: ResMut<Sounds>,
    real: RealClock,
    rendered: Query<(&DoorEntity, &Transform)>,
) {
    let Some(world) = online
        .as_deref()
        .map(OnlineState::world)
        .filter(|w| titanium(w) && w.connected() && w.pending_transfer().is_none())
    else {
        sounds.switches.0.clear();
        return;
    };
    let now = real.now();
    let table = world.doors();
    for switch in sounds.switches.0.values_mut() {
        switch.drawn = None;
    }
    for (model, transform) in &rendered {
        if let Some(switch) = sounds.switches.0.get_mut(&model.id) {
            switch.drawn = Some(transform.translation);
        }
    }
    let mut cues = Vec::new();
    for door in table
        .entries()
        .values()
        .filter(|d| d.id != u8::MAX && sample(d.open_type, 2).is_some())
    {
        let switch = sounds
            .switches
            .0
            .entry(door.id)
            .or_insert_with(|| Switch::new(door, now));
        let lift = table.lift_offset(door.id, now);
        let at = position(door, lift, switch.drawn);
        let finish = switch.settle(door.open_type, lift, now);
        let changed = if switch.last_action == door.action {
            None
        } else {
            switch.last_action = door.action;
            door.action
                .and_then(|state| switch.change(door.open_type, state))
        };
        for number in [finish, changed].into_iter().flatten() {
            cues.push(Cue { number, at });
        }
    }
    for cue in cues {
        sounds.switch_cue(cue);
    }
}

#[cfg(test)]
mod tests;
