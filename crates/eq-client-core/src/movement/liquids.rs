//! The zone's water and lava. Ground navigation and admissions without
//! swimming stop before the head goes under water or the feet enter lava;
//! shallow water is waded while the head stays above it. A move in the air,
//! or off a ledge, is judged by its fall: the head stays out of water and
//! the soles out of lava all the way down to where it ends, so a fall
//! through water onto a floor below it is not made either, and over no
//! floor at all the fall is followed as far as one is looked for. A slide
//! off the edge of a step the feet came down beside stops short of water
//! and lava as a step does, and so does a fall that comes down lower than
//! it was judged, as the floating capsule lets the feet do beside such an
//! edge. Feet that are in deep water or lava now may go anywhere, so they
//! can leave.
use super::jesus_mode::LIQUID_SURFACE_SLOP;
use super::{CollisionWorld, LIFT, Support};
use glam::Vec3;
use std::ops::Range;

/// What fills a point of the zone, where it is not air.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Liquid {
    /// Water, which can be waded or swum.
    Water,
    /// Lava, which ordinary movement guards against entering.
    Lava,
}

/// Immutable, resolved region evidence for ordinary surface swimming.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SurfaceRegion {
    /// Known air, without a zone line.
    Air,
    /// Titanium `WT`, kind 5.
    Water,
    /// Titanium `W2`, kind 9.
    Water2,
    /// Titanium `W3`, kind 10.
    Water3,
}

/// The zone's liquids, by point in the renderer's frame.
pub trait Liquids: Send + Sync {
    /// Known native low-byte classification at the current actor origin.
    /// Unknown providers supply no body-lift state `[I]`.
    fn body_region(&self, _origin: Vec3) -> Option<u8> {
        None
    }

    /// Original provider's immutable water-region identity at this point.
    /// It is local to this provider; a water kind alone is not an identity.
    fn surface_water_identity(&self, _origin: Vec3) -> Option<usize> {
        None
    }
    /// Positive authored evidence of this exact water kind below known air.
    /// The bound is the original collision domain, never a height envelope.
    /// Unknown, a route or another kind before the water must return None.
    fn surface_water_below(
        &self,
        _origin: Vec3,
        _bottom: f32,
        _water: SurfaceRegion,
        _region: usize,
    ) -> Option<f32> {
        None
    }
    /// Resolved air/ordinary water from an immutable provider, without a
    /// zone line. Mutable, unknown or unsupported providers must return None.
    fn surface_region(&self, _at: Vec3) -> Option<SurfaceRegion> {
        None
    }

    /// Continuous evidence from that same immutable provider: only known
    /// air and this exact water kind fill the whole segment. No sampled
    /// endpoint inference, other kind, zone line or unknown span is allowed.
    fn surface_segment(&self, _from: Vec3, _to: Vec3, _water: SurfaceRegion) -> bool {
        false
    }

    /// Stable identity of all data and lookup rules that affect these liquids.
    /// Returning None disables persistent navigation caching for this provider.
    /// Implementations must change the identity whenever their answers change.
    fn cache_fingerprint(&self) -> Option<u64> {
        None
    }

    /// What fills the zone at a point, if anything.
    fn liquid_at(&self, point: Vec3) -> Option<Liquid>;

    /// Which water set the liquid at a point takes: the program damps
    /// slime, lava and Velious water with its slower set (R33, R49-26).
    fn wet_kind_at(&self, _point: Vec3) -> super::water::WetKind {
        super::water::WetKind::Normal
    }

    /// Whether the provider resolved the region at this point.
    fn region_known(&self, point: Vec3) -> bool {
        point.is_finite()
    }

    /// Whether a swept segment has no unknown region spans. A provider
    /// without continuous queries cannot establish a shoreline arc.
    fn segment_known(&self, _from: Vec3, _to: Vec3) -> bool {
        false
    }

    /// Whether a straight path from one point to another passes through
    /// this liquid anywhere, however thin.
    fn passes_through(&self, from: Vec3, to: Vec3, liquid: Liquid) -> bool;

    /// The first positive-length span outside the liquid, as segment fractions.
    /// None means continuous coverage. An empty span means the provider
    /// cannot establish coverage, so a swimmer must hold its position.
    fn first_outside(&self, _from: Vec3, _to: Vec3, _liquid: Liquid) -> Option<Range<f64>> {
        Some(0.0..0.0)
    }

    /// The first point in a zone line on a straight path that starts outside
    /// one.
    fn line_entry(&self, _from: Vec3, _to: Vec3) -> Option<Vec3> {
        None
    }

    /// The segment starts in known water, ends in known air, and its whole
    /// segment contains only resolved air or water. This does not establish
    /// water under the swimmer; the collision caller checks that separately.
    fn water_surface_exit(&self, _from: Vec3, _to: Vec3) -> bool {
        false
    }

    /// The top and kind of known liquid entered by a vertical ray from above.
    /// Missing surface data leaves ordinary solid ground as the only support.
    fn liquid_surface(&self, _top: Vec3, _bottom: f32) -> Option<(f32, Liquid)> {
        None
    }

    /// The liquids within the box from `low` to `high`, answering
    /// [`liquid_at`](Self::liquid_at) for points in it as these do, made to
    /// answer faster many times over; None when none are in the box. The
    /// mesh build asks it once per tile; the walker's guard always asks the
    /// whole zone's liquids.
    fn within(&self, low: Vec3, high: Vec3) -> Option<Box<dyn Liquids>>;
}

/// What the guard sees for feet at one place, for probes and logs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GuardView {
    /// Where the feet come to rest: where they stand, or the floor below
    /// them in the air; none over no floor at all.
    pub rest: Option<Vec3>,
    /// Whether they are in deep water or lava now, which frees them.
    pub submerged: bool,
    /// Whether a move ending there stays clear of water and lava all the
    /// way down to where it comes to rest.
    pub dry: bool,
}

/// Which liquids an ordinary move must stay clear of.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum LiquidGuard {
    All,
    Lava,
}

/// How far above the feet they are tested for lava, so that the plane of
/// the floor under them never decides it.
pub(super) const SOLES: f32 = 0.1;
/// How far below the feet the floor a fall would end on is looked for.
pub(super) const FALL_REACH: f32 = 10_000.0;

impl CollisionWorld {
    /// Attaches the zone's water and lava queries to its collision world.
    #[must_use]
    pub fn with_liquids(mut self, liquids: impl Liquids + 'static) -> Self {
        self.liquids = Some(std::sync::Arc::new(liquids));
        self
    }

    /// Attaches the zone's liquids as the player's own moves meet them,
    /// where they differ from [`Self::with_liquids`]'s: lava that swims as
    /// water, as the Titanium program's does (R49-26).
    #[must_use]
    pub fn with_own_liquids(mut self, liquids: impl Liquids + 'static) -> Self {
        self.own_liquids = Some(std::sync::Arc::new(liquids));
        self
    }

    /// The same world as the player's own moves meet it: held keys, a
    /// script's held keys and strokes, autorun, and the falls they make.
    /// Following and a route this client chooses keep this world instead.
    /// None where the two don't differ.
    #[must_use]
    pub fn own_moves(&self) -> Option<Self> {
        let own = self.own_liquids.as_ref()?;
        Some(Self {
            liquids: Some(std::sync::Arc::clone(own)),
            own_liquids: None,
            ..self.clone()
        })
    }

    /// What the guard sees for feet here, of a body this tall.
    #[must_use]
    pub fn guard_view(&self, feet: Vec3, height: f32) -> GuardView {
        GuardView {
            rest: self.rest(feet),
            submerged: self.submerged(feet, height),
            dry: self.dry(feet, height),
        }
    }

    /// Where feet here come to rest: where they stand, or the floor below
    /// them in the air. The look starts at the capsule's lift, so feet a
    /// server placed a little inside their floor find that floor. Feet over
    /// no floor at all never come to rest.
    fn rest(&self, feet: Vec3) -> Option<Vec3> {
        let floor = self
            .ray_distance(feet + Vec3::Y * LIFT, -Vec3::Y, FALL_REACH)
            .map(|distance| feet.y + (LIFT - distance))
            .into_iter()
            .chain(self.liquid_ground(feet, LIFT, FALL_REACH - LIFT))
            .max_by(f32::total_cmp)?;
        Some(Vec3::new(feet.x, floor, feet.z))
    }

    /// Whether feet here stay clear of the zone's liquids as they come to
    /// rest: all the way down to where they stand, or to the floor below
    /// them in the air, the head of a body this tall stays out of water and
    /// the soles out of lava. A fall through water onto a floor below it is
    /// not clear, and over no floor at all, as over a sea drawn without a
    /// bed, the fall is followed as far as one is looked for.
    pub(super) fn dry(&self, feet: Vec3, height: f32) -> bool {
        self.dry_with_guard(feet, height, LiquidGuard::All)
    }

    fn dry_with_guard(&self, feet: Vec3, height: f32, guard: LiquidGuard) -> bool {
        if self.liquids.is_none() {
            return true;
        }
        let end = self.rest(feet).unwrap_or(feet - Vec3::Y * FALL_REACH);
        self.clear(feet, end, height, guard)
    }

    /// Whether feet moving straight from one place to another keep the head
    /// of a body this tall out of water and the soles out of lava the whole
    /// way.
    pub(super) fn clear(&self, from: Vec3, to: Vec3, height: f32, guard: LiquidGuard) -> bool {
        let Some(liquids) = &self.liquids else {
            return true;
        };
        let (head, soles) = (Vec3::Y * height, Vec3::Y * SOLES);
        (guard == LiquidGuard::Lava
            || !liquids.passes_through(from + head, to + head, Liquid::Water))
            && !liquids.passes_through(from + soles, to + soles, Liquid::Lava)
            && (!self.liquid_support
                || !liquids.passes_through(
                    from + Vec3::Y * LIQUID_SURFACE_SLOP,
                    to + Vec3::Y * LIQUID_SURFACE_SLOP,
                    Liquid::Lava,
                ))
    }

    fn clear_move(&self, from: Vec3, to: Vec3, height: f32, guard: LiquidGuard) -> bool {
        (guard == LiquidGuard::All && !self.liquid_support
            || self.clear(from, to, height, LiquidGuard::Lava))
            && self.dry_with_guard(to, height, guard)
    }

    pub(super) fn guarded_stride(
        &self,
        feet: Vec3,
        displacement: Vec3,
        height: f32,
        support: Support,
        guard: LiquidGuard,
        guarded: bool,
    ) -> Option<Vec3> {
        let next = self
            .stride(
                feet,
                displacement,
                height,
                support,
                guard,
                guarded && self.liquid_support,
            )
            .inspect_err(|_| self.observe_liquid_stop())
            .ok()?;
        let dry = !guarded
            || if self.liquid_support {
                // Lava along the traveled path was checked by each swept leg.
                self.dry_with_guard(next, height, guard)
            } else {
                self.clear_move(feet, next, height, guard)
            };
        if !dry {
            self.observe_liquid_stop();
        }
        dry.then_some(next)
    }

    pub(super) fn inside_guarded_liquid(
        &self,
        feet: Vec3,
        height: f32,
        guard: LiquidGuard,
    ) -> bool {
        match guard {
            LiquidGuard::All => self.submerged(feet, height),
            LiquidGuard::Lava => self.liquid_at(feet + Vec3::Y * SOLES) == Some(Liquid::Lava),
        }
    }

    /// The local zone's mapped water or lava at this point in renderer space.
    #[must_use]
    pub fn liquid_at(&self, point: Vec3) -> Option<Liquid> {
        self.liquids.as_ref()?.liquid_at(point)
    }

    /// The original's own kind for the region at a point, where the zone's
    /// regions can be read.
    #[must_use]
    pub fn region_kind_at(&self, point: Vec3) -> Option<u8> {
        self.liquids.as_ref()?.body_region(point)
    }

    /// Where a fall straight down from `feet` to `end` is held, short of
    /// the first water over the head of a body this tall or lava at the
    /// soles, found by halving. Feet whose fall was judged clear come down
    /// there when they go lower than it was judged, as the floating capsule
    /// lets them beside an edge, where they sit below the surface over
    /// them. Nothing holds a fall that stays clear, nor one
    /// from feet whose fall was never clear, as over water or lava the
    /// server put them above.
    pub(super) fn held(
        &self,
        feet: Vec3,
        end: Vec3,
        height: f32,
        guard: LiquidGuard,
    ) -> Option<Vec3> {
        if self.clear(feet, end, height, guard) || !self.dry_with_guard(feet, height, guard) {
            return None;
        }
        let (mut clear, mut wet) = (0.0, 1.0);
        for _ in 0..12 {
            let fraction = f32::midpoint(clear, wet);
            if self.clear(feet, feet.lerp(end, fraction), height, guard) {
                clear = fraction;
            } else {
                wet = fraction;
            }
        }
        Some(feet.lerp(end, clear))
    }

    /// How much of a straight move keeps feet clear of the zone's liquids
    /// as they come to rest, found by halving: all of it for feet in deep
    /// water or lava now, so they can leave.
    pub(super) fn dry_fraction(
        &self,
        feet: Vec3,
        displacement: Vec3,
        height: f32,
        guard: LiquidGuard,
    ) -> f32 {
        if self.inside_guarded_liquid(feet, height, guard)
            || self.clear_move(feet, feet + displacement, height, guard)
        {
            return 1.0;
        }
        let (mut dry, mut wet) = (0.0, 1.0);
        for _ in 0..12 {
            let fraction = f32::midpoint(dry, wet);
            if self.clear_move(feet, feet + displacement * fraction, height, guard) {
                dry = fraction;
            } else {
                wet = fraction;
            }
        }
        dry
    }

    /// Whether feet here are in deep water or lava now: the head of a body
    /// this tall under water, or the soles in lava.
    pub(super) fn submerged(&self, feet: Vec3, height: f32) -> bool {
        self.liquids
            .as_ref()
            .is_some_and(|liquids| submerged_in(&**liquids, feet, height))
    }

    /// The zone's liquids within the box from `low` to `high`, for many
    /// [`submerged_in`] questions about feet whose bodies stay in it; None
    /// when there are none there. For the mesh build's tiles only: nothing
    /// a step asks goes through it.
    pub(super) fn liquids_within(&self, low: Vec3, high: Vec3) -> Option<Box<dyn Liquids>> {
        self.liquids.as_ref()?.within(low, high)
    }

    /// Whether feet here are in water or lava.
    #[must_use]
    pub fn in_liquid(&self, feet: Vec3) -> bool {
        self.liquids
            .as_ref()
            .is_some_and(|liquids| liquids.liquid_at(feet + Vec3::Y * SOLES).is_some())
    }

    /// Whether the ordinary fall probe reaches mapped water or lava below the feet.
    #[must_use]
    pub fn liquid_below(&self, feet: Vec3) -> bool {
        let from = feet + Vec3::Y * SOLES;
        let to = from - Vec3::Y * FALL_REACH;
        self.liquids.as_ref().is_some_and(|liquids| {
            liquids.passes_through(from, to, Liquid::Water)
                || liquids.passes_through(from, to, Liquid::Lava)
        })
    }

    /// The longest part of a stride that stays clear of the zone's liquids,
    /// found by halving as a ledge's supported part is.
    pub(super) fn dry_part(
        &self,
        feet: Vec3,
        displacement: Vec3,
        height: f32,
        support: Support,
        guard: LiquidGuard,
    ) -> Vec3 {
        let (mut dry, mut wet) = (0.0, 1.0);
        let mut reached = feet;
        for _ in 0..12 {
            let fraction = f32::midpoint(dry, wet);
            if let Some(next) =
                self.guarded_stride(feet, displacement * fraction, height, support, guard, true)
            {
                dry = fraction;
                reached = next;
            } else {
                wet = fraction;
            }
        }
        reached
    }
}

/// Whether feet here are in deep water or lava in `liquids`, as
/// [`CollisionWorld::submerged`] asks it.
pub(super) fn submerged_in(liquids: &dyn Liquids, feet: Vec3, height: f32) -> bool {
    liquids.liquid_at(feet + Vec3::Y * height) == Some(Liquid::Water)
        || liquids.liquid_at(feet + Vec3::Y * SOLES) == Some(Liquid::Lava)
}

/// Liquids filling boxes, each from its lower corner to its upper, for the
/// movement tests.
#[cfg(test)]
#[derive(Clone)]
pub(super) struct Boxes(pub(super) Vec<(Vec3, Vec3, Liquid)>);

#[cfg(test)]
impl Boxes {
    /// How far out they know what is there, as a zone's map ends.
    pub(super) const KNOWN: f32 = 10_000.0;
}

#[cfg(test)]
fn box_span(from: Vec3, to: Vec3, low: Vec3, high: Vec3) -> Option<Range<f64>> {
    let from = from.as_dvec3();
    let path = to.as_dvec3() - from;
    let (mut enter, mut leave) = (0.0_f64, 1.0_f64);
    for axis in 0..3 {
        let (low, high) = (f64::from(low[axis]), f64::from(high[axis]));
        if path[axis] == 0.0 {
            if !(low..=high).contains(&from[axis]) {
                return None;
            }
            continue;
        }
        let a = (low - from[axis]) / path[axis];
        let b = (high - from[axis]) / path[axis];
        enter = enter.max(a.min(b));
        leave = leave.min(a.max(b));
    }
    (enter <= leave).then_some(enter..leave)
}

#[cfg(test)]
impl Liquids for Boxes {
    fn body_region(&self, origin: Vec3) -> Option<u8> {
        // The program's kind of ordinary water, or dry.
        Some(if self.liquid_at(origin).is_some() {
            5
        } else {
            0
        })
    }

    fn liquid_at(&self, point: Vec3) -> Option<Liquid> {
        self.0
            .iter()
            .find(|(low, high, _)| point.cmpge(*low).all() && point.cmple(*high).all())
            .map(|(_, _, liquid)| *liquid)
    }

    fn segment_known(&self, from: Vec3, to: Vec3) -> bool {
        [from, to]
            .iter()
            .all(|at| at.abs().max_element() <= Self::KNOWN)
    }

    fn passes_through(&self, from: Vec3, to: Vec3, liquid: Liquid) -> bool {
        self.0
            .iter()
            .any(|&(low, high, kind)| kind == liquid && box_span(from, to, low, high).is_some())
    }

    fn first_outside(&self, from: Vec3, to: Vec3, liquid: Liquid) -> Option<Range<f64>> {
        let mut spans: Vec<_> = self
            .0
            .iter()
            .filter(|(_, _, kind)| *kind == liquid)
            .filter_map(|&(low, high, _)| box_span(from, to, low, high))
            .collect();
        spans.sort_by(|a, b| a.start.total_cmp(&b.start));
        let mut reached: f64 = 0.0;
        for span in spans {
            if span.start > reached {
                return Some(reached..span.start);
            }
            reached = reached.max(span.end);
        }
        (reached < 1.0).then_some(reached..1.0)
    }

    fn water_surface_exit(&self, from: Vec3, to: Vec3) -> bool {
        from.is_finite()
            && to.is_finite()
            && self.liquid_at(from) == Some(Liquid::Water)
            && self.liquid_at(to).is_none()
            && !self.passes_through(from, to, Liquid::Lava)
    }

    fn liquid_surface(&self, top: Vec3, bottom: f32) -> Option<(f32, Liquid)> {
        if self.liquid_at(top).is_some() {
            return None;
        }
        self.0
            .iter()
            .filter(|(low, high, _)| {
                top.x >= low.x
                    && top.x <= high.x
                    && top.z >= low.z
                    && top.z <= high.z
                    && high.y < top.y
                    && high.y > bottom
            })
            .map(|(_, high, liquid)| (high.y, *liquid))
            .max_by(|(left, _), (right, _)| left.total_cmp(right))
    }

    fn within(&self, low: Vec3, high: Vec3) -> Option<Box<dyn Liquids>> {
        let boxes: Vec<_> = self
            .0
            .iter()
            .filter(|(l, h, _)| l.cmple(high).all() && h.cmpge(low).all())
            .copied()
            .collect();
        (!boxes.is_empty()).then(|| Box::new(Self(boxes)) as Box<dyn Liquids>)
    }
}

#[cfg(test)]
mod tests;
