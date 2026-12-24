//! Direct pursuit stays direct on supported ground. Only an unsafe direct
//! path invokes the same route planner used by ordinary scripted walking.
use super::{
    Duration, Following, SEARCH_BUDGET, Script, Step, Vec2, Vec3, debug, drops, spawn_goal, walking,
};
use crate::{PlayerBody, online::OnlineState};
use eq_client_assets::ui::InstalledClient;
use eq_client_core::movement::{AirborneController, RouteStep};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Edges {
    Grounded,
    WithDrops,
}

#[allow(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "one direct-versus-routed chase transition with its observed inputs"
)]
pub(super) fn aim(
    script: &mut Script,
    online: &OnlineState,
    client: InstalledClient,
    body: PlayerBody,
    collision: &eq_client_core::movement::CollisionWorld,
    mesh: Option<&crate::zone_navmesh::ZoneNavMesh>,
    airborne: Option<&AirborneController>,
    carried: eq_client_core::WorldPosition,
    range: f32,
    now: Duration,
) -> Result<Option<eq_client_core::WorldPosition>, String> {
    let world = online.world();
    let id = script.awaited.ok_or("chase needs its original target")?;
    let spawn = world.spawn(id).ok_or("chase lost its original target")?;
    if script.chase_actor
        != world
            .session_id()
            .map(|admission| (admission, spawn.revision))
    {
        return Err("chase target or admission was replaced".into());
    }
    let player = world.player().ok_or("chase needs a current player")?;
    let height =
        crate::posture::movement_height(client, world, &body, world.posture(player.spawn_id));
    let pose_collision = collision.clone().with_collision_height(height);
    let collision = &pose_collision;
    let feet = Vec3::from_array(eq_client_core::render_position(player.position))
        - Vec3::Y * body.feet_offset;
    let target = &spawn.state;
    let goal = spawn_goal(
        Some(collision),
        Vec3::from_array(eq_client_core::render_position(carried)),
        crate::entities::Drawn::of(client, world, (target.race, target.gender, target.size)),
    );
    let distance = Vec2::new(goal.x - feet.x, goal.z - feet.z).length();
    if distance <= range && (goal.y - feet.y).abs() <= eq_client_core::movement::MAX_GROUNDED_STEP {
        script.route = None;
        return Ok(None);
    }
    let falling = airborne.is_some_and(|state| state.peak().is_some());
    if script.route.is_none() && !script.chase_needs_route {
        if falling {
            return Ok(Some(carried));
        }
        match drops::leg(
            collision,
            world,
            client,
            body,
            feet,
            goal,
            script.allow_drops,
        ) {
            Ok(end)
                if (end - goal).with_y(0.).length() <= range
                    && (collision.support(goal).is_none()
                        || (end.y - goal.y).abs()
                            <= eq_client_core::movement::MAX_GROUNDED_STEP) =>
            {
                return Ok(Some(carried));
            }
            Ok(_) => script.chase_route_reason = Some("chase target is on a different floor"),
            Err(reason) => script.chase_route_reason = Some(reason),
        }
    }
    if script.route.is_none() && script.walk_scope.is_none() {
        script
            .progress
            .event("Chase finding a safe route around a drop".to_owned());
        debug!(id, ?feet, ?goal, ?carried, raw_target = ?target.position,
            target_model = ?(target.race, target.gender, target.size),
            allow_damaging_drops = script.allow_drops,
            "Script chase direct path needs a safe route");
    }
    if !walking::prepare(
        script,
        &Step::Chase(range, Duration::ZERO),
        online,
        client,
        body,
        collision,
        mesh,
        // A chase takes no lift.
        None,
        airborne.is_some() && (script.allow_drops || script.chase_edges == Edges::WithDrops),
        // Nor does it jump or swim.
        None,
        None,
        range,
    )? {
        return Ok(None);
    }
    let route = script.route.as_mut().expect("prepared above");
    route.movement_height(height, feet, goal);
    let routed = eq_client_movement::body_model::route_world(client, collision);
    let next = route.next_with(&routed, (feet, falling), goal, SEARCH_BUDGET, now);
    // Prefer a continuous floor route. A weighted search with drop edges can
    // choose to climb a nearby ramp and jump off it to reach a ground target.
    // If that first search fails, try the ordinary fall-capable planner before
    // following a partial path. Per-leg damage checks still apply.
    if script.chase_edges == Edges::Grounded
        && !script.allow_drops
        && airborne.is_some()
        && (route.partial() || matches!(next, RouteStep::Unreachable | RouteStep::Stalled))
    {
        script.chase_edges = Edges::WithDrops;
        script.chase_needs_route = true;
        script.route = None;
        script.following = None;
        return Ok(None);
    }
    match next {
        RouteStep::Searching => Ok(None),
        RouteStep::Toward(toward) => {
            if !falling {
                drops::leg(
                    collision,
                    world,
                    client,
                    body,
                    feet,
                    toward,
                    script.allow_drops,
                )?;
            }
            if script.following.is_none_or(|last| last.toward != toward) {
                debug!(?feet, ?toward, ?goal, index = route.waypoints_reached(),
                    polygons = ?mesh.and_then(|meshes| meshes.for_zone_walker(world.zone(), meshes.walker_size(body, client)).ok())
                        .map(|mesh| (mesh.locate(feet), mesh.locate(toward), mesh.locate(goal))),
                    "Script chase following safe route");
            }
            script.following = Some(Following {
                toward,
                index: route.waypoints_reached(),
                ahead: route.remaining(),
                left: route.distance_left(feet, goal),
                traced: Some(now),
            });
            Ok(Some(eq_client_core::world_position(
                (toward + Vec3::Y * body.feet_offset).to_array(),
                0.0,
            )))
        }
        RouteStep::Arrived => {
            script.route = None;
            if distance <= range
                && (goal.y - feet.y).abs() <= eq_client_core::movement::MAX_GROUNDED_STEP
            {
                Ok(None)
            } else {
                Err(no_route(script))
            }
        }
        RouteStep::Unreachable | RouteStep::Stalled => Err(no_route(script)),
        RouteStep::OpenDoor(_) | RouteStep::Bridge(_) => {
            Err("safe chase route is blocked by a door".into())
        }
        // A chase is planned without lifts.
        RouteStep::Lift(_) => Err("safe chase route is blocked by a lift".into()),
    }
}

fn no_route(script: &Script) -> String {
    format!(
        "{}; no safe route to the chase target",
        script
            .chase_route_reason
            .unwrap_or("chase has no verified safe path")
    )
}

#[cfg(test)]
mod tests;
