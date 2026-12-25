//! Abilities and stances: whatever the Actions window offers, pressed at
//! random the moment it is ready, between sitting, ducking, jumping and
//! walking; then posture and place compared with what another player sees.
use crate::{
    Actor,
    chores::{self, Ask},
    player::{Player, short, sql},
    spells::{FOE, set_posture, stroll},
    tour::select,
};
use anyhow::Result;
use eq_client_core::{
    ClientCommand, Posture, PostureState, SpawnKind,
    abilities::{Ability, SkillCommand},
};
use std::{
    sync::mpsc::Sender,
    time::{Duration, Instant},
};

impl Actor<'_> {
    /// Every skill as high as the server lets this class have it.
    fn practise(&self) {
        let id = &self.id;
        sql(&format!(
            "REPLACE INTO character_skills (id,skill_id,value) SELECT {id},skill_id,MAX(cap) \
             FROM skill_caps WHERE class_id={} AND level<=60 AND cap>0 GROUP BY skill_id",
            self.class
        ));
    }

    pub fn odd(&mut self, player: &Player, what: &str) {
        self.faults += 1;
        player.say(&format!("!! {what}"));
        for line in player.seen.iter().rev().take(14).rev() {
            println!("   {} saw {line}", self.name);
        }
        for line in player.chat.iter().rev().take(6).rev() {
            println!("   {} read {line}", self.name);
        }
    }

    /// One press of an ability, ready or (now and then) not.
    fn press(&mut self, player: &mut Player, foe: Option<u16>) {
        let now = Instant::now();
        let early = self.dice.chance(8);
        let offered: Vec<Ability> = player
            .world
            .abilities()
            .into_iter()
            .filter(|ability| player.world.ability_offered(*ability))
            .filter(|ability| player.world.ability_wait(*ability, now).is_none() || early)
            .collect();
        let Some(ability) = self.dice.pick(&offered).copied() else {
            self.tally.count("no ability is ready");
            player.rest(0.5);
            return;
        };
        let waits = player.world.ability_wait(ability, now);
        if ability.at_target() {
            let Some(foe) = foe else { return };
            if player
                .world
                .target_intent()
                .and_then(|state| state.spawn_id)
                != Some(foe)
            {
                select(player, foe);
            }
        }
        player.pump();
        player.seen.clear();
        player.chat.clear();
        let stamp = player.stamp();
        let target = player.world.target_intent();
        player.send(ClientCommand::Skill(stamp.on(SkillCommand::Use {
            ability,
            target,
            in_liquid: false,
        })));
        player.rest(0.25 + self.dice.below(12) as f32 / 10.0);
        let answer = player
            .seen
            .iter()
            .find(|text| text.contains("Refused") || text.contains("refused"))
            .map_or_else(|| "went".to_owned(), |text| short(text, 200));
        self.tally.count(format!(
            "{ability:?}{}: {answer}",
            if waits.is_some() { " too early" } else { "" }
        ));
        if ability == Ability::FeignDeath {
            player.rest(self.dice.below(40) as f32 / 10.0);
            self.stand(player, "after feigning death");
        }
    }

    fn stand(&mut self, player: &mut Player, when: &str) {
        let own = player.own();
        set_posture(player, Posture::Standing);
        let up = player.until("", 4.0, |player| {
            (player.world.posture(own) == Some(PostureState::Standing)).then_some(())
        });
        if up.is_none() && player.alive() && player.world.in_world() && !player.world.is_dead() {
            let state = format!(
                "WOULD NOT STAND {when}: {:?}, stunned {}",
                player.world.posture(own),
                player.world.is_stunned()
            );
            self.odd(player, &state);
        }
    }

    /// Sneaks, walks and stops sneaking with a second press; the game master
    /// says both times what others see.
    fn sneaks(&mut self, player: &mut Player, helper: &Sender<Ask>) {
        if !player.world.abilities().contains(&Ability::Sneak) {
            return;
        }
        let own = player.own();
        let sneaking = |player: &Player| {
            player
                .world
                .player()
                .is_some_and(|player| player.appearance.sneaking)
        };
        let press = |player: &mut Player| {
            let stamp = player.stamp();
            player.send(ClientCommand::Skill(stamp.on(SkillCommand::Use {
                ability: Ability::Sneak,
                target: None,
                in_liquid: false,
            })));
        };
        chores::through(player, helper, Some(own), vec!["?sneaking".into()]);
        for tries in 1..=8 {
            press(player);
            if player
                .until("", 3.0, |player| sneaking(player).then_some(()))
                .is_none()
            {
                player.rest(8.0);
                continue;
            }
            let seen = |player: &mut Player| {
                chores::through(player, helper, Some(own), vec!["?sneaking".into()]).words
            };
            let on = seen(player);
            stroll(player, 4.0);
            press(player);
            let off = player.until("", 3.0, |player| (!sneaking(player)).then_some(()));
            player.rest(1.0);
            let after = seen(player);
            let line = format!(
                "sneaked after {tries} tries, others saw {on:?}; stopped {}, others saw {after:?}",
                off.is_some()
            );
            player.say(&format!("SNEAK {line}"));
            if off.is_none() || on != ["true"] || after != ["false"] {
                self.odd(player, "SNEAKING DIFFERS");
            }
            player.rest(1.0);
            return;
        }
        self.odd(player, "NEVER SNEAKED");
    }

    /// What the game master sees of the player, against the player's view.
    fn seen_alike(&mut self, player: &mut Player, helper: &Sender<Ask>) {
        let mut last = String::new();
        for _ in 0..3 {
            player.rest(1.5);
            if !player.alive() || player.world.is_dead() || !player.world.in_world() {
                return;
            }
            let own = player.own();
            let answer = chores::through(
                player,
                helper,
                Some(own),
                vec!["?posture".into(), "?place".into(), "?sneaking".into()],
            );
            let [Some(posture), Some(place), Some(sneaks)] =
                [0, 1, 2].map(|at| answer.words.get(at))
            else {
                return;
            };
            let sneaking = player
                .world
                .player()
                .is_some_and(|player| player.appearance.sneaking);
            let mine = format!("{:?}", player.world.posture(own));
            let at = player.world.player().map(|player| player.position);
            let there: Vec<f32> = place
                .split(' ')
                .filter_map(|cell| cell.parse().ok())
                .collect();
            let away = at.map_or(0.0, |at| match there[..] {
                [x, y, _] => (at.x - x).hypot(at.y - y),
                _ => 0.0,
            });
            last.clear();
            if *posture != mine {
                last = format!("POSTURE DIFFERS: client {mine}, others see {posture}");
            } else if *sneaks != sneaking.to_string() {
                last = format!("SNEAKING DIFFERS: client {sneaking}, others see {sneaks}");
            } else if away > 4.0 {
                last = format!("PLACE DIFFERS by {away:.1}: client {at:?}, others see {place}");
            } else {
                self.tally.count("seen alike");
                return;
            }
        }
        self.odd(player, &last);
    }

    pub fn practise_abilities(&mut self, end: Instant, helper: &Sender<Ask>) -> Result<()> {
        self.prepare()?;
        self.practise();
        let mut player = self.enter()?;
        player.listening = true;
        player.say(&format!("abilities {:?}", player.world.abilities()));
        self.sneaks(&mut player, helper);
        let mut foe: Option<u16> = None;
        let mut rounds = 0;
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
            player.pump();
            if player.world.is_dead() || !player.world.in_world() {
                self.tally.count("died");
                let back = player.until("", 90.0, |player| {
                    (player.world.in_world() && !player.world.is_dead()).then_some(())
                });
                if back.is_none() && player.alive() {
                    self.odd(&player, "NOT BACK 90 s after a death");
                }
                player.rest(2.0);
                continue;
            }
            let there = foe.is_some_and(|id| {
                player
                    .world
                    .spawn(id)
                    .is_some_and(|spawn| spawn.state.kind == SpawnKind::Npc)
            });
            if !there {
                foe = chores::through(
                    &mut player,
                    helper,
                    None,
                    vec![format!("#npctypespawn {FOE}")],
                )
                .target;
                player.rest(1.0);
            }
            if player.reported.is_some_and(|(now, most)| now * 2 < most) {
                let own = player.own();
                chores::through(&mut player, helper, Some(own), vec!["#set hp_full".into()]);
            }
            rounds += 1;
            match self.dice.below(100) {
                0..=59 => self.press(&mut player, foe),
                60..=69 => {
                    set_posture(&mut player, Posture::Sitting);
                    player.rest(self.dice.below(20) as f32 / 10.0);
                    self.stand(&mut player, "after sitting");
                }
                70..=79 => {
                    set_posture(&mut player, Posture::Ducking);
                    player.rest(self.dice.below(20) as f32 / 10.0);
                    self.stand(&mut player, "after ducking");
                }
                80..=93 => {
                    let far = 1.0 + self.dice.below(8) as f32;
                    stroll(&mut player, far);
                }
                _ => {
                    let on = self.dice.chance(50);
                    let stamp = player.stamp();
                    player.send(ClientCommand::Combat(stamp.on(
                        eq_client_core::combat::CombatCommand::AutoAttack { enabled: on },
                    )));
                    player.rest(1.0);
                }
            }
            if rounds % 12 == 0 {
                self.seen_alike(&mut player, helper);
            }
        }
        self.tally.0.insert("rounds".into(), rounds);
        player.camp();
        player.stop();
        Ok(())
    }
}
