use super::{CollisionWorld, Liquid, liquids::SOLES};
use glam::{Vec2, Vec3};

/// How far past the surface a rising wet stroke may carry the origin in
/// one sample, in world units: inside one program frame at the fastest rise.
/// A stroke into a zone line goes as far past the water's edge.
const SURFACE_CROSSING: f64 = 0.05;

/// Which strokes may cross the water's surface into known air.
#[derive(Clone, Copy)]
enum Exit {
    None,
    Level,
    Any,
    /// Any stroke, of one program frame at most.
    Frame,
}

/// The local collision body's relationship to known water.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SwimDepth {
    /// The body is supported by water while its head is clear.
    Surface,
    /// The body's head is also inside the water region.
    Submerged,
}

/// What the local collision world knows of the body at its probe points.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LiquidContact {
    /// No usable geometry or position for the query.
    Unknown,
    /// No water or lava at the body's sampled points.
    Unmarked,
    /// Water at the feet, below the swimming threshold.
    Wading,
    /// Water at or above the swimming threshold.
    Swimming(SwimDepth),
    /// Lava at the feet.
    Lava,
}

/// What the ordinary collision capsule could do on one shoreline frame.
pub struct ShorelineStep {
    /// Swept feet position.
    pub feet: Vec3,
    /// The rise or descent struck a solid face.
    pub stop_vertical: bool,
    /// The feet reached ground while outside swimming water.
    pub supported: bool,
}

impl CollisionWorld {
    /// The native shoreline probe, with the dry region required to resolve.
    #[must_use]
    pub fn shoreline_ahead(&self, feet: Vec3, heading: Vec3, feet_offset: f32) -> bool {
        self.liquids.as_ref().is_some_and(|liquids| {
            let origin = feet + Vec3::Y * feet_offset;
            let ahead = origin + heading * feet_offset - Vec3::Y;
            liquids.region_known(ahead) && liquids.liquid_at(ahead).is_none()
        })
    }

    /// Sweep one frame of an already bounded shoreline impulse. Use separate
    /// axes so a wall can consume forward motion while a clear ascent continues.
    #[must_use]
    pub fn shoreline_step(
        &self,
        feet: Vec3,
        horizontal: Vec3,
        vertical: f32,
        height: f32,
    ) -> Option<ShorelineStep> {
        let liquids = self.liquids.as_ref()?;
        let sweep = |from: Vec3, delta: Vec3| -> Option<(Vec3, bool)> {
            if delta.length_squared() <= 1e-10 {
                return Some((from, false));
            }
            let (to, hit) = self.swim_sweep(from, delta, height)?;
            let soles = Vec3::Y * SOLES;
            let origin = self.swim_probe(height);
            (liquids.segment_known(from + origin, to + origin)
                && liquids.segment_known(from + soles, to + soles)
                && !liquids.passes_through(from + soles, to + soles, Liquid::Lava)
                && !liquids.passes_through(from + origin, to + origin, Liquid::Lava))
            .then_some((to, hit.is_some()))
        };
        let rise = Vec3::Y * vertical;
        let (feet, stop_vertical) = if vertical > 0.0 {
            let (raised, stop_vertical) = sweep(feet, rise)?;
            let (moved, _) = sweep(raised, horizontal)?;
            (moved, stop_vertical)
        } else {
            let (moved, _) = sweep(feet, horizontal)?;
            let (lowered, stop_vertical) = sweep(moved, rise)?;
            (lowered, stop_vertical)
        };
        let supported = vertical <= 0.0
            && !self.in_swimmable_water(feet, height)
            && self.ground(feet, 0.01, 0.15).is_some();
        Some(ShorelineStep {
            feet,
            stop_vertical,
            supported,
        })
    }

    /// Uses the admitted Titanium actor origin for wet movement. The
    /// program probes the transmitted origin at 0x489b0a and stores the
    /// body region through 0x47cae6. The offset is measured from our soles.
    #[must_use]
    pub fn with_swim_origin(mut self, offset: f32) -> Self {
        self.swim_origin = Some(offset);
        self
    }

    /// Whether this body's origin is in water or lava: the program's deep
    /// liquid, the origin's region byte +0xad of 5 or more (0x489b0a;
    /// reads R40 and R49-26). Wading feet with the origin dry are not.
    #[must_use]
    pub fn origin_in_liquid(&self, feet: Vec3, height: f32) -> bool {
        self.liquids
            .as_ref()
            .is_some_and(|liquids| liquids.liquid_at(feet + self.swim_probe(height)).is_some())
    }

    /// Which water set the liquid at the origin takes, where the program's
    /// motion step reads it (+0xad, R33): Normal with no liquid there.
    #[must_use]
    pub fn wet_kind(&self, feet: Vec3, height: f32) -> super::water::WetKind {
        self.liquids
            .as_ref()
            .map_or_else(super::water::WetKind::default, |liquids| {
                liquids.wet_kind_at(feet + self.swim_probe(height))
            })
    }

    pub(super) fn swim_probe(&self, height: f32) -> Vec3 {
        Vec3::Y * self.swim_origin.unwrap_or(height * 0.5)
    }

    /// Classifies the local collision body's sampled points. The
    /// separately resolved native head reference determines breath state.
    #[must_use]
    pub fn liquid_contact(&self, feet: Vec3, height: f32) -> LiquidContact {
        let Some(liquids) = &self.liquids else {
            return LiquidContact::Unknown;
        };
        if !feet.is_finite() || !height.is_finite() || height < 1.0 {
            return LiquidContact::Unknown;
        }
        let soles = feet + Vec3::Y * SOLES;
        let origin = feet + self.swim_probe(height);
        let head = feet + Vec3::Y * height;
        match (liquids.liquid_at(soles), liquids.liquid_at(origin)) {
            (Some(Liquid::Lava), _) => LiquidContact::Lava,
            (_, Some(Liquid::Water)) => match liquids.liquid_at(head) {
                Some(Liquid::Water) => LiquidContact::Swimming(SwimDepth::Submerged),
                _ if liquids.region_known(head) => LiquidContact::Swimming(SwimDepth::Surface),
                _ => LiquidContact::Unknown,
            },
            _ if !liquids.region_known(soles) || !liquids.region_known(origin) => {
                LiquidContact::Unknown
            }
            (Some(Liquid::Water), _) => LiquidContact::Wading,
            _ => LiquidContact::Unmarked,
        }
    }

    /// The collision body's water depth when both wet origin and head
    /// region resolve. This is independent of the native breath probe.
    #[must_use]
    pub fn swim_depth(&self, feet: Vec3, height: f32) -> Option<SwimDepth> {
        match self.liquid_contact(feet, height) {
            LiquidContact::Swimming(depth) => Some(depth),
            _ => None,
        }
    }

    /// Whether a local position can use swim strokes, including after a
    /// correction. A missing head sample does not change a known wet origin.
    #[must_use]
    pub fn in_swimmable_water(&self, feet: Vec3, height: f32) -> bool {
        feet.is_finite()
            && height.is_finite()
            && height >= 1.0
            && self.liquid_at(feet + self.swim_probe(height)) == Some(Liquid::Water)
            && self.liquid_at(feet + Vec3::Y * SOLES) != Some(Liquid::Lava)
    }

    /// Shortens an ordinary move to the first swimmable part of its path.
    /// The prefix test sees BSP leaves that an endpoint-only test could skip.
    pub(super) fn water_entry(&self, from: Vec3, to: Vec3, height: f32) -> Option<Vec3> {
        let water = self.liquids.as_ref()?;
        if self.in_swimmable_water(from, height) {
            return Some(from);
        }
        let probe = self.swim_probe(height);
        let crosses = |at| water.passes_through(from + probe, at + probe, Liquid::Water);
        if !crosses(to) {
            return None;
        }
        let (mut dry, mut wet) = (0.0, 1.0);
        for _ in 0..16 {
            let t = f32::midpoint(dry, wet);
            if crosses(from.lerp(to, t)) {
                wet = t;
            } else {
                dry = t;
            }
        }
        // The point on a BSP split itself can be neither region.
        [wet, (wet + 0.000_02).min(1.0), 1.0]
            .into_iter()
            .map(|t| from.lerp(to, t))
            .find(|&point| {
                self.in_swimmable_water(point, height)
                    && !water.passes_through(
                        from + Vec3::Y * SOLES,
                        point + Vec3::Y * SOLES,
                        Liquid::Lava,
                    )
                    && self
                        .clearance(point, height, 0.0)
                        .is_none_or(|distance| distance >= 0.0)
            })
    }

    /// Sweeps a bounded stroke from water. A collision can spend the rest of
    /// the stroke along the solid; surfacing can spend it horizontally.
    /// The result stays in water, reaches a supported bank, or crosses into
    /// known air while the soles remain continuously in water. That last
    /// case hands off to ordinary gravity on the next sample.
    #[must_use]
    pub fn swim_step(&self, feet: Vec3, delta: Vec3, height: f32) -> Vec3 {
        self.stroke(
            feet,
            delta,
            height,
            if delta.y == 0.0 {
                Exit::Level
            } else {
                Exit::None
            },
        )
    }

    /// Sweeps one sample of the program's wet step (0x4bfe0f). As
    /// [`Self::swim_step`], except that any stroke may cross into known air
    /// above the same water while the soles stay continuously wet, rising
    /// level or sinking: when the origin's region is dry the program's next step is
    /// ordinary falling (reads R33 and R41), which the caller carries on.
    #[must_use]
    pub fn wet_step(&self, feet: Vec3, delta: Vec3, height: f32) -> Vec3 {
        self.stroke(feet, delta, height, Exit::Any)
    }

    /// One sample's wet step in the program's own frames. The program meets
    /// solids once a frame, and its answer to a touch at the start of a move
    /// is a push off the solid as long as the rest of that move
    /// ([`Self::body_segment`]): a whole sample taken as one move pushes a
    /// swimmer several frames' travel back from a bank it swims at. The
    /// parts end where the origin leaves the water, as the program's wet set
    /// does, and the one that takes it out keeps its whole travel. A swimmer
    /// without the program's body takes the sample whole.
    #[must_use]
    pub fn wet_sample(&self, feet: Vec3, delta: Vec3, seconds: f32, height: f32) -> Vec3 {
        let frames = seconds / super::water::WET_FRAME_SECONDS;
        if self.body.coupled().is_none() || !frames.is_finite() || frames <= 0.0 {
            return self.wet_step(feet, delta, height);
        }
        let mut at = feet;
        let mut left = frames;
        while left > 1e-3 && self.in_swimmable_water(at, height) {
            let part = left.min(1.0);
            at = self.stroke(at, delta * (part / frames), height, Exit::Frame);
            left -= part;
        }
        at
    }

    /// The supported query used by independent replay. Unknown sweeps are not
    /// certified as blocked movement; the ordinary API retains its old fallback.
    pub(super) fn wet_step_checked(
        &self,
        feet: Vec3,
        delta: Vec3,
        height: f32,
    ) -> Result<Vec3, ()> {
        self.stroke_query(feet, delta, height, Exit::Any, true)
            .map_err(|_| ())
    }

    /// First conservative sweep plus ordinary water-gap clipping, without
    /// projecting gravity along a solid slope into unearned horizontal travel.
    pub(super) fn wet_vertical_step_checked(
        &self,
        feet: Vec3,
        delta: Vec3,
        height: f32,
    ) -> Result<Vec3, ()> {
        self.stroke_query(feet, delta, height, Exit::Any, false)
            .map_err(|_| ())
    }

    fn stroke(&self, feet: Vec3, delta: Vec3, height: f32, level: Exit) -> Vec3 {
        match self.stroke_query(feet, delta, height, level, true) {
            Ok(position) | Err(position) => position,
        }
    }

    // The error retains the exact conservative endpoint the legacy API used
    // before an unsupported first or second sweep. It is not replay evidence.
    fn stroke_query(
        &self,
        feet: Vec3,
        delta: Vec3,
        height: f32,
        level: Exit,
        slide: bool,
    ) -> Result<Vec3, Vec3> {
        if !self.in_swimmable_water(feet, height) || !delta.is_finite() {
            return Err(feet);
        }
        if delta.length_squared() <= 1e-10 {
            return Ok(feet);
        }
        if self.body.coupled().is_some() {
            return self.body_stroke(feet, delta, height, level, slide);
        }
        let (contact, normal) = self.swim_sweep(feet, delta, height).ok_or(feet)?;
        let position = self.limit_swim(feet, contact, height, level);
        if !slide || !self.in_swimmable_water(position, height) {
            return Ok(position);
        }
        let remaining = delta - (position - feet);
        let slide = if position.distance_squared(contact) > 1e-10 {
            Vec3::new(remaining.x, 0.0, remaining.z)
        } else if let Some(normal) = normal {
            remaining - normal * remaining.dot(normal)
        } else {
            return Ok(position);
        };
        // A stroke's slide redirects what the stroke had left; it never adds
        // ground travel. Projected along a slope, a blocked downward share
        // would otherwise come out as sideways speed the stroke never had,
        // past the swimmer's horizontal cap. A body with no ground travel of
        // its own, only sinking, still slides down the slope it settles on.
        let left = Vec2::new(remaining.x, remaining.z).length();
        let across = Vec2::new(slide.x, slide.z).length();
        // Scale the whole slide, so it stays along the surface it follows.
        let slide = if left > 1e-6 && across > left {
            slide * (left / across)
        } else {
            slide
        };
        if slide.length_squared() <= 1e-10 {
            return Ok(position);
        }
        let (end, _) = self.swim_sweep(position, slide, height).ok_or(position)?;
        Ok(self.limit_swim(position, end, height, level))
    }

    /// The stroke of the program's own body. It is the one that walks and
    /// falls, without its lift while the origin is wet (0x489a32), and it
    /// meets solids by the same move (0x48acef) and floor clamp: a swimmer
    /// that leaves the water beside a bank is already the body's width off
    /// it, so the bank doesn't push it back in.
    fn body_stroke(
        &self,
        feet: Vec3,
        delta: Vec3,
        height: f32,
        level: Exit,
        slide: bool,
    ) -> Result<Vec3, Vec3> {
        let view = self.body_at_region(feet).ok_or(feet)?;
        let contact = if slide {
            view.body_segment(feet, delta, height)
        } else {
            view.body_stop(feet, delta, height)
        };
        let contact = contact.and_then(|at| view.body_on_floor(at)).ok_or(feet)?;
        let position = self.limit_swim(feet, contact, height, level);
        // The water's edge took the rise or the sink; the rest goes level.
        let rest = (contact - position).with_y(0.0);
        if !slide || rest.length_squared() <= 1e-10 || !self.in_swimmable_water(position, height) {
            return Ok(position);
        }
        let end = view
            .body_segment(position, rest, height)
            .and_then(|at| view.body_on_floor(at))
            .ok_or(position)?;
        Ok(self.limit_swim(position, end, height, level))
    }

    /// Whether the swimmer's body can move by `delta` and meet nothing.
    pub(super) fn swim_clear(
        &self,
        from: Vec3,
        delta: Vec3,
        height: f32,
    ) -> Result<bool, parry3d::query::Unsupported> {
        if self.body.coupled().is_some() {
            let view = self
                .body_at_region(from)
                .ok_or(parry3d::query::Unsupported)?;
            return Ok(view
                .sweep_for(from, delta, height, super::SweepPurpose::Walking)?
                .is_none());
        }
        Ok(self.flight_sweep(from, delta, height)?.is_none())
    }

    pub(super) fn swim_sweep(
        &self,
        from: Vec3,
        delta: Vec3,
        height: f32,
    ) -> Option<(Vec3, Option<Vec3>)> {
        match self.flight_sweep(from, delta, height).ok()? {
            None => Some((from + delta, None)),
            Some(hit) => {
                let fraction = (hit.time_of_impact - 0.005 / delta.length()).clamp(0.0, 1.0);
                let normal = Vec3::new(hit.normal1.x, hit.normal1.y, hit.normal1.z);
                Some((from + delta * fraction, Some(normal)))
            }
        }
    }

    /// Clips before the first break in water or lava, even if the stroke
    /// would end in water. A bank hands off at the water boundary.
    fn limit_swim(&self, from: Vec3, to: Vec3, height: f32, level: Exit) -> Vec3 {
        let Some(liquids) = &self.liquids else {
            return from;
        };
        let soles = Vec3::Y * SOLES;
        let lava = |at| liquids.passes_through(from + soles, at + soles, Liquid::Lava);
        let probe = self.swim_probe(height);
        // The native frame integrates from the previous region, resolves
        // collision, then refreshes the origin's region (Titanium 0x445243,
        // 0x48ba76, 0x489b0a). Known air above the same water can therefore
        // take ordinary gravity next frame. The kinematic stroke keeps a
        // conservative subset, a level stroke only; the wet step crosses
        // in any direction. Both need continuously wet soles, never a dry
        // gap or unknown medium. No surface height is invented.
        let exits = match level {
            Exit::None => false,
            Exit::Level => to.y - from.y == 0.0,
            Exit::Any | Exit::Frame => true,
        };
        let surfaces = |at: Vec3| {
            liquids.water_surface_exit(from + probe, at + probe)
                && liquids.liquid_at(from + soles) == Some(Liquid::Water)
                && liquids.liquid_at(at + soles) == Some(Liquid::Water)
                && liquids.water_surface_exit(at + soles, at + probe)
                && liquids
                    .first_outside(from + soles, at + soles, Liquid::Water)
                    .is_none()
        };
        let at = |fraction| from.as_dvec3().lerp(to.as_dvec3(), fraction).as_vec3();
        let gap = liquids.first_outside(from + probe, to + probe, Liquid::Water);
        // A rising wet stroke stops just past the surface: the program moves
        // a frame's worth (about half a unit at the fastest rise) before its
        // next step finds the origin dry and falls (0x4bfe0f; reads R33 and
        // R41). A sample spans several frames, so the stroke goes no further
        // than the program's first dry frame starts from, and the caller's
        // fall carries the velocity on. A stroke of one frame is that frame,
        // and a hop's rises 0.7 units, so it goes the whole way.
        let crossing = gap.as_ref().and_then(|gap| {
            let length = f64::from(from.distance(to));
            (matches!(level, Exit::Any) && to.y > from.y && length > 0.0 && !gap.is_empty())
                .then(|| at((gap.start + SURFACE_CROSSING / length).min(1.0)))
                .filter(|&past| surfaces(past))
        });
        if exits && surfaces(to) {
            return crossing.unwrap_or(to);
        }
        let to = if let Some(gap) = gap {
            if gap.is_empty() {
                return from;
            }
            let edge = at(gap.start);
            // A zone line may mark no water of its own. The program swims
            // into any region (0x445243), so the stroke goes into the line,
            // from where the crossing is asked for.
            let past = at((gap.start + SURFACE_CROSSING / f64::from(from.distance(to))).min(1.0));
            if let Some(line) = liquids.line_entry(from + probe, past + probe)
                && !lava(line - probe)
            {
                return line - probe;
            }
            let horizontal = (to.x - from.x).hypot(to.z - from.z);
            if horizontal > 1e-5
                && self.ground(edge, 0.01, 0.15).is_some()
                && let Some(shore) = self.shore_point(at, &gap, height)
                && !lava(shore)
            {
                return shore;
            }
            if let Some(past) = crossing {
                return past;
            }
            // Out by the water's side, as into a dry shaft beside it, or over
            // a dry gap into more. The program moves by the region its frame
            // began in, whatever the one it ends in (0x445243, 0x48ba76).
            if matches!(level, Exit::Frame)
                && liquids.segment_known(from + probe, to + probe)
                && !liquids.passes_through(from + probe, to + probe, Liquid::Lava)
                && !lava(to)
            {
                return to;
            }
            edge
        } else if self.in_swimmable_water(to, height) && !lava(to) {
            return to;
        } else {
            to
        };
        // Interpolation back to f32 can round the edge onto the far side
        // of a very thin gap. Validate the actual proposed point as well.
        let clear = |point| {
            self.in_swimmable_water(point, height)
                && !lava(point)
                && liquids
                    .first_outside(from + probe, point + probe, Liquid::Water)
                    .is_none()
        };
        if clear(to) {
            return to;
        }
        let (mut safe, mut blocked) = (0.0, 1.0);
        for _ in 0..16 {
            let t = f32::midpoint(safe, blocked);
            let point = from.lerp(to, t);
            if clear(point) {
                safe = t;
            } else {
                blocked = t;
            }
        }
        from.lerp(to, safe)
    }

    /// Finds the nearest representable position on the bank's side of the
    /// split. Leave the remainder of the dry path to ordinary movement.
    fn shore_point(
        &self,
        at: impl Fn(f64) -> Vec3,
        gap: &std::ops::Range<f64>,
        height: f32,
    ) -> Option<Vec3> {
        let (mut wet, mut dry) = (gap.start, f64::midpoint(gap.start, gap.end));
        let edge = at(wet);
        let wade_or_walk = |point| {
            matches!(
                self.liquid_contact(point, height),
                LiquidContact::Wading | LiquidContact::Unmarked
            )
        };
        if wade_or_walk(edge) {
            return Some(edge);
        }
        if !wade_or_walk(at(dry)) {
            return None;
        }
        for _ in 0..32 {
            let middle = f64::midpoint(wet, dry);
            if wade_or_walk(at(middle)) {
                dry = middle;
            } else {
                wet = middle;
            }
        }
        let shore = at(dry);
        self.ground(shore, 0.01, 0.15).is_some().then_some(shore)
    }
}

#[cfg(test)]
mod tests;
