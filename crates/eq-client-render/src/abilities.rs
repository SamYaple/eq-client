//! The abilities on the skin's Actions window, as the official client has
//! them: the Combat page's four buttons and the Abilities page's six. Each
//! holds the ability the player chose for it from the skills picker
//! ([`picker`], read R17). Unassigned Abilities buttons show their numbers;
//! Combat keeps its existing defaults ([`choices`]). Each is greyed while its recovery
//! timer runs. A click uses one, and Ctrl and a number binds the one
//! under the pointer to the action bar, as gems and items bind. The session
//! says why an ability did not go.
use crate::chat::commands::{Handled, Line};
use crate::{online::OnlineState, outbox::Outbox, theme};
use bevy::prelude::*;
use eq_client_core::CastCommand;
use eq_client_core::abilities::SkillCommand;
use eq_client_core::{
    ClientCommand, abilities::Ability, hotbar::Binding, knights::KnightAbility, world::ClientWorld,
};
use eq_client_state::{ask, asks::Asks};

/// A page of the Actions window that holds ability buttons.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Page {
    /// Four buttons, for strikes and taunt.
    Combat,
    /// Six buttons, for what the Combat page has no room for and the rest.
    Abilities,
}

/// One of the Actions window's ability buttons: its page and its place on it.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
#[require(crate::skinned::Stands(ability_stands))]
pub(crate) struct AbilityButton {
    pub(crate) page: Page,
    pub(crate) index: usize,
}

/// Down while its stealth ability is selected.
fn ability_stands(world: &World, button: Entity) -> crate::skinned::Standing {
    crate::skinned::Standing::on(world.get::<StealthSelected>(button).is_some())
}

/// The words on an ability button: its ability's name.
#[derive(Component, Clone, Copy)]
pub(crate) struct AbilityLabel(pub(crate) AbilityButton);

/// Draw the authored button's down art while its stealth ability is selected.
#[derive(Component)]
pub(crate) struct StealthSelected;

pub(crate) mod choices;
pub(crate) mod picker;

pub(crate) use crate::outbox::knight;
pub(crate) use choices::{Choices, assigned};

/// Build the same request from a button, hotbar or a named command.
pub(super) fn knight_command(
    ability: KnightAbility,
    world: &ClientWorld,
    stamp: crate::outbox::Stamp,
) -> Result<Option<ClientCommand>, String> {
    if world.ability_reply_pending() {
        return Ok(None);
    }
    if knight(world) != Some(ability) {
        return Err("Your class does not have that ability".into());
    }
    let target = world
        .target_intent()
        .filter(|target| target.spawn_id.is_some())
        .ok_or("Select a target for that first")?;
    let request_id = world
        .reserve_cast_producer_id()
        .ok_or("No more cast request identities are available")?;
    Ok(Some(ClientCommand::Casting(stamp.on(
        CastCommand::KnightAbility {
            request_id,
            ability,
            target,
        },
    ))))
}

/// Uses an ability, telling the session whether the player stands in a
/// liquid; the session, or the outbox, says why one did not go.
pub(crate) fn use_ability(
    ability: Ability,
    online: &OnlineState,
    outbox: &Outbox,
    in_liquid: bool,
) {
    let _ = outbox.post(online.world(), |stamp| {
        ClientCommand::Skill(stamp.on(SkillCommand::Use {
            ability,
            target: online.world().target_intent(),
            in_liquid,
        }))
    });
}

/// Bind Wound's distinct UI callers share the verified SDK predicate before
/// becoming the same request. Other skills never pass through this restriction.
pub(crate) fn bandage_refusal(
    origin: eq_client_core::bind_wound::BandageInput,
    world: &ClientWorld,
    names: Option<&crate::spellbook::SpellNames>,
    messages: Option<&crate::hud::messages::Messages>,
) -> Option<crate::chat::Said> {
    let exempt = world.player().and_then(|player| player.class) == Some(8)
        && world.casting().cast.is_some_and(|(spell, ..)| {
            names.is_some_and(|names| names.installed_bard_cast_exempt(u32::from(spell)))
        });
    let id = world.bandage_input_refusal(origin, exempt)?;
    let empty = crate::hud::messages::Messages::default();
    Some(
        messages
            .unwrap_or(&empty)
            .said_text(id, "You can't use that command while casting...")
            .typed(273),
    )
}

struct PressInput<'a> {
    origin: eq_client_core::bind_wound::BandageInput,
    in_liquid: bool,
    names: Option<&'a crate::spellbook::SpellNames>,
    messages: Option<&'a crate::hud::messages::Messages>,
}

/// Keeps what each ability button needs in step with the ability it holds:
/// one the server type does not list is veiled, with the reason on hover.
pub(crate) fn needs(
    online: Res<OnlineState>,
    choices: Res<Choices>,
    mut commands: Commands,
    mut buttons: Query<(
        Entity,
        &AbilityButton,
        &mut crate::outbox::Needs,
        Has<StealthSelected>,
    )>,
) {
    use crate::outbox::Needs;
    for (entity, button, mut needs, selected) in &mut buttons {
        let binding = assigned(online.world(), &choices, *button);
        let down = matches!(binding, Some(Binding::Ability(ability)) if online.world().stealth_button_down(ability));
        if down && !selected {
            commands.entity(entity).insert(StealthSelected);
        } else if selected && !down {
            commands.entity(entity).remove::<StealthSelected>();
        }
        let wanted = binding.map_or(
            Needs::Capability(eq_client_core::Capability::Abilities),
            |binding| crate::hud::hotbar::need(Some(binding)),
        );
        if *needs != wanted {
            *needs = wanted;
        }
    }
}

/// `/doability`'s refusal for a number outside 1-10 or none (0x46a7d1).
const NO_SUCH_ABILITY: u32 = 0x33c8;

/// The button `/doability N` presses (0x46a7d1, read R45): 1-6 the
/// Abilities page's, 7-10 the Combat page's. That 1-6 are the Abilities
/// page and 7-10 the Combat page is inferred from the program's adjacent
/// tables (recording checklist 6.487). The number is read as the program's
/// `atoi` reads it: leading digits, anything after them ignored.
pub(crate) fn numbered(words: &str) -> Option<AbilityButton> {
    let words = words.trim_start();
    let (sign, digits) = match words.as_bytes().first() {
        Some(b'-') => (-1, &words[1..]),
        Some(b'+') => (1, &words[1..]),
        _ => (1, words),
    };
    let end = digits
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(digits.len());
    let number = sign * digits[..end].parse::<i64>().unwrap_or(0);
    match number {
        1..=6 => Some(AbilityButton {
            page: Page::Abilities,
            index: usize::try_from(number - 1).ok()?,
        }),
        7..=10 => Some(AbilityButton {
            page: Page::Combat,
            index: usize::try_from(number - 7).ok()?,
        }),
        _ => None,
    }
}

/// What pressing an ability button does, by click or by `/doability`: its
/// ability goes through the session, which says why one did not. Nothing
/// happens for an empty button or one holding what the client cannot use.
fn press(
    button: AbilityButton,
    online: &OnlineState,
    outbox: &Outbox,
    (chat, asks): (&mut crate::chat::ChatState, &mut Asks),
    choices: &Choices,
    input: PressInput<'_>,
) {
    match assigned(online.world(), choices, button) {
        Some(Binding::Ability(ability)) => {
            if ability == Ability::BindWound
                && let Some(said) =
                    bandage_refusal(input.origin, online.world(), input.names, input.messages)
            {
                chat.history.push(crate::chat::system_line(said));
            } else {
                use_ability(ability, online, outbox, input.in_liquid);
            }
        }
        Some(Binding::KnightAbility(ability)) => {
            let Ok(stamp) = outbox.stamp(online.world()) else {
                return;
            };
            match knight_command(ability, online.world(), stamp) {
                Ok(None) => (),
                Ok(Some(command)) => {
                    let _ = outbox.send(online.world(), command);
                }
                Err(reason) => chat.refuse(reason),
            }
        }
        // The same use as `/discipline` and the Combat Abilities window.
        Some(Binding::Discipline(spell)) => {
            asks.ask(crate::disciplines::Asked::Use(spell));
        }
        _ => (),
    }
}

type AbilityInputs<'w> = (
    Res<'w, Choices>,
    ResMut<'w, picker::Picker>,
    Option<Res<'w, crate::hud::messages::Messages>>,
    Option<Res<'w, crate::spellbook::SpellNames>>,
);

/// A clicked ability button uses its ability; an empty one opens the
/// skills picker for it, and one holding what the client cannot use does
/// nothing (6.449). `/doability N` presses the same button, except that an
/// empty one does nothing, as the program returns there with no line.
pub(crate) fn input(
    online: Res<OnlineState>,
    outbox: ResMut<Outbox>,
    (mut chat, mut asks): (ResMut<crate::chat::ChatState>, ResMut<Asks>),
    buttons: crate::clicks::Clicks<AbilityButton>,
    liquid: crate::motion::Liquid,
    (choices, mut picker, messages, names): AbilityInputs,
) {
    let in_liquid = || liquid.feet_in(online.world());
    for button in buttons.iter() {
        // An empty button opens the picker for it, as the program's does.
        if choices::empty(online.world(), &choices, *button) {
            picker.ask(*button);
            continue;
        }
        press(
            *button,
            &online,
            &outbox,
            (&mut chat, &mut asks),
            &choices,
            PressInput {
                origin: eq_client_core::bind_wound::BandageInput::SkillButton,
                in_liquid: in_liquid(),
                names: names.as_deref(),
                messages: messages.as_deref(),
            },
        );
    }
    if let Some(Numbered(words)) = asks.take() {
        match numbered(&words) {
            Some(button) if choices::empty(online.world(), &choices, button) => {}
            Some(button) => press(
                button,
                &online,
                &outbox,
                (&mut chat, &mut asks),
                &choices,
                PressInput {
                    origin: eq_client_core::bind_wound::BandageInput::DoAbility,
                    in_liquid: in_liquid(),
                    names: names.as_deref(),
                    messages: messages.as_deref(),
                },
            ),
            None => {
                let empty = crate::hud::messages::Messages::default();
                let messages = messages.as_deref().unwrap_or(&empty);
                chat.refuse(messages.said_text(NO_SUCH_ABILITY, "Use /doability 1 through 10."));
            }
        }
    }
}

type AbilityLabels<'w, 's> = Query<
    'w,
    's,
    (
        &'static AbilityLabel,
        &'static mut Text,
        &'static mut TextColor,
        Option<&'static crate::actions_window::Caption>,
    ),
>;

/// Names each button's ability, greyed while its timer runs.
pub(crate) fn present(
    online: Res<OnlineState>,
    choices: Res<Choices>,
    names: Res<crate::spellbook::SpellNames>,
    mut labels: AbilityLabels,
    real: crate::real_clock::RealClock,
) {
    let now = real.now();
    for (AbilityLabel(button), mut text, mut color, actions) in &mut labels {
        let binding = assigned(online.world(), &choices, *button);
        let wanted = choices::caption(online.world(), &choices, &names, *button);
        if text.0 != wanted {
            text.0 = wanted.into_owned();
        }
        // Dim while its timer runs; one the server does not offer is veiled
        // instead (see `needs`).
        let waiting = match binding {
            Some(Binding::Ability(ability)) => online.world().ability_wait(ability, now).is_some(),
            Some(Binding::KnightAbility(_)) => online
                .world()
                .casting()
                .knight_wait(now)
                .is_some_and(|wait| !wait.is_zero()),
            Some(Binding::Discipline(spell)) => {
                crate::disciplines::waits(online.world(), &names, spell, now)
            }
            _ => false,
        };
        let ink = if let Some(caption) = actions {
            caption.ability_ink(waiting)
        } else if waiting {
            theme::INK_DIM
        } else {
            theme::INK_BRIGHT
        };
        if color.0 != ink {
            color.0 = ink;
        }
    }
}

impl AbilityButton {
    /// The Actions window's ability button a skin's id names: the Combat
    /// page's first to fourth and the Abilities page's first to sixth.
    pub(crate) fn named(id: &str) -> Option<Self> {
        const PLACES: [&str; 6] = ["First", "Second", "Third", "Fourth", "Fifth", "Sixth"];
        let (page, rest) = match id.strip_prefix("ACP_") {
            Some(rest) => (Page::Combat, rest),
            None => (Page::Abilities, id.strip_prefix("AAP_")?),
        };
        let place = rest.strip_suffix("AbilityButton")?;
        let index = PLACES.iter().position(|name| *name == place)?;
        Some(Self { page, index })
    }
}

/// A `/doability` with the words after it, waiting for [`input`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Numbered(pub(crate) String);
ask!(Numbered, Replaces, SessionEnds, AnyWorld);

/// `/doability`.
pub(crate) fn command_line(line: &mut Line) -> Option<Handled> {
    let words = line.words("doability")?.to_owned();
    Some(line.ask(Numbered(words)))
}

#[cfg(test)]
mod tests;
