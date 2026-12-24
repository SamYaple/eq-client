//! Running jumps over the gaps of a mesh, as links between its polygons for
//! one search: looked for only once no other way leads to the goal, since who
//! misses falls.
use super::ledges::{outward, samples};
use super::{NavMesh, height_in, route::GroundLink};
use crate::movement::{
    BodySphere, CollisionWorld, Leap, Ledges, MAX_GROUNDED_STEP, Passage, path::walk,
};
use glam::{Vec3, Vec3Swizzles};

/// How finely the brinks of a gap are looked for.
const FINE: f32 = 0.1;
/// How far the mesh may end before the floor under it does.
const INSET: f32 = 4.0;
/// How far onto the far floor a jump ends at the least.
const ONTO: f32 = 1.5;
/// How near one another two jumps between the same islands may set out.
const THINNING: f32 = 4.0;
/// The most places aside of one on the brink that are tried, each way.
const MOST_ASIDE: u8 = 24;

/// The jumps from the islands `reached` to others that [lead](leading) to the
/// goal, for a body `height` tall. From the floor of each gap a way has to lead
/// out, unless the walker takes [any](Leap::over_any_gap): `leads_out` tells of
/// an island whether it leads to one of the two on either side.
pub(super) fn links(
    mesh: &NavMesh,
    world: &CollisionWorld,
    ledges: Ledges,
    height: f32,
    (reached, leads): (&dyn Fn(u32) -> bool, &[bool]),
    leads_out: &dyn Fn(u32, [u32; 2]) -> bool,
) -> Vec<GroundLink> {
    let Some(leap) = ledges.leap else {
        return Vec::new();
    };
    let down = deepest(ledges, &leap);
    let mut found: Vec<GroundLink> = Vec::new();
    for stretch in &mesh.outline {
        if !reached(mesh.island_of(stretch.polygon)) {
            continue;
        }
        let Some(out) = outward(mesh, stretch) else {
            continue;
        };
        let out = Vec3::new(out.x, 0.0, out.y);
        let wanted = |island: u32| leads[island as usize];
        let far = |at| far_side(mesh, (at, out), &leap, down, reached, wanted);
        for at in samples(stretch) {
            if far(at).is_none() {
                continue;
            }
            // Along the brink as far as a wall beside it can keep them off.
            let link = beside(&leap).find_map(|aside| {
                let at = at + Vec3::new(out.z, 0.0, -out.x) * aside;
                let (to, across, end) = far(at)?;
                let near = |link: &GroundLink| {
                    mesh.island_of(link.to) == mesh.island_of(to)
                        && link.start.distance(at) < THINNING + leap.run()
                };
                if found.iter().any(near) {
                    return None;
                }
                let end = (to, across, end);
                let jump = jump(mesh, world, (at, out), end, &leap, height)?;
                let sides = [stretch.polygon, to].map(|side| mesh.island_of(side));
                let out_of_it = |polygon| leads_out(mesh.island_of(polygon), sides);
                let safe =
                    !leap.wants_out() || escapes(mesh, world, &leap, (at, out), end, &out_of_it);
                safe.then_some(jump)
            });
            found.extend(link);
        }
    }
    found
}

/// How far under the brink the far side may lie: they come down there from the
/// height of the jump, and that may hurt no more than a drop off a ledge does.
fn deepest(ledges: Ledges, leap: &Leap) -> f32 {
    /// How much sooner such a fall hurts than one off a ledge as deep: at its
    /// top the body still rises a little, so the fall runs a step behind.
    const BEHIND: f32 = 1.0;
    let fall = if leap.wants_out() {
        leap.rise() + BEHIND
    } else {
        0.0
    };
    // A step down is no ledge.
    (ledges.down - fall).max(MAX_GROUNDED_STEP)
}

/// Whether a way leads out of the gap from `at` along `out` to the floor `far`
/// side, whose first place on the mesh lies `across`: from wherever in it who
/// misses comes down.
fn escapes(
    mesh: &NavMesh,
    world: &CollisionWorld,
    leap: &Leap,
    (at, out): (Vec3, Vec3),
    (_, across, far): (u32, f32, Vec3),
    leads_out: &dyn Fn(u32) -> bool,
) -> bool {
    let within = |floor: &Vec3| floor.y < at.y.min(far.y) - MAX_GROUNDED_STEP;
    let mut falls = leap.misses(world, (at, out), across).filter(within);
    falls.all(|floor| {
        // The mesh ends short of walls.
        let place = mesh.nearest_among(floor, INSET, |_| true);
        place
            .filter(|place| (place.y - floor.y).abs() <= INSET)
            .and_then(|place| mesh.locate(place))
            .is_some_and(|(polygon, _)| leads_out(polygon))
    })
}

/// How far aside of a place on the brink a jump sets out: right there, or as
/// little off it as leaves the walker's body room, up to its own width.
fn beside(leap: &Leap) -> impl Iterator<Item = f32> + use<> {
    /// How far apart these places are.
    const APART: f32 = 0.25;
    let width = leap.body().map_or(0.0, BodySphere::radius);
    let aside = (1..=MOST_ASIDE).map(|n| f32::from(n) * APART);
    let aside = aside.take_while(move |aside| *aside < width + APART);
    std::iter::once(0.0).chain(aside.flat_map(|aside| [aside, -aside]))
}

/// Whether the walker's own body has room at `start`, a little to either side
/// too, and runs from there to `near`: a wall holds it off places that a
/// narrower one gets to. So they come to where they set out, to stand there.
fn has_room(world: &CollisionWorld, leap: &Leap, (start, near): (Vec3, Vec3), height: f32) -> bool {
    /// How much room there is to a side.
    const ROOM: f32 = 0.05;
    let Some(body) = leap.body() else {
        return true;
    };
    let world = world.clone().with_body_sphere(Some(body));
    let run = (near - start).with_y(0.0);
    let aside = Vec3::new(run.z, 0.0, -run.x).normalize_or_zero() * ROOM;
    [aside, -aside, run].into_iter().all(|way| {
        let end = world.body_segment(start, way, height);
        end.is_some_and(|end| (end - start - way).with_y(0.0).length() < ROOM / 2.0)
    })
}

/// The first floor straight `out` from `at` on an island `wanted`: its polygon,
/// how far across it begins and where. None where the floor goes on, of islands
/// that are `own`, or where the jump is too short for any.
fn far_side(
    mesh: &NavMesh,
    (at, out): (Vec3, Vec3),
    leap: &Leap,
    down: f32,
    own: &dyn Fn(u32) -> bool,
    mut wanted: impl FnMut(u32) -> bool,
) -> Option<(u32, f32, Vec3)> {
    let mut across = 1.0;
    while across <= leap.farthest(down) + 2.0 * INSET {
        let over = at + out * across;
        let floors = mesh
            .index
            .get(&super::cell_of(over.xz()))
            .into_iter()
            .flatten()
            .filter_map(|&i| Some((i, height_in(&mesh.polygons[i as usize].vertices, over)?)));
        for (polygon, y) in floors {
            let (rise, island) = (y - at.y, mesh.island_of(polygon));
            if own(island) {
                if rise.abs() <= MAX_GROUNDED_STEP {
                    return None;
                }
            } else if rise >= -down
                && leap.reach(rise) > 0.0
                && across <= leap.reach(rise) + 2.0 * INSET
                && wanted(island)
            {
                return Some((polygon, across, over.with_y(y)));
            }
        }
        across += 1.0;
    }
    None
}

/// The islands a jump from those `reached` is worth looking for to: the goal's
/// own, `to`, or the water for None, and every one that may lead there without
/// coming back to those reached, by the `ways` known or over gaps no wider than
/// the player jumps. Those gaps aren't tried, so there can be too many of these
/// islands and never too few. A goal nobody can get to, as behind a shop's
/// counter, has hardly any, where a town has hundreds of gaps between its roofs.
pub(super) fn leading(
    mesh: &NavMesh,
    ledges: Ledges,
    reached: &dyn Fn(u32) -> bool,
    to: Option<u32>,
    ways: impl Iterator<Item = (Option<u32>, Option<u32>)>,
) -> Vec<bool> {
    let water = mesh.islands;
    let place = |island: Option<u32>| island.map_or(water, |island| island as usize);
    let mut into = vec![Vec::new(); water + 1];
    for (from, to) in ways {
        into[place(to)].push(place(from));
    }
    if let Some(leap) = &ledges.leap {
        let down = deepest(ledges, leap);
        for stretch in &mesh.outline {
            let own = mesh.island_of(stretch.polygon);
            if reached(own) {
                continue;
            }
            let Some(out) = outward(mesh, stretch) else {
                continue;
            };
            for at in samples(stretch) {
                let gap = (at, Vec3::new(out.x, 0.0, out.y));
                // Every floor they may come down on, not only the first.
                far_side(mesh, gap, leap, down, &|island| island == own, |island| {
                    let from = &mut into[island as usize];
                    if from.last() != Some(&(own as usize)) {
                        from.push(own as usize);
                    }
                    false
                });
            }
        }
    }
    let mut leads = vec![false; water + 1];
    let mut stack = vec![place(to)];
    while let Some(at) = stack.pop() {
        let known = at != water && reached(u32::try_from(at).unwrap_or(u32::MAX));
        if !known && !std::mem::replace(&mut leads[at], true) {
            stack.extend(&into[at]);
        }
    }
    leads
}

/// The jump out from `at`, near a brink, to the floor `far` side, whose first
/// place on the mesh lies `across`: from where the floor itself ends to where it
/// begins again, both short of the mesh, with the run before it. None where the
/// walker's own arc doesn't carry them over.
fn jump(
    mesh: &NavMesh,
    world: &CollisionWorld,
    (at, out): (Vec3, Vec3),
    (to, across, far): (u32, f32, Vec3),
    leap: &Leap,
    height: f32,
) -> Option<GroundLink> {
    let floor = |at: Vec3| {
        let y = world.nearest_ground(at, MAX_GROUNDED_STEP, MAX_GROUNDED_STEP)?;
        Some(at.with_y(y))
    };
    // As far as the floor goes from a place, a little at a time.
    let brink = |from: Vec3, along: Vec3, most: f32| {
        let (mut last, mut gone) = (floor(from)?, 0.0);
        while gone < most {
            let Some(next) = floor(last + along * FINE) else {
                break;
            };
            last = next;
            gone += FINE;
        }
        (gone < most).then_some(last)
    };
    let near = brink(at - out * FINE, out, INSET)?;
    let begins = brink(far, -out, INSET.min(across))?;
    let (gap, rise) = ((begins - near).dot(out), begins.y - near.y);
    if gap <= 0.0 {
        return None;
    }
    let start = floor(near - out * leap.run())?;
    if !has_room(world, leap, (start, near), height) {
        return None;
    }
    let lands = leap.lands(world, (near, out), (gap, rise), height)?;
    let (from, _) = mesh.locate(start)?;
    let runs = walk(world, start, near.xz(), height)?;
    if (runs.y - near.y).abs() > MAX_GROUNDED_STEP {
        return None;
    }
    // Where they come down, which has to be on that floor still.
    let end = floor((near + out * lands.max(gap + ONTO)).with_y(begins.y))?;
    let (to, end) = mesh.locate(end).map_or((to, far), |(on, _)| (on, end));
    Some(GroundLink {
        passage: Some(Passage::Leap),
        from,
        to,
        start,
        end,
    })
}
