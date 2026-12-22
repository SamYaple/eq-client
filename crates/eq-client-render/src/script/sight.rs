//! The script language's fields, read from what the player's windows show.

use eq_client_core::world::ClientWorld;

use super::language::{Coin, Field, Observe, TaskPart, TimePart, Value};

/// What the player's windows draw on: the world, the installation's spell
/// names and linked timers, the installed client's clock and the moment.
pub(in crate::script) struct Sight<'a> {
    pub world: &'a ClientWorld,
    pub spells: Option<&'a crate::spellbook::SpellNames>,
    pub clock: eq_client_assets::clock::ClientClock,
    pub now: std::time::Instant,
    /// The chat window's history, for the tells it shows.
    pub chat: Option<&'a crate::chat::ChatState>,
    /// Newest chat line `seen_text` looks past.
    pub text_mark: u64,
    /// The Options window's Filters page, for the mode each row shows.
    pub filters: Option<&'a eq_client_core::chat_filters::ChatFilters>,
    /// Local controller status from its last input frame, never server outcomes.
    pub motion: Option<&'a crate::motion::Controls>,
    /// The windows open, for the inventory's and each bag's.
    pub shown: Option<&'a crate::windows::Shown>,
    pub pack_lines: [Option<&'a str>; 4],
}

impl Sight<'_> {
    fn pack_line(&self, index: usize) -> Value {
        if self
            .shown
            .is_some_and(|windows| windows.displayed(crate::windows::WindowId::Options))
        {
            self.pack_lines[index].map_or(Value::Unknown, |text| Value::Text(text.into()))
        } else {
            Value::Unknown
        }
    }
}

impl Observe for Sight<'_> {
    fn seen_text(&self, text: &str) -> Value {
        self.chat.map_or(Value::Unknown, |chat| {
            Value::Bool(seen_since(chat, self.text_mark, text))
        })
    }

    fn read(&self, field: Field) -> Value {
        let sight = self;
        let world = sight.world;
        if !matches!(
            field,
            Field::Ready
                | Field::PackTitle
                | Field::PackName
                | Field::PackPriority
                | Field::PackStatus
                | Field::MeleeState
                | Field::MeleeReason
                | Field::MeleeFacing
                | Field::MeleeProposed
        ) && !world.in_world()
        {
            return if world.session_id().is_some() {
                Value::Stale
            } else {
                Value::Unknown
            };
        }
        let number = |value: Option<i64>| value.map_or(Value::Unknown, Value::Int);
        let vitals = world.vitals();
        match field {
            Field::MeleeState => sight.motion.map_or(Value::Unknown, |motion| {
                Value::Text(motion.melee_status().0.into())
            }),
            Field::MeleeReason => sight.motion.map_or(Value::Unknown, |motion| {
                Value::Text(motion.melee_status().1.into())
            }),
            Field::MeleeFacing => sight.motion.map_or(Value::Unknown, |motion| {
                Value::Text(motion.melee_facing_owner().into())
            }),
            Field::MeleeProposed => sight.motion.map_or(Value::Unknown, |motion| {
                Value::Bool(motion.melee_proposed())
            }),
            Field::MeleeAdmission => sight
                .motion
                .and_then(crate::motion::Controls::melee_admission)
                .map_or(Value::Unknown, |id| Value::Text(id.to_string().into())),
            Field::MeleeTarget => number(
                sight
                    .motion
                    .and_then(|motion| motion.melee_status().2)
                    .map(i64::from),
            ),
            Field::Ready => Value::Bool(world.in_world()),
            Field::PackTitle => sight.pack_line(0),
            Field::PackName => sight.pack_line(1),
            Field::PackPriority => sight.pack_line(2),
            Field::PackStatus => sight.pack_line(3),
            Field::Zone if world.zone().is_empty() => Value::Unknown,
            Field::Zone => Value::Text(world.zone().into()),
            Field::Level => number(world.player().map(|player| i64::from(player.level))),
            Field::ReportedHp => number(vitals.reported_hp.map(|hp| i64::from(hp.current))),
            Field::ReportedHpMax => number(vitals.reported_hp.map(|hp| i64::from(hp.maximum))),
            Field::Mana => number(vitals.mana.map(i64::from)),
            Field::Endurance => number(vitals.endurance.map(i64::from)),
            Field::TargetSelected
            | Field::TargetName
            | Field::TargetHpPercent
            | Field::TargetCon
            | Field::TargetKind
            | Field::TargetDistance
            | Field::TargetMoving => target(field, world),
            Field::PetPresent | Field::PetName | Field::PetHpPercent => pet(field, world),
            Field::HpPercent
            | Field::Posture
            | Field::Casting
            | Field::Stunned
            | Field::LocX
            | Field::LocY
            | Field::LocZ
            | Field::ExpPercent
            | Field::Coin(_) => player(field, world),
            Field::GemSpell(_) | Field::GemReady(_) => gem_of(field, sight),
            Field::Time(part) => time(part, sight),
            Field::GroupPresent
            | Field::GroupCount
            | Field::GroupName(_)
            | Field::GroupHpPercent(_) => group(field, world),
            Field::BuffCount | Field::BuffSpell(_) => buff_of(field, sight),
            Field::LastTell | Field::LastTellFrom => tell(field, sight),
            Field::LastLine => last_line(sight),
            Field::OfferedCount
            | Field::OfferedGeneration
            | Field::Offered(..)
            | Field::JournalCount
            | Field::Journal(..) => task(field, world),
            Field::Filter(category) => filter_mode(category, sight),
            Field::InventoryOpen
            | Field::CursorName
            | Field::CursorCount
            | Field::ItemName(_)
            | Field::ItemCount(_)
            | Field::IsBag(_)
            | Field::BagSize(_)
            | Field::BagOpen(_) => inventory(field, sight),
        }
    }
}

/// The task windows: the offer the player hasn't answered and the journal's
/// entries, in the order their lists show. No offer counts 0 tasks; a row
/// past the last is unknown, and so is the time of a task whose window shows
/// a word in its place.
fn task(field: Field, world: &ClientWorld) -> Value {
    let int = |value: Option<u64>| {
        value
            .and_then(|value| i64::try_from(value).ok())
            .map_or(Value::Unknown, Value::Int)
    };
    let part = |part, id: u32, title: &str, seconds: Option<u64>| match part {
        TaskPart::Id => Value::Int(i64::from(id)),
        TaskPart::Title => Value::Text(title.into()),
        TaskPart::Seconds => int(seconds),
    };
    let offer = world.task_offer();
    let journal = world.task_journal();
    match field {
        Field::OfferedCount => {
            int(u64::try_from(offer.map_or(0, |offer| offer.offers.tasks.len())).ok())
        }
        Field::OfferedGeneration => int(offer.map(|offer| offer.generation)),
        Field::Offered(place, wanted) => offer
            .and_then(|offer| offer.offers.tasks.get(usize::from(place)))
            .map_or(Value::Unknown, |task| {
                let seconds = Some(u64::from(task.duration_seconds)).filter(|&seconds| seconds > 0);
                part(wanted, task.task_id, &task.title, seconds)
            }),
        Field::JournalCount => int(u64::try_from(journal.entries().len()).ok()),
        Field::Journal(place, wanted) => crate::task_journal::ordered(journal)
            .get(usize::from(place))
            .map_or(Value::Unknown, |entry| {
                let left = entry.seconds_left(crate::task_journal::unix_now());
                let task = &entry.description;
                part(wanted, task.task_id, &task.title, left)
            }),
        _ => Value::Unknown,
    }
}

/// The inventory and bag windows: what each carried place and the cursor
/// hold, which packs hold bags, and which windows are open. Unknown before
/// the server's inventory arrives, and stale while a correction is owed.
fn inventory(field: Field, sight: &Sight) -> Value {
    use eq_client_core::inventory::InventorySlot;
    let window = |id| {
        sight
            .shown
            .map_or(Value::Unknown, |shown| Value::Bool(shown.is_open(id)))
    };
    if field == Field::InventoryOpen {
        return window(crate::windows::WindowId::Inventory);
    }
    let items = sight.world.inventory();
    if !items.received() {
        return Value::Unknown;
    }
    if items.stale() {
        return Value::Stale;
    }
    let at = |slot: i32| items.items().get(&InventorySlot(slot));
    let name = |item: Option<&eq_client_core::inventory::InventoryItem>| {
        Value::Text(item.map_or("", |item| item.details.name.as_str()).into())
    };
    let count = |item: Option<&eq_client_core::inventory::InventoryItem>| {
        Value::Int(item.map_or(0, |item| i64::from(item.stack_count.unwrap_or(1))))
    };
    let bag = |pack: u8| {
        at(super::language::Place { pack, cell: None }.slot()).filter(|item| item.bag_slots > 0)
    };
    match field {
        Field::CursorName => name(at(InventorySlot::CURSOR.0)),
        Field::CursorCount => count(at(InventorySlot::CURSOR.0)),
        Field::ItemName(place) => name(at(place.slot())),
        Field::ItemCount(place) => count(at(place.slot())),
        Field::IsBag(pack) => Value::Bool(bag(pack).is_some()),
        Field::BagSize(pack) => Value::Int(bag(pack).map_or(0, |bag| i64::from(bag.bag_slots))),
        Field::BagOpen(pack) => match bag(pack) {
            Some(bag) => window(crate::windows::WindowId::Bag(bag.slot.0)),
            None => Value::Bool(false),
        },
        _ => Value::Unknown,
    }
}

/// A gem as the gem bar shows it: its spell's name, unknown when empty,
/// and whether it is lit, which is the gem bar's own rule: nothing being
/// cast or awaiting the server, and the spell's reuse and any linked
/// timer run out. An empty gem is never ready.
fn gem_of(field: Field, sight: &Sight) -> Value {
    let (Field::GemSpell(gem) | Field::GemReady(gem)) = field else {
        return Value::Unknown;
    };
    let spell = sight.world.gems().get(usize::from(gem)).copied().flatten();
    if matches!(field, Field::GemSpell(_)) {
        return match (spell, sight.spells) {
            (Some(spell), Some(names)) => Value::Text(names.label(spell).into()),
            _ => Value::Unknown,
        };
    }
    let casting = sight.world.casting();
    let Some(spell) = spell else {
        return Value::Bool(false);
    };
    if casting.cast.is_some() || casting.pending.is_some() || sight.world.book_request_pending() {
        return Value::Bool(false);
    }
    let linked = sight.spells.and_then(|names| names.linked_timer(spell));
    casting
        .gem_wait(gem, spell, linked, sight.now)
        .map_or(Value::Unknown, |wait| Value::Bool(wait.is_zero()))
}

/// The time in Norrath as `/time` tells it: the hour as the installed
/// client names it, from 0 for 12 AM to 23 for 11 PM, then the minute, day,
/// month and year. Unknown before the server gives the time, and in a zone
/// where the client says the time can't be told.
fn time(part: TimePart, sight: &Sight) -> Value {
    let timeless = eq_client_core::zones::number(sight.world.zone())
        .and_then(|zone| sight.clock.timeless(zone))
        .is_some();
    let Some(time) = sight.world.game_time(sight.now).filter(|_| !timeless) else {
        return Value::Unknown;
    };
    Value::Int(match part {
        TimePart::Hour => i64::from(sight.clock.shown_hour(time.hour)),
        TimePart::Minute => i64::from(time.minute),
        TimePart::Day => i64::from(time.day),
        TimePart::Month => i64::from(time.month),
        TimePart::Year => i64::from(time.year),
    })
}

/// The group window: whether the player is in a group, how many others
/// it holds, and each other's name and health, unknown while they are
/// out of view.
fn group(field: Field, world: &ClientWorld) -> Value {
    let group = world.group();
    match field {
        Field::GroupPresent => Value::Bool(group.is_some()),
        Field::GroupCount => Value::Int(group.map_or(0, |group| {
            i64::try_from(group.members.len()).unwrap_or(i64::MAX)
        })),
        Field::GroupName(place) => world
            .group_place(usize::from(place))
            .map_or(Value::Unknown, |name| Value::Text(name.into())),
        Field::GroupHpPercent(place) => world
            .group_health(usize::from(place))
            .map_or(Value::Unknown, |percent| Value::Int(i64::from(percent))),
        _ => Value::Unknown,
    }
}

/// The effects window: how many icons it draws, and each one's spell in
/// the order it draws them. Unknown before the server lists them.
fn buff_of(field: Field, sight: &Sight) -> Value {
    let tracker = sight.world.buffs();
    let Some(slots) = tracker.slots() else {
        return Value::Unknown;
    };
    let (slotted, unslotted) = crate::buffs::drawn_order(slots, tracker);
    let spells = slotted
        .iter()
        .filter_map(|(slot, modelled)| {
            modelled
                .map(u32::from)
                .or_else(|| slots.get(slot).map(|buff| buff.spell_id))
        })
        .chain(unslotted.iter().map(|spell| u32::from(*spell)));
    match field {
        Field::BuffSpell(place) => match (spells.clone().nth(usize::from(place)), sight.spells) {
            (Some(spell), Some(names)) => Value::Text(names.label(spell).into()),
            _ => Value::Unknown,
        },
        _ => Value::Int(i64::try_from(spells.count()).unwrap_or(i64::MAX)),
    }
}

/// The last tell the chat window shows, and who sent it; unknown before
/// one arrives.
fn tell(field: Field, sight: &Sight) -> Value {
    let Some(chat) = sight.chat else {
        return Value::Unknown;
    };
    let lines = chat.history.lines(eq_client_core::chat::ChatTab::All);
    let last = lines.iter().rev().find_map(|(_, line)| {
        (line.channel == eq_client_core::chat::ChannelName::Tell
            && line.source == eq_client_core::chat::Source::Server)
            .then_some(line)
            .zip(line.sender.as_deref().filter(|sender| !sender.is_empty()))
    });
    match (field, last) {
        (Field::LastTell, Some((line, _))) => Value::Text(line.message.text.as_str().into()),
        (_, Some((_, sender))) => Value::Text(sender.into()),
        _ => Value::Unknown,
    }
}

/// Whether a chat line newer than the mark holds the text, ignoring case:
/// any line the chat window's All tab keeps, what the player says included.
pub(in crate::script) fn seen_since(chat: &crate::chat::ChatState, mark: u64, text: &str) -> bool {
    let text = text.to_lowercase();
    chat.history
        .arrivals(eq_client_core::chat::ChatTab::All)
        .iter()
        .rev()
        .take_while(|arrival| arrival.id > mark)
        .any(|arrival| arrival.line.message.text.to_lowercase().contains(&text))
}

/// The newest line the chat window's All tab shows; empty before any.
fn last_line(sight: &Sight) -> Value {
    sight.chat.map_or(Value::Unknown, |chat| {
        let lines = chat.history.lines(eq_client_core::chat::ChatTab::All);
        Value::Text(
            lines
                .last()
                .map_or("", |(_, line)| line.message.text.as_str())
                .into(),
        )
    })
}

/// The player's own fields, as the HUD and windows show them.
fn player(field: Field, world: &ClientWorld) -> Value {
    use eq_client_core::money::CoinPlace;
    let number = |value: Option<i64>| value.map_or(Value::Unknown, Value::Int);
    let Some(player) = world.player() else {
        return Value::Unknown;
    };
    let id = player.spawn_id;
    // `/loc` shows each to two places; a script reads the nearest whole
    // number, never more than the line gives.
    #[expect(
        clippy::cast_possible_truncation,
        reason = "a zone's coordinates are far inside i64"
    )]
    let loc = |value: f32| Value::Int(value.round() as i64);
    match field {
        Field::HpPercent => number(world.health(id).map(i64::from)),
        Field::Posture => world.posture(id).map_or(Value::Unknown, |posture| {
            posture_word(posture).map_or(Value::Unknown, |word| Value::Text(word.into()))
        }),
        Field::Casting => Value::Bool(world.casting_of(id).is_some()),
        Field::Stunned => Value::Bool(world.is_stunned()),
        Field::LocX => loc(player.position.x),
        Field::LocY => loc(player.position.y),
        Field::LocZ => loc(player.position.z),
        // The experience bar's fill, in whole percent, rounded down.
        #[expect(
            clippy::cast_possible_truncation,
            reason = "a ratio from 0 to 1 times 100"
        )]
        Field::ExpPercent => number(
            world
                .vitals()
                .experience_ratio()
                .map(|ratio| (ratio.clamp(0.0, 1.0) * 100.0).floor() as i64),
        ),
        Field::Coin(coin) => number(world.coins_in(CoinPlace::Purse).map(|coins| {
            i64::from(match coin {
                Coin::Platinum => coins.platinum,
                Coin::Gold => coins.gold,
                Coin::Silver => coins.silver,
                Coin::Copper => coins.copper,
            })
        })),
        _ => Value::Unknown,
    }
}

/// The pet window's fields. No pet is `pet.present` false; its name and
/// health are then unknown.
fn pet(field: Field, world: &ClientWorld) -> Value {
    let pet = world.pet();
    match field {
        Field::PetPresent => Value::Bool(pet.is_some()),
        Field::PetName => pet.map_or(Value::Unknown, |pet| {
            Value::Text(eq_client_core::entities::display_name(&pet.state.name).into())
        }),
        Field::PetHpPercent => pet
            .and_then(|pet| world.health(pet.state.spawn_id))
            .map_or(Value::Unknown, |percent| Value::Int(i64::from(percent))),
        _ => Value::Unknown,
    }
}

/// Slowest reported speed, in units per second, a target counts as moving at.
const MOVING: f32 = 0.1;

fn target(field: Field, world: &ClientWorld) -> Value {
    if world.target_stale() {
        return Value::Stale;
    }
    let Some(intent) = world.target_intent() else {
        return Value::Unknown;
    };
    if field == Field::TargetSelected {
        return Value::Bool(intent.spawn_id.is_some());
    }
    let Some(id) = intent.spawn_id else {
        return Value::Unknown;
    };
    let Some(spawn) = world.spawn(id) else {
        return Value::Unknown;
    };
    match field {
        Field::TargetHpPercent => world
            .health(id)
            .map_or(Value::Unknown, |percent| Value::Int(i64::from(percent))),
        // The color a consider gave, as the target's name shows it; none
        // before the player considers it.
        Field::TargetCon => world
            .consider_color(id)
            .and_then(con_word)
            .map_or(Value::Unknown, |word| Value::Text(word.into())),
        Field::TargetKind => {
            kind_word(spawn.state.kind).map_or(Value::Unknown, |word| Value::Text(word.into()))
        }
        // As far as `/loc` and the target's last reported place tell it,
        // to the nearest whole unit.
        #[expect(
            clippy::cast_possible_truncation,
            reason = "a zone's distances are far inside i64"
        )]
        Field::TargetDistance => world.player().map_or(Value::Unknown, |player| {
            let (from, to) = (player.position, spawn.state.position);
            let distance = (to.x - from.x).hypot(to.y - from.y).hypot(to.z - from.z);
            Value::Int(distance.round() as i64)
        }),
        // Whether the server last reported it on the move, as its walk or
        // run shows it: forward input, or a velocity. Newer `EQEmu` servers
        // send no velocity and move their spawns on the input alone. A
        // rooted or standing target reports neither.
        Field::TargetMoving => {
            let [x, y, z] = spawn.state.velocity;
            Value::Bool(spawn.state.forward != 0.0 || x.hypot(y).hypot(z) > MOVING)
        }
        _ => Value::Text(eq_client_core::entities::display_name(&spawn.state.name).into()),
    }
}

/// A Filters page row's mode, as its label says it: `show`, `hide`, `mine`
/// or `group`; unknown where the playing generation's page has no such row.
fn filter_mode(category: eq_client_core::filters::FilterCategory, sight: &Sight) -> Value {
    let Some(filters) = sight.filters else {
        return Value::Unknown;
    };
    if category.modes(sight.world.generation()).is_empty() {
        return Value::Unknown;
    }
    Value::Text(filters.get(category).key().into())
}

/// A posture as a script reads it; none for one the client can't name.
const fn posture_word(posture: eq_client_core::PostureState) -> Option<&'static str> {
    use eq_client_core::PostureState;
    Some(match posture {
        PostureState::Standing => "standing",
        PostureState::Frozen => "frozen",
        PostureState::Looting => "looting",
        PostureState::Bandaging => "bandaging",
        PostureState::Sitting => "sitting",
        PostureState::Ducking => "ducking",
        PostureState::Lying => "lying",
        PostureState::Unknown(_) => return None,
    })
}

/// A consider's color as a script reads it.
const fn con_word(color: eq_client_core::combat::ConColor) -> Option<&'static str> {
    use eq_client_core::combat::ConColor;
    Some(match color {
        ConColor::Gray => "gray",
        ConColor::Green => "green",
        ConColor::LightBlue => "light_blue",
        ConColor::Blue => "blue",
        ConColor::White => "white",
        ConColor::Yellow => "yellow",
        ConColor::Red => "red",
        ConColor::Other(_) => return None,
    })
}

/// What a spawn is, as its name's color and the target window tell it.
const fn kind_word(kind: eq_client_core::SpawnKind) -> Option<&'static str> {
    use eq_client_core::SpawnKind;
    Some(match kind {
        SpawnKind::Player => "player",
        SpawnKind::Npc => "npc",
        SpawnKind::PlayerCorpse | SpawnKind::NpcCorpse => "corpse",
        SpawnKind::Unknown(_) => return None,
    })
}

#[cfg(test)]
mod tests;
