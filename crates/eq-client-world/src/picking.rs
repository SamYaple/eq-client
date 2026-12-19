//! Ray tests against drawn geometry.
use bevy::prelude::Vec3;

/// Ray intersection with a triangle, optionally excluding its back face.
#[must_use]
pub fn triangle_distance(
    origin: Vec3,
    direction: Vec3,
    [vertex, b, c]: [Vec3; 3],
    double_sided: bool,
) -> Option<f32> {
    let edge1 = b - vertex;
    let edge2 = c - vertex;
    let cross = direction.cross(edge2);
    let determinant = edge1.dot(cross);
    if !determinant.is_finite() || determinant.abs() < 1e-7 || !double_sided && determinant < 0.0 {
        return None;
    }
    let offset = origin - vertex;
    let u = offset.dot(cross) / determinant;
    let perpendicular = offset.cross(edge1);
    let v = direction.dot(perpendicular) / determinant;
    let distance = edge2.dot(perpendicular) / determinant;
    (u >= 0.0 && v >= 0.0 && u + v <= 1.0 && distance >= 0.0 && distance.is_finite())
        .then_some(distance)
}
