//! The movement keys as plain values: which commands a key is bound to and
//! whether it is down, with no key codes and no engine types.
//!
//! The renderer builds a [`Keyboard`] once a frame from the keys and the key
//! table. Movement then asks it the same questions it asked the engine's
//! keyboard: whether a command's key is held, which keys were freshly
//! pressed, and what a short tap leaves held for the next sample.

/// A command a movement key gives.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Act {
    /// Moves along the character's heading.
    Forward,
    /// Backs up along the character's heading.
    Back,
    /// Steps to the character's left.
    StrafeLeft,
    /// Steps to the character's right.
    StrafeRight,
    /// Moves along the camera's heading.
    CameraForward,
    /// Moves against the camera's heading.
    CameraBack,
    /// Moves to the camera's left.
    CameraLeft,
    /// Moves to the camera's right.
    CameraRight,
    /// Turns the character left.
    TurnLeft,
    /// Turns the character right.
    TurnRight,
    /// Jumps, or rises while flying or swimming.
    Jump,
    /// Ducks, or sinks while flying or swimming.
    Duck,
    /// Switches between walking and running.
    Walk,
    /// Switches autorun on or off.
    Autorun,
}

impl Act {
    /// Every movement command.
    pub const ALL: [Self; 14] = [
        Self::Forward,
        Self::Back,
        Self::StrafeLeft,
        Self::StrafeRight,
        Self::CameraForward,
        Self::CameraBack,
        Self::CameraLeft,
        Self::CameraRight,
        Self::TurnLeft,
        Self::TurnRight,
        Self::Jump,
        Self::Duck,
        Self::Walk,
        Self::Autorun,
    ];

    /// The commands that move or turn the player, whose short taps are kept
    /// until the next movement sample.
    pub const MOVING: ActSet = ActSet::of(&[
        Self::Forward,
        Self::Back,
        Self::StrafeLeft,
        Self::StrafeRight,
        Self::CameraForward,
        Self::CameraBack,
        Self::CameraLeft,
        Self::CameraRight,
        Self::TurnLeft,
        Self::TurnRight,
    ]);

    /// The commands that run the player: ahead, back, or the camera's ways.
    pub const RUNNING: ActSet = ActSet::of(&[
        Self::Forward,
        Self::Back,
        Self::CameraForward,
        Self::CameraBack,
        Self::CameraLeft,
        Self::CameraRight,
    ]);

    /// The commands that turn the player.
    pub const TURNING: ActSet = ActSet::of(&[Self::TurnLeft, Self::TurnRight]);

    /// The commands that sidestep.
    pub const STRAFING: ActSet = ActSet::of(&[Self::StrafeLeft, Self::StrafeRight]);

    const fn bit(self) -> u16 {
        1 << self as u16
    }
}

/// A set of movement commands.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct ActSet(u16);

impl ActSet {
    /// No commands.
    pub const NONE: Self = Self(0);

    /// These commands.
    #[must_use]
    pub const fn of(acts: &[Act]) -> Self {
        let mut bits = 0;
        let mut index = 0;
        while index < acts.len() {
            bits |= acts[index].bit();
            index += 1;
        }
        Self(bits)
    }

    /// Whether the command is in the set.
    #[must_use]
    pub const fn contains(self, act: Act) -> bool {
        self.0 & act.bit() != 0
    }

    /// Whether the set has no commands.
    #[must_use]
    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// Whether the two sets share a command.
    #[must_use]
    pub const fn intersects(self, other: Self) -> bool {
        self.0 & other.0 != 0
    }

    /// Both sets' commands.
    #[must_use]
    pub const fn with(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    /// This set's commands that the other has too.
    #[must_use]
    pub const fn among(self, other: Self) -> Self {
        Self(self.0 & other.0)
    }

    /// This set's commands that the other has not.
    #[must_use]
    pub const fn without(self, other: Self) -> Self {
        Self(self.0 & !other.0)
    }

    /// Adds a command.
    pub const fn insert(&mut self, act: Act) {
        self.0 |= act.bit();
    }
}

/// One key that is bound to at least one movement command.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Key {
    /// Every movement command the key is bound to, whatever its modifiers.
    pub acts: ActSet,
    /// The key is down.
    pub pressed: bool,
    /// The key went down since the last frame. A key pressed and let go
    /// between two frames is fresh without being down.
    pub fresh: bool,
}

/// The keys bound to movement commands, as one frame sees them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Keyboard(Vec<Key>);

impl Keyboard {
    /// A keyboard of these keys.
    pub fn new(keys: impl IntoIterator<Item = Key>) -> Self {
        Self(keys.into_iter().collect())
    }

    /// Whether one of the command's keys is down, whatever is held with it.
    #[must_use]
    pub fn held(&self, act: Act) -> bool {
        self.0
            .iter()
            .any(|key| key.pressed && key.acts.contains(act))
    }

    /// What movement reads as held: these keys, or the commands a script
    /// holds itself.
    #[must_use]
    pub const fn holding(&self, scripted: ActSet) -> Holding<'_> {
        Holding {
            keys: self,
            scripted,
        }
    }

    /// Forgets which keys are fresh. The keys that are down stay down.
    pub fn clear(&mut self) {
        for key in &mut self.0 {
            key.fresh = false;
        }
    }

    /// Lets every key go.
    pub fn reset_all(&mut self) {
        for key in &mut self.0 {
            key.pressed = false;
            key.fresh = false;
        }
    }

    /// Presses the keys bound to exactly these commands. A key that was not
    /// down becomes fresh. Where the table no longer has such a key, the
    /// commands are held as if it did.
    pub fn press(&mut self, acts: ActSet) {
        let mut found = false;
        for key in self.0.iter_mut().filter(|key| key.acts == acts) {
            found = true;
            key.fresh |= !key.pressed;
            key.pressed = true;
        }
        if !found {
            self.0.push(Key {
                acts,
                pressed: true,
                fresh: true,
            });
        }
    }

    /// Holds each of these commands with no key of its own and no fresh
    /// press, so it reads as a key that has been down for a while.
    pub fn carry(&mut self, acts: ActSet) {
        for act in Act::ALL {
            if acts.contains(act) && !self.held(act) {
                self.0.push(Key {
                    acts: ActSet::of(&[act]),
                    pressed: true,
                    fresh: false,
                });
            }
        }
    }

    /// Lets go the keys bound to exactly these commands. One pressed since
    /// the last frame stays fresh.
    pub fn release(&mut self, acts: ActSet) {
        for key in self.0.iter_mut().filter(|key| key.acts == acts) {
            key.pressed = false;
        }
    }

    /// The freshly pressed keys bound to any of these commands, each by all
    /// the commands it is bound to.
    pub fn fresh(&self, acts: ActSet) -> impl Iterator<Item = ActSet> + '_ {
        self.0
            .iter()
            .filter(move |key| key.fresh && key.acts.intersects(acts))
            .map(|key| key.acts)
    }

    /// Whether a key bound to any of these commands was pressed and let go
    /// between two frames.
    #[must_use]
    pub fn tapped(&self, acts: ActSet) -> bool {
        self.0
            .iter()
            .any(|key| key.fresh && !key.pressed && key.acts.intersects(acts))
    }

    /// These keys with every fresh moving key down, so a tap that began and
    /// ended between two frames still counts for one sample.
    #[must_use]
    pub fn sampled(&self) -> Self {
        let mut sampled = self.clone();
        for key in &mut sampled.0 {
            if key.fresh && key.acts.intersects(Act::MOVING) {
                key.pressed = true;
            }
        }
        sampled
    }
}

/// The movement commands held this frame: a command is held when one of its
/// keys is, whatever is held with it, or when a script holds the command
/// itself. A script's moving steps act here, on the commands, never on a
/// key, so they move the same under every key table.
#[derive(Clone, Copy)]
pub struct Holding<'a> {
    keys: &'a Keyboard,
    scripted: ActSet,
}

impl Holding<'_> {
    /// Whether the command is held, by a key or by a script.
    #[must_use]
    pub fn held(&self, act: Act) -> bool {
        self.keys.held(act) || self.scripted.contains(act)
    }

    /// -1, 0 or 1 as the negative or positive command is held, or both or
    /// neither.
    #[must_use]
    pub fn axis(&self, negative: Act, positive: Act) -> f32 {
        f32::from(self.held(positive)) - f32::from(self.held(negative))
    }

    /// Whether any command that moves the character is held: callers give
    /// native keys only after text ownership, or a script's own commands.
    #[must_use]
    pub fn requested(&self) -> bool {
        Act::ALL.into_iter().any(|act| self.held(act))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn key(acts: &[Act], pressed: bool, fresh: bool) -> Key {
        Key {
            acts: ActSet::of(acts),
            pressed,
            fresh,
        }
    }

    #[test]
    fn a_command_is_held_by_any_of_its_keys_or_by_a_script() {
        let keys = Keyboard::new([
            key(&[Act::Forward], false, false),
            key(&[Act::Forward, Act::CameraForward], true, false),
            key(&[Act::Back], false, true),
        ]);
        assert!(keys.held(Act::Forward));
        assert!(keys.held(Act::CameraForward));
        assert!(!keys.held(Act::Back), "a fresh key that is up is not held");
        let held = keys.holding(ActSet::of(&[Act::TurnLeft]));
        assert!(held.held(Act::TurnLeft));
        assert!(!held.held(Act::TurnRight));
        assert!((held.axis(Act::Back, Act::Forward) - 1.0).abs() < f32::EPSILON);
        assert!(held.requested());
        assert!(!Keyboard::default().holding(ActSet::NONE).requested());
    }

    #[test]
    fn a_tap_between_frames_is_held_for_one_sample_only_for_moving_keys() {
        let keys = Keyboard::new([
            key(&[Act::StrafeLeft], false, true),
            key(&[Act::Jump], false, true),
        ]);
        assert!(keys.tapped(Act::MOVING));
        assert!(keys.tapped(ActSet::of(&[Act::Jump])));
        assert!(!keys.tapped(ActSet::of(&[Act::Duck])));
        let sampled = keys.sampled();
        assert!(sampled.held(Act::StrafeLeft));
        assert!(!sampled.held(Act::Jump));
        let mut cleared = keys.clone();
        cleared.clear();
        assert!(!cleared.sampled().held(Act::StrafeLeft));
    }

    #[test]
    fn releasing_lets_go_exactly_the_keys_of_those_commands() {
        let both = ActSet::of(&[Act::Forward, Act::CameraForward]);
        let mut keys = Keyboard::new([
            key(&[Act::Forward], true, false),
            key(&[Act::Forward, Act::CameraForward], true, false),
            key(&[Act::Back], true, true),
        ]);
        keys.release(ActSet::of(&[Act::Forward]));
        assert!(keys.held(Act::CameraForward), "the other key is still down");
        keys.release(both);
        assert!(!keys.held(Act::Forward) && !keys.held(Act::CameraForward));
        assert!(keys.held(Act::Back));
        keys.release(ActSet::of(&[Act::Back]));
        assert!(!keys.held(Act::Back));
        assert!(
            keys.tapped(ActSet::of(&[Act::Back])),
            "a press since the last frame still counts"
        );
    }

    #[test]
    fn a_carried_command_is_held_and_is_no_fresh_press() {
        let mut keys = Keyboard::new([key(&[Act::Back], true, true)]);
        keys.carry(ActSet::of(&[Act::Back, Act::StrafeLeft]));
        assert!(keys.held(Act::Back) && keys.held(Act::StrafeLeft));
        assert!(!keys.held(Act::Forward));
        assert_eq!(
            keys.fresh(Act::MOVING).collect::<Vec<_>>(),
            [ActSet::of(&[Act::Back])]
        );
    }

    #[test]
    fn every_moving_command_runs_turns_or_strafes() {
        assert_eq!(
            Act::RUNNING.with(Act::TURNING).with(Act::STRAFING),
            Act::MOVING
        );
    }

    #[test]
    fn pressing_marks_a_key_fresh_only_when_it_was_up() {
        let mut keys = Keyboard::new([
            key(&[Act::Forward], true, false),
            key(&[Act::Back], false, false),
        ]);
        keys.press(ActSet::of(&[Act::Forward]));
        keys.press(ActSet::of(&[Act::Back]));
        keys.press(ActSet::of(&[Act::Duck]));
        assert_eq!(
            keys.fresh(ActSet::of(&Act::ALL)).collect::<Vec<_>>(),
            [ActSet::of(&[Act::Back]), ActSet::of(&[Act::Duck])]
        );
        assert!(
            keys.held(Act::Duck),
            "an unbound tap still holds its commands"
        );
        keys.reset_all();
        assert!(!keys.holding(ActSet::NONE).requested());
        assert_eq!(keys.fresh(ActSet::of(&Act::ALL)).count(), 0);
    }
}
