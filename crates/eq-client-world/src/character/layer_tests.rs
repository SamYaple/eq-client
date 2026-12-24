//! Swings over legs that run on, by the program's older controller (0x450c2f)
//! and its newer one (0x48960d).
use super::*;
use std::time::Duration;

struct Fight {
    app: App,
    root: Entity,
}

impl Fight {
    fn new(asset: CharacterAsset) -> Self {
        let mut app = crate::testing::app();
        testing::stores(app.world_mut());
        app.add_systems(Update, animate);
        let prepared = testing::prepared_from(app.world_mut(), asset);
        let root = testing::drawn(app.world_mut(), &prepared);
        app.world_mut().entity_mut(root).insert(Acting::default());
        let mut fight = Self { app, root };
        fight.frames(4, false);
        fight
    }

    fn frames(&mut self, count: usize, runs: bool) -> &mut Self {
        for _ in 0..count {
            let world = self.app.world_mut();
            if runs {
                world.get_mut::<Transform>(self.root).unwrap().translation.x += 1.0;
            }
            world
                .resource_mut::<Time>()
                .advance_by(Duration::from_millis(50));
            self.app.update();
        }
        self
    }

    /// Starts a motion, which the next frame draws.
    fn plays(&mut self, action: u16) -> &mut Self {
        let mut acting = self.app.world_mut().get_mut::<Acting>(self.root).unwrap();
        let count = acting.motion.map_or(1, |motion| motion.count + 1);
        acting.motion = Some(Motion {
            action,
            speed: 0.5,
            count,
        });
        self
    }

    fn character(&self) -> &AnimatedCharacter {
        self.app.world().get(self.root).unwrap()
    }

    /// Whether this bone is where this clip has it at this time.
    fn has(&self, bone: usize, clip: &str, at: f32) -> bool {
        let character = self.character();
        let drawn: &Transform = self.app.world().get(character.joints[bone]).unwrap();
        let there = character.asset.joints(clip, at, clip.starts_with('L'))[bone];
        drawn.to_matrix().abs_diff_eq(there, 1e-3)
    }
}

const ARM: usize = 1;
const LEG: usize = 2;

fn older() -> CharacterAsset {
    CharacterAsset::testing_animations(&["L01", "L02", "C01", "D02"]).testing_upper_body()
}

fn newer() -> CharacterAsset {
    older().testing_root_bone()
}

/// The swing lasts a second at its half speed.
#[test]
fn a_swing_at_a_run_moves_the_arms_and_the_legs_run_on() {
    for asset in [older(), newer()] {
        let mut fight = Fight::new(asset);
        fight.frames(8, true).plays(5).frames(1, true);
        assert_eq!(fight.character().clip.0, "L02");
        let start = fight.character().elapsed;
        // Still the run's: the swing fades in over a tenth of a second.
        assert!(fight.has(ARM, "L02", start));
        fight.frames(4, true);
        assert_eq!(fight.character().clip.0, "L02");
        assert!(fight.has(ARM, "C05", 0.1));
        assert!(fight.has(LEG, "L02", start + 0.2));
        // Over, the arms go back to the run where it has come to.
        fight.frames(19, true);
        assert_eq!(fight.character().arms.now, None);
        assert!(fight.has(ARM, "L02", start + 1.15));
    }
}

/// The newer controller lets the legs run until the swing is over.
#[test]
fn a_stop_during_a_swing_stands_the_older_legs_at_once() {
    for (asset, legs) in [(older(), STANDING_CLIP), (newer(), "L02")] {
        let mut fight = Fight::new(asset);
        fight.frames(8, true).plays(5).frames(2, true);
        fight.frames(16, false);
        assert_eq!(fight.character().clip.0, legs);
        assert!(fight.has(ARM, "C05", 0.425));
        fight.frames(4, false);
        assert_eq!(fight.character().clip.0, STANDING_CLIP);
        assert_eq!(fight.character().arms.now, None);
    }
}

#[test]
fn a_swing_begun_standing_lets_only_the_older_legs_go() {
    for (asset, legs) in [(older(), "L02"), (newer(), "C05")] {
        let mut fight = Fight::new(asset);
        fight.frames(8, false).plays(5).frames(4, false);
        assert_eq!(fight.character().clip.0, "C05");
        assert!(fight.has(LEG, "C05", 0.075));
        for frame in 0..6_u8 {
            fight.frames(1, true);
            // The arms go on without a break.
            let at = f32::from(frame).mul_add(0.025, 0.1);
            assert!(fight.has(ARM, "C05", at), "{legs} {frame}");
        }
        assert_eq!(fight.character().clip.0, legs);
    }
}

#[test]
fn a_kick_a_hit_and_a_model_without_an_upper_body_move_the_whole_body() {
    let whole = CharacterAsset::testing_animations(&["L01", "L02"]);
    for (asset, action, clip, over) in [
        (older(), 1, "C01", false),
        (newer(), 1, "C01", false),
        (older(), 13, "D02", false),
        (newer(), 13, "L02", true),
        (whole, 5, "C05", false),
    ] {
        let mut fight = Fight::new(asset);
        fight.frames(8, true).plays(action).frames(4, true);
        assert_eq!(fight.character().clip.0, clip, "{action}");
        assert_eq!(fight.character().arms.now.is_some(), over, "{action}");
    }
}

/// How the older controller stands goes by the last clip (0x45010d), and
/// legs that stop under a swing of the arms stand ready.
#[test]
fn a_stop_during_a_swing_stands_ready_and_one_long_after_it_relaxed() {
    let model = || CharacterAsset::testing_animations(&["L01", "L02", "P08"]).testing_upper_body();
    let mut fight = Fight::new(model());
    fight.frames(8, true).plays(5).frames(4, true);
    assert!(fight.character().over_legs);
    fight.frames(24, false);
    assert_eq!(fight.character().clip.0, STANDING_CLIP);
    // The run goes on past the swing's ten seconds and is the last clip.
    fight.plays(5).frames(405, true).frames(8, false);
    assert_eq!(fight.character().clip.0, stance::RELAXED_CLIP);
}
