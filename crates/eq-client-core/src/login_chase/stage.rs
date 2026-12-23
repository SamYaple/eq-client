//! The stage: the piece of ground the chase stays on, and the camera that
//! stands still before it. The ground is picked so that all of it lies in the
//! part of the window the login form leaves clear, with nothing in the way.
use super::{Clear, Spot};
use crate::movement::CollisionWorld;
use glam::{Vec2, Vec3};
use std::f32::consts::TAU;

/// How far off the camera would stand, which says how large a stage the
/// window has room for; and the nearest and farthest it stands to draw it.
const USUAL: f32 = 42.0;
const NEAREST: f32 = 24.0;
const FARTHEST: f32 = 100.0;
/// The least and most the stage reaches to either side of its middle, and the
/// same away from the camera, as a share of that.
const ACROSS: (f32, f32) = (13.0, 28.0);
const DEEP: f32 = 0.9;
/// How tall and how far to a side a body may reach and still be drawn whole
/// at the stage's edge.
const TALL: f32 = 8.0;
pub(super) const REACH: f32 = 3.0;
/// How much of a stage must be open and in view, for a window of an odd shape
/// or a zone file that differs from the one the spot was picked in.
const OPEN: f32 = 0.55;
/// How near the camera, as a share of the way to the stage, something solid
/// spoils the picture, and how much each such place in it is minded.
const LOOMING: f32 = 0.35;
const SPOILS: f32 = 0.12;
/// The most the ground of a stage rises or falls from its middle.
const UNEVEN: f32 = 16.0;
/// How far over the ground the camera stays at least.
const OVER: f32 = 2.0;
/// The height of a body the camera must see.
const CHEST: f32 = 3.5;
/// How near the camera nobody in sight comes.
const NEAR: f32 = 10.0;

/// What a camera sees: where in the picture a place is drawn, right and up
/// from the middle for each unit ahead.
#[derive(Clone, Copy, Debug)]
struct Picture {
    eye: Vec3,
    ahead: Vec3,
    right: Vec3,
    up: Vec3,
}

impl Picture {
    fn new(eye: Vec3, look_at: Vec3) -> Self {
        let ahead = (look_at - eye).normalize_or(Vec3::NEG_Z);
        let right = ahead.cross(Vec3::Y).normalize_or(Vec3::X);
        Self {
            eye,
            ahead,
            right,
            up: right.cross(ahead),
        }
    }

    /// Where `point` is drawn, and how far ahead it is; None behind the camera.
    fn at(&self, point: Vec3) -> Option<(Vec2, f32)> {
        let from = point - self.eye;
        let deep = from.dot(self.ahead);
        (deep > 1.0).then(|| {
            let place = Vec2::new(from.dot(self.right), from.dot(self.up)) / deep;
            (place, deep)
        })
    }
}

/// The ground the chase stays on and the camera before it.
#[derive(Clone, Debug)]
pub(super) struct Stage {
    middle: Vec3,
    /// To the picture's right and away from the camera, along the ground.
    across: Vec3,
    deep: Vec3,
    /// How far it reaches along each, as an ellipse.
    half: Vec2,
    pitch: f32,
    low: f32,
    off: f32,
    /// Places round its edge, on the ground.
    rim: Vec<Vec3>,
    clear: Clear,
    eye: Vec3,
    look_at: Vec3,
}

impl Stage {
    /// The stage at `spot`, for this part of the window; None where the ground
    /// there isn't open.
    pub(super) fn new(ground: &CollisionWorld, spot: &Spot, clear: Clear) -> Option<Self> {
        let at = Vec3::from_array(spot.at);
        if !at.is_finite() {
            return None;
        }
        let middle = at.with_y(ground.ground(at, UNEVEN, UNEVEN)?);
        let away = Vec3::new(spot.bearing.sin(), 0.0, spot.bearing.cos());
        let wide = (clear.half() * USUAL * 0.9 - REACH).clamp(ACROSS.0, ACROSS.1);
        let mut stage = Self {
            middle,
            across: away.cross(Vec3::Y),
            deep: away,
            half: Vec2::new(wide, wide * DEEP),
            pitch: spot.pitch,
            low: spot.low.clamp(0.0, 1.0),
            off: spot.off.clamp(NEAREST, FARTHEST),
            rim: Vec::new(),
            clear,
            eye: middle,
            look_at: middle,
        };
        stage.rim = (0..12_u8)
            .map(|step| {
                let (up, along) = (f32::from(step) * TAU / 12.0).sin_cos();
                let place = stage.place(Vec2::new(along, up), 0.0);
                let floor = ground.ground(place, UNEVEN, UNEVEN).unwrap_or(middle.y);
                place.with_y(floor)
            })
            .collect();
        stage.draw_in(clear);
        (stage.worth(ground) >= OPEN).then_some(stage)
    }

    /// A place on it, from its middle to its edge at 1, at its middle's height.
    /// The edge is nearer for a body reaching `beyond` a person's reach.
    pub(super) fn place(&self, at: Vec2, beyond: f32) -> Vec3 {
        let at = at * self.room(beyond);
        self.middle + self.across * at.x + self.deep * at.y
    }

    /// How far such a body has room to go to each side of the middle.
    fn room(&self, beyond: f32) -> Vec2 {
        (self.half - beyond).max(Vec2::splat(4.0))
    }

    /// Places the camera so that all of it is drawn in this part of the
    /// window, no farther off than that and the spot take.
    pub(super) fn draw_in(&mut self, clear: Clear) {
        self.clear = clear;
        let mut off = self.off;
        loop {
            let fits = self.stand(off);
            if fits || off >= FARTHEST {
                return;
            }
            off += 1.0;
        }
    }

    /// Stands the camera this far off, the stage in the middle of the clear
    /// part or `low` in it. Gives whether all of it is in there.
    fn stand(&mut self, off: f32) -> bool {
        let focus = self.middle + Vec3::Y * CHEST;
        let toward = self.deep * self.pitch.cos() - Vec3::Y * self.pitch.sin();
        self.eye = focus - toward * off;
        let up = self.across.cross(toward);
        let low = Vec2::new(self.clear.left, -self.clear.up);
        let high = Vec2::new(self.clear.right, self.clear.up);
        let mut aim = (low + high) / 2.0;
        // Turning the camera moves everything a little, so it takes a few.
        for _ in 0..4 {
            self.look_at = focus - (self.across * aim.x + up * aim.y) * off;
            let Some((least, most)) = self.drawn() else {
                return false;
            };
            aim += (low + high - least - most) / 2.0;
            let spare = (high.y - low.y) - (most.y - least.y);
            aim.y -= self.low * spare.max(0.0) / 2.0;
        }
        self.drawn().is_some_and(|(least, most)| {
            least.cmpge(low - 0.01).all() && most.cmple(high + 0.01).all()
        })
    }

    /// The part of the picture bodies at its edge take.
    fn drawn(&self) -> Option<(Vec2, Vec2)> {
        let picture = self.picture();
        let mut span = (Vec2::INFINITY, Vec2::NEG_INFINITY);
        for place in &self.rim {
            for point in [*place, *place + Vec3::Y * TALL] {
                let (at, deep) = picture.at(point)?;
                let reach = Vec2::X * REACH / deep;
                span = (span.0.min(at - reach), span.1.max(at + reach));
            }
        }
        Some(span)
    }

    fn picture(&self) -> Picture {
        Picture::new(self.eye, self.look_at)
    }

    /// How good a stage it is: how much of its ground is open and in view,
    /// less what stands before the camera.
    fn worth(&self, ground: &CollisionWorld) -> f32 {
        let over = ground.ground(self.eye, 0.0, 400.0);
        if over.is_none_or(|floor| self.eye.y - floor < OVER) {
            return 0.0;
        }
        let (mut open, mut all) = (0_u8, 0_u8);
        for (rings, places) in [(0.0, 1_u8), (0.35, 6), (0.7, 10), (1.0, 14)] {
            for step in 0..places {
                let (up, along) = (f32::from(step) * TAU / f32::from(places)).sin_cos();
                let place = self.place(Vec2::new(along, up) * rings, 0.0);
                all += 1;
                let floor = ground.ground(place, UNEVEN, UNEVEN);
                open += u8::from(floor.is_some_and(|floor| {
                    let feet = place.with_y(floor);
                    ground.liquid_at(feet + Vec3::Y * 0.5).is_none() && self.sees(ground, feet)
                }));
            }
        }
        let picture = self.picture();
        let far = (self.look_at - self.eye).length() * LOOMING;
        let wide = -self.clear.left;
        let spoiled = [-0.95, -0.5, 0.0, 0.5, 0.95]
            .into_iter()
            .flat_map(|x| [-0.8, 0.0, 0.8].map(|y| Vec2::new(x * wide, y * self.clear.up)))
            .filter(|at| {
                let way = picture.ahead + picture.right * at.x + picture.up * at.y;
                ground
                    .ray_distance(self.eye, way.normalize(), far)
                    .is_some()
            })
            .fold(0.0, |spoiled, _| spoiled + SPOILS);
        f32::from(open) / f32::from(all) - spoiled
    }

    /// Whether the ground at `feet` is on it, for a body reaching `beyond` a
    /// person's reach.
    pub(super) fn holds(&self, feet: Vec3, beyond: f32) -> bool {
        let from = feet - self.middle;
        let at = Vec2::new(from.dot(self.across), from.dot(self.deep)) / self.room(beyond);
        at.length_squared() <= 1.0 && from.y.abs() <= UNEVEN
    }

    /// Whether nothing solid hides a body standing at `feet` from the camera.
    pub(super) fn sees(&self, ground: &CollisionWorld, feet: Vec3) -> bool {
        let way = feet + Vec3::Y * CHEST - self.eye;
        way.try_normalize().is_some_and(|toward| {
            ground
                .ray_distance(self.eye, toward, way.length() * 0.98)
                .is_none()
        })
    }

    /// Whether a body reaching `reach` to any side is out of the window at
    /// `feet`.
    pub(super) fn out_of_sight(&self, feet: Vec3, reach: f32) -> bool {
        // The window's sides are as far from the picture's middle.
        let side = -self.clear.left;
        self.picture()
            .at(feet)
            .is_none_or(|(at, deep)| at.x.abs() - reach / deep > side)
    }

    /// The part of the window it is drawn in.
    pub(super) const fn clear(&self) -> Clear {
        self.clear
    }

    /// Whether a body reaching `reach` to any side stands so near the camera at
    /// `feet` that it would fill the picture.
    pub(super) fn looms(&self, feet: Vec3, reach: f32) -> bool {
        let deep = (feet - self.eye).with_y(0.0).dot(self.deep);
        deep < NEAR + reach
    }

    /// A way along the ground: across the picture and away from the camera.
    pub(super) fn way(&self, along: Vec2) -> Vec3 {
        self.across * along.x + self.deep * along.y
    }

    /// Where the camera is and what it looks at.
    pub(super) const fn camera(&self) -> (Vec3, Vec3) {
        (self.eye, self.look_at)
    }
}
