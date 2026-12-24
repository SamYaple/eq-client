//! Starting a step that faces, approaches, chases or walks.
use crate::script::*;

/// Starts the step; false when it stopped the run or could not start.
#[allow(clippy::too_many_lines)]
pub(super) fn started(frame: Frame<'_, '_, '_>, step: &Step) -> bool {
    let Frame {
        script,
        keys,
        mouse,
        online,
        observed,
        players,
        bodies,
        collision,
        cameras,
        client,
        ..
    } = frame;
    match step {
        Step::Face => {
            if face(&*online, players, &mut *cameras).is_none() {
                script.stop(&mut *keys, &mut *mouse, "face needs a visible target");
            }
            return false;
        }
        Step::Approach(..) => {
            if guide_target(script, &*online, players).is_none() {
                script.stop(&mut *keys, &mut *mouse, "approach needs a visible target");
                return false;
            }
            script.acts = vec![Act::Forward];
        }
        Step::KeepAway(..) => {
            if guide_target(script, &*online, players).is_none() {
                script.stop(&mut *keys, &mut *mouse, "keep_away needs a visible target");
                return false;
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
                return false;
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
                return false;
            }
            script.acts = vec![Act::Forward];
        }
        Step::Walk(range, _) | Step::WalkObject { range, .. } | Step::WalkPlace { range, .. } => {
            if let Step::WalkObject { kind, .. } = step {
                script.approached = nearest_station(&*online, *kind);
                if script.approached.is_none() {
                    script.stop(
                        &mut *keys,
                        &mut *mouse,
                        "walk object found no container of that kind",
                    );
                    return false;
                }
            }
            let scene = match walking::scene_ready(script, &*online) {
                Ok(ready) => ready,
                Err(reason) => {
                    script.stop(&mut *keys, &mut *mouse, &reason);
                    return false;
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
                    return false;
                };
                let shape = observed.14.9.single().ok();
                let shape = shape.and_then(|shape| body_sphere(*shape, client, &*online));
                if let Err(reason) = walking::prepare(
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
                    *range,
                ) {
                    script.walk_failed(&mut *keys, &mut *mouse, &reason);
                    return false;
                }
            }
        }
        _ => unreachable!("only guide steps are sent here"),
    }
    true
}
