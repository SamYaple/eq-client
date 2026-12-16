//! Deliberate Raid member input staged for the ordinary target owner.
use super::{OnlineState, TargetByName, named, targetable};
use bevy::{ecs::system::SystemParam, prelude::*};
use eq_client_core::world::ClientWorld;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Actor {
    Own { id: u16, incarnation: Option<u64> },
    Spawn { id: u16, incarnation: u64 },
}

#[derive(Debug)]
struct Request {
    session: u64,
    roster: u64,
    name: String,
    rule: TargetByName,
    actor: Option<Actor>,
}

/// One accepted left row press, consumed once by normal target input.
#[derive(Resource, Default)]
pub(crate) struct Pending(Option<Request>);

/// The row producer retains the normal selected-client naming rule.
#[derive(SystemParam)]
pub(crate) struct Input<'w> {
    pending: Option<ResMut<'w, Pending>>,
    settings: Option<Res<'w, crate::ViewerSettings>>,
    safe_lock: Option<Res<'w, crate::safe_lock::SafeLocked>>,
    script: Option<Res<'w, crate::script::Script>>,
    asked: Option<Res<'w, crate::confirm::Asked>>,
}

impl Input<'_> {
    /// The marker and the current executor must agree about synthetic input.
    /// Missing/mismatched metadata never turns a scripted right press into left.
    pub(crate) fn left_press(
        &self,
        entity: Entity,
        scripted: bool,
        mouse: &ButtonInput<MouseButton>,
    ) -> bool {
        if !mouse.just_pressed(MouseButton::Left) {
            return false;
        }
        let left = self
            .script
            .as_ref()
            .is_some_and(|script| script.pressing(MouseButton::Left, entity));
        let right = self
            .script
            .as_ref()
            .is_some_and(|script| script.pressing(MouseButton::Right, entity));
        if scripted { left } else { !left && !right }
    }

    pub(crate) fn queue(&mut self, online: &OnlineState, name: &str) {
        let rule = self
            .settings
            .as_ref()
            .map_or(TargetByName::Nearest, |settings| {
                settings.0.installed_client.target_by_name()
            });
        let locked = self.safe_lock.as_ref().is_some_and(|lock| lock.0);
        if let Some(pending) = self.pending.as_deref_mut() {
            pending.0 = if self
                .asked
                .as_ref()
                .is_some_and(|asked| asked.question().is_some() || asked.has_pending_answer())
            {
                None
            } else {
                Request::current(online, name, rule, locked)
            };
        }
    }
}

fn available(world: &ClientWorld, locked: bool) -> bool {
    !locked
        && world.connected()
        && world.in_world()
        && !world.is_dead()
        && !world.is_stunned()
        && !world.is_unconscious()
        && !world.casting().holds_courtesy()
}

fn member(world: &ClientWorld, name: &str) -> bool {
    !name.trim().is_empty()
        && world.raid().is_some_and(|raid| {
            raid.members
                .iter()
                .filter(|member| member.name == name)
                .count()
                == 1
        })
}

fn actor(online: &OnlineState, name: &str, rule: TargetByName) -> Option<Actor> {
    let ids = targetable(online.world().spawns().keys().copied(), online);
    let id = named(rule, &ids, online, name)?;
    let world = online.world();
    if world.is_player(id) {
        // Admission identifies the player even without an extra spawn record.
        // When present, that record still participates in freshness checks.
        Some(Actor::Own {
            id,
            incarnation: world.spawn(id).map(|spawn| spawn.incarnation),
        })
    } else {
        Some(Actor::Spawn {
            id,
            incarnation: world.spawn(id)?.incarnation,
        })
    }
}

impl Request {
    fn current(online: &OnlineState, name: &str, rule: TargetByName, locked: bool) -> Option<Self> {
        let world = online.world();
        if !available(world, locked) || !member(world, name) {
            return None;
        }
        Some(Self {
            session: world.session_id()?,
            roster: world.raid_revision(),
            name: name.into(),
            rule,
            actor: actor(online, name, rule),
        })
    }

    fn matches(&self, online: &OnlineState, locked: bool, rule: TargetByName) -> bool {
        let world = online.world();
        available(world, locked)
            && self.rule == rule
            && world.session_id() == Some(self.session)
            && world.raid_revision() == self.roster
            && member(world, &self.name)
            && actor(online, &self.name, self.rule) == self.actor
    }
}

impl Pending {
    pub(super) fn take(
        &mut self,
        online: &OnlineState,
        locked: bool,
        rule: TargetByName,
    ) -> Option<String> {
        self.0
            .take()
            .filter(|request| request.matches(online, locked, rule))
            .map(|request| request.name)
    }
}
