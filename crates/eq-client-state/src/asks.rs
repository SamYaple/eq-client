//! What the player asked for, waiting for the system that does it.
//!
//! A slash command, a button or a key asks in one system, and the feature that
//! answers takes the ask in a later one. The types keep the two apart: the one
//! who asks and the one who answers share the ask's type and nothing else, and
//! what holds the asks knows neither. An ask says itself what becomes of it
//! when a second one comes, when the session or the zone ends, and when a
//! script asked for it in a world that is gone.
use bevy::prelude::Resource;
use eq_client_script::ExpectedWorld;
use std::any::Any;

/// One kind of request. Each kind has one system that takes it.
pub trait Ask: Any + Send + Sync {
    /// What a second one does to a first still waiting.
    const SECOND: Second;
    /// What ends one that waits.
    const UNTIL: Until;
    /// What becomes of a script's one when its world is gone.
    const SCRIPTS: Scripts;
}

/// Makes a type an [`Ask`]: what a second one does ([`Second`]), what ends one
/// that waits ([`Until`]) and what becomes of a script's ([`Scripts`]).
#[macro_export]
macro_rules! ask {
    ($name:ty, $second:ident, $until:ident, $scripts:ident) => {
        impl $crate::asks::Ask for $name {
            const SECOND: $crate::asks::Second = $crate::asks::Second::$second;
            const UNTIL: $crate::asks::Until = $crate::asks::Until::$until;
            const SCRIPTS: $crate::asks::Scripts = $crate::asks::Scripts::$scripts;
        }
    };
}

/// What a second ask of a kind does to a first still waiting.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Second {
    /// It takes the first one's place.
    Replaces,
    /// It waits behind it, and both are done in order.
    Waits,
}

/// What ends an ask that waits. All of them last from zone to zone unless
/// theirs says otherwise.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Until {
    /// The end of the session, so that none acts in the next login or on
    /// another character (6.535).
    SessionEnds,
    /// The next zone entered, or the end of the session.
    ZoneEntered,
    /// Any reset of the world: a zone entered or left, a camp or a loss. The
    /// player's own departure leaves it to be answered.
    WorldResets,
    /// Nothing: it is about this client alone.
    Taken,
}

/// What becomes of an ask a script made when the world it was made for is gone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scripts {
    /// It is done as the player's own would be.
    AnyWorld,
    /// It is withdrawn: it would act on another world than the script meant.
    TheirWorld,
}

/// A moment that ends some of the asks that wait.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Moment {
    /// The world was reset.
    WorldReset,
    /// A zone was entered.
    ZoneEntered,
    /// The session ended.
    SessionEnded,
}

impl Until {
    const fn ends_at(self, moment: Moment) -> bool {
        match moment {
            Moment::WorldReset => matches!(self, Self::WorldResets),
            Moment::ZoneEntered => matches!(self, Self::ZoneEntered),
            Moment::SessionEnded => matches!(self, Self::SessionEnds | Self::ZoneEntered),
        }
    }
}

struct Waiting {
    ask: Box<dyn Any + Send + Sync>,
    until: Until,
    /// The world a script asked in, where that matters.
    world: Option<ExpectedWorld>,
}

/// Every ask that waits, in the order asked.
#[derive(Resource, Default)]
pub struct Asks(Vec<Waiting>);

impl Asks {
    /// Asks for the player.
    pub fn ask<T: Ask>(&mut self, ask: T) {
        self.ask_in(ask, None);
    }

    /// Asks for whoever acts now: the player, or a script in its world.
    pub fn ask_in<T: Ask>(&mut self, ask: T, script: Option<ExpectedWorld>) {
        if T::SECOND == Second::Replaces {
            self.withdraw::<T>();
        }
        self.0.push(Waiting {
            ask: Box::new(ask),
            until: T::UNTIL,
            world: script.filter(|_| T::SCRIPTS == Scripts::TheirWorld),
        });
    }

    /// The first ask of this kind that waits, if one does, now taken.
    pub fn take<T: Ask>(&mut self) -> Option<T> {
        let at = self.0.iter().position(|waiting| waiting.ask.is::<T>())?;
        self.0.remove(at).ask.downcast().ok().map(|ask| *ask)
    }

    /// Every ask of this kind that waits, now taken, in the order asked.
    pub fn take_all<T: Ask>(&mut self) -> Vec<T> {
        std::iter::from_fn(|| self.take()).collect()
    }

    /// The first ask of this kind that waits.
    #[must_use]
    pub fn waiting<T: Ask>(&self) -> Option<&T> {
        self.0.iter().find_map(|waiting| waiting.ask.downcast_ref())
    }

    /// Forgets the asks of this kind.
    pub fn withdraw<T: Ask>(&mut self) {
        self.0.retain(|waiting| !waiting.ask.is::<T>());
    }

    /// Forgets the asks this moment ends. Nothing is said for them: what
    /// ended the session is said already, and a script that waits on one
    /// ends with the session.
    pub fn forget(&mut self, moment: Moment) {
        self.0.retain(|waiting| !waiting.until.ends_at(moment));
    }

    /// Withdraws what scripts asked in a world other than `now`, and says
    /// why, for the last of them.
    pub fn withdraw_stale(&mut self, now: Option<&ExpectedWorld>) -> Option<String> {
        let mut reason = None;
        self.0.retain(|waiting| {
            let refused = waiting
                .world
                .as_ref()
                .and_then(|world| world.refused_by(now));
            let keeps = refused.is_none();
            reason = refused.or(reason.take());
            keeps
        });
        reason
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug, PartialEq)]
    struct Target(u8);
    crate::ask!(Target, Replaces, SessionEnds, TheirWorld);
    #[derive(Debug, PartialEq)]
    struct Emote(u8);
    crate::ask!(Emote, Waits, SessionEnds, AnyWorld);
    struct Ticket;
    crate::ask!(Ticket, Waits, ZoneEntered, AnyWorld);
    struct Social;
    crate::ask!(Social, Replaces, WorldResets, AnyWorld);
    struct Scale;
    crate::ask!(Scale, Replaces, Taken, AnyWorld);

    fn world(admission_id: u64) -> ExpectedWorld {
        ExpectedWorld {
            admission_id,
            zone: "qeynos".into(),
        }
    }

    #[test]
    fn a_second_ask_replaces_or_waits_as_its_kind_says() {
        let mut asks = Asks::default();
        asks.ask(Emote(1));
        asks.ask(Target(1));
        asks.ask(Emote(2));
        asks.ask(Target(2));
        assert_eq!(asks.waiting(), Some(&Target(2)));
        assert_eq!(asks.take(), Some(Target(2)));
        assert_eq!(asks.take::<Target>(), None);
        assert_eq!(asks.take_all::<Emote>(), [Emote(1), Emote(2)]);
        assert!(asks.0.is_empty());
    }

    #[test]
    fn each_moment_ends_the_asks_that_last_until_it() {
        let left = |moment| {
            let mut asks = Asks::default();
            asks.ask(Target(0));
            asks.ask(Ticket);
            asks.ask(Social);
            asks.ask(Scale);
            asks.forget(moment);
            (
                asks.take::<Target>().is_some(),
                asks.take::<Ticket>().is_some(),
                asks.take::<Social>().is_some(),
                asks.take::<Scale>().is_some(),
            )
        };
        assert_eq!(left(Moment::WorldReset), (true, true, false, true));
        assert_eq!(left(Moment::ZoneEntered), (true, false, true, true));
        assert_eq!(left(Moment::SessionEnded), (false, false, true, true));
    }

    #[test]
    fn a_scripts_ask_ends_with_its_world_and_the_players_replaces_it() {
        let mut asks = Asks::default();
        asks.ask_in(Target(1), Some(world(1)));
        asks.ask_in(Emote(1), Some(world(1)));
        assert_eq!(asks.withdraw_stale(Some(&world(1))), None);
        assert!(asks.waiting::<Target>().is_some());
        let reason = asks.withdraw_stale(Some(&world(2)));
        assert_eq!(reason, world(1).refused_by(Some(&world(2))));
        assert_eq!(asks.waiting::<Target>(), None);
        assert_eq!(asks.take(), Some(Emote(1)));

        asks.ask_in(Target(1), Some(world(1)));
        asks.ask(Target(2));
        assert_eq!(asks.withdraw_stale(None), None);
        assert_eq!(asks.take(), Some(Target(2)));
    }
}
