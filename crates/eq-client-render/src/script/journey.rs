//! A walk through zones to one with a name. Each zone is crossed to the next by
//! an ordinary walk to a zone line, and the way on is found again from where
//! the player comes out, since only there does the server say where its lines
//! lead.
use super::{PlaceDestination, Script, Step, walking::Scope};
use crate::online::OnlineState;
use crate::zone_ways::{self, ZoneWays};
use eq_client_core::zones;
use std::collections::BTreeSet;
use std::time::Duration;

/// How near a zone line a crossing's walk aims; it goes on into the line.
pub(super) const REACH: f32 = 5.0;
/// How long the server's list of a zone's lines is waited for.
const LISTED: Duration = Duration::from_secs(20);

/// A journey under way.
pub(super) struct Journey {
    to: u16,
    pub(super) deadline: Duration,
    /// The crossings that could not be walked, from one zone to the next.
    shut: BTreeSet<(u16, u16)>,
    /// The crossings that came out in another zone than their line was said to
    /// lead to, once each.
    astray: BTreeSet<(u16, u16)>,
    /// The crossing being walked.
    crossing: Option<(u16, u16)>,
    /// Since when this zone's lines have been waited for.
    waiting: Option<(Scope, Duration)>,
}

/// The part of a journey to do now.
pub(super) enum Leg {
    /// Stand still: what the way depends on isn't here yet.
    Wait,
    /// Cross to the next zone, and look again from there.
    Cross(Step),
    /// The player is in the zone it was to: the walk to the place there, if
    /// one was given, and the journey is over.
    Last(Option<Step>),
}

impl Script {
    /// Begins a `travel_to` step, or takes it on from where the player is.
    pub(super) fn travel(
        &mut self,
        step: &Step,
        online: &OnlineState,
        ways: Option<&mut ZoneWays>,
        now: Duration,
    ) -> Result<Leg, String> {
        let Step::Travel {
            zone,
            place,
            timeout,
        } = step
        else {
            return Err("only travel_to makes a journey".into());
        };
        let ways = ways.ok_or("travel_to has nothing to find a way with")?;
        let journey = match &mut self.journey {
            Some(journey) => journey,
            None => self.journey.insert(Journey::new(zone, now + *timeout)?),
        };
        let left = journey.deadline.saturating_sub(now);
        Ok(match journey.next(online, ways, now)? {
            Next::Wait => Leg::Wait,
            Next::Cross(next) => Leg::Cross(Step::CrossZone {
                zone: zones::short_name(u32::from(next))
                    .unwrap_or_default()
                    .to_owned(),
                exit: Some((PlaceDestination::ExitZone(next), REACH)),
                timeout: left,
            }),
            Next::There => {
                self.journey = None;
                Leg::Last(place.map(|(at, range)| Step::WalkPlace {
                    destination: PlaceDestination::Coordinates(at),
                    range,
                    duration: left,
                }))
            }
        })
    }
}

/// What a journey does next.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Next {
    /// Stand still: what the way depends on isn't here yet.
    Wait,
    /// Walk to a line that leads to this zone.
    Cross(u16),
    /// The player is in the zone the journey was to.
    There,
}

impl Journey {
    /// A journey to `zone`, over at `deadline`.
    pub(super) fn new(zone: &str, deadline: Duration) -> Result<Self, String> {
        Ok(Self {
            to: zones::number(zone).ok_or_else(|| format!("no zone is named {zone}"))?,
            deadline,
            shut: BTreeSet::new(),
            astray: BTreeSet::new(),
            crossing: None,
            waiting: None,
        })
    }

    /// Takes the way on from the zone the player is in.
    pub(super) fn next(
        &mut self,
        online: &OnlineState,
        ways: &mut ZoneWays,
        now: Duration,
    ) -> Result<Next, String> {
        let crossed = self.crossing.take();
        if now >= self.deadline {
            return Err("travel_to ran out of time".into());
        }
        let world = online.world();
        let scope = Scope::capture(online)?;
        let here = world
            .zone_number()
            .ok_or("travel_to needs a zone to start in")?;
        if here == self.to {
            return Ok(Next::There);
        }
        // Once can be a summons or a death; a second time, it leads elsewhere.
        if let Some(crossing) = crossed.filter(|(_, to)| *to != here)
            && !self.astray.insert(crossing)
        {
            self.shut.insert(crossing);
        }
        let maps = ways.maps_read();
        if online.scene_loading() {
            return Ok(Next::Wait);
        }
        let since = match &self.waiting {
            Some((waited, since)) if *waited == scope => *since,
            _ => self.waiting.insert((scope, now)).1,
        };
        let listed = zone_ways::leads(online);
        if listed.is_none() && now.saturating_sub(since) < LISTED || !maps {
            return Ok(Next::Wait);
        }
        if let Some(listed) = listed {
            ways.atlas.tell(here, listed);
        }
        let way = ways.atlas.way(here, self.to, &self.shut);
        let Some(way) = way else {
            let name = |zone: u16| zones::short_name(u32::from(zone)).unwrap_or("?");
            let tried = if self.shut.is_empty() {
                ""
            } else {
                " that can be walked"
            };
            return Err(format!(
                "no way is known{tried} from {} to {}",
                name(here),
                name(self.to)
            ));
        };
        bevy::log::info!(?way, shut = ?self.shut, "Script journey takes the way");
        let next = *way.first().expect("another zone");
        self.crossing = Some((here, next));
        Ok(Next::Cross(next))
    }

    /// The crossing being walked could not be: it is left out from now on.
    /// False if none was.
    pub(super) fn shut(&mut self) -> bool {
        self.crossing
            .take()
            .is_some_and(|crossing| self.shut.insert(crossing))
    }
}
