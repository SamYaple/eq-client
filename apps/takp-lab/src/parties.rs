//! Groups: six characters who invite, accept, decline, leave, die, change
//! zones, camp and lose their connection at random, each client's group then
//! compared with the server's table.
use crate::{Actor, player::Player, player::sql, tour::select};
use anyhow::{Context, Result};
use eq_client_core::{ClientCommand, group::GroupCommand};
use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    time::{Duration, Instant},
};

/// Everybody of one group by name, and who leads it.
type Table = BTreeMap<String, (BTreeSet<String>, String)>;

pub struct Parties<'a> {
    pub cast: Vec<Actor<'a>>,
    pub players: Vec<Player>,
    pub master: Player,
    /// What happened lately.
    pub story: VecDeque<String>,
}

/// The server's groups, by every member's name.
fn stored() -> Table {
    let mut groups: BTreeMap<String, (BTreeSet<String>, String)> = BTreeMap::new();
    for line in sql(
        "SELECT gi.groupid,gi.name,IFNULL(gl.leadername,'') FROM group_id gi \
         LEFT JOIN group_leaders gl ON gl.gid=gi.groupid",
    )
    .lines()
    {
        let cells: Vec<&str> = line.split('\t').collect();
        if let [id, name, leader] = cells[..] {
            let group = groups.entry(id.to_owned()).or_default();
            group.0.insert(name.to_owned());
            group.1 = leader.to_owned();
        }
    }
    groups
        .values()
        .flat_map(|group| group.0.iter().map(|name| (name.clone(), group.clone())))
        .collect()
}

/// The group this client shows, with its own player in it.
fn shown(player: &Player) -> Option<(BTreeSet<String>, String)> {
    let group = player.world.group()?;
    let mut all: BTreeSet<String> = group.members.iter().cloned().collect();
    all.insert(player.name.clone());
    Some((all, group.leader.clone().unwrap_or_default()))
}

impl Parties<'_> {
    fn tell(&mut self, what: String) {
        println!("[{:8.3}] PARTY {what}", crate::player::clock());
        if self.story.len() == 14 {
            self.story.pop_front();
        }
        self.story.push_back(what);
    }

    fn everybody(&mut self, seconds: f32) {
        let end = Instant::now() + Duration::from_secs_f32(seconds);
        while Instant::now() < end {
            for player in &mut self.players {
                player.pump();
            }
            self.master.pump();
            std::thread::sleep(Duration::from_millis(8));
        }
    }

    fn ready(&self, at: usize) -> bool {
        let player = &self.players[at];
        player.alive() && player.world.in_world() && !player.world.is_dead()
    }

    /// Who does not agree with the server's table, and how.
    fn differences(&self) -> Vec<String> {
        let server = stored();
        let mut all = Vec::new();
        for (at, player) in self.players.iter().enumerate() {
            if !self.ready(at) {
                continue;
            }
            // A group of one is no group.
            let theirs = server
                .get(&player.name)
                .filter(|group| group.0.len() > 1)
                .cloned();
            let mine = shown(player);
            if mine != theirs {
                all.push(format!(
                    "{}: client {mine:?}, server {theirs:?}",
                    player.name
                ));
            }
        }
        all
    }

    fn log_in(&mut self, at: usize) -> Result<()> {
        let mut last = String::new();
        for _ in 0..20 {
            let mut player = Player::login(&self.cast[at].account, self.cast[at].name)?;
            match player.select(None, true) {
                Ok(()) => {
                    player.listening = true;
                    self.players[at] = player;
                    return Ok(());
                }
                Err(error) => last = format!("{error:#}"),
            }
            player.halt();
            self.everybody(8.0);
        }
        anyhow::bail!("{} got no more in: {last}", self.cast[at].name)
    }

    /// One thing somebody does. Names it.
    fn act(&mut self) -> Result<String> {
        let count = self.players.len();
        let dice = &mut self.cast[0].dice;
        let (who, other, chance) = (dice.below(count), dice.below(count), dice.below(100));
        let (yes, also) = (dice.below(100), dice.below(100));
        if !self.ready(who) {
            if !self.players[who].alive() {
                self.log_in(who)?;
                return Ok("coming back".into());
            }
            self.everybody(3.0);
            return Ok("waiting".into());
        }
        let own_name = self.players[who].name.clone();
        let its_name = self.players[other].name.clone();
        let its_id = self.players[who]
            .world
            .group_member(&its_name)
            .map(|spawn| spawn.state.spawn_id);
        Ok(match chance {
            0..=44 => {
                if who == other || !self.ready(other) {
                    return Ok("nothing".into());
                }
                // The window targets whom it invites.
                if let Some(id) = its_id {
                    select(&mut self.players[who], id);
                }
                self.tell(format!("{own_name} invites {its_name}"));
                let stamp = self.players[who].stamp();
                self.players[who].send(ClientCommand::Group(stamp.on(GroupCommand::Invite {
                    name: its_name.clone(),
                })));
                let invited = self.players[other].until("", 3.0, |player| {
                    Some((
                        player.world.group_invitation()?.to_owned(),
                        player.world.group_invitation_id(),
                    ))
                });
                let Some((inviter, invitation_id)) = invited else {
                    self.tell(format!("{its_name} hears of no invitation"));
                    return Ok("an invitation that never came".into());
                };
                let command = match yes {
                    0..=69 => GroupCommand::Follow {
                        inviter: inviter.clone(),
                        invitation_id,
                    },
                    70..=84 => GroupCommand::Decline {
                        inviter: inviter.clone(),
                        invitation_id,
                    },
                    _ => {
                        self.tell(format!("{its_name} lets {inviter} wait"));
                        return Ok("an invitation left open".into());
                    }
                };
                self.tell(format!("{its_name}: {command:?}"));
                let stamp = self.players[other].stamp();
                self.players[other].send(ClientCommand::Group(stamp.on(command)));
                "an answered invitation".into()
            }
            45..=69 => {
                // With somebody targeted a leader removes them.
                let target = if also < 50 {
                    its_id.unwrap_or_else(|| self.players[who].own())
                } else {
                    self.players[who].own()
                };
                select(&mut self.players[who], target);
                let leads = self.players[who].world.leads_group();
                self.tell(format!(
                    "{own_name} (leads: {leads}) disbands with {} targeted",
                    if Some(target) == its_id {
                        &its_name
                    } else {
                        &own_name
                    }
                ));
                let stamp = self.players[who].stamp();
                self.players[who].send(ClientCommand::Group(stamp.on(GroupCommand::Disband)));
                "leaving".into()
            }
            70..=78 => {
                let id = self.players[who].own();
                if self.master.world.spawn(id).is_none() {
                    return Ok("nothing".into());
                }
                self.tell(format!("{own_name} dies"));
                select(&mut self.master, id);
                self.master.speak("#damage 32000");
                let died = self.players[who].until("", 5.0, |player| {
                    (player.world.is_dead() || !player.world.in_world()).then_some(())
                });
                let back = self.players[who].until("", 60.0, |player| {
                    (player.world.in_world() && !player.world.is_dead()).then_some(())
                });
                if died.is_none() || back.is_none() {
                    self.tell(format!("{own_name}: died {died:?}, came back {back:?}"));
                }
                "a death".into()
            }
            79..=90 => {
                let before = self.players[who].admissions;
                let away = self.players[who]
                    .world
                    .spawns()
                    .values()
                    .any(|spawn| spawn.state.name.starts_with("Soris_Silverfield"));
                let place = if away { "9 0 0 -20" } else { "8 -237 -43 4" };
                self.tell(format!("{own_name} goes to {place}"));
                self.players[who].speak(&format!("#zone {place}"));
                let there = self.players[who].until("", 60.0, |player| {
                    (player.admissions > before && player.world.in_world()).then_some(())
                });
                if there.is_none() {
                    self.tell(format!("{own_name} never arrived"));
                }
                "a zone change".into()
            }
            91..=95 => {
                self.tell(format!("{own_name} camps"));
                self.players[who].camp();
                let back = self.players[who].select(None, true);
                if let Err(error) = back {
                    self.tell(format!("{own_name} did not come back: {error:#}"));
                    self.players[who].halt();
                    self.log_in(who)?;
                }
                "a camp".into()
            }
            _ => {
                self.tell(format!("{own_name} loses the connection"));
                self.players[who].halt();
                self.players[who].ended = Some("the lab ended it".into());
                "a lost connection".into()
            }
        })
    }

    pub fn go(mut self, end: Instant) {
        let mut tally: BTreeMap<String, usize> = BTreeMap::new();
        let mut open: Option<(Instant, Vec<String>, String)> = None;
        for player in &mut self.players {
            player.listening = true;
        }
        while Instant::now() < end {
            let what = match self.act() {
                Ok(what) => what,
                Err(error) => {
                    self.tell(format!("over: {error:#}"));
                    break;
                }
            };
            *tally.entry(what.clone()).or_default() += 1;
            let mut wrong = Vec::new();
            for _ in 0..12 {
                self.everybody(0.6);
                wrong = self.differences();
                if wrong.is_empty() {
                    break;
                }
            }
            match (open.clone(), wrong.is_empty()) {
                (None, false) => {
                    println!("PARTY !! GROUPS DIFFER after {what}");
                    for line in &wrong {
                        println!("   {line}");
                    }
                    for line in &self.story {
                        println!("   before: {line}");
                    }
                    *tally.entry(format!("!! differ after {what}")).or_default() += 1;
                    self.show_zone();
                    open = Some((Instant::now(), wrong, what));
                }
                (Some((since, first, cause)), true) => {
                    println!(
                        "PARTY healed by {what}, {:.0} s after {cause}: {first:?}",
                        since.elapsed().as_secs_f32()
                    );
                    *tally.entry(format!("healed by {what}")).or_default() += 1;
                    open = None;
                }
                (Some((since, _, cause)), false) if since.elapsed().as_secs() > 90 => {
                    println!("PARTY still wrong 90 s after {cause}: {wrong:?}");
                    *tally
                        .entry(format!("!! still wrong 90 s after {cause}"))
                        .or_default() += 1;
                    if let Err(error) = self.anew() {
                        self.tell(format!("over: {error:#}"));
                        break;
                    }
                    open = None;
                }
                _ => (),
            }
        }
        println!("\n== THE GROUPS");
        for (what, count) in tally {
            println!("GROUPS {count:5} {what}");
        }
        for player in &mut self.players {
            player.halt();
        }
    }

    /// The zone's own word on everybody's group.
    fn show_zone(&mut self) {
        let ids: Vec<u16> = self.players.iter().map(Player::own).collect();
        for id in ids {
            if self.master.world.spawn(id).is_some() {
                self.master.chat.clear();
                select(&mut self.master, id);
                self.master.speak("#show group_info");
                self.master.rest(0.7);
                println!("   the zone on {id}: {:?}", self.master.chat);
            }
        }
    }

    /// Nobody in a group, on either side.
    fn anew(&mut self) -> Result<()> {
        self.tell("everybody leaves and comes back".into());
        for player in &mut self.players {
            let stamp = player.stamp();
            player.send(ClientCommand::Group(stamp.on(GroupCommand::Disband)));
        }
        self.everybody(3.0);
        let left = self.differences();
        println!("PARTY after everybody left: {left:?}");
        for at in 0..self.players.len() {
            self.players[at].halt();
        }
        // Until the server has dropped them all.
        for _ in 0..30 {
            std::thread::sleep(Duration::from_secs(5));
            if stored().is_empty() {
                break;
            }
        }
        for at in 0..self.players.len() {
            self.log_in(at).context("coming back")?;
        }
        Ok(())
    }
}
