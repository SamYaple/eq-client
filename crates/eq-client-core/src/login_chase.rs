//! The chase behind the login form: a character runs down a fleeing creature,
//! strikes it, and starts on another once it falls. They run about one of a few
//! picked spots, which the camera stands still before (Adam, 12-23). Only
//! positions, headings and what each does; the scene draws them. Our own idea (Adam, 12-22), not
//! the official client's.
use crate::movement::CollisionWorld;
use glam::Vec3;
use stage::Stage;
use track::{Bounds, Track};

mod cast;
mod spots;
mod stage;
#[cfg(test)]
mod tests;
mod track;

pub use cast::{CREATURES, Creature, Stranger, WEAPONS, creature, stranger, weapons_from};
pub use spots::{SPOTS, Spot, spots};

/// What an actor is seen doing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Act {
    /// Standing or running, as it moves.
    Moves,
    /// Strikes once with the weapon it holds.
    Strikes {
        /// Which blow this is, telling one from the next.
        count: u32,
    },
    /// Is hit once.
    Struck {
        /// The blow that hit it.
        count: u32,
    },
    /// Has fallen and lies there.
    Dead,
}

/// One actor, in the renderer's frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Actor {
    /// Its soles.
    pub feet: Vec3,
    /// Its turn about the up axis; 0 faces +Z, as a movement root does.
    pub yaw: f32,
    /// What it does.
    pub act: Act,
}

/// The scene at one moment.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    /// The player's character.
    pub hunter: Actor,
    /// The creature it runs down.
    pub quarry: Actor,
    /// Where the camera is.
    pub eye: Vec3,
    /// What the camera looks at.
    pub look_at: Vec3,
    /// The creature has lain long enough: the scene brings in the next one.
    pub over: bool,
}

/// The part of the window the two are drawn in, which nothing of the login
/// screen covers. Its sides are places in the picture as the camera sees it,
/// from the middle: how far right for each unit ahead.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Clear {
    left: f32,
    right: f32,
    up: f32,
}

impl Clear {
    /// The part left of `right`, a share of a window this many times as wide
    /// as it is high, seen `high` radians high.
    #[must_use]
    pub fn left_of(right: f32, wide: f32, high: f32) -> Self {
        let up = (high.clamp(0.1, 3.0) / 2.0).tan();
        let half = up * wide.clamp(0.2, 8.0);
        Self {
            left: -half,
            right: half * (2.0 * right.clamp(0.25, 1.0) - 1.0),
            // The window's top and foot stay free of both.
            up: up * 0.8,
        }
    }

    /// From its middle to its sides.
    fn half(self) -> f32 {
        (self.right - self.left) / 2.0
    }
}

impl Default for Clear {
    /// Beside the form in a window of 16:9, seen 45 degrees high.
    fn default() -> Self {
        Self::left_of(0.75, 16.0 / 9.0, std::f32::consts::FRAC_PI_4)
    }
}

/// How tall the two are drawn, in world units.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Size {
    /// The player's character's.
    pub hunter: f32,
    /// The creature's.
    pub quarry: f32,
    /// How far the creature reaches from its middle, to the side it reaches
    /// farthest.
    pub across: f32,
}

impl Size {
    /// How far the creature reaches to any side of its middle.
    fn across(self) -> f32 {
        let least = 0.4 * height(self.quarry);
        if self.across.is_finite() {
            self.across.clamp(least, 12.0)
        } else {
            least
        }
    }

    /// How far it reaches beyond what the stage has room for at its edge.
    fn beyond(self) -> f32 {
        (self.across() - stage::REACH).max(0.0)
    }

    /// How far apart the two stand as a blow lands.
    fn reach(self) -> f32 {
        1.5 + 0.35 * (height(self.hunter) + height(self.quarry))
    }
}

/// A drawn height, or a person's where a model gives none it can use.
fn height(drawn: f32) -> f32 {
    if drawn.is_finite() && drawn > 0.0 {
        drawn.clamp(1.0, 20.0)
    } else {
        6.0
    }
}

/// The hunter's run, in units a second: a little under a player's, for the
/// small ground they run about on.
const RUN: f32 = 26.5;
/// The creature's, which the hunter gains on.
const FLEE: f32 = 24.0;
/// The creature's as it bolts, and for how long.
const BOLT: (f32, f32) = (29.0, 1.2);
/// How fast each gets under way or stops, in units a second each second.
const PUSH: f32 = 60.0;
/// How fast either turns, in radians a second.
const TURN: f32 = 7.0;
/// The first creature's start ahead of the hunter.
const FIRST: f32 = 14.0;
/// How far ahead a creature that runs in is, more than a blow's reach, when
/// the hunter goes after it.
const PASSED: f32 = 7.0;
/// The path laid ahead of the creature: enough to stop on, and to smooth.
const LEAD: f32 = 10.0;
/// The path a chase needs before it starts.
const ROOM: f32 = 60.0;
/// How many beginnings of a path are tried.
const FIRST_TURNS: u64 = 8;
/// How long after its start a swing lands, and lasts.
const LANDS: f32 = 0.4;
const SWING: f32 = 1.0;
/// How long after a swing the hunter runs again, letting the creature get away.
const BREATH: f32 = 0.4;
/// How long the creature lies before the next comes.
const LIES: f32 = 3.0;
/// The longest step taken at once; a longer frame takes several.
const STEP: f32 = 1.0 / 30.0;
/// The longest frame followed; the rest of a longer one is dropped.
const LONGEST: f32 = 1.0;
/// How long a creature with nowhere to run waits before it looks again.
const LOOK_AGAIN: f32 = 0.5;

/// Where the chase stands, with the seconds since it came to that.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Phase {
    /// The creature runs in, and the hunter waits for it.
    Comes,
    /// The hunter runs after it.
    Runs(f32),
    /// Caught, both come to a stop.
    Caught(f32),
    /// The hunter swings; `true` once the blow has landed.
    Swings(f32, bool),
    /// The creature lies dead.
    Lies(f32),
}

/// One of the two, on the track.
#[derive(Clone, Copy, Debug)]
struct Runner {
    /// How far along the track, from its first point.
    at: f32,
    speed: f32,
    yaw: f32,
}

impl Runner {
    /// Runs on for a moment toward the speed `wanted`, never past `end`.
    fn run(&mut self, wanted: f32, seconds: f32, end: f32) {
        self.speed += (wanted - self.speed).clamp(-PUSH * seconds, PUSH * seconds);
        self.at = (self.at + self.speed * seconds).min(end.max(self.at));
    }

    fn face(&mut self, wanted: Option<f32>, seconds: f32) {
        if let Some(wanted) = wanted {
            let turn = track::between(self.yaw, wanted);
            let most = TURN * seconds;
            self.yaw = track::wrapped(self.yaw + turn.clamp(-most, most));
        }
    }
}

/// A chase under way. The creature lays a track over the ground, looking ahead
/// for walls, water and drops, and the hunter runs along the same track, so it
/// goes only where the creature could.
pub struct Chase {
    track: Track,
    hunter: Runner,
    quarry: Runner,
    size: Size,
    phase: Phase,
    /// Blows still to land before the creature falls.
    blows: u32,
    /// Every blow so far, which tells one from the next.
    count: u32,
    /// How long before a creature with nowhere to run looks again.
    look_again: f32,
    stage: Stage,
}

impl Chase {
    /// Starts a chase at `spot`, drawn in this part of the window; None where
    /// there is no room to run.
    #[must_use]
    pub fn new(
        ground: &CollisionWorld,
        spot: &Spot,
        seed: u64,
        size: Size,
        clear: Clear,
    ) -> Option<Self> {
        let stage = Stage::new(ground, spot, clear)?;
        let bounds = Bounds {
            ground,
            stage: &stage,
            beyond: size.beyond(),
            hunter: None,
        };
        // Some first turns lead nowhere, so another few are tried.
        let track = (0..FIRST_TURNS)
            .find_map(|again| Track::new(&bounds, seed.wrapping_add(again), ROOM))?;
        let runner = |at| {
            Some(Runner {
                at,
                speed: 0.0,
                yaw: track.yaw(at)?,
            })
        };
        Some(Self {
            blows: blows(seed),
            hunter: runner(0.0)?,
            quarry: runner(FIRST)?,
            track,
            size,
            phase: Phase::Runs(0.0),
            count: 0,
            look_again: 0.0,
            stage,
        })
    }

    /// Draws all of it in this part of the window from now on. The camera
    /// moves only where that changes, as the window's size does.
    pub fn draw_in(&mut self, clear: Clear) {
        if clear != self.stage.clear() {
            self.stage.draw_in(clear);
        }
    }

    /// Brings in the next creature, from outside the window where the ground
    /// lets it. The hunter stays where they are.
    pub fn next(&mut self, ground: &CollisionWorld, seed: u64, size: Size) {
        self.size = size;
        self.blows = blows(seed);
        self.look_again = 0.0;
        let bounds = Bounds {
            ground,
            stage: &self.stage,
            beyond: size.beyond(),
            hunter: Some(self.track.feet(self.hunter.at)),
        };
        let (at, pace);
        if let Some(start) = self.track.enter(&bounds, self.hunter.at, size.across()) {
            self.hunter.at = track::STANDS;
            self.phase = Phase::Comes;
            (at, pace) = (start, FLEE);
        } else {
            // It stands on the stage then, as far off as there is a way to.
            self.track.cut(self.hunter.at);
            let far = self.hunter.at + 2.0 * FIRST;
            self.phase = Phase::Runs(0.0);
            (at, pace) = (self.track.extend(&bounds, far + LEAD).min(far), 0.0);
        }
        self.quarry = Runner {
            at,
            speed: pace,
            yaw: self.track.creature_yaw(at).unwrap_or(self.hunter.yaw),
        };
    }

    /// Carries the chase on by `seconds`. Once [`Frame::over`], it stays so
    /// until [`Self::next`].
    pub fn step(&mut self, seconds: f32, ground: &CollisionWorld) -> Frame {
        let mut left = if seconds.is_finite() {
            seconds.clamp(0.0, LONGEST)
        } else {
            0.0
        };
        while left > 0.0 {
            let step = left.min(STEP);
            // What rounding leaves over is no step of its own.
            left = if left - step < 1e-4 { 0.0 } else { left - step };
            self.advance(step, ground);
        }
        self.frame()
    }

    fn advance(&mut self, seconds: f32, ground: &CollisionWorld) {
        self.lay(ground, seconds);
        let gap = self.quarry.at - self.hunter.at;
        let reach = self.size.reach();
        let end = self.track.end();
        // Close in, the hunter comes to a stop at its reach.
        let closing = (self.quarry.speed + 4.0 * (gap - reach)).clamp(0.0, RUN);
        let (flees, hunts);
        (self.phase, flees, hunts) = match self.phase {
            Phase::Comes => {
                let next = if gap > reach + PASSED {
                    Phase::Runs(0.0)
                } else {
                    Phase::Comes
                };
                (next, FLEE, 0.0)
            }
            Phase::Runs(since) => {
                let since = since + seconds;
                let next = if since > BOLT.1 && gap <= reach + 3.0 {
                    Phase::Caught(0.0)
                } else {
                    Phase::Runs(since)
                };
                let flees = if since < BOLT.1 { BOLT.0 } else { FLEE };
                let hunts = if since < BREATH && self.count > 0 {
                    0.0
                } else {
                    closing
                };
                (next, flees, hunts)
            }
            Phase::Caught(since) => {
                let still = self.hunter.speed.max(self.quarry.speed) < 1.0;
                let next = if still || since > 1.5 {
                    self.count += 1;
                    self.blows = self.blows.saturating_sub(1);
                    Phase::Swings(0.0, false)
                } else {
                    Phase::Caught(since + seconds)
                };
                (next, 0.0, closing)
            }
            Phase::Swings(since, _) => {
                let since = since + seconds;
                let landed = since >= LANDS;
                let next = if landed && self.blows == 0 {
                    Phase::Lies(0.0)
                } else if since >= SWING {
                    Phase::Runs(0.0)
                } else {
                    Phase::Swings(since, landed)
                };
                (next, 0.0, 0.0)
            }
            Phase::Lies(since) => (Phase::Lies(since + seconds), 0.0, 0.0),
        };
        // In time for the track's end, where no way led on.
        let braking = (2.0 * PUSH * (end - self.quarry.at).max(0.0)).sqrt();
        self.quarry.run(flees.min(braking), seconds, end);
        // Never past the creature, however it was stopped.
        self.hunter.run(
            hunts,
            seconds,
            end.min((self.quarry.at - reach).max(self.hunter.at)),
        );
        if !matches!(self.phase, Phase::Lies(_)) {
            let yaw = self.track.creature_yaw(self.quarry.at);
            self.quarry.face(yaw, seconds);
        }
        let (hunter, quarry) = self.feet();
        let near = self.quarry.at - self.hunter.at < 2.0 * reach;
        let ahead = near
            .then(|| track::toward(hunter, quarry))
            .flatten()
            .or_else(|| self.track.yaw(self.hunter.at));
        self.hunter.face(ahead, seconds);
        let passed = self.track.forget(self.hunter.at);
        self.hunter.at -= passed;
        self.quarry.at -= passed;
    }

    /// Lays the track on ahead of the creature.
    fn lay(&mut self, ground: &CollisionWorld, seconds: f32) {
        self.look_again = (self.look_again - seconds).max(0.0);
        let wanted = self.quarry.at + LEAD;
        let bounds = Bounds {
            ground,
            stage: &self.stage,
            beyond: self.size.beyond(),
            hunter: Some(self.track.feet(self.hunter.at)),
        };
        if self.look_again == 0.0 && self.track.extend(&bounds, wanted) < wanted {
            // What was laid leads nowhere: another way from nearer the creature.
            if !matches!(self.phase, Phase::Comes) {
                self.track.cut(self.quarry.at);
            }
            self.look_again = LOOK_AGAIN;
        }
    }

    fn feet(&self) -> (Vec3, Vec3) {
        (
            self.track.feet(self.hunter.at),
            self.track.creature(self.quarry.at),
        )
    }

    fn frame(&self) -> Frame {
        let (hunter, quarry) = self.feet();
        let count = self.count;
        // The swing that kills is still seen to its end.
        let (strikes, act) = match self.phase {
            Phase::Comes | Phase::Caught(_) | Phase::Runs(_) => (false, Act::Moves),
            Phase::Swings(_, landed) => {
                let act = if landed {
                    Act::Struck { count }
                } else {
                    Act::Moves
                };
                (true, act)
            }
            Phase::Lies(since) => (since < SWING - LANDS, Act::Dead),
        };
        let (eye, look_at) = self.stage.camera();
        Frame {
            hunter: Actor {
                feet: hunter,
                yaw: self.hunter.yaw,
                act: if strikes {
                    Act::Strikes { count }
                } else {
                    Act::Moves
                },
            },
            quarry: Actor {
                feet: quarry,
                yaw: self.quarry.yaw,
                act,
            },
            eye,
            look_at,
            over: matches!(self.phase, Phase::Lies(since) if since >= LIES),
        }
    }
}

/// How many blows this creature takes: two or three.
fn blows(seed: u64) -> u32 {
    if cast::Dice::new(seed).below(2) == 0 {
        2
    } else {
        3
    }
}
