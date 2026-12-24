//! How far a running jump carries a walker over a gap: the arc their own body
//! takes, which a search lays over the gap to see where it comes down.
use super::{BodySphere, CollisionWorld, HARMLESS_DROP, Liquid};
use glam::Vec3;

/// How near the far floor's edge a body that meets something is over it: one that
/// just makes it brushes the edge as it comes down.
const EDGE: f32 = 0.5;
/// How deep under a gap its floor or water is looked for: nobody jumps over a
/// chasm without one, even who takes any fall.
const DEEP: f32 = 200.0;

/// A walker's running jump, flown by their own controller over empty space.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Leap {
    /// How far they still run once they press for it.
    run: f32,
    /// Their own body, where it is known.
    body: Option<BodySphere>,
    /// How deep under the brink the floor of a gap may lie.
    deepest: f32,
    /// Where the feet are at even times from the take-off on: how far across
    /// from it and how high over it.
    arc: [(f32, f32); Self::POINTS],
}

impl Leap {
    /// The places kept of an arc.
    pub const POINTS: usize = 24;

    /// A jump that leaves the ground after `run` and then passes `arc`. None
    /// for one that goes nowhere.
    #[must_use]
    pub fn new(run: f32, arc: [(f32, f32); Self::POINTS]) -> Option<Self> {
        let finite = arc.iter().all(|at| at.0.is_finite() && at.1.is_finite());
        let leap = Self {
            run,
            body: None,
            deepest: HARMLESS_DROP,
            arc,
        };
        (run.is_finite() && run > 0.0 && finite && leap.reach(0.0) > 0.0).then_some(leap)
    }

    /// The same for a walker with this body, who sets out only where it has
    /// room.
    #[must_use]
    pub const fn with_body(mut self, body: Option<BodySphere>) -> Self {
        self.body = body;
        self
    }

    /// The walker's own body, where it is known.
    pub(super) const fn body(&self) -> Option<BodySphere> {
        self.body
    }

    /// The same over gaps whose floor lies no deeper than `down`: whoever
    /// misses falls in. Water breaks a fall from any height.
    #[must_use]
    pub const fn over_gaps(mut self, down: f32) -> Self {
        self.deepest = down;
        self
    }

    /// The same over any gap, for a walker with leave to take harm: however
    /// deep it is, and with no way out of it.
    #[must_use]
    pub const fn over_any_gap(self) -> Self {
        self.over_gaps(f32::INFINITY)
    }

    /// Whether who misses has to find a way out of the gap.
    pub(super) const fn wants_out(&self) -> bool {
        self.deepest.is_finite()
    }

    /// Where who misses may come down, for a gap `gap` wide from the brink
    /// `from` along `out`: the floor under each place of the way over it.
    pub(super) fn misses<'a>(
        &'a self,
        world: &'a CollisionWorld,
        (from, out): (Vec3, Vec3),
        gap: f32,
    ) -> impl Iterator<Item = Vec3> + 'a {
        let over = self.arc.iter().take_while(move |(along, _)| *along <= gap);
        over.filter_map(move |&(along, over)| {
            let at = from + out * along + Vec3::Y * over;
            let floor = world.ray_distance(at, -Vec3::Y, DEEP)?;
            Some(at - Vec3::Y * floor)
        })
    }

    /// How high the jump rises.
    #[must_use]
    pub fn rise(&self) -> f32 {
        self.arc.iter().map(|at| at.1).fold(0.0, f32::max)
    }

    /// How far before the brink the walker presses for it.
    #[must_use]
    pub const fn run(&self) -> f32 {
        self.run
    }

    /// How far across from the brink a floor may begin that lies `rise` over
    /// it, or under it below zero, to be landed on. A body is wide, so it comes
    /// down on a floor that begins a little further too.
    #[must_use]
    pub fn reach(&self, rise: f32) -> f32 {
        let comes_down = self
            .arc
            .windows(2)
            .rev()
            .find(|pair| pair[0].1 >= rise && pair[1].1 < rise);
        match comes_down {
            Some(&[(near, over), (far, under)]) => {
                near + (far - near) * (over - rise) / (over - under).max(f32::EPSILON)
            }
            // Deeper than the arc was followed.
            _ if self.arc[Self::POINTS - 1].1 >= rise => self.arc[Self::POINTS - 1].0,
            _ => 0.0,
        }
    }

    /// The farthest [`reach`](Self::reach), to a floor `down` under the brink.
    pub(super) fn farthest(&self, down: f32) -> f32 {
        self.reach(-down)
    }

    /// How far across from the brink `from` a body `height` tall comes down that
    /// jumps along `out`, over a floor that begins `gap` away and lies `rise`
    /// over the brink: short of what it meets behind there. None where it meets
    /// something before, or where a miss would set it down in lava, or in no
    /// water and on no floor or one too [deep](Self::over_gaps).
    pub(super) fn lands(
        &self,
        world: &CollisionWorld,
        (from, out): (Vec3, Vec3),
        (gap, rise): (f32, f32),
        height: f32,
    ) -> Option<f32> {
        let reach = self.reach(rise);
        if reach < gap {
            return None;
        }
        let (mut at, mut across) = (from, 0.0);
        for &(along, over) in &self.arc {
            let next = from + out * along + Vec3::Y * over;
            let part = next - at;
            if along > reach || part.length_squared() < f32::EPSILON {
                continue;
            }
            let free = world
                .flight_sweep(at, part, height)
                .is_ok_and(|hit| hit.is_none());
            if !free {
                return (along > gap - EDGE).then_some(f32::max(across, gap));
            }
            if along <= gap && !safe_under(world, next, from.y - self.deepest) {
                return None;
            }
            (at, across) = (next, along);
        }
        Some(reach)
    }
}

/// Whether who falls from `at` comes down in water, or on a floor no lower than
/// `lowest`.
fn safe_under(world: &CollisionWorld, at: Vec3, lowest: f32) -> bool {
    let floor = world.ray_distance(at, -Vec3::Y, DEEP);
    let bottom = at - Vec3::Y * floor.unwrap_or(DEEP);
    let through = |liquid| {
        let liquids = world.liquids.as_ref();
        liquids.is_some_and(|liquids| liquids.passes_through(at, bottom, liquid))
    };
    let lands = floor.is_some() && bottom.y >= lowest;
    !through(Liquid::Lava) && (lands || through(Liquid::Water))
}

#[cfg(test)]
mod tests;
