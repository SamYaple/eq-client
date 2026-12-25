//! Walking in every way a player can, at the speed the session grants, and the
//! character's place then compared with what the server has and what somebody
//! else sees; and moves the server makes, standing and on the run.
use crate::{
    Actor,
    chores::{self, Answer, Ask},
    player::{Player, sql},
    spells::set_posture,
};
use anyhow::Result;
use eq_client_core::{
    ClientCommand, HeadingUpdate, MovementMode, MovementRequest, Pace, Posture, PostureState,
    StepCommand, WorldPosition,
};
use std::{
    f32::consts::TAU,
    sync::mpsc::{Receiver, Sender, channel},
    time::{Duration, Instant},
};

/// Where everybody starts.
const HOME: [f32; 2] = [-237.0, -43.0];

fn place(player: &Player) -> Option<WorldPosition> {
    player.world.player().map(|player| player.position)
}

fn apart(one: WorldPosition, other: WorldPosition) -> f32 {
    (one.x - other.x).hypot(one.y - other.y)
}

/// How fast the session lets the character go this way, in units a second.
fn pace(player: &Player, mode: MovementMode) -> Option<f32> {
    let grant = player.world.motion()?;
    match mode {
        MovementMode::Forward => grant.units_per_second,
        MovementMode::Backward => grant.backward_units_per_second,
        MovementMode::Walk => grant.walk_units_per_second,
        MovementMode::Strafe(Pace::Run) => grant.strafe_units_per_second,
        MovementMode::Strafe(Pace::Walk) => grant
            .strafe_walk_units_per_second
            .or(grant.strafe_units_per_second),
        _ => None,
    }
}

/// One way to go: how, where the character looks and where it goes, both in
/// the 512 parts of a turn from +y towards +x.
#[derive(Clone, Copy, Debug)]
pub struct Way {
    pub mode: MovementMode,
    pub facing: f32,
    pub course: f32,
}

impl Way {
    pub fn on(facing: f32) -> Self {
        Self {
            mode: MovementMode::Forward,
            facing,
            course: facing,
        }
    }
}

/// How far the game master's view was from the character's own place, each
/// time it was asked on the way.
#[derive(Default)]
struct Views {
    apart: Vec<f32>,
    asked: Option<Receiver<Answer>>,
}

impl Views {
    fn look(&mut self, player: &Player, helper: &Sender<Ask>) {
        if self.asked.is_none() {
            let (done, wait) = channel();
            let ask = (Some(player.own()), vec!["?view".into()], done);
            self.asked = helper.send(ask).is_ok().then_some(wait);
            return;
        }
        let Some(answer) = self.asked.as_ref().and_then(|wait| wait.try_recv().ok()) else {
            return;
        };
        self.asked = None;
        if let (Some(seen), Some(own)) = (answer.words.first().and_then(told), place(player)) {
            self.apart.push(apart(seen, own));
        }
    }
}

/// `x y z heading`, as [`crate::chores`] writes them.
fn told(words: &String) -> Option<WorldPosition> {
    let mut cells = words.split(' ').map(str::parse::<f32>);
    let mut next = || cells.next().and_then(Result::ok);
    Some(WorldPosition {
        x: next()?,
        y: next()?,
        z: next()?,
        heading: next()?,
    })
}

/// The place and heading `#loc` says.
fn located(words: &[String]) -> Option<WorldPosition> {
    let line = words.iter().find(|line| line.contains("XYZ: "))?;
    let (_, rest) = line.split_once("XYZ: ")?;
    let numbers: Vec<f32> = rest
        .split([',', ' '])
        .filter_map(|cell| cell.trim_end_matches('.').parse().ok())
        .collect();
    let [x, y, z, heading, ..] = numbers[..] else {
        return None;
    };
    Some(WorldPosition { x, y, z, heading })
}

/// Tells the session of one step, as the client does.
fn step(player: &mut Player, mode: MovementMode, to: WorldPosition, asked: bool) {
    let mut request = MovementRequest::new(mode, to);
    request.asked = asked;
    request.heading = HeadingUpdate::Snapshot;
    let stamp = player.stamp();
    player.send(ClientCommand::Step(stamp.on(StepCommand::Move(request))));
}

/// Goes on for some seconds, ten steps in each, from wherever the character
/// is by then.
fn along(player: &mut Player, way: Way, seconds: f32, mut every: impl FnMut(&mut Player)) -> f32 {
    let end = Instant::now() + Duration::from_secs_f32(seconds);
    let course = way.course / 512.0 * TAU;
    let (mut last, mut gone) = (Instant::now(), 0.0);
    while Instant::now() < end && player.alive() {
        player.rest(0.1);
        let now = Instant::now();
        let span = now.duration_since(last).as_secs_f32().min(0.25);
        last = now;
        let (Some(from), Some(pace)) = (place(player), pace(player, way.mode)) else {
            continue;
        };
        let far = pace * span * 0.98;
        let to = WorldPosition {
            x: from.x + course.sin() * far,
            y: from.y + course.cos() * far,
            z: from.z,
            heading: way.facing.rem_euclid(512.0),
        };
        step(player, way.mode, to, true);
        gone += far;
        every(player);
    }
    gone
}

/// Ends a walk where it is.
fn halt(player: &mut Player) {
    player.rest(0.1);
    if let Some(at) = place(player) {
        step(player, MovementMode::Forward, at, false);
    }
}

/// Some steps straight on and a stop, for the other scenes.
pub fn go(player: &mut Player, way: Way, seconds: f32) -> f32 {
    let gone = along(player, way, seconds, |_| ());
    halt(player);
    player.rest(0.4);
    gone
}

/// As far as asked, along +y or, below zero, along −y, and a stop.
pub fn aside(player: &mut Player, far: f32) {
    let way = Way::on(if far < 0.0 { 256.0 } else { 0.0 });
    let from = place(player);
    let end = Instant::now() + Duration::from_secs(8);
    while Instant::now() < end && player.alive() {
        along(player, way, 0.2, |_| ());
        if let (Some(from), Some(at)) = (from, place(player))
            && apart(from, at) >= far.abs()
        {
            break;
        }
    }
    halt(player);
    player.rest(0.5);
}

impl Actor<'_> {
    /// Whether the server and the game master have the character where it
    /// has itself, looking the same way.
    fn placed_alike(&mut self, player: &mut Player, helper: &Sender<Ask>, when: &str) -> bool {
        let mut last = String::new();
        for _ in 0..3 {
            player.rest(1.2);
            if !player.alive() || player.world.is_dead() || !player.world.in_world() {
                return true;
            }
            let own = player.own();
            let words = chores::through(
                player,
                helper,
                Some(own),
                vec!["?view".into(), "#loc".into()],
            )
            .words;
            let (Some(at), Some(seen), Some(server)) =
                (place(player), words.first().and_then(told), located(&words))
            else {
                last = format!("no answer: {words:?}");
                continue;
            };
            let turned =
                |other: f32| ((other - at.heading + 256.0).rem_euclid(512.0) - 256.0).abs();
            let far = apart(at, seen).max(apart(at, server));
            let turn = turned(seen.heading).max(turned(server.heading));
            let high = (at.z - seen.z).abs().max((at.z - server.z).abs());
            if far <= 2.5 && turn <= 4.0 && high <= 1.5 {
                self.tally.count(format!("in the same place {when}"));
                return true;
            }
            last = format!(
                "PLACE DIFFERS {when} by {far:.1}, {turn:.0} parts of a turn and {high:.1} up: \
                 client {at:?}, others {seen:?}, server {server:?}"
            );
        }
        self.odd(player, &last);
        false
    }

    /// What went wrong on the way.
    fn walked(&mut self, player: &mut Player, what: &str, views: &Views) {
        let refused = std::mem::take(&mut player.steps_refused);
        if let Some(first) = refused.first() {
            let line = format!("{} STEPS REFUSED {what}: {first}", refused.len());
            self.odd(player, &line);
        }
        let most = views.apart.iter().copied().fold(0.0, f32::max);
        if !views.apart.is_empty() {
            let much = [3, 6, 12]
                .into_iter()
                .find(|much| most <= *much as f32)
                .map_or("more than 12".to_owned(), |much| format!("up to {much}"));
            self.tally
                .count(format!("seen {much} units off on the way"));
        }
        if most > 12.0 {
            let line = format!("SEEN ELSEWHERE {what}: {:.1?}", views.apart);
            self.odd(player, &line);
        }
    }

    /// Back towards the others once the character is far off.
    fn heading(&mut self, player: &Player) -> f32 {
        let any = self.dice.below(512) as f32;
        place(player).map_or(any, |at| {
            let (x, y) = (HOME[0] - at.x, HOME[1] - at.y);
            if x.hypot(y) > 220.0 {
                (x.atan2(y) / TAU * 512.0).rem_euclid(512.0)
            } else {
                any
            }
        })
    }

    fn each_way(&mut self, player: &mut Player, helper: &Sender<Ask>) {
        let quarter = 128.0;
        for (what, mode, aside) in [
            ("running", MovementMode::Forward, 0.0),
            ("backing up", MovementMode::Backward, 256.0),
            ("walking", MovementMode::Walk, 0.0),
            ("sidestepping", MovementMode::Strafe(Pace::Run), quarter),
            (
                "sidestepping left",
                MovementMode::Strafe(Pace::Run),
                -quarter,
            ),
            (
                "sidestepping slowly",
                MovementMode::Strafe(Pace::Walk),
                quarter,
            ),
        ] {
            let facing = self.heading(player);
            let way = Way {
                mode,
                facing,
                course: facing + aside,
            };
            let Some(speed) = pace(player, mode) else {
                let line = format!("NO SPEED FOR {what}: {:?}", player.world.motion());
                self.odd(player, &line);
                continue;
            };
            let mut views = Views::default();
            let seconds = 1.5 + self.dice.below(25) as f32 / 10.0;
            let gone = along(player, way, seconds, |player| views.look(player, helper));
            halt(player);
            self.tally.count(format!("{what} at {speed:.1} a second"));
            player.note(format!("{what} went {gone:.0}"));
            self.walked(player, what, &views);
            self.placed_alike(player, helper, &format!("after {what}"));
        }
    }

    /// Runs with a turn every now and then, and stops only at the end.
    fn zigzag(&mut self, player: &mut Player, helper: &Sender<Ask>) {
        let mut views = Views::default();
        let mut facing = self.heading(player);
        for _ in 0..6 + self.dice.below(8) {
            let seconds = 0.2 + self.dice.below(14) as f32 / 10.0;
            along(player, Way::on(facing), seconds, |player| {
                views.look(player, helper);
            });
            facing = match self.dice.below(3) {
                0 => self.heading(player),
                1 => facing + 40.0,
                _ => facing - 20.0,
            };
        }
        halt(player);
        self.walked(player, "with turns", &views);
        self.placed_alike(player, helper, "after turns");
    }

    /// Faster, slower and rooted by spells of the game master's.
    fn under_spells(&mut self, player: &mut Player, helper: &Sender<Ask>) {
        let own = player.own();
        for (what, spell) in [("fast", 278), ("snared", 512), ("rooted", 230)] {
            let before = pace(player, MovementMode::Forward);
            chores::through(
                player,
                helper,
                Some(own),
                vec!["#nukebuffs".into(), format!("#castspell {spell}")],
            );
            player.until("", 4.0, |player| {
                player
                    .world
                    .buffs()
                    .spells()
                    .any(|id| id == spell)
                    .then_some(())
            });
            player.rest(0.5);
            let now = pace(player, MovementMode::Forward);
            self.tally
                .count(format!("{what}: from {before:.1?} to {now:.1?}"));
            if now.is_some() {
                let way = Way::on(self.heading(player));
                let mut views = Views::default();
                along(player, way, 2.5, |player| views.look(player, helper));
                halt(player);
                self.walked(player, what, &views);
                self.placed_alike(player, helper, &format!("after going {what}"));
            }
        }
        chores::through(player, helper, Some(own), vec!["#nukebuffs".into()]);
        player.rest(1.0);
        self.tally.count(format!(
            "without the spells: {:.1?}",
            pace(player, MovementMode::Forward)
        ));
    }

    /// Sits down and walks off without standing up first.
    fn from_a_seat(&mut self, player: &mut Player, helper: &Sender<Ask>) {
        set_posture(player, Posture::Sitting);
        player.rest(0.8);
        let way = Way::on(self.heading(player));
        go(player, way, 1.5);
        self.walked(player, "from a seat", &Views::default());
        let own = player.own();
        let mine = player.world.posture(own);
        let theirs = chores::through(player, helper, Some(own), vec!["?posture".into()]).words;
        if mine != Some(PostureState::Standing)
            || theirs.first().map(String::as_str) != Some("Some(Standing)")
        {
            let line = format!("SITS WHILE WALKING: {mine:?}, others see {theirs:?}");
            self.odd(player, &line);
        }
        self.placed_alike(player, helper, "after a seat");
    }

    /// Goes far off, and the game master fetches the character back: a move
    /// inside the zone, as a pad, a gate or a monster's summons makes it.
    fn fetched(&mut self, player: &mut Player, helper: &Sender<Ask>, running: bool) {
        let facing = self.dice.below(512) as f32;
        let gone = along(player, Way::on(facing), 11.0, |_| ());
        self.walked(player, "far off", &Views::default());
        if !running {
            halt(player);
            player.rest(3.0 + self.dice.below(20) as f32 / 10.0);
        }
        let marked = self.marks();
        player.put.clear();
        let own = player.own();
        let (done, wait) = channel();
        if helper
            .send((Some(own), vec!["#summon".into()], done))
            .is_err()
        {
            return;
        }
        let end = Instant::now() + Duration::from_secs(12);
        while Instant::now() < end && player.put.is_empty() && player.alive() {
            if running {
                along(player, Way::on(facing), 0.2, |_| ());
            } else {
                player.rest(0.05);
            }
        }
        let Some((_, to)) = player.put.first().copied() else {
            self.odd(player, "NEVER FETCHED");
            return;
        };
        if running {
            along(player, Way::on(facing), 2.5, |_| ());
            halt(player);
        } else {
            player.rest(3.0);
        }
        // Answered by now; the master goes on with the others.
        drop(wait);
        let how = if running { "on the run" } else { "standing" };
        self.tally.count(format!("fetched {how}"));
        player.note(format!("went {gone:.0}, put at {to:?}"));
        self.walked(player, how, &Views::default());
        let mut new = self.marks();
        let new = new.split_off(marked.len().min(new.len()));
        if !new.is_empty() {
            self.tally
                .count(format!("marked as too fast, fetched {how}"));
            player.say(&format!("WALK !! MARKED {how}: {new:?}"));
        }
        self.placed_alike(player, helper, &format!("after being fetched {how}"));
    }

    /// What Quarm's speed check wrote down about this character.
    fn marks(&self) -> Vec<String> {
        if std::env::var("LAB_SERVER").as_deref() != Ok("quarm") {
            return Vec::new();
        }
        sql(&format!(
            "SELECT hacked FROM hackers WHERE name='{}' ORDER BY id",
            self.name
        ))
        .lines()
        .map(str::to_owned)
        .collect()
    }

    pub fn walk_about(&mut self, end: Instant, helper: &Sender<Ask>) -> Result<()> {
        self.prepare()?;
        let mut player = self.enter()?;
        player.listening = true;
        let mut round = 0;
        while Instant::now() < end {
            if let Some(why) = player.ended.clone() {
                self.tally.count(format!("thrown out: {why}"));
                self.odd(&player, "THROWN OUT");
                player.stop();
                std::thread::sleep(Duration::from_secs(15));
                player = self.enter()?;
                player.listening = true;
                continue;
            }
            player.seen.clear();
            player.chat.clear();
            match round % 6 {
                0 => self.each_way(&mut player, helper),
                1 => self.zigzag(&mut player, helper),
                2 => self.under_spells(&mut player, helper),
                3 => self.fetched(&mut player, helper, false),
                4 => self.from_a_seat(&mut player, helper),
                _ => self.fetched(&mut player, helper, true),
            }
            round += 1;
        }
        self.tally.0.insert("rounds".into(), round);
        player.camp();
        player.stop();
        Ok(())
    }
}
