//! How a character stands after what it did last, and the idle moves that
//! relax it (0x44fa8f, 0x45010d).
use super::remote_tests::{frame, scene_with_asset, update};
use super::stance::{Calm, RELAXED_CLIP, idle_move, idle_speed};
use super::*;
use eq_client_core::{GameDialect, SpawnKind, WorldEvent, combat::Animation};
use eq_client_state::online::testing as session;
use std::time::Instant;

const RUNNING: f32 = 1.4;

fn model() -> CharacterAsset {
    CharacterAsset::testing_animations(&["L01", "L02", "P02", "P08", "O01", "O02", "D02", "T04"])
}

struct Fighter {
    app: App,
    root: Entity,
    now: Instant,
}

impl Fighter {
    fn new(asset: CharacterAsset) -> Self {
        let (app, root, now) = scene_with_asset(GameDialect::Titanium, SpawnKind::Player, asset);
        let mut fighter = Self { app, root, now };
        fighter.seconds(0.5);
        fighter
    }

    fn clip(&self) -> &'static str {
        testing::clip(self.app.world(), self.root)
    }

    /// Lets this much time pass, a tenth of a second a frame, and says which
    /// clips showed.
    fn seconds(&mut self, seconds: f32) -> Vec<&'static str> {
        let mut shown = vec![self.clip()];
        let mut left = seconds;
        while left > 0.05 {
            frame(&mut self.app);
            left -= 0.1;
            if shown.last() != Some(&self.clip()) {
                shown.push(self.clip());
            }
        }
        shown
    }

    fn plays(&mut self, action: u16) -> &mut Self {
        session::news(
            &mut self
                .app
                .world_mut()
                .resource_mut::<crate::online::OnlineState>(),
            [WorldEvent::Animation(Animation {
                spawn_id: 5,
                action,
                speed: 1.0,
            })],
        );
        self
    }

    fn moves(&mut self, forward: f32) {
        update(&mut self.app, self.now, [forward * 10.0, 0.0, 0.0], forward);
    }

    fn attacks(&mut self, on: bool) {
        self.app
            .world_mut()
            .resource_mut::<crate::online::OnlineState>()
            .world
            .attack_sent(on);
    }

    /// Waits for the first frame of an idle move: it comes on one beat in
    /// four.
    fn waits_for_an_idle_move(&mut self) {
        for _ in 0..20_000 {
            if self.clip() == "O01" {
                return;
            }
            self.seconds(0.1);
        }
        panic!("no idle move in 400 beats");
    }

    fn relaxes(&mut self) {
        self.waits_for_an_idle_move();
        self.seconds(3.0);
        assert_eq!(self.clip(), RELAXED_CLIP);
    }
}

#[test]
fn a_character_stands_by_the_clip_it_showed_last() {
    let all = |_: &str| true;
    let stance_after = |clip, has: fn(&str) -> bool| Calm::default().stance_after(clip, has);
    for clip in [
        "C01", "C11", "D01", "D05", "L01", "P01", "P03", "T04", "T06", "T09",
    ] {
        assert_eq!(stance_after(clip, all), (STANDING_CLIP, false), "{clip}");
    }
    for clip in [
        "L02", "L03", "L05", "L06", "L08", "L09", "O01", "O02", "P02", "P05", "P06", "P08", "S01",
        "S28", "T01", "T03",
    ] {
        assert_eq!(stance_after(clip, all), (RELAXED_CLIP, false), "{clip}");
        // A model without the relaxed stance has the one.
        assert_eq!(
            stance_after(clip, |clip| clip != RELAXED_CLIP),
            (STANDING_CLIP, false),
            "{clip}"
        );
    }
}

#[test]
fn an_idle_move_may_come_every_five_seconds_of_standing_still() {
    let mut calm = Calm::default();
    let mut due = |seconds: f32, moving, held| calm.follow(seconds, moving, held, false);
    assert!(!due(5.0, false, false));
    assert!(due(0.1, false, false));
    assert!(!due(5.0, false, false));
    // Moving starts it over.
    assert!(!due(0.1, true, false));
    assert!(!due(4.9, false, false));
    // Ducking and turning only put it off.
    assert!(!due(3.0, false, true));
    assert!(due(0.1, false, false));
}

#[test]
fn an_idle_move_comes_one_time_in_four_and_a_pets_one_in_a_hundred() {
    let all = |_: &str| true;
    let moves = |stance, pet| {
        (1..=100)
            .filter(|roll| idle_move(stance, pet, *roll, all).is_some())
            .count()
    };
    assert_eq!((moves("P01", false), moves("P01", true)), (25, 1));
    // Each stance has its own, and only the two stances have any.
    assert_eq!(idle_move("P01", false, 76, all), Some(26));
    assert_eq!(idle_move("P08", false, 76, all), Some(72));
    for clip in ["P02", "L01", "C05", "O01"] {
        assert_eq!(idle_move(clip, false, 100, all), None, "{clip}");
    }
    // What a model lacks.
    assert_eq!(idle_move("P08", false, 100, |clip| clip == "O01"), Some(26));
    assert_eq!(idle_move("P01", false, 100, |clip| clip == "O02"), None);
}

#[test]
fn a_swing_leaves_the_ready_stance_until_an_idle_move() {
    let mut fighter = Fighter::new(model());
    fighter.relaxes();
    // The next swing makes it ready again, and it stays so between swings.
    for _ in 0..3 {
        fighter.plays(5);
        assert_eq!(fighter.seconds(2.0).last(), Some(&STANDING_CLIP));
    }
    fighter.relaxes();
    // So does a blow it takes.
    fighter.plays(13);
    assert_eq!(fighter.seconds(3.0).last(), Some(&STANDING_CLIP));
}

#[test]
fn no_one_makes_an_idle_move_while_the_player_attacks() {
    let mut fighter = Fighter::new(model());
    fighter.attacks(true);
    assert_eq!(fighter.seconds(600.0), [STANDING_CLIP]);
    fighter.attacks(false);
    fighter.relaxes();
}

#[test]
fn a_run_relaxes_and_a_walk_makes_ready() {
    let mut fighter = Fighter::new(model());
    for (forward, clip, stance) in [
        (RUNNING, "L02", RELAXED_CLIP),
        (0.7, "L01", STANDING_CLIP),
        (RUNNING, "L02", RELAXED_CLIP),
    ] {
        fighter.moves(forward);
        assert_eq!(fighter.clip(), clip);
        fighter.moves(0.0);
        assert_eq!(fighter.clip(), stance, "after {clip}");
    }
}

/// The newer controller has the one stance; its idle moves are not drawn.
#[test]
fn a_model_of_the_newer_controller_keeps_its_one_stance() {
    let mut fighter = Fighter::new(model().testing_root_bone());
    assert_eq!(fighter.seconds(300.0), [STANDING_CLIP]);
    fighter.moves(RUNNING);
    fighter.moves(0.0);
    assert_eq!(fighter.clip(), STANDING_CLIP);
}

#[test]
fn moving_a_blow_or_a_swing_ends_an_idle_move_at_once() {
    let mut fighter = Fighter::new(model());
    fighter.waits_for_an_idle_move();
    fighter.moves(RUNNING);
    assert_eq!(fighter.clip(), "L02");
    fighter.moves(0.0);
    assert_eq!(fighter.clip(), RELAXED_CLIP);
    for (action, clip) in [(5, "C05"), (13, "D02")] {
        let mut fighter = Fighter::new(model());
        fighter.waits_for_an_idle_move();
        fighter.plays(action);
        fighter.seconds(0.1);
        assert_eq!(fighter.clip(), clip);
        assert_eq!(fighter.seconds(3.0).last(), Some(&STANDING_CLIP));
    }
}

/// Labelled departure `ready-after-swing`: the original could relax between
/// two swings.
#[test]
fn for_ten_seconds_after_a_swing_nothing_relaxes_a_fighter() {
    let mut fighter = Fighter::new(model());
    // Every one of these seconds holds beats the original would roll on.
    for action in [5, 7].into_iter().cycle().take(300) {
        fighter.plays(action);
        assert!(!fighter.seconds(9.8).contains(&"O01"));
        assert_eq!(fighter.clip(), STANDING_CLIP);
    }
    // Nor does a run, until the ten seconds are over.
    fighter.moves(RUNNING);
    fighter.plays(5);
    fighter.seconds(3.0);
    assert_eq!(fighter.clip(), "L02");
    fighter.moves(0.0);
    assert_eq!(fighter.clip(), STANDING_CLIP);
    fighter.moves(RUNNING);
    fighter.seconds(8.0);
    fighter.moves(0.0);
    assert_eq!(fighter.clip(), RELAXED_CLIP);
    // From then on an idle move relaxes it, as ever.
    fighter.plays(5);
    fighter.relaxes();
}

/// It shows its stance's whole clip first, two seconds here (0x451205).
#[test]
fn a_character_makes_no_idle_move_between_quick_blows() {
    let mut fighter = Fighter::new(model());
    for _ in 0..300 {
        fighter.plays(13);
        assert!(!fighter.seconds(1.5).contains(&"O01"));
    }
    fighter.relaxes();
}

/// The offline previews' pictures repeat.
#[test]
fn a_character_drawn_outside_a_session_holds_still() {
    let mut fighter = Fighter::new(model());
    session::set_world(
        &mut fighter
            .app
            .world_mut()
            .resource_mut::<crate::online::OnlineState>(),
        eq_client_core::world::ClientWorld::default(),
    );
    assert_eq!(fighter.seconds(600.0), [STANDING_CLIP]);
}

#[test]
fn turning_in_place_ends_an_idle_move_and_holds_the_next_off() {
    let mut fighter = Fighter::new(model());
    let turn = |fighter: &mut Fighter| {
        let mut root = fighter.app.world_mut().get_mut::<Transform>(fighter.root);
        root.as_mut().unwrap().rotate_y(0.05);
        frame(&mut fighter.app);
    };
    fighter.waits_for_an_idle_move();
    turn(&mut fighter);
    assert_eq!(fighter.clip(), RELAXED_CLIP);
    for _ in 0..6_000 {
        turn(&mut fighter);
        assert_eq!(fighter.clip(), RELAXED_CLIP);
    }
}

#[test]
fn the_idle_moves_of_three_creature_races_play_faster() {
    let mut spawn = session::pet(5, 7);
    for (kind, race, speed) in [
        (SpawnKind::Npc, 49, 1.5),
        (SpawnKind::Npc, 158, 1.5),
        (SpawnKind::Npc, 196, 1.5),
        (SpawnKind::Npc, 1, 1.0),
        (SpawnKind::Player, 49, 1.0),
    ] {
        spawn.kind = kind;
        spawn.race = race;
        assert!(
            (idle_speed(Some(&spawn)) - speed).abs() < f32::EPSILON,
            "{race}"
        );
    }
}
