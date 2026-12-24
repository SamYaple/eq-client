//! Admission-bound script operations and continuing observations.
use super::{ExpectedWorld, parse::AbortGuard};
use crate::online::OnlineState;
use std::collections::VecDeque;
use std::time::{Duration, Instant};

/// A source exit is the only step permitted to move during this operation.
pub(super) struct Crossing {
    pub(super) source: ExpectedWorld,
    /// The zone that must admit the player; None takes any.
    destination: Option<String>,
    player: String,
    connection: u64,
    pub(super) deadline: Duration,
    pub(super) waiting: bool,
    /// Whether it walks to a line of its own; else the player or another
    /// step sees to that.
    walks: bool,
    departed: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Stage {
    Source,
    Transfer,
    Destination(ExpectedWorld),
}

impl Crossing {
    pub(super) fn start(
        online: &OnlineState,
        destination: Option<&str>,
        deadline: Duration,
        waiting: bool,
    ) -> Result<Self, &'static str> {
        let player = online
            .world()
            .player()
            .ok_or("cross_zone needs an admitted player")?;
        let source = online
            .script_world()
            .ok_or("cross_zone needs an admitted player")?;
        if destination.is_some_and(|zone| source.zone.eq_ignore_ascii_case(zone)) {
            return Err("cross_zone needs a destination different from the source zone");
        }
        Ok(Self {
            source,
            destination: destination.map(str::to_owned),
            player: player.name.clone(),
            connection: online.connection_revision,
            deadline,
            waiting,
            walks: !waiting,
            departed: false,
        })
    }

    pub(super) const fn release_source(&mut self) {
        self.waiting = true;
        self.departed = true;
    }

    /// Whether the player has yet to leave the zone it began in.
    pub(super) const fn at_source(&self) -> bool {
        !self.departed
    }

    /// Whether its walk is over and the server isn't taking the player to another
    /// zone: the line only moved them within this one.
    pub(super) fn came_out_here(&self, online: &OnlineState) -> bool {
        self.walks && self.waiting && !self.transferring(online)
    }

    /// A server's offered handoff or a newly entering destination is expected.
    pub(super) fn transferring(&self, online: &OnlineState) -> bool {
        online.world().pending_transfer().is_some()
            || self.departed
            || online
                .world()
                .session_id()
                .is_some_and(|id| id != self.source.admission_id)
    }

    pub(super) fn stage(&self, online: &OnlineState) -> Result<Stage, &'static str> {
        if online.connection_revision != self.connection || online.world().ended() {
            return Err("cross_zone lost its original connection");
        }
        if online.world().characters().is_some()
            || online.world().session_id().is_none()
            || online.world().is_dead()
            || online
                .world()
                .pending_transfer()
                .is_some_and(|offer| offer.to_bind)
            || online
                .world()
                .player()
                .is_some_and(|player| !player.name.eq_ignore_ascii_case(&self.player))
        {
            return Err("cross_zone lost its original character");
        }
        match online.script_world() {
            None => Ok(Stage::Transfer),
            Some(world) if world == self.source && self.departed => {
                Err("cross_zone returned to the source admission")
            }
            Some(world) if world == self.source => Ok(Stage::Source),
            Some(world)
                if world.admission_id != self.source.admission_id
                    && self
                        .destination
                        .as_ref()
                        .is_none_or(|zone| world.zone.eq_ignore_ascii_case(zone)) =>
            {
                Ok(Stage::Destination(world))
            }
            Some(_) => Err("cross_zone arrived in an unexpected admission or zone"),
        }
    }
}

#[derive(Default)]
pub(super) struct Guards {
    hp: Option<u8>,
    rise: Option<HeightRise>,
    connection: Option<u64>,
    popup: bool,
}

/// Detects abrupt increases in observed EQ Z, including rises spread across
/// several movement reports. Gradual climbs age out of the comparison.
struct HeightRise {
    admission: u64,
    limit: f32,
    /// Increasing heights within the time window. A newer, lower sample
    /// supersedes older values because they expire first and cannot be the min.
    samples: VecDeque<(Instant, f32)>,
}

impl HeightRise {
    const WINDOW: Duration = Duration::from_millis(500);

    fn observe(&mut self, now: Instant, height: f32) -> bool {
        if !height.is_finite() {
            self.samples.clear();
            return false;
        }
        if self.samples.back().is_some_and(|(at, _)| *at > now) {
            self.samples.clear();
        }
        while self
            .samples
            .front()
            .is_some_and(|(at, _)| now.duration_since(*at) > Self::WINDOW)
        {
            self.samples.pop_front();
        }
        if self
            .samples
            .front()
            .is_some_and(|(_, low)| height - low >= self.limit)
        {
            return true;
        }
        while self
            .samples
            .back()
            .is_some_and(|(_, older)| *older >= height)
        {
            self.samples.pop_back();
        }
        self.samples.push_back((now, height));
        false
    }

    fn triggered(&mut self, online: &OnlineState, now: Instant) -> bool {
        let world = online.world();
        let player = world.player().filter(|_| {
            online.enabled
                && world.connected()
                && world.pending_transfer().is_none()
                && world.session_id() == Some(self.admission)
        });
        if let Some(player) = player {
            self.observe(now, player.position.z)
        } else {
            self.samples.clear();
            false
        }
    }
}

impl Guards {
    pub(super) fn arm(
        &mut self,
        guard: AbortGuard,
        online: &OnlineState,
        now: Instant,
    ) -> Result<(), &'static str> {
        let scope = online
            .script_world()
            .ok_or("abort_if needs an admitted player")?;
        online
            .world()
            .player()
            .ok_or("abort_if needs an admitted player")?;
        match guard {
            AbortGuard::HpBelow(value) => {
                online
                    .world()
                    .observed_player_health()
                    .ok_or("abort_if needs the player's reported HP")?;
                self.hp = Some(value);
            }
            AbortGuard::HeightRise(limit) => {
                self.rise = Some(HeightRise {
                    admission: scope.admission_id,
                    limit,
                    samples: VecDeque::new(),
                });
            }
            AbortGuard::Disconnect => self.connection = Some(online.connection_revision),
            AbortGuard::Popup => self.popup = true,
        }
        self.refusal(online, now, false).map_or(Ok(()), Err)
    }

    pub(super) fn arrived(&mut self, scope: &ExpectedWorld, height: f32, now: Instant) {
        if let Some(rise) = &mut self.rise {
            rise.admission = scope.admission_id;
            rise.samples.clear();
            rise.observe(now, height);
        }
    }

    pub(super) fn refusal(
        &mut self,
        online: &OnlineState,
        now: Instant,
        crossing: bool,
    ) -> Option<&'static str> {
        let world = online.world();
        if self.connection.is_some_and(|connection| {
            connection != online.connection_revision
                || world.ended()
                || (!world.connected() && !crossing && world.pending_transfer().is_none())
        }) {
            return Some("abort_if: disconnected");
        }
        if self.popup && world.popup(now).is_some() {
            return Some("abort_if: popup appeared");
        }
        if let Some(limit) = self.hp
            && world.observed_player_health().is_some_and(|hp| hp < limit)
        {
            return Some("abort_if: HP below threshold");
        }
        if self
            .rise
            .as_mut()
            .is_some_and(|rise| rise.triggered(online, now))
        {
            return Some("abort_if: height rose by the configured distance");
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::{Duration, HeightRise, Instant, VecDeque};

    #[test]
    fn height_guard_606_unknown_height_and_clock_rewind_drop_the_window() {
        let mut rise = HeightRise {
            admission: 1,
            limit: 8.0,
            samples: VecDeque::new(),
        };
        let start = Instant::now();
        let later = start + Duration::from_millis(100);
        assert!(!rise.observe(start, 10.0));
        assert!(!rise.observe(later, f32::NAN));
        assert!(!rise.observe(later, 30.0));
        assert!(!rise.observe(start, 50.0));
        assert!(rise.observe(later, 58.0));
    }
}
