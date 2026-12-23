//! The zone's ladders, as the Titanium program walks them. A ladder is a solid
//! like any other. What sets it apart is what its touch does: the step after
//! one takes no gravity and keeps the walk's own push (`eqgame.exe` 0x42cdb1
//! marks the touch, 0x48af62 clears it as the next step sets out, 0x4bfe0f and
//! 0x4c032c read it). So a body that walks into a ladder that leans away from
//! it slides up it, and one that stops there stays.
//!
//! The program slides once, off the first face it meets, which leaves a body
//! where it is between two rails, under a rung, or between a rail and the wall
//! of a shaft. The rest is ours, so that every ladder can be climbed: it is
//! [`smooth`], a push into it leads straight up it, the step goes on along the
//! walls it meets there, and no ladder is a ceiling over the one who climbs it.
use super::{
    CollisionWorld, Obstacle, Vec3, VerticalPhysics,
    body_response::{Hit, reached},
    ground::DRAG,
};
use parry3d::{math::Vector, transformation::try_convex_hull};
use std::ops::Range;

/// The most faces one step goes on along: two rails, what is between them, and
/// the walls of a shaft.
const FACES: usize = 6;

/// The least of a step that is still worth going on for.
const LEAST: f32 = 1e-5;

/// How little of a push a way up leaves that is shut. The steepest ladder that
/// slides anybody up leaves a hundredth.
const SHUT: f32 = 1e-3;

/// What the last step left a body held by.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(super) enum Grip {
    #[default]
    Nothing,
    /// The ladder it met, until it moves without meeting one.
    Ladder,
}

impl Grip {
    pub fn on(ladder: bool) -> Self {
        if ladder { Self::Ladder } else { Self::Nothing }
    }

    /// What moves a body with this grip that `physics` moves without.
    pub fn physics(self, physics: VerticalPhysics) -> VerticalPhysics {
        match self {
            Self::Nothing => physics,
            // eqgame.exe 0x4bfe0f, 0x4c032c.
            Self::Ladder => VerticalPhysics {
                gravity: 0.0,
                air_factor: DRAG,
                ..physics
            },
        }
    }
}

/// A ladder's `triangles` as one solid without gaps, whose rungs and rails
/// catch nobody: the least one around them. None where they are no solid.
#[must_use]
pub fn smooth(triangles: &[[[f32; 3]; 3]]) -> Option<Vec<[[f32; 3]; 3]>> {
    let points: Vec<_> = triangles
        .as_flattened()
        .iter()
        .map(|&[x, y, z]| Vector::new(x, y, z))
        .collect();
    let (points, faces) = try_convex_hull(&points).ok()?;
    let corner = |index: u32| points[index as usize].to_array();
    Some(faces.iter().map(|face| face.map(corner)).collect())
}

impl CollisionWorld {
    /// Names those of the terrain's own triangles that are ladders', each [`smooth`].
    #[must_use]
    pub fn with_ladders(mut self, triangles: impl IntoIterator<Item = Range<u32>>) -> Self {
        self.ladders = triangles.into_iter().collect();
        self
    }

    /// Whether this face of `obstacle` is a ladder's.
    pub(super) fn is_ladder(&self, obstacle: Obstacle, face: u32) -> bool {
        obstacle == Obstacle::Terrain && self.ladders.iter().any(|ladder| ladder.contains(&face))
    }
}

/// Where a step from `from` ends that goes on along everything it meets.
pub(super) fn climb(
    from: Vec3,
    delta: Vec3,
    mut cast: impl FnMut(Vec3, Vec3) -> Result<Option<Hit>, ()>,
) -> Option<Vec3> {
    let (mut at, mut left, mut share) = (from, delta, 1.0);
    let mut push = delta;
    let mut met: Vec<Vec3> = Vec::new();
    while met.len() < FACES && left.length() > LEAST {
        let Some(hit) = cast(at, left).ok()? else {
            return Some(at + left);
        };
        at = reached(at, left, hit.fraction);
        let outward = hit.outward.normalize_or_zero();
        met.push(outward);
        share *= 1.0 - hit.fraction;
        if hit.ladder {
            push = up(push, outward);
        }
        left = along(push * share, &met);
        if left.length() <= SHUT * share * delta.length() && push != delta {
            // The way up is shut, as under a ceiling: on past the ladder.
            push = delta;
            left = along(push * share, &met);
        }
        // Off each face by a hair, as the program's own slide is.
        left += met.iter().sum::<Vec3>() * 0.01 * left.length();
    }
    Some(at)
}

/// What a push into a ladder's face comes to: straight up it, without the
/// drift to the side of one that isn't faced squarely. A push that goes more
/// past the ladder than into it stays as it is.
fn up(push: Vec3, face: Vec3) -> Vec3 {
    let aside = face.cross(Vec3::Y).normalize_or_zero();
    let into = push.dot(face.with_y(0.0).normalize_or_zero());
    if into > -push.dot(aside).abs() {
        return push;
    }
    let slide = push - face * push.dot(face);
    slide - aside * slide.dot(aside)
}

/// The most of `delta` that goes into none of the faces `met`: along one of
/// them, or along the crease between two.
fn along(delta: Vec3, met: &[Vec3]) -> Vec3 {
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

#[cfg(test)]
mod tests;
