//! One round through what a player asks of others and of the server: each
//! thing once, with the server's own word, its database or the other player
//! as the witness that it worked.
use crate::{Actor, CURSOR, player::Player, player::short, player::sql, walks::aside};
use anyhow::{Context, Result, ensure};
use eq_client_core::{
    CastCommand, ClientCommand, OutboundChat, SpawnKind,
    abilities::SkillCommand,
    alternate_advancement::AdvancementCommand,
    books::ReadSelection,
    buffs::{BuffCommand, cancel},
    confirmations::{AnswerCommand, ConsentCommand, DuelCommand},
    corpses::CorpseCommand,
    doors::DoorCommand,
    group::GroupCommand,
    guild::{GuildCommand, InviteAnswer},
    hazards::{Hazard, HazardCommand},
    inspection::InspectCommand,
    inventory::InventorySlot,
    items::ItemCommand,
    listing::ListingCommand,
    money::CoinCommand,
    names::NameCommand,
    pets::{PetCommand, PetRequest},
    reports::{BugCategory, BugPlace, BugReport, ReportCommand},
    socials::SocialCommand,
    targets::TargetCommand,
    tradeskills::{ContainerCommand, WORLD_CONTAINER},
    training::TrainingRequest,
    who::{WhoCommand, WhoFilter},
};

/// `Elementalkin: Water` and the malachite it takes.
const PET: u32 = 315;
const MALACHITE: u32 = 10_015;
const WOLF: u32 = 278;
const RESURRECTION: u32 = 392;
const SACRIFICE: u32 = 1768;
const TRANSLOCATE: u32 = 1422;
/// Bread and rat meat, which an oven makes a sandwich of.
const BREAD: u32 = 13_015;
const RAT: u32 = 13_408;
const SANDWICH: u32 = 13_474;
/// A note anybody can read.
const NOTE: u32 = 18_716;
/// `Dooly_Jonkers`, a gnome who trains magicians.
const TRAINER: u32 = 9076;

pub struct Tour<'a> {
    /// A magician and a warrior.
    pub cast: [Actor<'a>; 2],
    pub one: Player,
    pub two: Player,
    /// The game master.
    pub master: Player,
}

type Stop<'a> = fn(&mut Tour<'a>) -> Result<String>;

fn saw(player: &mut Player, seconds: f32, part: &str) -> Result<String> {
    player
        .until("", seconds, |player| {
            player
                .seen
                .iter()
                .find(|text| text.starts_with(part))
                .cloned()
        })
        .with_context(|| format!("{} never got {part}", player.name))
}

fn heard(player: &mut Player, seconds: f32, part: &str) -> Result<String> {
    player
        .until("", seconds, |player| {
            player.chat.iter().find(|line| line.contains(part)).cloned()
        })
        .with_context(|| format!("{} never read {part:?}", player.name))
}

pub fn select(player: &mut Player, spawn_id: u16) {
    let request_id = player.world.next_target_request();
    player.world.select_target(Some(spawn_id));
    let stamp = player.stamp();
    player.send(ClientCommand::Target(stamp.on(TargetCommand::Select {
        request_id,
        spawn_id: Some(spawn_id),
        expected_pet: None,
    })));
    player.rest(0.4);
}

fn count(player: &Player, item: u32) -> u32 {
    player
        .world
        .inventory()
        .items()
        .values()
        .filter(|held| held.details.id == item)
        .map(|held| held.stack_count.unwrap_or(1).max(1))
        .sum()
}

/// What the first character has and knows, before anybody enters.
pub fn pack(cast: &[Actor; 2]) {
    let [one, two] = [&cast[0].id, &cast[1].id];
    for id in [one, two] {
        sql(&format!("DELETE FROM character_inventory WHERE id={id}"));
    }
    sql(&format!(
        "INSERT INTO character_inventory (id,slotid,itemid,charges) VALUES ({one},22,{BREAD},1),\
         ({one},23,{RAT},1),({one},24,{MALACHITE},5),({one},25,{NOTE},1),({two},22,{BREAD},1)"
    ));
    sql(&format!(
        "UPDATE character_data SET points=20 WHERE id={one}"
    ));
    // The trainer has no grudge against a stranger.
    sql(&format!(
        "UPDATE npc_types SET npc_faction_id=0 WHERE id={TRAINER}"
    ));
    // Spells, casting and baking.
    let skills: Vec<String> = [4, 5, 13, 14, 18, 24, 31, 60]
        .iter()
        .map(|skill| format!("({one},{skill},200)"))
        .collect();
    sql(&format!(
        "REPLACE INTO character_skills (id,skill_id,value) VALUES {}",
        skills.join(",")
    ));
    for table in ["character_spells", "character_memmed_spells"] {
        sql(&format!("DELETE FROM {table} WHERE id={one}"));
        sql(&format!(
            "INSERT INTO {table} (id,slot_id,spell_id) VALUES ({one},0,{PET})"
        ));
    }
    sql(
        "INSERT INTO object (zoneid,xpos,ypos,zpos,heading,itemid,charges,objectname,type,icon) \
         VALUES (8,-232,-43,3,0,0,0,'IT69',15,1114)",
    );
}

#[allow(dead_code)]
impl<'a> Tour<'a> {
    fn stops() -> Vec<(&'static str, Stop<'a>)> {
        let all: &[(&'static str, Stop<'a>)] = &[
            ("Rolling", Self::rolling),
            ("Emoting", Self::emoting),
            ("Yelling", Self::yelling),
            ("Assisting", Self::assisting),
            ("Who", Self::who),
            ("Grouping", Self::grouping),
            ("Splitting", Self::splitting),
            ("Leaving the group", Self::leaving),
            ("Petitioning", Self::petitioning),
            ("CancellingBuffs", Self::cancelling),
            ("Reading", Self::reading),
            ("WorldContainers", Self::baking),
            ("Pets", Self::pets),
            ("Training", Self::training),
            ("AlternateAdvancement", Self::advancement),
            ("Surnaming", Self::surname),
            ("Sacrifice", Self::sacrifice),
            ("Corpses of those who died in view", Self::corpses),
            ("Corpses met on the way in", Self::corpses_again),
            ("Resurrection", Self::resurrection),
            ("Dueling", Self::dueling),
            ("Doors", Self::doors),
            ("Falling", Self::falling),
            ("Translocation", Self::translocation),
            ("Deadly fall", Self::deadly_fall),
            ("BleedingOut", Self::bleeding_out),
            ("BleedingOutAgain", Self::bleeding_out_again),
        ];
        all.to_vec()
    }

    pub fn go(mut self) {
        for player in [&mut self.one, &mut self.two, &mut self.master] {
            player.listening = true;
            player.rest(1.0);
        }
        let mut lines = Vec::new();
        for (name, stop) in Self::stops() {
            println!("\n== STOP {name}");
            for player in [&mut self.one, &mut self.two, &mut self.master] {
                player.pump();
                player.seen.clear();
                player.chat.clear();
            }
            let result = stop(&mut self);
            for player in [&mut self.one, &mut self.two] {
                player.rest(0.8);
                for text in &player.seen {
                    println!("   {} saw {text}", player.name);
                }
            }
            let line = match result {
                Ok(proof) => format!("TOUR {name}: works: {proof}"),
                Err(error) => format!("TOUR {name}: FAILED: {error:#}"),
            };
            println!("{line}");
            lines.push(line);
            if let Err(error) = self.gather() {
                lines.push(format!("TOUR ended after {name}: {error:#}"));
                break;
            }
        }
        println!("\n== THE TOUR");
        for line in lines {
            println!("{line}");
        }
    }

    /// Everybody back in the zone after a death or a lost session.
    fn gather(&mut self) -> Result<()> {
        for (at, player) in [&mut self.one, &mut self.two].into_iter().enumerate() {
            if !player.alive() {
                player.halt();
                *player = self.cast[at].enter()?;
                player.listening = true;
            }
            player
                .until("the zone again", 60.0, |player| {
                    (player.world.in_world() && !player.world.is_dead()).then_some(())
                })
                .context("not in the zone")?;
            player.rest(0.5);
        }
        ensure!(self.master.alive(), "the game master is gone");
        Ok(())
    }

    /// The game master says a line, at a target of theirs.
    fn order_up(&mut self, target: Option<u16>, line: &str) {
        self.master.pump();
        if let Some(id) = target {
            select(&mut self.master, id);
        }
        self.master.speak(line);
        // The server takes ten lines in five seconds.
        self.master.rest(0.6);
    }

    fn rolling(&mut self) -> Result<String> {
        let stamp = self.one.stamp();
        self.one.send(ClientCommand::Social(
            stamp.on(SocialCommand::Random { low: 10, high: 20 }),
        ));
        let own = saw(&mut self.one, 4.0, "Roll(")?;
        let other = saw(&mut self.two, 4.0, "Roll(")?;
        ensure!(own == other, "{own} against {other}");
        Ok(own)
    }

    fn emoting(&mut self) -> Result<String> {
        let stamp = self.one.stamp();
        self.one
            .send(ClientCommand::Social(stamp.on(SocialCommand::Emote {
                text: "hums a lab tune.".into(),
            })));
        heard(&mut self.two, 4.0, "hums a lab tune.")
    }

    fn yelling(&mut self) -> Result<String> {
        let stamp = self.one.stamp();
        self.one
            .send(ClientCommand::Social(stamp.on(SocialCommand::YellForHelp)));
        saw(&mut self.two, 4.0, "YellForHelp")
    }

    fn assisting(&mut self) -> Result<String> {
        let (own, master) = (self.one.own(), self.two.own());
        select(&mut self.two, own);
        let stamp = self.master.stamp();
        self.master.send(ClientCommand::Social(
            stamp.on(SocialCommand::Assist { spawn_id: master }),
        ));
        let told = saw(&mut self.master, 4.0, "Assisted")?;
        ensure!(told.contains(&own.to_string()), "{told}, not {own}");
        Ok(told)
    }

    fn who(&mut self) -> Result<String> {
        let stamp = self.one.stamp();
        self.one.send(ClientCommand::Who(stamp.on(WhoCommand::All {
            filter: WhoFilter::default(),
        })));
        let list = saw(&mut self.one, 5.0, "WhoList")?;
        ensure!(list.contains("Labwara"), "{list}");
        Ok(short(&list, 160))
    }

    fn listing(&mut self) -> Result<String> {
        let mut told = Vec::new();
        for command in [
            ListingCommand::ToggleAway,
            ListingCommand::ToggleAway,
            ListingCommand::ToggleAnonymous,
            ListingCommand::ToggleAnonymous,
            ListingCommand::ToggleRoleplay,
            ListingCommand::ToggleRoleplay,
        ] {
            self.two.pump();
            self.two.seen.clear();
            let stamp = self.one.stamp();
            self.one.send(ClientCommand::Listing(stamp.on(command)));
            self.one.rest(0.6);
            told.push(saw(&mut self.two, 4.0, "Listing")?);
        }
        Ok(told.join("; "))
    }

    fn grouping(&mut self) -> Result<String> {
        let stamp = self.one.stamp();
        self.one
            .send(ClientCommand::Group(stamp.on(GroupCommand::Invite {
                name: self.two.name.clone(),
            })));
        let (inviter, invitation_id) = self
            .two
            .until("", 5.0, |two| {
                Some((
                    two.world.group_invitation()?.to_owned(),
                    two.world.group_invitation_id(),
                ))
            })
            .context("no invitation arrived")?;
        let stamp = self.two.stamp();
        self.two
            .send(ClientCommand::Group(stamp.on(GroupCommand::Follow {
                inviter,
                invitation_id,
            })));
        for player in [&mut self.one, &mut self.two] {
            player
                .until("", 5.0, |player| {
                    player.world.group_place(0).map(ToOwned::to_owned)
                })
                .with_context(|| format!("{} sees no group", player.name))?;
        }
        self.one.send(ClientCommand::SendChat(OutboundChat::Group(
            "hello lab group".into(),
        )));
        heard(&mut self.two, 4.0, "hello lab group")?;
        let stored = sql("SELECT GROUP_CONCAT(name) FROM group_id");
        ensure!(
            stored.contains("Labmagi") && stored.contains("Labwara"),
            "the server has {stored:?}"
        );
        Ok(format!(
            "members {:?} and {:?}, leader {}, stored {stored}",
            self.one.world.group_place(0),
            self.two.world.group_place(0),
            self.one.world.leads_group()
        ))
    }

    fn splitting(&mut self) -> Result<String> {
        ensure!(self.one.world.group().is_some(), "no group to share with");
        let purses =
            |cast: &[Actor; 2]| [&cast[0].id, &cast[1].id].map(|id| crate::stored_coins(id));
        let before = purses(&self.cast);
        let stamp = self.one.stamp();
        self.one
            .send(ClientCommand::Coins(stamp.on(CoinCommand::Split {
                coins: eq_client_core::Coins {
                    platinum: 10,
                    gold: 5,
                    silver: 0,
                    copper: 3,
                },
            })));
        self.one.rest(3.0);
        self.two.rest(1.0);
        let after = purses(&self.cast);
        ensure!(before != after, "nothing moved: {before:?}");
        let mut agreed = true;
        for (actor, player) in self.cast.iter_mut().zip([&mut self.one, &mut self.two]) {
            agreed &= actor.agrees(player, "after a split");
        }
        ensure!(agreed, "shared, but not as shown: {before:?} to {after:?}");
        Ok(format!("{before:?} to {after:?}"))
    }

    fn leaving(&mut self) -> Result<String> {
        ensure!(self.two.world.group().is_some(), "no group to leave");
        let stamp = self.two.stamp();
        self.two
            .send(ClientCommand::Group(stamp.on(GroupCommand::Disband)));
        for player in [&mut self.one, &mut self.two] {
            player
                .until("", 5.0, |player| {
                    player.world.group_place(0).is_none().then_some(())
                })
                .with_context(|| format!("{} still sees a group", player.name))?;
        }
        Ok(format!(
            "stored now {:?}",
            sql("SELECT GROUP_CONCAT(name) FROM group_id")
        ))
    }

    fn petitioning(&mut self) -> Result<String> {
        self.order_up(None, "#rules set Petitions:PetitionSystemActive true");
        let stamp = self.one.stamp();
        self.one
            .send(ClientCommand::Report(stamp.on(ReportCommand::Petition {
                text: "The lab's oven is cold.".into(),
            })));
        self.one.rest(3.0);
        let stored = sql("SELECT charname,charlevel,zone,petitiontext FROM petitions");
        ensure!(stored.contains("oven is cold"), "the server has {stored:?}");
        Ok(format!("stored {stored:?}"))
    }

    fn reporting(&mut self) -> Result<String> {
        let place = self.one.world.player().map(|player| BugPlace {
            x: player.position.x,
            y: player.position.y,
            z: player.position.z,
            heading: 0.0,
        });
        let stamp = self.one.stamp();
        self.one
            .send(ClientCommand::Report(stamp.on(ReportCommand::Bug {
                report: BugReport {
                    category: BugCategory::Items,
                    text: "The lab's bread is stale.".into(),
                    place,
                    target: None,
                    repeatable: true,
                    crash: false,
                    character_flags: false,
                },
            })));
        self.one.rest(3.0);
        let stored = sql("SELECT zone,name,x,y,z,type,flag,target,bug FROM bugs");
        ensure!(
            stored.contains("bread is stale"),
            "the server has {stored:?}"
        );
        Ok(format!("stored {stored:?}"))
    }

    fn cancelling(&mut self) -> Result<String> {
        self.order_up(Some(self.one.own()), &format!("#castspell {WOLF}"));
        // The server names no slot: the client works it out, as for a click.
        let slot_of = |player: &Player| player.world.buffs().slot_of(WOLF as u16);
        let slot = self
            .one
            .until("", 6.0, |player| slot_of(player))
            .with_context(|| {
                format!(
                    "no slot shows the spell; effects {:?}",
                    self.one.world.buffs().effects().keys()
                )
            })?;
        let stamp = self.one.stamp();
        let record = self.one.world.buffs().modelled_record(WOLF as u16);
        let placement = cancel::Placement::Modelled(record.context("no record of it")?.clone());
        let request = cancel::Request {
            revision: self.one.world.buffs().revision(),
            slot,
            spell_id: WOLF,
            beneficial: Some(true),
            cancellable: Some(true),
            placement,
        };
        self.one
            .send(ClientCommand::Buff(stamp.on(BuffCommand::Cancel(request))));
        self.one
            .until("", 5.0, |player| {
                (slot_of(player).is_none()
                    && !player.world.buffs().effects().contains_key(&(WOLF as u16)))
                .then_some(())
            })
            .context("the buff is still shown")?;
        self.order_up(Some(self.one.own()), "#show buffs");
        let shown = self.master.chat.join(" | ");
        ensure!(
            !shown.contains("Spirit of Wolf"),
            "the server has it: {shown}"
        );
        Ok(format!(
            "slot {slot}, gone; the server says {}",
            short(&shown, 200)
        ))
    }

    fn reading(&mut self) -> Result<String> {
        let slot = InventorySlot(25);
        let inventory = self.one.world.worker_inventory();
        let selection = ReadSelection::capture(inventory, slot)?;
        let revision = inventory.revision();
        let stamp = self.one.stamp();
        self.one
            .send(ClientCommand::Item(stamp.on(ItemCommand::Read {
                revision,
                selection: Box::new(selection),
            })));
        let text = self
            .one
            .until("", 5.0, |player| {
                player.world.reading().map(|text| short(text, 200))
            })
            .context("no text came")?;
        Ok(text)
    }

    /// Opens the oven, puts two things in, combines them and closes it.
    fn baking(&mut self) -> Result<String> {
        let own = self.one.world.player().context("no player")?.position;
        let (drop_id, distance) = self
            .one
            .world
            .objects()
            .entries()
            .values()
            .filter(|object| object.is_tradeskill_container())
            .map(|object| {
                let away = (object.position.x - own.x).hypot(object.position.y - own.y);
                (object.drop_id, away)
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .context("no oven in sight")?;
        println!("   an oven, {drop_id}, at {distance:.1}");
        let open = |tour: &mut Self| {
            tour.one.world.ask_container(drop_id);
            let stamp = tour.one.stamp();
            tour.one.send(ClientCommand::Container(
                stamp.on(ContainerCommand::Open { drop_id }),
            ));
            tour.one
                .until("", 5.0, |player| {
                    player.world.container().map(|view| short(view, 160))
                })
                .context("it did not open")
        };
        let close = |tour: &mut Self| {
            let stamp = tour.one.stamp();
            tour.one.send(ClientCommand::Container(
                stamp.on(ContainerCommand::Close { drop_id }),
            ));
            tour.one.world.close_container();
            tour.one.rest(1.5);
        };
        let view = open(self)?;
        for (cell, from) in [(4000, 22), (4001, 23)] {
            ensure!(
                self.cast[0].carry(&mut self.one, InventorySlot(from), InventorySlot(cell)),
                "{from} did not go into {cell}"
            );
        }
        self.one.rest(2.5);
        // Closed and opened again, it still holds what was put in.
        close(self);
        let inside = |player: &Player| {
            let items = player.world.inventory().items();
            [4000, 4001].map(|cell| items.get(&InventorySlot(cell)).map(|item| item.details.id))
        };
        let shut = inside(&self.one);
        let stored = sql(
            "SELECT GROUP_CONCAT(CONCAT(bagidx,':',itemid)) FROM object_contents WHERE zoneid=8",
        );
        println!("   closed: the client shows {shut:?} inside, the server has {stored:?}");
        open(self).context("the second time")?;
        self.one.rest(1.5);
        let again = inside(&self.one);
        println!("   open again: the client shows {again:?} inside");
        let stamp = self.one.stamp();
        self.one.send(ClientCommand::Container(stamp.on(
            ContainerCommand::Combine {
                container: WORLD_CONTAINER,
            },
        )));
        let made = self
            .one
            .until("", 6.0, |player| {
                (count(player, SANDWICH) > 0).then_some(())
            })
            .is_some();
        self.one.rest(1.0);
        let left = inside(&self.one);
        close(self);
        ensure!(
            self.cast[0].free_hand(&mut self.one),
            "the hand stayed full"
        );
        let agreed = self.cast[0].agrees(&mut self.one, "after baking");
        ensure!(
            made && agreed && again == [Some(BREAD), Some(RAT)] && left == [None, None],
            "made {made}, agreed {agreed}, opened again with {again:?}, left {left:?}"
        );
        Ok(format!("{view}; a sandwich"))
    }

    fn order(&mut self, command: PetCommand) {
        let stamp = self.one.stamp();
        self.one.send(ClientCommand::Pet(
            stamp.on(PetRequest::Order {
                command,
                pet: self.one.world.pet_intent(),
                target: self
                    .one
                    .world
                    .target_intent()
                    .filter(|_| command.names_target()),
            }),
        ));
        self.one.rest(1.0);
    }

    fn pets(&mut self) -> Result<String> {
        let request_id = self
            .one
            .world
            .reserve_cast_producer_id()
            .context("no number for the cast")?;
        let (stamp, own) = (self.one.stamp(), self.one.own());
        self.one
            .send(ClientCommand::Casting(stamp.on(CastCommand::Spell {
                request_id,
                gem: 0,
                spell_id: PET,
                target_id: own,
            })));
        let pet =
            self.one
                .until("", 14.0, |player| {
                    player.world.pet_intent().and_then(|pet| {
                        Some((pet.spawn_id, player.world.pet()?.state.name.clone()))
                    })
                })
                .context("no pet came")?;
        println!("   the pet is {pet:?}");
        ensure!(
            count(&self.one, MALACHITE) == 4,
            "{} malachite left",
            count(&self.one, MALACHITE)
        );
        let mut told = Vec::new();
        for command in [
            PetCommand::Health,
            PetCommand::Sit,
            PetCommand::Stand,
            PetCommand::GuardHere,
            PetCommand::Follow,
            PetCommand::GuardMe,
            PetCommand::Leader,
        ] {
            self.one.pump();
            self.one.chat.clear();
            self.order(command);
            told.push(format!("{command:?}: {}", self.one.chat.join(" | ")));
        }
        // A creature for it to fight, which stands by the game master.
        self.master.rest(1.0);
        println!(
            "   the game master is at {:?}, the magician at {:?}, the pet at {:?}",
            self.master.world.player().map(|player| player.position),
            self.one.world.player().map(|player| player.position),
            self.one.world.pet().map(|pet| pet.state.position)
        );
        // The game master may hover, and what they call up appears beside them.
        if let Some(at) = self.one.world.player().map(|player| player.position) {
            self.order_up(None, &format!("#goto {} {} {}", at.x + 6.0, at.y, at.z));
            self.master.rest(1.5);
        }
        let before: Vec<u16> = self.master.world.spawns().keys().copied().collect();
        self.order_up(
            None,
            &format!("#npctypespawn {}", crate::chores::creature()),
        );
        let prey = self
            .master
            .until("", 5.0, |player| {
                player
                    .world
                    .spawns()
                    .values()
                    .map(|spawn| &spawn.state)
                    .find(|state| state.kind == SpawnKind::Npc && !before.contains(&state.spawn_id))
                    .map(|state| state.spawn_id)
            })
            .context("nothing to fight")?;
        self.one
            .until("", 4.0, |player| player.world.spawn(prey).map(|_| ()))
            .context("the prey is not in sight")?;
        select(&mut self.one, prey);
        self.one.pump();
        self.one.seen.clear();
        self.order(PetCommand::Attack);
        let blow = saw(&mut self.one, 8.0, "Damage(");
        self.order(PetCommand::BackOff);
        self.order_up(Some(prey), "#kill");
        self.one.pump();
        self.one.chat.clear();
        self.order(PetCommand::GetLost);
        let gone = self
            .one
            .until("", 6.0, |player| {
                (player.world.pet_intent().is_none()).then_some(())
            })
            .is_some();
        for line in &told {
            println!("   {line}");
        }
        let blow = blow.context("the pet never struck")?;
        ensure!(gone, "it would not leave");
        Ok(format!("{pet:?}; {}; gone", short(&blow, 160)))
    }

    fn training(&mut self) -> Result<String> {
        let before: Vec<u16> = self.master.world.spawns().keys().copied().collect();
        self.order_up(None, &format!("#npctypespawn {TRAINER}"));
        let trainer = self
            .master
            .until("", 5.0, |player| {
                player
                    .world
                    .spawns()
                    .values()
                    .map(|spawn| &spawn.state)
                    .find(|state| state.class == Some(32) && !before.contains(&state.spawn_id))
                    .map(|state| state.spawn_id)
            })
            .context("no trainer came")?;
        self.one
            .until("", 4.0, |player| player.world.spawn(trainer).map(|_| ()))
            .context("the trainer is not in sight")?;
        let train = |tour: &mut Self, request| {
            let stamp = tour.one.stamp();
            tour.one.send(ClientCommand::Skill(
                stamp.on(SkillCommand::Train { request }),
            ));
        };
        train(self, TrainingRequest::Open { trainer });
        let offer = self
            .one
            .until("", 5.0, |player| player.world.training().cloned())
            .with_context(|| format!("no offer; chat {:?}", self.one.chat))?;
        let id = self.cast[0].id.clone();
        let known = |skill: usize| {
            sql(&format!(
                "SELECT value FROM character_skills WHERE id={id} AND skill_id={skill}"
            ))
        };
        println!("   the offer: {:?}", offer.caps);
        // One the character has below the cap, and one new to them.
        let mut told = Vec::new();
        for skill in [31, 13, 14, 4, 24, 36, 0]
            .into_iter()
            .filter(|skill| {
                offer
                    .caps
                    .get(*skill)
                    .is_some_and(|cap| *cap > 0 && *cap < 255)
            })
            .take(4)
        {
            let (value, points) = (
                known(skill),
                sql(&format!("SELECT points FROM character_data WHERE id={id}")),
            );
            for _ in 0..2 {
                train(
                    self,
                    TrainingRequest::Train {
                        skill: skill as u32,
                    },
                );
                self.one.rest(0.8);
            }
            told.push(format!(
                "skill {skill} (up to {}): the database had {value} with {points} points",
                offer.caps[skill]
            ));
        }
        train(self, TrainingRequest::End);
        self.one.rest(1.0);
        self.order_up(Some(trainer), "#kill");
        let shown = format!("{:?}", self.one.world.training_points());
        let skills: Vec<String> = self
            .one
            .seen
            .iter()
            .filter(|text| text.starts_with("Training"))
            .cloned()
            .collect();
        // Skills and points are stored when the character is saved.
        self.order_up(Some(self.one.own()), "#save");
        self.one.rest(1.5);
        let points = sql(&format!("SELECT points FROM character_data WHERE id={id}"));
        for line in &told {
            println!("   {line}");
        }
        let agreed = self.cast[0].agrees(&mut self.one, "after training");
        ensure!(
            agreed && shown.contains(&points) && skills.len() > 2,
            "agreed {agreed}; points shown {shown}, stored {points}; {skills:?}"
        );
        Ok(format!(
            "points {shown}, stored {points}; {}",
            skills.join("; ")
        ))
    }

    fn advancement(&mut self) -> Result<String> {
        let stamp = self.one.stamp();
        self.one.send(ClientCommand::Advancement(
            stamp.on(AdvancementCommand::SetSplit { percentage: 40 }),
        ));
        self.one.rest(1.5);
        self.order_up(Some(self.one.own()), "#save");
        self.one.rest(1.5);
        let stored = sql(&format!(
            "SELECT e_percent_to_aa FROM character_data WHERE id={}",
            self.cast[0].id
        ));
        ensure!(stored == "40", "the server has {stored:?}");
        Ok(format!("stored {stored} %"))
    }

    fn surname(&mut self) -> Result<String> {
        let stamp = self.one.stamp();
        self.one
            .send(ClientCommand::Name(stamp.on(NameCommand::SetSurname {
                surname: "Bakerfield".into(),
            })));
        let answer = saw(&mut self.one, 6.0, "SurnameAnswer")?;
        self.order_up(Some(self.one.own()), "#save");
        self.one.rest(1.5);
        let stored = sql(&format!(
            "SELECT last_name FROM character_data WHERE id={}",
            self.cast[0].id
        ));
        ensure!(
            stored == "Bakerfield",
            "{answer}, but the server has {stored:?}"
        );
        Ok(format!("{answer}, stored {stored}"))
    }

    fn sacrifice(&mut self) -> Result<String> {
        let mut told = Vec::new();
        for accept in [false, true] {
            self.order_up(Some(self.one.own()), &format!("#castspell {SACRIFICE}"));
            let offer_id = self
                .one
                .until("", 6.0, |player| {
                    player.world.sacrifice().map(|offer| offer.id)
                })
                .with_context(|| format!("no question; accept {accept}"))?;
            let stamp = self.one.stamp();
            self.one.send(ClientCommand::Consent(
                stamp.on(ConsentCommand::Sacrifice { offer_id, accept }),
            ));
            self.one.world.dismiss_consent(offer_id);
            let died = self
                .one
                .until("", 4.0, |player| {
                    (player.world.is_dead() || !player.world.in_world()).then_some(())
                })
                .is_some();
            told.push(format!("accept {accept}: died {died}"));
            ensure!(died == accept, "{told:?}");
        }
        Ok(told.join(", "))
    }

    /// The corpses of the first character that this player sees.
    fn corpse(player: &mut Player, of: &str) -> Option<(u16, String, [f32; 2])> {
        player.until("", 8.0, |player| {
            player
                .world
                .spawns()
                .values()
                .map(|spawn| &spawn.state)
                .find(|state| state.kind == SpawnKind::PlayerCorpse && state.name.contains(of))
                .map(|state| {
                    (
                        state.spawn_id,
                        state.name.clone(),
                        [state.position.x, state.position.y],
                    )
                })
        })
    }

    /// Labmagi has died before Labwara's eyes at an earlier stop.
    fn corpses(&mut self) -> Result<String> {
        self.drag_and_summon(true)
    }

    /// The same corpse, once Labwara has been away and gets it in the list of
    /// all that is in the zone. The consent is still good.
    fn corpses_again(&mut self) -> Result<String> {
        self.two.camp();
        self.two.select(None, true)?;
        self.gather()?;
        self.drag_and_summon(false)
    }

    /// Labwara drags Labmagi's corpse, then its owner calls it back.
    fn drag_and_summon(&mut self, consent: bool) -> Result<String> {
        let found = Self::corpse(&mut self.two, "Labmagi").context("no corpse in sight")?;
        println!("   the corpse is {found:?}");
        let place = |player: &Player| {
            player.world.spawn(found.0).map(|spawn| {
                let at = spawn.state.position;
                [at.x, at.y]
            })
        };
        let moved = |from: Option<[f32; 2]>, to: Option<[f32; 2]>| match (from, to) {
            (Some(from), Some(to)) => (from[0] - to[0]).hypot(from[1] - to[1]),
            _ => 0.0,
        };
        aside(&mut self.two, 14.0);
        self.master.rest(0.5);
        let lay = place(&self.master);
        let mut given = "the consent is an older one".to_owned();
        if consent {
            let stamp = self.one.stamp();
            self.one
                .send(ClientCommand::Corpse(stamp.on(CorpseCommand::Consent {
                    name: self.two.name.clone(),
                    given: true,
                })));
            given = saw(&mut self.two, 6.0, "Consent(")?;
        }
        self.one.rest(0.5);
        self.two.pump();
        self.two.seen.clear();
        let stamp = self.two.stamp();
        self.two.send(ClientCommand::Corpse(
            stamp.on(CorpseCommand::Drag { spawn_id: found.0 }),
        ));
        let dragged = self
            .master
            .until("", 5.0, |player| {
                let far = moved(lay, place(player));
                (far > 4.0).then_some(far)
            })
            .with_context(|| {
                self.two.pump();
                format!(
                    "it did not move from {lay:?}; chat {:?}, saw {:?}",
                    self.two.chat, self.two.seen
                )
            })?;
        let shown = moved(lay, {
            self.two.rest(0.5);
            place(&self.two)
        });
        // The server lets it follow once the player is 20 units on.
        let behind = place(&self.master);
        aside(&mut self.two, 32.0);
        self.master.rest(0.8);
        let followed = moved(behind, place(&self.master));
        let stamp = self.two.stamp();
        self.two
            .send(ClientCommand::Corpse(stamp.on(CorpseCommand::Drop {
                spawn_id: Some(found.0),
            })));
        self.two.rest(0.6);
        let there = place(&self.master);
        // The owner may call it from 50 units away.
        aside(&mut self.one, 10.0);
        self.one.pump();
        self.one.seen.clear();
        let stamp = self.one.stamp();
        self.one.send(ClientCommand::Corpse(
            stamp.on(CorpseCommand::Summon { spawn_id: found.0 }),
        ));
        let summoned = self
            .master
            .until("", 5.0, |player| {
                let far = moved(there, place(player));
                (far > 4.0).then_some(far)
            })
            .with_context(|| {
                self.one.pump();
                format!(
                    "it did not come from {there:?}; chat {:?}, saw {:?}",
                    self.one.chat, self.one.seen
                )
            })?;
        Ok(format!(
            "{} {:?}; {given}; dragged {dragged:.1} (who dragged it sees {shown:.1}), followed {followed:.1}; {:?}; summoned {summoned:.1}",
            found.0, found.1, self.two.chat
        ))
    }

    fn resurrection(&mut self) -> Result<String> {
        // Somebody killed, for a corpse that has experience to give back.
        // Only corpses count: the new one takes the player's own spawn ID.
        let spawns = self.master.world.spawns().values();
        let old: Vec<u16> = spawns
            .map(|spawn| &spawn.state)
            .filter(|state| state.kind == SpawnKind::PlayerCorpse)
            .map(|state| state.spawn_id)
            .collect();
        self.one.pump();
        let admissions = self.one.admissions;
        self.order_up(Some(self.one.own()), "#damage 32000");
        self.one
            .until("", 6.0, |player| {
                (player.admissions > admissions
                    || player.world.is_dead()
                    || !player.world.in_world())
                .then_some(())
            })
            .context("the blow did not kill")?;
        self.gather()?;
        let corpse = self
            .master
            .until("", 8.0, |player| {
                player
                    .world
                    .spawns()
                    .values()
                    .map(|spawn| &spawn.state)
                    .find(|state| {
                        state.kind == SpawnKind::PlayerCorpse
                            && state.name.contains("Labmagi")
                            && !old.contains(&state.spawn_id)
                    })
                    .map(|state| (state.spawn_id, state.name.clone()))
            })
            .context("no new corpse in sight")?;
        let id = self.cast[0].id.clone();
        let experience = || sql(&format!("SELECT exp FROM character_data WHERE id={id}"));
        self.order_up(Some(self.one.own()), "#save");
        let before = experience();
        let mut told = Vec::new();
        for accept in [false, true] {
            self.order_up(Some(corpse.0), &format!("#castspell {RESURRECTION}"));
            let offer_id = self
                .one
                .until("", 8.0, |player| {
                    player.world.resurrection().map(|offer| offer.id)
                })
                .with_context(|| {
                    format!(
                        "no question, accept {accept}; the master read {:?}",
                        self.master.chat
                    )
                })?;
            self.one.seen.clear();
            let stamp = self.one.stamp();
            self.one.send(ClientCommand::Answer(
                stamp.on(AnswerCommand::Resurrection { offer_id, accept }),
            ));
            self.one.world.dismiss_consent(offer_id);
            self.one.rest(4.0);
            told.push(format!(
                "accept {accept}: {}",
                short(&self.one.seen.join(" / "), 600)
            ));
        }
        self.one
            .until("", 20.0, |player| player.world.in_world().then_some(()))
            .context("not in the zone afterwards")?;
        self.order_up(Some(self.one.own()), "#save");
        self.one.rest(1.5);
        let after = experience();
        let shown: Vec<_> = self.one.world.buffs().effects().keys().copied().collect();
        let slots: Vec<_> = self
            .one
            .world
            .buffs()
            .slots()
            .map(|slots| {
                slots
                    .iter()
                    .map(|(slot, buff)| (*slot, buff.spell_id))
                    .collect()
            })
            .unwrap_or_default();
        self.master.chat.clear();
        self.order_up(Some(self.one.own()), "#show buffs");
        let position = self.one.world.player().map(|player| player.position);
        println!("   {told:?}");
        ensure!(
            before.parse::<u64>().ok() < after.parse::<u64>().ok(),
            "experience {before} to {after}"
        );
        Ok(format!(
            "experience {before} to {after}; at {position:?}; effects shown {shown:?}, slots {slots:?}; the server says {:?}",
            self.master.chat
        ))
    }

    fn dueling(&mut self) -> Result<String> {
        let mut told = Vec::new();
        for accept in [false, true] {
            for player in [&mut self.one, &mut self.two] {
                player.pump();
                player.seen.clear();
            }
            let stamp = self.one.stamp();
            let target = self.two.own();
            select(&mut self.one, target);
            self.one.send(ClientCommand::Duel(
                stamp.on(DuelCommand::Challenge { target }),
            ));
            let offer_id = self
                .two
                .until("", 5.0, |player| player.world.duel().map(|duel| duel.id))
                .with_context(|| format!("no challenge arrived, accept {accept}"))?;
            let stamp = self.two.stamp();
            self.two.send(ClientCommand::Duel(stamp.on(if accept {
                DuelCommand::Answer { offer_id, accept }
            } else {
                DuelCommand::Decline
            })));
            self.two.world.dismiss_consent(offer_id);
            self.one.rest(1.5);
            self.two.rest(0.2);
            let news = |player: &Player| {
                player
                    .seen
                    .iter()
                    .filter(|text| text.starts_with("Duel"))
                    .cloned()
                    .collect::<Vec<_>>()
                    .join(", ")
            };
            told.push(format!(
                "accept {accept}: one {}; two {}",
                news(&self.one),
                news(&self.two)
            ));
        }
        let all = told.join("; ");
        ensure!(all.contains("TurnedDown") && all.contains("Begun"), "{all}");
        Ok(all)
    }

    /// A door four steps away, opened and closed again, as both see it.
    fn doors(&mut self) -> Result<String> {
        let at = self.one.world.player().context("no player")?.position;
        let now = std::time::Instant::now();
        let (door_id, distance) = self
            .one
            .world
            .doors()
            .entries()
            .keys()
            .filter_map(|id| Some((*id, self.one.world.doors().use_distance(*id, at, now)?)))
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .context("no door in the zone")?;
        let mut told = Vec::new();
        for _ in 0..2 {
            for player in [&mut self.one, &mut self.two] {
                player.pump();
                player.seen.clear();
            }
            let stamp = self.one.stamp();
            self.one
                .send(ClientCommand::Door(stamp.on(DoorCommand::Click {
                    door_id,
                    point: None,
                })));
            let own = saw(&mut self.one, 4.0, "Doors(Move")?;
            let other = saw(&mut self.two, 4.0, "Doors(Move")?;
            ensure!(own == other, "{own} against {other}");
            told.push(own);
            self.one.rest(1.5);
        }
        ensure!(told[0] != told[1], "twice the same: {told:?}");
        Ok(format!("door {door_id} at {distance:.1}: {told:?}"))
    }

    fn inspecting(&mut self) -> Result<String> {
        let other = self.two.own();
        select(&mut self.one, other);
        let target = self
            .one
            .world
            .target_intent()
            .context("the target is not known")?;
        let stamp = self.one.stamp();
        self.one.send(ClientCommand::Inspect(
            stamp.on(InspectCommand::Player { target }),
        ));
        let view = self
            .one
            .until("", 6.0, |player| {
                player
                    .seen
                    .iter()
                    .find(|text| {
                        text.starts_with("PlayerInspection") || text.contains("InspectAnswer")
                    })
                    .cloned()
            })
            .with_context(|| format!("no view; chat {:?}", self.one.chat))?;
        Ok(short(&view, 260))
    }

    /// Founded by the game master, joined by invitation, left again.
    fn guild(&mut self) -> Result<String> {
        self.order_up(None, "#guild create Labmagi Lab Bakers");
        self.one.rest(2.0);
        let founded = sql("SELECT id,name,leader FROM guilds WHERE name='Lab Bakers'");
        ensure!(!founded.is_empty(), "no guild; {:?}", self.master.chat);
        let members = || {
            sql(
                "SELECT GROUP_CONCAT(CONCAT(c.name,':',m.`rank`) ORDER BY c.name) FROM guild_members m \
                 JOIN character_data c ON c.id=m.char_id JOIN guilds g ON g.id=m.guild_id \
                 WHERE g.name='Lab Bakers'",
            )
        };
        let mut told = vec![format!("founded {founded}: {}", members())];
        for (accept, answer) in [(false, InviteAnswer::Decline), (true, InviteAnswer::Accept)] {
            let name = self.two.name.clone();
            let other = self.two.own();
            select(&mut self.one, other);
            let stamp = self.one.stamp();
            self.one
                .send(ClientCommand::Guild(stamp.on(GuildCommand::Invite {
                    name,
                    officer: false,
                })));
            let invitation = self
                .two
                .until("", 5.0, |player| {
                    player
                        .world
                        .take_guild_invitation()
                        .map(|invitation| invitation.inviter)
                })
                .with_context(|| {
                    format!(
                        "no invitation arrived, accept {accept}; the inviter read {:?}",
                        self.one.chat
                    )
                })?;
            let stamp = self.two.stamp();
            self.two
                .send(ClientCommand::Guild(stamp.on(GuildCommand::AnswerInvite {
                    inviter: invitation,
                    answer,
                })));
            self.two.rest(2.5);
            self.one.rest(0.2);
            told.push(format!("accept {accept}: {}", members()));
        }
        ensure!(
            told[2].contains("Labwara") && !told[1].contains("Labwara"),
            "{told:?}"
        );
        self.one.send(ClientCommand::SendChat(OutboundChat::Guild(
            "hello lab guild".into(),
        )));
        let read = heard(&mut self.two, 5.0, "hello lab guild")?;
        told.push(read);
        let stamp = self.two.stamp();
        self.two
            .send(ClientCommand::Guild(stamp.on(GuildCommand::Remove {
                name: self.two.name.clone(),
            })));
        self.two.rest(2.5);
        let left = members();
        told.push(format!("after leaving: {left}"));
        ensure!(!left.contains("Labwara"), "{told:?}");
        Ok(told.join("; "))
    }

    /// The player's health as the server last told it.
    fn health(&mut self) -> i32 {
        self.one.pump();
        self.one.reported.map_or(0, |(now, _)| now)
    }

    fn fall(&mut self, amount: u32) {
        let stamp = self.one.stamp();
        self.one.send(ClientCommand::Hazard(stamp.on(
            HazardCommand::Environmental {
                hazard: Hazard::Falling,
                amount,
                safe_fall: false,
            },
        )));
    }

    fn falling(&mut self) -> Result<String> {
        self.order_up(Some(self.one.own()), "#set hp_full");
        self.one.rest(1.0);
        let before = self.health();
        self.two.pump();
        self.two.seen.clear();
        self.fall(60);
        self.one.rest(8.0);
        let after = self.health();
        ensure!(
            (before - 60..=before - 30).contains(&after),
            "{before} to {after}"
        );
        Ok(format!("{before} to {after} (some of it grows back)"))
    }

    /// Offered twice, refused once, then across to another zone.
    fn translocation(&mut self) -> Result<String> {
        let mut told = Vec::new();
        // The way home is within this zone, so first some steps away from it.
        aside(&mut self.one, 30.0);
        for accept in [false, true] {
            let place = |player: &Player| {
                player
                    .world
                    .player()
                    .map(|player| [player.position.x, player.position.y])
            };
            let from = place(&self.one);
            self.order_up(Some(self.one.own()), &format!("#castspell {TRANSLOCATE}"));
            let offer_id = self
                .one
                .until("", 8.0, |player| {
                    player.world.translocate().map(|offer| offer.id)
                })
                .with_context(|| format!("no question, accept {accept}; {:?}", self.master.chat))?;
            let before = self.one.admissions;
            self.one.pump();
            self.one.seen.clear();
            let stamp = self.one.stamp();
            self.one.send(ClientCommand::Consent(
                stamp.on(ConsentCommand::Translocate { offer_id, accept }),
            ));
            self.one.world.dismiss_consent(offer_id);
            let gone = self
                .one
                .until("", if accept { 40.0 } else { 5.0 }, |player| {
                    let news = player.seen.iter();
                    let moved = news.into_iter().any(|line| line.contains("Relocated"));
                    (player.world.in_world() && (player.admissions > before || moved)).then_some(())
                })
                .is_some();
            let seen = self.master.world.spawn(self.one.own());
            told.push(format!(
                "accept {accept}: went {gone} from {from:?} to {:?}, zoned {}, others see {:?}",
                self.one.world.player().map(|player| player.position),
                self.one.admissions > before,
                seen.map(|spawn| spawn.state.position)
            ));
            ensure!(gone == accept, "{told:?}");
        }
        Ok(told.join("; "))
    }

    /// More than the character has: a death nobody dealt.
    fn deadly_fall(&mut self) -> Result<String> {
        self.fall(30_000);
        let died = self
            .one
            .until("", 6.0, |player| {
                (player.world.is_dead() || !player.world.in_world()).then_some(())
            })
            .is_some();
        self.gather()?;
        ensure!(died, "still alive with {:?}", self.one.reported);
        Ok(format!(
            "back at {:?}",
            self.one.world.player().map(|player| player.position)
        ))
    }

    /// A bangle with hit points, just put on: at 20 points with it the
    /// server's report is below nothing, and nobody dies of that. At -7 the
    /// blood runs out one point at a time.
    fn bleeding_out(&mut self) -> Result<String> {
        self.bleeds("#giveitem 5704", true)
    }

    /// The same without any gear put on in this zone.
    fn bleeding_out_again(&mut self) -> Result<String> {
        self.bleeds("", false)
    }

    fn bleeds(&mut self, gift: &str, wears: bool) -> Result<String> {
        let own = self.two.own();
        self.two.rest(1.0);
        if wears {
            self.order_up(Some(own), gift);
            self.two
                .until("", 5.0, |player| {
                    player
                        .world
                        .inventory()
                        .items()
                        .contains_key(&CURSOR)
                        .then_some(())
                })
                .context("no gift on the cursor")?;
            self.two.move_item(
                CURSOR,
                InventorySlot(1),
                eq_client_core::inventory::MoveQuantity::Whole,
            )?;
            self.two.rest(1.0);
        }
        let admissions = self.two.admissions;
        self.order_up(Some(own), "#set hp 20");
        self.two.rest(13.0);
        let alive = self.two.admissions == admissions && !self.two.world.is_dead();
        ensure!(
            alive,
            "dead at 20 hit points; reported {:?}",
            self.two.reported
        );
        let report = self.two.reported;
        self.two.seen.clear();
        self.two.loud = true;
        self.order_up(Some(own), "#set hp -7");
        let began = std::time::Instant::now();
        let died = self
            .two
            .until("", 60.0, |player| {
                (player.admissions > admissions || player.world.is_dead()).then_some(())
            })
            .is_some();
        let took = began.elapsed().as_secs_f32();
        self.two.loud = false;
        let last = self.two.reported;
        self.two.rest(3.0);
        self.order_up(None, "#show buffs");
        let home = self
            .two
            .until("", 60.0, |player| {
                (player.admissions > admissions && player.world.in_world()).then_some(())
            })
            .is_some();
        ensure!(
            died,
            "still there after a minute; first {report:?}, then {last:?}"
        );
        ensure!(home, "died after {took:.1} s, but never came home");
        Ok(format!(
            "alive at {report:?}; died {took:.1} s after, at {last:?}; home again"
        ))
    }
}
