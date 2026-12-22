//! Short walks over strips the build leaves out of the floor: it keeps the
//! walker's radius from every edge, so two floors that meet at a corner, or
//! where one's end tucks under the other's, come out as pieces apart. Each is
//! tried once, at the build, and joins its two pieces for every route.

use super::ledges::{THINNING, over_outline, samples};
use super::{NavMesh, Outline, Seam, cell_of};
use crate::movement::{
    CollisionWorld, MAX_GROUNDED_STEP,
    path::{CELL, clear_leg},
};
use glam::{Vec2, Vec3};
use std::collections::HashMap;

/// How far across a strip a walk is tried: a few grid cells.
pub(super) const REACH: f32 = 2.0 * CELL;
/// The most walks tried from one point of the outline, nearest first.
const TRIES: usize = 4;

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
    let (found, refused) = over_outline(mesh, threads, cancelled, &|stretch| {
        stretch_links(mesh, world, stretch, sizes)
    })?;
    let mut kept: Vec<Seam> = Vec::new();
    let mut by_pair: HashMap<_, Vec<Vec3>> = HashMap::new();
    for seam in found {
        // One for a taller walker stands beside one only the short take.
        let fits = seam.fits(mesh);
        let pair = (mesh.island_of(seam.from), mesh.island_of(seam.to), fits);
        let starts = by_pair.entry(pair).or_default();
        if starts.iter().all(|at| at.distance(seam.start) >= THINNING) {
            starts.push(seam.start);
            kept.extend([seam, seam.back()]);
        }
    }
    Some((kept, refused))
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

/// `seam` with its ends moved onto the floor a little inside its polygons,
/// when a walker `height` tall stands at both and walks from either to the
/// other.
fn grounded(mesh: &NavMesh, world: &CollisionWorld, seam: Seam, height: f32) -> Option<Seam> {
    let inside = |at: Vec3, polygon: u32| {
        let toward = (mesh.polygon_point(polygon)? - at).with_y(0.0);
        let mut p = at + toward.clamp_length_max(0.2);
        p.y = world.nearest_ground(p, MAX_GROUNDED_STEP, MAX_GROUNDED_STEP)?;
        world.support(p)?;
        let clear = world
            .clearance(p, height, 0.0)
            .is_none_or(|distance| distance >= 0.0);
        clear.then_some(p)
    };
    let (start, end) = (inside(seam.start, seam.from)?, inside(seam.end, seam.to)?);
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
