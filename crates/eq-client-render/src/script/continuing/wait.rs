//! Steps that wait on the world or the clock, and the ones that guide the character without a route.
use crate::script::*;

/// Whether the step is done this frame; false also when it stopped the run.
#[allow(clippy::too_many_lines)]
pub(super) fn carried(frame: Frame<'_, '_, '_>, step: &Step, elapsed: Duration) -> bool {
    let Frame {
        time,
        script,
        keys,
        mouse,
        online,
        chat,
        front,
        observed,
        players,
        bodies,
        collision,
        cameras,
        client,
        now,
        ..
    } = frame;
    match step {
        Step::Wait(duration) => elapsed >= *duration,
        Step::WithDrops(allowed) => {
            script.allow_drops = *allowed;
            true
        }
        Step::WorldLook { delta, duration } => {
            let Some(gesture) = &mut script.world_gesture else {
                script.stop(
                    &mut *keys,
                    &mut *mouse,
                    "world look lost its input ownership",
                );
                return false;
            };
            if let Ok(camera) = cameras.single() {
                debug!(
                    elapsed_ms = elapsed.as_millis(),
                    attached_camera_mode = camera.view_name(),
                    camera_pitch = camera.view_pitch(),
                    camera_yaw = camera.yaw,
                    "Script held world look trace"
                );
            }
            gesture.sample(*delta, *duration, elapsed)
        }
        Step::DeleteCharacter { .. } => {
            let result = script
                .deleting
                .as_ref()
                .ok_or_else(|| "Character deletion lost its request identity".to_owned())
                .and_then(|request| online.deletion.observed(request));
            let result = result.and_then(|done| {
                if !done && elapsed > MAX_ONLINE_WAIT { Err("Character deletion observation timed out; outcome is unconfirmed. Reconnect to inspect the list.".into()) }
                else { Ok(done) }
            });
            match result {
                Ok(false) => false,
                Ok(true) => {
                    info!(character_deletion = %online.deletion.report(), "Character deletion observation");
                    true
                }
                Err(reason) => {
                    info!(character_deletion = %online.deletion.report(), "Character deletion observation");
                    script.stop(&mut *keys, &mut *mouse, &reason);
                    false
                }
            }
        }
        Step::Create(character) | Step::CreateRefused(character) => {
            let refusal_expected = matches!(step, Step::CreateRefused(_));
            match answered(
                online.world(),
                script.created_before,
                &character.name,
                refusal_expected,
            ) {
                Ok(done) => done,
                Err(reason) => {
                    script.stop(&mut *keys, &mut *mouse, &reason);
                    false
                }
            }
        }
        Step::WaitRelocation(limit) => {
            let world = online.world();
            let fresh = world
                .last_same_zone_relocation()
                .filter(|(revision, relocation)| {
                    world.in_world()
                        && Some((relocation.session_id, *revision)) != script.relocation_seen
                });
            if let Some((revision, relocation)) = fresh {
                script.relocation_seen = Some((relocation.session_id, revision));
                info!(revision, position = ?relocation.position, "Script received same-zone relocation");
                true
            } else if elapsed >= *limit {
                script.stop(&mut *keys, &mut *mouse, "No same-zone relocation received");
                false
            } else {
                false
            }
        }
        Step::WaitDead(limit) => match fallen(online.world(), script.awaited, elapsed, *limit) {
            Ok(done) => done,
            Err(reason) => {
                script.stop(&mut *keys, &mut *mouse, reason);
                false
            }
        },
        Step::Approach(range, duration) => {
            let distance = guide_target(script, &*online, players);
            distance.is_none_or(|distance| distance <= *range) || elapsed >= *duration
        }
        // Backs away facing the target until it is the range away; a
        // target gone ends the step as an approach's does.
        Step::KeepAway(range, duration) => {
            let distance = guide_target(script, &*online, players);
            distance.is_none_or(|distance| distance >= *range) || elapsed >= *duration
        }
        // Waits until `seen_text` of it would be true; the mark stays,
        // so the script can ask which ended the wait.
        Step::WaitText(text, limit) => {
            sight::seen_since(&*chat, script.text_mark.unwrap_or_default(), text)
                || elapsed >= *limit
        }
        Step::Chase(range, limit) => match chase(
            online.world(),
            script.awaited,
            &mut script.chase_seen,
            elapsed,
            *limit,
        ) {
            Ok(Chase::Caught) => true,
            Ok(Chase::OutOfTime) => {
                info!("Script chase ended without a kill");
                true
            }
            Ok(Chase::Aim(aim)) => {
                let body = bodies.single().ok().copied();
                let ground = collision
                    .as_ref()
                    .and_then(|collision| collision.0.as_ref());
                let (Some(body), Some(ground)) = (body, ground) else {
                    script.stop(
                        &mut *keys,
                        &mut *mouse,
                        "chase needs current collision and body",
                    );
                    return false;
                };
                let toward = match chase_route::aim(
                    script,
                    &*online,
                    client,
                    body,
                    ground,
                    observed.6.as_deref(),
                    observed.3.vertical.airborne.as_ref(),
                    aim,
                    *range,
                    now,
                ) {
                    Ok(toward) => toward,
                    Err(reason) => {
                        script.stop(&mut *keys, &mut *mouse, &reason);
                        return false;
                    }
                };
                let running =
                    toward.is_some_and(|toward| runs(guide_toward(script, toward, players), 0.0));
                if running && script.acts.is_empty() {
                    script.acts = vec![Act::Forward];
                } else if !running && script.holding() {
                    let guidance = script.guidance;
                    script.release_step(&mut *keys, &mut *mouse);
                    script.guidance = guidance;
                }
                false
            }
            Err(reason) => {
                script.stop(&mut *keys, &mut *mouse, reason);
                false
            }
        },
        Step::ApproachObject {
            range, duration, ..
        } => {
            let Some(distance) = guide_object(script, &*online, players) else {
                script.stop(&mut *keys, &mut *mouse, "approach object lost its object");
                return false;
            };
            if distance > *range && elapsed >= *duration {
                // A later step such as `press f` would act on nothing.
                script.stop(&mut *keys, &mut *mouse, "approach object ran out of time");
                return false;
            }
            distance <= *range
        }
        Step::FaceHeading(heading) => {
            let at = online
                .world()
                .player()
                .map(|player| player.position.heading);
            // The shortest turn between the two, in heading units.
            if at
                .is_some_and(|at| ((at - heading + 256.0).rem_euclid(512.0) - 256.0).abs() <= FACED)
            {
                true
            } else if elapsed >= FACE_LIMIT {
                script.stop(&mut *keys, &mut *mouse, "face did not reach its heading");
                false
            } else {
                false
            }
        }
        // Held movement keys are traced too, to measure motion cadence.
        Step::Hold(_, duration) | Step::Move(_, duration) | Step::Trace(duration) => {
            if let Ok(transform) = players.single() {
                let (x, y, z, heading) = report::placement(transform);
                debug!(
                    dt_ms = time.delta_secs() * 1000.0,
                    x, y, z, heading, "Script trace"
                );
            }
            elapsed >= *duration
        }
        Step::WaitServers | Step::WaitSelect | Step::WaitOnline | Step::WaitZone(_) => {
            if elapsed > MAX_ONLINE_WAIT {
                script.stop(&mut *keys, &mut *mouse, "server state did not arrive");
                return false;
            }
            if matches!(step, Step::WaitServers) {
                front.screen(&*online) == crate::login::Screen::Servers
                    && online
                        .world()
                        .servers()
                        .is_some_and(|list| list.asked.is_none())
            } else {
                let covered = observed.4.as_ref().is_some_and(|loading| loading.covered());
                arrived(step, &*online, covered)
            }
        }
        _ => true,
    }
}
