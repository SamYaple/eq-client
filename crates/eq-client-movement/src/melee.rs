//! Opt-in positioning for an attack the player already requested.
//! Produces ordinary steering only; it never targets, attacks or changes reach.
use super::follow;
use eq_client_core::{SpawnKind, WorldPosition, abilities, world::ClientWorld};
use glam::{Vec2, Vec3};
use std::time::{Duration, Instant};
use tracing::trace;

mod control;
mod orbit;
pub use control::Steering;
pub use orbit::Input as OrbitInput;

pub(crate) fn side(
    keys: &eq_client_core::movement::keys::Keyboard,
    scripted: eq_client_core::movement::keys::ActSet,
) -> f32 {
    use eq_client_core::movement::keys::Act;
    let held = keys.holding(scripted);
    let left = [Act::StrafeLeft, Act::CameraLeft, Act::TurnLeft]
        .into_iter()
        .any(|act| held.held(act));
    let right = [Act::StrafeRight, Act::CameraRight, Act::TurnRight]
        .into_iter()
        .any(|act| held.held(act));
    // The right one wins, as in a strafe.
    if right { 1.0 } else { -f32::from(left) }
}

pub(crate) fn breaks(
    keys: &eq_client_core::movement::keys::Keyboard,
    scripted: eq_client_core::movement::keys::ActSet,
) -> bool {
    use eq_client_core::movement::keys::Act;
    let held = keys.holding(scripted);
    [
        Act::Forward,
        Act::Back,
        Act::CameraForward,
        Act::CameraBack,
        Act::Autorun,
    ]
    .into_iter()
    .any(|act| held.held(act))
}

/// A distant or unreachable target is not a request to roam the zone.
const MAX_DISTANCE: f32 = 200.;
/// How long the assist stays out of the way after manual input.
pub const MANUAL_PAUSE: Duration = Duration::from_millis(500);

/// Records scheduling before any movement, ownership or admission gate runs.
/// This is local diagnostic time, not a received/server movement timestamp.
#[derive(Default)]
pub struct InputTrace {
    started: Option<Instant>,
    previous: Option<Instant>,
    sequence: u64,
}

impl InputTrace {
    /// Counts one input pass: its number, the seconds since the first and the
    /// seconds since the one before.
    pub fn entered(&mut self, now: Instant) -> (u64, f64, Option<f64>) {
        self.sequence = self.sequence.saturating_add(1);
        let elapsed = now.saturating_duration_since(*self.started.get_or_insert(now));
        let gap = self
            .previous
            .map(|previous| now.saturating_duration_since(previous));
        self.previous = Some(now);
        (
            self.sequence,
            elapsed.as_secs_f64(),
            gap.map(|gap| gap.as_secs_f64()),
        )
    }
}

/// Opt in with `eq_client_render::motion::melee=trace`; ordinary logging is quiet.
pub(crate) fn held(reason: &'static str) {
    trace!(target: "eq_client_render::motion::melee", reason, forward = false, "Melee positioning held");
}

/// What an assist was decided for: the session, the target and their
/// revisions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Scope {
    session: u64,
    /// The target's spawn id.
    pub target_id: u16,
    target_revision: u64,
    spawn_revision: u64,
}

struct TargetSample {
    position: Vec3,
    at: Instant,
    interval: Duration,
    velocity: Vec3,
}

impl TargetSample {
    fn observe(&mut self, position: Vec3, now: Instant) -> Vec3 {
        let elapsed = now.saturating_duration_since(self.at);
        if self.position != position {
            self.velocity = if elapsed.is_zero() {
                Vec3::ZERO
            } else {
                (position - self.position) / elapsed.as_secs_f32()
            };
            self.position = position;
            self.at = now;
            self.interval = elapsed;
        } else if elapsed > self.interval {
            // A late or stopped target provides no fresh speed estimate.
            return Vec3::ZERO;
        }
        self.velocity
    }
}

struct StandOff {
    stop: f32,
    resume: f32,
    receding_speed: f32,
}

/// The melee positioning assist: its target, its approach and its hold
/// at the stand-off.
#[derive(Default)]
pub struct Assist {
    /// What the assist was last decided for.
    pub scope: Option<Scope>,
    approaching: bool,
    paused_until: Option<Instant>,
    driving: bool,
    target_sample: Option<TargetSample>,
    lock: orbit::Lock,
    safe_stop: Option<f32>,
    decision_reason: &'static str,
    proposed: bool,
    orbit_hold: orbit::Held,
}

/// Already granted ordinary movement and the current collision body.
pub struct Body {
    /// Where the body is.
    pub position: WorldPosition,
    /// The body's collision height.
    pub height: f32,
    /// How far the origin is over the feet.
    pub offset: f32,
    /// The sample's length, in seconds.
    pub seconds: f32,
    /// The granted speeds, run then walk.
    pub speeds: (f32, f32),
    /// Whether the body walks.
    pub walking: bool,
}

impl Assist {
    /// Whether the assist drives the body this sample.
    pub fn driving(&self) -> bool {
        self.driving
    }
    /// Puts the assist back to its start.
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    /// Manual input keeps its direction and view, including a brief release gap.
    pub fn yield_input(&mut self, now: Instant) {
        let (lock, scope, approaching) = (self.lock, self.scope, self.approaching);
        *self = Self {
            paused_until: Some(now + MANUAL_PAUSE),
            lock,
            scope,
            approaching,
            ..Self::default()
        };
    }

    /// Whether the pause after manual input is over.
    pub fn ready(&self, now: Instant) -> bool {
        self.paused_until.is_none_or(|until| now >= until)
    }

    /// The caller supplies attack, option, ownership and movement gates.
    /// Target authority and geometry are checked anew for every actual sample.
    pub fn step(
        &mut self,
        world: &ClientWorld,
        collision: &eq_client_core::movement::CollisionWorld,
        regions: &eq_client_assets::regions::ZoneRegions,
        body: &Body,
        now: Instant,
    ) -> Option<follow::Step> {
        if !self.ready(now) {
            held("manual_release_pause");
            return None;
        }
        let (scope, there, radius, in_range) = match target(world, body.position, now) {
            Ok(target) => target,
            Err(reason) => {
                self.clear();
                held(reason);
                return None;
            }
        };
        if !(body.seconds.is_finite() && (0.0..=crate::MAX_CYCLE).contains(&body.seconds)) {
            self.clear();
            held("sample_interval");
            return None;
        }
        let from = Vec3::from_array(eq_client_core::render_position(body.position));
        let to = Vec3::from_array(eq_client_core::render_position(there));
        let flat = Vec2::new(to.x - from.x, to.z - from.z);
        let distance = flat.length();
        let dz = to.y - from.y;
        if !distance.is_finite() || distance > MAX_DISTANCE || dz.abs() >= radius {
            self.clear();
            held(if distance > MAX_DISTANCE {
                "distance_limit"
            } else {
                "height_or_coordinate"
            });
            return None;
        }
        // The existing Titanium ability check is horizontal. Staying inside
        // its sphere is a conservative height approximation, not extra reach.
        let reach = (radius * radius - dz * dz).sqrt();
        let stand_off = self.stand_off(scope, to, reach, body, now);
        let stop = stand_off.stop;
        self.safe_stop = Some(stop);
        let desired = if distance > 1e-5 {
            eq_client_core::world_heading(flat.x.atan2(flat.y))
        } else {
            body.position.heading
        };
        let heading = super::turn_toward(
            body.position.heading,
            desired,
            super::TURN_RATE * body.seconds,
        );
        // Slowing to walk near the target cannot catch a target faster than
        // walking. The ordinary run grant and the remaining distance cap
        // both still apply; the player's walking preference is unchanged.
        let run = !body.walking;
        let selected = if run { body.speeds.0 } else { body.speeds.1 };
        let speed = selected.min(body.speeds.0);
        let beyond = (distance - stop).max(0.);
        // Turn first, so an approach never travels along the old facing.
        let heading_error = super::arc(heading, desired).abs();
        let reason = if !self.approaching {
            "in_range"
        } else if !heading_error.is_finite() || heading_error > 0.01 {
            "turning"
        } else if !selected.is_finite() || !body.speeds.0.is_finite() || speed <= 0. {
            "speed_unavailable"
        } else {
            approach_reason(
                collision,
                regions,
                body,
                from,
                to,
                beyond.min(speed * body.seconds),
            )
        };
        let forward = reason == "forward";
        self.decision_reason = reason;
        trace!(target: "eq_client_render::motion::melee", reason, forward, sample_seconds = body.seconds,
            selected_speed = speed, distance, beyond, heading_error, reach, stop,
            resume = stand_off.resume, receding_speed = stand_off.receding_speed, in_range,
            own = ?body.position, target = ?there, "Melee positioning decision");
        self.driving = forward;
        Some(follow::Step {
            heading,
            forward,
            run,
            beyond: if forward { beyond } else { 0. },
        })
    }

    fn stand_off(
        &mut self,
        scope: Scope,
        to: Vec3,
        reach: f32,
        body: &Body,
        now: Instant,
    ) -> StandOff {
        let from = Vec3::from_array(eq_client_core::render_position(body.position));
        let same = self.scope == Some(scope);
        let direction = (to - from).with_y(0.).normalize_or_zero();
        if !same {
            self.target_sample = None;
        }
        let sample = self.target_sample.get_or_insert(TargetSample {
            position: to,
            at: now,
            interval: Duration::ZERO,
            velocity: Vec3::ZERO,
        });
        let receding_speed = sample.observe(to, now).dot(direction).max(0.);
        // Reserve one planning interval of ordinary run travel plus observed
        // target recession. This is a local planning allowance, not measured
        // server latency or extra reach. Keep the old minimum and cap the
        // reserve at half the envelope so no body overlap is demanded.
        let seconds = body.seconds.clamp(0.1, crate::MAX_CYCLE);
        let reserve = ((body.speeds.0.max(0.) + receding_speed) * seconds)
            .max(1_f32.min(reach * 0.1))
            .min(reach * 0.5);
        let stop = reach - reserve;
        // A stationary caught target reopens only at the outer envelope.
        // A receding one reopens earlier, leaving hysteresis above the stop.
        let resume = (reach - receding_speed * seconds).clamp(stop + reserve * 0.25, reach);
        let distance = (to - from).with_y(0.).length();
        if !same {
            self.scope = Some(scope);
            self.approaching = distance > stop;
        } else if distance > resume {
            self.approaching = true;
        } else if distance <= stop {
            self.approaching = false;
        }
        StandOff {
            stop,
            resume,
            receding_speed,
        }
    }
}

fn target(
    world: &ClientWorld,
    own: WorldPosition,
    now: Instant,
) -> Result<(Scope, WorldPosition, f32, bool), &'static str> {
    let session = world.session_id().ok_or("no_session")?;
    let intent = world.target_intent().ok_or("target_authority")?;
    let id = intent.spawn_id.ok_or("no_target")?;
    let player = world.player().ok_or("no_player")?;
    let spawn = world.spawn(id).ok_or("target_missing")?;
    if id == player.spawn_id {
        return Err("target_self");
    }
    if !matches!(spawn.state.kind, SpawnKind::Npc | SpawnKind::Player) {
        return Err("target_kind");
    }
    if spawn.health == Some(0) {
        return Err("target_zero_health");
    }
    if !world.interacts_with(&spawn.state) {
        return Err("target_not_interactable");
    }
    let there = spawn.carried(world.generation(), now);
    if ![own.x, own.y, own.z, own.heading, there.x, there.y, there.z]
        .into_iter()
        .all(f32::is_finite)
    {
        return Err("target_coordinates");
    }
    let size = if player.size.is_finite() && player.size > 0. {
        player.size
    } else {
        abilities::player_size(player.race)
    };
    if !spawn.state.size.is_finite() || spawn.state.size < 0. {
        return Err("target_size");
    }
    let own_body = abilities::Body {
        race: player.race,
        size,
        x: own.x,
        y: own.y,
    };
    let target_body = abilities::Body {
        race: spawn.state.race,
        size: spawn.state.size,
        x: there.x,
        y: there.y,
    };
    let (radius, in_range) = if crate::generations::dialect(world.generation()).mac_melee_range {
        (16., abilities::eqmac::in_melee_range(own, there))
    } else {
        (
            reach(
                abilities::Body {
                    x: 0.,
                    y: 0.,
                    ..own_body
                },
                abilities::Body {
                    x: 0.,
                    y: 0.,
                    ..target_body
                },
            ),
            abilities::in_melee_range(own_body, target_body),
        )
    };
    trace!(target: "eq_client_render::motion::melee", own_race = own_body.race, own_size = own_body.size,
        target_race = target_body.race, target_size = target_body.size, radius, in_range,
        "Melee estimated body reach (local state, not server swing admission)");
    Ok((
        Scope {
            session,
            target_id: id,
            target_revision: intent.revision,
            spawn_revision: spawn.revision,
        },
        there,
        radius,
        in_range,
    ))
}

/// Reuse the established race/size predicate, including its special races;
/// sixteen bisections give a conservative radius within 0.004 world units.
pub fn reach(own: abilities::Body, mut target: abilities::Body) -> f32 {
    let (mut low, mut high) = (0., MAX_DISTANCE);
    for _ in 0..16 {
        let middle = f32::midpoint(low, high);
        target.x = middle;
        if abilities::in_melee_range(own, target) {
            low = middle;
        } else {
            high = middle;
        }
    }
    low
}

fn approach_reason(
    collision: &eq_client_core::movement::CollisionWorld,
    regions: &eq_client_assets::regions::ZoneRegions,
    body: &Body,
    from: Vec3,
    to: Vec3,
    distance: f32,
) -> &'static str {
    let offset = to - from;
    let length = offset.length();
    if collision
        .ray_distance(from, offset.normalize_or_zero(), length)
        .is_some_and(|hit| hit < length - 0.5)
    {
        return "line_of_sight";
    }
    let feet = from - Vec3::Y * body.offset;
    let flat = Vec3::new(offset.x, 0., offset.z).normalize_or_zero() * distance;
    let achieved = collision.step(feet, flat, body.height);
    let error = Vec2::new(achieved.x - feet.x - flat.x, achieved.z - feet.z - flat.z).length();
    trace!(target: "eq_client_render::motion::melee", requested_horizontal = distance,
        achieved_horizontal = (achieved - feet).with_y(0.).length(), error, "Melee approach clearance");
    if !error.is_finite() || error > 0.02 {
        "path_shortened"
    } else if collision.support(achieved).is_none() {
        "no_support"
    } else if collision.in_liquid(achieved) {
        "liquid"
    } else if let Some(reason) = transition_reason(
        collision,
        regions,
        from,
        achieved + Vec3::Y * body.offset,
        body.height,
        body.offset,
    ) {
        reason
    } else {
        "forward"
    }
}

/// A helper may approach on known ordinary ground, never choose a zone or
/// a carrier for the player. Unknown/unloaded boundaries remain unknown.
pub(crate) fn transition_reason(
    collision: &eq_client_core::movement::CollisionWorld,
    regions: &eq_client_assets::regions::ZoneRegions,
    from: Vec3,
    to: Vec3,
    height: f32,
    offset: f32,
) -> Option<&'static str> {
    if regions.zone_line_at(from.to_array()).is_some()
        || regions
            .zone_line_entry(from.to_array(), to.to_array())
            .is_some()
    {
        return Some("zone_line");
    }
    let mut feet = from - Vec3::Y * offset;
    let delta = (to - from).with_y(0.);
    // Match ordinary walking's half-unit strides and first-floor footprint
    // query. Check intermediate support as well as the final landing.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let count = (delta.length() / 0.5).ceil().clamp(1., 64.) as u8;
    let part = delta / f32::from(count);
    for index in 0..=count {
        if collision
            .ground_spawn(feet, 0.01, super::boats::sweep_depth(feet))
            .is_some()
        {
            return Some("carrier_support");
        }
        if index < count {
            feet = collision.step(feet, part, height);
        }
    }
    None
}

#[cfg(test)]
mod tests;
