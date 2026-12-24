//! Where a sphere on a straight way first touches a triangle, worked out and
//! not searched for. The library's cast closes in on the answer in steps and
//! stops when it is near enough. A body that slides along a wall is always
//! that near, so a step a hair toward the wall was told that it touches at
//! once, and the body stood still until a frame of another length came. The
//! Titanium program works it out too: the face, then the edges, then the
//! corners (`EQGraphicsDX9.dll` 0x1019d160).
use glam::DVec3;
use parry3d::{math::Vector, shape::Triangle};

/// The first touch of a sphere on its way.
#[derive(Clone, Copy, Debug)]
pub(super) struct Contact {
    /// The share of the way done by then; 0 for one that touches at the start.
    pub fraction: f64,
    /// Out of the triangle, toward the sphere's middle.
    pub outward: DVec3,
    /// The touched point of the triangle.
    pub point: DVec3,
    /// Whether the sphere is in the triangle at the start.
    pub overlaps: bool,
}

impl Contact {
    /// `fraction` as the sweep counts it.
    pub fn share(&self) -> f32 {
        single(self.fraction)
    }
}

/// Places and shares of a way are kept in single precision.
#[allow(clippy::cast_possible_truncation)]
fn single(number: f64) -> f32 {
    number as f32
}

/// This far below a height.
pub(super) fn below(height: f32, by: f64) -> f32 {
    single(f64::from(height) - by)
}

/// The first touch of a sphere about `from` on the way along `along` with the
/// triangle, up to and with the end of that way. One that touches it at the
/// start and doesn't go further in has none.
pub(super) fn contact(
    corners: [DVec3; 3],
    from: DVec3,
    along: DVec3,
    radius: f64,
) -> Option<Contact> {
    let (nearest, on_face) = nearest(corners, from);
    let apart = from - nearest;
    if apart.length_squared() <= radius * radius {
        let outward = if on_face {
            facing(corners, apart)?
        } else {
            apart.try_normalize()?
        };
        return (outward.dot(along) < 0.0).then_some(Contact {
            fraction: 0.0,
            outward,
            point: nearest,
            overlaps: apart.length_squared() < radius * radius,
        });
    }
    let fraction = face(corners, from, along, radius).or_else(|| {
        let [a, b, c] = corners;
        [
            edge(a, b, from, along, radius),
            edge(b, c, from, along, radius),
            edge(c, a, from, along, radius),
            corner(a, from, along, radius),
            corner(b, from, along, radius),
            corner(c, from, along, radius),
        ]
        .into_iter()
        .flatten()
        .min_by(f64::total_cmp)
    })?;
    if fraction > 1.0 {
        return None;
    }
    let middle = from + along * fraction;
    let (point, on_face) = self::nearest(corners, middle);
    let outward = if on_face {
        facing(corners, middle - point)?
    } else {
        (middle - point).try_normalize()?
    };
    Some(Contact {
        fraction,
        outward,
        point,
        overlaps: false,
    })
}

/// How far a sphere about `from` goes along this way, a direction and the most
/// it goes, until it touches the face.
pub(super) fn distance(
    face: &Triangle,
    from: Vector,
    (direction, most): (Vector, f32),
    radius: f32,
) -> Option<f64> {
    let most = f64::from(most);
    let corners = [face.a, face.b, face.c].map(glam::Vec3::as_dvec3);
    let along = direction.as_dvec3() * most;
    contact(corners, from.as_dvec3(), along, f64::from(radius)).map(|touch| touch.fraction * most)
}

/// The face's normal on the side that `toward` points to.
fn facing([a, b, c]: [DVec3; 3], toward: DVec3) -> Option<DVec3> {
    let normal = (b - a).cross(c - a).try_normalize()?;
    Some(if normal.dot(toward) < 0.0 {
        -normal
    } else {
        normal
    })
}

/// When the sphere touches the face's plane, where that is on the face.
fn face(corners: [DVec3; 3], from: DVec3, along: DVec3, radius: f64) -> Option<f64> {
    let normal = facing(corners, from - corners[0])?;
    let away = normal.dot(from - corners[0]) - radius;
    let closing = -normal.dot(along);
    if away < 0.0 || closing <= 0.0 {
        return None;
    }
    let fraction = away / closing;
    let touched = from + along * fraction - normal * radius;
    let [a, b, c] = corners;
    let winding = (b - a).cross(c - a);
    [(a, b), (b, c), (c, a)]
        .into_iter()
        .all(|(start, end)| (end - start).cross(touched - start).dot(winding) >= 0.0)
        .then_some(fraction)
}

/// When the sphere touches the edge between its corners.
fn edge(start: DVec3, end: DVec3, from: DVec3, along: DVec3, radius: f64) -> Option<f64> {
    let line = end - start;
    let length = line.length_squared();
    if length == 0.0 {
        return None;
    }
    // The way and the start as seen along the edge.
    let off = |v: DVec3| v - line * (v.dot(line) / length);
    let fraction = enters(off(from - start), off(along), radius)?;
    let at = (from + along * fraction - start).dot(line) / length;
    (0.0..=1.0).contains(&at).then_some(fraction)
}

/// When the sphere touches the corner.
fn corner(corner: DVec3, from: DVec3, along: DVec3, radius: f64) -> Option<f64> {
    enters(from - corner, along, radius)
}

/// When a point `offset` from a middle comes within `radius` of it.
fn enters(offset: DVec3, along: DVec3, radius: f64) -> Option<f64> {
    let speed = along.length_squared();
    let closing = -offset.dot(along);
    let outside = offset.length_squared() - radius * radius;
    if closing <= 0.0 || outside < 0.0 {
        return None;
    }
    let root = closing * closing - speed * outside;
    // The nearer root, written so that nothing cancels out.
    (root >= 0.0).then(|| outside / (closing + root.sqrt()))
}

/// The triangle's point nearest to `at`, and whether it is inside the face.
fn nearest([a, b, c]: [DVec3; 3], at: DVec3) -> (DVec3, bool) {
    let (ab, ac, bc) = (b - a, c - a, c - b);
    let winding = ab.cross(ac);
    let inside = |start: DVec3, side: DVec3| side.cross(at - start).dot(winding) > 0.0;
    if inside(a, ab) && inside(b, bc) && inside(c, -ac) {
        let off = winding * ((at - a).dot(winding) / winding.length_squared());
        return (at - off, true);
    }
    let on = |start: DVec3, side: DVec3| {
        let length = side.length_squared();
        let share = if length > 0.0 {
            ((at - start).dot(side) / length).clamp(0.0, 1.0)
        } else {
            0.0
        };
        start + side * share
    };
    let point = [on(a, ab), on(b, bc), on(a, ac)]
        .into_iter()
        .min_by(|x, y| x.distance_squared(at).total_cmp(&y.distance_squared(at)))
        .unwrap_or(a);
    (point, false)
}

#[cfg(test)]
mod tests;
