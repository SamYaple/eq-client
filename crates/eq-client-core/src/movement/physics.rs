//! Which physics moves the player this frame, and which state rules the
//! others out.
//!
//! Four things can move the player. The swim frame, the ground frame and the
//! surface trial each follow the program's own motion; the ordinary path
//! takes every frame none of them may. [`State::rules_out`] is the one place
//! that says which state keeps which of them from a frame. A frame gathers
//! the states that hold, and [`States::against`] answers with the first one
//! that stands in the way, so whoever falls back can say why.
//!
//! Window focus is no state here, and nothing may change when it is lost
//! except obvious cues that ask for attention. A text field that takes the
//! keyboard decides which keys are read, which is routing input: it never
//! decides which physics moves the player either.

/// What moves the player for one frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Physics {
    /// The swim frame, the program's own stroke through water.
    Swim,
    /// The surface trial, clear motion at the top of the water.
    Surface,
    /// A run of surface trials going on from the frame before, which the next
    /// trial starts from.
    SurfaceRun,
    /// The ground frame, the program's own walk.
    Ground,
    /// The path that takes any frame the others may not.
    Ordinary,
}

/// Writes the states and what each rules out from one row a state, so that
/// neither a name nor an answer can be left out.
macro_rules! states {
    ($($(#[$doc:meta])* $name:ident: [$($physics:ident),*],)*) => {
        /// A state of the player or of the frame that rules some physics out.
        /// The first that holds, in this order, is the one named when a frame
        /// falls back.
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum State {
            $($(#[$doc])* $name,)*
        }

        impl State {
            /// Every state, in the order they are named.
            pub const ALL: &'static [Self] = &[$(Self::$name),*];

            /// The physics this state rules out.
            #[must_use]
            pub const fn rules_out(self) -> &'static [Physics] {
                match self {
                    $(Self::$name => &[$(Physics::$physics),*],)*
                }
            }

            const fn bit(self) -> u64 {
                1 << self as u32
            }
        }
    };
}

// What may move the player when. A new state is a new row, with its answer.
states! {
    /// The camera flies free of the player.
    Detached: [Swim, Ground, Surface, SurfaceRun],
    /// A stun holds the player.
    Stunned: [Swim, Ground, Surface, SurfaceRun],
    /// The session has granted no speed.
    NoGrant: [Swim, Ground, Surface, SurfaceRun],
    /// The world says the player is stunned, where an option may let them
    /// walk on. The surface trial goes by the option.
    StunnedWalker: [Swim, Ground, SurfaceRun],
    /// The frame has no clock, zone, body, player or camera yet.
    NotReady: [Swim, Ground],
    /// A placement the server sent still holds the player.
    PlacementHeld: [Swim, Surface],
    /// The player does not stand.
    NotStanding: [Swim, Ground, Surface, SurfaceRun],
    /// The player lies where the program holds a lying player still.
    Lying: [Ground],
    /// The player flies.
    Flying: [Swim, Ground, Surface],
    /// The fly option is on.
    FlyOption: [Swim],
    /// A follow moves the player.
    Following: [Swim, Ground, Surface],
    /// A script's route moves the player.
    ScriptRoute: [Swim, Ground, Surface],
    /// A script holds keys.
    ScriptKeys: [Ground],
    /// A script faces the player.
    ScriptFaces: [Ground],
    /// A script faces the swimmer, other than by a guided turn of swim frames
    /// already under way.
    ScriptTurnsSwimmer: [Swim],
    /// Melee positioning waits to move the player.
    MeleeWaiting: [Ground],
    /// The player rides a lift.
    OnLift: [Swim, Ground, Surface],
    /// The player is aboard a boat, by the wire or by sight.
    OnBoat: [Swim, Ground, Surface],
    /// A boat's endpoint waits for its movement result.
    BoatPending: [Ground],
    /// A pad's landing is pending.
    PadPending: [Swim, Ground],
    /// A jump is under way.
    Jumping: [Swim, Ground, Surface],
    /// A jump's wind-up is under way or just ended.
    Crouching: [Swim, Ground, Surface],
    /// The player rises or falls, or has not yet landed from a peak.
    Airborne: [Ground],
    /// A landing's cost still waits to be told.
    LandingUntold: [Ground],
    /// The player swims.
    Swimming: [Ground],
    /// The player does not swim.
    Dry: [Swim],
    /// The player may not swim here.
    WaterOff: [Surface, SurfaceRun],
    /// The player walks on water by this client's option.
    WalksOnWater: [Surface],
    /// The player wades at a shoreline.
    Shoreline: [Swim, Ground, Surface],
    /// A jump out of the water is under way.
    WaterJump: [Swim],
    /// A jump out of the water was too recent.
    WaterJumpRecent: [Surface],
    /// A surface hop was applied and waits for its answer.
    SurfaceHop: [Swim],
    /// The last surface hop was too recent.
    HopRecent: [Surface],
    /// A ground frame is under way.
    GroundFrame: [Swim],
    /// The player is at a zone line.
    AtZoneLine: [Swim],
    /// The swim frames were not read for the session's generation.
    SwimUnread: [Swim],
    /// The ground frames were not read for the installed client or the
    /// session's generation, or the player levitates.
    GroundUnread: [Ground],
    /// The run speed option is not at the program's own speed.
    OtherSpeed: [Ground, Surface],
    /// A speed grant arrived inside the span and is not yet applied whole.
    GrantArriving: [Ground],
    /// A speed grant arrived inside the span and has not replaced the speeds.
    GrantUnapplied: [Swim],
    /// A movement key went down and up between two frames.
    TappedBetween: [Swim],
    /// The jump key is held.
    JumpHeld: [Swim],
    /// The duck key is held.
    DuckHeld: [Swim],
    /// The frame's input is one the swim frames do not follow.
    StrokeUnread: [Swim],
    /// The frame's move is not straight ahead at a run.
    NotForward: [Ground],
    /// The frame's move is a diagonal.
    Diagonal: [Ground],
    /// No held input that the surface trial follows.
    SurfaceIdle: [Surface, SurfaceRun],
    /// The frame's move is no walk, run, backpedal or strafe, or has no
    /// direction.
    NotTravelling: [Surface],
}

/// The states that hold in a frame.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct States(u64);

impl States {
    /// Adds this state where it holds.
    #[must_use]
    pub const fn with(self, state: State, holds: bool) -> Self {
        if holds {
            Self(self.0 | state.bit())
        } else {
            self
        }
    }

    /// The states that hold in either.
    #[must_use]
    pub const fn and(self, others: Self) -> Self {
        Self(self.0 | others.0)
    }

    /// Whether this state holds.
    #[must_use]
    pub const fn holds(self, state: State) -> bool {
        self.0 & state.bit() != 0
    }

    /// The first state that rules this physics out, or None where it may
    /// move the player.
    #[must_use]
    pub fn against(self, physics: Physics) -> Option<State> {
        State::ALL
            .iter()
            .copied()
            .find(|state| self.holds(*state) && state.rules_out().contains(&physics))
    }
}

#[cfg(test)]
mod tests;
