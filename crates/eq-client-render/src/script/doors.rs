//! Doors on a walk: waiting on one that swings and planning around the ones that open.
use super::*;
use eq_client_core::movement::LiftEnd;

/// How long a clicked door may take to start opening before the walk treats
/// it as locked: longer than any server's answer to a click.
pub(super) const DOOR_WAIT: Duration = Duration::from_secs(3);
/// How long an opening passage may stand still short of its open pose, and may
/// block the way once it stands there, with the walk's one search around it in
/// that time.
pub(super) const DOOR_SWING: Duration = Duration::from_millis(1800);
/// Clicks one door may take in one walk: the first, and one more if it shut
/// again before the walker got through.
pub(super) const DOOR_CLICKS: u8 = 2;

/// A walk waiting on a closed door across its next leg.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct DoorWait {
    pub(super) id: u8,
    /// When the walk first clicked it.
    pub(super) asked: Option<Duration>,
    /// When the walk last clicked it, and when it was then last seen moving,
    /// with how far open it was drawn.
    pub(super) clicked: Option<Duration>,
    pub(super) opened: Option<(Duration, Option<f32>)>,
    pub(super) clicks: u8,
    /// Whether the walk has searched again around the door as it stands open.
    pub(super) rerouted: bool,
    /// Whether the walk has gone on since, though the door still stands shut.
    pub(super) left: bool,
}

/// What the walk does at a closed door this frame.
#[derive(Debug, PartialEq)]
pub(super) enum DoorAction {
    Click,
    Wait,
    /// The door stands open but its leaf is in the way: search again from
    /// here, around it, as a player steps round a door that swung toward them.
    Reroute,
    /// The door is a wall for this route, for this reason.
    Refuse(&'static str),
}

impl DoorWait {
    pub(super) const fn new(id: u8) -> Self {
        Self {
            id,
            asked: None,
            clicked: None,
            opened: None,
            clicks: 0,
            rerouted: false,
            left: false,
        }
    }

    /// The walk goes on, with the door as `open` says: the wait, unless it is
    /// over. One for a door still shut runs on, so a walk that turns back to
    /// the same locked door finds it locked and doesn't click it for ever.
    pub(super) fn leave(mut self, open: Option<bool>) -> Option<Self> {
        self.left = true;
        (self.asked.is_some() && open == Some(false)).then_some(self)
    }

    /// `open` is the door's state as drawn (None when unknown); a click is sent
    /// only to a door shown shut, since a click toggles it. `hinge` is how far
    /// open it is drawn, 0 to 1 (None when it is not drawn): the walk searches
    /// round an open door only once what it walks against stands fully open,
    /// however slowly the frames move it.
    pub(super) fn act(
        &mut self,
        open: Option<bool>,
        hinge: Option<f32>,
        within_use: bool,
        now: Duration,
    ) -> DoorAction {
        match open {
            None => DoorAction::Refuse("its state is unknown"),
            Some(true) => {
                // However far its own kind goes, it is waited for as it moves.
                let (moved, _) = *self.opened.insert(
                    self.opened
                        .filter(|(_, at)| *at == hinge)
                        .unwrap_or((now, hinge)),
                );
                let since = now.saturating_sub(moved);
                let swung = hinge.is_none_or(|hinge| hinge >= 1.0);
                if swung && !self.rerouted {
                    self.rerouted = true;
                    DoorAction::Reroute
                } else if since < DOOR_SWING {
                    DoorAction::Wait
                } else if self.rerouted {
                    DoorAction::Refuse("it opened but still blocks the way")
                } else {
                    DoorAction::Refuse("it never finished opening")
                }
            }
            Some(false) => match (self.clicked, self.opened) {
                (Some(clicked), None) if now.saturating_sub(clicked) >= DOOR_WAIT => {
                    DoorAction::Refuse("it did not open")
                }
                (Some(_), None) => DoorAction::Wait,
                _ if self.clicks >= DOOR_CLICKS => DoorAction::Refuse("it shut again"),
                _ if !within_use => DoorAction::Refuse("it is out of reach"),
                _ => {
                    self.clicks += 1;
                    self.asked.get_or_insert(now);
                    self.clicked = Some(now);
                    self.opened = None;
                    // Each opening gets its own step round the leaf.
                    self.rerouted = false;
                    DoorAction::Click
                }
            },
        }
    }
}

/// Where a walk clicks a door, in the renderer's frame: the point of its leaf
/// nearest to the player. A wide door's own place is the edge it hangs or
/// slides from, which may be out of reach of someone in front of its middle.
pub(super) fn leaf(
    world: &eq_client_core::movement::CollisionWorld,
    online: &crate::online::OnlineState,
    id: u8,
) -> Option<Vec3> {
    let at = |position| Vec3::from_array(eq_client_core::render_position(position));
    let door = online.world().doors().entries().get(&id)?;
    let player = online.world().player()?;
    Some(
        world
            .door_point(id, at(player.position))
            .unwrap_or(at(door.position)),
    )
}

/// Uses one lift may take for one end: enough to try each lever about it, and
/// the likeliest again.
pub(super) const LIFT_USES: u8 = 4;

/// A walk waiting for a lift to stand at one end of its travel, beside it or
/// riding on it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct LiftWait {
    pub(super) end: LiftEnd,
    /// Since when it has been on its way there, or standing there.
    coming: Option<Duration>,
    used: Option<Duration>,
    uses: u8,
}

/// What the walk does about a lift this frame.
#[derive(Debug, PartialEq)]
pub(super) enum LiftAction {
    /// Use this door, the lift itself or a lever.
    Use(u8),
    Wait,
    /// The lift is no way for this route, for this reason.
    Refuse(&'static str),
}

/// A lift as the walk sees it this frame.
pub(super) struct LiftSeen {
    /// Whether it stands at, or heads for, its open end; None when unknown.
    pub(super) open: Option<bool>,
    /// Whether it goes back to its other end by itself: always so long as it
    /// stands away from its rest, whose return is timed from its last use.
    pub(super) returns: bool,
    /// How long it takes from end to end.
    pub(super) travel: Duration,
    /// What may move it and is within use reach, nearest first.
    pub(super) movers: Vec<u8>,
}

impl LiftSeen {
    fn of(online: &crate::online::OnlineState, id: u8, real: std::time::Instant) -> Option<Self> {
        let (world, doors) = (online.world(), online.world().doors());
        let motion = doors.lifts().motion(id)?;
        let at = world.player()?.position;
        let mut movers: Vec<_> = doors
            .lift_movers(id)
            .filter_map(|door| Some((doors.use_distance(door.id, at, real)?, door.id)))
            .collect();
        movers.sort_by(|a, b| a.0.total_cmp(&b.0));
        Some(Self {
            open: crate::doors::endpoint(doors.entries().get(&id)?, world.generation()),
            returns: doors.lifts().returns_at(id).is_some(),
            travel: Duration::try_from_secs_f32(
                motion.travel.abs() / motion.open_speed.min(motion.close_speed),
            )
            .ok()?,
            movers: movers.into_iter().map(|(_, id)| id).collect(),
        })
    }
}

impl LiftWait {
    pub(super) const fn new(end: LiftEnd) -> Self {
        Self {
            end,
            coming: None,
            used: None,
            uses: 0,
        }
    }

    /// A lift on its way is waited for, as is one that comes by itself: a
    /// use turns round the one, and can start the other's wait again. `EQEmu`
    /// forgets a lift was called 5 s after, and takes the next use for
    /// another call to where it stands. Only one at rest at its other end is
    /// sent for, by whatever is in reach, a different one each time it doesn't
    /// answer.
    pub(super) fn act(&mut self, seen: &LiftSeen, now: Duration) -> LiftAction {
        let since = |at: Duration| now.saturating_sub(at);
        match seen.open {
            None => LiftAction::Refuse("where it stands is unknown"),
            Some(open) if open == self.end.open => {
                if since(*self.coming.get_or_insert(now)) < seen.travel + DOOR_WAIT {
                    LiftAction::Wait
                } else {
                    LiftAction::Refuse("timed out waiting for a way across the lift")
                }
            }
            Some(_) if seen.returns => {
                self.coming = None;
                LiftAction::Wait
            }
            Some(_) => {
                self.coming = None;
                if self.used.is_some_and(|used| since(used) < DOOR_WAIT) {
                    return LiftAction::Wait;
                }
                let next = usize::from(self.uses).checked_rem(seen.movers.len());
                match next.filter(|_| self.uses < LIFT_USES) {
                    Some(next) => {
                        self.uses += 1;
                        self.used = Some(now);
                        LiftAction::Use(seen.movers[next])
                    }
                    None if self.uses > 0 => LiftAction::Refuse("it did not come"),
                    None => LiftAction::Refuse("nothing that moves it is in reach"),
                }
            }
        }
    }
}

/// The lifts that stand away from their rest and go back by themselves, each
/// with that rest.
pub(super) fn leaving_lifts(online: &crate::online::OnlineState) -> Vec<LiftEnd> {
    let doors = online.world().doors();
    doors
        .entries()
        .values()
        .filter(|door| doors.is_rideable_lift(door.id))
        .filter(|door| doors.lifts().returns_at(door.id).is_some())
        .filter_map(|door| {
            let open = crate::doors::endpoint(door, online.world().generation())?;
            Some(LiftEnd {
                id: door.id,
                open: !open,
            })
        })
        .collect()
}

/// The doors that stand shut now.
pub(super) fn shut_doors(online: &crate::online::OnlineState) -> Vec<u8> {
    let generation = online.world().generation();
    let doors = online.world().doors().entries().values();
    doors
        .filter(|door| crate::doors::endpoint(door, generation) == Some(false))
        .map(|door| door.id)
        .collect()
}

/// The player's own body as it moves now, where the installed program's is
/// read.
pub(super) fn body_sphere(
    body: crate::motion::body_model::Selected,
    client: eq_client_assets::ui::InstalledClient,
    online: &crate::online::OnlineState,
) -> Option<eq_client_core::movement::BodySphere> {
    let world = online.world();
    let origin = eq_client_core::render_position(world.player()?.position);
    body.query(client, world, &online.regions, origin.into())
        .map(|query| query.sphere)
}

/// The drawbridges that are up or go up by themselves, each with how far a
/// walker of this `speed` gets before that.
pub(super) fn rising_bridges(
    world: &eq_client_core::movement::CollisionWorld,
    online: &crate::online::OnlineState,
    speed: Option<f32>,
    real: std::time::Instant,
) -> Vec<(u8, f32)> {
    let doors = online.world().doors();
    let left = |id: u8| {
        let open = doors.entries().get(&id)?.active_endpoint();
        if open != Some(true) {
            return Some((id, 0.0));
        }
        let down = doors.returns_at(id)?.saturating_duration_since(real);
        Some((id, down.as_secs_f32() * speed.unwrap_or_default()))
    };
    world.bridge_ids().filter_map(left).collect()
}

/// Waits for a lift to stand at `end`, using what moves it as needed; the
/// reason, once the route has to do without it.
pub(super) fn await_lift(
    script: &mut Script,
    online: &crate::online::OnlineState,
    outbox: &crate::outbox::Outbox,
    end: LiftEnd,
    (now, real): (Duration, std::time::Instant),
) -> Result<(), &'static str> {
    let mut wait = script
        .lift_wait
        .take()
        .filter(|wait| wait.end == end)
        .unwrap_or(LiftWait::new(end));
    let seen = LiftSeen::of(online, end.id, real).ok_or("it is gone")?;
    match wait.act(&seen, now) {
        LiftAction::Use(door) => {
            info!(
                id = end.id,
                open = end.open,
                door,
                "Script walk calling lift"
            );
            crate::doors::open(door, online, outbox);
        }
        LiftAction::Wait => (),
        LiftAction::Refuse(reason) => return Err(reason),
    }
    script.lift_wait = Some(wait);
    Ok(())
}

/// What planned a route, as the route trace line names it.
pub(super) struct Planned {
    pub(super) planner: &'static str,
    pub(super) legs: usize,
    pub(super) clear: usize,
    pub(super) drops: usize,
    pub(super) climbs: usize,
    pub(super) repaired: usize,
    pub(super) fallback: &'static str,
}

impl Planned {
    pub(super) fn of(planned: Option<&eq_client_core::movement::Planned>) -> Self {
        use eq_client_core::movement::{Fallback, Planned as By};
        match planned {
            Some(By::Mesh {
                legs,
                clear,
                drops,
                climbs,
                repaired,
                fallback,
                ..
            }) => Self {
                planner: "mesh",
                legs: *legs,
                clear: *clear,
                drops: *drops,
                climbs: *climbs,
                repaired: repaired.len(),
                fallback: match fallback {
                    None => "none",
                    Some(Fallback::OffMesh) => "off_mesh",
                    Some(Fallback::OtherIsland) => "other_island",
                    Some(Fallback::NoCorridor) => "no_corridor",
                    Some(Fallback::Leg { .. }) => "leg",
                },
            },
            Some(By::Grid) | None => Self {
                planner: "grid",
                legs: 0,
                clear: 0,
                drops: 0,
                climbs: 0,
                repaired: 0,
                fallback: "none",
            },
        }
    }
}

/// The modeled passage doors a walk may open, open or shut now: a route consults
/// them only where one blocks a step, and the walk clicks only a shut one.
pub(super) fn openable_doors(online: &crate::online::OnlineState) -> Vec<u8> {
    online
        .world()
        .doors()
        .entries()
        .keys()
        .copied()
        .filter(|id| route_door(online, *id))
        .collect()
}

pub(super) fn route_door(online: &crate::online::OnlineState, id: u8) -> bool {
    let doors = online.world().doors();
    doors.supports_use(id)
        && doors.entries().get(&id).is_some_and(|door| {
            crate::doors::route_usable(door, doors.solidity(id), online.world().generation())
        })
}
