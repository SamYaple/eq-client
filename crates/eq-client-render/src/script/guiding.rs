//! Walking toward a spawn, object or place: goals, facing, stalls and the chase.
use super::*;

/// Logs the doors nearest where a partial route ends, the likeliest reason it
/// ends short.
pub(super) fn log_partial_route(online: &crate::online::OnlineState, end: Vec3) {
    // Renderer (EQ y, EQ z, -EQ x) back to EQ x, y, z.
    let end = Vec3::new(-end.z, end.x, end.y);
    let mut doors: Vec<_> = online
        .world()
        .doors()
        .entries()
        .values()
        .map(|door| {
            let at = Vec3::new(door.position.x, door.position.y, door.position.z);
            (at.distance(end), door)
        })
        .collect();
    doors.sort_by(|a, b| a.0.total_cmp(&b.0));
    for (distance, door) in doors.into_iter().take(5) {
        info!(
            id = door.id,
            model = %door.model,
            open_type = door.open_type,
            incline = door.incline,
            action = ?door.action,
            x = door.position.x,
            y = door.position.y,
            z = door.position.z,
            distance,
            "Script route doors"
        );
    }
}

/// How often a walk's follower trace logs where it heads, at debug level.
pub(super) const TRACE_EVERY: Duration = Duration::from_secs(1);

/// Where a walk last headed: the waypoint it steered toward and that
/// waypoint's index in the last search's waypoints, how many were left, and
/// the route distance still to cover.
#[derive(Clone, Copy, Debug)]
pub(super) struct Following {
    pub(super) toward: Vec3,
    pub(super) index: usize,
    pub(super) ahead: usize,
    pub(super) left: f32,
    /// When the follower trace last logged.
    pub(super) traced: Option<Duration>,
}

/// A renderer point as EQ x, y, z, as the server and the client's own
/// reports give positions.
pub(super) fn eq_point(point: Vec3) -> [f32; 3] {
    let at = eq_client_core::world_position(point.to_array(), 0.0);
    [at.x, at.y, at.z]
}

/// The line a walk logs when following stops shortening its route: where it
/// stands, where it last headed, and what the movement samples of the last
/// second asked and moved, so one line tells a blocked walker (asked, not
/// moved) from one going round in place (moved, not net) or one not asked to
/// move at all.
pub(super) fn log_stall(
    again: bool,
    (feet, height): (Vec3, f32),
    following: Option<Following>,
    controls: &crate::motion::Controls,
    world: &eq_client_core::movement::CollisionWorld,
    now: std::time::Instant,
) {
    let refused = controls.sample.refused.as_deref();
    let motion = controls.sample.recent.last_second(now);
    let stance = Stance::at(world, controls, (feet, height), now);
    let feet = eq_point(feet);
    let toward = following.map(|following| eq_point(following.toward));
    let index = following.map(|following| following.index);
    let ahead = following.map(|following| following.ahead);
    let left = following.map(|following| following.left);
    let (samples, asked, moved, net) = (motion.samples, motion.asked, motion.moved, motion.net);
    if again {
        info!(
            ?refused,
            ?feet,
            ?toward,
            ?index,
            ?ahead,
            ?left,
            samples,
            asked,
            moved,
            net,
            ?stance,
            "Script walk stalled; searching again from here"
        );
    } else {
        info!(
            ?refused,
            ?feet,
            ?toward,
            ?index,
            ?ahead,
            ?left,
            samples,
            asked,
            moved,
            net,
            ?stance,
            "Script walk stalled after searching again"
        );
    }
}

/// How the player stands as the movement controller sees it, for the stall
/// lines: whether it falls and how far it has, the floor under it, the
/// zone's liquids there, and how long since a sample went out and since the
/// session answered one.
#[derive(Debug)]
#[allow(
    dead_code,
    reason = "the fields are read through Debug, in the stall lines"
)]
pub(super) struct Stance {
    /// Upward velocity while the session simulates falls; None when it
    /// doesn't.
    pub(super) velocity: Option<f32>,
    /// How far the feet have come down from the highest they were since
    /// they left the ground; None while they stand on it.
    pub(super) fallen: Option<f32>,
    /// The floor the next step stands the feet on, in EQ z; None means it
    /// falls.
    pub(super) support: Option<f32>,
    /// Where the feet come to rest below them, in EQ x, y, z.
    pub(super) rest: Option<[f32; 3]>,
    /// Whether they are in deep water or lava, and whether coming to rest
    /// stays clear of both.
    pub(super) submerged: bool,
    pub(super) dry: bool,
    /// Whether a sample is out awaiting its answer, and why the latest
    /// frame sent none.
    pub(super) waiting: bool,
    pub(super) held: Option<crate::motion::Held>,
    /// Seconds since the latest sample went out, since the session last
    /// answered one, and since the last sample the controls count as
    /// accepted (an answer, or a prediction paused).
    pub(super) since_sent: Option<f32>,
    pub(super) since_answer: Option<f32>,
    pub(super) since_accepted: f32,
}

impl Stance {
    pub(super) fn at(
        world: &eq_client_core::movement::CollisionWorld,
        controls: &crate::motion::Controls,
        (feet, height): (Vec3, f32),
        now: std::time::Instant,
    ) -> Self {
        let since = |at: std::time::Instant| now.saturating_duration_since(at).as_secs_f32();
        let view = world.guard_view(feet, height);
        let airborne = controls.vertical.airborne.as_ref();
        Self {
            velocity: airborne.map(eq_client_core::movement::AirborneController::velocity),
            fallen: airborne
                .and_then(eq_client_core::movement::AirborneController::peak)
                .map(|peak| peak - feet.y),
            support: world
                .support(feet)
                .map(|floor| eq_point(Vec3::new(feet.x, floor, feet.z))[2]),
            rest: view.rest.map(eq_point),
            submerged: view.submerged,
            dry: view.dry,
            waiting: controls.waiting(),
            held: controls.sample.held,
            since_sent: controls.sample.last_sent.map(since),
            since_answer: controls.sample.last_answer.map(since),
            since_accepted: since(controls.sample.last_accepted),
        }
    }
}

/// How long a following walk may see no movement sample sent before it
/// says why.
pub(super) const QUIET: std::time::Duration = std::time::Duration::from_secs(1);

/// Since when a following walk has seen no sample sent, and whether it has
/// said so for this pause.
#[derive(Clone, Copy)]
pub(super) struct Quiet {
    pub(super) since: std::time::Instant,
    pub(super) said: bool,
}

/// Says once per pause, when a walk following its route has had no movement
/// sample sent for over [`QUIET`], why the latest frame held one back.
pub(super) fn log_quiet(
    quiet: &mut Option<Quiet>,
    controls: &crate::motion::Controls,
    now: std::time::Instant,
) {
    let mark = quiet.get_or_insert(Quiet {
        since: now,
        said: false,
    });
    if let Some(sent) = controls.sample.last_sent.filter(|sent| *sent > mark.since) {
        *mark = Quiet {
            since: sent,
            said: false,
        };
    }
    let quiet_for = now.saturating_duration_since(mark.since);
    if !mark.said && quiet_for > QUIET {
        mark.said = true;
        info!(
            reason = ?controls.sample.held,
            seconds = quiet_for.as_secs_f32(),
            waiting = controls.waiting(),
            speed = ?controls.granted.speed,
            "Script walk samples paused"
        );
    }
}

/// The player's feet at its accepted position and the goal's position, in
/// render coordinates: the world object `object` names, or else the
/// target's soles, as [`spawn_goal`] finds them on `floors`.
pub(super) fn walk_ends(
    online: &crate::online::OnlineState,
    client: eq_client_assets::ui::InstalledClient,
    body: crate::PlayerBody,
    object: Option<u32>,
    place: Option<&walking::PlaceGoal>,
    floors: Option<&eq_client_core::movement::CollisionWorld>,
    target: Option<u16>,
) -> Option<(Vec3, Vec3)> {
    let world = online.world();
    let player = world.player()?;
    let goal = if let Some(place) = place {
        place.current(online)?
    } else if let Some(drop_id) = object {
        Vec3::from_array(eq_client_core::render_position(
            world.objects().entries().get(&drop_id)?.position,
        ))
    } else {
        let target = &target
            .or(world.target().selected)
            .and_then(|id| world.spawn(id))?
            .state;
        spawn_goal(
            floors,
            Vec3::from_array(eq_client_core::render_position(target.position)),
            crate::entities::Drawn::of(client, world, (target.race, target.gender, target.size)),
        )
    };
    let origin = Vec3::from_array(eq_client_core::render_position(player.position));
    Some((origin - Vec3::Y * body.feet_offset, goal))
}

/// Where a walk to a spawn reported at `reported` (its body's middle, in
/// render coordinates) aims: its soles, where the client draws a standing
/// one, by [`eq_client_core::drawn_feet_offset`] and then onto the floor of
/// `floors` by [`eq_client_core::grounded_soles`]. Inferred, as those are:
/// item 6.231.
pub(super) fn spawn_goal(
    floors: Option<&eq_client_core::movement::CollisionWorld>,
    reported: Vec3,
    drawn: crate::entities::Drawn,
) -> Vec3 {
    let soles = reported - Vec3::Y * drawn.feet();
    floors.map_or(soles, |floors| {
        Vec3::new(
            soles.x,
            eq_client_core::grounded_soles(floors, soles, drawn.size),
            soles.z,
        )
    })
}

/// The zone's nearest world container of a tradeskill kind to the player.
pub(super) fn nearest_station(online: &crate::online::OnlineState, kind: u8) -> Option<u32> {
    let world = online.world();
    if !crate::outbox::offered(world, eq_client_core::Capability::WorldContainers) {
        return None;
    }
    let player = world.player()?;
    eq_client_core::ground::nearest_container(world.objects(), kind, player.position)
        .map(|object| object.drop_id)
}

/// Whether a `walk object` step is done at a flat `distance` from its object:
/// within `range` it is; short of it, the end of a partial route or running
/// out of time stops the script, since a later step such as `press f` would
/// act on nothing.
pub(super) fn object_walk_end(
    distance: f32,
    range: f32,
    arrived: bool,
    out_of_time: bool,
) -> Result<bool, String> {
    if distance <= range {
        Ok(true)
    } else if arrived {
        Err(format!(
            "walk object ended {distance:.1} from its object; no walkable path reaches it"
        ))
    } else if out_of_time {
        Err("walk object ran out of time".to_owned())
    } else {
        Ok(false)
    }
}

/// Points the camera from the player toward the target and returns the flat
/// distance between them, or None without a player and a known target.
pub(super) fn face(
    online: &crate::online::OnlineState,
    players: &Query<&Transform, With<crate::Player>>,
    cameras: &mut Query<&mut crate::OrbitCamera>,
) -> Option<f32> {
    let spawn = online
        .world()
        .target()
        .selected
        .and_then(|id| online.world().spawn(id).map(|spawn| &spawn.state))?;
    face_toward(spawn.position, players, cameras)
}

/// Continuous guidance requests a normal turn, leaving the camera to its owner.
pub(super) fn guide_target(
    script: &mut Script,
    online: &crate::online::OnlineState,
    players: &Query<&Transform, With<crate::Player>>,
) -> Option<f32> {
    let spawn = online
        .world()
        .target()
        .selected
        .and_then(|id| online.world().spawn(id))?;
    guide_toward(script, spawn.state.position, players)
}

pub(super) fn guide_object(
    script: &mut Script,
    online: &crate::online::OnlineState,
    players: &Query<&Transform, With<crate::Player>>,
) -> Option<f32> {
    let object = online
        .world()
        .objects()
        .entries()
        .get(&script.approached?)?;
    guide_toward(script, object.position, players)
}

pub(super) fn guide_toward(
    script: &mut Script,
    position: eq_client_core::WorldPosition,
    players: &Query<&Transform, With<crate::Player>>,
) -> Option<f32> {
    let transform = players.single().ok()?;
    let to = Vec3::from_array(eq_client_core::render_position(position)) - transform.translation;
    let flat = Vec2::new(to.x, to.z);
    script.guidance =
        (flat.length() > f32::EPSILON).then(|| eq_client_core::world_heading(flat.x.atan2(flat.y)));
    Some(flat.length())
}

/// Points the camera from the player toward a position and returns the flat
/// distance between them, or None without a player.
pub(super) fn face_toward(
    position: eq_client_core::WorldPosition,
    players: &Query<&Transform, With<crate::Player>>,
    cameras: &mut Query<&mut crate::OrbitCamera>,
) -> Option<f32> {
    let transform = players.single().ok()?;
    let to = Vec3::from_array(eq_client_core::render_position(position)) - transform.translation;
    let flat = Vec2::new(to.x, to.z);
    if flat.length() > f32::EPSILON {
        for mut camera in cameras.iter_mut() {
            camera.yaw = crate::behind(flat.x.atan2(flat.y));
        }
    }
    Some(flat.length())
}

/// Whether what a wait step waits for has arrived: the character list, or
/// the player in a zone, the one named if any, with the loading screen
/// lifted so the next step acts on the zone and not on the cover.
pub(super) fn arrived(step: &Step, online: &crate::online::OnlineState, covered: bool) -> bool {
    let world = online.world();
    let in_zone = world.connected() && world.player().is_some() && !covered;
    match step {
        // The character list once the player is out of the world: a camp
        // waits for its logout, not the list left from before.
        Step::WaitSelect => online.selection.is_some() && world.player().is_none(),
        Step::WaitZone(zone) => in_zone && world.zone() == *zone,
        _ => in_zone,
    }
}

/// Whether the spawn a `wait_dead` step waits on has fallen: an NPC's
/// corpse now, which the servers leave under the dying NPC's own spawn ID,
/// or gone from the zone. With nothing targeted as the step started, or
/// once its time is up, the script stops for the reason given.
pub(super) fn fallen(
    world: &eq_client_core::world::ClientWorld,
    awaited: Option<u16>,
    elapsed: Duration,
    limit: Duration,
) -> Result<bool, &'static str> {
    let Some(awaited) = awaited else {
        return Err("wait_dead needs a target");
    };
    if world
        .spawn(awaited)
        .is_none_or(|spawn| spawn.state.kind == eq_client_core::SpawnKind::NpcCorpse)
    {
        Ok(true)
    } else if elapsed > limit {
        Err("the target did not die in time")
    } else {
        Ok(false)
    }
}

/// What a `chase` step does on one frame.
#[derive(Debug, PartialEq)]
pub(super) enum Chase {
    /// The target died or left the zone: the chase is over.
    Caught,
    /// The time ran out with the target still alive: the chase is over.
    OutOfTime,
    /// Keep after the target, facing where it is drawn now.
    Aim(eq_client_core::WorldPosition),
}

/// One frame of a `chase` step. A chase ends only on the target's death,
/// its leaving the zone, or the time limit; otherwise it aims where the
/// target is drawn: its last report carried on as the generation's program
/// carries it, from when that report was first seen.
pub(super) fn chase(
    world: &eq_client_core::world::ClientWorld,
    awaited: Option<u16>,
    seen: &mut Option<(eq_client_core::WorldPosition, Duration)>,
    elapsed: Duration,
    limit: Duration,
) -> Result<Chase, &'static str> {
    let Some(id) = awaited else {
        return Err("chase needs a target");
    };
    let spawn = match world.spawn(id) {
        Some(spawn) if spawn.state.kind != eq_client_core::SpawnKind::NpcCorpse => &spawn.state,
        _ => return Ok(Chase::Caught),
    };
    if elapsed >= limit {
        return Ok(Chase::OutOfTime);
    }
    let since = match *seen {
        Some((position, at)) if position == spawn.position => at,
        _ => {
            *seen = Some((spawn.position, elapsed));
            elapsed
        }
    };
    Ok(Chase::Aim(eq_client_core::entities::carried(
        world.generation(),
        spawn,
        elapsed.saturating_sub(since),
    )))
}

/// Whether a chase moves forward: only while its target is beyond the distance.
/// Within it the player stands, auto-attack doing the rest.
pub(super) fn runs(distance: Option<f32>, range: f32) -> bool {
    distance.is_some_and(|distance| distance > range)
}
