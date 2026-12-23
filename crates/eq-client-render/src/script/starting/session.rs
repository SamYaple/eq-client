//! Starting a front-end step: logging in, choosing a server and a character, creating and deleting one, quitting.
use crate::script::*;

/// Starts the step; false when it stopped the run or could not start.
#[allow(clippy::too_many_lines)]
pub(super) fn started(frame: Frame<'_, '_, '_>, step: &Step) -> bool {
    let Frame {
        commands,
        script,
        keys,
        mouse,
        online,
        front,
        observed,
        exit,
        ..
    } = frame;
    match step {
        Step::DeleteCharacter { name, confirmation } => {
            match online.script_character_deletion(name, confirmation, &observed.1) {
                Ok(request) => {
                    script.deleting = Some(request);
                    info!(character_deletion = %online.deletion.report(), "Character deletion observation");
                }
                Err(reason) => {
                    script.stop(&mut *keys, &mut *mouse, &reason);
                    return false;
                }
            }
        }
        Step::Create(character) | Step::CreateRefused(character) => {
            if online.deletion.blocked() {
                script.stop(
                    &mut *keys,
                    &mut *mouse,
                    "Character deletion is awaiting attention; Back / Disconnect is available",
                );
                return false;
            }
            let sent = online.selection.as_ref().is_some_and(|selection| {
                let mut character = character.clone();
                if let Some(rules) = selection.can_create() {
                    character.start_zone =
                        start_zone_for(rules, &character, online.world().pvp_rule());
                }
                observed
                    .1
                    .send(
                        online.world(),
                        eq_client_core::ClientCommand::CreateCharacter {
                            selection_id: selection.id(),
                            character,
                        },
                    )
                    .is_ok()
            });
            if !sent {
                script.stop(
                    &mut *keys,
                    &mut *mouse,
                    "character creation could not be sent",
                );
                return false;
            }
            // The step waits for the world's answer to this request.
            script.created_before = online.world().creation().map(|last| last.count);
        }
        Step::Login => {
            if front.screen(&*online) != crate::login::Screen::Login || front.running() {
                script.stop(&mut *keys, &mut *mouse, "login needs the login screen");
            } else if let Err(reason) = front.type_scripted() {
                script.stop(&mut *keys, &mut *mouse, &reason);
            } else {
                front.request = Some(crate::login::Request::Connect);
            }
            return false;
        }
        Step::Server(name) => {
            let listed = online.world().servers().and_then(|list| {
                list.servers
                    .iter()
                    .position(|server| server.name.eq_ignore_ascii_case(name))
                    .map(|index| (index, list.servers[index].status.open()))
            });
            match listed {
                Some((index, true)) => {
                    front.highlighted = Some(index);
                    front.request = Some(crate::login::Request::Play);
                }
                Some((_, false)) => {
                    script.stop(&mut *keys, &mut *mouse, "world takes no players now");
                }
                None => script.stop(&mut *keys, &mut *mouse, "world is not listed"),
            }
            return false;
        }
        Step::Select(name) => {
            if online.deletion.blocked() {
                script.stop(
                    &mut *keys,
                    &mut *mouse,
                    "Character deletion is awaiting attention; Back / Disconnect is available",
                );
                return false;
            }
            if !online
                .selection
                .as_mut()
                .is_some_and(|selection| selection.choose_named(name))
            {
                script.stop(&mut *keys, &mut *mouse, "character is not listed");
                return false;
            }
            keys.press(KeyCode::Enter);
            script.held = vec![KeyCode::Enter];
        }
        Step::Quit => {
            script.stop(&mut *keys, &mut *mouse, "quit requested");
            script.progress.phase = Phase::Stopped;
            script.retire(&mut *commands);
            exit.write(AppExit::Success);
            return false;
        }
        _ => unreachable!("only session steps are sent here"),
    }
    true
}
