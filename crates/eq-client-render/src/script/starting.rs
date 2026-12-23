//! Starting the next step: the statement queue, the menu, and each step's first frame.
use super::*;
use journey::Leg;

mod guide;
mod point;
mod press;
mod say;
mod session;

/// Takes the next step off the queue and starts it.
#[allow(clippy::too_many_lines)]
pub(super) fn next(mut frame: Frame<'_, '_, '_>) {
    let (step, single_step) = {
        let Frame {
            commands,
            script,
            keys,
            mouse,
            online,
            chat,
            front,
            menu,
            shown,
            observed,
            buttons,
            real,
            client,
            now,
            native_busy,
            ..
        } = frame.again();
        // A journey is one step, however many zones it crosses.
        if script.journey.is_none() {
            script.progress.complete_step();
        }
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
            motion: Some(&observed.3),
            world: online.world(),
            spells: observed.7.as_deref(),
            clock: client.clock(),
            now: real.now(),
            chat: Some(&*chat),
            text_mark: script.text_mark.unwrap_or_default(),
            filters: observed
                .8
                .as_deref()
                .map(|options| &options.options.chat_filters),
            shown: Some(&*shown),
            pack_lines: crate::options_windows::pack_options::label_text(observed.14.6.iter()),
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
        // A chat line the player has open is theirs too: a key waits until it
        // closes, so a script never adds to the line or sends it.
        let players_line = observed
            .14
            .2
            .as_ref()
            .is_some_and(|typing| typing.player_composes());
        if native_busy && !walking::is_step(&step) && !input::independent(&step)
            || players_line && input::writes_in_chat(&step)
        {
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
        let journeys = matches!(step, Step::Travel { .. });
        let step = if journeys {
            let under_way = script.journey.is_some();
            let ways = observed.14.8.as_deref_mut();
            match script.travel(&step, &*online, ways, now) {
                Ok(leg) => {
                    if !under_way {
                        script.progress.begin(line);
                    }
                    match leg {
                        Leg::Wait => {
                            script.steps.push_front(QueuedStep { step, line });
                            return;
                        }
                        Leg::Cross(crossing) => {
                            script.steps.push_front(QueuedStep { step, line });
                            crossing
                        }
                        Leg::Last(Some(walk)) => walk,
                        Leg::Last(None) => return,
                    }
                }
                Err(reason) => {
                    script.stop(&mut *keys, &mut *mouse, &reason);
                    return;
                }
            }
        } else {
            step
        };
        // A window the EQ menu doesn't list ends the script before the menu is
        // opened, so a failed entry never leaves the menu open behind it.
        if !menu.open
            && let Some((ClickTarget::Toggle(key), id)) = entry_target(&step)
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
        // An entry of the EQ menu that does not show: the script opens the menu
        // with its own button first, and then the entry's submenu, as a player
        // would, and comes back to the entry.
        let opener = entry_target(&step).and_then(|(_, window)| menu.opener(window));
        let (step, authored) = match opens_menu_first(&step, opener, script.menu_opening, now) {
            Ok(MenuWait::OpenFirst(opener)) => {
                script.menu_opening =
                    entry_target(&step).map(|(target, _)| MenuOpening::Clicking { target, opener });
                script.steps.push_front(QueuedStep { step, line });
                (Step::Click(ClickTarget::Button("selector", opener)), false)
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
        if journeys {
            script.progress.line = line;
        } else if authored || script.progress.flow.is_none() {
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
            match safeguards::Crossing::start(
                &*online,
                // A journey goes on from whatever zone takes the player in.
                script.journey.is_none().then_some(zone),
                now + *timeout,
                exit.is_none(),
            ) {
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
                    let Some((destination, range)) = exit else {
                        return;
                    };
                    Step::WalkPlace {
                        destination: *destination,
                        range: *range,
                        duration: *timeout,
                    }
                }
            }
        } else {
            step
        };
        (step, single_step)
    };
    let Frame {
        commands,
        script,
        keys,
        mouse,
        online,
        chat,
        sounds,
        shown,
        item,
        observed,
        players,
        bodies,
        collision,
        cameras,
        detached_camera,
        real,
        bridge,
        client,
        ..
    } = frame.again();
    match &step {
        Step::DeleteCharacter { .. }
        | Step::Create(..)
        | Step::CreateRefused(..)
        | Step::Login
        | Step::Server(..)
        | Step::Select(..)
        | Step::Quit => {
            if !session::started(frame.again(), &step) {
                return;
            }
        }
        Step::Slash(..)
        | Step::Gm(..)
        | Step::Chat(..)
        | Step::AlternateAdvancement(..)
        | Step::Task(..)
        | Step::Social(..)
        | Step::Give
        | Step::Interact { .. }
        | Step::InspectPlayer { .. }
        | Step::RaidText { .. }
        | Step::InspectNote { .. }
        | Step::InspectLink { .. }
        | Step::ComposeLink { .. }
        | Step::ComposeOwnedLink { .. } => {
            say::said(frame.again(), &step, single_step);
            return;
        }
        Step::PressWindow(..)
        | Step::Press(..)
        | Step::Hold(..)
        | Step::KeyDown(..)
        | Step::KeyUp(..)
        | Step::Camera { .. }
        | Step::PreviewWheel(..)
        | Step::WorldWheel(..)
        | Step::WorldLook { .. }
        | Step::FaceHeading(..)
        | Step::Move(..) => {
            if !press::started(frame.again(), &step) {
                return;
            }
        }
        Step::Drag(..)
        | Step::Resize(..)
        | Step::Click(..)
        | Step::RightClick(..)
        | Step::ClickWith { .. }
        | Step::HoldClick(..)
        | Step::Hover(..) => {
            if !point::started(frame.again(), &step) {
                return;
            }
        }
        Step::Face
        | Step::Approach(..)
        | Step::KeepAway(..)
        | Step::Chase(..)
        | Step::ApproachObject { .. }
        | Step::Walk(..)
        | Step::WalkObject { .. }
        | Step::WalkPlace { .. } => {
            if !guide::started(frame.again(), &step) {
                return;
            }
        }
        Step::CrossZone { .. } | Step::Travel { .. } => {
            unreachable!("crossings and journeys were expanded above")
        }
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
            report::surroundings(online, real.now());
            if let Some(windows) = observed.14.3.as_deref() {
                info!(
                    label,
                    report_windows = ?windows.observe(&*shown, online.world()),
                    "Script report windows"
                );
            }
            report::game_messages(&mut script.chat_seen, &*chat);
            report::item_links(label, &*online, &*chat, &*item);
            report::dialogs(label, online.world(), real.now());
            if let Some(flights) = observed.11.as_ref() {
                flights.report(label, online.world().session_id());
            }
            if let Some(socials) = observed.12.as_ref() {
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
    frame.script.current = Some((step, frame.now));
    frame.script.walked_out = false;
}
