//! Disciplines on a server that takes them by name (P99, not yet checked
//! live). A typed word, a row of the Combat Abilities window and a hotkey
//! all come to the same send:
//!
//! - **The spell:** the first in the spell file, by number, whose name the
//!   word begins, that costs no mana and that the player's class gets. The
//!   server's own list of disciplines is not asked.
//! - **Too low a level:** a line, and nothing is sent.
//! - **Otherwise:** the cast, always on the player. The server judges the
//!   timer and whatever else holds one back.
//!
//! `/discipline` with no word says the class's usage lines and asks the
//! server when a discipline may next be used.
//!
//! Two things are this client's own. Some words of the usage lines begin no
//! spell's name ("mightystrike" for Mighty Strike Discipline, "precise" for
//! Precision Discipline); here they work. And a word that finds nothing gets
//! a line, where the original says nothing.
use super::{Asked, Outcome};
use crate::{chat::Said, spellbook::SpellNames};
use eq_client_core::world::ClientWorld;

/// The colour of the usage lines.
const USAGE_COLOUR: u32 = 0;
/// The colour of the line for too low a level.
const LEVEL_COLOUR: u32 = 13;

/// The line for a class with no disciplines.
const NO_CLASS: &str =
    "This is a Warrior/Monk/Rogue/Paladin/Ranger/Shadowknight/Bard only ability.";
/// The line for a discipline above the player's level.
const TOO_LOW: &str = "You are not sufficient level to use this discipline.";

/// The usage lines of a class that has disciplines. The last one names them.
const fn usage(class: u32) -> Option<&'static [&'static str]> {
    Some(match class {
        1 => &[
            "Usage:/discipline",
            "<resistant|fearless|aggressive|precise|defensive|evasive|furious|charge|mightystrike|fellstrike|fortitude>.",
        ],
        3 => &["Usage:/discipline <resistant|fearless|holyforge|sanctification>."],
        4 => &["Usage:/discipline <resistant|fearless|trueshot|weaponshield>."],
        5 => &["Usage:/discipline <resistant|fearless|unholyaura|leechcurse>."],
        7 => &[
            "Usage:/discipline",
            "resistant|fearless|ashenhand|silentfist|stonestance|thunderkick|whirlwind|voiddance|innerflame|hundredfist.",
        ],
        8 => &["Usage:/discipline <resistant|fearless|deftdance|puretone>."],
        9 => &[
            "Usage:/discipline",
            "<resistant|fearless|counterattack|nimble|blindingspeed|duelist|deadeye|kinesthetics>.",
        ],
        15 => &["Usage:/discipline resistant|fearless."],
        _ => return None,
    })
}

/// The words the class's usage lines name its disciplines by.
fn usage_words(class: u32) -> impl Iterator<Item = &'static str> {
    usage(class)
        .and_then(<[&str]>::last)
        .and_then(|line| line.rsplit(' ').next())
        .unwrap_or_default()
        .split('|')
        .map(|word| word.trim_matches(['<', '>', '.']))
        .filter(|word| !word.is_empty())
}

/// Whether a spell's name begins with these words, in any case.
fn begins(name: &str, start: &str) -> bool {
    name.as_bytes()
        .get(..start.len())
        .is_some_and(|name| name.eq_ignore_ascii_case(start.as_bytes()))
}

/// Whether a word of the usage lines means the spell of this name: their
/// first six letters agree, spaces left out.
fn means(word: &str, name: &str) -> bool {
    let mut letters = name.bytes().filter(|letter| *letter != b' ');
    word.bytes().take(6).all(|letter| {
        letters
            .next()
            .is_some_and(|n| n.eq_ignore_ascii_case(&letter))
    })
}

/// The first word typed: what a leading quote mark and the next one hold, or
/// else up to a space.
fn first_word(words: &str) -> &str {
    let words = words.trim_start();
    match words.strip_prefix('"') {
        Some(quoted) => quoted.split('"').next().unwrap_or_default(),
        None => words.split_whitespace().next().unwrap_or_default(),
    }
}

/// What a request comes to for this world and spell file.
pub(super) fn decide(world: &ClientWorld, names: &SpellNames, asked: &Asked) -> Outcome {
    let Some(player) = world.player() else {
        return Outcome::Silent;
    };
    let class = player.class.unwrap_or_default();
    let (found, wanted) = match asked {
        // A row's or hotkey's spell is one name: the first spell of it.
        Asked::Use(spell) => {
            let name = super::name(names, *spell);
            let found = names
                .free_spells(class)
                .find(|(_, other, _)| other.eq_ignore_ascii_case(&name));
            (found, name)
        }
        Asked::Typed(words) => {
            let typed = first_word(words);
            if typed.is_empty() {
                let (lines, ask) = usage(class).map_or((&[NO_CLASS][..], false), |own| (own, true));
                return Outcome::Usage {
                    lines: lines
                        .iter()
                        .map(|line| Said::official(*line).typed(USAGE_COLOUR))
                        .collect(),
                    ask,
                };
            }
            let found = names
                .free_spells(class)
                .find(|(_, name, _)| begins(name, typed))
                .or_else(|| {
                    usage_words(class).find(|own| own.eq_ignore_ascii_case(typed))?;
                    names
                        .free_spells(class)
                        .find(|(_, name, _)| means(typed, name))
                });
            (found, typed.to_owned())
        }
    };
    match found {
        None => Outcome::Lines(vec![Said::own(format!(
            "Your class has no discipline called \"{wanted}\"."
        ))]),
        Some((_, _, level)) if player.level < level => {
            Outcome::Lines(vec![Said::official(TOO_LOW).typed(LEVEL_COLOUR)])
        }
        Some((spell_id, ..)) => Outcome::ByName {
            spell_id,
            own: player.spawn_id,
        },
    }
}

/// The disciplines the class's usage lines name, in their order, that the
/// player has the level for. The server's rule alone would also let through
/// a bard's songs and later expansions' disciplines, which it may refuse.
pub(super) fn usable(world: &ClientWorld, names: &SpellNames) -> Vec<u32> {
    let Some(player) = world.player() else {
        return Vec::new();
    };
    let class = player.class.unwrap_or_default();
    let free: Vec<_> = names.free_spells(class).collect();
    usage_words(class)
        .filter_map(|word| free.iter().find(|(_, name, _)| means(word, name)))
        .filter(|(_, _, level)| player.level >= *level)
        .map(|(spell, ..)| *spell)
        .collect()
}

#[cfg(test)]
mod tests;
