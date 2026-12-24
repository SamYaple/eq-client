//! The slash commands that are requests to the session at once: camping,
//! postures, pets, corpses, groups and raids, dice and emotes in the
//! player's words.
use crate::chat::commands::{Handled, Line, Ran};
use eq_client_core::{
    Capability, CastCommand, ClientCommand, LeaveCommand, PostureCommand,
    abilities::SkillCommand,
    corpses::CorpseCommand,
    group::GroupCommand,
    listing::ListingCommand,
    pets::PetRequest,
    qol::{Fix, Settings},
    raid::RaidCommand,
    socials::SocialCommand,
    stamp::{Stamp, Stamped},
    who::WhoCommand,
};

/// Sends a game command's requests. A camp also stops the social that runs.
pub(crate) fn command_line(line: &mut Line) -> Option<Handled> {
    Some(send(
        line,
        game_commands(line.text, line.online, line.outbox, line.qol)?,
    ))
}

fn send(line: &mut Line, commands: Result<Vec<ClientCommand>, String>) -> Handled {
    for command in commands? {
        send_game(line.online, line.outbox, command)?;
    }
    if let Some(to) = camp_destination(line.text) {
        line.online.camp_to(to);
        line.asks.ask(crate::socials::Stop);
    }
    Ok(Ran::Done)
}

/// The name of the player the player targets, themself included; empty
/// when the target is no player.
fn targeted_player(online: &crate::online::OnlineState) -> String {
    let world = online.world();
    let Some(id) = world.target().selected else {
        return String::new();
    };
    if world.is_player(id) {
        return world
            .player()
            .map(|player| player.name.clone())
            .unwrap_or_default();
    }
    world
        .spawn(id)
        .filter(|spawn| spawn.state.kind == eq_client_core::SpawnKind::Player)
        .map(|spawn| spawn.state.name.clone())
        .unwrap_or_default()
}

/// A group command by its name: an invitation for the player named, or else
/// the targeted player, which the session refuses when it names no one,
/// unless an invitation waits, which `/invite` alone accepts;
/// or leaving the group, or as its leader removing the target or disbanding it, as the
/// server decides, which with an invitation waiting declines it.
pub(crate) fn group_command(
    name: &str,
    words: &str,
    online: &crate::online::OnlineState,
    session_id: u64,
) -> ClientCommand {
    match name {
        // With an invitation waiting, `/invite` alone accepts it, as the
        // program's handler does (0x49d3cc, which joins through 0x49d7b6).
        "invite" if words.trim().is_empty() && online.world().group_invitation().is_some() => {
            crate::group::joining(online.world(), session_id)
        }
        "invite" => ClientCommand::Group(
            Stamp::now(session_id).on(GroupCommand::Invite {
                name: words
                    .split_whitespace()
                    .next()
                    .map_or_else(|| targeted_player(online), str::to_owned),
            }),
        ),
        _ => match online.world().group_invitation() {
            Some(inviter) => {
                ClientCommand::Group(Stamp::now(session_id).on(GroupCommand::Decline {
                    inviter: inviter.to_owned(),
                    invitation_id: online.world().group_invitation_id(),
                }))
            }
            None => ClientCommand::Group(Stamp::now(session_id).on(GroupCommand::Disband)),
        },
    }
}

/// The range `/random` rolls in: 0 to 100 without words, 0 to one number,
/// or between two.
pub(crate) fn random_range(words: &str) -> Result<(u32, u32), String> {
    let numbers = words
        .split_whitespace()
        .map(str::parse::<u32>)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| "Use /random, /random high or /random low high".to_owned())?;
    match numbers[..] {
        [] => Ok((0, 100)),
        [high] => Ok((0, high)),
        [low, high] => Ok((low, high)),
        _ => Err("Use /random, /random high or /random low high".to_owned()),
    }
}

/// Whose target `/assist` takes: the player named, among those in the zone,
/// or else the player's target.
pub(crate) fn assisted(words: &str, online: &crate::online::OnlineState) -> Result<u16, String> {
    let world = online.world();
    let Some(name) = words.split_whitespace().next() else {
        return world
            .target()
            .selected
            .ok_or_else(|| crate::slash::NO_TARGET.to_owned());
    };
    if let Some(player) = world
        .player()
        .filter(|player| player.name.eq_ignore_ascii_case(name))
    {
        return Ok(player.spawn_id);
    }
    world
        .spawns()
        .values()
        .find(|spawn| {
            spawn.state.kind == eq_client_core::SpawnKind::Player
                && spawn.state.name.eq_ignore_ascii_case(name)
        })
        .map(|spawn| spawn.state.spawn_id)
        .ok_or_else(|| format!("No one named {name} is in the zone."))
}

fn supports_own_corpse_pull(generation: eq_client_core::GameDialect) -> bool {
    crate::generations::dialect(generation).own_corpse_pull
}

/// The targeted corpse; no target means none, including for `/corpsedrop`.
fn targeted_corpse(online: &crate::online::OnlineState) -> Result<u16, String> {
    let world = online.world();
    if let Some(id) = world.target().selected.filter(|id| {
        world.spawn(*id).is_some_and(|spawn| {
            spawn.state.kind == eq_client_core::SpawnKind::PlayerCorpse
                || (supports_own_corpse_pull(world.generation())
                    && spawn.state.kind == eq_client_core::SpawnKind::NpcCorpse)
        })
    }) {
        return Ok(id);
    }
    Err("You must first target a corpse.".to_owned())
}

/// A single own corpse can be pulled without a target. Several require an
/// explicit choice until the native spawn-list traversal order is represented.
fn corpse_for_pull(online: &crate::online::OnlineState) -> Result<u16, String> {
    if let Ok(id) = targeted_corpse(online) {
        return Ok(id);
    }
    let world = online.world();
    if supports_own_corpse_pull(world.generation())
        && let Some(player) = world.player()
    {
        let mut own = world
            .spawns()
            .values()
            .filter(|spawn| eq_client_core::entities::owns_corpse(&player.name, &spawn.state));
        if let Some(corpse) = own.next()
            && own.next().is_none()
        {
            return Ok(corpse.state.spawn_id);
        }
    }
    Err("You must first target a corpse.".to_owned())
}

/// Slash commands about the player and those around them: how `/who`
/// lists the player, dice, emotes, assisting and groups. None for any other
/// line.
fn social_commands(
    name: &str,
    words: &str,
    online: &crate::online::OnlineState,
    stamp: &dyn Fn() -> Result<crate::outbox::Stamp, String>,
) -> Option<Result<Vec<ClientCommand>, String>> {
    Some(match name {
        // How `/who` lists the player: away, anonymous or roleplaying.
        "afk" => {
            stamp().map(|stamp| vec![ClientCommand::Listing(stamp.on(ListingCommand::ToggleAway))])
        }
        "anonymous" | "roleplay" if words.is_empty() => stamp().map(|stamp| {
            vec![if name == "roleplay" {
                ClientCommand::Listing(stamp.on(ListingCommand::ToggleRoleplay))
            } else {
                ClientCommand::Listing(stamp.on(ListingCommand::ToggleAnonymous))
            }]
        }),
        // Titanium's `/sheathe` (eqgame.exe 0x465dea) and `/aggressive`
        // (0x465e51) flip one bit of the player's state word and tell the
        // server; they print nothing.
        "sheathe" | "aggressive" if online.world().can(Capability::WeaponStances) => {
            stamp().map(|stamp| {
                use eq_client_core::appearance::Stance;
                let stance = if name == "sheathe" {
                    Stance::Sheathed
                } else {
                    Stance::Aggressive
                };
                vec![ClientCommand::Social(
                    stamp.on(SocialCommand::ToggleStance { stance }),
                )]
            })
        }
        // Titanium's `/rewind` (0x469609) sends an empty message and prints
        // nothing; the server answers and moves the player.
        "rewind" if online.world().can(Capability::Rewinding) => {
            stamp().map(|stamp| vec![ClientCommand::Social(stamp.on(SocialCommand::Rewind))])
        }
        // Titanium's `/movelog` (0x46a18a) and `/webupdate` (0x465a7e) send
        // their messages and print nothing; where the session offers
        // neither (P99 before an attended look, the Mac servers) they do
        // nothing at all, which looks the same.
        "movelog" | "webupdate" => {
            if !online.world().can(Capability::ServerReports) {
                return Some(Ok(Vec::new()));
            }
            let command = if name == "movelog" {
                SocialCommand::MoveLog
            } else {
                SocialCommand::WebUpdate
            };
            stamp().map(|stamp| vec![ClientCommand::Social(stamp.on(command))])
        }
        "spellscribe" if online.world().spell_scribe_eligibility() == Some(false) => Ok(Vec::new()),
        "spellscribe"
            if online.world().spell_scribe_eligibility() == Some(true)
                && online.world().can(Capability::SpellScribeUtility) =>
        {
            stamp().map(|stamp| vec![ClientCommand::Social(stamp.on(SocialCommand::SpellScribe))])
        }
        // A die from 0 to 100, from 0 to the number given, or between the
        // two given; the server orders them.
        "random" => random_range(words).and_then(|(low, high)| {
            Ok(vec![ClientCommand::Social(
                stamp()?.on(SocialCommand::Random { low, high }),
            )])
        }),
        // An emote, in the player's words after their name.
        "emote" if !words.is_empty() => stamp().map(|stamp| {
            vec![ClientCommand::Social(stamp.on(SocialCommand::Emote {
                text: words.to_owned(),
            }))]
        }),
        // The target of the player named, or else of the player's target.
        "assist" => assisted(words, online).and_then(|spawn_id| {
            Ok(vec![ClientCommand::Social(
                stamp()?.on(SocialCommand::Assist { spawn_id }),
            )])
        }),
        // Groups: an invitation takes a name, the rest no words.
        // Raids: an invitation takes a name or the targeted player, the rest
        // no words.
        "raidinvite" => stamp().map(|stamp| {
            vec![ClientCommand::Raid(
                stamp.on(RaidCommand::Invite {
                    name: words
                        .split_whitespace()
                        .next()
                        .map_or_else(|| targeted_player(online), str::to_owned),
                }),
            )]
        }),
        // The lead, handed to the player named or else to the target.
        "makeraidleader" => stamp().map(|stamp| {
            vec![ClientCommand::Raid(
                stamp.on(RaidCommand::MakeLeader {
                    name: words
                        .split_whitespace()
                        .next()
                        .map_or_else(|| targeted_player(online), str::to_owned),
                }),
            )]
        }),
        "raidaccept" | "raiddecline" | "raiddisband" if words.is_empty() => stamp().map(|stamp| {
            vec![ClientCommand::Raid(stamp.on(match name {
                "raidaccept" => RaidCommand::Accept,
                "raiddecline" => RaidCommand::Decline,
                _ => RaidCommand::Leave,
            }))]
        }),
        "invite" | "disband" if name == "invite" || words.is_empty() => {
            stamp().map(|stamp| vec![group_command(name, words, online, stamp.session_id)])
        }
        _ => return None,
    })
}

/// Where a typed `/camp` ends, for a line that is one and whose words
/// [`game_commands`] took; None for any other line.
pub(crate) fn camp_destination(input: &str) -> Option<eq_client_core::camp::CampTo> {
    let command = input.strip_prefix('/')?.trim();
    let (name, words) = command
        .split_once(char::is_whitespace)
        .unwrap_or((command, ""));
    name.eq_ignore_ascii_case("camp")
        .then(|| eq_client_core::camp::destination(words).ok())
        .flatten()
}

/// Builds the Bard's explicit song stop after checking the input and admission.
fn stop_song_command(
    words: &str,
    world: &eq_client_core::world::ClientWorld,
    stamp: impl FnOnce() -> Result<crate::outbox::Stamp, String>,
) -> Result<ClientCommand, String> {
    if !words.trim().is_empty() {
        return Err("Use /stopsong without arguments".into());
    }
    let player = world.player().ok_or("Enter the world first")?;
    if player.class != Some(8) {
        return Err("Only Bards can stop a song".into());
    }
    let stamp = stamp()?;
    Ok(ClientCommand::Casting(stamp.on(CastCommand::StopSong)))
}

/// Builds a pet order from the current ownership and selected target.
fn pet_order(
    words: &str,
    world: &eq_client_core::world::ClientWorld,
    stamp: impl FnOnce() -> Result<crate::outbox::Stamp, String>,
) -> Result<ClientCommand, String> {
    let command = eq_client_core::pet::command(words)
        .ok_or_else(|| format!("Unknown pet command: {words}"))?;
    let stamp = stamp()?;
    Ok(ClientCommand::Pet(stamp.on(PetRequest::Order {
        command,
        pet: world.pet_intent(),
        target: world.target_intent().filter(|_| command.names_target()),
    })))
}

/// The posture `/sit` asks for. Where the generation's sit toggle stands a
/// player lying or looting (`SitToggle`; Titanium's `/sit` runs it,
/// 0x46a445, read R19), so does this; otherwise it sits, as before. The
/// toggle's refusal under a mesmerize is not modelled here (recording
/// checklist 6.455).
fn sit_command(world: &eq_client_core::world::ClientWorld) -> eq_client_core::Posture {
    let posture = world
        .player()
        .and_then(|player| world.posture(player.spawn_id));
    if matches!(
        posture,
        Some(
            eq_client_core::PostureState::Lying
                | eq_client_core::PostureState::Looting
                | eq_client_core::PostureState::Bandaging
        )
    ) && world.generation().sit_toggle().stands_lying_and_looting
    {
        eq_client_core::Posture::Standing
    } else {
        eq_client_core::Posture::Sitting
    }
}

/// Slash commands that are game actions rather than chat; None means ordinary chat.
pub(crate) fn game_commands(
    input: &str,
    online: &crate::online::OnlineState,
    outbox: &crate::outbox::Outbox,
    qol: &Settings,
) -> Option<Result<Vec<ClientCommand>, String>> {
    let command = input.strip_prefix('/')?.trim();
    let (name, words) = command
        .split_once(char::is_whitespace)
        .unwrap_or((command, ""));
    let name = name.to_ascii_lowercase();
    let stamp = || {
        outbox
            .stamp(online.world())
            .map_err(|refusal| refusal.text().to_owned())
    };
    let posture = |posture| {
        let stamp = stamp()?;
        let player = online.world().player().ok_or("Enter the world first")?;
        Ok(ClientCommand::Posture(stamp.on(PostureCommand::Set {
            spawn_id: player.spawn_id,
            posture,
        })))
    };
    if let Some(commands) = social_commands(&name, words, online, &stamp) {
        return Some(commands);
    }
    if let Some(command) = class_command(&name, words, online.world(), &stamp) {
        return Some(command.map(|command| command.into_iter().collect()));
    }
    Some(match name.as_str() {
        "stopsong" => stop_song_command(words, online.world(), stamp).map(|command| vec![command]),
        "who" => {
            eq_client_core::who::parse(words, online.world().who_guild()).and_then(|request| {
                if !request.everywhere {
                    return Err("The zone's /who is listed by chat, not sent".into());
                }
                Ok(vec![ClientCommand::Who(stamp()?.on(WhoCommand::All {
                    filter: request.filter,
                }))])
            })
        }
        // Who may drag the player's corpses; the session refuses no name.
        "consent" | "deny" => stamp().map(|stamp| {
            vec![ClientCommand::Corpse(stamp.on(CorpseCommand::Consent {
                name: words.to_owned(),
                given: name == "consent",
            }))]
        }),
        // A command to the player's pet, aimed at the target where it takes one.
        // A word that names no order sends nothing and says nothing, as the
        // program's sender skips it (0x49975b, read R49-22a).
        "pet" if eq_client_core::pet::command(words).is_none() => Ok(Vec::new()),
        "pet" => pet_order(words, online.world(), stamp).map(|command| vec![command]),
        // The ordinary camp sits and prepares first. Immediate exit is an
        // explicit opt-in, still completed by the session's logout reply.
        "camp" => eq_client_core::camp::destination(words).and_then(|_| {
            if qol.on(Fix::ExitAtOnce) {
                let stamp = stamp()?;
                return Ok(vec![ClientCommand::Leave(stamp.on(LeaveCommand::AtOnce))]);
            }
            let sit = posture(eq_client_core::Posture::Sitting)?;
            let stamp = stamp()?;
            let camp = if qol.on(Fix::KeepCampingWhenHit)
                && online.world().can(Capability::GameplayDepartures)
            {
                LeaveCommand::CampKeepingSeat
            } else {
                LeaveCommand::Camp
            };
            Ok(vec![sit, ClientCommand::Leave(stamp.on(camp))])
        }),
        // The rest take no words; with words, they are chat.
        _ if !words.is_empty() => return None,
        // A player's corpse the player targets, pulled close or dragged.
        "corpse" | "corpsedrag" => corpse_for_pull(online).and_then(|spawn_id| {
            let stamp = stamp()?;
            Ok(vec![if name == "corpse" {
                ClientCommand::Corpse(stamp.on(CorpseCommand::Summon { spawn_id }))
            } else {
                ClientCommand::Corpse(stamp.on(CorpseCommand::Drag { spawn_id }))
            }])
        }),
        // The targeted corpse, or every corpse when none is targeted.
        "corpsedrop" => stamp().map(|stamp| {
            vec![ClientCommand::Corpse(stamp.on(CorpseCommand::Drop {
                spawn_id: targeted_corpse(online).ok(),
            }))]
        }),
        "sit" => posture(sit_command(online.world())).map(|command| vec![command]),
        "stand" => posture(eq_client_core::Posture::Standing).map(|command| vec![command]),
        "ranged" => {
            if words.trim().is_empty() {
                stamp().and_then(|stamp| {
                    crate::combat::ranged_command(online.world(), stamp)
                        .map(|command| vec![command])
                })
            } else {
                Err("Use /ranged without arguments".into())
            }
        }
        _ => return None,
    })
}

fn class_command(
    name: &str,
    words: &str,
    world: &eq_client_core::world::ClientWorld,
    stamp: &dyn Fn() -> Result<crate::outbox::Stamp, String>,
) -> Option<Result<Option<ClientCommand>, String>> {
    Some(match name {
        "harmtouch" | "layonhands" => {
            let ability = eq_client_core::knights::KnightAbility::named(name)?;
            if words.is_empty() {
                stamp().and_then(|stamp| crate::abilities::knight_command(ability, world, stamp))
            } else {
                Err(format!("Use /{name} without arguments"))
            }
        }
        "stoptracking" if words.is_empty() => stamp().map(|stamp| {
            Some(ClientCommand::Skill(stamp.on(SkillCommand::Track {
                action: eq_client_core::tracking::TrackAction::Stop,
            })))
        }),
        _ => return None,
    })
}

/// Sends a game command. `/stoptracking` also closes the track window as it
/// stops (read R14 section 2).
fn send_game(
    online: &mut crate::online::OnlineState,
    outbox: &crate::outbox::Outbox,
    command: ClientCommand,
) -> Result<(), crate::outbox::Refusal> {
    // An explicit /stopsong cancels local playback before attempting
    // to stop a song. Only the worker can report whether one was playing.
    if matches!(
        command,
        ClientCommand::Casting(Stamped {
            command: CastCommand::StopSong,
            ..
        })
    ) {
        online.clear_melody();
    }
    let stops_tracking = matches!(
        command,
        ClientCommand::Skill(Stamped {
            command: SkillCommand::Track {
                action: eq_client_core::tracking::TrackAction::Stop,
                ..
            },
            ..
        })
    );
    outbox.send(online.world(), command)?;
    if stops_tracking {
        online.close_track_window();
    }
    Ok(())
}

#[cfg(test)]
mod corpse_tests;
