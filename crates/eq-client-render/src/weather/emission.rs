//! Particle birth and lifetime rules, independent of the draw schedule.
use bevy::math::Vec3;
use eq_client_assets::precipitation::{self, Definitions, KINDS};
use eq_client_core::movement::CollisionWorld;
use std::collections::VecDeque;

// eqgame.exe 0x4c3336; EQGraphicsDX9.dll 0x1006e050.
pub(super) const POOL: usize = 7500;
const COUNT: f32 = 7500.0;
#[derive(Clone, Copy, Debug)]
pub(super) struct Request {
    /// None retains the current type for the SDK's kind-less clear report \[I\].
    pub kind: Option<u8>,
    pub target: f32,
    pub revision: u64,
}
pub(super) struct Particles {
    pub active: VecDeque<Drop>,
    cached: VecDeque<Drop>,
    free_ages: VecDeque<f32>,
    pub density: f32,
    target: f32,
    pub kind: Option<u8>,
    report: Option<u64>,
    random: Random,
    invalidated: bool,
}
impl Default for Particles {
    fn default() -> Self {
        Self {
            active: VecDeque::new(),
            cached: VecDeque::new(),
            free_ages: VecDeque::from(vec![0.0; POOL]),
            density: 0.0,
            target: 0.0,
            kind: None,
            report: None,
            random: Random::default(),
            invalidated: false,
        }
    }
}
#[derive(Clone, Debug)]
pub(super) struct Drop {
    pub kind: usize,
    pub variant: usize,
    pub position: Vec3,
    pub stop: Vec3,
    pub speed: f32,
    initial_speed: f32,
    pub age: f32,
    pub contact: Option<(usize, f32)>,
    pub splashing: bool,
    dirty: bool,
}
impl Particles {
    fn request(&mut self, request: Request) {
        if self.report == Some(request.revision) {
            return;
        }
        self.report = Some(request.revision);
        // EQGraphicsDX9.dll 0x1006ba10-0x1006ba5c. Only the current
        // value is clamped at setter admission; target remains unbounded.
        self.density = if self.density < 0.001 {
            0.0
        } else {
            self.density.min(1.0)
        };
        self.target = request.target;
        if request.kind.is_some() && request.kind != self.kind {
            // eqgame.exe 0x4c386d-0x4c3876.
            self.free_ages
                .extend(self.active.drain(..).map(|drop| drop.age));
            self.kind = request.kind;
        }
        // EQGraphicsDX9.dll 0x1006c6ed-0x1006c6fa; old cached paths are
        // discarded when the ordinary caller resupplies direction.
        self.free_ages
            .extend(self.cached.drain(..).map(|drop| drop.age));
        self.invalidated = true;
    }
    pub fn step(
        &mut self,
        definitions: &Definitions,
        request: Request,
        origin: Vec3,
        scalar: f32,
        world: Option<&CollisionWorld>,
        dt: f32,
    ) {
        self.request(request);
        if !dt.is_finite() || dt <= 0.0 {
            return;
        }
        let dirty = std::mem::take(&mut self.invalidated);
        // EQGraphicsDX9.dll 0x1006b9b0-0x1006ba0d. This is an emission
        // ramp; neither existing-particle alpha nor the target is clamped.
        self.density += (self.target - self.density).clamp(-0.25 * dt, 0.25 * dt);
        let budget = budget(self.kind, self.density, dt);
        let mut allocated = 0;
        for _ in 0..budget.min(10) {
            let age = if let Some(age) = self.free_ages.pop_front() {
                age
            } else if let Some(drop) = self.cached.pop_front() {
                drop.age
            } else {
                break;
            };
            let Some(drop) = self.birth(definitions, origin, scalar, world, age) else {
                self.free_ages.push_back(age);
                break;
            };
            self.active.push_back(drop);
            allocated += 1;
        }
        // EQGraphicsDX9.dll 0x1006e0d1-0x1006e0e8. Remaining budget
        // restarts only cached inactive records; never steals an active drop.
        let rest = budget.saturating_sub(allocated).min(self.cached.len());
        for _ in 0..rest {
            let Some(mut drop) = self.cached.pop_front() else {
                break;
            };
            if !self.restart(&mut drop, definitions) {
                self.free_ages.push_back(drop.age);
                break;
            }
            self.active.push_back(drop);
        }
        for _ in 0..self.active.len() {
            let Some(mut drop) = self.active.pop_front() else {
                break;
            };
            drop.dirty |= dirty;
            if drop.advance(definitions, dt) {
                self.active.push_back(drop);
            } else if !drop.dirty {
                self.cached.push_back(drop);
            } else {
                self.free_ages.push_back(drop.age);
            }
        }
        // EQGraphicsDX9.dll 0x1006c3e0-0x1006c47e. This bounds cached
        // stop points; it is not a radial fade applied to visible sprites.
        for _ in 0..self.cached.len() {
            let Some(drop) = self.cached.pop_front() else {
                break;
            };
            if drop.position.distance_squared(origin) <= 40_000.0 {
                self.cached.push_back(drop);
            } else {
                self.free_ages.push_back(drop.age);
            }
        }
    }
    fn birth(
        &mut self,
        definitions: &Definitions,
        origin: Vec3,
        scalar: f32,
        world: Option<&CollisionWorld>,
        age: f32,
    ) -> Option<Drop> {
        let kind = usize::from(self.kind?);
        let data = definitions.kinds.get(kind)?;
        if data.falling.is_empty() {
            return None;
        }
        let a = self.random.unit();
        let b = self.random.unit();
        let c = self.random.unit();
        let position = spawn(origin, scalar, [a, b, c]);
        let contact = self.contact(definitions, kind);
        let variant = self.random.index(data.falling.len());
        let falling = data.falling.get(variant)?;
        // EQGraphicsDX9.dll 0x1006deb7-0x1006dfa5.
        let speed = (1.0 - a).powi(2) * falling.max_speed;
        Some(Drop {
            kind,
            variant,
            position,
            stop: stop(position, world),
            speed,
            initial_speed: speed,
            age,
            contact,
            splashing: false,
            dirty: false,
        })
    }
    fn contact(&mut self, definitions: &Definitions, kind: usize) -> Option<(usize, f32)> {
        let choices = &definitions.kinds.get(kind)?.splashing;
        if choices.is_empty() {
            return None;
        }
        let variant = self.random.index(choices.len());
        let splash = choices.get(variant)?;
        // EQGraphicsDX9.dll 0x1006df61-0x1006df77: equality keeps Life.
        (self.random.unit() <= splash.chance).then_some((variant, splash.life))
    }
    fn restart(&mut self, drop: &mut Drop, definitions: &Definitions) -> bool {
        let Some(data) = definitions.kinds.get(drop.kind) else {
            return false;
        };
        if data.falling.is_empty() {
            return false;
        }
        // EQGraphicsDX9.dll 0x1006c590-0x1006c6a0, 0x1006c000.
        drop.position = drop.stop + Vec3::Y * (40.0 + 100.0 * self.random.unit());
        drop.contact = self.contact(definitions, drop.kind);
        drop.variant = self.random.index(data.falling.len());
        drop.speed = drop.initial_speed;
        drop.splashing = false;
        true
    }
}
impl Drop {
    #[cfg(test)]
    pub(super) fn fixture(position: Vec3, stop: Vec3, contact: Option<(usize, f32)>) -> Self {
        Self {
            kind: 0,
            variant: 0,
            position,
            stop,
            speed: 1.0,
            initial_speed: 1.0,
            age: 0.0,
            contact,
            splashing: false,
            dirty: false,
        }
    }

    pub fn advance(&mut self, definitions: &Definitions, dt: f32) -> bool {
        self.age += dt;
        if self.splashing {
            let Some((_, life)) = &mut self.contact else {
                return false;
            };
            *life -= dt;
            return *life > 0.0;
        }
        let Some(falling) = definitions
            .kinds
            .get(self.kind)
            .and_then(|kind| kind.falling.get(self.variant))
        else {
            return false;
        };
        // eqgame.exe 0x4c37c5; EQGraphicsDX9.dll 0x1006c6b0.
        self.position.y -=
            precipitation::advance(&mut self.speed, falling.acceleration, falling.max_speed, dt);
        if self.position.y <= self.stop.y {
            self.position = self.stop;
            self.age = 0.0;
            self.splashing = true;
            return self.contact.is_some_and(|(_, life)| life > 0.0);
        }
        true
    }
}
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn budget(kind: Option<u8>, density: f32, dt: f32) -> usize {
    // Every configured type emits; 255 and no type do not
    // (EQGraphicsDX9.dll 0x1006ba60-0x1006bb27, 0x1006e080-0x1006e0d1).
    if kind.is_none_or(|kind| usize::from(kind) >= KINDS.len()) {
        return 0;
    }
    // EQGraphicsDX9.dll 0x1006e085-0x1006e0b5. Rust's saturating cast
    // only bounds impossible/negative work; it does not constrain the target.
    (COUNT * density * dt + 0.5).trunc().max(0.0) as usize
}
fn spread(t: f32) -> f32 {
    if t > 0.75 {
        4.0 * (t - 0.75) + 1.0
    } else if t < -0.75 {
        4.0 * (t + 0.75) - 1.0
    } else {
        t
    }
}
fn spawn(origin: Vec3, scalar: f32, [a, b, c]: [f32; 3]) -> Vec3 {
    // EQGraphicsDX9.dll 0x1006dd76-0x1006df1a.
    let angle = (scalar + 128.0 * spread(2.0 * b - 1.0)).rem_euclid(512.0);
    let radius = 200.0 * a;
    let (sin, cos) = trig(angle);
    origin + Vec3::new(sin * radius, 40.0 + 100.0 * a * c, -cos * radius)
}
#[allow(clippy::cast_possible_truncation)]
fn trig(angle: f32) -> (f32, f32) {
    // EQGraphicsDX9.dll 0x10184430-0x101844f9, 0x101848a0.
    // [I] Rust's table initialization may differ at the last bit from x87
    // fcos. The 512-entry/cardinal/interpolation mechanism is retained.
    fn value(index: f32) -> f32 {
        match index.rem_euclid(512.0) {
            x if x.abs() < f32::EPSILON => 1.0,
            x if (x - 128.0).abs() < f32::EPSILON || (x - 384.0).abs() < f32::EPSILON => 0.0,
            x if (x - 256.0).abs() < f32::EPSILON => -1.0,
            x => (f64::from(x) * std::f64::consts::TAU / 512.0).cos() as f32,
        }
    }
    let index = angle.floor();
    let fraction = angle - index;
    let interpolate = |index| {
        let left = value(index);
        left + (value(index + 1.0) - left) * fraction
    };
    (interpolate(index - 128.0), interpolate(index))
}
pub(super) fn stop(position: Vec3, world: Option<&CollisionWorld>) -> Vec3 {
    // EQGraphicsDX9.dll 0x1006dbe7-0x1006dcfa.
    let start = position + Vec3::Y * 500.0;
    let distance = world
        .and_then(|world| world.ray_distance(start, Vec3::NEG_Y, 1000.0))
        .unwrap_or(1000.0);
    // EQGraphicsDX9.dll 0x1018f600 normalizes the scaled ray, then
    // backs off .001 world unit before the separately added +.05 offset.
    Vec3::new(
        position.x,
        start.y - (distance - 0.001).max(0.0) + 0.05,
        position.z,
    )
}
#[derive(Default)]
struct Random(u32);
impl Random {
    fn next(&mut self) -> u16 {
        // EQGraphicsDX9.dll 0x101aab42. [I] The process-shared CRT seed
        // initialization is unresolved; this renderer owns a local stream.
        self.0 = self.0.wrapping_mul(214_013).wrapping_add(2_531_011);
        u16::try_from((self.0 >> 16) & 32767).expect("15-bit random value")
    }
    fn unit(&mut self) -> f32 {
        f32::from(self.next()) / 32767.0
    }
    fn index(&mut self, count: usize) -> usize {
        usize::from(self.next()) % count
    }
}
#[cfg(test)]
mod tests;
