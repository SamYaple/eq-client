//! Ways over ledges: points along the mesh's outline where the walker's own
//! drop, a grid cell straight out over the edge, lands it on a lower polygon
//! within the drop limit; and back up from there, where the ledge is no higher
//! than a walker's stride takes it and no floor joins the two.

use super::{LedgeLink, NavMesh, Outline};
use crate::movement::path::{CELL, MAX_DROP, climb, drop};
use crate::movement::{CollisionWorld, MAX_GROUNDED_STEP};
use glam::{Vec2, Vec3};
use std::collections::HashMap;
use std::panic::AssertUnwindSafe;
use std::sync::atomic::{AtomicUsize, Ordering};

/// How far apart along the outline drops are tried.
pub(super) const DROP_SPACING: f32 = 1.0;
/// How near along a ledge two drops between the same polygons may be.
pub(super) const THINNING: f32 = 4.0;
/// How far inside its polygon a drop starts, so it starts on the floor.
const INSIDE: f32 = 0.1;
/// The highest ledge a way up is found for: past what any walker's stride
/// takes it up onto. How high one's does is [`Ledges::up`].
///
/// [`Ledges::up`]: crate::movement::Ledges::up
pub(super) const MAX_CLIMB: f32 = 7.5;

/// The ways over the ledges of `mesh` for walkers of its three `sizes`, tried
/// on `threads` threads in `world`, and how many stretches of outline were
/// refused for a panic; None when `cancelled` turns true first.
pub(super) fn links(
    mesh: &NavMesh,
    world: &CollisionWorld,
    sizes: [f32; 3],
    threads: usize,
    cancelled: &(dyn Fn() -> bool + Sync),
) -> Option<(Vec<LedgeLink>, usize)> {
    let (found, refused) = over(&mesh.outline, threads, cancelled, &|stretch| {
        let fits = mesh.polygons[stretch.polygon as usize].fits;
        stretch_links(mesh, world, stretch, sizes[usize::from(fits.tallest())])
    })?;
    let (ups, downs) = found.into_iter().partition(LedgeLink::climbs);
    let mut links = thin(downs);
    links.extend(thin(ups));
    Some((links, refused))
}

/// What `each` finds at every one of `items`, such as the stretches of a mesh's
/// outline, in their order, on `threads` threads, and how many were refused for
/// a panic. None when `cancelled`, asked before each, turns true first.
pub(super) fn over<I: Sync, T: Clone + Send>(
    items: &[I],
    threads: usize,
    cancelled: &(dyn Fn() -> bool + Sync),
    each: &(dyn Fn(&I) -> Vec<T> + Sync),
) -> Option<(Vec<T>, usize)> {
    let next = AtomicUsize::new(0);
    let mut found: Vec<Option<Vec<T>>> = vec![None; items.len()];
    let mut refused = 0;
    std::thread::scope(|scope| {
        let handles: Vec<_> = (0..threads.max(1))
            .map(|_| {
                scope.spawn(|| {
                    let mut done = Vec::new();
                    while !cancelled() {
                        let i = next.fetch_add(1, Ordering::Relaxed);
                        let Some(item) = items.get(i) else {
                            break;
                        };
                        // One that panics is refused, and the rest go on.
                        let links = std::panic::catch_unwind(AssertUnwindSafe(|| each(item)));
                        done.push((i, links.ok()));
                    }
                    done
                })
            })
            .collect();
        for handle in handles {
            // Panics are caught above, so a thread panics only on a bug here.
            let done = handle
                .join()
                .unwrap_or_else(|panic| std::panic::resume_unwind(panic));
            for (i, links) in done {
                if links.is_none() {
                    refused += 1;
                }
                found[i] = Some(links.unwrap_or_default());
            }
        }
    });
    // One left untried means the pass was cancelled.
    let found: Vec<Vec<T>> = found.into_iter().collect::<Option<_>>()?;
    Some((found.into_iter().flatten().collect(), refused))
}

/// The drops along one stretch of outline, a [`DROP_SPACING`] apart, each with
/// the way back up where there is one.
pub(super) fn stretch_links(
    mesh: &NavMesh,
    world: &CollisionWorld,
    stretch: &Outline,
    height: f32,
) -> Vec<LedgeLink> {
    let Some(out) = outward(mesh, stretch) else {
        return Vec::new();
    };
    samples(stretch)
        .filter_map(|at| {
            let at = at - Vec3::new(out.x, 0.0, out.y) * INSIDE;
            way_out(mesh, world, stretch.polygon, (at, out), height)
        })
        .flat_map(|off| [Some(off), back_up(mesh, world, off, height)])
        .flatten()
        .collect()
}

/// The way out of a stretch's polygon, square to the stretch.
pub(super) fn outward(mesh: &NavMesh, stretch: &Outline) -> Option<Vec2> {
    let flat = |v: Vec3| Vec2::new(v.x, v.z);
    let polygon = &mesh.polygons[stretch.polygon as usize];
    #[allow(clippy::cast_precision_loss)] // A polygon has a few corners.
    let centre = flat(polygon.vertices.iter().sum::<Vec3>()) / polygon.vertices.len() as f32;
    let along = flat(stretch.b) - flat(stretch.a);
    let span = along.length();
    if span < f32::EPSILON {
        return None;
    }
    let out = along.perp() / span;
    Some(
        if out.dot(flat(stretch.a.lerp(stretch.b, 0.5)) - centre) < 0.0 {
            -out
        } else {
            out
        },
    )
}

/// Points along a stretch of outline, a [`DROP_SPACING`] apart; one for a
/// shorter stretch.
pub(super) fn samples(stretch: &Outline) -> impl Iterator<Item = Vec3> + use<> {
    let (a, b) = (stretch.a, stretch.b);
    let span = (b - a).with_y(0.0).length();
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // A stretch's samples.
    let count = (span / DROP_SPACING).floor().max(1.0) as usize;
    #[allow(clippy::cast_precision_loss)] // A stretch's samples.
    (0..count).map(move |k| a.lerp(b, (k as f32 + 0.5) / count as f32))
}

/// The way out of polygon `from` at the mesh's point `at`, straight along
/// `out`: the walker's own steps over what is no part of the mesh, to where
/// they first stand on it again, more than a step lower or on another island.
/// A cell out is far enough off most ledges; a sill, or a wall with one side,
/// takes a little more. None where the walker is stopped or would fall deeper
/// than the drop limit. A ray and a look at the mesh rule most points out
/// before the walker's steps are run.
fn way_out(
    mesh: &NavMesh,
    world: &CollisionWorld,
    from: u32,
    (at, out): (Vec3, Vec2),
    height: f32,
) -> Option<LedgeLink> {
    // The floor under the mesh's point: the mesh sits a voxel or so above it.
    let above = at + Vec3::Y * MAX_GROUNDED_STEP;
    let start = above - Vec3::Y * world.ray_distance(above, -Vec3::Y, 2.0 * MAX_GROUNDED_STEP)?;
    let lower = |floor: Vec3| start.y - floor.y > MAX_GROUNDED_STEP;
    let island = mesh.island_of(from);
    for cells in [1.0, 2.0, 3.0] {
        let target = Vec2::new(start.x, start.z) + out * CELL * cells;
        let probe = Vec3::new(target.x, start.y + MAX_GROUNDED_STEP, target.y);
        let below = world.ray_distance(probe, -Vec3::Y, 2.0 * MAX_GROUNDED_STEP + MAX_DROP)?;
        let floor = probe - Vec3::Y * below;
        if !lower(floor) {
            match mesh.locate(floor) {
                Some((there, _)) if mesh.island_of(there) == island => return None,
                Some(_) => (),
                None => continue,
            }
        }
        let end = drop(world, start, target, height, MAX_DROP)?;
        if let Some((to, _)) = mesh.locate(end) {
            return (lower(end) || mesh.island_of(to) != island).then_some(LedgeLink {
                from,
                to,
                start,
                end,
                rungs: None,
            });
        }
    }
    None
}

/// The way back up the drop `off`, by a stride of a walker `height` tall, where
/// no floor joins its two ends: one that does is the better way.
fn back_up(
    mesh: &NavMesh,
    world: &CollisionWorld,
    off: LedgeLink,
    height: f32,
) -> Option<LedgeLink> {
    if mesh.island_of(off.from) == mesh.island_of(off.to) || -off.rise() <= MAX_GROUNDED_STEP {
        return None;
    }
    climb(world, off.end, off.start, height, MAX_CLIMB).map(|end| LedgeLink {
        from: off.to,
        to: off.from,
        start: off.end,
        end,
        rungs: None,
    })
}

/// `links` with each kept only when no kept link between the same polygons
/// leaves its ledge within [`THINNING`] of it.
fn thin(links: Vec<LedgeLink>) -> Vec<LedgeLink> {
    let mut kept: Vec<LedgeLink> = Vec::new();
    let mut by_pair: HashMap<(u32, u32), Vec<usize>> = HashMap::new();
    for link in links {
        let pair = by_pair.entry((link.from, link.to)).or_default();
        if pair
            .iter()
            .all(|&k| kept[k].start.distance(link.start) >= THINNING)
        {
            pair.push(kept.len());
            kept.push(link);
        }
    }
    kept
}
