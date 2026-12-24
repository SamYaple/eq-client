//! Bounded body contact response, separate from floor and movement authority.
use super::{
    CollisionWorld, HeadroomProbe, LavaContact, LiquidGuard, Obstacle, Support, SweepPurpose, Vec3,
};

#[derive(Clone, Copy)]
pub(super) struct Hit {
    pub fraction: f32,
    pub outward: Vec3,
    pub ladder: bool,
}

fn unit(vector: Vec3) -> Option<Vec3> {
    // EQGraphicsDX9.dll 0x10036d60-0x10036dc9.
    let length = vector.length();
    (length.is_finite() && length >= f32::EPSILON).then(|| vector / length)
}

fn tangent(delta: Vec3, hit: Hit) -> Option<Vec3> {
    // EQGraphicsDX9.dll 0x1018f6d0-0x1018f88a.
    let direction = unit(delta)?;
    let normal = unit(hit.outward)?;
    let projected = unit(direction - normal * normal.dot(direction))?;
    let remaining =
        (projected.dot(direction).abs() * delta.length() * (1.0 - hit.fraction)).max(0.0001);
    let biased = unit(projected + normal * 0.01)?;
    // EQGraphicsDX9.dll 0x1018f80d-0x1018f85e: equality skips this branch.
    let adjusted = if hit.fraction < 0.001 {
        unit(biased - direction)?
    } else {
        biased
    };
    Some(adjusted * remaining)
}

pub(super) fn reached(from: Vec3, delta: Vec3, fraction: f32) -> Vec3 {
    // EQGraphicsDX9.dll 0x1018f600-0x1018f6ca. This distance retreat is not
    // an expansion of the shape or a friction factor.
    let length = delta.length();
    let traveled = (length * fraction - 0.001).max(0.0);
    from + delta * (traveled / length)
}

fn resolve(
    from: Vec3,
    delta: Vec3,
    mut cast: impl FnMut(Vec3, Vec3) -> Result<Option<Hit>, ()>,
) -> Option<Vec3> {
    if !from.is_finite() || !delta.is_finite() || !delta.length_squared().is_finite() {
        return None;
    }
    if delta.length_squared() == 0.0 {
        return Some(from);
    }
    let Some(first) = cast(from, delta).ok()? else {
        return Some(reached(from, delta, 1.0));
    };
    let contact = reached(from, delta, first.fraction);
    let Some(remainder) = tangent(delta, first) else {
        return Some(contact);
    };
    let retry = contact + remainder - from;
    if retry.length_squared() == 0.0 {
        return Some(from);
    }
    // eqgame.exe 0x48b0ce-0x48b141. One retry, from the original start.
    let Some(second) = cast(from, retry).ok()? else {
        return Some(reached(from, retry, 1.0));
    };
    let held = reached(from, retry, second.fraction);
    // The program ends its step here. In a corner that is where it began, and
    // a body that is pushed into one could neither jump nor fall. What is left
    // goes on along both faces. Labelled departure `slides-on-in-corners`.
    let left = retry * (1.0 - second.fraction);
    let met = [unit(first.outward)?, unit(second.outward)?];
    let mut rest = along(left, &met);
    if rest.length() < 0.001 {
        return Some(held);
    }
    // Off each face by a hair, as the program's own slide is: turned, not
    // lengthened (EQGraphicsDX9.dll 0x1018f6d0-0x1018f88a).
    let length = rest.length();
    rest = unit(rest + (met[0] + met[1]) * 0.01 * length)? * length;
    let fraction = cast(held, rest).ok()?.map_or(1.0, |hit| hit.fraction);
    Some(reached(held, rest, fraction))
}

/// The most of `delta` that goes into none of the faces `met`: along one of
/// them, or along the crease between two.
pub(super) fn along(delta: Vec3, met: &[Vec3]) -> Vec3 {
    let free = |way: &Vec3| {
        met.iter()
            .all(|face| way.dot(*face) >= -1e-4 * way.length())
    };
    let one = met.iter().map(|face| delta - *face * delta.dot(*face));
    let two = met.iter().enumerate().flat_map(|(index, a)| {
        met[..index].iter().map(|b| {
            let crease = a.cross(*b).normalize_or_zero();
            crease * delta.dot(crease)
        })
    });
    one.chain(two)
        .filter(free)
        .max_by(|a, b| a.length().total_cmp(&b.length()))
        .unwrap_or(Vec3::ZERO)
}

#[derive(Clone, Copy)]
pub(super) struct Room {
    probe: HeadroomProbe,
    need: f32,
    margin: f32,
    standing_lift: f32,
    ducked: bool,
    region: RegionBasis,
}
#[derive(Clone, Copy)]
enum RegionBasis {
    Fixed,
    Current,
}

#[derive(Clone, Copy)]
pub(super) struct ResolvedMove {
    pub headroom: Option<BodyRoomRefusal>,
    pub position: Vec3,
    pub floor: Option<f32>,
    pub refreshed: bool,
    pub refused: bool,
    /// Whether the body met a ladder on its way.
    pub ladder: bool,
}

/// The actual post-contact room refusal, before any floor-cache publication.
#[derive(Clone, Copy, Debug)]
pub struct BodyRoomRefusal {
    /// Unaccepted feet candidate, not the stopped output position.
    pub candidate: Vec3,
    /// Probe at the native still-raised origin.
    pub hit: super::HeadroomHit,
}

impl CollisionWorld {
    /// Enable the coupled body response only with separately resolved room
    /// dimensions. Geometry-only sphere views do not select this mover.
    #[must_use]
    pub fn with_body_room(mut self, probe: HeadroomProbe, need: f32, margin: f32) -> Self {
        let room = (probe.valid()
            && need.is_finite()
            && need > 0.0
            && margin.is_finite()
            && margin >= 0.0)
            .then_some(Room {
                probe,
                need,
                margin,
                standing_lift: self.body.sphere().map_or(0.0, super::BodySphere::lift),
                ducked: false,
                region: RegionBasis::Fixed,
            });
        self.body.set_room(room);
        self
    }

    /// Require the immutable native region provider at every actual segment
    /// start. The explicit standing lift is not derived from a wet/ducked zero.
    #[must_use]
    pub fn with_body_regions(mut self, standing_lift: f32, ducked: bool) -> Self {
        if !standing_lift.is_finite() || standing_lift < 0.0 {
            self.body.set_room(None);
            return self;
        }
        if let Some(room) = self.body.room_mut() {
            room.standing_lift = standing_lift;
            room.ducked = ducked;
            room.region = RegionBasis::Current;
        }
        self
    }

    /// The zone's regions for the body's region read at each segment start,
    /// used where the world has no liquids: a zone that marks no water or
    /// lava keeps none, and its body still needs its region's kind. Nothing
    /// else reads this provider, so the zone stays without liquids.
    #[must_use]
    pub fn with_body_region_source(mut self, regions: impl super::Liquids + 'static) -> Self {
        self.body_regions = Some(std::sync::Arc::new(regions));
        self
    }

    /// Known candidate-probe dimensions on the complete body view.
    #[must_use]
    pub fn body_probe(&self) -> Option<HeadroomProbe> {
        self.body.room().map(|room| room.probe)
    }

    /// The named posture's explicit lift basis. This does not classify a point
    /// or grant posture/movement; actual segment starts still refresh regions.
    #[must_use]
    pub fn body_lift(&self, ducked: bool) -> Option<f32> {
        self.body
            .room()
            .map(|room| if ducked { 0.0 } else { room.standing_lift })
    }

    /// A deliberate posture trial preserves width and native standing basis.
    #[must_use]
    pub fn with_body_posture(mut self, ducked: bool) -> Self {
        if let Some((body, mut room)) = self.body.coupled() {
            room.ducked = ducked;
            room.need = if ducked {
                body.origin_height() + 1.0
            } else {
                2.0 * body.origin_height()
            };
            self.body.set_room(Some(room));
            self.body.set_sphere(super::BodySphere::new(
                body.radius(),
                body.origin_height(),
                if ducked { 0.0 } else { room.standing_lift },
            ));
        }
        self
    }

    /// This view with the body's lift taken for the region its origin is in:
    /// none in a liquid, the standing lift out of it (eqgame.exe 0x489a32).
    /// Nothing without the program's body or its region.
    pub(super) fn body_at_region(&self, feet: Vec3) -> Option<Self> {
        let (body, room) = self.body.coupled()?;
        let mut view = self.clone();
        if matches!(room.region, RegionBasis::Current) {
            let origin = feet + Vec3::Y * body.origin_height();
            // A zone that marks no liquid still has regions: its provider
            // answers only this read.
            let Some(kind) = self
                .liquids
                .as_ref()
                .or(self.body_regions.as_ref())
                .and_then(|provider| provider.body_region(origin))
            else {
                self.observe_unknown();
                return None;
            };
            view.body.set_sphere(super::BodySphere::new(
                body.radius(),
                body.origin_height(),
                if room.ducked || kind >= 5 {
                    0.0
                } else {
                    room.standing_lift
                },
            ));
            view.body.set_room(Some(Room {
                region: RegionBasis::Fixed,
                ..room
            }));
        }
        Some(view)
    }

    pub(super) fn sphere_stride(
        &self,
        feet: Vec3,
        delta: Vec3,
        height: f32,
        support: Support,
        liquids: LiquidGuard,
        guarded: bool,
    ) -> Result<Vec3, LavaContact> {
        self.body_move(feet, delta, height, support, liquids, guarded)
            .map(|moved| moved.position)
    }

    pub(super) fn body_move(
        &self,
        feet: Vec3,
        delta: Vec3,
        height: f32,
        support: Support,
        liquids: LiquidGuard,
        guarded: bool,
    ) -> Result<ResolvedMove, LavaContact> {
        let stopped = ResolvedMove {
            headroom: None,
            position: feet,
            floor: None,
            refreshed: false,
            refused: true,
            ladder: false,
        };
        let Some((body, room)) = self.body.coupled() else {
            return Ok(stopped);
        };

        if matches!(room.region, RegionBasis::Current) {
            let Some(view) = self.body_at_region(feet) else {
                return Ok(stopped);
            };
            return view.body_move(feet, delta, height, support, liquids, guarded);
        }
        let Some((candidate, ladder)) = self.body_segment_on(feet, delta, height) else {
            return Ok(stopped);
        };
        let origin = candidate + Vec3::Y * body.origin_height();
        // eqgame.exe 0x48bbef, 0x48bcf3, 0x48bd26-0x48be5a.
        // Resolve body first, then this candidate's floor and room. No floor
        // selected before the sweep can manufacture an elevated clear segment.
        // eqgame.exe 0x48b1a8-0x48b1b7 checks the returned raised point;
        // 0x48b390-0x48b3b8 removes L only after acceptance.
        let bounds = self.probe_headroom(origin + Vec3::Y * body.lift(), room.probe);
        if !room.probe.fits(bounds, room.need, room.margin) {
            return Ok(ResolvedMove {
                headroom: Some(BodyRoomRefusal {
                    candidate,
                    hit: super::HeadroomHit {
                        origin: origin + Vec3::Y * body.lift(),
                        bounds,
                    },
                }),
                ..stopped
            });
        }
        // eqgame.exe 0x48b2b3 ->0x48bb7b ->0x48a6f2 ->0x48a6bf(0).
        // The ordinary cache refresh still sees this resolved RAISED point.
        // Physics consumes it on its next step, not as an immediate floor snap.
        let Ok(floor) = self.floor_with_room(candidate, body.lift()) else {
            return Ok(stopped);
        };
        let under = self.body_support(candidate, floor);
        if self.jams(candidate, floor, room.margin) {
            return Ok(stopped);
        }
        let target = match (support, under) {
            // This host's explicit supported-route query remains a planning
            // policy. Ordinary physics below uses its own previous floor cache.
            (Support::Required, None) => return Ok(stopped),
            (Support::Required, Some(floor)) => {
                if feet.y - floor > super::MAX_GROUNDED_STEP {
                    return Ok(stopped);
                }
                candidate.with_y(floor)
            }
            _ => candidate,
        };
        if guarded && !self.clear(feet, target, height, liquids) {
            return Err(LavaContact);
        }
        let position = if liquids == LiquidGuard::Lava {
            self.water_entry(feet, target, height).unwrap_or(target)
        } else {
            target
        };
        Ok(ResolvedMove {
            headroom: None,
            position,
            floor,
            // A host liquid-entry prefix did not reach the candidate whose
            // floor was queried. Never attach that cache to another position.
            refreshed: position == target,
            refused: false,
            ladder,
        })
    }

    /// Resolve one segment with the known C1 sphere and one contact retry.
    /// None means unavailable input/query, not a clear path or movement grant.
    /// Floor, headroom, liquid and session acceptance remain the caller's job.
    #[must_use]
    pub fn body_segment(&self, feet: Vec3, delta: Vec3, height: f32) -> Option<Vec3> {
        self.body_segment_on(feet, delta, height)
            .map(|(end, _)| end)
    }

    /// [`Self::body_segment`], and whether it met a ladder.
    fn body_segment_on(&self, feet: Vec3, delta: Vec3, height: f32) -> Option<(Vec3, bool)> {
        self.body.sphere()?;
        if !height.is_finite() || height < 1.0 {
            return None;
        }
        let ladder = std::cell::Cell::new(false);
        let cast = |from, step| {
            self.labelled_sweep_for(from, step, height, SweepPurpose::Walking)
                .map(|met| {
                    met.map(|(obstacle, hit)| {
                        let touched = obstacle == Obstacle::Ladder;
                        ladder.set(ladder.get() || touched);
                        Hit {
                            ladder: touched,
                            fraction: hit.time_of_impact,
                            outward: Vec3::from_array(hit.normal2.to_array()),
                        }
                    })
                })
                .map_err(|_| ())
        };
        let end = resolve(feet, delta, cast)?;
        if ladder.get() {
            return Some((super::ladder::climb(feet, delta, cast)?, true));
        }
        Some((end, false))
    }

    /// Resolves one segment that stops at its first contact, with no retry
    /// along it: a body that only sinks or rises earns no travel across.
    pub(super) fn body_stop(&self, feet: Vec3, delta: Vec3, height: f32) -> Option<Vec3> {
        self.body.sphere()?;
        let hit = self
            .sweep_for(feet, delta, height, SweepPurpose::Walking)
            .ok()?;
        Some(hit.map_or(feet + delta, |hit| reached(feet, delta, hit.time_of_impact)))
    }

    /// The floor that the next step stands the body on: the one under its
    /// origin raised by `lift`. Where a door leaves no room for the rise to
    /// it, that is the floor at its feet, if there is one: the body would jam
    /// between the two, and no step from there gets it out. Labelled departure
    /// `no-jam-under-doors`: the program's ceiling probe skips doors (eqgame.exe
    /// 0x42d123, 0x42cf5c), so by the read it rises into them.
    pub(super) fn floor_with_room(
        &self,
        feet: Vec3,
        lift: f32,
    ) -> Result<Option<f32>, parry3d::query::Unsupported> {
        let Some((body, room)) = self.body.coupled() else {
            return Err(parry3d::query::Unsupported);
        };
        let stand = body.origin_height();
        let floor = self.body_floor_result(feet + Vec3::Y * (stand + lift), stand)?;
        if !self.jams(feet, floor, room.margin) {
            return Ok(floor);
        }
        let low = self.body_floor_result(feet + Vec3::Y * room.margin, stand)?;
        Ok(low.filter(|low| feet.y - low <= room.margin).or(floor))
    }

    /// Whether a door overhead, a lift or a hung platform with them, keeps
    /// these feet from this floor over them. The zone's own ceilings are the
    /// room check's: it lets the body rise past a stair that leans over it.
    fn jams(&self, feet: Vec3, floor: Option<f32>, margin: f32) -> bool {
        let rise = floor.map_or(0.0, |floor| floor - feet.y);
        let up = Vec3::Y * rise;
        // The body is its sphere here, whatever height it has.
        rise > margin
            && self
                .sweep_for(feet, up, 1.0, SweepPurpose::Doors)
                .is_ok_and(|hit| {
                    hit.is_some_and(|hit| {
                        reached(feet, up, hit.time_of_impact).y + margin < feet.y + rise
                    })
                })
    }

    /// Feet raised to the floor under the body's origin where they are below
    /// it: the program's floor clamp (eqgame.exe 0x48b6c5), which keeps the
    /// part of the body under its sphere off the ground.
    pub(super) fn body_on_floor(&self, feet: Vec3) -> Option<Vec3> {
        let stand = self.body.sphere()?.origin_height();
        let floor = self.body_floor_result(feet + Vec3::Y * stand, stand).ok()?;
        Some(floor.map_or(feet, |floor| feet.with_y(feet.y.max(floor))))
    }

    /// Actual downward sphere contact at a resolved candidate actor origin.
    /// A clear cast supplies no support; the native low sentinel is not a floor.
    #[must_use]
    pub fn body_candidate_floor(&self, origin: Vec3, stand: f32) -> Option<f32> {
        self.body_floor_result(origin, stand).ok().flatten()
    }

    pub(super) fn body_floor_result(
        &self,
        origin: Vec3,
        stand: f32,
    ) -> Result<Option<f32>, parry3d::query::Unsupported> {
        if !origin.is_finite() || !stand.is_finite() || stand < 0.0 {
            self.observe_unknown();
            return Err(parry3d::query::Unsupported);
        }
        // eqgame.exe 0x48a134-0x48a15e, 0x48a279-0x48a2c7.
        let radius = if stand == 0.0 { 0.1 } else { stand * 0.1 };
        let mut floor: Option<f32> = None;
        for surface in self.floor_meshes() {
            // EQGraphicsDX9.dll 0x1018f600-0x1018f6ca.
            let bottom = super::headroom::sphere_floor(surface, origin, radius, 0.001);
            self.observe_sweep(&Ok(bottom));
            if let Some(bottom) = bottom {
                floor = Some(floor.map_or(bottom, |old| old.max(bottom)));
            }
        }
        self.observe_support(floor.is_some());
        Ok(floor.map(|floor| floor + 0.001))
    }
}

#[cfg(test)]
mod tests;
