//! The zone's teleporter pads and lifts as links between the mesh's polygons,
//! for one search.
use super::{NavMesh, route::GroundLink};
use crate::movement::{CollisionWorld, Lifts, PadLink, Passage};
use glam::Vec3;
use std::collections::BTreeMap;

/// The entrances kept for each way a pad joins two islands: a pad's floor can
/// be many small triangles, and a few of its points stand for it.
const PER_WAY: usize = 4;

impl NavMesh {
    /// The islands a walk from polygon `from` reaches on foot, by `pads` and
    /// by `lifts`, its own first. No door or drop is counted.
    #[must_use]
    pub fn islands_carried(&self, from: u32, pads: &[PadLink], lifts: &Lifts) -> Vec<u32> {
        let ways = self.carries(pads, lifts);
        let mut reached = vec![self.island_of(from)];
        let mut next = 0;
        while let Some(&at) = reached.get(next) {
            next += 1;
            for &(start, end) in &ways {
                if start == at && !reached.contains(&end) {
                    reached.push(end);
                }
            }
        }
        reached
    }

    /// The islands that `pads` and `lifts` lead from and to.
    fn carries(&self, pads: &[PadLink], lifts: &Lifts) -> Vec<(u32, u32)> {
        let island = |at| self.locate(at).map(|(polygon, _)| self.island_of(polygon));
        pads.iter()
            .map(|pad| (pad.entrance, pad.landing))
            .chain(lifts.rides().map(|lift| (lift.wait, lift.leave)))
            .filter_map(|(start, end)| Some((island(start)?, island(end)?)))
            .collect()
    }

    /// The islands that anything but a floor or a ledge leads from and to: the
    /// doors of `world`, for somebody `height` tall, `pads` and `lifts`. Every
    /// door is walked through, so this takes long where there are many.
    #[must_use]
    pub fn joins(
        &self,
        world: &CollisionWorld,
        height: f32,
        pads: &[PadLink],
        lifts: &Lifts,
    ) -> Vec<(u32, u32)> {
        let doors: Vec<u8> = world.door_bounds().iter().map(|door| door.0).collect();
        let mut joins = self.carries(pads, lifts);
        joins.extend(
            super::doors::links(self, world, &doors, height)
                .iter()
                .map(|link| (self.island_of(link.from), self.island_of(link.to))),
        );
        joins
    }

    /// Whether anybody can come onto polygon `on` from the `reached` islands or
    /// out of the water of `world`: over ledges, by the zone's `joins` (see
    /// [`joins`](Self::joins), asked for only if ledges don't do), or where a
    /// swimmer `height` tall gets out. The floor in a hollow trunk is closed to
    /// all, and so are roofs that only other roofs lead to.
    #[must_use]
    pub fn opens_to<'a>(
        &self,
        on: u32,
        reached: &[u32],
        joins: impl FnOnce() -> &'a [(u32, u32)],
        world: &CollisionWorld,
        height: f32,
    ) -> bool {
        let open = |from: &[u32]| {
            let mut round = self.outline.iter();
            from.iter().any(|island| reached.contains(island))
                || world.liquids.is_some()
                    && round.any(|edge| {
                        from.contains(&self.island_of(edge.polygon))
                            && super::water::comes_out(self, world, height, edge)
                    })
        };
        open(&self.leading_to(on, &[])) || open(&self.leading_to(on, joins()))
    }

    /// The islands that lead to polygon `on` over ledges and by `joins`, its own
    /// first.
    fn leading_to(&self, on: u32, joins: &[(u32, u32)]) -> Vec<u32> {
        let mut from = vec![self.island_of(on)];
        let mut next = 0;
        while let Some(&at) = from.get(next) {
            next += 1;
            let over = (0..).zip(&self.ledges_to);
            let ways = over
                .filter(|(_, ways)| ways.iter().any(|way| way.0 == at))
                .map(|(start, _)| start)
                .chain(joins.iter().filter(|join| join.1 == at).map(|join| join.0));
            for start in ways {
                if !from.contains(&start) {
                    from.push(start);
                }
            }
        }
        from
    }
}

/// A link for each ride on a lift. Every point of one was walked where it was
/// made, with the lift standing at each end.
pub(super) fn rides(mesh: &NavMesh, lifts: &Lifts) -> impl Iterator<Item = GroundLink> {
    lifts.rides().filter_map(|lift| {
        Some(GroundLink {
            passage: Some(Passage::Ride(lift.to())),
            from: mesh.locate(lift.wait)?.0,
            to: mesh.locate(lift.leave)?.0,
            start: lift.wait,
            end: lift.leave,
        })
    })
}

/// A link for each pad entrance the walker can stand at, from its polygon to
/// the one the pad lands on. Both ends lie on the mesh, so neither is a floor
/// the bake refused: lava, deep water or a slope too steep to stand on.
pub(super) fn links(
    mesh: &NavMesh,
    world: &CollisionWorld,
    pads: &[PadLink],
    height: f32,
) -> Vec<GroundLink> {
    let mut ways: BTreeMap<(u32, u32), Vec<GroundLink>> = BTreeMap::new();
    for pad in pads {
        let stands = world.support(pad.entrance).is_some()
            && world
                .clearance(pad.entrance, height, 0.0)
                .is_none_or(|distance| distance >= 0.0);
        let (Some((from, _)), Some((to, _))) =
            (mesh.locate(pad.entrance), mesh.locate(pad.landing))
        else {
            continue;
        };
        if stands {
            ways.entry((mesh.island_of(from), to))
                .or_default()
                .push(GroundLink {
                    passage: Some(Passage::Pad),
                    from,
                    to,
                    start: pad.entrance,
                    end: pad.landing,
                });
        }
    }
    ways.into_values()
        .flat_map(|mut links| {
            // The pad's middle first: its edges are where a wall stands.
            let (sum, count) = links.iter().fold((Vec3::ZERO, 0.0), |(sum, count), link| {
                (sum + link.start, count + 1.0)
            });
            let middle = sum / count;
            links.sort_by(|a, b| {
                let near = |link: &GroundLink| link.start.distance_squared(middle);
                near(a).total_cmp(&near(b)).then(a.from.cmp(&b.from))
            });
            links.truncate(PER_WAY);
            links
        })
        .collect()
}
