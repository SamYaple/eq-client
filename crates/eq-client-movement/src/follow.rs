//! Following a group member on foot, as the Titanium client does (program
//! read R6: `/follow` 0x472313, each frame 0x47c4fc, the end 0x479482).
//!
//! `/follow` follows another player in the group or, as this client's
//! non-native extension on every server, a living NPC. It uses the same
//! movement controller for both. The original requires a grouped player.
//! Following begins while the player can move and is standing. Each frame
//! the player turns toward them, by the program's steps at 60 frames a
//! second, and goes forward
//! until within both bodies' stand heights and 15 units, walking until 30;
//! following ends when the one followed dies, goes further than 200 units or
//! leaves, or when a movement key is pressed.
//!
//! Inferred (recording checklist 6.412): the program's clear-path test
//! before it turns (0x476167) is not read, so this one always turns; the
//! distance is measured in three dimensions; the start's posture test other
//! than standing (0x33ac) is not made; every key that moves the player ends
//! it, autorun among them, as the five the program tests are not told
//! apart; a client whose wire carries no absolute heading turns no faster
//! than its turn keys; the program's frame is taken as 60 a second; and a
//! stun holds the player, following again once it lifts, while a mouse turn
//! is not taken until following ends.
use eq_client_core::chat::Notice;
use eq_client_core::{SpawnKind, WorldPosition, world::ClientWorld};
use glam::{Vec2, Vec3};

/// The official client's lines for following, by `eqstr_us.txt` number.
mod lines {
    /// The target is the player.
    pub(crate) const SELF: u32 = 0x33aa;
    /// The target is not in the player's group.
    pub(crate) const NOT_GROUPED: u32 = 0x33a9;
    /// The player cannot move.
    pub(crate) const ROOTED: u32 = 0x33ab;
    /// The player is not standing.
    pub(crate) const NOT_STANDING: u32 = 0x33ad;
    /// Following begins, and how it ends.
    pub(crate) const STARTED: [u32; 3] = [0x33ae, 0x33af, 0x33b0];
    /// The one followed died.
    pub(crate) const DIED: u32 = 0x3194;
    /// The one followed is too far away.
    pub(crate) const TOO_FAR: u32 = 0x3195;
    /// Following stopped.
    pub(crate) const STOPPED: u32 = 0x3196;
}

/// How far the one followed may get before following ends.
const LEAVE_DISTANCE: f32 = 200.0;
/// Within this distance the heading snaps to the one followed.
const SNAP_DISTANCE: f32 = 20.0;
/// Beyond both stand heights and this, the player goes forward.
const CLOSE: f32 = 15.0;
/// Beyond both stand heights and this, the player runs.
const RUN: f32 = 30.0;
/// The program steps its turn once a frame, taken as this rate (inferred,
/// recording checklist 6.412).
const FRAMES_PER_SECOND: f32 = 60.0;

/// Who the player follows.
#[derive(Clone, Debug, PartialEq)]
pub struct Following {
    /// The admission it began in; another zone's spawn of the same ID is
    /// someone else.
    session_id: Option<u64>,
    spawn_id: u16,
    /// The NPC extension must not transfer to another actor reusing its ID.
    /// Player targets retain the original follow identity rules.
    incarnation: Option<u64>,
    name: String,
    /// How fast the player went at the last step, in units a second.
    speed: f32,
}

/// What following does in a sample.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Step {
    /// The heading the player turns to.
    pub heading: f32,
    /// Whether the player goes forward.
    pub forward: bool,
    /// Whether the player runs rather than walks.
    pub run: bool,
    /// How far the player is beyond where they stop, so that a sample
    /// stops there as the program's frames do rather than going past.
    pub beyond: f32,
}

/// What the player and the one followed are now.
pub struct Bodies {
    /// The player's position.
    pub own: WorldPosition,
    /// The player's stand height.
    pub own_height: f32,
    /// How fast the player goes running, and walking, in units a second.
    pub speeds: (f32, f32),
}

/// Why following ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum End {
    /// The one followed died.
    Died,
    /// They got too far away.
    TooFar,
    /// They left, or the player moved.
    Stopped,
}

/// Whether a movement key moves the player, which ends following.
pub(crate) fn moves(
    keys: &eq_client_core::movement::keys::Keyboard,
    scripted: eq_client_core::movement::keys::ActSet,
) -> bool {
    use eq_client_core::movement::keys::Act;
    let held = keys.holding(scripted);
    [
        Act::Forward,
        Act::Back,
        Act::StrafeLeft,
        Act::StrafeRight,
        Act::CameraForward,
        Act::CameraBack,
        Act::CameraLeft,
        Act::CameraRight,
        Act::TurnLeft,
        Act::TurnRight,
        Act::Autorun,
    ]
    .into_iter()
    .any(|act| held.held(act) || keys.held(act) || scripted.contains(act))
}

/// Finish once, whether the press or the next movement sample ended pursuit.
pub(crate) fn finish(controls: &mut crate::Controls, said: &mut Vec<Notice>, end: End) {
    if let Some(following) = controls.following.take() {
        said.push(ended(end, following.name()));
        // The program's end leaves the player running.
        controls.choices.walking = false;
    }
}

/// The line that says following ended.
pub(crate) fn ended(end: End, name: &str) -> Notice {
    let (id, fallback) = match end {
        End::Died => (lines::DIED, format!("{name} has died; you stop following.")),
        End::TooFar => (
            lines::TOO_FAR,
            format!("{name} is too far away; you stop following."),
        ),
        End::Stopped => (lines::STOPPED, format!("You stop following {name}.")),
    };
    Notice::LineOr {
        id,
        arguments: vec![name.to_owned()],
        fallback: Some(fallback),
    }
}

/// Target kinds accepted both when starting and while following. NPCs are
/// this client's extension; corpses are never eligible.
fn eligible(kind: SpawnKind) -> bool {
    matches!(kind, SpawnKind::Player | SpawnKind::Npc)
}

/// Starts following the target, or says why not. Unlike the original's
/// grouped-player-only command, NPCs do not need group membership.
///
/// # Errors
///
/// The line to say when following cannot start, or `None` where the
/// program says nothing.
pub fn start(world: &ClientWorld, can_move: bool) -> Result<Following, Option<Notice>> {
    let id = world.target().selected.ok_or(None)?;
    if world.is_player(id) {
        return Err(Some(Notice::TextOr {
            id: lines::SELF,
            fallback: "You cannot follow yourself.".into(),
        }));
    }
    let spawn = world
        .spawn(id)
        .filter(|spawn| eligible(spawn.state.kind))
        .ok_or(None)?;
    let name = spawn.state.name.clone();
    let grouped = world.group().is_some_and(|group| {
        group
            .members
            .iter()
            .any(|member| member.eq_ignore_ascii_case(&name))
    });
    if spawn.state.kind == SpawnKind::Player && !grouped {
        return Err(Some(Notice::TextOr {
            id: lines::NOT_GROUPED,
            fallback: "You can only follow a member of your group.".into(),
        }));
    }
    if !can_move {
        return Err(Some(Notice::TextOr {
            id: lines::ROOTED,
            fallback: "You cannot move.".into(),
        }));
    }
    let standing = world
        .player()
        .and_then(|player| world.posture(player.spawn_id))
        .is_none_or(|posture| posture == eq_client_core::PostureState::Standing);
    if !standing {
        return Err(Some(Notice::TextOr {
            id: lines::NOT_STANDING,
            fallback: "You must be standing to follow.".into(),
        }));
    }
    Ok(Following {
        session_id: world.session_id(),
        spawn_id: id,
        incarnation: (spawn.state.kind == SpawnKind::Npc).then_some(spawn.incarnation),
        name,
        speed: 0.0,
    })
}

/// Says that following began.
pub(crate) fn started(following: &Following, said: &mut Vec<Notice>) {
    let fallback = [
        format!("You begin to follow {}.", following.name),
        String::new(),
        String::new(),
    ];
    for (id, fallback) in lines::STARTED.into_iter().zip(fallback) {
        // Only the first has words of this client's own where the
        // installation lacks the line.
        said.push(Notice::LineOr {
            id,
            arguments: vec![following.name.clone()],
            fallback: (!fallback.is_empty()).then_some(fallback),
        });
    }
}

#[test]
fn following_across_north_wraps_the_step_and_both_arrivals() {
    let over = -0.000_01;
    assert_eq!(turned(4., over, 0., 1).to_bits(), 0_f32.to_bits());
    assert_eq!(turned(1., over, 30., 1).to_bits(), 0_f32.to_bits());
    assert_eq!(
        turned(4_f32.next_down(), 500., 30., 1).to_bits(),
        0_f32.to_bits()
    );
    assert_eq!(turned(3., 500., 30., 1).to_bits(), 511_f32.to_bits());
}

/// The heading the program turns to over a number of frames, from where
/// it faces toward where it wants to: a step of the turn left if under 4,
/// else 4 a frame up to 128 left and 9 beyond, the short way, and at once
/// within `SNAP_DISTANCE`.
pub fn turned(current: f32, desired: f32, distance: f32, frames: u32) -> f32 {
    if distance < SNAP_DISTANCE {
        return super::key_turn::wrapped_heading(desired);
    }
    let mut heading = current;
    for _ in 0..frames {
        let left = super::arc(heading, desired);
        if left.abs() < 4.0 {
            // What is left of the turn, which ends it.
            return super::key_turn::wrapped_heading(desired);
        }
        let step: f32 = if left.abs() <= 128.0 { 4.0 } else { 9.0 };
        heading = super::key_turn::wrapped_heading(heading + step.copysign(left));
    }
    heading
}

impl Following {
    /// Whether it began in this admission.
    pub fn here(&self, world: &ClientWorld) -> bool {
        self.session_id == world.session_id()
    }

    /// The name of the one followed.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// What following does over this many seconds, or why it ends. `turn_limit`
    /// bounds the turn where the wire takes only a paced one.
    ///
    /// # Errors
    ///
    /// Why following ends.
    pub fn step(
        &mut self,
        world: &ClientWorld,
        bodies: &Bodies,
        (seconds, turn_limit, now): (f32, Option<f32>, std::time::Instant),
    ) -> Result<Step, End> {
        let spawn = world.spawn(self.spawn_id).ok_or(End::Stopped)?;
        match spawn.state.kind {
            SpawnKind::PlayerCorpse | SpawnKind::NpcCorpse => return Err(End::Died),
            kind if !eligible(kind) => return Err(End::Stopped),
            _ => (),
        }
        if !self.here(world)
            || self
                .incarnation
                .is_some_and(|incarnation| spawn.incarnation != incarnation)
        {
            return Err(End::Stopped);
        }
        let generation = world.generation();
        let there = spawn.carried(generation, now);
        let own = bodies.own;
        let offset = Vec3::new(there.x - own.x, there.y - own.y, there.z - own.z);
        let distance = offset.length();
        if distance > LEAVE_DISTANCE {
            return Err(End::TooFar);
        }
        let height =
            bodies.own_height + eq_client_core::z_offset(spawn.state.race, spawn.state.size);
        let from = Vec3::from_array(eq_client_core::render_position(own));
        let to = Vec3::from_array(eq_client_core::render_position(there));
        let flat = Vec2::new(to.x - from.x, to.z - from.z);
        let desired = if flat == Vec2::ZERO {
            own.heading
        } else {
            eq_client_core::world_heading(flat.x.atan2(flat.y))
        };
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let frames = (seconds * FRAMES_PER_SECOND).round().max(1.0) as u32;
        let mut heading = turned(own.heading, desired, distance, frames);
        if let Some(limit) = turn_limit {
            heading = super::turn_toward(own.heading, heading, limit);
        }
        let forward = distance >= height + CLOSE;
        // The program also runs while the player already moves no faster
        // than the one followed.
        let theirs = their_speed(spawn, generation);
        let run = distance >= height + RUN || (self.speed > 0.0 && self.speed <= theirs);
        self.speed = match (forward, run) {
            (false, _) => 0.0,
            (true, true) => bodies.speeds.0,
            (true, false) => bodies.speeds.1,
        };
        Ok(Step {
            heading,
            forward,
            run,
            beyond: (distance - height - CLOSE).max(0.0),
        })
    }
}

/// How fast a spawn goes over the ground, in units a second, as the client
/// carries it on from its latest report.
///
/// Measured over a quarter second from the report, by the motion the
/// report carries, so a report just received counts as much as an old one.
pub fn their_speed(
    spawn: &eq_client_core::world::Spawn,
    generation: eq_client_core::GameDialect,
) -> f32 {
    const OVER: std::time::Duration = std::time::Duration::from_millis(250);
    let at = |elapsed| eq_client_core::entities::carried(generation, &spawn.state, elapsed);
    let (a, b) = (at(std::time::Duration::ZERO), at(OVER));
    Vec2::new(b.x - a.x, b.y - a.y).length() / OVER.as_secs_f32()
}

#[cfg(test)]
mod tests;
