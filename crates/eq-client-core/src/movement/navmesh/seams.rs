//! Short walks over strips the build leaves out of the floor: it keeps the
//! walker's radius from every edge, so two floors that meet at a corner, or
//! where one's end tucks under the other's, come out as pieces apart. It leaves
//! out a ladder's rungs too, which no body stands on for long. Each walk is
//! tried once, at the build, and joins its two pieces for every route.

use super::ledges::{THINNING, outward, over, samples};
use super::{NavMesh, Outline, Seam, cell_of};
use crate::movement::{
    CollisionWorld, MAX_GROUNDED_STEP,
    path::{CELL, HEIGHT_REACH, clear_leg, walk},
};
use glam::{Vec2, Vec3};
use std::collections::HashMap;

/// How far across a strip a walk is tried: a few grid cells.
pub(super) const REACH: f32 = 2.0 * CELL;
/// The most walks tried from one point of the outline, nearest first.
const TRIES: usize = 4;
/// The least each step of a way up rises. Less is floor beside a wall.
const RUNG: f32 = 0.4;
/// The turns from the first way found that they are tried at, nearest first.
const TURNS: [f32; 7] = [0.0, 0.15, -0.15, 0.3, -0.3, 0.45, -0.45];
/// This many straight ways side by side are all of a ladder's.
const ABREAST: usize = 3;
/// The room either side that a way up needs with fewer beside it.
const ROOM: f32 = 0.35;
/// How far apart ways up between the same two pieces start.
const ALONG: f32 = 16.0;
/// The most places a way up is looked for from.
const RUNGS: usize = 64;

/// The walks between `mesh`'s pieces, each both ways, for walkers of its three
/// `sizes`, tried on `threads` threads in `world`, and how many stretches of
/// outline were refused for a panic; None when `cancelled` turns true first.
pub(super) fn links(
    mesh: &NavMesh,
    world: &CollisionWorld,
    sizes: [f32; 3],
    threads: usize,
    cancelled: &(dyn Fn() -> bool + Sync),
) -> Option<(Vec<Seam>, usize)> {
    let (found, refused) = over(&mesh.outline, threads, cancelled, &|stretch| {
        let mut seams = stretch_links(mesh, world, stretch, sizes);
        seams.extend(ways_up(mesh, world, stretch, sizes));
        seams
    })?;
    let mut kept: Vec<Seam> = Vec::new();
    let mut by_pair: HashMap<_, Vec<Vec3>> = HashMap::new();
    for seam in found {
        // One for a taller walker stands beside one only the short take.
        let fits = seam.fits(mesh);
        let pair = (mesh.island_of(seam.from), mesh.island_of(seam.to), fits);
        let starts = by_pair.entry(pair).or_default();
        let apart = if long(&seam) { ALONG } else { THINNING };
        if starts.iter().all(|at| at.distance(seam.start) >= apart) {
            starts.push(seam.start);
            kept.push(seam);
        }
    }
    let both = kept.into_iter().flat_map(|seam| [seam, seam.back()]);
    Some((both.collect(), refused))
}

/// Whether `seam` is one of [`ways_up`], longer than any walk over a strip.
fn long(seam: &Seam) -> bool {
    (seam.end - seam.start).with_y(0.0).length() > REACH
}

/// The walks from one stretch of outline to other pieces, from each of its
/// [`samples`]. A piece's are tried from the one numbered first of the two.
fn stretch_links(
    mesh: &NavMesh,
    world: &CollisionWorld,
    stretch: &Outline,
    sizes: [f32; 3],
) -> Vec<Seam> {
    samples(stretch)
        .flat_map(|at| {
            nearest(mesh, stretch.polygon, at)
                .into_iter()
                .filter_map(|(end, to)| {
                    let seam = Seam {
                        from: stretch.polygon,
                        to,
                        start: at,
                        end,
                    };
                    let height = sizes[usize::from(seam.fits(mesh)?.tallest())];
                    grounded(mesh, world, seam, height)
                })
                .collect::<Vec<_>>()
        })
        .collect()
}

/// The ways up from one stretch of outline over what is no part of the mesh,
/// such as a ladder's rungs, onto higher pieces: a walker's own steps, each
/// higher than the last, that lead back down as well. A route takes one as a
/// straight line, so a way that turns is none (see [`centred`]).
fn ways_up(
    mesh: &NavMesh,
    world: &CollisionWorld,
    stretch: &Outline,
    sizes: [f32; 3],
) -> Vec<Seam> {
    let from = stretch.polygon;
    let island = |polygon| mesh.island_of(polygon);
    let height = sizes[usize::from(mesh.polygons[from as usize].fits.tallest())];
    let Some(out) = outward(mesh, stretch) else {
        return Vec::new();
    };
    let floors: Vec<Vec3> = samples(stretch)
        .filter_map(|at| inside(mesh, world, at, from, height))
        .collect();
    // Each place with the floor the way to it began on.
    let mut places: Vec<(Vec3, Vec3)> = floors.iter().map(|&start| (start, start)).collect();
    let mut found: Vec<Seam> = Vec::new();
    let mut next = 0;
    while let Some(&(feet, start)) = places
        .get(next)
        .filter(|_| places.len() < floors.len() + RUNGS)
    {
        let up = next >= floors.len();
        next += 1;
        // Off the floor only outward, and up from there any way.
        for way in AROUND.map(Vec2::from) {
            if !up && way.dot(out) < -0.1 {
                continue;
            }
            let to = Vec2::new(feet.x, feet.z) + way * CELL;
            // The last rung can lie level with the floor it leads to.
            let level = || {
                let on = up && mesh.locate(Vec3::new(to.x, feet.y, to.y)).is_some();
                on.then(|| walk(world, feet, to, height)).flatten()
            };
            let Some(end) =
                rung_above(mesh, world, island(from), (feet, to), height).or_else(level)
            else {
                continue;
            };
            let there = mesh.locate(end).map(|(polygon, _)| polygon);
            let new = match there {
                Some(to) => {
                    island(to) != island(from)
                        && found.iter().all(|seam| island(seam.to) != island(to))
                }
                None => {
                    end.y - feet.y >= RUNG
                        && places[floors.len()..]
                            .iter()
                            .all(|(at, _)| at.distance(end) >= CELL * 0.75)
                }
            };
            // Down onto a floor that ends under the first rungs, a stride goes
            // on past its edge.
            let back = || {
                (0_i8..=if up { 0 } else { 2 }).any(|on| {
                    let far = Vec2::new(feet.x, feet.z) - way.normalize() * f32::from(on);
                    walk(world, end, far, height).is_some_and(|at| {
                        (at.y - feet.y).abs() <= MAX_GROUNDED_STEP
                            && (on == 0 || mesh.locate(at).is_some())
                    })
                })
            };
            if !new || !back() {
                continue;
            }
            match there {
                Some(to) => found.push(Seam {
                    from,
                    to,
                    start,
                    end,
                }),
                None => places.push((end, start)),
            }
        }
    }
    found
        .into_iter()
        .filter_map(|seam| {
            let tallest = seam.fits(mesh)?.tallest();
            centred(mesh, world, seam, sizes[usize::from(tallest)])
        })
        .collect()
}

/// `seam`, a way up, moved to the middle one of the straight ways side by side
/// between its two pieces, turned as most of them go; None where none is
/// straight.
fn centred(mesh: &NavMesh, world: &CollisionWorld, seam: Seam, height: f32) -> Option<Seam> {
    // As up most hillsides. One no longer than a walk over a strip has no
    // middle to look for.
    let straight = |from: Vec3, to: Vec3| {
        if long(&seam) {
            return clear_leg(world, from, to, height);
        }
        walk(world, from, Vec2::new(to.x, to.z), height)
            .is_some_and(|end| (end.y - to.y).abs() <= MAX_GROUNDED_STEP)
    };
    if straight(seam.start, seam.end) && straight(seam.end, seam.start) {
        return Some(seam);
    }
    let mut most: Vec<Seam> = Vec::new();
    for turn in TURNS {
        let ways = abreast(mesh, world, seam, Vec2::from_angle(turn), height);
        if ways.len() > most.len() {
            most = ways;
        }
        if most.len() >= ABREAST {
            break;
        }
    }
    most.get(most.len() / 2).copied()
}

/// The straight ways side by side, all `turn`ed from `seam`'s own, between the
/// two pieces it joins, a unit apart, from one side to the other.
fn abreast(
    mesh: &NavMesh,
    world: &CollisionWorld,
    seam: Seam,
    turn: Vec2,
    height: f32,
) -> Vec<Seam> {
    let flat = |v: Vec3| Vec2::new(v.x, v.z);
    let way = turn.rotate(flat(seam.end - seam.start));
    let (on, side) = (way.normalize_or_zero(), way.perp().normalize_or_zero());
    let one = |aside: f32| {
        // The floor ends short of a ladder's middle, so each way begins behind
        // its foot where it has to.
        let (from, start) = (0_i8..=3).find_map(|back| {
            let to = side * aside - on * f32::from(back);
            let start = seam.start + Vec3::new(to.x, 0.0, to.y);
            let (from, _) = mesh.locate(start)?;
            Some((from, inside(mesh, world, start, from, height)?))
        })?;
        // And its top may stand over the edge of the floor there.
        let mut end = start;
        let to = (0_i8..=3).find_map(|on_by| {
            let far = flat(seam.start) + side * aside + way + on * f32::from(on_by);
            end = walk(world, end, far, height)?;
            Some(mesh.locate(end)?.0)
        })?;
        let there = Seam {
            from,
            to,
            start,
            end,
        };
        let same = mesh.island_of(from) == mesh.island_of(seam.from)
            && mesh.island_of(to) == mesh.island_of(seam.to)
            && there.fits(mesh) == seam.fits(mesh);
        let down = walk(world, end, flat(start), height).filter(|_| same)?;
        ((down.y - start.y).abs() <= MAX_GROUNDED_STEP).then_some(there)
    };
    let mut ways: Vec<(f32, Seam)> = (-4_i8..=4)
        .map(f32::from)
        .filter_map(|aside| Some((aside, one(aside)?)))
        .collect();
    // One alone may run along an edge that a walker a little aside falls off.
    if ways.len() < ABREAST {
        ways.retain(|(aside, _)| [-ROOM, ROOM].iter().all(|by| one(aside + by).is_some()));
    }
    ways.into_iter().map(|(_, way)| way).collect()
}

/// Where a walker `height` tall comes to stand about as far as `to` from `feet`,
/// if it is higher and no strip along the edge of a piece it is `on`.
fn rung_above(
    mesh: &NavMesh,
    world: &CollisionWorld,
    on: u32,
    (feet, to): (Vec3, Vec2),
    height: f32,
) -> Option<Vec3> {
    let far = Vec3::new(to.x, feet.y, to.y);
    // Rays tell most floors apart from a rung before a walk does, and show
    // where between two of them it lies.
    let at = [1.0, 0.8, 1.2, 0.6].iter().find_map(|&share| {
        // A step for each unit, and a rung's own unevenness. Walked in shorter
        // steps the steepest hillside would pass.
        let rise = feet.distance(far) * share * MAX_GROUNDED_STEP + RUNG;
        let over = feet.lerp(far, share) + Vec3::Y * rise;
        let down = world.ray_distance(over, Vec3::NEG_Y, rise - RUNG)?;
        Some(over - Vec3::Y * down)
    })?;
    let over = |at: Vec3| mesh.floor_among(at, |polygon| mesh.island_of(polygon) == on);
    // The mesh lies off curved ground by several units, so floor it covers can
    // look like none of it, but for the one floor there is.
    let covered = over(at).is_some_and(|y| {
        let down = at.y - y;
        down.abs() <= HEIGHT_REACH
            && world
                .ray_distance(at - Vec3::Y * RUNG, Vec3::NEG_Y, down.max(0.0) + 1.0)
                .is_none()
    });
    // A floor goes on past the mesh's edge to the wall there, as steep as any
    // the mesh keeps. A rung as near stands over it with nothing between.
    let slopes = |edge: Vec3| {
        let middle = (at + edge) / 2.0;
        (at.y - edge.y).abs() < RUNG
            || world
                .ray_distance(middle + Vec3::Y, Vec3::NEG_Y, 2.0)
                .is_some_and(|down| (down - 1.0).abs() <= 0.25)
    };
    let strip = || {
        AROUND.iter().any(|&(x, z)| {
            let (beside, far) = (at + Vec3::new(x, 0.0, z), Vec2::new(x, z).length());
            over(beside).is_some_and(|y| {
                (y - at.y).abs() <= far * MAX_GROUNDED_STEP && slopes(beside.with_y(y))
            })
        })
    };
    if covered || strip() || hillside(world, at) {
        return None;
    }
    walk(world, feet, Vec2::new(at.x, at.z), height)
        .filter(|end| end.y - feet.y >= RUNG && (end.y - at.y).abs() <= 1.0)
}

/// Whether the ground at `at` is one even slope steeper than the mesh keeps, as
/// a canyon's wall is: nothing to climb, though a walk slantwise might.
fn hillside(world: &CollisionWorld, at: Vec3) -> bool {
    const ASIDE: f32 = 0.3;
    let height = |x: f32, z: f32| {
        world
            .ray_distance(at + Vec3::new(x, 2.0, z), Vec3::NEG_Y, 4.0)
            .map(|down| 2.0 - down)
    };
    // How steep it is along one axis, where it is even.
    let along = |x: f32, z: f32| {
        let (fore, aft) = (height(x, z)?, height(-x, -z)?);
        ((fore + aft).abs() < 0.25).then_some((fore - aft) / (2.0 * ASIDE))
    };
    along(ASIDE, 0.0)
        .zip(along(0.0, ASIDE))
        .is_some_and(|(x, z)| x.hypot(z) > 0.95 * MAX_GROUNDED_STEP)
}

/// A step's directions on the grid.
const AROUND: [(f32, f32); 8] = [
    (1.0, 0.0),
    (1.0, 1.0),
    (0.0, 1.0),
    (-1.0, 1.0),
    (-1.0, 0.0),
    (-1.0, -1.0),
    (0.0, -1.0),
    (1.0, -1.0),
];

/// The points of other pieces' outlines within [`REACH`] of `at`, on
/// `polygon`'s outline, and a step up or down: each stretch's nearest, the
/// nearest [`TRIES`] of them.
fn nearest(mesh: &NavMesh, polygon: u32, at: Vec3) -> Vec<(Vec3, u32)> {
    let flat = Vec2::new(at.x, at.z);
    let (low, high) = (
        cell_of(flat - Vec2::splat(REACH)),
        cell_of(flat + Vec2::splat(REACH)),
    );
    let mut near: Vec<(f32, Vec3, u32)> = Vec::new();
    for cell in (low.0..=high.0).flat_map(|x| (low.1..=high.1).map(move |z| (x, z))) {
        for &i in mesh.walls.get(&cell).into_iter().flatten() {
            let other = &mesh.outline[i as usize];
            if mesh.island_of(other.polygon) <= mesh.island_of(polygon) {
                continue;
            }
            let along = (other.b - other.a).with_y(0.0);
            let share = (at - other.a).dot(along) / along.length_squared();
            let end = other.a.lerp(other.b, share.clamp(0.0, 1.0));
            let far = (end - at).with_y(0.0).length();
            if far <= REACH && (end.y - at.y).abs() <= MAX_GROUNDED_STEP {
                near.push((far, end, other.polygon));
            }
        }
    }
    near.sort_by(|a, b| a.0.total_cmp(&b.0));
    // A stretch lies in each cell its bounds cover.
    near.dedup_by(|a, b| a.1 == b.1 && a.2 == b.2);
    near.truncate(TRIES);
    near.into_iter().map(|(_, end, to)| (end, to)).collect()
}

/// The floor a little inside `polygon` from `at` on its outline, where a walker
/// `height` tall stands there.
fn inside(
    mesh: &NavMesh,
    world: &CollisionWorld,
    at: Vec3,
    polygon: u32,
    height: f32,
) -> Option<Vec3> {
    let toward = (mesh.polygon_point(polygon)? - at).with_y(0.0);
    let mut p = at + toward.clamp_length_max(0.2);
    p.y = world.nearest_ground(p, MAX_GROUNDED_STEP, MAX_GROUNDED_STEP)?;
    world.support(p)?;
    let clear = world
        .clearance(p, height, 0.0)
        .is_none_or(|distance| distance >= 0.0);
    clear.then_some(p)
}

/// `seam` with its ends moved onto the floor a little inside its polygons,
/// when a walker `height` tall stands at both and walks from either to the
/// other.
fn grounded(mesh: &NavMesh, world: &CollisionWorld, seam: Seam, height: f32) -> Option<Seam> {
    let (start, end) = (
        inside(mesh, world, seam.start, seam.from, height)?,
        inside(mesh, world, seam.end, seam.to, height)?,
    );
    // A wall between them, as a hollow tree's, stops the middle of any body.
    // Asked first, for a hundredth of what a walk costs.
    let (middle, span) = (Vec3::Y * height / 2.0, end - start);
    let far = span.length();
    if world
        .ray_distance(start + middle, span / far, far)
        .is_some()
    {
        return None;
    }
    (clear_leg(world, start, end, height) && clear_leg(world, end, start, height)).then_some(Seam {
        start,
        end,
        ..seam
    })
}
