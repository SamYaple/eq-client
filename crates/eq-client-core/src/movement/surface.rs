//! Clear surface motion on the existing water clock. No movement grant.
use super::{
    CollisionWorld, SurfaceRegion,
    water::{WetCoefficients, WetFrameMedium, WetInput, WetVelocity},
};
use glam::Vec3;
use std::sync::Arc;

/// Why an entire surface trial keeps today's ordinary path.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SurfaceDecline {
    /// No actual frame phase, or no known initial frame boundary.
    Phase,
    /// Unknown/mutable regions, zone line or another water kind.
    Region,
    /// Collision snapshot, body or calibration changed.
    Context,
    /// Input/time is outside the calibrated ordinary-stroke scope.
    Input,
    /// The body stands on dry ground, or a physical piece could not be
    /// established. Without the program's body, any touch.
    Contact,
    /// Without the program's body, a piece the capsule's owner shortened.
    Shortened,
    /// A numerical tail has no adjacent same-frame predecessor.
    Tail,
    /// More pieces than a bounded ordinary sample can contain.
    Bound,
}

/// Native ordinary stroke selected by the renderer's eligibility checks.
#[derive(Clone, Copy, Debug)]
pub struct SurfaceStroke {
    /// Existing calibrated wet factors.
    pub set: WetCoefficients,
    /// Existing calibrated stroke input, in world axes.
    pub input: WetInput,
    /// Unchanged sample interval, at most 250 ms.
    pub seconds: f32,
    /// Original standing collision body height.
    pub height: f32,
    /// The way a swimmer faces who looks up and is due another look for dry
    /// ground to hop at; none for anyone else.
    pub look: Option<Vec3>,
}

/// What a look for dry ground to hop at found during a plan.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HopLook {
    /// Dry ground: the plan stops where it looked, in the water, and the hop
    /// starts the next sample from there.
    Ground,
    /// None, and the wait for the next look starts.
    Nothing,
}

/// A committed clock and its immutable collision context.
#[derive(Clone)]
pub struct SurfaceClock {
    velocity: WetVelocity,
    medium: SurfaceRegion,
    water: SurfaceRegion,
    feet: Vec3,
    world: CollisionWorld,
    height: f32,
    set: WetCoefficients,
    crossed: bool,
    updates: u64,
    dry_peak: Option<f32>,
    water_region: Option<usize>,
    /// Whether the soles have left the water since the origin did: the
    /// program then picks an ordinary pose, which keeps its rise, and only a
    /// wet origin brings the swim pose back (0x44fa8f).
    clear: bool,
}

/// A disposable trial. Commit only after the exact local result accepts it.
pub struct SurfacePlan {
    /// Legal endpoint returned by the original collision owner.
    pub feet: Vec3,
    /// Clock to stage with that endpoint.
    pub clock: SurfaceClock,
    /// Any actual interval time covered by a wet frame.
    pub wet: bool,
    /// Whether the continuation has crossed a surface, including earlier calls.
    pub active: bool,
    /// Number of original-owner physical moves.
    pub pieces: u32,
    /// Numeric tails joined without a new update or extra time.
    pub tails: u32,
    /// Genuine owner outcomes observed by this trial.
    pub checks: u32,
    /// Sum of the original owner's physical 3D moves, including joined tails.
    pub path: f64,
    /// Where the velocity led across the plan, before any contact.
    pub led: Vec3,
    /// Actual ordinary partial-frame time before a new wet boundary.
    /// Zero for an existing epoch or an already-known boundary.
    pub boundary_delay: f32,
    /// What the plan's look for dry ground found, where it took one.
    pub hop: Option<HopLook>,
}

impl SurfaceClock {
    /// The unmodified one-owner velocity/phase snapshot.
    #[must_use]
    pub const fn velocity(&self) -> WetVelocity {
        self.velocity
    }
    /// Medium latched for the current frame, not a request-boundary refresh.
    #[must_use]
    pub const fn medium(&self) -> SurfaceRegion {
        self.medium
    }
    /// Whether this clock has entered the surface continuation.
    #[must_use]
    pub const fn active(&self) -> bool {
        self.crossed
    }
    /// Why a plan from this clock would decline as
    /// [`SurfaceDecline::Context`] for this world, feet, body height and
    /// water set, for diagnostics; none when it may continue.
    #[must_use]
    pub fn context_change(
        &self,
        world: &CollisionWorld,
        feet: Vec3,
        height: f32,
        set: WetCoefficients,
    ) -> Option<&'static str> {
        self.world
            .surface_context_change(world)
            .or_else(|| (self.feet != feet).then_some("feet moved"))
            .or_else(|| (self.height.to_bits() != height.to_bits()).then_some("height"))
            .or_else(|| (self.set != set).then_some("water set"))
    }
    /// Full velocity updates since this known tracking epoch began.
    #[must_use]
    pub const fn updates(&self) -> u64 {
        self.updates
    }
    /// Highest original-owner feet position in the current dry span.
    #[must_use]
    pub const fn dry_peak(&self) -> Option<f32> {
        self.dry_peak
    }
    /// Retains the actual ordinary wet API snapshot during passive all-wet
    /// tracking. No phase is reconstructed: outer legacy slice arithmetic
    /// may differ in phase rounding while its actual velocity agrees.
    pub fn ordinary_velocity(&mut self, velocity: WetVelocity) -> bool {
        let bits = |v: WetVelocity| {
            let (h, y) = v.units_per_second();
            [h[0].to_bits(), h[1].to_bits(), y.to_bits()]
        };
        if self.crossed
            || self.medium != self.water
            || velocity.frame_phase().is_none()
            || bits(velocity) != bits(self.velocity)
        {
            return false;
        }
        self.velocity = velocity;
        true
    }
    /// Rebase the accepted origin/feet conversion only after the exact
    /// requested world position was locally accepted. This adds no travel.
    pub fn accepted_feet(&mut self, feet: Vec3) -> bool {
        if !feet.is_finite() {
            return false;
        }
        if self.velocity.frame_phase().is_some_and(|p| p.at_boundary)
            && self
                .world
                .liquids
                .as_ref()
                .and_then(|l| l.surface_region(feet + self.world.swim_probe(self.height)))
                != Some(self.medium)
        {
            return false;
        }
        self.feet = feet;
        if self.medium == SurfaceRegion::Air {
            self.dry_peak = Some(self.dry_peak.unwrap_or(feet.y).max(feet.y));
        }
        true
    }

    fn begin(
        prior: Option<&Self>,
        world: &CollisionWorld,
        feet: Vec3,
        ordinary: WetVelocity,
        stroke: SurfaceStroke,
    ) -> Result<Self, SurfaceDecline> {
        if !stroke.seconds.is_finite()
            || stroke.seconds <= 0.
            || stroke.seconds > super::MAX_SAMPLE_INTERVAL.as_secs_f32()
            || !stroke.height.is_finite()
            || stroke.height < 1.
            || !feet.is_finite()
            || stroke.input.jump
            || !stroke.input.vertical.is_finite()
            || !stroke.input.horizontal.iter().all(|v| v.is_finite())
            || stroke.input.horizontal.iter().all(|&v| v == 0.)
        {
            return Err(SurfaceDecline::Input);
        }
        let liquids = world.liquids.as_ref().ok_or(SurfaceDecline::Region)?;
        let region = |feet: Vec3| liquids.surface_region(feet + world.swim_probe(stroke.height));
        let clock = if let Some(old) = prior {
            if !old.world.same_surface_context(world)
                || old.feet != feet
                || old.height.to_bits() != stroke.height.to_bits()
                || old.set != stroke.set
            {
                return Err(SurfaceDecline::Context);
            }
            // Keep the current placements for later region and feet checks.
            let mut clock = old.clone();
            clock.world = world.clone();
            clock
        } else {
            if ordinary.frame_phase().is_none() {
                return Err(SurfaceDecline::Phase);
            }
            let water = region(feet)
                .filter(|&r| r != SurfaceRegion::Air)
                .ok_or(SurfaceDecline::Region)?;
            Self {
                velocity: ordinary,
                medium: water,
                water,
                feet,
                world: world.clone(),
                height: stroke.height,
                set: stroke.set,
                crossed: false,
                updates: 0,
                dry_peak: None,
                water_region: liquids
                    .surface_water_identity(feet + world.swim_probe(stroke.height)),
                clear: false,
            }
        };
        Ok(clock)
    }

    /// Plans a clone, with one original-owner query for every physical move.
    /// A first trial starts at an actual known wet frame boundary. An
    /// ordinary partial may reach it without an update, provided its whole
    /// original-owner path stays in the same known water. The API's actual
    /// phase is preserved; no medium or phase is inferred across a crossing.
    /// All-wet trials may passively retain provenance while the renderer
    /// keeps today's ordinary wet commands bit-for-bit.
    ///
    /// # Errors
    /// Any uncertainty declines the whole interval; the input is untouched.
    #[allow(
        clippy::too_many_lines,
        reason = "one disposable trial orders frame, collision and medium events"
    )]
    pub fn plan(
        prior: Option<&Self>,
        world: &CollisionWorld,
        feet: Vec3,
        ordinary: WetVelocity,
        stroke: SurfaceStroke,
    ) -> Result<SurfacePlan, SurfaceDecline> {
        let liquids = world.liquids.as_ref().ok_or(SurfaceDecline::Region)?;
        let region = |feet: Vec3| liquids.surface_region(feet + world.swim_probe(stroke.height));
        let mut clock = Self::begin(prior, world, feet, ordinary, stroke)?;
        let mut awaiting_boundary = prior.is_none()
            && !ordinary
                .frame_phase()
                .ok_or(SurfaceDecline::Phase)?
                .at_boundary;
        let mut boundary_delay = 0.;
        let (observed, token) = world.observe_motion();
        let (mut left, mut pieces, mut tails, mut wet) = (stroke.seconds, 0_u32, 0_u32, false);
        let mut path = 0_f64;
        let mut led = Vec3::ZERO;
        let (mut look, mut hop) = (stroke.look, None);
        // 250ms has at most sixteen physical portions plus a numeric tail.
        for _ in 0..17 {
            if left <= 0. {
                break;
            }
            // Out of the water and on its feet: the walk takes over from here.
            if clock.medium == SurfaceRegion::Air
                && world.body.coupled().is_some()
                && world.support(clock.feet).is_some()
            {
                if pieces == 0 {
                    return Err(SurfaceDecline::Contact);
                }
                left = 0.;
                break;
            }
            let phase = clock.velocity.frame_phase().ok_or(SurfaceDecline::Phase)?;
            // The program looks for ground to hop at on every frame that
            // starts with the origin wet (0x4a2a7e-0x4a2ac4). A swimmer at
            // the surface is dry on most frames, so a look only at the start
            // of each sample could miss the wet ones for seconds.
            if clock.crossed
                && phase.at_boundary
                && clock.medium != SurfaceRegion::Air
                && let Some(ahead) = look.take()
            {
                if world.hop_ground(clock.feet, world.swim_probe(stroke.height).y, ahead) {
                    if pieces == 0 {
                        return Err(SurfaceDecline::Contact);
                    }
                    hop = Some(HopLook::Ground);
                    left = 0.;
                    break;
                }
                hop = Some(HopLook::Nothing);
            }
            let medium = api_medium(clock.medium, clock.water, clock.clear, stroke.set)?;
            let mut trial = clock.velocity;
            let raw = trial
                .advance_piece(medium, stroke.input, left)
                .ok_or(SurfaceDecline::Phase)?;
            if raw.starts_frame {
                clock.updates = clock.updates.checked_add(1).ok_or(SurfaceDecline::Bound)?;
            }
            if phase.at_boundary && !raw.starts_frame && !raw.completes_frame {
                return Err(SurfaceDecline::Tail); // a request consisting only of a tail
            }
            let delta = Vec3::new(raw.horizontal[0], raw.vertical, raw.horizontal[1]);
            let mut extra = None;
            left -= raw.seconds;
            if raw.completes_frame && left > 0. {
                let next_phase = trial.frame_phase().ok_or(SurfaceDecline::Phase)?;
                let mut peek = trial;
                let tail = peek
                    .advance_piece(medium, stroke.input, left)
                    .ok_or(SurfaceDecline::Phase)?;
                if next_phase.at_boundary && !tail.starts_frame && !tail.completes_frame {
                    // These actual API facts imply its own boundary window.
                    // Flags alone are insufficient: an interior physical
                    // partial can have the same pair. No client time bound.
                    if trial.units_per_second() != peek.units_per_second() {
                        return Err(SurfaceDecline::Tail);
                    }
                    extra = Some(Vec3::new(
                        tail.horizontal[0],
                        tail.vertical,
                        tail.horizontal[1],
                    ));
                    left -= tail.seconds;
                    trial = peek;
                    tails += 1;
                }
            }
            let joined = extra.is_some();
            let (completion, end) = if observed.body.coupled().is_some() {
                clock.body_move(&observed, delta, extra, stroke.height)?
            } else {
                let end = clock.checked_move(
                    &observed,
                    delta + extra.unwrap_or_default(),
                    stroke.height,
                )?;
                if !token.report().clear() {
                    return Err(SurfaceDecline::Contact);
                }
                (clock.feet + delta, end)
            };
            if token.report().unknown {
                return Err(SurfaceDecline::Contact);
            }
            if super::airborne::put_back(clock.feet, end, delta) {
                trial.stop_rise();
            }
            if awaiting_boundary {
                boundary_delay =
                    clock.retake_boundary(world, stroke.height, completion, end, raw)?;
                awaiting_boundary = false;
            }
            if joined && (region(completion).is_none() || region(completion) != region(end)) {
                return Err(SurfaceDecline::Region);
            }
            if clock.medium == SurfaceRegion::Air || region(end) == Some(SurfaceRegion::Air) {
                clock.water_below(&observed, clock.feet, stroke.height)?;
                clock.water_below(&observed, completion, stroke.height)?;
                if end != completion {
                    clock.water_below(&observed, end, stroke.height)?;
                }
            }
            clock.record_dry_move(completion, end);
            wet |= clock.medium != SurfaceRegion::Air;
            path += (end - clock.feet).as_dvec3().length();
            led += delta + extra.unwrap_or_default();
            clock.feet = end;
            clock.velocity = trial;
            if raw.completes_frame {
                // Strict B: refresh at the checked frame-completion point,
                // before its adjacent no-update tail, not at request end.
                let next = region(completion).ok_or(SurfaceDecline::Region)?;
                if next != SurfaceRegion::Air && next != clock.water {
                    return Err(SurfaceDecline::Region);
                }
                clock.crossed |= clock.medium != next;
                if next == SurfaceRegion::Air && clock.medium != SurfaceRegion::Air {
                    clock.dry_peak = Some(completion.y.max(end.y));
                } else if next != SurfaceRegion::Air {
                    clock.dry_peak = None;
                }
                clock.medium = next;
                clock.clear =
                    next == SurfaceRegion::Air && (clock.clear || !world.in_liquid(completion));
                if next != SurfaceRegion::Air {
                    clock.water_region = liquids
                        .surface_water_identity(completion + world.swim_probe(stroke.height));
                }
            }
            pieces += 1;
        }
        if left > 0. {
            return Err(SurfaceDecline::Bound);
        }
        Ok(SurfacePlan {
            feet: clock.feet,
            wet,
            active: clock.crossed,
            pieces,
            tails,
            checks: token.report().checks,
            path,
            led,
            boundary_delay,
            hop,
            clock,
        })
    }

    fn retake_boundary(
        &self,
        world: &CollisionWorld,
        height: f32,
        completion: Vec3,
        end: Vec3,
        raw: super::water::WetFramePiece,
    ) -> Result<f32, SurfaceDecline> {
        if raw.starts_frame || !raw.completes_frame {
            return Err(SurfaceDecline::Phase);
        }
        let liquids = world.liquids.as_ref().ok_or(SurfaceDecline::Region)?;
        let offset = world.swim_probe(height);
        if liquids.surface_region(completion + offset) != Some(self.water)
            || liquids.surface_region(end + offset) != Some(self.water)
            || liquids
                .first_outside(self.feet + offset, end + offset, super::Liquid::Water)
                .is_some()
            || self.water_region.is_none()
            || liquids.surface_water_identity(end + offset) != self.water_region
        {
            return Err(SurfaceDecline::Region);
        }
        Ok(raw.seconds)
    }

    fn record_dry_move(&mut self, completion: Vec3, end: Vec3) {
        self.dry_peak = if self.medium == SurfaceRegion::Air {
            Some(
                self.dry_peak
                    .unwrap_or(self.feet.y)
                    .max(self.feet.y)
                    .max(end.y)
                    .max(completion.y),
            )
        } else {
            None
        };
    }

    /// One frame's move of the program's own body, which slides along what it
    /// meets (0x48acef) and stays over the floor (0x48b6c5): the ends of the
    /// frame and of the numeric tail that follows it.
    fn body_move(
        &self,
        world: &CollisionWorld,
        delta: Vec3,
        tail: Option<Vec3>,
        height: f32,
    ) -> Result<(Vec3, Vec3), SurfaceDecline> {
        let view = world
            .body_at_region(self.feet)
            .ok_or(SurfaceDecline::Region)?;
        let segment = |from: Vec3, delta: Vec3| {
            view.body_segment(from, delta, height)
                .and_then(|at| view.body_on_floor(at))
                .ok_or(SurfaceDecline::Contact)
        };
        let completion = segment(self.feet, delta)?;
        let end = tail.map_or(Ok(completion), |tail| segment(completion, tail))?;
        self.known_segment(world, end, height)?;
        Ok((completion, end))
    }

    /// Whether only known air and this water lie along the body's three
    /// probes from the clock's feet to `end`.
    fn known_segment(
        &self,
        world: &CollisionWorld,
        end: Vec3,
        height: f32,
    ) -> Result<(), SurfaceDecline> {
        let liquids = world.liquids.as_ref().ok_or(SurfaceDecline::Region)?;
        for offset in [
            world.swim_probe(height),
            Vec3::Y * super::liquids::SOLES,
            Vec3::Y * height,
        ] {
            if !liquids.surface_segment(self.feet + offset, end + offset, self.water) {
                return Err(SurfaceDecline::Region);
            }
        }
        Ok(())
    }

    fn checked_move(
        &self,
        world: &CollisionWorld,
        delta: Vec3,
        height: f32,
    ) -> Result<Vec3, SurfaceDecline> {
        let proposed = self.feet + delta;
        self.known_segment(world, proposed, height)?;
        if world.swim_clearance(self.feet, height).is_some() || world.support(self.feet).is_some() {
            return Err(SurfaceDecline::Contact);
        }
        if world.swim_clear(self.feet, delta, height) != Ok(true) {
            return Err(SurfaceDecline::Shortened);
        }
        let end = proposed;
        if world.swim_clearance(end, height).is_some() || world.support(end).is_some() {
            return Err(SurfaceDecline::Contact);
        }
        Ok(end)
    }

    fn water_below(
        &self,
        world: &CollisionWorld,
        feet: Vec3,
        height: f32,
    ) -> Result<(), SurfaceDecline> {
        let liquids = world.liquids.as_ref().ok_or(SurfaceDecline::Region)?;
        let origin = feet + world.swim_probe(height);
        let water_region = self.water_region.ok_or(SurfaceDecline::Region)?;
        match liquids.surface_region(origin) {
            Some(region)
                if region == self.water
                    && liquids.surface_water_identity(origin) == Some(water_region) =>
            {
                return Ok(());
            }
            Some(SurfaceRegion::Air) => (),
            _ => return Err(SurfaceDecline::Region),
        }
        // Original terrain domain bounds the query, not an invented water
        // height or a maximum distance from the body to the water.
        let bottom = world
            .terrain
            .as_ref()
            .ok_or(SurfaceDecline::Region)?
            .mesh
            .local_aabb()
            .mins
            .y;
        let water = liquids
            .surface_water_below(origin, bottom, self.water, water_region)
            .ok_or(SurfaceDecline::Region)?;
        let distance = origin.y - water;
        if !distance.is_finite() || distance <= 0. {
            return Err(SurfaceDecline::Region);
        }
        let obstruction = world.ray_distance(origin, Vec3::NEG_Y, distance);
        world.observe_sweep(&Ok::<_, parry3d::query::Unsupported>(obstruction));
        if obstruction.is_some() {
            return Err(SurfaceDecline::Contact);
        }
        Ok(())
    }
}

fn api_medium(
    current: SurfaceRegion,
    water: SurfaceRegion,
    clear: bool,
    set: WetCoefficients,
) -> Result<WetFrameMedium, SurfaceDecline> {
    let value = if current == SurfaceRegion::Air {
        if clear {
            WetFrameMedium::ClearAir
        } else {
            WetFrameMedium::Air
        }
    } else if current == water {
        WetFrameMedium::Water(set)
    } else {
        return Err(SurfaceDecline::Region);
    };
    match value {
        WetFrameMedium::Air | WetFrameMedium::ClearAir | WetFrameMedium::Water(_) => Ok(value),
        _ => Err(SurfaceDecline::Region), // non-exhaustive: never assume a future medium
    }
}

impl CollisionWorld {
    /// Whether the point the program's hop test samples is dry: ahead of the
    /// origin along the heading by `origin`, its height above the soles, and
    /// one unit below it (0x48a026, read R33b 3). Dry is no mapped water or
    /// lava there.
    #[must_use]
    pub fn hop_ground(&self, feet: Vec3, origin: f32, ahead: Vec3) -> bool {
        self.liquid_at(feet + ahead * origin + Vec3::Y * (origin - 1.0))
            .is_none()
    }

    fn same_surface_context(&self, other: &Self) -> bool {
        self.surface_context_change(other).is_none()
    }

    /// The first part of the collision context that differs from `other`,
    /// for diagnostics; none when a clock may continue across them.
    ///
    /// Doors and spawns are left out. Every plan resolves each physical piece
    /// against the current world ([`SurfaceClock::plan`]), so a door or a
    /// spawn that moves elsewhere cannot change a stroke, and one that
    /// reaches the body turns it as any solid does. Counting them stopped
    /// the clock each time a mob or a door moved anywhere in the zone, and
    /// the ordinary path's surface crossing then lost most of the swimmer's
    /// forward travel (6.663).
    fn surface_context_change(&self, other: &Self) -> Option<&'static str> {
        let same_liquids = match (&self.liquids, &other.liquids) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        };
        if !self.same_terrain(other) {
            Some("terrain")
        } else if !same_liquids {
            Some("liquids")
        } else if self.swim_origin != other.swim_origin
            || !self.body.swims_as(other.body)
            || self.liquid_support != other.liquid_support
            || self.titanium_walking_origin != other.titanium_walking_origin
        {
            Some("body")
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests;
