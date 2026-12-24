//! The collision library's searches, for the shapes that have no exact sum of
//! their own ([`super::sphere_contact`] has the ball's). They close in on the
//! answer in steps, and on rare numbers a step has no size left: the library
//! then asserts (parry3d 0.30.2, `point_tetrahedron.rs`), which would close
//! the client. Here that is [`Unsupported`], the answer each caller already
//! takes for "not known": the body stays where it is for that step.
//!
//! Every such search goes through here.
use parry3d::{
    math::{Pose, Vector},
    query::{self, Contact, DefaultQueryDispatcher, ShapeCastHit, ShapeCastOptions, Unsupported},
    shape::{CompositeShape, CompositeShapeRef, Shape},
};
use std::panic::{AssertUnwindSafe, catch_unwind};

/// Nothing outlives a search that stopped, so nothing is left half done.
fn asked<T>(search: impl FnOnce() -> Result<T, Unsupported>) -> Result<T, Unsupported> {
    catch_unwind(AssertUnwindSafe(search)).unwrap_or(Err(Unsupported))
}

/// Where a shape that moves first meets one at rest.
pub(super) fn cast(
    pose: &Pose,
    velocity: Vector,
    shape: &dyn Shape,
    (at, other): (&Pose, &dyn Shape),
    options: ShapeCastOptions,
) -> Result<Option<ShapeCastHit>, Unsupported> {
    asked(|| query::cast_shapes(pose, velocity, shape, at, Vector::ZERO, other, options))
}

/// The same against the parts of `parts`, both in its frame.
pub(super) fn cast_onto_parts(
    pose: &Pose,
    velocity: Vector,
    shape: &dyn Shape,
    parts: &dyn CompositeShape,
    options: ShapeCastOptions,
) -> Result<Option<ShapeCastHit>, Unsupported> {
    asked(|| {
        let hit = CompositeShapeRef(parts).cast_shape(
            &DefaultQueryDispatcher,
            pose,
            velocity,
            shape,
            options,
        );
        Ok(hit.map(|(_, hit)| hit.swapped()))
    })
}

/// How two shapes touch, where they are within `range`.
pub(super) fn contact(
    pose: &Pose,
    shape: &dyn Shape,
    (at, other): (&Pose, &dyn Shape),
    range: f32,
) -> Result<Option<Contact>, Unsupported> {
    asked(|| query::contact(pose, shape, at, other, range))
}

/// Whether two shapes overlap.
pub(super) fn overlap(
    pose: &Pose,
    shape: &dyn Shape,
    (at, other): (&Pose, &dyn Shape),
) -> Result<bool, Unsupported> {
    asked(|| query::intersection_test(pose, shape, at, other))
}

#[cfg(test)]
mod tests {
    use super::*;
    use parry3d::shape::{Ball, Triangle};

    /// The numbers of a floor check on a walk down a 45 degree slope that
    /// closed the client.
    #[test]
    fn a_search_that_stops_short_is_an_answer_not_known() {
        let slope = Triangle::new(
            Vector::new(-40.0, 40.0, -40.0),
            Vector::new(40.0, -40.0, 40.0),
            Vector::new(40.0, -40.0, -40.0),
        );
        let options = ShapeCastOptions {
            max_time_of_impact: 32_795.555,
            target_distance: 0.0,
            stop_at_penetration: false,
            compute_impact_geometry_on_penetration: true,
        };
        let hit = cast(
            &Pose::translation(-21.956_772, 28.553_267, -21.956_78),
            -Vector::Y,
            &Ball::new(0.3),
            (&Pose::IDENTITY, &slope),
            options,
        );
        assert!(hit.is_err(), "{hit:?}");
    }
}
