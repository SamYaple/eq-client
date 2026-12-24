//! A walk in progress: its route, doors, stalls and arrival.
use crate::script::*;

/// How long a walk may wait for the zone's floors and mesh, on top of its own
/// time.
const HOLD: Duration = Duration::from_mins(5);

/// Notes that the walk waits for what it is planned on, and whether it has for
/// too long.
fn held(script: &mut Script, now: Duration) -> bool {
    now.saturating_sub(*script.walk_held.get_or_insert(now)) >= HOLD
}

/// Whether the step is done this frame; false also when it stopped the run.
#[allow(clippy::too_many_lines)]
pub(super) fn carried(frame: Frame<'_, '_, '_>, step: &Step, elapsed: Duration) -> bool {
    let Frame {
        script,
        keys,
        mouse,
        online,
        observed,
        bodies,
        collision,
        bare_terrain,
        detached_camera,
        real,
        client,
        now,
        ..
    } = frame;
    match step {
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
            // A walk to a zone line is done once that takes the player on.
            let exit = walking::exit_of(step);
            match exit.map(|exit| walking::taken(script, &*online, exit)) {
                Some(walking::Taken::On) => {
                    script.walked_out = true;
                    return true;
                }
                Some(walking::Taken::Leaving) => {
                    script.release_step(&mut *keys, &mut *mouse);
                    if elapsed >= *duration {
                        script.walk_failed(
                            &mut *keys,
                            &mut *mouse,
                            "walk ran out of time between zones",
                        );
                    }
                    return false;
                }
                Some(walking::Taken::No) | None => (),
            }
            // Validate admission even while detached. Geometry may wait,
            // but the detached interval is not route steering time.
            let ready = match walking::scene_ready(script, &*online) {
                Ok(ready) => ready,
                Err(reason) => {
                    script.walk_failed(&mut *keys, &mut *mouse, &reason);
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
                script.lift_wait = None;
            }
            let elapsed = elapsed.saturating_sub(paused.unwrap_or(Duration::ZERO));
            if !ready {
                script.release_step(&mut *keys, &mut *mouse);
                if held(script, now) {
                    script.walk_failed(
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
                script.walk_failed(&mut *keys, &mut *mouse, "walk lost its goal or collision");
                return false;
            };
            // The route is planned and followed in its own view. Its drops hurt
            // nobody, and every step the body takes is checked as it is taken.
            let world = &eq_client_movement::body_model::route_world(client, world);
            let range = match step {
                Step::Walk(range, _)
                | Step::WalkObject { range, .. }
                | Step::WalkPlace { range, .. } => *range,
                _ => unreachable!(),
            };
            let shape = observed.14.9.single().ok();
            let shape = shape.and_then(|shape| body_sphere(*shape, client, &*online));
            let was_finding = script.place_lookup.is_some();
            let prepared = walking::prepare(
                script,
                step,
                &*online,
                client,
                body,
                world,
                observed.6.as_deref(),
                observed.14.7.as_deref(),
                observed.3.vertical.airborne.is_some(),
                observed.3.leap(client, online.world(), &body, shape),
                walking::swims(&*online, &observed.3, observed.7.as_deref()),
                range,
            );
            // The zone's geometry, mesh, pads and lifts can be built before
            // the walk starts. Searching that map for an exit spends walk time.
            let finding = script.place_lookup.is_some();
            if matches!(prepared, Ok(false)) && !finding {
                script.release_step(&mut *keys, &mut *mouse);
                if held(script, now) {
                    script.walk_failed(
                        &mut *keys,
                        &mut *mouse,
                        "walk ran out of time waiting for its destination or current-zone mesh",
                    );
                }
                return false;
            }
            let elapsed = if let Some(since) = script.walk_held.take()
                && let Some((_, began)) = &mut script.current
            {
                let waited = now.saturating_sub(since);
                *began += waited;
                elapsed.saturating_sub(waited)
            } else {
                elapsed
            };
            if (was_finding || finding) && elapsed >= *duration {
                script.walk_failed(
                    &mut *keys,
                    &mut *mouse,
                    "walk ran out of time finding a reachable zone line",
                );
                return false;
            }
            if let Err(reason) = prepared {
                script.walk_failed(&mut *keys, &mut *mouse, &reason);
                return false;
            }
            if finding {
                script.release_step(&mut *keys, &mut *mouse);
                return false;
            }
            let place_range = place_range.map(|range| {
                let place = script.place.as_ref();
                place.map_or(range, |place| place.within(range))
            });
            let Some((feet, goal)) = walk_ends(
                &*online,
                client,
                body,
                script.approached,
                script.place.as_ref(),
                Some(world),
                None,
            ) else {
                script.walk_failed(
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
            let headroom_refused = observed.3.vertical.headroom_refused
                && observed
                    .3
                    .sample
                    .last_sent
                    .is_some_and(|sent| real.now().saturating_duration_since(sent) <= elapsed);
            if headroom_refused && !observed.3.vertical.headroom_retry {
                script.walk_failed(&mut *keys, &mut *mouse, HEADROOM_REFUSED);
                return false;
            }
            if headroom_refused && posture != Some(eq_client_core::PostureState::Ducking) {
                if let Some(route) = script.route.as_mut() {
                    route.pause_steering(now);
                }
                // Keep the ordinary timeout while waiting for the same
                // admission's automatic Duck. Input owns that request.
                if elapsed >= *duration {
                    script.walk_failed(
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
            let in_exit = exit.is_some_and(|exit| walking::watch_exit(script, &*online, exit, now));
            let Some(route) = script.route.as_mut() else {
                script.walk_failed(&mut *keys, &mut *mouse, "walk lost its route");
                return false;
            };
            if script.door_wait.is_none_or(|wait| wait.left) {
                route.refresh_passages(world, feet, goal, |id| route_door(&*online, id));
            }
            route.lifts_leaving(leaving_lifts(&*online));
            let shape = observed.14.9.single().ok();
            let shape = shape.and_then(|shape| body_sphere(*shape, client, &*online));
            route.walks_as(shape, shut_doors(&*online));
            let speed = observed.3.speeds().units_per_second;
            route.bridges_rising(rising_bridges(world, &*online, speed, real.now()));
            let searching = route.is_searching();
            route.movement_height(height, feet, goal);
            let call = std::time::Instant::now();
            // Off the ground, the fall brings the walker to its waypoint.
            let falling = observed
                .3
                .vertical
                .airborne
                .as_ref()
                .is_some_and(|airborne| airborne.peak().is_some());
            // A fresh player position can reach the destination while an older path is still in flight.
            let step = if in_exit
                || !falling
                    && exit.is_none()
                    && place_range.is_some_and(|range| {
                        walking::end(feet, goal, range, false, false) == Ok(true)
                    }) {
                RouteStep::Arrived
            } else {
                route.next_with(world, (feet, falling), goal, SEARCH_BUDGET, now)
            };
            let call = call.elapsed();
            let stroke = route.stroke(world, feet, goal);
            if let RouteStep::Toward(toward) = step {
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
                        mesh_generation = ?observed.6.as_deref().map(crate::zone_navmesh::ZoneNavMesh::generation),
                        profile = ?observed.6.as_deref().map(|meshes| meshes.walker_size(body, client)),
                        polygons = ?observed.6.as_deref().and_then(|meshes| {
                            meshes.for_zone_walker(online.world().zone(), meshes.walker_size(body, client)).ok()
                        }).map(|mesh| (mesh.locate(feet), mesh.locate(toward), mesh.locate(goal))),
                        index = following.index,
                        ahead = following.ahead,
                        left = following.left,
                        "Script walk following"
                    );
                }
                script.following = Some(following);
                log_quiet(&mut script.quiet, &observed.3, real.now());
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
                let (height, drops) = (route.height(), observed.3.vertical.airborne.is_some());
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
                    climbs = planned.climbs,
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
                    &observed.3,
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
                    script.walk_failed(&mut *keys, &mut *mouse, "no walkable path from here");
                    return false;
                }
                RouteStep::Stalled => {
                    let refused = observed.3.sample.refused.as_deref();
                    log_stall(
                        false,
                        (feet, height),
                        script.following,
                        &observed.3,
                        world,
                        real.now(),
                    );
                    let reason = refused.map_or_else(
                        || "walk made no progress, even after searching again".to_owned(),
                        |refused| format!("walk made no progress; last step refused: {refused}"),
                    );
                    log_end(&*online);
                    script.walk_failed(&mut *keys, &mut *mouse, &reason);
                    return false;
                }
                RouteStep::Arrived if in_exit => {
                    script.release_step(&mut *keys, &mut *mouse);
                    if script
                        .exit_since
                        .is_some_and(|since| now.saturating_sub(since) >= walking::EXIT_WAIT)
                    {
                        script.walk_failed(
                            &mut *keys,
                            &mut *mouse,
                            "the walk stands in the zone line, but the server did not take the player on",
                        );
                    }
                    return false;
                }
                RouteStep::Arrived if exit.is_some() => {
                    script.walk_failed(
                        &mut *keys,
                        &mut *mouse,
                        "the way ends beside the zone line, not in it",
                    );
                    return false;
                }
                RouteStep::Arrived => (true, false),
                RouteStep::OpenDoor(id) => {
                    // Stand at the door: click its leaf, then wait.
                    script.release_step(&mut *keys, &mut *mouse);
                    let door = online.world().doors().entries().get(&id);
                    let leaf = leaf(world, &*online, id);
                    let within_use =
                        leaf.is_some_and(|leaf| crate::doors::reaches(id, leaf, &*online));
                    let mut wait = script
                        .door_wait
                        .filter(|wait| wait.id == id)
                        .unwrap_or(DoorWait::new(id));
                    wait.left = false;
                    let open = door.and_then(eq_client_core::doors::Door::active_endpoint);
                    let hinge = observed
                        .5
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
                            if let Some(leaf) = leaf {
                                crate::doors::click(id, leaf, &*online, &observed.1, real.now());
                            }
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
                RouteStep::Lift(end) => {
                    // Beside the lift until it comes, or on it until it arrives.
                    script.release_step(&mut *keys, &mut *mouse);
                    let clocks = (now, real.now());
                    if let Err(reason) = await_lift(script, &*online, &observed.1, end, clocks) {
                        info!(id = end.id, reason, "Script walk does without a lift");
                        if let Some(route) = script.route.as_mut() {
                            route.refused_lift(end.id, feet, goal);
                        }
                    }
                    (false, elapsed >= *duration)
                }
                RouteStep::Searching | RouteStep::Bridge(_) => {
                    // Stand still while a stalled route searches again, or
                    // until a drawbridge has gone up to be lowered afresh.
                    script.release_step(&mut *keys, &mut *mouse);
                    (false, elapsed >= *duration)
                }
                RouteStep::Toward(next) => {
                    script.lift_wait = None;
                    if let Some(wait) = script.door_wait.take() {
                        let door = online.world().doors().entries().get(&wait.id);
                        script.door_wait =
                            wait.leave(door.and_then(eq_client_core::doors::Door::active_endpoint));
                        if let (Some(asked), None) = (wait.asked, script.door_wait) {
                            let waited = now.saturating_sub(asked).as_secs_f32();
                            info!(id = wait.id, waited, "Script walk door opened");
                        }
                    }
                    let controls = &observed.3;
                    let snaps = observed.8.as_deref().is_some_and(|options| {
                        eq_client_movement::snaps_to_route(&options.options.qol, online.world())
                    });
                    let end = (!falling && stroke.is_none())
                        .then(|| {
                            let reach = snaps.then(|| controls.next_stride(real.now()));
                            route.stride_end(world, feet, next, reach)
                        })
                        .flatten();
                    let over = route.leaps().filter(|_| !falling);
                    script.stride = eq_client_movement::RouteStride { end, snaps, over };
                    // Snapped, the stride heads for its own end, past the corner.
                    let to = end.filter(|_| snaps).unwrap_or(next) - feet;
                    let heading = eq_client_core::world_heading(to.x.atan2(to.z));
                    script.guidance = Some(heading);
                    script.stroke = stroke;
                    // A running jump, once it is sure to end over there.
                    let leaps = over.map(|over| {
                        controls.leaps_to(
                            client,
                            online.world(),
                            body,
                            world,
                            (feet, over, script.allow_drops),
                            real.now(),
                        )
                    });
                    script.acts.retain(|act| *act != Act::Jump);
                    if leaps == Some(true) {
                        script.acts.push(Act::Jump);
                    }
                    let advance = falling
                        || leaps == Some(true)
                        || leaps.is_none() && snaps && end.is_some()
                        || leaps.is_none()
                            && online.world().player().is_some_and(|player| {
                                // The way the next sample goes: the way there, or
                                // as far as the turn has come.
                                let turned = controls.guided_heading().filter(|_| stroke.is_none());
                                let facing = if snaps {
                                    heading
                                } else {
                                    turned.unwrap_or(player.position.heading)
                                };
                                route.can_advance_facing(
                                    &crate::scene_collision::player_view(
                                        world,
                                        bare_terrain.as_deref(),
                                        observed.8.as_deref(),
                                        &*online,
                                    ),
                                    feet,
                                    next,
                                    eq_client_core::render_heading(facing),
                                )
                            });
                    if advance && !script.acts.contains(&Act::Forward) {
                        script.acts.push(Act::Forward);
                    } else if !advance {
                        script.acts.retain(|act| *act != Act::Forward);
                    }
                    (false, elapsed >= *duration)
                }
            };
            let ended = if exit.is_some() {
                // Near the line is not in it, however near the walk may end.
                Some(if out_of_time {
                    Err("walk ran out of time before the zone line took the player on".into())
                } else {
                    Ok(false)
                })
            } else if let Some(range) = place_range {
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
                    script.walk_failed(&mut *keys, &mut *mouse, &reason);
                    false
                }
            }
        }
        _ => true,
    }
}
