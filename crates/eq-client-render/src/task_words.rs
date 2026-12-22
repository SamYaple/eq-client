//! The words of a task's steps and its description, as the Titanium program
//! builds them for both task windows.
//!
//! - A step says its own words when the task gives them. Otherwise its type
//!   picks one of the installation's strings, which names how many, whom or
//!   what, the items, the spell and the skill (0x432477).
//! - A description is in sections, each headed by the steps it belongs to
//!   in square brackets, as `[1,2]`. A section shows while every one of its
//!   steps is known and one is still to be done; words under no heading
//!   always show. `%1` to `%20` stand for a step's words (0x4332e8).
//!
//! The words are the server's or the installation's and are never logged.
use crate::{hud::messages::Messages, spellbook::SpellNames};

/// The most steps a description can name.
const MOST_STEPS: u32 = 20;

/// What a step asks for, from an offer or a journal entry.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Step<'a> {
    pub(crate) activity_type: i32,
    pub(crate) target: &'a str,
    pub(crate) items: &'a str,
    pub(crate) goal: i32,
    pub(crate) skill: i32,
    pub(crate) spell: i32,
    /// The step's own words, empty when it has none.
    pub(crate) words: &'a str,
}

/// The program's string for a step of this type that has no words of its
/// own, by whether it names someone or something, and this client's words
/// for an installation without the string.
const fn template(activity_type: i32, named: bool) -> Option<(u32, &'static str)> {
    Some(match (activity_type, named) {
        (1, _) => (3469, "Deliver"),
        (2, _) => (3468, "Kill"),
        (3, true) => (3498, "Loot"),
        (3, false) => (3470, "Loot"),
        (4, _) => (6001, "Speak with"),
        (5, _) => (6002, "Explore"),
        (6, _) => (6048, "Make"),
        (7, _) => (6050, "Fish for"),
        (8, _) => (6049, "Forage"),
        (9, true) => (6052, "Cast"),
        (9, false) => (6051, "Cast"),
        (10, true) => (6054, "Use"),
        (10, false) => (6053, "Use"),
        (11, _) => (6117, "Touch"),
        _ => return None,
    })
}

/// Whether the program knows steps of this type.
pub(crate) const fn known(activity_type: i32) -> bool {
    template(activity_type, true).is_some()
}

/// A step's words.
pub(crate) fn step(step: Step<'_>, messages: &Messages, spells: Option<&SpellNames>) -> String {
    if !step.words.is_empty() {
        return step.words.to_owned();
    }
    let number = |id: i32| u32::try_from(id).ok().filter(|id| *id != 0);
    let spell = number(step.spell)
        .and_then(|id| spells?.spell(id))
        .and_then(|spell| spell.name.as_deref())
        .unwrap_or_default();
    // Number 0 is a skill too, so only a negative one names none.
    let skill = u32::try_from(step.skill)
        .ok()
        .and_then(|skill| {
            eq_client_core::skills::name_string(skill)
                .and_then(|id| messages.argument_free(id))
                .or_else(|| eq_client_core::skills::name(skill))
        })
        .unwrap_or_default();
    let arguments = [
        step.goal.to_string(),
        step.target.to_owned(),
        step.items.to_owned(),
        spell.to_owned(),
        skill.to_owned(),
    ];
    let own = |verb: &str| {
        // This client's own words, where the installation has none.
        let what = match step.activity_type {
            9 => [spell, step.target],
            10 => [skill, step.target],
            _ => [step.items, step.target],
        };
        std::iter::once(verb)
            .chain(what.into_iter().filter(|word| !word.is_empty()))
            .collect::<Vec<_>>()
            .join(" ")
    };
    template(step.activity_type, !step.target.is_empty()).map_or_else(
        || own("Complete"),
        |(id, verb)| {
            messages
                .formatted(id, &arguments)
                .unwrap_or_else(|| own(verb))
        },
    )
}

/// A zone's name from a step's number for it.
pub(crate) fn zone(id: i32) -> Option<&'static str> {
    let short = eq_client_core::zones::short_name(u32::try_from(id).ok().filter(|id| *id != 0)?)?;
    Some(eq_client_core::zones::long_name(short).unwrap_or(short))
}

/// One step as a description's sections see it, by its number from 1.
pub(crate) struct Described {
    /// Its words, for `%1` and the like.
    pub(crate) words: String,
    /// Whether it is done.
    pub(crate) done: bool,
}

/// A description's sections that show now, with the words of the steps they
/// name. `step` gives the step with this number, from 1, or None for one the
/// player doesn't know yet.
pub(crate) fn describe(text: &str, step: impl Fn(u32) -> Option<Described>) -> String {
    let mut shown = String::new();
    let mut visible = true;
    let mut rest = text;
    while let Some(at) = rest.find(['[', '%']) {
        let (before, marked) = rest.split_at(at);
        if visible {
            shown.push_str(before);
        }
        if let Some((numbers, after)) = heading(marked) {
            let section: Option<Vec<_>> = numbers.into_iter().map(&step).collect();
            visible = section.is_some_and(|section| section.iter().any(|step| !step.done));
            rest = after;
        } else if let Some((number, after)) = place(marked) {
            if visible && let Some(step) = step(number) {
                shown.push_str(&step.words);
            }
            rest = after;
        } else {
            if visible {
                shown.push_str(&marked[..1]);
            }
            rest = &marked[1..];
        }
    }
    if visible {
        shown.push_str(rest);
    }
    shown
}

/// A section's heading at the start of this text: the numbers of its steps,
/// and what follows it. Brackets around anything else are words.
fn heading(text: &str) -> Option<(Vec<u32>, &str)> {
    let (inside, after) = text.strip_prefix('[')?.split_once(']')?;
    let steps = inside
        .split(',')
        .map(|number| number.trim().parse().ok())
        .collect::<Option<Vec<_>>>()?;
    Some((steps, after))
}

/// A step's place at the start of this text, `%1` to `%20`, and what follows
/// it.
fn place(text: &str) -> Option<(u32, &str)> {
    let digits = text.strip_prefix('%')?;
    let read = |length: usize| {
        let number = digits.get(..length)?;
        number
            .bytes()
            .all(|byte| byte.is_ascii_digit())
            .then(|| number.parse::<u32>().ok())
            .flatten()
            .filter(|number| (1..=MOST_STEPS).contains(number))
            .map(|number| (number, &digits[length..]))
    };
    read(2).or_else(|| read(1))
}

#[cfg(test)]
mod tests;
