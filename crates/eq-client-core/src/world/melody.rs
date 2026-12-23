//! A Bard's melody list, `/melody` (Titanium eqgame.exe 0x472156, read
//! R49-33 c): the gems it plays in turn, one step at each of the player's
//! own gem refreshes. The host makes the presses; this keeps the list.
//!
//! It also keeps a song broken off for an item's click
//! ([`crate::qol::Fix::UseItemsWhileSinging`]): the song stops, the item is
//! used, and the melody's next step is that song again. The list and a lone
//! song resume by that one step, so nothing else presses a gem by itself.

use super::ClientWorld;
use crate::{Capability, PostureState, inventory::InventorySlot};
use std::time::{Duration, Instant};

/// The highest gem `/melody` takes. The program reads 1 to 9; this client
/// and the session have 8 gems, so a 9 is passed over (labelled).
const LAST_GEM: u8 = 8;

/// How long after an item's cast ends its song is pressed again. `EQEmu`
/// refuses a cast for the first 10 ms after another ends (`delaytimer`,
/// spells.cpp), which a press made at once can meet on a fast link.
const SING_AGAIN_AFTER: Duration = Duration::from_millis(100);

/// The longest a song broken off for an item may take to stop. The session
/// says that it stopped as it sends the stop, whatever the server answers.
const STOP_LIMIT: Duration = Duration::from_secs(5);

/// The gems a melody plays, in order, and where it is.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Melody {
    /// Gem indexes (0 to 7), in the order typed.
    gems: Vec<u8>,
    /// The index into `gems` the next step presses.
    next: usize,
    /// The initial press or a step earned by a gem refresh.
    due: bool,
    /// The last gem pressed, which any song sung from a gem came from.
    pressed: Option<PressedGem>,
    /// The song broken off for an item, until it is pressed again.
    broken: Option<BrokenSong>,
}

/// A gem as it was pressed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PressedGem {
    /// The gem's index, from 0.
    pub gem: u8,
    /// The spell it held.
    pub spell: u32,
    /// The target chosen as it was pressed.
    pub target: Option<u16>,
}

/// A press the melody owes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MelodyStep {
    /// The list's next gem, at the current target as any press.
    Next(u8),
    /// The song an item broke off, at the target it had.
    Again(PressedGem),
}

/// An item the player clicked while singing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SongBreakItem {
    /// Where the item is.
    pub slot: InventorySlot,
    /// The item's number, so another put there meanwhile isn't used.
    pub item: u32,
    /// The target chosen at the click.
    pub target: Option<u16>,
}

/// A song broken off for an item.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct BrokenSong {
    song: PressedGem,
    /// The player's posture at the click; changing it lets the song go.
    posture: PostureState,
    part: BreakPart,
}

/// How far a song break is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BreakPart {
    /// The stop is on its way; the item waits for it.
    Stopping { item: SongBreakItem, since: Instant },
    /// The item is being used.
    Using,
    /// The item's use ended then, however it ended.
    Used(Instant),
}

impl Melody {
    /// The gems the melody plays, as indexes from 0, in order.
    #[must_use]
    pub fn gems(&self) -> &[u8] {
        &self.gems
    }

    /// Whether a step is owed.
    #[must_use]
    pub const fn due(&self) -> bool {
        self.due
    }

    /// Whether a song is broken off for an item, until it is pressed again.
    #[must_use]
    pub const fn broken_off(&self) -> bool {
        self.broken.is_some()
    }

    /// A refresh of the player's own gem (`OP_MemorizeSpell` kind 3): with
    /// a list, the next step is owed. A missed note or interrupt alone
    /// leaves the list waiting for a refresh, without any timed retry.
    ///
    /// While a song is broken off, a refresh still on its way for it earns
    /// nothing: the song itself is the step owed.
    pub(super) fn refreshed(&mut self) {
        self.due = !self.gems.is_empty() && self.broken.is_none();
    }

    /// Lets go of a song broken off for an item, so it isn't sung again.
    pub(super) fn forget_broken_song(&mut self) {
        self.broken = None;
    }

    /// Stops the list and any song broken off. The last press stays known:
    /// it tells what is sung, not what to sing.
    fn clear(&mut self) {
        *self = Self {
            pressed: self.pressed,
            ..Self::default()
        };
    }
}

/// The gems a `/melody` line names, as indexes from 0: every number from 1
/// to 8 in the text, in order (0x472156 takes gems 1 to 9). How the program
/// splits the text into numbers is not in the read; any run of digits is
/// one here (inferred).
#[must_use]
pub fn melody_gems(words: &str) -> Vec<u8> {
    words
        .split(|c: char| !c.is_ascii_digit())
        .filter_map(|number| number.parse::<u8>().ok())
        .filter(|gem| (1..=LAST_GEM).contains(gem))
        .map(|gem| gem - 1)
        .collect()
}

impl ClientWorld {
    /// Starts a melody of `gems` (indexes from 0) in place of any before,
    /// and gives the first gem for the host to press at once; none for an
    /// empty list, which only clears.
    pub fn start_melody(&mut self, gems: Vec<u8>) -> Option<u8> {
        let melody = &mut self.casting.melody;
        melody.clear();
        melody.due = !gems.is_empty();
        melody.gems = gems;
        // The first press cycles too, including a list of just one gem.
        self.take_list_step()
    }

    /// Cancels the list, any owed step and any song broken off for an item,
    /// on a new melody, an explicit song stop or a manual gem press, even
    /// while silent.
    pub fn clear_melody(&mut self) {
        self.casting.melody.clear();
    }

    /// The press the melody owes, taken once: the song an item broke off,
    /// once the item is done with, else the list's next gem. The list then
    /// moves on, cycling. A press the host refuses keeps no place: the
    /// next refresh plays the gem after it.
    pub fn take_melody_step(&mut self, now: Instant) -> Option<MelodyStep> {
        self.follow_broken_song(now);
        let Some(broken) = self.casting.melody.broken else {
            return self.take_list_step().map(MelodyStep::Next);
        };
        let BreakPart::Used(ended) = broken.part else {
            return None;
        };
        if now.saturating_duration_since(ended) < SING_AGAIN_AFTER {
            return None;
        }
        self.casting.melody.broken = None;
        if !self.gem_holds(broken.song) {
            self.pass_over_broken_song();
            return self.take_list_step().map(MelodyStep::Next);
        }
        Some(MelodyStep::Again(broken.song))
    }

    fn take_list_step(&mut self) -> Option<u8> {
        let melody = &mut self.casting.melody;
        if !std::mem::take(&mut melody.due) {
            return None;
        }
        let gem = *melody.gems.get(melody.next)?;
        melody.next = (melody.next + 1) % melody.gems.len();
        Some(gem)
    }

    /// Owes the list's next gem, where a list plays: the song an item broke
    /// off couldn't be sung again, and no refresh will come for it.
    pub fn pass_over_broken_song(&mut self) {
        self.casting.melody.refreshed();
    }

    /// Notes a gem press sent, other than a forget. Whether it cast or
    /// stopped a song is the session's to decide: a stop sent just before
    /// it makes it cast while the song still shows as sung here. One that
    /// only stopped a song names a song nobody sings, which
    /// [`Self::song_to_break`] passes over.
    pub fn pressed_gem(&mut self, gem: PressedGem) {
        self.casting.melody.pressed = Some(gem);
    }

    /// Whether the gem still holds the song pressed there.
    fn gem_holds(&self, song: PressedGem) -> bool {
        self.gem(usize::from(song.gem)) == Some(song.spell)
    }

    /// The song sung now, where breaking it off for an item can bring it
    /// back: one from a gem that still holds it, with no other cast under
    /// way and no stop for an item sent, and the player on their feet.
    #[must_use]
    pub fn song_to_break(&self) -> Option<PressedGem> {
        let song = self.casting.melody.pressed?;
        let playing = self.casting.singing == Some(song.spell) && self.gem_holds(song);
        let on_foot = matches!(
            self.own_posture(),
            PostureState::Standing | PostureState::Ducking
        );
        (playing
            && on_foot
            && !self.casting.melody.broken_off()
            && !self.casting.holds_actions()
            && self.can(Capability::Melody))
        .then_some(song)
    }

    /// The player's posture; standing until one is reported.
    fn own_posture(&self) -> PostureState {
        self.player()
            .and_then(|player| self.posture(player.spawn_id))
            .unwrap_or(PostureState::Standing)
    }

    /// Breaks off the song sung now for an item, which waits for the stop
    /// the host sends. Does nothing without a song to break off.
    pub fn break_song(&mut self, item: SongBreakItem, now: Instant) {
        let Some(song) = self.song_to_break() else {
            return;
        };
        let posture = self.own_posture();
        let melody = &mut self.casting.melody;
        // A step owed after this song waits for it to be sung again.
        melody.due = false;
        melody.broken = Some(BrokenSong {
            song,
            posture,
            part: BreakPart::Stopping { item, since: now },
        });
    }

    /// The item a song was broken off for, taken once the song has stopped.
    /// The host then uses it at once, by the way any click goes.
    pub fn take_song_break_item(&mut self, now: Instant) -> Option<SongBreakItem> {
        self.follow_broken_song(now);
        if self.casting.holds_item_use() {
            return None;
        }
        let broken = self.casting.melody.broken.as_mut()?;
        let BreakPart::Stopping { item, .. } = broken.part else {
            return None;
        };
        broken.part = BreakPart::Using;
        self.inventory()
            .items()
            .get(&item.slot)
            .is_some_and(|held| held.details.id == item.item)
            .then_some(item)
    }

    /// Follows a song break: the item's use ends when nothing holds another
    /// back, however it ended. The song is let go when the player changes
    /// posture, or when it never stopped.
    fn follow_broken_song(&mut self, now: Instant) {
        let Some(mut broken) = self.casting.melody.broken else {
            return;
        };
        let posture = self.own_posture();
        let held = self.casting.holds_item_use();
        match broken.part {
            BreakPart::Stopping { since, .. } => {
                if now.saturating_duration_since(since) >= STOP_LIMIT {
                    self.casting.melody.broken = None;
                    return;
                }
            }
            BreakPart::Using if !held => broken.part = BreakPart::Used(now),
            // Another item used right after the first.
            BreakPart::Used(_) if held => broken.part = BreakPart::Using,
            BreakPart::Using | BreakPart::Used(_) => {}
        }
        self.casting.melody.broken = (posture == broken.posture).then_some(broken);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn step(world: &mut ClientWorld) -> Option<u8> {
        world
            .take_melody_step(Instant::now())
            .map(|step| match step {
                MelodyStep::Next(gem) => gem,
                MelodyStep::Again(_) => panic!("no song was broken off"),
            })
    }

    #[test]
    fn a_melody_line_names_gems_one_to_eight_in_order() {
        assert_eq!(melody_gems("1 3 2"), [0, 2, 1]);
        assert_eq!(melody_gems("1,3, 2"), [0, 2, 1]);
        // 0, 9 and 13 aren't this client's gems.
        assert_eq!(melody_gems("0 9 13 8"), [7]);
        assert_eq!(melody_gems(""), Vec::<u8>::new());
    }

    #[test]
    fn each_refresh_owes_one_step_and_the_list_cycles() {
        let mut world = ClientWorld::default();
        assert_eq!(world.start_melody(vec![0, 2, 1]), Some(0));
        assert_eq!(step(&mut world), None);
        let mut played = Vec::new();
        for _ in 0..4 {
            world.casting.melody.refreshed();
            played.push(step(&mut world).unwrap());
            assert_eq!(step(&mut world), None);
        }
        assert_eq!(played, [2, 1, 0, 2]);
        world.clear_melody();
        world.casting.melody.refreshed();
        assert_eq!(step(&mut world), None);
        assert_eq!(world.start_melody(Vec::new()), None);
        world.casting.melody.refreshed();
        assert!(!world.casting().melody.due());
    }

    #[test]
    fn a_single_gem_cycles_once_per_refresh() {
        let mut world = ClientWorld::default();
        assert_eq!(world.start_melody(vec![2]), Some(2));
        assert_eq!(step(&mut world), None);
        for _ in 0..3 {
            world.casting.melody.refreshed();
            assert_eq!(step(&mut world), Some(2));
            assert_eq!(step(&mut world), None);
        }
    }

    /// A player on their feet with songs 73, 74 and 75 in gems 1 to 3,
    /// singing the first at spawn 40.
    fn singer() -> ClientWorld {
        let mut world = crate::world::tests::admitted();
        world.capabilities.push(Capability::Melody);
        world.player.as_mut().unwrap().memorized_spells[..3].copy_from_slice(&[
            Some(73),
            Some(74),
            Some(75),
        ]);
        world.pressed_gem(song(0, 40));
        world.casting.singing = Some(73);
        world
    }

    fn song(gem: u8, target: u16) -> PressedGem {
        PressedGem {
            gem,
            spell: 73 + u32::from(gem),
            target: Some(target),
        }
    }

    const ITEM: SongBreakItem = SongBreakItem {
        slot: InventorySlot(23),
        item: 1,
        target: None,
    };

    #[test]
    fn a_press_made_while_the_last_song_still_shows_is_the_next_song_sung() {
        let mut world = singer();
        assert_eq!(world.song_to_break(), Some(song(0, 40)));
        // The stop and the next press go before the session answers either.
        world.pressed_gem(song(2, 41));
        assert_eq!(world.song_to_break(), None);
        world.casting.singing = Some(75);
        assert_eq!(world.song_to_break(), Some(song(2, 41)));
        // The same gem again, at another target.
        world.pressed_gem(song(2, 40));
        assert_eq!(world.song_to_break(), Some(song(2, 40)));
        // Any other song sung, such as an item's, came from no press.
        world.casting.singing = Some(99);
        assert_eq!(world.song_to_break(), None);
    }

    #[test]
    fn a_broken_song_is_the_step_owed_once_the_item_is_done_with() {
        let mut world = singer();
        world.casting.melody.gems = vec![0, 2];
        world.casting.melody.next = 1;
        let mut now = Instant::now();
        world.break_song(ITEM, now);
        assert_eq!(world.song_to_break(), None, "one break at a time");
        world.casting.melody.refreshed();
        assert_eq!(world.take_melody_step(now), None);
        assert_eq!(world.take_song_break_item(now), None);
        assert!(world.casting.melody.broken_off(), "the song still plays");
        // No such item is held any more; the song comes back all the same.
        world.casting.singing = None;
        assert_eq!(world.take_song_break_item(now), None);
        assert_eq!(world.take_melody_step(now), None);
        now += SING_AGAIN_AFTER;
        assert_eq!(
            world.take_melody_step(now),
            Some(MelodyStep::Again(song(0, 40)))
        );
        assert_eq!(world.take_melody_step(now), None);
        // The list goes on from the song's own refresh.
        world.casting.melody.refreshed();
        assert_eq!(world.take_melody_step(now), Some(MelodyStep::Next(2)));
    }

    #[test]
    fn a_broken_song_is_sung_again_only_from_a_gem_that_still_holds_it() {
        for (gems, step) in [(vec![0, 2], Some(MelodyStep::Next(2))), (vec![], None)] {
            let mut world = singer();
            world.casting.melody.next = usize::from(!gems.is_empty());
            world.casting.melody.gems = gems;
            let now = Instant::now();
            world.break_song(ITEM, now);
            world.casting.singing = None;
            assert_eq!(world.take_song_break_item(now), None);
            assert_eq!(world.take_melody_step(now), None);
            world.player.as_mut().unwrap().memorized_spells[0] = Some(74);
            assert_eq!(world.take_melody_step(now + SING_AGAIN_AFTER), step);
            assert!(!world.casting.melody.broken_off());
        }
    }

    #[test]
    fn a_song_that_never_stops_is_let_go() {
        let mut world = singer();
        let now = Instant::now();
        world.break_song(ITEM, now);
        assert_eq!(world.take_song_break_item(now + STOP_LIMIT), None);
        assert!(!world.casting.melody.broken_off());
    }
}
