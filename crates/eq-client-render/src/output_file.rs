//! `/outputfile`, which writes the character's inventory or spellbook to a
//! text file (audit bead G18, read eq-3b9 of the Titanium program's handler
//! 0x465f51).
//!
//! The program compares word 1 with guild, raid, spellbook, inventory and
//! guildbank, in that order (0x621e9c). With no word it says the usage line
//! (eqstr 3487); an unknown word does nothing. Word 2, when given, is the
//! file's path as typed; otherwise the file is named for the character, and
//! either way a relative name lands in the program's working folder, the
//! game's folder. Each word overwrites its file and, but for `guild`,
//! says nothing, whether the file was written or not.
//!
//! - `inventory` (0x51802a) and `spellbook` (0x557a73) write as the
//!   program does.
//! - `guildbank` writes only in the Guild Hall with the guild bank window
//!   open; this client has no guild bank window, so it says eqstr 6284 as
//!   the program does where either is missing.
//! - `guild` (0x50ef1b) writes the guild window's member list, as it shows,
//!   and says where (eqstr 3188); outside a guild it does nothing. Not
//!   written: the tribute columns, which the program adds only when the
//!   guild window's tribute list has something to show. This client has no
//!   tribute list, and Project 1999 has no tribute.
//! - `raid` (0x54f8fa) writes the raid window's lists: the members in a raid
//!   group, then the rest with group 0, including their received raid notes.
//!
//! Not written: an item's augment rows. The program writes one for each
//! augment socket its definition has, and this client doesn't keep the
//! sockets' types or the augments' names. Project 1999 has no augments.
use super::chat::{ChatState, Said};
use bevy::prelude::*;
use eq_client_core::{
    guild::GuildMember,
    inventory::{Inventory, InventorySlot},
    listing::GuildRank,
    world::{Raid, RaidRank},
};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

/// The usage line, for no word (eqstr 3487).
const USAGE: u32 = 3487;
/// This client's words for it, where the installation lacks the line.
const USAGE_WORDS: &str =
    "Usage: /outputfile <guild | raid | spellbook | inventory | guildbank> [filename]";
/// The line for a guild bank dump outside the Guild Hall (eqstr 6284).
const GUILD_BANK_ELSEWHERE: u32 = 6284;
const GUILD_BANK_ELSEWHERE_WORDS: &str = "You can only dump the guild bank from the Guild Hall.";
/// The line `guild` says before it writes (eqstr 3188).
const GUILD_WRITTEN: u32 = 3188;
const GUILD_WRITTEN_WORDS: &str = "Guild data written to file %1";
/// A member's zone while they are anonymous (eqstr 3122).
const ANONYMOUS: u32 = 3122;
const ANONYMOUS_WORDS: &str = "ANONYMOUS";
/// The zone number the server sends for an anonymous member: -1 in the
/// list's 16 bits.
const ANONYMOUS_ZONE: u16 = u16::MAX;

/// What a typed `/outputfile` asks for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Asked {
    /// No word: the usage line.
    Usage,
    /// A word the program writes a file for, and the path typed for it.
    Write(Dump, Option<String>),
    /// A word the program doesn't know: nothing.
    Nothing,
}

/// The file a word writes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Dump {
    Guild,
    Raid,
    Spellbook,
    Inventory,
    GuildBank,
}

impl Asked {
    /// A typed line, spelled out, that is `/outputfile`; None for any other.
    pub(crate) fn typed(input: &str) -> Option<Self> {
        let mut words = input.strip_prefix('/')?.split_whitespace();
        if !words
            .next()
            .is_some_and(|name| name.eq_ignore_ascii_case("outputfile"))
        {
            return None;
        }
        let Some(word) = words.next() else {
            return Some(Self::Usage);
        };
        let dump = [
            ("guild", Dump::Guild),
            ("raid", Dump::Raid),
            ("spellbook", Dump::Spellbook),
            ("inventory", Dump::Inventory),
            ("guildbank", Dump::GuildBank),
        ]
        .into_iter()
        .find(|(name, _)| name.eq_ignore_ascii_case(word));
        Some(dump.map_or(Self::Nothing, |(_, dump)| {
            Self::Write(dump, words.next().map(str::to_owned))
        }))
    }
}

/// Where a file goes: the path typed, or the default name, either in the
/// game's folder when relative.
/// A path the player typed is used as typed, as the program does. A default
/// name, built from names the server sends, is kept to one file in the
/// game's folder ([`bare_name`]).
fn destination(folder: &Path, typed: Option<&str>, default: &str) -> PathBuf {
    folder.join(typed.map_or_else(|| bare_name(default), str::to_owned))
}

/// A default file name as one bare file name: each character Windows
/// refuses in a name (path separators, a drive's colon, `*?"<>|` and
/// control characters) becomes `_`, and a name that is only dots or blank
/// becomes `_`. This client's own guard: a guild or character name from
/// the server can't place a file outside the game's folder.
pub(crate) fn bare_name(name: &str) -> String {
    let bare: String = name
        .chars()
        .map(|c| {
            if c.is_control() || matches!(c, '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|') {
                '_'
            } else {
                c
            }
        })
        .collect();
    if bare
        .trim_matches(|c: char| c == '.' || c.is_whitespace())
        .is_empty()
    {
        "_".to_owned()
    } else {
        bare
    }
}

/// What an inventory row says of the item in a slot.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Held {
    pub(crate) name: String,
    pub(crate) id: u32,
    /// The stack's size for a stackable item, else 1.
    pub(crate) count: u32,
    /// A container's slots; None for anything else.
    pub(crate) bag_slots: Option<u8>,
}

/// The inventory file's text (0x51802a): the worn slots, the eight general
/// slots and the cursor, then the bank and the shared bank, each followed by
/// a container's slots, empty ones included. Location words come from
/// `word(eqstr, this client's words)`.
pub(crate) fn inventory_text(
    held: &dyn Fn(InventorySlot) -> Option<Held>,
    word: &dyn Fn(u32, &str) -> String,
) -> String {
    /// The worn slots' words, from the program's table at 0x6674c8.
    const WORN: [(u32, &str); 22] = [
        (5776, "Charm"),
        (559, "Ear"),
        (560, "Head"),
        (561, "Face"),
        (559, "Ear"),
        (562, "Neck"),
        (563, "Shoulders"),
        (564, "Arms"),
        (565, "Back"),
        (566, "Wrist"),
        (566, "Wrist"),
        (567, "Range"),
        (568, "Hands"),
        (569, "Primary"),
        (570, "Secondary"),
        (571, "Fingers"),
        (571, "Fingers"),
        (572, "Chest"),
        (573, "Legs"),
        (574, "Feet"),
        (575, "Waist"),
        (576, "Ammo"),
    ];
    let mut text = String::from("Location\tName\tID\tCount\tSlots\n");
    let mut places: Vec<(String, InventorySlot)> = Vec::new();
    for (slot, (id, words)) in (0..).zip(WORN) {
        places.push((word(id, words), InventorySlot(slot)));
    }
    for (general, slot) in (0..8).zip(22..) {
        let words = format!("General{}", general + 1);
        places.push((word(3488 + general, &words), InventorySlot(slot)));
    }
    places.push((word(558, "Held"), InventorySlot::CURSOR));
    let bank = word(3496, "Bank");
    for (number, slot) in (1..=16).zip(2000..) {
        places.push((format!("{bank}{number}"), InventorySlot(slot)));
    }
    let shared = word(3497, "SharedBank");
    for (number, slot) in (1..=2).zip(2500..) {
        places.push((format!("{shared}{number}"), InventorySlot(slot)));
    }
    for (location, slot) in places {
        row(&mut text, &location, slot, held);
    }
    text
}

/// One slot's row, then a container's slots' rows (0x516d8e).
fn row(
    text: &mut String,
    location: &str,
    slot: InventorySlot,
    held: &dyn Fn(InventorySlot) -> Option<Held>,
) {
    let Some(item) = held(slot) else {
        let _ = writeln!(text, "{location}\tEmpty\t0\t0\t0");
        return;
    };
    // Anything but a container says its five augment sockets.
    let slots = item.bag_slots.unwrap_or(5);
    let _ = writeln!(
        text,
        "{location}\t{}\t{}\t{}\t{slots}",
        item.name, item.id, item.count
    );
    for index in 0..item.bag_slots.unwrap_or(0) {
        let child = format!("{location}-Slot{}", index + 1);
        match slot.child(index) {
            Some(inside) => row(text, &child, inside, held),
            None => {
                let _ = writeln!(text, "{child}\tEmpty\t0\t0\t0");
            }
        }
    }
}

/// What the inventory file says of the item in a slot of the inventory the
/// windows show.
fn held_in(inventory: &Inventory, slot: InventorySlot) -> Option<Held> {
    let item = inventory.items().get(&slot)?;
    Some(Held {
        name: item.details.name.clone(),
        id: item.details.id,
        count: item.stack_count.unwrap_or(1),
        bag_slots: (item.bag_slots > 0).then_some(item.bag_slots),
    })
}

/// The spellbook file's text (0x557a73): for each written page slot in book
/// order with a known spell, the level the spell file gives the player's
/// class, then its name. `spell(id)` gives a spell's levels, by class from
/// 1, and its name, where the installed spell file has it.
pub(crate) fn spellbook_text(
    slots: &[Option<u32>],
    class: Option<u32>,
    spell: &dyn Fn(u32) -> Option<([Option<u8>; 16], String)>,
) -> String {
    let mut text = String::new();
    for id in slots.iter().flatten().copied() {
        if !(1..=9999).contains(&id) {
            continue;
        }
        let Some((levels, name)) = spell(id) else {
            continue;
        };
        // The program reads the warrior's byte for a class it has no byte
        // for (0x44e755), and checks nothing: a class that can't cast the
        // spell gets the file's 255.
        let index = class
            .and_then(|class| usize::try_from(class.checked_sub(1)?).ok())
            .filter(|index| *index < levels.len())
            .unwrap_or(0);
        let level = levels[index].unwrap_or(u8::MAX);
        let _ = writeln!(text, "{level}\t{name}");
    }
    text
}

/// What a guild file row says of a member besides what the member list
/// gives: their public note and the player's own.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Notes {
    pub(crate) public: String,
    pub(crate) personal: String,
}

/// The guild file's text (0x50ef1b): a line for each member the guild
/// window lists, in its order, with no heading: name, level, class, rank
/// (M, O or L, with B after it for a banker), when they were last on as
/// month/day/year in local time (blank for never), their zone (blank while
/// offline), then the public and personal notes.
pub(crate) fn guild_text(
    members: &[&GuildMember],
    notes: &dyn Fn(&str) -> Notes,
    anonymous: &str,
    time_zone: &jiff::tz::TimeZone,
) -> String {
    let mut text = String::new();
    for member in members {
        // The program's rank letters (0x792aa4) cover the three ranks; a
        // rank past them gets none here.
        let mut rank = match member.rank {
            GuildRank::Member => "M",
            GuildRank::Officer => "O",
            GuildRank::Leader => "L",
            GuildRank::Other(_) => "",
        }
        .to_owned();
        if member.banker {
            rank.push('B');
        }
        let last_on = (member.last_on != 0)
            .then(|| jiff::Timestamp::from_second(i64::from(member.last_on)).ok())
            .flatten()
            .map(|time| {
                time.to_zoned(time_zone.clone())
                    .strftime("%m/%d/%y")
                    .to_string()
            })
            .unwrap_or_default();
        let zone = match member.zone_id {
            None => String::new(),
            Some(ANONYMOUS_ZONE) => anonymous.to_owned(),
            Some(zone) => zone_words(zone),
        };
        let class = eq_client_core::classes::class_name(member.class)
            .map_or_else(|| member.class.to_string(), str::to_owned);
        let Notes { public, personal } = notes(&member.name);
        let _ = writeln!(
            text,
            "{}\t{}\t{class}\t{rank}\t{last_on}\t{zone}\t{public}\t{personal}",
            member.name, member.level
        );
    }
    text
}

/// A zone's name as the guild window's list gives it: its long name
/// (inferred: the list's zone words are unread), else its short name, else
/// its number.
fn zone_words(zone: u16) -> String {
    eq_client_core::zones::short_name(u32::from(zone)).map_or_else(
        || zone.to_string(),
        |short| {
            eq_client_core::zones::long_name(short)
                .unwrap_or(short)
                .to_owned()
        },
    )
}

/// The raid file's text (0x54f8fa): a line for each member in a raid group,
/// by group, then one for each member in none with group 0, with no
/// heading: group counted from one, name, level, class, rank (the words
/// `rank` gives) and received raid note, blank when unknown.
pub(crate) fn raid_text(raid: &Raid, rank: &dyn Fn(RaidRank) -> String) -> String {
    let mut text = String::new();
    for member in raid.grouped().into_iter().chain(raid.ungrouped()) {
        let group = member.group.map_or(0, |group| u32::from(group) + 1);
        let class = eq_client_core::classes::class_name(u32::from(member.class))
            .map_or_else(|| member.class.to_string(), str::to_owned);
        let _ = writeln!(
            text,
            "{group}\t{}\t{}\t{class}\t{}\t{}",
            member.name,
            member.level,
            rank(raid.rank(member)),
            raid.note(&member.name).unwrap_or_default()
        );
    }
    text
}

/// The local time as the program stamps a default file name:
/// year, month, day, a dash, then hours, minutes and seconds.
fn stamp(time_zone: &jiff::tz::TimeZone) -> String {
    jiff::Timestamp::now()
        .to_zoned(time_zone.clone())
        .strftime("%Y%m%d-%H%M%S")
        .to_string()
}

/// The bytes the program's file holds: it opens it in text mode ("w"), so
/// on Windows each line ends with a carriage return and a line feed.
fn text_mode(text: &str) -> String {
    text.replace('\n', "\r\n")
}

/// What the files are written from, besides the world.
type Sources<'w> = (
    Option<Res<'w, super::hud::messages::Messages>>,
    Option<Res<'w, crate::spellbook::SpellNames>>,
    Option<Res<'w, crate::guild::notes::State>>,
);

/// The guild file's text for the player's guild, as its window lists it.
fn guild_file(
    world: &eq_client_core::world::ClientWorld,
    messages: Option<&super::hud::messages::Messages>,
    guild_notes: Option<&crate::guild::notes::State>,
    time_zone: &jiff::tz::TimeZone,
) -> String {
    let show_offline = guild_notes.is_none_or(crate::guild::notes::State::show_offline);
    let members = crate::guild::roster::listed(world, show_offline);
    let notes = |name: &str| Notes {
        public: world.guild_member_note(name).unwrap_or_default().to_owned(),
        personal: guild_notes
            .and_then(|notes| notes.personal(name))
            .unwrap_or_default()
            .to_owned(),
    };
    let anonymous = messages
        .and_then(|messages| messages.argument_free(ANONYMOUS))
        .unwrap_or(ANONYMOUS_WORDS);
    guild_text(&members, &notes, anonymous, time_zone)
}

/// Writes the file a `/outputfile` asks for, or says the program's line.
#[allow(clippy::needless_pass_by_value)] // Bevy system parameters are value wrappers.
pub(super) fn answers(
    mut chat: ResMut<ChatState>,
    online: Res<super::online::OnlineState>,
    settings: Res<crate::ViewerSettings>,
    (messages, spells, guild_notes): Sources<'_>,
) {
    let Some(asked) = chat.output_file_asked.take() else {
        return;
    };
    let messages = messages.as_deref();
    let say = |chat: &mut ChatState, id: u32, words: &str| {
        let line = messages.map_or_else(
            || Said::own(words),
            |messages| messages.said_text(id, words),
        );
        chat.history.push(super::chat::system_line(line));
    };
    let (dump, typed) = match asked {
        Asked::Usage => return say(&mut chat, USAGE, USAGE_WORDS),
        Asked::Nothing => return,
        Asked::Write(dump, typed) => (dump, typed),
    };
    let world = online.world();
    let Some(player) = world.player() else {
        return;
    };
    let time_zone = jiff::tz::TimeZone::system();
    let text = match dump {
        Dump::Inventory => {
            let inventory = world.inventory();
            let place = |id: u32, fallback: &str| {
                messages
                    .and_then(|messages| messages.argument_free(id))
                    .unwrap_or(fallback)
                    .to_owned()
            };
            inventory_text(&|slot| held_in(inventory, slot), &place)
        }
        Dump::Spellbook => {
            let slots = world.spell_book().map_or(&[][..], |book| book.slots());
            let spell = |id: u32| {
                let definition = spells.as_deref()?.spell(id)?;
                Some((definition.class_levels, definition.name.clone()?))
            };
            spellbook_text(slots, player.class, &spell)
        }
        Dump::GuildBank => {
            return say(&mut chat, GUILD_BANK_ELSEWHERE, GUILD_BANK_ELSEWHERE_WORDS);
        }
        Dump::Guild => {
            // Outside a guild the program does nothing.
            let Some(guild) = player.listing.guild else {
                return;
            };
            let default = || {
                let guild_name = world
                    .guild_name(guild)
                    .map_or_else(|| guild.to_string(), str::to_owned);
                bare_name(&format!("{guild_name}-{}.txt", stamp(&time_zone)))
            };
            let typed = typed.as_deref();
            let name = typed.map_or_else(default, str::to_owned);
            // The program says where before it opens the file, whether or
            // not the file is then written.
            let fallback = GUILD_WRITTEN_WORDS.replace("%1", &name);
            let line = messages.map_or_else(
                || Said::own(fallback.clone()),
                |messages| messages.said_or(GUILD_WRITTEN, std::slice::from_ref(&name), &fallback),
            );
            chat.history.push(super::chat::system_line(line));
            let text = guild_file(world, messages, guild_notes.as_deref(), &time_zone);
            return write(settings.0.eq_directory.as_deref(), typed, &name, &text);
        }
        Dump::Raid => {
            let text = world.raid().map_or_else(String::new, |raid| {
                raid_text(raid, &|rank| {
                    messages.map_or_else(String::new, |messages| {
                        super::raid::rank_words(rank, messages)
                    })
                })
            });
            let default = format!("RaidRoster-{}.txt", stamp(&time_zone));
            return write(
                settings.0.eq_directory.as_deref(),
                typed.as_deref(),
                &default,
                &text,
            );
        }
    };
    let default = match dump {
        Dump::Inventory => format!("{}-Inventory.txt", player.name),
        _ => format!("{}-Spellbook.txt", player.name),
    };
    write(
        settings.0.eq_directory.as_deref(),
        typed.as_deref(),
        &default,
        &text,
    );
}

/// Writes a file's text where a `/outputfile` puts it: the path typed, or
/// the default name, in the game's folder when relative.
fn write(folder: Option<&Path>, typed: Option<&str>, default: &str, text: &str) {
    let Some(folder) = folder else {
        return;
    };
    let path = destination(folder, typed, default);
    // The program says nothing when the file can't be written.
    if let Err(error) = std::fs::write(&path, text_mode(text)) {
        warn!("Could not write {}: {error}", path.display());
    }
}

/// Registers the answer to `/outputfile`.
pub(crate) struct OutputFilePlugin;

impl Plugin for OutputFilePlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, answers.in_set(crate::Slot::Answers));
    }
}

#[cfg(test)]
mod tests;
