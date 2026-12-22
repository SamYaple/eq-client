//! Starting a step that says or asks something: slash lines, chat, socials, requests and their answers.
use crate::script::*;

/// Says or asks it at once: none of these steps lasts past its frame.
#[allow(clippy::too_many_lines)]
pub(super) fn said(frame: Frame<'_, '_, '_>, step: &Step, single_step: bool) {
    let Frame {
        commands,
        script,
        keys,
        mouse,
        online,
        chat,
        shown,
        item,
        observed,
        real,
        inspect_editors,
        raid_editors,
        messages,
        client,
        ..
    } = frame;
    match step {
        Step::Slash(_)
        | Step::Gm(_)
        | Step::Chat(_)
        | Step::AlternateAdvancement(_)
        | Step::Task(_)
            if !online.in_world() =>
        {
            // The worker discards commands while zoning, dead or disconnected.
            script.stop(
                &mut *keys,
                &mut *mouse,
                concat!(
                    "slash, gm, chat, AA and task steps need a character in the world; ",
                    "wait_online or wait_zone first"
                ),
            );
        }
        Step::Slash(command) => {
            // A social, however it is spelled, keeps the named step's ownership.
            let spelled = crate::commands::spelled(command);
            if spelled
                .as_deref()
                .is_some_and(|line| crate::socials::Request::parse(line).is_some())
            {
                script.stop(
                    &mut *keys,
                    &mut *mouse,
                    "Use a named social step in a script.",
                );
                return;
            }
            let qol = observed
                .8
                .as_ref()
                .map_or_else(Default::default, |options| options.options.qol);
            // The line runs exactly as a typed one, stamped with the script's
            // admission: the same rules, paces, camp and departures.
            let outbox = observed.1.for_script(script.chat_admission());
            if let Err(error) =
                crate::chat::submit_typed_line(command, &mut *chat, &mut *online, &outbox, &qol)
            {
                script.stop(&mut *keys, &mut *mouse, &error);
            } else if outbox.sent_chat() {
                // A typed chat word (`say`, `ooc` and the rest) meets the
                // session's pace, so a refusal after it fails this step.
                script.chatted = Some((real.now(), script.progress.line()));
            }
        }
        Step::Social(command) => {
            if !online.in_world() {
                script.stop(
                    &mut *keys,
                    &mut *mouse,
                    "social script steps need a character in the world",
                );
                return;
            }
            let request = crate::socials::Request::parse(command)
                .unwrap_or_else(|| Err("expected a social control request".into()))
                .and_then(|request| {
                    chat.queue_social(request, Some(script.progress.identity.clone()))
                });
            match request {
                Ok(()) => {
                    script.stepped_social = single_step;
                    script.chatted = Some((real.now(), script.progress.line()));
                }
                Err(error) => script.stop(&mut *keys, &mut *mouse, &error),
            }
        }
        Step::Give => {
            let world = online.world();
            let Some(target) = world.target().selected else {
                script.stop(&mut *keys, &mut *mouse, "give needs a target");
                return;
            };
            if world.target_stale() {
                script.stop(
                    &mut *keys,
                    &mut *mouse,
                    "give target is no longer available",
                );
            } else if let Err(failure) = crate::give::offer(target, &mut *online, &observed.1) {
                script.stop(&mut *keys, &mut *mouse, failure.text());
            }
        }
        Step::Interact {
            admission,
            spawn,
            revision,
        } => {
            // A boat goes to the piloting request, as a right-click does,
            // under this script's world (read R35).
            let world = online.world();
            if world.in_world()
                && world.session_id() == Some(*admission)
                && world.target().selected == Some(*spawn)
                && !world.target_stale()
                && world
                    .spawn(*spawn)
                    .is_some_and(|known| known.revision == *revision)
                && crate::trade::spawn_use::boat(world, *spawn)
            {
                let scope = observed.1.script_world(world);
                chat.interact_with_boat(*spawn, scope);
                return;
            }
            if let Err(reason) = observed.2.script_interact(
                &mut *online,
                &observed.1,
                &mut *shown,
                client,
                (*admission, *spawn, *revision),
            ) {
                script.stop(&mut *keys, &mut *mouse, reason);
            }
        }
        Step::RespondToPopup {
            admission,
            serial,
            action,
        } => {
            if let Err(reason) = crate::dialogs::respond(
                online.world(),
                &observed.1,
                *admission,
                *serial,
                *action,
                real.now(),
            ) {
                script.stop(&mut *keys, &mut *mouse, reason);
            }
        }
        Step::AnswerSacrifice {
            admission,
            sequence,
            accept,
        } => {
            let id = eq_client_core::confirmations::ConsentId {
                session_id: *admission,
                kind: eq_client_core::confirmations::ConsentKind::Sacrifice,
                sequence: *sequence,
            };
            match crate::sacrifice::answer_script(
                &mut *online,
                &observed.1,
                (id, *accept),
                script.chat_admission(),
                client,
                messages.as_deref(),
            ) {
                Ok(Some(line)) => chat.history.push(line),
                Ok(None) => (),
                Err(reason) => script.stop(&mut *keys, &mut *mouse, reason),
            }
        }
        Step::InspectPlayer {
            admission,
            spawn,
            revision,
        } => {
            if let Err(reason) =
                crate::dialogs::inspect(online.world(), &observed.1, *admission, *spawn, *revision)
            {
                script.stop(&mut *keys, &mut *mouse, reason);
            }
        }
        Step::RaidText {
            admission,
            member,
            text,
        } => {
            if let Err(reason) = crate::raid::details::set(
                &*online,
                &*shown,
                *admission,
                member.as_deref(),
                text,
                &mut *raid_editors,
            ) {
                script.stop(&mut *keys, &mut *mouse, reason);
            }
        }
        Step::InspectNote { admission, text } => {
            if let Err(reason) = crate::dialogs::note::set(
                &*online,
                &*shown,
                *admission,
                text,
                &mut *inspect_editors,
            ) {
                script.stop(&mut *keys, &mut *mouse, reason);
            }
        }
        Step::InspectLink {
            admission,
            message,
            ordinal,
        } => {
            let result = (|| {
                if !online.in_world() || online.world().session_id() != Some(*admission) {
                    return Err("Item inspection needs the current admission");
                }
                let (_, _, link) = chat
                    .script_links(*admission)
                    .find(|(id, index, _)| id == message && index == ordinal)
                    .ok_or("Item link is unknown or no longer available")?;
                item.inspect_link(link, &*online, &observed.1, real.now())
            })();
            if let Err(reason) = result {
                script.stop(&mut *keys, &mut *mouse, reason);
            }
        }
        Step::ComposeLink {
            admission,
            message,
            ordinal,
        } => {
            if let Err(reason) = chat.write_for_script(|chat| {
                chat.compose_link((*admission, *message, *ordinal), &*online)
            }) {
                script.stop(&mut *keys, &mut *mouse, reason);
            }
        }
        Step::ComposeOwnedLink { admission, slot } => {
            let world = online.world();
            if !online.in_world() || world.session_id() != Some(*admission) {
                script.stop(
                    &mut *keys,
                    &mut *mouse,
                    "Item link composition needs the current admission",
                );
            } else if let Err(reason) =
                chat.write_for_script(|chat| chat.compose_owned_link(*slot, &*online))
            {
                script.stop(&mut *keys, &mut *mouse, &reason);
            }
        }
        Step::AlternateAdvancement(request) => {
            // One command and done: the session decides, and its refusal is
            // said in chat; the step never waits on the server or retries.
            if let Err(error) = aa_request(*request, script.chat_admission(), &observed.1, &*online)
            {
                script.stop(&mut *keys, &mut *mouse, &error);
            }
        }
        Step::Task(request) => {
            // One answer to the offer held now; a refusal stops the script.
            if let Err(error) = crate::task_offer::script_answer(
                *request,
                script.chat_admission(),
                &mut *commands,
                &observed.1,
                &mut *online,
            ) {
                script.stop(&mut *keys, &mut *mouse, &error);
            }
        }
        Step::Gm(_) | Step::Chat(_) => {
            let command = match step {
                Step::Gm(command) => gm_request(command, script.local, online.world()),
                Step::Chat(chat) => Ok(eq_client_core::ClientCommand::SendChat(chat.clone())),
                _ => return,
            };
            // Whatever goes as chat meets the session's pace, a `#` command
            // among it, so a refusal after it fails this step (6.523).
            let chats = command.as_ref().is_ok_and(crate::outbox::is_chat);
            let sent = command.and_then(|command| {
                observed
                    .1
                    .for_script(script.chat_admission())
                    .send(online.world(), command)
                    .map_err(|refusal| refusal.text().to_owned())
            });
            match sent {
                Err(error) => script.stop(&mut *keys, &mut *mouse, &error),
                Ok(()) if chats => {
                    script.chatted = Some((real.now(), script.progress.line()));
                }
                Ok(()) => (),
            }
        }
        _ => unreachable!("only say steps are sent here"),
    }
}
