//! The body that walks a collision world: the one place that says which
//! body model a world's queries use.
//!
//! There are two models. The older capsule stands in wherever no model
//! adapter is read `[I]`: every generation but Titanium, and the Titanium
//! postures with no moving adapter (sitting, lying, looting). The Titanium
//! body sphere is the program's own: its sphere shapes every sweep, and
//! with its room (the floor and ceiling probes and the room a posture
//! needs) it is the coupled mover that resolves a whole move at once.
//! A sphere without its room is a geometry-only view: it shapes sweeps and
//! selects no mover. A posture's collision height overrides the capsule's
//! height and the carrier filter's, whichever model is in use.
use super::{BodySphere, body_response::Room};

/// A world's body. A clone of the world carries it unchanged.
#[derive(Clone, Copy, Default)]
pub(super) struct Body {
    height: Option<f32>,
    clears: Option<f32>,
    sphere: Option<BodySphere>,
    room: Option<Room>,
}

impl Body {
    /// The body sphere, where the world's sweeps use one.
    pub(super) const fn sphere(self) -> Option<BodySphere> {
        self.sphere
    }

    /// The room probes, where they are known.
    pub(super) const fn room(self) -> Option<Room> {
        self.room
    }

    /// The room probes, to adjust for a posture trial.
    pub(super) const fn room_mut(&mut self) -> Option<&mut Room> {
        self.room.as_mut()
    }

    /// The coupled mover's sphere and room: both, or the capsule's strides
    /// and the airborne controller's own floor are used.
    pub(super) fn coupled(self) -> Option<(BodySphere, Room)> {
        self.sphere.zip(self.room)
    }

    /// Whether two bodies meet a swimmer's solids alike. The lift is left out:
    /// it follows the origin's region, which each move reads again.
    pub(super) fn swims_as(self, other: Self) -> bool {
        let shape = |body: Self| {
            body.sphere
                .map(|sphere| (sphere.radius(), sphere.origin_height()))
        };
        self.height == other.height && shape(self) == shape(other)
    }

    /// How far over the feet the capsule starts: what is lower never meets it.
    pub(super) fn base(self) -> f32 {
        self.clears.unwrap_or(super::LIFT)
    }

    /// Whether it meets faces from their front alone: the program's own body,
    /// or the capsule that stands for it.
    pub(super) const fn one_sided(self) -> bool {
        self.sphere.is_some() || self.clears.is_some()
    }

    /// The height a capsule query and the carrier filter use.
    pub(super) fn height_or(self, given: f32) -> f32 {
        self.height.unwrap_or(given)
    }

    /// How close a sweep may come to a face: the sphere stops on it, the
    /// capsule keeps its skin.
    pub(super) const fn skin(self) -> f32 {
        if self.sphere.is_some() {
            0.0
        } else {
            super::SKIN
        }
    }

    pub(super) const fn set_height(&mut self, height: Option<f32>) {
        self.height = height;
    }

    pub(super) const fn set_clears(&mut self, clears: Option<f32>) {
        self.clears = clears;
    }

    pub(super) const fn set_sphere(&mut self, sphere: Option<BodySphere>) {
        self.sphere = sphere;
    }

    pub(super) const fn set_room(&mut self, room: Option<Room>) {
        self.room = room;
    }
}
