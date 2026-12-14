//! Carrying on the step in progress: whether it is done this frame.
use super::*;

/// Carries the current step on; whether it finished, so the next may start.
/// False also when the step stopped the run or must wait.
#[allow(clippy::too_many_lines)]
pub(super) fn finished(frame: Frame<'_, '_, '_>, step: &Step, since: Duration) -> bool {
    let Frame {
        commands,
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
        bare_terrain,
        cameras,
        buttons,
        layout,
        pointers,
        needs,
        aim,
        scene,
        detached_camera,
        real,
        client,
        now,
        window,
        native_busy,
        ..
    } = frame;
    let elapsed = now.saturating_sub(since);
    // Scribing and combining start server operations that may consume items.
    // The worker's preceding local moves must be submitted first;
    // successive slot/store/split clicks use the world's local projection.
    if matches!(
        step,
        Step::Click(ClickTarget::Scribe | ClickTarget::Combine(_))
    ) && online.world().inventory_moves_pending()
        && script.clicked.is_none()
    {
        if elapsed > MAX_WAIT {
            script.stop(&mut *keys, &mut *mouse, "queued item move did not finish");
        }
        return false;
    }
    let done = match step {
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
                    return false;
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
                    return false;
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
                return false;
            } else {
                false
            }
        }
        Step::WaitDead(limit) => match fallen(online.world(), script.awaited, elapsed, *limit) {
            Ok(done) => done,
            Err(reason) => {
                script.stop(&mut *keys, &mut *mouse, reason);
                return false;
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
                    observed.7.as_deref(),
                    observed.4.vertical.airborne.as_ref(),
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
                return false;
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
        Step::Walk(_, duration)
        | Step::WalkObject { duration, .. }
        | Step::WalkPlace { duration, .. } => {
            use eq_client_core::movement::RouteStep;
            // An object walk ends only within its range; a plain walk also
            // ends at the end of a partial route or out of time.
            let object_range = match step {
                Step::WalkObject { range, .. } => Some(*range),
                _ => None,
            };
            let place_range = match step {
                Step::WalkPlace { range, .. } => Some(*range),
                _ => None,
            };
            // Validate admission even while detached. Geometry may wait,
            // but the detached interval is not route steering time.
            let ready = match walking::scene_ready(script, &*online) {
                Ok(ready) => ready,
                Err(reason) => {
                    script.stop(&mut *keys, &mut *mouse, &reason);
                    return false;
                }
            };
            if detached_camera.iter().any(|free| free) {
                script.walk_camera_pause.get_or_insert(now);
                script.release_step(&mut *keys, &mut *mouse);
                if let Some(route) = &mut script.route {
                    route.pause_steering(now);
                }
                return false;
            }
            let paused = script
                .walk_camera_pause
                .take()
                .map(|since| now.saturating_sub(since));
            if let Some(paused) = paused {
                if let Some((_, since)) = &mut script.current {
                    *since += paused;
                }
                // Rebuild even when the render clock did not advance: the
                // server may have moved the player during the detachment.
                script.route = None;
                script.following = None;
                script.search_frames = None;
                script.door_wait = None;
            }
            let elapsed = elapsed.saturating_sub(paused.unwrap_or(Duration::ZERO));
            if !ready {
                script.release_step(&mut *keys, &mut *mouse);
                if elapsed >= *duration {
                    script.stop(
                        &mut *keys,
                        &mut *mouse,
                        "walk ran out of time waiting for current-zone geometry",
                    );
                }
                return false;
            }
            let body = bodies.single().ok().copied();
            let world = collision
                .as_ref()
                .and_then(|collision| collision.0.as_ref());
            let (Some(world), Some(body)) = (world, body) else {
                script.stop(&mut *keys, &mut *mouse, "walk lost its goal or collision");
                return false;
            };
            let range = match step {
                Step::Walk(range, _)
                | Step::WalkObject { range, .. }
                | Step::WalkPlace { range, .. } => *range,
                _ => unreachable!(),
            };
            match walking::prepare(
                script,
                step,
                &*online,
                client,
                body,
                world,
                observed.7.as_deref(),
                observed.4.vertical.airborne.is_some(),
                range,
            ) {
                Ok(true) => (),
                Ok(false) => {
                    script.release_step(&mut *keys, &mut *mouse);
                    if elapsed >= *duration {
                        script.stop(
                            &mut *keys,
                            &mut *mouse,
                            "walk ran out of time waiting for its destination or current-zone mesh",
                        );
                    }
                    return false;
                }
                Err(reason) => {
                    script.stop(&mut *keys, &mut *mouse, &reason);
                    return false;
                }
            }
            let Some((feet, goal)) = walk_ends(
                &*online,
                client,
                body,
                script.approached,
                script.place.as_ref(),
                Some(world),
                None,
            ) else {
                script.stop(
                    &mut *keys,
                    &mut *mouse,
                    "walk lost its current-zone destination",
                );
                return false;
            };
            let posture = online
                .world()
                .player()
                .and_then(|player| online.world().posture(player.spawn_id));
            let height = crate::posture::movement_height(client, online.world(), &body, posture);
            let headroom_refused = observed.4.vertical.headroom_refused
                && observed
                    .4
                    .sample
                    .last_sent
                    .is_some_and(|sent| real.now().saturating_duration_since(sent) <= elapsed);
            if headroom_refused && !observed.4.vertical.headroom_retry {
                script.stop(&mut *keys, &mut *mouse, HEADROOM_REFUSED);
                return false;
            }
            if headroom_refused && posture != Some(eq_client_core::PostureState::Ducking) {
                if let Some(route) = script.route.as_mut() {
                    route.pause_steering(now);
                }
                // Keep the ordinary timeout while waiting for the same
                // admission's automatic Duck. Input owns that request.
                if elapsed >= *duration {
                    script.stop(
                        &mut *keys,
                        &mut *mouse,
                        "walk ran out of time waiting for automatic duck",
                    );
                }
                return false;
            }
            let (waited, slowest_frame) = if script
                .route
                .as_ref()
                .is_some_and(eq_client_core::movement::Route::is_searching)
            {
                let frames = script.search_frames.get_or_insert(SearchFrames {
                    began: now,
                    last: now,
                    slowest: Duration::ZERO,
                    count: 0,
                });
                frames.slowest = frames.slowest.max(now.saturating_sub(frames.last));
                frames.last = now;
                frames.count += 1;
                (
                    now.saturating_sub(frames.began).as_secs_f32(),
                    frames.slowest.as_secs_f32() * 1000.0,
                )
            } else {
                script.search_frames = None;
                (0.0, 0.0)
            };
            let Some(route) = script.route.as_mut() else {
                script.stop(&mut *keys, &mut *mouse, "walk lost its route");
                return false;
            };
            if script.door_wait.is_none() {
                route.refresh_passages(world, feet, goal, |id| route_door(&*online, id));
            }
            let searching = route.is_searching();
            route.movement_height(height, feet, goal);
            let call = std::time::Instant::now();
            // Off the ground, the fall brings the walker to its waypoint.
            let falling = observed
                .4
                .vertical
                .airborne
                .as_ref()
                .is_some_and(|airborne| airborne.peak().is_some());
            // A fresh player position can reach the destination while an older path is still in flight.
            let step = if !falling
                && place_range
                    .is_some_and(|range| walking::end(feet, goal, range, false, false) == Ok(true))
            {
                RouteStep::Arrived
            } else {
                route.next_with(world, (feet, falling), goal, SEARCH_BUDGET, now)
            };
            let call = call.elapsed();
            if let RouteStep::Toward(toward) = step {
                if !falling
                    && script.following.is_none_or(|last| last.toward != toward)
                    && let Err(reason) = drops::leg(
                        &world.clone().with_collision_height(height),
                        online.world(),
                        client,
                        body,
                        feet,
                        toward,
                        script.allow_drops,
                    )
                {
                    script.stop(&mut *keys, &mut *mouse, reason);
                    return false;
                }
                let traced = script.following.and_then(|following| following.traced);
                let mut following = Following {
                    toward,
                    index: route.waypoints_reached(),
                    ahead: route.remaining(),
                    left: route.distance_left(feet, goal),
                    traced,
                };
                if traced.is_none_or(|traced| now.saturating_sub(traced) >= TRACE_EVERY) {
                    following.traced = Some(now);
                    debug!(
                        feet = ?eq_point(feet),
                        toward = ?eq_point(toward),
                        goal = ?eq_point(goal),
                        mesh_generation = ?observed.7.as_deref().map(crate::zone_navmesh::ZoneNavMesh::generation),
                        profile = ?observed.7.as_deref().map(|meshes| meshes.walker_size(body, client)),
                        polygons = ?observed.7.as_deref().and_then(|meshes| {
                            meshes.for_zone_walker(online.world().zone(), meshes.walker_size(body, client)).ok()
                        }).map(|mesh| (mesh.locate(feet), mesh.locate(toward), mesh.locate(goal))),
                        index = following.index,
                        ahead = following.ahead,
                        left = following.left,
                        "Script walk following"
                    );
                }
                script.following = Some(following);
                log_quiet(&mut script.quiet, &observed.4, real.now());
            } else {
                script.quiet = None;
            }
            if call >= SLOW_ROUTE_CALL {
                let phase = match (searching, route.is_searching()) {
                    (true, false) => "result",
                    (true, true) => "searching",
                    (false, true) => "search again",
                    (false, false) => "following",
                };
                let ms = call.as_secs_f32() * 1000.0;
                info!(ms, phase, "Script route call slow");
            }
            if searching
                && !route.is_searching()
                && let Some(found) = route.detoured()
            {
                let (expanded, _) = route.searched().unwrap_or_default();
                let waypoints = route.remaining();
                let timing = route.search_timing().unwrap_or_default();
                info!(
                    queued = timing.queued.as_secs_f32(),
                    ran = timing.ran.as_secs_f32(),
                    found,
                    expanded,
                    waypoints,
                    waited,
                    slowest_frame,
                    "Script walk detour ready"
                );
            } else if searching && !route.is_searching() {
                let (waypoints, partial) = (route.remaining(), route.partial());
                let (expanded, open) = route.searched().unwrap_or_default();
                let (height, drops) = (route.height(), observed.4.vertical.airborne.is_some());
                let reach = route.reach();
                let timing = route.search_timing().unwrap_or_default();
                let planned = Planned::of(route.planned());
                info!(
                    allow_damaging_drops = script.allow_drops,
                    waypoints,
                    waited,
                    queued = timing.queued.as_secs_f32(),
                    ran = timing.ran.as_secs_f32(),
                    obstacles = timing.obstacles,
                    snapshot_ms = timing.snapshot.as_secs_f32() * 1000.0,
                    handoff_ms = timing.handoff.as_secs_f32() * 1000.0,
                    slowest_frame,
                    partial,
                    reach,
                    expanded,
                    open,
                    ?feet,
                    ?goal,
                    height,
                    drops,
                    planner = planned.planner,
                    legs = planned.legs,
                    clear = planned.clear,
                    drops = planned.drops,
                    repaired = planned.repaired,
                    fallback = planned.fallback,
                    "Script route ready"
                );
                if let Some(eq_client_core::movement::Planned::Mesh {
                    fallback: Some(why),
                    ..
                }) = route.planned()
                {
                    warn!(?why, ?feet, ?goal, "Script route fell back to the grid");
                    script
                        .progress
                        .event(format!("Walk fell back to grid search: {why:?}"));
                }
                if partial && let Some(end) = route.end() {
                    log_partial_route(&*online, end);
                }
            } else if !searching && route.is_searching() {
                log_stall(
                    true,
                    (feet, height),
                    script.following,
                    &observed.4,
                    world,
                    real.now(),
                );
            }
            let distance = Vec2::new(goal.x - feet.x, goal.z - feet.z).length();
            // Where an object walk ends, so a partial route shows in the log.
            let log_end = |online: &crate::online::OnlineState| {
                if object_range.is_some()
                    && let Some(player) = online.world().player()
                {
                    let at = player.position;
                    info!(
                        x = at.x,
                        y = at.y,
                        z = at.z,
                        distance,
                        "Script walk object ended"
                    );
                }
            };
            let (arrived, out_of_time) = match step {
                RouteStep::Unreachable => {
                    log_end(&*online);
                    script.stop(&mut *keys, &mut *mouse, "no walkable path from here");
                    return false;
                }
                RouteStep::Stalled => {
                    let refused = observed.4.sample.refused.as_deref();
                    log_stall(
                        false,
                        (feet, height),
                        script.following,
                        &observed.4,
                        world,
                        real.now(),
                    );
                    let reason = refused.map_or_else(
                        || "walk made no progress, even after searching again".to_owned(),
                        |refused| format!("walk made no progress; last step refused: {refused}"),
                    );
                    log_end(&*online);
                    script.stop(&mut *keys, &mut *mouse, &reason);
                    return false;
                }
                RouteStep::Arrived => (true, false),
                RouteStep::OpenDoor(id) => {
                    // Stand at the door: click it as the use key would, then wait.
                    script.release_step(&mut *keys, &mut *mouse);
                    let door = online.world().doors().entries().get(&id);
                    let within_use =
                        door.zip(online.world().player())
                            .is_some_and(|(door, player)| {
                                let at = |p| Vec3::from_array(eq_client_core::render_position(p));
                                at(door.position).distance(at(player.position))
                                    <= eq_client_core::doors::Doors::USE_DISTANCE
                            });
                    let mut wait = script
                        .door_wait
                        .filter(|wait| wait.id == id)
                        .unwrap_or(DoorWait::new(id));
                    let open = door.and_then(eq_client_core::doors::Door::active_endpoint);
                    let hinge = observed
                        .6
                        .as_ref()
                        .and_then(|hinges| hinges.0.get(&id).copied());
                    match wait.act(open, hinge, within_use, now) {
                        DoorAction::Click => {
                            if let Some(door) = door {
                                info!(
                                    id,
                                    model = %door.model,
                                    open_type = door.open_type,
                                    x = door.position.x,
                                    y = door.position.y,
                                    z = door.position.z,
                                    "Script walk opening door"
                                );
                            }
                            crate::doors::open(id, &*online, &observed.1);
                            script.door_wait = Some(wait);
                        }
                        DoorAction::Wait => script.door_wait = Some(wait),
                        DoorAction::Reroute => {
                            info!(id, ?hinge, "Script walk door open; searching around it");
                            script.door_wait = Some(wait);
                            if let Some(route) = script.route.as_mut() {
                                route.reroute(world, feet, goal, id);
                            }
                        }
                        DoorAction::Refuse(reason) => {
                            info!(id, reason, "Script walk door did not open");
                            script.door_wait = None;
                            if let Some(route) = script.route.as_mut() {
                                route.refused(id, feet, goal);
                            }
                        }
                    }
                    (false, elapsed >= *duration)
                }
                RouteStep::Searching => {
                    // Stand still while a stalled route searches again.
                    script.release_step(&mut *keys, &mut *mouse);
                    (false, elapsed >= *duration)
                }
                RouteStep::Toward(next) => {
                    if let Some(DoorWait {
                        id,
                        asked: Some(asked),
                        ..
                    }) = script.door_wait.take()
                    {
                        let waited = now.saturating_sub(asked).as_secs_f32();
                        info!(id, waited, "Script walk door opened");
                    }
                    let to = next - feet;
                    script.guidance = Some(eq_client_core::world_heading(to.x.atan2(to.z)));
                    let advance = falling
                        || online.world().player().is_some_and(|player| {
                            route.can_advance_facing(
                                &crate::scene_collision::player_view(
                                    world,
                                    bare_terrain.as_deref(),
                                    observed.9.as_deref(),
                                    &*online,
                                ),
                                feet,
                                next,
                                eq_client_core::render_heading(player.position.heading),
                            )
                        });
                    if advance && script.acts.is_empty() {
                        script.acts.push(Act::Forward);
                    } else if !advance {
                        script.acts.retain(|act| *act != Act::Forward);
                    }
                    (false, elapsed >= *duration)
                }
            };
            let ended = if let Some(range) = place_range {
                Some(walking::end(feet, goal, range, arrived, out_of_time))
            } else {
                object_range.map(|range| object_walk_end(distance, range, arrived, out_of_time))
            };
            match ended {
                None => arrived || out_of_time,
                Some(Ok(done)) => {
                    if done {
                        log_end(&*online);
                    }
                    done
                }
                Some(Err(reason)) => {
                    log_end(&*online);
                    script.stop(&mut *keys, &mut *mouse, &reason);
                    return false;
                }
            }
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
                return false;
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
                let covered = observed.5.as_ref().is_some_and(|loading| loading.covered());
                arrived(step, &*online, covered)
            }
        }
        Step::Click(target) | Step::RightClick(target) | Step::ClickWith { target, .. } => {
            if elapsed > MAX_WAIT {
                script.stop(
                    &mut *keys,
                    &mut *mouse,
                    "the pointer stayed over the window",
                );
                return false;
            }
            if !script.background_owns_input()
                && window.is_some_and(|window| window.cursor_position().is_some())
            {
                script.progress.phase = Phase::WaitingForPointer;
                return false;
            }
            if let Some(thing) = scene_thing(*target, online.world()) {
                // A thing in the scene, clicked where it shows
                // (checklist 6.587); the next frames go through
                // `scene_frame`.
                match thing {
                    Ok(thing) => {
                        if let Some(scene) = scene.as_deref_mut() {
                            *scene = crate::target::ScenePointer::default();
                        }
                        script.scene = Some(SceneClick::new(thing));
                        script.current = Some((step.clone(), now));
                    }
                    Err(reason) => script.stop(&mut *keys, &mut *mouse, reason),
                }
                return false;
            }
            let entity = match aim_click(
                script,
                (*target, now),
                (&mut *aim, &mut *commands),
                (&mut *buttons, layout, needs),
                online.world(),
            ) {
                Ok(Some(entity)) => entity,
                Ok(None) => return false,
                Err(reason) => {
                    script.stop(&mut *keys, &mut *mouse, &reason);
                    return false;
                }
            };
            press(
                &mut *commands,
                entity,
                *target,
                &mut *buttons,
                &mut *pointers,
            );
            let button = if matches!(
                step,
                Step::RightClick(_) | Step::ClickWith { right: true, .. }
            ) {
                MouseButton::Right
            } else {
                MouseButton::Left
            };
            if let Step::ClickWith {
                keys: modifiers, ..
            } = step
            {
                // Down with the button, so the press reads them.
                for key in modifiers {
                    keys.press(*key);
                }
                script.held.clone_from(modifiers);
            }
            keys.mark_pointer(button, Some(entity), true);
            mouse.press(button);
            script.clicked = Some(button);
            script.pressed = Some(entity);
            return false;
        }
        Step::HoldClick(target, duration) => {
            if script.clicked.is_none() {
                // Pressed as a click presses, the hold is timed from the
                // press.
                if elapsed > MAX_WAIT {
                    script.stop(
                        &mut *keys,
                        &mut *mouse,
                        "the pointer stayed over the window",
                    );
                    return false;
                }
                if !script.background_owns_input()
                    && window.is_some_and(|window| window.cursor_position().is_some())
                {
                    script.progress.phase = Phase::WaitingForPointer;
                    return false;
                }
                let entity = match aim_click(
                    script,
                    (*target, now),
                    (&mut *aim, &mut *commands),
                    (&mut *buttons, layout, needs),
                    online.world(),
                ) {
                    Ok(Some(entity)) => entity,
                    Ok(None) => return false,
                    Err(reason) => {
                        script.stop(&mut *keys, &mut *mouse, &reason);
                        return false;
                    }
                };
                press(
                    &mut *commands,
                    entity,
                    *target,
                    &mut *buttons,
                    &mut *pointers,
                );
                keys.mark_pointer(MouseButton::Left, Some(entity), true);
                mouse.press(MouseButton::Left);
                script.clicked = Some(MouseButton::Left);
                script.pressed = Some(entity);
                script.current = Some((step.clone(), now));
                return false;
            }
            if elapsed < *duration {
                return false;
            }
            // Let go over the control it pressed, as a click lets go.
            if let Some(entity) = script.pressed
                && let Ok((_, mut interaction, ..)) = buttons.get_mut(entity)
            {
                interaction.set_if_neq(Interaction::Hovered);
            }
            true
        }
        Step::Hover(target) => {
            // The real pointer coming back over the window ends the glide
            // where it is, and the hover rests on the control as it would
            // without one; a glide that ends over another control stops
            // the script, as a click's does.
            let target_entity = script
                .glide
                .filter(|_| script.scrolling.is_none())
                .map(|glide| glide.target)
                .or_else(|| find(*target, &*buttons, layout));
            let inside = !script.background_owns_input()
                && window.is_some_and(|window| window.cursor_position().is_some());
            if let Some(entity) = target_entity.filter(|_| !inside) {
                match scroll_to(
                    script,
                    (entity, now),
                    (&mut *aim, &mut *commands),
                    &mut *buttons,
                ) {
                    Ok(true) => (),
                    Ok(false) => return false,
                    Err(reason) => {
                        script.stop(&mut *keys, &mut *mouse, &reason);
                        return false;
                    }
                }
            }
            let ended_over = match target_entity {
                Some(entity) if !inside => match glide(
                    script,
                    (entity, now),
                    (&mut *aim, &mut *commands),
                    &mut *buttons,
                ) {
                    Glided::Moving => return false,
                    Glided::Over(over) => Some(over),
                },
                _ => None,
            };
            script.glide = None;
            script.scrolling = None;
            let Some(entity) = find(*target, &*buttons, layout) else {
                script.stop(&mut *keys, &mut *mouse, "hover target is not visible");
                return false;
            };
            if ended_over.is_some_and(|over| over != Some(entity)) {
                script.stop(&mut *keys, &mut *mouse, "the hover target is covered");
                return false;
            }
            point(script, Some(entity), &mut *commands, &mut *buttons);
            script.hovering = Some(entity);
            true
        }
        _ => true,
    };
    if !done {
        return false;
    }
    script.release_step(&mut *keys, &mut *mouse);
    script.current = None;
    if native_busy {
        script.owns_input = false;
    }
    script.route = None;
    script.walk_scope = None;
    script.walk_generation = None;
    script.walk_waiting = None;
    script.walk_camera_pause = None;
    script.place = None;
    script.place_lookup = None;
    script.glide = None;
    script.scrolling = None;
    script.following = None;
    script.quiet = None;
    script.awaited = None;
    script.approached = None;
    script.deleting = None;
    if let Some(crossing) = &mut script.crossing {
        crossing.waiting = true;
        return false;
    }
    if entry_target(step).is_some() {
        // A held menu entry also closes the menu after this release.
        return false;
    }
    true
}
