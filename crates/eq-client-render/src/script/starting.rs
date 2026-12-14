//! Starting the next step: the statement queue, the menu, and each step's first frame.
use super::*;

/// Takes the next step off the queue and starts it.
#[allow(clippy::too_many_lines)]
pub(super) fn next(frame: Frame<'_, '_, '_>) {
    let Frame {
        commands,
        script,
        keys,
        mouse,
        online,
        chat,
        moves,
        front,
        sounds,
        menu,
        shown,
        item,
        observed,
        players,
        bodies,
        collision,
        cameras,
        buttons,
        layout,
        aim,
        detached_camera,
        real,
        bridge,
        inspect_editors,
        raid_editors,
        messages,
        exit,
        client,
        now,
        window,
        native_busy,
        ..
    } = frame;
    script.progress.complete_step();
    let single_step = matches!(script.mode, RunMode::OneStep);
    if script.mode != RunMode::PauseRequested
        && script.steps.is_empty()
        && script.language.as_ref().is_some_and(|run| run.paced(now))
    {
        return;
    }
    let skipped_breakpoint = script.debug.skip;
    if !script.advance(now) || script.breakpoint(now) {
        if matches!(script.mode, RunMode::Paused(_)) {
            script.release(&mut *keys, &mut *mouse);
        }
        return;
    }
    let sight = sight::Sight {
        motion: Some(&observed.4),
        world: online.world(),
        spells: observed.8.as_deref(),
        clock: client.clock(),
        now: real.now(),
        chat: Some(&*chat),
        text_mark: script.text_mark.unwrap_or_default(),
        filters: observed
            .9
            .as_deref()
            .map(|options| &options.options.chat_filters),
        shown: Some(&*shown),
    };
    if let Err(reason) = script.queue_statement(&sight, now) {
        script.stop(&mut *keys, &mut *mouse, &reason);
        script.retire(&mut *commands);
        return;
    }
    let Some(QueuedStep { step, line }) = script.steps.pop_front() else {
        return;
    };
    // A walk may have just completed while native UI input was active. Do not
    // hand that movement exemption to a subsequent click or authored key step.
    if native_busy && !walking::is_step(&step) && !input::independent(&step) {
        script.steps.push_front(QueuedStep { step, line });
        // The interpreter materialized this action after the debugger check,
        // but it has not executed the line or used a single-step request yet.
        script.debug.skip = skipped_breakpoint;
        if single_step {
            script.mode = RunMode::OneStep;
        }
        script.owns_input = false;
        script.progress.phase = Phase::WaitingForInput;
        return;
    }
    // A window the EQ menu doesn't list ends the script before the menu is
    // opened, so a failed entry never leaves the menu open behind it.
    if !menu.open
        && let Some(ClickTarget::Toggle(key)) = entry_target(&step)
        && let Some(id) = crate::windows::WindowId::named(key)
        && !crate::windows::menu::lists(
            id,
            front.screen(&*online) == crate::login::Screen::World,
            &*shown,
        )
    {
        let reason = format!("the EQ menu does not list the {key} window");
        script.stop(&mut *keys, &mut *mouse, &reason);
        return;
    }
    // An entry of the closed EQ menu: the script opens the menu with its own
    // button first, as a player would, then comes back to the entry.
    let (step, authored) = match opens_menu_first(&step, menu.open, script.menu_opening, now) {
        Ok(MenuWait::OpenFirst) => {
            script.menu_opening = entry_target(&step).map(MenuOpening::Clicking);
            script.steps.push_front(QueuedStep { step, line });
            (
                Step::Click(ClickTarget::Button("selector", "EQButton")),
                false,
            )
        }
        Ok(MenuWait::Opening) => {
            // The menu opens a frame or more after the button's release.
            script.steps.push_front(QueuedStep { step, line });
            return;
        }
        Ok(MenuWait::Go) => {
            script.menu_opening = None;
            (step, true)
        }
        Err(reason) => {
            script.stop(&mut *keys, &mut *mouse, &reason);
            return;
        }
    };
    if authored || script.progress.flow.is_none() {
        script.progress.begin(line);
    } else {
        script.progress.line = line;
    }
    screenshot::log_step(&step);
    let step = if let Step::CrossZone {
        zone,
        exit,
        timeout,
    } = &step
    {
        match safeguards::Crossing::start(&*online, zone, now + *timeout, exit.is_none()) {
            Err(reason) => {
                script.stop(&mut *keys, &mut *mouse, reason);
                return;
            }
            Ok(crossing) => {
                script.cancel_press(&mut *buttons, &mut *commands);
                script.release(&mut *keys, &mut *mouse);
                script.clear_world_step();
                script.progress.expected_world = Some(crossing.source.clone());
                script.crossing = Some(crossing);
                let Some((reference, range)) = exit else {
                    return;
                };
                Step::WalkPlace {
                    destination: PlaceDestination::ExitReference(*reference),
                    range: *range,
                    duration: *timeout,
                }
            }
        }
    } else {
        step
    };
    match &step {
        Step::CrossZone { .. } => unreachable!("cross_zone was expanded above"),
        Step::AbortIf(guard) => {
            if let Err(reason) = script.guards.arm(*guard, &*online, real.now()) {
                script.stop(&mut *keys, &mut *mouse, reason);
            }
            return;
        }
        Step::RunbookMark(id, item) => {
            if let Err(reason) = bridge
                .as_mut()
                .ok_or("no active Runbook")
                .and_then(|bridge| bridge.mark(*id, item, &*online))
            {
                script.stop(&mut *keys, &mut *mouse, reason);
            }
            return;
        }
        Step::DeleteCharacter { name, confirmation } => {
            match online.script_character_deletion(name, confirmation, &observed.1) {
                Ok(request) => {
                    script.deleting = Some(request);
                    info!(character_deletion = %online.deletion.report(), "Character deletion observation");
                }
                Err(reason) => {
                    script.stop(&mut *keys, &mut *mouse, &reason);
                    return;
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
                return;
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
                return;
            }
            // The step waits for the world's answer to this request.
            script.created_before = online.world().creation().map(|last| last.count);
        }
        Step::Slash(_) | Step::Gm(_) | Step::Chat(_) | Step::AlternateAdvancement(_)
            if !online.in_world() =>
        {
            // The worker discards commands while zoning, dead or disconnected.
            script.stop(
                &mut *keys,
                &mut *mouse,
                concat!(
                    "slash, gm, chat and AA steps need a character in the world; ",
                    "wait_online or wait_zone first"
                ),
            );
            return;
        }
        Step::Drag(window, to) => {
            if let Some(id) = crate::windows::WindowId::named(window) {
                moves.0.push((id, *to));
            }
            return;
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
                .9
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
            return;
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
            return;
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
            return;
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
            return;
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
            return;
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
            return;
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
            return;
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
            return;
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
            return;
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
            return;
        }
        Step::ComposeLink {
            admission,
            message,
            ordinal,
        } => {
            if let Err(reason) = chat.compose_link((*admission, *message, *ordinal), &*online) {
                script.stop(&mut *keys, &mut *mouse, reason);
            }
            return;
        }
        Step::ComposeOwnedLink { admission, slot } => {
            let world = online.world();
            if !online.in_world() || world.session_id() != Some(*admission) {
                script.stop(
                    &mut *keys,
                    &mut *mouse,
                    "Item link composition needs the current admission",
                );
            } else if let Err(reason) = chat.compose_owned_link(*slot, &*online) {
                script.stop(&mut *keys, &mut *mouse, &reason);
            }
            return;
        }
        Step::AlternateAdvancement(request) => {
            // One command and done: the session decides, and its refusal is
            // said in chat; the step never waits on the server or retries.
            if let Err(error) = aa_request(*request, script.chat_admission(), &observed.1, &*online)
            {
                script.stop(&mut *keys, &mut *mouse, &error);
            }
            return;
        }
        Step::Gm(_) | Step::Chat(_) => {
            let command = match &step {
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
            return;
        }
        Step::PressWindow(name) => {
            let window = crate::windows::WindowId::named(name)
                .filter(|window| window.describe().toggle != crate::windows::Toggle::Never);
            if let Some(window) = window.filter(|_| online.world().in_world()) {
                chat.toggled = Some(window);
            } else {
                script.stop(
                    &mut *keys,
                    &mut *mouse,
                    "that window shortcut needs a character in the world",
                );
                return;
            }
        }
        Step::Press(chord) | Step::Hold(chord, _) => {
            for key in chord {
                keys.press(*key);
            }
            script.held.clone_from(chord);
        }
        Step::KeyDown(chord) => {
            for key in chord {
                if !script.latched.contains(key) {
                    keys.press(*key);
                    script.latched.push(*key);
                }
            }
        }
        Step::KeyUp(chord) => {
            for key in chord {
                if let Some(index) = script.latched.iter().position(|held| held == key) {
                    script.latched.remove(index);
                    if !script.held.contains(key) {
                        keys.release(*key);
                    }
                }
            }
        }
        Step::Login => {
            if front.screen(&*online) != crate::login::Screen::Login || front.running() {
                script.stop(&mut *keys, &mut *mouse, "login needs the login screen");
            } else if let Err(reason) = front.type_scripted() {
                script.stop(&mut *keys, &mut *mouse, reason);
            } else {
                front.request = Some(crate::login::Request::Connect);
            }
            return;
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
            return;
        }
        Step::Select(name) => {
            if online.deletion.blocked() {
                script.stop(
                    &mut *keys,
                    &mut *mouse,
                    "Character deletion is awaiting attention; Back / Disconnect is available",
                );
                return;
            }
            if !online
                .selection
                .as_mut()
                .is_some_and(|selection| selection.choose_named(name))
            {
                script.stop(&mut *keys, &mut *mouse, "character is not listed");
                return;
            }
            keys.press(KeyCode::Enter);
            script.held = vec![KeyCode::Enter];
        }
        Step::Camera {
            heading,
            relative,
            pitch,
            radius,
        } => {
            let base = if *relative {
                players
                    .single()
                    .map_or(0.0, |transform| report::placement(transform).3)
            } else {
                0.0
            };
            for mut camera in &mut *cameras {
                // The view holds the pitch and distance within its own
                // ranges from the next frame, as it holds the mouse's.
                camera.reset_view();
                camera.yaw = crate::behind(eq_client_core::render_heading(base + *heading));
                camera.pitch = pitch.to_radians();
                if let Some(radius) = radius {
                    camera.radius = *radius;
                }
            }
            return;
        }
        Step::PreviewWheel(_) | Step::WorldWheel(_) | Step::WorldLook { .. } => {
            let preview_wheel = matches!(step, Step::PreviewWheel(_));
            if !script.background_owns_input() {
                script.stop(
                    &mut *keys,
                    &mut *mouse,
                    if preview_wheel {
                        "preview wheel requires background input ownership"
                    } else {
                        "world gestures require background input ownership"
                    },
                );
                return;
            }
            let preview_key = preview_wheel
                .then(|| {
                    observed
                        .15
                        .4
                        .as_deref()
                        .and_then(|preview| preview.input_key(&*online))
                })
                .flatten();
            if (preview_wheel && preview_key.is_none())
                || (!preview_wheel
                    && ((online.enabled && scope::current(&*online).is_none())
                        || online.selection.is_some()
                        || online.world().is_dead()
                        || online.world().is_unconscious()))
                || players.single().is_err()
                || cameras.single().is_err()
                || detached_camera.iter().any(|free| free)
            {
                script.stop(
                    &mut *keys,
                    &mut *mouse,
                    if preview_wheel {
                        "preview wheel needs the loaded selected character and attached camera"
                    } else {
                        "world gestures need an admitted player and attached camera"
                    },
                );
                return;
            }
            let Some(at) = aim.world_at() else {
                script.stop(
                    &mut *keys,
                    &mut *mouse,
                    if preview_wheel {
                        "preview wheel needs visible uncovered preview space"
                    } else {
                        "world gesture needs visible uncovered world space"
                    },
                );
                return;
            };
            script.pointed = script.hovering.take().or(script.pointed);
            point(script, None, &mut *commands, &mut *buttons);
            aim.place(&mut *commands, at);
            let (held, scroll) = match &step {
                Step::WorldWheel(lines) => (false, *lines),
                _ => (true, 0.0),
            };
            script.world_gesture = Some(if let Some(listed) = preview_key {
                let Step::PreviewWheel(scroll) = &step else {
                    unreachable!()
                };
                input::world::WorldGesture::for_preview(listed, at, *scroll)
            } else {
                input::world::WorldGesture::new(&*online, held, scroll)
            });
        }
        Step::FaceHeading(heading) => script.facing = Some(*heading),
        Step::Move(command, _) => {
            script.acts = vec![match command {
                MoveCommand::Forward => Act::Forward,
                MoveCommand::Back => Act::Back,
                MoveCommand::CameraForward => Act::CameraForward,
                MoveCommand::CameraBack => Act::CameraBack,
                MoveCommand::StrafeLeft => Act::StrafeLeft,
                MoveCommand::StrafeRight => Act::StrafeRight,
                MoveCommand::TurnLeft => Act::TurnLeft,
                MoveCommand::TurnRight => Act::TurnRight,
            }];
        }
        Step::Click(_) | Step::RightClick(_) | Step::ClickWith { .. } | Step::HoldClick(..) => {
            // The script pointer leaves the control a hover rested on.
            script.pointed = script.hovering.take().or(script.pointed);
            if !script.background_owns_input()
                && window.is_some_and(|window| window.cursor_position().is_some())
            {
                info!("Scripted click waits until the pointer leaves the client window");
            }
        }
        Step::Hover(target) => {
            let Some(entity) = find(*target, &*buttons, layout) else {
                script.stop(&mut *keys, &mut *mouse, "hover target is not visible");
                return;
            };
            if !script.background_owns_input()
                && window.is_some_and(|window| window.cursor_position().is_some())
            {
                // With the real pointer over the window there is no script
                // pointer to glide: the hover rests on the control at once,
                // even one just clicked.
                commands
                    .entity(entity)
                    .remove::<crate::tooltip::ScriptPressed>();
                script.hovering = Some(entity);
                return;
            }
            // The script pointer glides there first, leaving the control
            // the last hover rested on.
            script.pointed = script.hovering.take().or(script.pointed);
        }
        Step::Report(label) => {
            report::state(
                label,
                &*online,
                &*observed,
                &*chat,
                players.single().ok(),
                cameras.single().ok(),
                real.now(),
            );
            report::movement_state(
                label,
                &mut *online,
                client,
                players.single().ok(),
                bodies.single().ok(),
                collision.as_deref().and_then(|world| world.0.as_ref()),
                &*observed,
                detached_camera.single().ok(),
                real.now(),
            );
            report::surroundings(&*online, &*observed, real.now());
            if let Some(windows) = observed.15.3.as_deref() {
                info!(
                    label,
                    report_windows = ?windows.observe(&*shown, online.world()),
                    "Script report windows"
                );
            }
            report::game_messages(&mut script.chat_seen, &*chat);
            report::item_links(label, &*online, &*chat, &*item);
            report::dialogs(label, online.world(), real.now());
            if let Some(flights) = observed.12.as_ref() {
                flights.report(label, online.world().session_id());
            }
            if let Some(socials) = observed.13.as_ref() {
                socials.report(label, real.now());
            }
            return;
        }
        Step::Sound(name) => {
            info!(name, "Script plays a sound");
            sounds.play(name, None);
            return;
        }
        Step::Screenshot(path) => {
            commands
                .spawn(Screenshot::primary_window())
                .observe(screenshot::save(path.clone()));
            return;
        }
        Step::Quit => {
            script.stop(&mut *keys, &mut *mouse, "quit requested");
            script.progress.phase = Phase::Stopped;
            script.retire(&mut *commands);
            exit.write(AppExit::Success);
            return;
        }
        Step::Face => {
            if face(&*online, players, &mut *cameras).is_none() {
                script.stop(&mut *keys, &mut *mouse, "face needs a visible target");
            }
            return;
        }
        Step::Approach(..) => {
            if guide_target(script, &*online, players).is_none() {
                script.stop(&mut *keys, &mut *mouse, "approach needs a visible target");
                return;
            }
            script.acts = vec![Act::Forward];
        }
        Step::KeepAway(..) => {
            if guide_target(script, &*online, players).is_none() {
                script.stop(&mut *keys, &mut *mouse, "keep_away needs a visible target");
                return;
            }
            script.acts = vec![Act::Back];
        }
        Step::Chase(..) => {
            script.chase_needs_route = false;
            script.chase_edges = chase_route::Edges::Grounded;
            script.chase_route_reason = None;
            script.awaited = online.world().target().selected;
            script.chase_actor = script.awaited.and_then(|id| {
                Some((
                    online.world().session_id()?,
                    online.world().spawn(id)?.revision,
                ))
            });
            script.chase_seen = None;
            if guide_target(script, &*online, players).is_none() {
                script.stop(&mut *keys, &mut *mouse, "chase needs a visible target");
                return;
            }
        }
        Step::ApproachObject { kind, .. } => {
            script.approached = nearest_station(&*online, *kind);
            if guide_object(script, &*online, players).is_none() {
                script.stop(
                    &mut *keys,
                    &mut *mouse,
                    "approach object found no container of that kind",
                );
                return;
            }
            script.acts = vec![Act::Forward];
        }
        Step::Walk(range, _) | Step::WalkObject { range, .. } | Step::WalkPlace { range, .. } => {
            if let Step::WalkObject { kind, .. } = &step {
                script.approached = nearest_station(&*online, *kind);
                if script.approached.is_none() {
                    script.stop(
                        &mut *keys,
                        &mut *mouse,
                        "walk object found no container of that kind",
                    );
                    return;
                }
            }
            let scene = match walking::scene_ready(script, &*online) {
                Ok(ready) => ready,
                Err(reason) => {
                    script.stop(&mut *keys, &mut *mouse, &reason);
                    return;
                }
            };
            if scene {
                let body = bodies.single().ok().copied();
                let world = collision
                    .as_ref()
                    .and_then(|collision| collision.0.as_ref());
                let (Some(body), Some(world)) = (body, world) else {
                    script.stop(
                        &mut *keys,
                        &mut *mouse,
                        "walk needs current player geometry and collision",
                    );
                    return;
                };
                if let Err(reason) = walking::prepare(
                    script,
                    &step,
                    &*online,
                    client,
                    body,
                    world,
                    observed.7.as_deref(),
                    observed.4.vertical.airborne.is_some(),
                    *range,
                ) {
                    script.stop(&mut *keys, &mut *mouse, &reason);
                    return;
                }
            }
        }
        Step::WaitDead(_) => script.awaited = online.world().target().selected,
        // Forgets what came before: only a line from now on is news.
        Step::ForgetText => {
            script.text_mark = Some(chat.history.revision());
            return;
        }
        Step::WaitText(..)
        | Step::WaitServers
        | Step::WaitSelect
        | Step::WaitOnline
        | Step::WaitZone(_)
        | Step::WaitRelocation(_)
        | Step::Wait(_)
        | Step::WithDrops(_)
        | Step::Trace(_) => (),
    }
    script.current = Some((step, now));
}
