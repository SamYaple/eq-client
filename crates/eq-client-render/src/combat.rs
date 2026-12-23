//! Consider, hail and melee auto-attack requests, plus Titanium-style combat text.
//!
//! The server decides every outcome; this module only sends explicit requests for
//! the current target and prints what the server reports.
use crate::chat::commands::{Handled, Line};
use bevy::prelude::*;
use eq_client_core::chat::ChatCommand;
use eq_client_core::combat::CombatCommand;
use eq_client_core::{
    ClientCommand, OutboundChat, PostureState,
    combat::{ConColor, Damage, DamageOutcome, SPELL_DAMAGE_KIND},
    entities::display_name,
};
use eq_client_state::{ask, asks::Asks};

use super::hud::messages::Messages;

/// A toggle is resolved once by the combat owner, after earlier requests.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum AttackChoice {
    Toggle,
    Set(bool),
}

/// Bare `/attack` toggles; malformed words never become a toggle.
fn attack_request(input: &str) -> Option<Result<AttackChoice, String>> {
    let mut words = input.strip_prefix('/')?.split_whitespace();
    if !words.next()?.eq_ignore_ascii_case("attack") {
        return None;
    }
    let Some(argument) = words.next() else {
        return Some(Ok(AttackChoice::Toggle));
    };
    Some(if words.next().is_some() {
        Err("Use /attack on or /attack off".into())
    } else if argument.eq_ignore_ascii_case("on") {
        Ok(AttackChoice::Set(true))
    } else if argument.eq_ignore_ascii_case("off") {
        Ok(AttackChoice::Set(false))
    } else {
        Err("Use /attack on or /attack off".into())
    })
}

/// An `/attack`, with the admission and time it was asked in: the system that
/// takes it on a later frame never mints a new one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Attack(pub(crate) crate::outbox::Stamp, pub(crate) AttackChoice);
ask!(Attack, Waits, SessionEnds, AnyWorld);

/// A plain `/consider`, with its admission and time, and the target then.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Consider(pub(crate) crate::outbox::Stamp, pub(crate) Option<u16>);
ask!(Consider, Waits, SessionEnds, AnyWorld);

/// `/attack` and a plain `/consider`, typed or on a button.
pub(crate) fn command_line(line: &mut Line) -> Option<Handled> {
    let world = line.online.world();
    // The argument-free native /consider uses the current target, or its
    // local 0x3307 line when there is none (eqgame.exe 0x466a73). Keep
    // the request ahead of native-key focus, as the typed attack forms are.
    if line.text.trim().eq_ignore_ascii_case("/consider")
        && crate::generations::dialect(world.generation()).plain_consider
    {
        let target = world.target().selected;
        return Some(
            request_stamp(world, line.outbox)
                .map_err(Into::into)
                .and_then(|stamp| line.ask(Consider(stamp, target))),
        );
    }
    Some(
        attack_request(line.text)?
            .and_then(|choice| Ok(Attack(request_stamp(world, line.outbox)?, choice)))
            .map_err(Into::into)
            .and_then(|attack| line.ask(attack)),
    )
}

fn request_stamp(
    world: &eq_client_core::world::ClientWorld,
    outbox: &crate::outbox::Outbox,
) -> Result<crate::outbox::Stamp, String> {
    if outbox
        .script_world(world)
        .is_some_and(|expected| Some(expected.admission_id) != world.session_id())
    {
        return Err(crate::outbox::Refusal::Away.text().into());
    }
    outbox
        .stamp(world)
        .map_err(|reason| reason.text().to_owned())
}

/// Capture the current target and loadout for a single Actions, hotbar or
/// slash-command request. The session checks both again before sending.
pub(super) fn ranged_command(
    world: &eq_client_core::world::ClientWorld,
    stamp: crate::outbox::Stamp,
) -> Result<ClientCommand, String> {
    use eq_client_core::combat::ranged::{RangedAttack, RangedLoadout};
    let target = world
        .target_intent()
        .filter(|target| target.spawn_id.is_some())
        .ok_or("Select a ranged attack target first")?;
    let loadout = RangedLoadout::current(world.inventory())?;
    Ok(ClientCommand::Combat(stamp.on(CombatCommand::Ranged(
        RangedAttack { target, loadout },
    ))))
}

pub(super) fn capitalized(text: &str) -> String {
    let mut characters = text.chars();
    characters.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(characters).collect()
    })
}

/// Handles the configured consider, hail and auto-attack keys, as well as
/// the skin's melee attack button and a hotbutton bound to it, for the
/// current target.
#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
pub(super) fn input(
    keys: super::keys::Keys,
    mut online: ResMut<super::online::OnlineState>,
    outbox: ResMut<crate::outbox::Outbox>,
    messages: Res<Messages>,
    (mut chat, mut asks): (ResMut<super::chat::ChatState>, ResMut<Asks>),
    settings: Res<crate::ViewerSettings>,
    (attack_button, bar_clicks, bindings, options): (
        crate::clicks::Clicks<super::skinned::AttackButton>,
        crate::clicks::Clicks<super::hud::hotbar::Slot>,
        Res<super::hud::hotbar::Bindings>,
        Option<Res<crate::options::OptionsState>>,
    ),
    real: crate::real_clock::RealClock,
) {
    use super::keys::Act;
    let requests = asks.take_all::<Attack>();
    let considerations = asks.take_all::<Consider>();
    // AttackOnAssist, on a client that runs R46's forms (read R49-8 d).
    let on = options
        .as_ref()
        .is_some_and(|options| options.options.attack_on_assist)
        && settings.0.installed_client.runs_r46_forms();
    let ticks = crate::generations::dialect(online.world().generation()).combat_ticks_read;
    online.world.follow_attack(ticks, on, real.now());
    let Some(own_id) = online.world().player().map(|player| player.spawn_id) else {
        return;
    };
    let attack = |enabled| {
        move |stamp: crate::outbox::Stamp| {
            ClientCommand::Combat(stamp.on(CombatCommand::AutoAttack { enabled }))
        }
    };
    let toggle = settings.0.installed_client.attack_toggle();
    let live = online.world().connected() && !online.world().is_dead();
    online.world.end_attack();
    // A full queue to the session is the one refusal that passes: the off
    // goes again each frame until it leaves, so the session never stays
    // attacking while the host shows it off. Any other refusal means the
    // session cannot be attacking on this connection.
    if online.world().attack_off_waits() {
        match outbox.try_post(online.world(), attack(false)) {
            Ok(()) => {
                if online.world.attack_off_left() {
                    chat.history.push(toggle_line(toggle, false, &messages));
                }
            }
            Err(crate::outbox::Refusal::Busy) => (),
            Err(_) => online.world.attack_off_void(),
        }
    }
    if online.world.take_assisted_attack(real.now())
        && live
        && standing(online.world(), own_id)
        && outbox.post(online.world(), attack(true)).is_ok()
    {
        online.world.attack_sent(true);
        chat.history.push(toggle_line(toggle, true, &messages));
    }
    if live {
        for Attack(stamp, choice) in requests {
            if Some(stamp.session_id) == online.world().session_id() {
                let enabled = match choice {
                    AttackChoice::Toggle => !online.world().attack().on(),
                    AttackChoice::Set(enabled) => enabled,
                };
                set_attack(
                    enabled,
                    Some(stamp),
                    &mut online,
                    &outbox,
                    &mut chat,
                    &messages,
                    toggle,
                );
            }
        }
    }
    let world = online.world();
    let spawn = world
        .target()
        .selected
        .filter(|id| *id != own_id)
        .and_then(|id| world.spawn(id).map(|spawn| (id, &spawn.state)));
    if live {
        for Consider(stamp, target_id) in considerations {
            if Some(stamp.session_id) != world.session_id() {
                continue;
            }
            if let Some(target_id) = target_id {
                let _ = outbox.send(
                    world,
                    ClientCommand::Combat(stamp.on(CombatCommand::Consider { own_id, target_id })),
                );
            } else {
                // Each typed command gets its local answer; a selected target's
                // assessment remains the server reply's to supply.
                chat.history.push(super::chat::system_line(messages.said_or(
                    0x3307,
                    &[],
                    "Consider whom?",
                )));
            }
        }
    }
    if !live || !keys.has_keyboard() {
        return;
    }
    // The outbox shows why a request did not leave.
    if keys.pressed(Act::Consider) {
        match spawn {
            Some((target_id, _)) => {
                let _ = outbox.post(world, |stamp| {
                    ClientCommand::Combat(stamp.on(CombatCommand::Consider { own_id, target_id }))
                });
            }
            None => {
                if crate::generations::dialect(world.generation()).consider_whom_line {
                    // A fresh Consider press is its own local response, just
                    // like the typed command, not a repeated per-frame refusal.
                    chat.history.push(super::chat::system_line(messages.said_or(
                        13063,
                        &[],
                        "Consider whom?",
                    )));
                } else {
                    chat.refuse(messages.said(12240, &[]));
                }
            }
        }
    }
    if keys.pressed(Act::Hail) {
        let text = spawn.map_or_else(
            || "Hail".to_owned(),
            |(_, spawn)| format!("Hail, {}", display_name(&spawn.name)),
        );
        // A hail is a say, in the active window's tongue (read R49-4 (b)).
        let tongue = outbox.tongue(world);
        let _ = outbox.post(world, |stamp| {
            ClientCommand::Chat(stamp.on(ChatCommand::InAdmission {
                message: OutboundChat::Say(text),
                tongue,
            }))
        });
    }
    let bar_attack = super::hud::hotbar::requested(world, &keys, &bindings, &bar_clicks)
        == Some(super::hud::hotbar::Action::Attack);
    let pressed = keys.pressed(Act::Attack) || attack_button.iter().next().is_some() || bar_attack;
    if pressed {
        let enabled = !online.world().attack().on();
        set_attack(
            enabled,
            None,
            &mut online,
            &outbox,
            &mut chat,
            &messages,
            toggle,
        );
    }
}

/// Whether this spawn stands, as one without a reported posture does.
fn standing(world: &eq_client_core::world::ClientWorld, spawn_id: u16) -> bool {
    world
        .posture(spawn_id)
        .is_none_or(|posture| posture == PostureState::Standing)
}

/// All manual attack actions use the same posture, self-target and outbox
/// checks. Repeating a desired state neither flips it nor repeats its packet.
#[allow(clippy::too_many_arguments)]
fn set_attack(
    enabled: bool,
    stamp: Option<crate::outbox::Stamp>,
    online: &mut super::online::OnlineState,
    outbox: &crate::outbox::Outbox,
    chat: &mut super::chat::ChatState,
    messages: &Messages,
    toggle: eq_client_assets::ui::AttackToggle,
) {
    let world = online.world();
    if enabled == world.attack().on() {
        if enabled
            && world.attack().requested_in(world.session_id())
            && world.player().is_some_and(|player| {
                standing(world, player.spawn_id)
                    && !(toggle.self_target.is_some()
                        && world.target().selected == Some(player.spawn_id))
            })
            && outbox.stamp(world).is_ok()
        {
            online.world.attack_meant();
        }
        return;
    }
    let Some(player) = world.player() else {
        return;
    };
    if enabled
        && let Some(posture) = world
            .posture(player.spawn_id)
            .filter(|posture| *posture != PostureState::Standing)
    {
        chat.refuse(messages.said(refusal(toggle, posture), &[]));
        return;
    }
    if enabled
        && world.target().selected == Some(player.spawn_id)
        && let Some(id) = toggle.self_target
    {
        chat.refuse(messages.said(id, &[]));
        return;
    }
    let Ok(stamp) = stamp.map_or_else(|| outbox.stamp(world), Ok) else {
        return;
    };
    if outbox
        .send(
            world,
            ClientCommand::Combat(stamp.on(CombatCommand::AutoAttack { enabled })),
        )
        .is_err()
    {
        return;
    }
    online.world.attack_sent(enabled);
    if enabled {
        online.world.attack_meant();
    }
    chat.history.push(toggle_line(toggle, enabled, messages));
}

/// While auto attack is on with no one to swing at, says the installed
/// client's line each time a hand's swing comes due, as its program does,
/// and leaves auto attack on: with no target, or with the player as their
/// own. A swing at another target is the server's to answer; the lines the
/// program says for one out of reach, out of sight or not faced are unread
/// (recording checklist 6.357).
pub(super) fn idle_swings(
    time: Res<Time>,
    mut online: ResMut<super::online::OnlineState>,
    settings: Res<crate::ViewerSettings>,
    messages: Res<Messages>,
    mut chat: ResMut<super::chat::ChatState>,
) {
    let world = online.world();
    let idle = settings.0.installed_client.attack_toggle().idle;
    let line = idle
        .zip(world.player())
        .and_then(|(idle, player)| match world.target().selected {
            None => Some((idle, idle.no_target)),
            Some(id) if id == player.spawn_id => Some((idle, idle.self_target)),
            Some(_) => None,
        });
    let Some((idle, id)) = line.filter(|_| world.attack().on() && world.connected()) else {
        online.world.rest_hands();
        return;
    };
    let due = online
        .world
        .idle_swings(time.delta_secs(), idle.bare_hand_tenths);
    for _ in 0..due {
        let mut said = super::chat::system_line(messages.said(id, &[]));
        said.message_type = Some(idle.line_type);
        chat.history.push(said);
    }
}

/// The installed client's refusal to turn auto attack on for a player in
/// this posture, which is not standing.
const fn refusal(toggle: eq_client_assets::ui::AttackToggle, posture: PostureState) -> u32 {
    if matches!(posture, PostureState::Frozen) {
        toggle.frozen
    } else {
        toggle.not_standing
    }
}

/// The line an installed client says as its key turns auto attack on or
/// off, in its colour.
fn toggle_line(
    toggle: eq_client_assets::ui::AttackToggle,
    enabled: bool,
    messages: &Messages,
) -> eq_client_core::chat::ChatLine {
    let id = if enabled { toggle.on } else { toggle.off };
    let mut line = super::chat::system_line(messages.said(id, &[]));
    line.message_type = Some(toggle.line_type);
    line
}

/// Colors the target name by the latest consider result.
pub(super) fn target_color(
    online: Res<super::online::OnlineState>,
    mut names: Query<&mut TextColor, With<super::target::TargetName>>,
) {
    let color = crate::theme::con(
        online
            .world()
            .target()
            .selected
            .and_then(|id| online.world().consider_color(id)),
    );
    for mut text in &mut names {
        if text.0 != color {
            text.0 = color;
        }
    }
}

/// The phrase that sums up a consider colour, and the chat type whose colour
/// it has.
const fn assessment(color: ConColor) -> Option<(u32, u16)> {
    Some(match color {
        ConColor::Gray => (12236, 6),
        ConColor::Green => (12236, 2),
        ConColor::LightBlue => (12232, 18),
        ConColor::Blue => (12227, 4),
        ConColor::White => (12229, 10),
        ConColor::Yellow => (12231, 15),
        ConColor::Red => (12225, 13),
        ConColor::Other(_) => return None,
    })
}

/// A consider colour as the program's fixed palette has it.
pub(crate) fn consider_rgb(color: ConColor) -> Option<[u8; 3]> {
    assessment(color).and_then(|(_, kind)| super::chat::consider_rgb(kind))
}

/// The consider line: the target, its faction standing, and the level
/// assessment.
pub(super) fn consideration_text(
    messages: &Messages,
    name: &str,
    faction: u32,
    color: Option<ConColor>,
) -> super::chat::Said {
    use super::chat::Said;
    let standing = (1..=9)
        .contains(&faction)
        .then(|| messages.format(12211 + faction, &[]));
    // Titanium picks phrases by own level, level difference and a reply field
    // (0x49bbe8–0x49be16). Here each color has one representative summary.
    // Gray reuses green wording. See ARCHITECTURE.md for the native branches.
    let assessment = color.and_then(assessment);
    let name = capitalized(name);
    match (standing, assessment) {
        (Some(standing), Some((id, kind))) => messages
            .said(12239, &[name, standing, messages.format(id, &[])])
            .typed(u32::from(kind)),
        (None, Some((id, kind))) => Said::own(format!(
            "{name} — faction standing unknown (code {faction}) — {}",
            messages.format(id, &[])
        ))
        .typed(u32::from(kind)),
        (Some(standing), None) => {
            Said::own(format!("{name} {standing} — level assessment unknown."))
        }
        (None, None) => Said::own(format!(
            "{name} — faction standing unknown (code {faction}) — level assessment unknown."
        )),
    }
}

/// Installed melee text for the participants, and for nearby Titanium bystanders.
pub(super) fn damage_text(
    messages: &Messages,
    generation: eq_client_core::GameDialect,
    own_id: u16,
    reflexive: Option<u32>,
    names: impl Fn(u16) -> String,
    damage: &Damage,
) -> Option<super::chat::Said> {
    let own_attack = damage.source_id == own_id;
    let own_defense = damage.target_id == own_id;
    let titanium = crate::generations::dialect(generation).damage_lines_read;
    if damage.kind == SPELL_DAMAGE_KIND {
        if titanium {
            return None;
        }
        return match damage.outcome {
            DamageOutcome::Hit(points) if !own_defense && damage.source_id == own_id => {
                Some(messages.said(
                    434,
                    &[capitalized(&names(damage.target_id)), points.to_string()],
                ))
            }
            _ => None,
        };
    }
    if !own_attack && !own_defense && (!titanium || damage.kind >= SPELL_DAMAGE_KIND) {
        return None;
    }
    let (base, third) = verbs(damage.kind);
    let attacker = if own_attack {
        messages.format(12185, &[])
    } else {
        capitalized(&names(damage.source_id))
    };
    let defender = if own_defense {
        // Titanium's own-source/own-target branch chooses the installed
        // reflexive word (0x4a590a-0x4a5937). Other dialects keep their
        // existing wording until their own program has been read.
        let word = if titanium && own_attack && damage.kind < SPELL_DAMAGE_KIND {
            12186
        } else {
            12187
        };
        messages.format(word, &[])
    } else if let Some(word) = reflexive {
        messages.format(word, &[])
    } else {
        names(damage.target_id)
    };
    let verb = if own_attack { base } else { third };
    let avoided = |first: u32, third: u32| {
        if own_defense {
            messages.format(first, &[messages.format(12187, &[])])
        } else {
            messages.format(third, std::slice::from_ref(&defender))
        }
    };
    let reason = match damage.outcome {
        DamageOutcome::Hit(points) => {
            let amount = messages.format(
                if points == 1 { 12161 } else { 12160 },
                &[points.to_string()],
            );
            return Some(messages.said(
                12162,
                &[attacker, messages.format(verb, &[]), defender, amount],
            ));
        }
        DamageOutcome::Miss => messages.format(if own_attack { 12156 } else { 12157 }, &[]),
        DamageOutcome::Block => avoided(12144, 12145),
        DamageOutcome::Parry => avoided(12146, 12147),
        DamageOutcome::Riposte => avoided(12148, 12149),
        DamageOutcome::Dodge => avoided(12150, 12151),
        DamageOutcome::Invulnerable => avoided(12152, 12153),
        DamageOutcome::Rune => {
            if own_defense {
                messages.format(12154, &[])
            } else {
                messages.format(12155, std::slice::from_ref(&defender))
            }
        }
        // A spell's landing and a lifetap come in spell records, which the
        // arm above takes; an unknown code has no line.
        DamageOutcome::Landed | DamageOutcome::Tapped(_) | DamageOutcome::Other(_) => return None,
    };
    Some(messages.said(
        if own_attack { 12158 } else { 12159 },
        &[attacker, messages.format(base, &[]), defender, reason],
    ))
}

/// The native main buffer for kind 231. Server numeric messages stay independent.
pub(super) fn spell_impact_text(
    line: &eq_client_core::world::SpellImpactLine,
    messages: Option<&Messages>,
) -> Option<super::chat::Said> {
    use eq_client_core::world::SpellImpactLine;
    let text = match line {
        SpellImpactLine::Other { target, text } => {
            if text.is_empty() {
                return None;
            }
            let target = display_name(target);
            format!("%T1{text}").replace("%T1", &target)
        }
        SpellImpactLine::Own {
            text,
            amount: Some(amount),
        } => messages?.formatted(
            if *amount == 1 { 12204 } else { 12203 },
            &[text.clone(), amount.to_string()],
        )?,
        SpellImpactLine::Own { text, amount: None } => {
            if text.is_empty() {
                return None;
            }
            text.clone()
        }
    };
    Some(super::chat::Said::official(capitalized(&text)))
}

/// First- and third-person verb string IDs for a Titanium skill number.
const fn verbs(skill: u8) -> (u32, u32) {
    match skill {
        0 | 2 => (12191, 12192),
        1 | 3 => (12179, 12180),
        8 => (12199, 12200),
        10 => (12201, 12202),
        26 | 30 | 38 => (12195, 12196),
        36 => (12193, 12194),
        21 | 23 | 52 => (12197, 12198),
        _ => (12183, 12184),
    }
}

#[cfg(test)]
mod spell_impact_tests;

#[cfg(test)]
mod tests;
