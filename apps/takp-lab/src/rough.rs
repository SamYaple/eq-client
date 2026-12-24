//! Many short visits over a bad line: how often a zone change, a camp or a
//! login fails, in which words, and how long the others take.
use crate::{Actor, player::Player, player::sql};
use anyhow::Result;
use std::time::Instant;

/// Zones that need no key, and where to stand in them.
const PLACES: [(u16, &str); 4] = [
    (8, "-237 -43 4"),
    (9, "0 0 -20"),
    (10, "-648 -5 -52"),
    (22, "-1485 9 -51"),
];

/// How long every visit took, and what ended the ones that failed.
#[derive(Default)]
pub struct Log {
    pub hops: Vec<f32>,
    pub camps: Vec<f32>,
    pub logins: Vec<f32>,
    pub failures: Vec<String>,
}

impl Log {
    pub fn add(&mut self, other: Self) {
        self.hops.extend(other.hops);
        self.camps.extend(other.camps);
        self.logins.extend(other.logins);
        self.failures.extend(other.failures);
    }

    pub fn tell(&mut self) {
        println!("\n== THE BAD LINE");
        for (what, times) in [
            ("zone changes", &mut self.hops),
            ("camps", &mut self.camps),
            ("logins", &mut self.logins),
        ] {
            times.sort_by(f32::total_cmp);
            let at = |share: f32| {
                let last = times.len().saturating_sub(1) as f32;
                times
                    .get((last * share).round() as usize)
                    .copied()
                    .unwrap_or(0.0)
            };
            println!(
                "ROUGH {} {what} went well; half within {:.1} s, 95 % within {:.1} s, all within {:.1} s",
                times.len(),
                at(0.5),
                at(0.95),
                at(1.0)
            );
        }
        let mut kinds = std::collections::BTreeMap::new();
        for failure in &self.failures {
            *kinds.entry(failure.clone()).or_insert(0) += 1;
        }
        for (failure, count) in kinds {
            println!("ROUGH {count} failed: {failure}");
        }
    }
}

fn why(player: &Player) -> String {
    player
        .ended
        .clone()
        .unwrap_or_else(|| "nothing came for 90 seconds".into())
}

/// Logs in until it works. After a visit that broke off, the server keeps the
/// character for up to two minutes and may refuse the account so long: those
/// refusals are no new fault.
fn enter(actor: &Actor, log: &mut Log, after_trouble: bool) -> Result<Player> {
    for _ in 0..24 {
        let began = Instant::now();
        let mut player = Player::login(&actor.account, actor.name)?;
        if player.select(None, true).is_ok() {
            log.logins.push(began.elapsed().as_secs_f32());
            return Ok(player);
        }
        log.failures.push(if after_trouble {
            format!(
                "a login after one that broke off (no new fault): {}",
                why(&player)
            )
        } else {
            format!("a login: {}", why(&player))
        });
        player.halt();
        std::thread::sleep(std::time::Duration::from_secs(6));
    }
    anyhow::bail!("{} got no more in", actor.name)
}

/// A game master who goes from zone to zone.
pub fn travel(actor: &mut Actor, end: Instant) -> Result<Log> {
    actor.prepare()?;
    sql(&format!(
        "UPDATE account SET status=255 WHERE name='{}'",
        actor.account
    ));
    let mut log = Log::default();
    let mut player = enter(actor, &mut log, false)?;
    let mut here = 8;
    while Instant::now() < end {
        let pause = 0.5 + actor.dice.below(20) as f32 / 10.0;
        player.rest(pause);
        let others: Vec<_> = PLACES.into_iter().filter(|(id, _)| *id != here).collect();
        let Some((zone, place)) = actor.dice.pick(&others).copied() else {
            break;
        };
        let before = player.admissions;
        let began = Instant::now();
        player.speak(&format!("#zone {zone} {place}"));
        let arrived = player
            .until("", 90.0, |player| {
                (player.admissions > before && player.world.in_world()).then_some(())
            })
            .is_some();
        if arrived {
            log.hops.push(began.elapsed().as_secs_f32());
            here = zone;
        } else {
            player.say(&format!("!! no zone change: {}", why(&player)));
            log.failures
                .push(format!("a zone change: {}", why(&player)));
            player.halt();
            player = enter(actor, &mut log, true)?;
            here = 0;
        }
    }
    player.halt();
    Ok(log)
}

/// Somebody who camps and comes back: an ordinary player, or a game master
/// `at_once`, whose camp the server ends without the 30 seconds. Their status
/// is below the one that may log in twice.
pub fn camp(actor: &mut Actor, end: Instant, at_once: bool) -> Result<Log> {
    actor.prepare()?;
    if at_once {
        sql(&format!(
            "UPDATE account SET status=50 WHERE name='{}'",
            actor.account
        ));
        sql(&format!(
            "UPDATE character_data SET gm=1 WHERE id={}",
            actor.id
        ));
    }
    let mut log = Log::default();
    let mut player = enter(actor, &mut log, false)?;
    while Instant::now() < end {
        player.rest(1.0);
        let began = Instant::now();
        player.camp();
        if player.alive() && player.world.characters().is_some() {
            log.camps.push(began.elapsed().as_secs_f32());
            if player.select(None, true).is_ok() {
                continue;
            }
            log.failures.push(format!("coming back: {}", why(&player)));
        } else {
            player.say(&format!("!! no camp: {}", why(&player)));
            log.failures.push(format!("a camp: {}", why(&player)));
        }
        player.halt();
        player = enter(actor, &mut log, true)?;
    }
    player.halt();
    Ok(log)
}
