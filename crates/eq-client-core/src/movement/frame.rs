//! What a movement frame decides apart from its geometry: whether the
//! frame runs at all, whose the movement keys are, what the player's posture
//! allows, who steers, the heading the mouse holds, what the autorun latch
//! is after this frame's presses, whether the player may swim and jump,
//! whether they or melee positioning move them in a fight, whether the
//! frame tries clear surface motion, and whether the ground frame runs it.
//! Each decision takes plain facts and
//! returns a verdict, so the renderer's input system gathers the facts and
//! applies the result, and the rules are tested here without a renderer.
use crate::{
    PostureState,
    movement::{AirborneController, CollisionWorld, LiquidContact, VerticalPhysics},
    world::ClientWorld,
};
use glam::Vec3;

/// Whether a movement frame runs, decided before any key is read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Entry {
    /// HP control skips the whole movement and report pass, even swimming,
    /// turning and passive reports.
    Unconscious,
    /// There is no world to move in: the client is offline or disconnected,
    /// the player is dead, or an arrival aboard holds them until the session
    /// places them.
    Withdrawn,
    /// A pad's floor step owns the frame, ahead of the ordinary input and
    /// cadence gates.
    Pad,
    /// The frame goes on to its ordinary gates.
    Open,
}

/// What [`entry`] decides from.
#[allow(
    clippy::struct_excessive_bools,
    reason = "each is one independent fact of the frame"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EntryFacts {
    /// The world says the player is unconscious.
    pub unconscious: bool,
    /// The client plays online at all.
    pub online: bool,
    /// The session is connected.
    pub connected: bool,
    /// The player is dead.
    pub dead: bool,
    /// An arrival aboard holds the player until the session places them.
    pub arrival_held: bool,
    /// A pad arrival is in progress.
    pub on_pad: bool,
}

impl EntryFacts {
    /// The world's facts, with whether the client plays online and whether a
    /// pad arrival is in progress.
    #[must_use]
    pub fn of(world: &ClientWorld, online: bool, on_pad: bool) -> Self {
        Self {
            unconscious: world.is_unconscious(),
            online,
            connected: world.connected(),
            dead: world.is_dead(),
            arrival_held: world.arrival_held(),
            on_pad,
        }
    }
}

/// Decides whether a movement frame runs. Unconsciousness comes first: it
/// holds even where the world would otherwise be withdrawn, so the received
/// calibration is kept for the ordinary wake. A withdrawn world comes before
/// a pad, whose step needs the session.
#[must_use]
pub const fn entry(facts: EntryFacts) -> Entry {
    if facts.unconscious {
        Entry::Unconscious
    } else if !facts.online || !facts.connected || facts.dead || facts.arrival_held {
        Entry::Withdrawn
    } else if facts.on_pad {
        Entry::Pad
    } else {
        Entry::Open
    }
}

/// What [`keys`] decides from.
#[allow(
    clippy::struct_excessive_bools,
    reason = "each is one independent fact of the frame"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeysFacts {
    /// The window has the keyboard and no text field owns it.
    pub native: bool,
    /// A script's routed walk holds its own acts while the window has the
    /// keyboard, even where a text field owns the native keys.
    pub script_walk: bool,
    /// No text field owns the keys, whether or not the window has them.
    pub automatic: bool,
    /// The camera is detached from the player.
    pub detached: bool,
    /// The player is stunned.
    pub stunned: bool,
    /// The server has granted a ground speed.
    pub granted: bool,
}

/// Whose the movement keys are this frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Keys {
    /// The movement keys are the player's, or a script's walk's.
    pub focused: bool,
    /// Automatic melee positioning may move the player. It runs in an
    /// unfocused window too, so it asks only that no text field own the keys.
    pub melee: bool,
}

/// Decides whose the movement keys are. A detached camera, a stun or a
/// missing ground speed takes them from everyone.
#[must_use]
pub const fn keys(facts: KeysFacts) -> Keys {
    let free = !facts.detached && !facts.stunned && facts.granted;
    Keys {
        focused: (facts.native || facts.script_walk) && free,
        melee: facts.automatic && free,
    }
}

/// What [`posture`] decides from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PostureFacts {
    /// The player's posture, when the world knows it.
    pub posture: Option<PostureState>,
    /// The posture the last frame saw.
    pub seen: Option<PostureState>,
    /// The world's count of the player's posture changes.
    pub changes: u32,
    /// The count the last frame saw.
    pub seen_changes: u32,
    /// The program holds a lying player still.
    pub holds_lying_still: bool,
    /// The program moves a ducking player ducked.
    pub moves_ducked: bool,
}

impl PostureFacts {
    /// The world's facts, with the posture and the count of changes the last
    /// frame saw.
    #[must_use]
    pub fn of(world: &ClientWorld, seen: Option<PostureState>, seen_changes: u32) -> Self {
        Self {
            posture: world
                .player()
                .and_then(|player| world.posture(player.spawn_id)),
            seen,
            changes: world.player_posture_changes(),
            seen_changes,
            holds_lying_still: world.generation().lying().holds_still,
            moves_ducked: world.generation().ducking().moves_ducked,
        }
    }
}

/// What the player's posture allows a movement frame.
#[allow(
    clippy::struct_excessive_bools,
    reason = "each is one independent answer about the posture"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Posture {
    /// The player stands, or the world doesn't know their posture.
    pub standing: bool,
    /// The same input hold covers lying still and kneeling for a bandage.
    /// The keys neither move nor turn the player, nor jump.
    pub lying: bool,
    /// The player ducks where the program moves a ducking player ducked.
    pub ducked: bool,
    /// The posture changed since the last frame, theirs or the server's, or
    /// a known posture became unknown.
    pub changed: bool,
    /// The posture lets autorun stay latched: standing or unknown, lying
    /// where the program holds a lying player still, or ducking where the
    /// program moves a ducking player.
    pub may_latch: bool,
}

/// Decides what the player's posture allows. A change is counted by the
/// world, so one that came and went between two frames still shows.
#[must_use]
pub const fn posture(facts: PostureFacts) -> Posture {
    let standing = matches!(facts.posture, None | Some(PostureState::Standing));
    let lying = match facts.posture {
        Some(stance) => stance.movement_refusal(facts.holds_lying_still).is_some(),
        None => false,
    };
    let ducked = facts.moves_ducked && matches!(facts.posture, Some(PostureState::Ducking));
    Posture {
        standing,
        lying,
        ducked,
        changed: facts.changes != facts.seen_changes
            || (facts.seen.is_some() && facts.posture.is_none()),
        may_latch: standing
            || (lying && matches!(facts.posture, Some(PostureState::Lying)))
            || ducked,
    }
}

/// What [`steering`] decides from.
#[allow(
    clippy::struct_excessive_bools,
    reason = "each is one independent fact of the frame"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SteeringFacts {
    /// The movement keys are the player's this frame ([`Keys::focused`]).
    pub focused: bool,
    /// The player lies where the program holds them still
    /// ([`Posture::lying`]).
    pub lying: bool,
    /// The view is first person.
    pub first_person: bool,
    /// A running script names a facing.
    pub script_faces: bool,
    /// A running script names a heading it wants to be guided to.
    pub script_guides: bool,
    /// A running script holds a turn key.
    pub script_turns: bool,
    /// The look button is held.
    pub look_held: bool,
    /// The player follows someone, who owns the heading.
    pub following: bool,
    /// The mouse aim was interrupted this frame.
    pub aim_interrupted: bool,
    /// The player sits ([`seat_holds_facing`]).
    pub seated: bool,
}

/// Who steers the player this frame.
#[allow(
    clippy::struct_excessive_bools,
    reason = "each is one independent answer about who steers"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Steering {
    /// The script's facing is taken.
    pub script_facing: bool,
    /// The script's guidance is taken.
    pub script_guidance: bool,
    /// The script's turn keys turn the player.
    pub script_turn: bool,
    /// The mouse may turn the player.
    pub mouse: bool,
}

/// Whether the player's seat holds the body's facing. The program's turn
/// gate stays open for a standing or ducking player only (eqgame.exe
/// 0x4a1e42, 0x4a1e50), and the turn keys write no turn rate behind it
/// (0x4a2019, 0x4a2345): a seated player is turned by no turn key, mouse
/// turn or follow, camping or not. The camera stays free, a turn tried
/// ends no camp, no heading is saved or put back, and a facing written
/// outright (a face command, or the server's own direction) still lands.
/// Read from the Titanium program; taken for every generation.
#[must_use]
pub const fn seat_holds_facing(sitting: bool) -> bool {
    sitting
}

/// Decides who steers. A lying player is turned by no script, and by the
/// mouse in the chase views only. A script's facing or turn keys and a
/// follow each take the heading from the mouse, and a held look takes it
/// from a script's guidance unless the script also names a facing. A
/// seated player is turned by a script's outright facing alone.
#[must_use]
pub const fn steering(facts: SteeringFacts) -> Steering {
    let script_facing = facts.focused && facts.script_faces && !facts.lying;
    let script_turn = facts.script_turns && !facts.lying && !facts.seated;
    // Mouse look turns a lying player in the chase views only.
    let held_in_view = facts.lying && facts.first_person;
    Steering {
        script_facing,
        script_guidance: facts.focused
            && facts.script_guides
            && !facts.lying
            && !facts.seated
            && (script_facing || !facts.look_held),
        script_turn,
        mouse: facts.focused
            && !script_facing
            && !script_turn
            && !facts.following
            && !held_in_view
            && !facts.seated
            && !facts.aim_interrupted,
    }
}

/// The signed shortest turn from one heading to another, in the wire's 512
/// units to the circle: from -256 up to, but not including, 256.
#[must_use]
pub fn arc(from: f32, to: f32) -> f32 {
    (to - from + 256.0).rem_euclid(512.0) - 256.0
}

/// What [`mouse_heading`] decides from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MouseHeadingFacts {
    /// The generation reports a heading as a snapshot, not as a turn rate.
    pub snapshots: bool,
    /// The mouse may turn the player ([`Steering::mouse`]).
    pub allowed: bool,
    /// The heading the mouse aim holds, while a look is held.
    pub aim: Option<f32>,
    /// The heading kept from the last frame.
    pub kept: Option<f32>,
    /// The player's heading in the world.
    pub player: Option<f32>,
}

/// The heading the mouse holds after this frame. Acquiring a look turns the
/// player to the existing camera even with no drag, and each later frame
/// keeps that view as its turn baseline. A view within a heading round
/// trip's `f32` resolution of the prior value keeps that exact value, so an
/// aligned view never invents a tiny new sample. Without an aim the kept
/// heading stays.
#[must_use]
pub fn mouse_heading(facts: MouseHeadingFacts) -> Option<f32> {
    if !facts.snapshots || !facts.allowed {
        return None;
    }
    let Some(aim) = facts.aim else {
        return facts.kept;
    };
    Some(
        facts
            .kept
            .or(facts.player)
            .filter(|prior| arc(*prior, aim).abs() <= 512.0 * f32::EPSILON)
            .unwrap_or(aim),
    )
}

/// The mouse's turn owed to the wire after this frame, in heading units: the
/// turn so far and this frame's `yaw` in radians, held within `limit` either
/// way. With no yaw to take, nothing is owed.
#[must_use]
pub fn mouse_turn(owed: f32, yaw: Option<f32>, limit: f32) -> f32 {
    yaw.map_or(0.0, |yaw| {
        (owed + yaw * (512.0 / std::f32::consts::TAU)).clamp(-limit, limit)
    })
}

/// What [`autorun`] decides from.
#[allow(
    clippy::struct_excessive_bools,
    reason = "each is one independent fact of the frame"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AutorunFacts {
    /// The movement keys are the player's this frame.
    pub focused: bool,
    /// The autorun key was pressed this frame.
    pub toggled: bool,
    /// Forward or back was pressed this frame.
    pub stepped: bool,
    /// The player's posture changed since the last frame, theirs or the
    /// server's, or a known posture became unknown.
    pub posture_changed: bool,
    /// The posture lets autorun stay latched: standing or unknown, lying
    /// where the program holds a lying player still, or ducking where the
    /// program moves a ducking player.
    pub may_latch: bool,
}

/// The autorun latch after this frame's presses. The key toggles it while
/// the movement keys are the player's; forward, back or any change of
/// posture clears it; and it never stays set in a posture that cannot keep
/// it, so autorun pressed while sitting is dropped the same frame.
#[must_use]
pub const fn autorun(latched: bool, facts: AutorunFacts) -> bool {
    let latched = if facts.focused && facts.toggled {
        !latched
    } else if facts.stepped || facts.posture_changed {
        false
    } else {
        latched
    };
    latched && facts.may_latch
}

/// What a frame knows about the water the player may swim.
#[allow(
    clippy::struct_excessive_bools,
    reason = "each is one independent fact of the frame"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WaterFacts {
    /// The installed client's water is read.
    pub read: bool,
    /// The player flies.
    pub flying: bool,
    /// The session offers swimming.
    pub offered: bool,
    /// The movement keys are the player's this frame ([`Keys::focused`]).
    pub focused: bool,
    /// A stun holds the player.
    pub stunned: bool,
}

/// What the frame does about water.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Water {
    /// The player may swim: a flier does not, nor does anyone where the
    /// water is unread or the session offers no swimming.
    pub enabled: bool,
    /// The wade at a shoreline goes on. It starts over when the player
    /// cannot swim, when the keys are not theirs, and under a stun.
    pub keeps_shoreline: bool,
}

/// Decides whether the player may swim this frame and whether a wade at a
/// shoreline goes on.
#[must_use]
pub const fn water(facts: WaterFacts) -> Water {
    let enabled = facts.read && !facts.flying && facts.offered;
    Water {
        enabled,
        keeps_shoreline: enabled && facts.focused && !facts.stunned,
    }
}

/// Whether this frame's moves are the player's own, which meet lava as the
/// program's do, and not a follow's or a script route's, which this client
/// keeps out of it. A body already in lava swims it whatever moves it, so
/// a follow or a route started there carries it out.
#[must_use]
pub const fn own_moves(in_lava: bool, following: bool, script_routing: bool) -> bool {
    in_lava || !following && !script_routing
}

/// What a frame knows when the jump key is read.
#[allow(
    clippy::struct_excessive_bools,
    reason = "each is one independent fact of the frame"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct JumpFacts {
    /// The movement keys are the player's this frame ([`Keys::focused`]).
    pub focused: bool,
    /// The jump key was pressed this frame.
    pub pressed: bool,
    /// The player flies.
    pub flying: bool,
    /// The player swims.
    pub swimming: bool,
    /// The player wades at a shoreline.
    pub shoreline: bool,
    /// The world says the player is stunned.
    pub stunned: bool,
    /// The player lies where the program holds a lying player still
    /// ([`Posture::lying`]).
    pub lying: bool,
    /// The player's posture, if the world reports one.
    pub posture: Option<PostureState>,
    /// The generation's jump waits on the can-move flag, which only standing
    /// and ducking pass.
    pub only_standing_or_ducking: bool,
    /// The player is rooted: their granted speed is zero.
    pub rooted: bool,
    /// The generation's program lets a rooted player jump.
    pub root_jumps: bool,
    /// The frame can rise and fall.
    pub airborne: bool,
    /// A jump's wind-up is under way or just ended.
    pub crouching: bool,
    /// The session offers jumping.
    pub offered: bool,
    /// The last jump was too recent for the installed client.
    pub too_soon: bool,
    /// The player's endurance is too low to jump.
    pub too_tired: bool,
}

/// What the jump key does this frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Jump {
    /// Nothing: no press, or one the frame drops without a word.
    None,
    /// The press is dropped: too soon after the last jump.
    TooSoon,
    /// The press is dropped, and the player is told they are too tired.
    TooTired,
    /// The jump starts.
    Launch,
}

/// Decides what a press of the jump key does. A flier, a swimmer, a wader,
/// a stunned, lying, seated or looting player and a rooted one where the
/// program refuses it do not jump, and nothing stands a seated player for
/// it. A press that could jump is still dropped too soon after the last, and
/// after that when the player is too tired.
#[must_use]
pub const fn jump(facts: JumpFacts) -> Jump {
    let seated = facts.only_standing_or_ducking
        && matches!(
            facts.posture,
            Some(PostureState::Sitting | PostureState::Looting)
        );
    let rooted_still = facts.rooted && !facts.root_jumps;
    let may = facts.focused
        && !facts.flying
        && !facts.swimming
        && !facts.shoreline
        && !facts.stunned
        && !facts.lying
        && !seated
        && !rooted_still
        && facts.pressed
        && facts.airborne
        && !facts.crouching
        && facts.offered;
    if !may {
        Jump::None
    } else if facts.too_soon {
        Jump::TooSoon
    } else if facts.too_tired {
        Jump::TooTired
    } else {
        Jump::Launch
    }
}

/// What a frame knows when it reads the turn keys.
#[allow(
    clippy::struct_excessive_bools,
    reason = "each is one independent fact of the frame"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TurnKeysFacts {
    /// The movement keys are the player's this frame ([`Keys::focused`]).
    pub focused: bool,
    /// The player lies where the program holds a lying player still
    /// ([`Posture::lying`]), or sits ([`seat_holds_facing`]).
    pub lying: bool,
    /// Melee positioning locks the camera.
    pub camera_locked: bool,
    /// The look button is held.
    pub look_held: bool,
}

/// What the turn keys do this frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TurnKeys {
    /// The turn keys are read: the movement keys are the player's, and the
    /// mouse does not hold the look in a view the camera is free in.
    pub read: bool,
    /// A turn may run: the keys are read and the player does not lie where
    /// the program holds a lying player still.
    pub turns: bool,
}

/// Decides whether the turn keys are read and may turn the player. While
/// the look button is held they strafe, unless melee positioning locks the
/// camera.
#[must_use]
pub const fn turn_keys(facts: TurnKeysFacts) -> TurnKeys {
    let read = facts.focused && (facts.camera_locked || !facts.look_held);
    TurnKeys {
        read,
        turns: read && !facts.lying,
    }
}

/// Whether this frame's input takes melee positioning's hold on the player:
/// autorun does whoever holds the keys, and so does `stepping`, a forward or
/// back input by key or by both mouse buttons, while the movement keys are
/// the player's.
#[must_use]
pub const fn breaks_hold(autorun: bool, focused: bool, stepping: bool) -> bool {
    autorun || focused && stepping
}

/// What a frame knows when it decides whether the player moves by hand.
#[allow(
    clippy::struct_excessive_bools,
    reason = "each is one independent fact of the frame"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ManualFacts {
    /// This frame's input took melee positioning's hold ([`breaks_hold`]).
    pub broke_hold: bool,
    /// A running script steers: it holds a movement or turn key, faces the
    /// player, walks a route or holds a look. A script that only runs, as
    /// one that attacks and waits, leaves positioning alone, as a player
    /// who holds nothing does.
    pub script_steers: bool,
    /// The script's keys are only those melee positioning reads as its own.
    pub script_orbit_keys: bool,
    /// Melee positioning holds the player's place.
    pub orbiting: bool,
    /// The movement keys are the player's this frame ([`Keys::focused`]).
    pub focused: bool,
    /// A movement key is held or its tap is still buffered, or the mouse
    /// steers in a view the camera does not lock.
    pub requested: bool,
    /// Jump or duck is held.
    pub stance_key: bool,
    /// Melee positioning does not lock the camera.
    pub free_camera: bool,
    /// The look button is held.
    pub look_held: bool,
    /// The mouse aims off the player's heading.
    pub aiming: bool,
    /// The mouse still owes the wire a turn.
    pub mouse_turning: bool,
    /// The heading the mouse holds is not the player's.
    pub heading_off: bool,
    /// A released turn key still turns the player.
    pub released_turn: bool,
    /// The walk key was pressed this frame.
    pub walk_pressed: bool,
    /// A script faces the player.
    pub script_faces: bool,
}

/// Whether the player moves by hand this frame, which takes the input from
/// melee positioning. Input that broke its hold is by hand, and so are a
/// script's keys unless positioning holds the player and the keys are only
/// its own. With the keys theirs, the player is also by hand on a held or
/// buffered movement key or a turn still running out (neither while
/// positioning holds, where the side keys are its own), on jump or duck, on
/// the mouse steering a free camera, on a press of walk and under a script's
/// facing.
#[must_use]
pub const fn manual(facts: ManualFacts) -> bool {
    let mouse = facts.free_camera
        && (facts.look_held || facts.aiming || facts.mouse_turning || facts.heading_off);
    let free_keys = !facts.orbiting && (facts.requested || facts.released_turn);
    facts.broke_hold
        || facts.script_steers && !(facts.orbiting && facts.script_orbit_keys)
        || facts.focused
            && (free_keys || facts.stance_key || mouse || facts.walk_pressed || facts.script_faces)
}

/// What a frame knows of the player's state when melee positioning asks to
/// move them.
#[allow(
    clippy::struct_excessive_bools,
    reason = "each is one independent fact of the frame"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MeleeStateFacts {
    /// The player stands ([`Posture::standing`]).
    pub standing: bool,
    /// The world says the player is stunned.
    pub stunned: bool,
    /// The player flies.
    pub flying: bool,
    /// The player swims.
    pub swimming: bool,
    /// The player camps.
    pub camping: bool,
    /// A cast holds the player's actions.
    pub casting: bool,
    /// A question waits for the player's answer, or their answer for the
    /// server.
    pub asked: bool,
    /// A jump is under way.
    pub jumping: bool,
    /// A jump's wind-up is under way or just ended.
    pub crouching: bool,
    /// The player rides a lift.
    pub riding: bool,
    /// The player is aboard a boat, by the wire or by sight.
    pub boating: bool,
    /// The player rises or falls, or has not yet landed from a peak.
    pub airborne: bool,
}

/// Whether the player's state holds melee positioning still. It moves only
/// a standing player on the ground who is free to act: not one stunned,
/// flying, swimming, camping, casting, answering a question, jumping,
/// riding or in the air.
#[must_use]
pub const fn melee_state_holds(facts: MeleeStateFacts) -> bool {
    !facts.standing
        || facts.stunned
        || facts.flying
        || facts.swimming
        || facts.camping
        || facts.casting
        || facts.asked
        || facts.jumping
        || facts.crouching
        || facts.riding
        || facts.boating
        || facts.airborne
}

/// What a frame knows when it decides, before it reads a direction, whether
/// melee positioning may keep the input.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MeleeContextFacts {
    /// Melee positioning is on, an attack is asked for in this session, and
    /// the session offers departures, movement and combat.
    pub enabled: bool,
    /// The player is rooted: their granted speed is zero.
    pub rooted: bool,
    /// The player's state.
    pub state: MeleeStateFacts,
}

/// Whether melee positioning is held still this frame: it is off, the
/// player is rooted, or their state holds it ([`melee_state_holds`]).
#[must_use]
pub const fn melee_context_holds(facts: MeleeContextFacts) -> bool {
    !facts.enabled || facts.rooted || melee_state_holds(facts.state)
}

/// Who moves the player in a fight this frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MeleeTurn {
    /// Someone else owns the input: the player by hand or a follow, or the
    /// session has no positioning to offer. Positioning yields and waits out
    /// its delay before it resumes.
    Yields,
    /// The player's state holds positioning still ([`melee_context_holds`]).
    Held,
    /// Positioning may move the player.
    Free,
}

/// Decides who moves the player in a fight: whether they move by hand
/// ([`manual`]), whether the session has positioning to offer
/// ([`Keys::melee`]), whether a follow is under way, and the player's state.
/// An owner of the input comes before the player's state, so positioning
/// yields to a hand on the keys even where it could not have moved anyway.
#[must_use]
pub const fn melee_turn(
    manual: bool,
    available: bool,
    following: bool,
    context: MeleeContextFacts,
) -> MeleeTurn {
    if manual || !available || following {
        MeleeTurn::Yields
    } else if melee_context_holds(context) {
        MeleeTurn::Held
    } else {
        MeleeTurn::Free
    }
}

/// What a frame knows when melee positioning is about to steer the player,
/// after the frame's own input has been read.
#[allow(
    clippy::struct_excessive_bools,
    reason = "each is one independent fact of the frame"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MeleeSteeringFacts {
    /// Melee positioning is on ([`MeleeContextFacts::enabled`]) and holds
    /// the player's place.
    pub on: bool,
    /// The player moves by hand ([`manual`]).
    pub manual: bool,
    /// The session has positioning to offer ([`Keys::melee`]).
    pub available: bool,
    /// A follow is under way.
    pub following: bool,
    /// The player's state as it is now, after this frame's jump and
    /// posture.
    pub state: MeleeStateFacts,
    /// A placement the server sent still holds the player.
    pub placement_blocked: bool,
    /// The session refused the last sample and has not taken one since.
    pub refused: bool,
}

/// What melee positioning does about steering the player this frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MeleeSteering {
    /// Nothing: it is off or does not hold the player's place.
    Off,
    /// Someone else owns the input; it yields and steers nothing.
    Yields,
    /// The player's state, a placement or a refused sample holds it; it is
    /// suspended and steers nothing.
    Held,
    /// It steers the player.
    Steers,
}

/// Decides whether melee positioning steers the player. Being off comes
/// first, then an owner of the input, then what holds the player; a root
/// does not hold it here, so a rooted player is still turned to face.
#[must_use]
pub const fn melee_steering(facts: MeleeSteeringFacts) -> MeleeSteering {
    if !facts.on {
        MeleeSteering::Off
    } else if facts.manual || !facts.available || facts.following {
        MeleeSteering::Yields
    } else if melee_state_holds(facts.state) || facts.placement_blocked || facts.refused {
        MeleeSteering::Held
    } else {
        MeleeSteering::Steers
    }
}

/// Whether the side keys melee positioning reads are kept from the ordinary
/// controller this frame: while positioning holds the player and they are
/// not moving by hand, a cast that holds actions or an open question
/// (`busy`) must not replay those keys as a strafe.
#[must_use]
pub const fn orbit_input_paused(orbiting: bool, manual: bool, busy: bool) -> bool {
    orbiting && !manual && busy
}

/// What a frame knows of the held input clear surface motion follows.
#[allow(
    clippy::struct_excessive_bools,
    reason = "each is one independent fact of the frame"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SurfaceKeysFacts {
    /// Autorun is latched.
    pub autorun: bool,
    /// Both mouse buttons are held.
    pub mouse_run: bool,
    /// A forward, back, strafe or camera-relative movement key is held.
    pub travel: bool,
    /// The jump key is held.
    pub jump: bool,
    /// The duck key is held.
    pub duck: bool,
}

/// Whether the held input is one clear surface motion follows: travel by
/// autorun, both mouse buttons or a movement key, with neither jump nor
/// duck held.
#[must_use]
pub const fn surface_input(facts: SurfaceKeysFacts) -> bool {
    (facts.autorun || facts.mouse_run || facts.travel) && !facts.jump && !facts.duck
}

/// What a frame knows when it decides whether a run of surface trials goes
/// on.
#[allow(
    clippy::struct_excessive_bools,
    reason = "each is one independent fact of the frame"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SurfaceRunFacts {
    /// The player may swim ([`Water::enabled`]).
    pub water: bool,
    /// The movement keys are the player's this frame ([`Keys::focused`]).
    pub focused: bool,
    /// The player stands ([`Posture::standing`]).
    pub standing: bool,
    /// A stun holds the player.
    pub stunned: bool,
    /// The held input is one clear surface motion follows
    /// ([`surface_input`]).
    pub input: bool,
}

/// Whether a run of surface trials goes on. It pauses when the player
/// cannot swim, when the keys are not theirs, when they do not stand,
/// while a stun holds them and without input it follows.
#[must_use]
pub const fn surface_continues(facts: SurfaceRunFacts) -> bool {
    facts.water && facts.focused && facts.standing && !facts.stunned && facts.input
}

/// What a frame knows when it decides whether to try clear surface motion.
#[allow(
    clippy::struct_excessive_bools,
    reason = "each is one independent fact of the frame"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SurfaceFacts {
    /// The player may swim ([`Water::enabled`]).
    pub water: bool,
    /// The movement keys are the player's this frame ([`Keys::focused`]).
    pub focused: bool,
    /// The player stands ([`Posture::standing`]).
    pub standing: bool,
    /// The held input is one it follows ([`surface_input`]).
    pub input: bool,
    /// The world says the player is stunned.
    pub stunned: bool,
    /// A placement the server sent still holds the player.
    pub placement_blocked: bool,
    /// The player flies.
    pub flying: bool,
    /// The frame's move is forward, backward, a walk or a strafe, and it has
    /// a direction.
    pub travelling: bool,
    /// A follow moves the player this frame, or one is under way.
    pub following: bool,
    /// A script's route moves the player.
    pub script_routing: bool,
    /// A jump is under way.
    pub jumping: bool,
    /// A jump's wind-up is under way or just ended.
    pub crouching: bool,
    /// The player is aboard a boat, by the wire or by sight.
    pub boating: bool,
    /// The player rides a lift.
    pub riding: bool,
    /// The player wades at a shoreline.
    pub shoreline: bool,
    /// A jump out of the water was too recent.
    pub water_jump_recent: bool,
    /// The last surface hop was too recent.
    pub hop_recent: bool,
    /// The run speed option is at the program's own speed.
    pub normal_speed: bool,
    /// The player walks on water by this client's option, where the session
    /// allows departures.
    pub walks_on_water: bool,
}

/// Whether the frame tries clear surface motion: a standing player who may
/// swim, travelling by their own held input at the program's speed, held
/// by no placement and carried by nothing else, neither too soon after a
/// jump out of the water nor after the last surface hop.
#[must_use]
pub const fn surface_eligible(facts: SurfaceFacts) -> bool {
    facts.water
        && facts.focused
        && facts.standing
        && facts.input
        && !facts.stunned
        && !facts.placement_blocked
        && !facts.flying
        && facts.travelling
        && !facts.following
        && !facts.script_routing
        && !facts.jumping
        && !facts.crouching
        && !facts.boating
        && !facts.riding
        && !facts.shoreline
        && !facts.water_jump_recent
        && !facts.hop_recent
        && facts.normal_speed
        && !facts.walks_on_water
}

/// What a frame knows when it decides whether the ground frame, the read
/// recurrence of ordinary ground movement, runs it.
#[allow(
    clippy::struct_excessive_bools,
    reason = "each is one independent fact of the frame"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GroundFrameFacts {
    /// Melee positioning waits to move the player.
    pub melee_waiting: bool,
    /// The frame has a clock.
    pub timed: bool,
    /// The installed client's ground frames have a read recurrence, and the
    /// session's generation is the one it was read for.
    pub read: bool,
    /// The movement keys are the player's this frame ([`Keys::focused`]).
    pub focused: bool,
    /// The player stands ([`Posture::standing`]).
    pub standing: bool,
    /// The player lies where the program holds a lying player still
    /// ([`Posture::lying`]).
    pub lying: bool,
    /// The player flies.
    pub flying: bool,
    /// The player swims.
    pub swimming: bool,
    /// The player wades at a shoreline.
    pub shoreline: bool,
    /// A stun holds the player.
    pub stunned: bool,
    /// A speed grant arrived inside the span and is not yet applied whole.
    pub straddling: bool,
    /// A follow is under way.
    pub following: bool,
    /// A script's route moves the player.
    pub script_routing: bool,
    /// A script holds keys.
    pub script_keys: bool,
    /// A script faces the player.
    pub script_faces: bool,
    /// A landing's cost still waits to be told.
    pub unreported: bool,
    /// A jump is under way.
    pub jumping: bool,
    /// A jump's wind-up is under way or just ended.
    pub crouching: bool,
    /// A pad's landing is pending.
    pub pad: bool,
    /// The player rides a lift.
    pub riding: bool,
    /// The player is aboard a boat, by the wire or by sight, or a boat's
    /// endpoint waits for its movement result.
    pub boating: bool,
    /// The player rises or falls, or has not yet landed from a peak.
    pub airborne: bool,
    /// The run speed option is at the program's own speed.
    pub normal_speed: bool,
}

/// Whether the ground frame runs this frame: a standing player on the
/// ground at the keys, moved by nothing but their own hands at the
/// program's speed, where the recurrence is read and nothing is in flight
/// between the client and the server that the ordinary path still owes.
#[must_use]
pub const fn ground_frame(facts: GroundFrameFacts) -> bool {
    !facts.melee_waiting
        && facts.timed
        && facts.read
        && facts.focused
        && facts.standing
        && !facts.lying
        && !facts.flying
        && !facts.swimming
        && !facts.shoreline
        && !facts.stunned
        && !facts.straddling
        && !facts.following
        && !facts.script_routing
        && !facts.script_keys
        && !facts.script_faces
        && !facts.unreported
        && !facts.jumping
        && !facts.crouching
        && !facts.pad
        && !facts.riding
        && !facts.boating
        && !facts.airborne
        && facts.normal_speed
}

/// Who moves a followed player this frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FollowTurn {
    /// No follow is under way, or a stun holds the player and the follow
    /// waits it out.
    Idle,
    /// A movement key of the player's ends the follow, and the keys move
    /// them this frame.
    Ends,
    /// The follow takes its step.
    Steps,
}

/// Decides who moves a followed player. `keys_move` is a movement key held
/// while the keys are the player's. The caller holds a seated player's
/// follow step back as well: the program neither steers nor drives a
/// seated follower ([`seat_holds_facing`]).
#[must_use]
pub const fn follow_turn(following: bool, stunned: bool, keys_move: bool) -> FollowTurn {
    if !following || stunned {
        FollowTurn::Idle
    } else if keys_move {
        FollowTurn::Ends
    } else {
        FollowTurn::Steps
    }
}

/// Whether the frame tests the candidate's headroom: not for a player who
/// flies or swims, nor under a placement the server sent.
#[must_use]
pub const fn probes_headroom(flying: bool, swimming: bool, placement_blocked: bool) -> bool {
    !flying && !swimming && !placement_blocked
}

/// Whether the sent heading takes the facing at once and not at the turn
/// keys' rate: where the mouse steers, and under a follow unless a guide
/// holds the facing.
#[must_use]
pub const fn heading_snaps(mouse_steering: bool, following: bool, guided: bool) -> bool {
    mouse_steering || following && !guided
}

/// How the player moves when a frame builds the sample it sends.
#[allow(
    clippy::struct_excessive_bools,
    reason = "each is one independent fact of the frame"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SampleStateFacts {
    /// A placement the server sent still holds the player.
    pub placement_blocked: bool,
    /// The player flies.
    pub flying: bool,
    /// The player swims.
    pub swimming: bool,
    /// The frame took clear surface motion.
    pub surface: bool,
}

/// Whether the frame looks for a boat's deck under the landing: only under
/// a player the ordinary path moves.
#[must_use]
pub const fn probes_carrier_floor(state: SampleStateFacts) -> bool {
    !state.placement_blocked && !state.flying && !state.swimming && !state.surface
}

/// Where a sample's vertical speed comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VerticalSpeed {
    /// The surface motion's own clock.
    Surface,
    /// The sample names none.
    Unsent,
    /// The player's own rise or fall.
    Own,
}

/// Decides where a sample's vertical speed comes from. Surface motion sends
/// its own; a held placement, flight, a swim and a shoreline send none.
#[must_use]
pub const fn vertical_speed(state: SampleStateFacts, shoreline: bool) -> VerticalSpeed {
    if state.surface {
        VerticalSpeed::Surface
    } else if state.placement_blocked || state.flying || state.swimming || shoreline {
        VerticalSpeed::Unsent
    } else {
        VerticalSpeed::Own
    }
}

/// What a frame knows of the sample it sends.
#[allow(
    clippy::struct_excessive_bools,
    reason = "each is one independent fact of the frame"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SampleFacts {
    /// How the player moves.
    pub state: SampleStateFacts,
    /// The sample takes the player into water.
    pub entering: bool,
    /// The player wades at a shoreline.
    pub shoreline: bool,
    /// A boat carried the origin or lies under the landing.
    pub boat: bool,
    /// A lift carried the origin or lies under the landing.
    pub lift: bool,
}

/// Whether the sample is an ordinary dry step, whose path the pose history
/// may keep: nothing holds, carries or wets the player.
#[must_use]
pub const fn dry_pose(facts: SampleFacts) -> bool {
    !facts.state.placement_blocked
        && !facts.state.flying
        && !facts.state.swimming
        && !facts.entering
        && !facts.shoreline
        && !facts.state.surface
        && !facts.boat
        && !facts.lift
}

/// Whether the sample is sent with the swim's recorded controls: a swim
/// stroke (`swim`) that ends in water (`landing_wet`), outside surface
/// motion, an entry and a held placement, with no boat or lift.
#[must_use]
pub const fn owned_swim(facts: SampleFacts, swim: bool, landing_wet: bool) -> bool {
    swim && !facts.state.surface
        && !facts.entering
        && !facts.state.placement_blocked
        && !facts.lift
        && !facts.boat
        && landing_wet
}

/// Whether the sample's budget starts at this frame's own clock: surface
/// motion, a boat and an owned swim do; any other takes the shoreline
/// plan's or the stamp's.
#[must_use]
pub const fn budgets_from_now(surface: bool, boat: bool, owned_swim: bool) -> bool {
    surface || boat || owned_swim
}

/// What a frame knows when a ducked player's move has been sent.
#[allow(
    clippy::struct_excessive_bools,
    reason = "each is one independent fact of the frame"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReturnFacts {
    /// The player flies.
    pub flying: bool,
    /// A placement the server sent still holds the player.
    pub placement_blocked: bool,
    /// The sample is a jump's.
    pub jumped: bool,
    /// The candidate's headroom refused the move.
    pub refused: bool,
    /// The player ducks.
    pub ducking: bool,
}

/// Whether the frame asks for a ducked player's automatic return to
/// standing at the endpoint of the move it sent. A jump has already made
/// its one stand decision.
#[must_use]
pub const fn automatic_return(facts: ReturnFacts) -> bool {
    !facts.flying && !facts.placement_blocked && !facts.jumped && !facts.refused && facts.ducking
}

/// Whether the sample ends the player's rise or fall: one that enters
/// water, swims or wades, outside surface motion and a held placement.
#[must_use]
pub const fn water_ends_fall(state: SampleStateFacts, entering: bool, wading: bool) -> bool {
    !state.surface && !state.placement_blocked && (entering || state.swimming || wading)
}

/// What a sample does with the velocity the player carries in water.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WetCarry {
    /// The player enters water and brings their velocity in.
    Enters,
    /// A swimmer's stroke left the water, and the fall carries the wet
    /// velocity on.
    Leaves,
    /// The wet velocity stays as it is.
    Keeps,
}

/// Decides what a sample does with the wet velocity. `stroked` is a swim
/// stroke travelled this frame, and `landing_wet` water at the landing.
/// Surface motion keeps its own, and a held placement leaves nothing.
#[must_use]
pub const fn wet_carry(
    state: SampleStateFacts,
    entering: bool,
    stroked: bool,
    landing_wet: bool,
) -> WetCarry {
    if state.surface {
        WetCarry::Keeps
    } else if entering {
        WetCarry::Enters
    } else if state.swimming && stroked && !state.placement_blocked && !landing_wet {
        WetCarry::Leaves
    } else {
        WetCarry::Keeps
    }
}

/// How the yaw of a sent sample was chosen, which decides how the model
/// and the camera take the turn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SentYaw {
    /// The frame's ordinary heading.
    #[default]
    Ordinary,
    /// The ordinary turn clock, with camera follow from the drawn actor.
    KeyboardRate,
    /// A paced turn the mouse or a follow asked for.
    MouseRate,
    /// An absolute heading the mouse holds.
    MouseSnapshot,
}

/// What a frame knows of the turn in the sample it sent.
#[allow(
    clippy::struct_excessive_bools,
    reason = "each is one independent fact of the frame"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SentYawFacts {
    /// The mouse holds an absolute heading that is not the player's.
    pub mouse_snapshot: bool,
    /// The mouse aims the player this frame.
    pub mouse_aim: bool,
    /// A follow turned the player this frame.
    pub following: bool,
    /// The session's wire takes absolute headings.
    pub heading_snapshots: bool,
    /// The frame's move is a grounded diagonal.
    pub diagonal: bool,
    /// The move has no direction, or it keeps the facing.
    pub in_place: bool,
    /// A turn key turns the player, or a released one still does.
    pub turning: bool,
}

/// Decides how the sent sample's yaw was chosen. The mouse comes first,
/// then a follow on a wire of absolute headings; the turn keys own a turn
/// in place that neither mouse nor follow made.
#[must_use]
pub const fn sent_yaw(facts: SentYawFacts) -> SentYaw {
    if facts.mouse_snapshot {
        SentYaw::MouseSnapshot
    } else if facts.mouse_aim || facts.following && facts.heading_snapshots {
        SentYaw::MouseRate
    } else if !facts.following && !facts.diagonal && facts.in_place && facts.turning {
        SentYaw::KeyboardRate
    } else {
        SentYaw::Ordinary
    }
}

/// Whether the sample moved or turned the player. An absolute heading the
/// mouse holds is not a turn of the sample's.
#[must_use]
pub const fn sample_moves(travelled: bool, mouse_snapshot: bool, turned: bool) -> bool {
    travelled || !mouse_snapshot && turned
}

/// What a frame knows when it decides whether to draw the sample it sent
/// before the server answers.
#[allow(
    clippy::struct_excessive_bools,
    reason = "each is one independent fact of the frame"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PreviewFacts {
    /// What the frame knows of the sample.
    pub sample: SampleFacts,
    /// The player is aboard a boat, by the wire or by sight.
    pub boating: bool,
    /// The player rides a lift.
    pub riding: bool,
    /// The frame's move is forward, backward, a walk, a strafe or a
    /// grounded diagonal.
    pub grounded: bool,
    /// The frame's move is a fall: the body comes down through the air.
    pub falling: bool,
}

/// Whether the sent sample is drawn at once: an ordinary move on the
/// ground or a fall, with no transport, water or held placement in it. A
/// jump's rise is a move on the ground here and its way down a fall, so
/// the whole arc is drawn on one clock.
#[must_use]
pub const fn previews(facts: PreviewFacts) -> bool {
    !facts.sample.state.placement_blocked
        && !facts.sample.state.surface
        && !facts.sample.state.swimming
        && !facts.sample.entering
        && !facts.sample.state.flying
        && !facts.sample.boat
        && !facts.sample.lift
        && !facts.boating
        && !facts.riding
        && (facts.grounded || facts.falling)
}

/// Whether the sent sample is an ordinary ground step of the player's own,
/// which the display may catch up to when a key is released: a previewed
/// one that neither a follow nor a script's route made.
#[must_use]
pub const fn own_ground_step(previewed: bool, following: bool, script_routing: bool) -> bool {
    previewed && !following && !script_routing
}

/// What a frame knows when it decides whether the display may catch up to
/// a released key.
#[allow(
    clippy::struct_excessive_bools,
    reason = "each is one independent fact of the frame"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReleaseFacts {
    /// The player's own model is drawn from a sent sample.
    pub drawn: bool,
    /// The latest sent sample is an ordinary ground step of the player's
    /// own ([`own_ground_step`]).
    pub own_step: bool,
    /// The movement keys are the player's this frame ([`Keys::focused`]).
    pub focused: bool,
    /// A stun holds the player.
    pub stunned: bool,
    /// The player stands ([`Posture::standing`]).
    pub standing: bool,
    /// The player flies.
    pub flying: bool,
    /// The player swims.
    pub swimming: bool,
    /// The player wades at a shoreline.
    pub shoreline: bool,
    /// A follow is under way.
    pub following: bool,
    /// Melee positioning drives the player.
    pub melee_driving: bool,
    /// A script's route moves the player.
    pub script_routing: bool,
    /// The player rides a lift.
    pub riding: bool,
    /// The player is aboard a boat, by the wire or by sight.
    pub boating: bool,
    /// A jump is under way.
    pub jumping: bool,
    /// A jump's wind-up is under way or just ended.
    pub crouching: bool,
    /// A script faces the player.
    pub script_faces: bool,
    /// The mouse turns the player this frame.
    pub mouse_turns: bool,
    /// The mouse has taken the aim.
    pub aim_acquired: bool,
    /// The player rises or falls, or has not yet landed from a peak.
    pub airborne: bool,
}

/// Whether the display may catch up to a released key: the last sample was
/// the player's own step on the ground, and nothing else moves, turns or
/// carries them now.
#[must_use]
pub const fn release_safe(facts: ReleaseFacts) -> bool {
    facts.drawn
        && facts.own_step
        && facts.focused
        && !facts.stunned
        && facts.standing
        && !facts.flying
        && !facts.swimming
        && !facts.shoreline
        && !facts.following
        && !facts.melee_driving
        && !facts.script_routing
        && !facts.riding
        && !facts.boating
        && !facts.jumping
        && !facts.crouching
        && !facts.script_faces
        && !facts.mouse_turns
        && !facts.aim_acquired
        && !facts.airborne
}

/// What a frame knows when a swimmer's keys are not theirs.
#[allow(
    clippy::struct_excessive_bools,
    reason = "each is one independent fact of the frame"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PassiveSwimFacts {
    /// The camera flies free of the player.
    pub detached: bool,
    /// The world says the player is stunned.
    pub stunned: bool,
    /// The session grants a speed.
    pub granted: bool,
    /// The swim frames are established.
    pub active: bool,
    /// The frame's input neither moves nor turns the player.
    pub idle: bool,
}

/// Whether the established swim frames go on without the keys: losing the
/// keyboard stops new input, and the frames still observe idle frames and
/// the body's passive sink.
#[must_use]
pub const fn passive_swim(facts: PassiveSwimFacts) -> bool {
    !facts.detached && !facts.stunned && facts.granted && facts.active && facts.idle
}

/// What a frame knows when it decides whether the swim frames run it.
#[allow(
    clippy::struct_excessive_bools,
    reason = "each is one independent fact of the frame"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SwimFrameFacts {
    /// The session's generation is the one the swim frames were read for.
    pub read: bool,
    /// The movement keys are the player's this frame ([`Keys::focused`]).
    pub focused: bool,
    /// The established frames go on without the keys ([`passive_swim`]).
    pub passive: bool,
    /// A movement key went down and up between two frames.
    pub tapped_between: bool,
    /// The player is at a zone line.
    pub at_line: bool,
    /// A jump is under way.
    pub jumping: bool,
    /// A jump's wind-up is under way or just ended.
    pub crouching: bool,
    /// The frame's input is one the swim frames follow.
    pub supported: bool,
    /// The player stands ([`Posture::standing`]).
    pub standing: bool,
    /// The player swims.
    pub swimming: bool,
    /// The player flies.
    pub flying: bool,
    /// A placement the server sent still holds the player.
    pub placement_blocked: bool,
    /// A pad's landing is pending.
    pub pad: bool,
    /// The player rides a lift.
    pub riding: bool,
    /// The player is aboard a boat, by the wire or by sight.
    pub boating: bool,
    /// A stun holds the player.
    pub stunned: bool,
    /// The player wades at a shoreline.
    pub shoreline: bool,
    /// A speed grant arrived inside the span and is not yet applied whole.
    pub straddling: bool,
    /// A follow is under way.
    pub following: bool,
    /// A script's route moves the player.
    pub script_routing: bool,
    /// A script faces the player, other than a guided turn of established
    /// frames.
    pub script_faces: bool,
    /// The jump key is held.
    pub jump_key: bool,
    /// The duck key is held.
    pub duck_key: bool,
    /// A jump out of the water is under way.
    pub water_jump: bool,
    /// A surface hop was applied and waits for its answer.
    pub surface_hop: bool,
    /// A ground frame is under way.
    pub ground_frame: bool,
    /// The fly option is on.
    pub fly_option: bool,
}

/// Whether the swim frames run this frame: a standing swimmer at the keys
/// (or passive without them), with input the frames follow, where the
/// frames are read and nothing else holds, carries or moves the player.
#[must_use]
pub const fn swim_frame(facts: SwimFrameFacts) -> bool {
    facts.read
        && (facts.focused || facts.passive)
        && !facts.tapped_between
        && !facts.at_line
        && !facts.jumping
        && !facts.crouching
        && facts.supported
        && facts.standing
        && facts.swimming
        && !facts.flying
        && !facts.placement_blocked
        && !facts.pad
        && !facts.riding
        && !facts.boating
        && !facts.stunned
        && !facts.shoreline
        && !facts.straddling
        && !facts.following
        && !facts.script_routing
        && !facts.script_faces
        && !facts.jump_key
        && !facts.duck_key
        && !facts.water_jump
        && !facts.surface_hop
        && !facts.ground_frame
        && !facts.fly_option
}

/// Whether a boat or a lift may carry the player this frame: not one held
/// by a placement, flying or swimming.
#[must_use]
pub const fn follows_carriers(placement_blocked: bool, flying: bool, swimming: bool) -> bool {
    !placement_blocked && !flying && !swimming
}

/// Whether liquid holds the player up this frame: one a carrier could carry
/// ([`follows_carriers`]), with the option on, where the session allows
/// departures.
#[must_use]
pub const fn walks_on_liquid(carried: bool, option: bool, departures: bool) -> bool {
    carried && option && departures
}

/// Whether a door that moved into the body lets the player out: not one
/// held by a placement or flying.
#[must_use]
pub const fn releases_doors(placement_blocked: bool, flying: bool) -> bool {
    !placement_blocked && !flying
}

/// What a frame knows of who may turn the player by the keys or by a guide.
#[allow(
    clippy::struct_excessive_bools,
    reason = "each is one independent fact of the frame"
)]
#[derive(Clone, Copy, Debug)]
pub struct TurnOwnerFacts {
    /// The window has the keyboard.
    pub focused: bool,
    /// A stun holds the player.
    pub stunned: bool,
    /// The zone's collision world is there to move in.
    pub placed: bool,
    /// A follow is under way.
    pub following: bool,
    /// The mouse holds the heading.
    pub mouse_heads: bool,
}

/// Whether a guide's goal turns the player this frame: the window has the
/// keyboard, nothing holds the player, and neither a follow nor the mouse
/// has the heading.
#[must_use]
pub const fn follows_guidance(owner: TurnOwnerFacts) -> bool {
    owner.focused && !owner.stunned && owner.placed && !owner.following && !owner.mouse_heads
}

/// What a frame knows when it decides whether the keys turn the facing.
#[allow(
    clippy::struct_excessive_bools,
    reason = "each is one independent fact of the frame"
)]
#[derive(Clone, Copy, Debug)]
pub struct KeyTurnFacts {
    /// Who else may have the heading.
    pub owner: TurnOwnerFacts,
    /// The player lies down, or sits ([`seat_holds_facing`]).
    pub lying: bool,
    /// Melee positioning has the facing.
    pub melee_faces: bool,
    /// A script faces the player.
    pub script_faces: bool,
    /// The keys' intent leaves the facing free: it keeps the facing, or
    /// moves nowhere.
    pub free: bool,
}

/// Whether the keys turn the facing this frame: a player up and unheld at
/// the keyboard, whose heading nothing else has, with an intent that leaves
/// the facing free.
#[must_use]
pub const fn owns_key_turn(facts: KeyTurnFacts) -> bool {
    follows_guidance(facts.owner)
        && !facts.lying
        && !facts.melee_faces
        && !facts.script_faces
        && facts.free
}

/// Whether the body stands on ordinary ground for the release catch-up:
/// unknown volume data keeps the ordinary classification, and known wading,
/// water and lava keep their own path.
#[must_use]
pub const fn ordinary_ground(contact: LiquidContact) -> bool {
    matches!(contact, LiquidContact::Unmarked | LiquidContact::Unknown)
}

/// Whether the body is known to be out of swimming water: dry, wading or
/// in lava, where the swim frames' reset no longer holds.
#[must_use]
pub const fn out_of_swim(contact: LiquidContact) -> bool {
    matches!(
        contact,
        LiquidContact::Unmarked | LiquidContact::Wading | LiquidContact::Lava
    )
}

/// What a frame knows when it decides whether the display catches up to a
/// released key now.
#[allow(
    clippy::struct_excessive_bools,
    reason = "each is one independent fact of the frame"
)]
#[derive(Clone, Copy, Debug)]
pub struct ReleasedFacts {
    /// The release is safe to catch up to ([`release_safe`]).
    pub safe: bool,
    /// The mouse or a released turn key still turns the player.
    pub turning: bool,
    /// The keys ask for no move and no turn.
    pub idle: bool,
    /// The body stands on ordinary ground ([`ordinary_ground`]).
    pub ordinary_ground: bool,
}

/// Whether the display catches up to a released key now: it is safe, the
/// player neither turns nor asks to move, and stands on ordinary ground.
#[must_use]
pub const fn released(facts: ReleasedFacts) -> bool {
    facts.safe && !facts.turning && facts.idle && facts.ordinary_ground
}

/// What a frame knows when it decides whether it sends no move at all.
#[allow(
    clippy::struct_excessive_bools,
    reason = "each is one independent fact of the frame"
)]
#[derive(Clone, Copy, Debug)]
pub struct IdleFacts {
    /// The intent moves the player.
    pub moves: bool,
    /// The intent turns the player.
    pub turns: bool,
    /// A released turn key still turns the player.
    pub release_turns: bool,
    /// The last sample moved the player.
    pub moving: bool,
    /// The player rises, falls or may fall.
    pub airborne: bool,
    /// A wet body drifts or sinks.
    pub drifting: bool,
    /// The player wades at a shoreline.
    pub shoreline: bool,
    /// A jump is under way.
    pub jumping: bool,
    /// A facing waits to be reached.
    pub facing_pending: bool,
    /// The keys' facing has a source and is not yet reached.
    pub key_facing_pending: bool,
    /// The mouse turns the player or holds the heading.
    pub mouse_turns: bool,
    /// The keys ask for a diagonal.
    pub diagonal: bool,
    /// A follow's heading is not yet reached.
    pub follow_turning: bool,
}

/// Whether the frame is idle: nothing moves, turns, carries or drops the
/// player, so no move is sent and the idle return keeps its origin.
#[must_use]
pub const fn idles(facts: IdleFacts) -> bool {
    !facts.moves
        && !facts.turns
        && !facts.release_turns
        && !facts.moving
        && !facts.airborne
        && !facts.drifting
        && !facts.shoreline
        && !facts.jumping
        && !facts.facing_pending
        && !facts.key_facing_pending
        && !facts.mouse_turns
        && !facts.diagonal
        && !facts.follow_turning
}

/// What a frame knows when it decides whether a diagonal goes as one
/// combined step.
#[allow(
    clippy::struct_excessive_bools,
    reason = "each is one independent fact of the frame"
)]
#[derive(Clone, Copy, Debug)]
pub struct DiagonalFacts {
    /// A script's drop consent refuses the step.
    pub drop_blocked: bool,
    /// The player stands.
    pub standing: bool,
    /// The generation moves a ducking player ducked.
    pub moves_ducked: bool,
    /// The jump key asks for a jump.
    pub jump: bool,
    /// The player rises, falls or may fall.
    pub airborne: bool,
    /// The player swims.
    pub swimming: bool,
    /// The player wades at a shoreline.
    pub shore: bool,
    /// A facing waits to be reached.
    pub facing_pending: bool,
    /// The rate-limited heading has not caught the keys' facing.
    pub key_facing_behind: bool,
    /// The mouse turns the heading this frame.
    pub mouse_yaw: bool,
    /// Ground is under the feet.
    pub supported: bool,
}

/// Whether a diagonal goes as one combined step: a player on the ground,
/// standing or ducked where ducked players move, whose heading is settled
/// and whom nothing else moves. Otherwise the cardinal path takes it.
#[must_use]
pub const fn combines_diagonal(facts: DiagonalFacts) -> bool {
    !facts.drop_blocked
        && (facts.standing || facts.moves_ducked)
        && !facts.jump
        && !facts.airborne
        && !facts.swimming
        && !facts.shore
        && !facts.facing_pending
        && !facts.key_facing_behind
        && !facts.mouse_yaw
        && facts.supported
}

/// Whether feet at rest are in the air: no floor under them within the
/// generation's ground tolerance, so they fall. The programs' on-ground test
/// takes feet up to 0.5 + 0.001 over a floor as on it (R-s: Titanium
/// 0x48a2f4, Mac-era 0x50ba07); past it a body at rest falls, as a rider
/// a `#goto` left 1.9 over a ship's deck does (6.648). A client with no
/// read physics keeps the grounded step's 2.
#[must_use]
pub fn unsupported(world: &CollisionWorld, feet: Vec3, tolerance: f32) -> bool {
    world.support(feet).is_none() && world.ground(feet, 0.01, tolerance).is_none()
}

/// What [`airborne`] decides from, apart from the body and the world.
#[allow(
    clippy::struct_excessive_bools,
    reason = "each is one independent fact of the frame"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AirborneFacts {
    /// The server holds the player in place.
    pub placement_blocked: bool,
    /// The player flies.
    pub flying: bool,
    /// The player swims.
    pub swimming: bool,
    /// The lift under the feet sinks away from them.
    pub sinking: bool,
}

/// Whether the body is in the air this frame, so that the frame runs with
/// no key held: a jump or fall keeps going after the keys are released, and
/// a player who may fall starts to where no ground is under them, as the
/// server can leave them after a move it makes. A body that does not fall
/// here (no controller) is never in the air. The world is asked only for a
/// body at rest on a lift that holds: one already rising or falling, on a
/// lift that sinks, or just placed by the server is in the air whatever is
/// under it.
#[must_use]
pub fn airborne(
    facts: AirborneFacts,
    body: Option<&AirborneController>,
    world: &CollisionWorld,
    feet: Vec3,
    tolerance: f32,
) -> bool {
    !facts.placement_blocked
        && !facts.flying
        && !facts.swimming
        && body.is_some_and(|body| {
            body.velocity() != 0.0
                || facts.sinking
                || unplaced(body)
                || unsupported(world, feet, tolerance)
        })
}

/// Whether a body the server has just placed still owes the step that
/// stands it on its floor. The program's step applies gravity and its floor
/// clamp on every dry tick at rest, the near-floor test choosing only its
/// coefficients (eqgame.exe 0x48a2f4, 0x48b6c5), so a body placed a little
/// over a floor comes down onto it with no key held. A placement whose step
/// was refused its room waits for the player to move.
fn unplaced(body: &AirborneController) -> bool {
    body.placement_probe().is_some() && body.body_refusal().is_none()
}

/// What [`launches`] decides from, apart from the body and the world.
#[allow(
    clippy::struct_excessive_bools,
    reason = "each is one independent fact of the frame"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LaunchFacts {
    /// A jump is asked for this sample.
    pub jump: bool,
    /// The server holds the player in place.
    pub placement_blocked: bool,
    /// The player flies.
    pub flying: bool,
    /// The player swims.
    pub swimming: bool,
    /// The shoreline plans this sample.
    pub shoreline: bool,
}

/// Whether this sample's jump takes off: one asked for, by a body that falls
/// here and is free to move itself, from a floor it can launch from. Only
/// such a launch may try to stand a ducked player. The floor is asked for
/// last, and only for a jump nothing else rules out.
#[must_use]
pub fn launches(
    facts: LaunchFacts,
    body: Option<&AirborneController>,
    world: &CollisionWorld,
    feet: Vec3,
    (physics, height): (VerticalPhysics, f32),
) -> bool {
    facts.jump
        && !facts.placement_blocked
        && !facts.flying
        && !facts.swimming
        && !facts.shoreline
        && body.is_some_and(|body| body.can_launch(world, feet, physics, height))
}

/// What [`arms_auto_duck`] decides from.
#[allow(
    clippy::struct_excessive_bools,
    reason = "each is one independent fact of the frame"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AutoDuckFacts {
    /// The player lets the client duck for them.
    pub allowed: bool,
    /// The sample's endpoint was refused for want of headroom.
    pub refused: bool,
    /// The sample launched a jump.
    pub jumped: bool,
    /// The sample moves the body along the ground.
    pub moves: bool,
    /// The installed client tries the step ducked before it ducks.
    pub tests_step: bool,
    /// The player is ducking already.
    pub ducking: bool,
}

/// Whether a sample refused for headroom starts the automatic duck. A jump,
/// a sample that moves nowhere, a client that does not try the step first
/// and a player ducking already go straight on. Otherwise the same step is
/// tried ducked (`duck_step_passes`), so a pointless duck at a wall arms
/// nothing. That trial is run only when everything else leaves it to decide.
#[must_use]
pub fn arms_auto_duck(facts: AutoDuckFacts, duck_step_passes: impl FnOnce() -> bool) -> bool {
    facts.allowed
        && facts.refused
        && (facts.jumped
            || !facts.moves
            || !facts.tests_step
            || facts.ducking
            || duck_step_passes())
}

/// What [`script_drop_refusal`] decides from, apart from the body.
#[allow(
    clippy::struct_excessive_bools,
    reason = "each is one independent fact of the frame"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScriptDropFacts {
    /// The player flies.
    pub flying: bool,
    /// The player swims.
    pub swimming: bool,
    /// The server holds the player in place.
    pub placement_blocked: bool,
    /// The sample moves the body along the ground.
    pub moves: bool,
    /// The installed physics steer a body in the air.
    pub steers_in_air: bool,
}

/// Why a running script's step is refused for the drop it would take, or
/// None where it goes ahead. Only a step that moves a body the script can
/// still steer is forecast: one on the ground, or in the air where the
/// physics steer there. `policy` is the script's own, whether it allows a
/// costly drop, and None when no script moves the player; `forecast` takes
/// it and is run only for such a step.
#[must_use]
pub fn script_drop_refusal<Reason>(
    facts: ScriptDropFacts,
    body: Option<&AirborneController>,
    policy: Option<bool>,
    forecast: impl FnOnce(bool) -> Result<(), Reason>,
) -> Option<Reason> {
    if facts.flying
        || facts.swimming
        || facts.placement_blocked
        || !facts.moves
        || !body.is_none_or(|body| body.peak().is_none() || facts.steers_in_air)
    {
        return None;
    }
    forecast(policy?).err()
}

#[cfg(test)]
mod tests;
