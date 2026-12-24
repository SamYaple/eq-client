//! Script consent is separate from the session's ability to simulate falls.
//! These disposable probes use the movement controller and landing cost;
//! they never advance accepted movement or authorize a network request.
use crate::{self as motion, PlayerBody};
use eq_client_assets::ui::InstalledClient;
use eq_client_core::{
    movement::{
        AirborneController, CollisionWorld, Landing, Leap, MAX_GROUNDED_STEP, VerticalPhysics,
    },
    world::ClientWorld,
};
use glam::Vec3;

/// A known damaging drop that the run did not allow.
pub const TOO_HIGH: &str = "drop too high; use with_drops(True) to allow known damaging drops";
const UNKNOWN_LANDING: &str = "drop has no verified landing";
const UNKNOWN_COST: &str = "drop damage is unavailable";
const SLICE: f32 = 0.05;
const FORECAST_STEPS: usize = 200;
/// How far beside a leg its forecast still says what a walk along it does.
const STRAY: f32 = 4.0;

/// The exact next input's displacement and physical body, or a short slice
/// of a route leg. A forecast owns a clone of the airborne state.
#[derive(Clone, Copy)]
pub struct Probe {
    /// Where the body's feet are before the input.
    pub feet: Vec3,
    /// The displacement the input asks for.
    pub delta: Vec3,
    /// How long the input lasts, in seconds.
    pub seconds: f32,
    /// The body's collision height.
    pub height: f32,
    /// How far into the input, in seconds, it takes a jump, if it does.
    pub jump: Option<f32>,
    /// The vertical physics the fall is forecast with.
    pub physics: VerticalPhysics,
}

struct Forecast {
    next: Vec3,
    landing: Option<Vec3>,
}

/// What a forecast moves the body by.
struct Course<'a> {
    collision: &'a CollisionWorld,
    world: &'a ClientWorld,
    client: InstalledClient,
    physics: VerticalPhysics,
    height: f32,
    /// What the keys still move the body by in each slice after the input.
    steering: Vec3,
}

impl Course<'_> {
    fn step(
        &self,
        trial: &mut AirborneController,
        feet: Vec3,
        delta: Vec3,
        seconds: f32,
        jump: Option<f32>,
    ) -> Vec3 {
        motion::fall_step_pressed(
            trial,
            self.collision,
            self.physics,
            self.client.falls().map(|_| self.physics.reach()),
            feet,
            delta,
            seconds,
            self.height,
            jump,
            true,
            None,
        )
    }

    /// Where a fall from `at` ends. None where nothing ends it.
    fn end(&self, mut trial: AirborneController, mut at: Vec3) -> Option<End> {
        (0..FORECAST_STEPS).find_map(|_| {
            at = self.step(&mut trial, at, self.steering, SLICE, None);
            if self.collision.in_liquid(at) {
                return Some(End::Water);
            }
            trial.take_landing().map(|landing| End::Floor(at, landing))
        })
    }

    /// Whether a fall may hurt that landed here at the end of its `flight`. The
    /// keys still move the body in the last slice, so it may land up to two of
    /// them further along: on a floor that goes on down, or past an edge, and
    /// falls on from there.
    fn may_hurt(&self, flight: &Flight, (at, landing): (Vec3, Landing)) -> bool {
        let further = 2.0 * flight.drift;
        let near = MAX_GROUNDED_STEP + 2.0 * further.length();
        let deep = |at: Vec3, landing: Landing| {
            let floor = self.collision.ground(at + further, near, near)?;
            Some(self.fallen(flight.brushed, landing) + (at.y - floor).max(0.0))
        };
        let harms = |deep| motion::may_hurt(self.client, self.world, self.physics, deep);
        if let Some(deep) = deep(at, landing) {
            return harms(deep);
        }
        match self.end(flight.aloft.clone(), at + further) {
            None => true,
            Some(End::Water) => false,
            Some(End::Floor(at, landing)) => deep(at, landing).is_none_or(harms),
        }
    }

    /// How deep a fall this landing counts as. When in a slice the body left the
    /// brink it `brushed` says by how much that held it up, and so whether it
    /// comes a slice's gravity faster.
    fn fallen(&self, brushed: bool, landing: Landing) -> f32 {
        if brushed {
            let slower = |speed| speed < landing.impact_speed + 0.1;
            self.physics.harmless_fall(f32::MAX, slower)
        } else {
            landing.fall_distance
        }
    }
}

/// Where a fall ends.
enum End {
    Water,
    Floor(Vec3, Landing),
}

/// What a forecast's slices in the air tell of how else the fall may end, when
/// the body's own samples are cut otherwise.
struct Flight {
    /// The body before the last slice.
    aloft: AirborneController,
    /// Horizontal travel in the last airborne slice before landing.
    drift: Vec3,
    /// Whether something held it up on the way, as the brink does that it rolls
    /// over.
    brushed: bool,
}

impl Flight {
    /// Takes in a slice that `moved` the body.
    fn take(&mut self, moved: Vec3) {
        self.drift = moved.with_y(0.0);
        self.brushed |= moved.y > self.aloft.velocity() * SLICE + 0.05;
    }
}

/// Check a proposal before it mutates the live controller. Even consent
/// cannot turn an unknown landing/cost into a traversable route.
///
/// # Errors
///
/// The reason the input may not be taken: its landing or its cost is
/// unknown, or the drop does damage and was not allowed.
pub fn input(
    collision: &CollisionWorld,
    world: &ClientWorld,
    client: InstalledClient,
    previous: Option<&AirborneController>,
    probe: Probe,
    allowed: bool,
) -> Result<Vec3, &'static str> {
    forecast(collision, world, client, previous, probe, allowed).map(|forecast| forecast.next)
}

fn forecast(
    collision: &CollisionWorld,
    world: &ClientWorld,
    client: InstalledClient,
    previous: Option<&AirborneController>,
    probe: Probe,
    allowed: bool,
) -> Result<Forecast, &'static str> {
    let Probe {
        feet,
        delta,
        seconds,
        height,
        jump,
        physics,
    } = probe;
    if !feet.is_finite() || !delta.is_finite() || !seconds.is_finite() || seconds <= 0.0 {
        return Err(UNKNOWN_LANDING);
    }
    let mut trial = previous.cloned().unwrap_or_default();
    let _ = trial.take_landing(); // A prior sample's report is not this forecast's contact.
    let course = Course {
        collision,
        world,
        client,
        physics,
        height,
        steering: if physics.steers_in_air {
            delta / seconds * SLICE
        } else {
            Vec3::ZERO
        },
    };
    let aloft = trial.clone();
    let next = course.step(&mut trial, feet, delta, seconds, jump);
    let mut at = next;
    let mut before = None;
    let mut flight = Flight {
        aloft,
        drift: (next - feet).with_y(0.0) * (SLICE / seconds),
        brushed: false,
    };
    // The first landing is not the end where the body goes on from it, as one
    // that runs down a slope does.
    let mut landed = None;
    for _ in 0..FORECAST_STEPS {
        if !at.is_finite() {
            return Err(UNKNOWN_LANDING);
        }
        // The existing landing-cost rule makes mapped liquid entry free.
        // It ends this fall-risk forecast, without claiming solid support.
        let wet = collision.in_liquid(at);
        let landing = trial.take_landing().or_else(|| {
            wet.then(|| Landing {
                fall_distance: trial.peak().map_or(0.0, |peak| (peak - at.y).max(0.0)),
                impact_speed: (-trial.velocity()).max(0.0),
            })
        });
        if let Some(landing) = landing {
            let cost =
                motion::landing_cost(client, collision, at, landing, world).ok_or(UNKNOWN_COST)?;
            if !allowed && (cost.damage > 0 || !wet && course.may_hurt(&flight, (at, landing))) {
                return Err(TOO_HIGH);
            }
            landed = landed.or(Some(at));
            flight.brushed = false;
            if wet {
                return Ok(Forecast {
                    next,
                    landing: landed,
                });
            }
        }
        // The body sphere stands on slopes the plain support query calls too
        // steep, and not past an edge that query still reaches back to. Its
        // footing is a still step that stays where it is, but for the hair it
        // goes up and down on a slope: one that crosses an edge is still too,
        // and drifts on from there to fall.
        let still = trial.peak().is_none() && trial.velocity() == 0.0;
        let rested = before.is_some_and(|before: Vec3| {
            let moved = (at - before).abs();
            moved.x.max(moved.z) < 0.01 && moved.y < 0.1
        });
        // A ladder that holds the body is one too, however far up it leads.
        if trial.peak().is_none()
            && (trial.on_ladder()
                || if collision.body_probe().is_some() {
                    rested && still
                } else {
                    collision.support(at).is_some()
                })
        {
            return Ok(Forecast {
                next,
                landing: landed,
            });
        }
        before = Some(at);
        flight.aloft.clone_from(&trial);
        // Native movement keeps its drift without air input. The existing
        // provisional physics can steer, so it forecasts this held input.
        at = course.step(&mut trial, at, course.steering, SLICE, None);
        if trial.peak().is_some() {
            flight.take(at - before.unwrap_or(at));
        }
    }
    Err(UNKNOWN_LANDING)
}

/// Check a leg's collision-resolved path, including its exit. The next
/// actual input is independently checked with its real speed and momentum.
///
/// # Errors
///
/// The reason the leg may not be walked: a landing or a cost on it is
/// unknown, or a drop on it does damage and was not allowed.
pub fn leg(
    collision: &CollisionWorld,
    world: &ClientWorld,
    client: InstalledClient,
    body: PlayerBody,
    from: Vec3,
    to: Vec3,
    allowed: bool,
) -> Result<Vec3, &'static str> {
    let delta = (to - from).with_y(0.0);
    if !delta.is_finite() {
        return Err(UNKNOWN_LANDING);
    }
    let walking_world =
        motion::carrier_walking_world(collision, client, body.feet_offset, false, false);
    let collision = walking_world.as_ref().unwrap_or(collision);
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    // Bounded authored zone coordinates.
    let count = delta.length().ceil().max(1.0) as u32;
    let mut at = from;
    for _ in 0..count {
        let part = (to - at).with_y(0.0).clamp_length_max(1.0);
        if part.length_squared() <= 1e-12 {
            break;
        }
        let physics = physics(collision, world, client, &body, at);
        let next = forecast(
            collision,
            world,
            client,
            None,
            Probe {
                feet: at,
                delta: part,
                seconds: SLICE,
                height: body.height,
                jump: None,
                physics,
            },
            allowed,
        )?;
        let next = next.landing.unwrap_or(next.next);
        if (next - at).length_squared() <= 1e-12 {
            break;
        }
        at = next;
        // Slid off along a hillside, it no longer shows what the leg does.
        let along = delta.normalize_or_zero();
        if (at - from).with_y(0.0).reject_from(along).length() > STRAY {
            break;
        }
    }
    Ok(at)
}

/// The vertical physics of the player's body on foot at `at`.
fn physics(
    collision: &CollisionWorld,
    world: &ClientWorld,
    client: InstalledClient,
    body: &PlayerBody,
    at: Vec3,
) -> VerticalPhysics {
    let posture = world
        .player()
        .and_then(|player| world.posture(player.spawn_id));
    let raised = motion::raised_walk(collision, at, body.height, posture);
    motion::walking(
        motion::physics(client, world.zone_gravity()),
        client,
        body,
        world.player().map_or(0, |player| player.race),
        (raised, raised && collision.in_liquid(at)),
    )
}

/// Whether a running jump, pressed for at `from` with the sample that now goes
/// `stride` in `seconds`, sets the player's own body down on the floor about
/// `to`, unhurt or with leave to take `harm`. They jump at the share `factor` of the speed of a body in good
/// health.
#[must_use]
pub fn leap(
    collision: &CollisionWorld,
    world: &ClientWorld,
    client: InstalledClient,
    body: PlayerBody,
    (from, to): (Vec3, Vec3),
    (stride, seconds, factor): (Vec3, f32, f32),
    harm: bool,
) -> bool {
    let walking = motion::carrier_walking_world(collision, client, body.feet_offset, false, false);
    let collision = walking.as_ref().unwrap_or(collision);
    let mut physics = physics(collision, world, client, &body, from);
    physics.jump_speed *= factor;
    let probe = Probe {
        feet: from,
        delta: stride,
        seconds,
        height: body.height,
        jump: Some(seconds),
        physics,
    };
    lands(collision, world, client, None, probe, (to, harm))
}

/// Whether this input sets the body down on the floor about `to`, unhurt or
/// with leave to take `harm`.
pub(crate) fn lands(
    collision: &CollisionWorld,
    world: &ClientWorld,
    client: InstalledClient,
    previous: Option<&AirborneController>,
    probe: Probe,
    (to, harm): (Vec3, bool),
) -> bool {
    /// How far from where it was to land a jump may end, for the route to take
    /// it as over.
    const ABOUT: f32 = 4.0;
    forecast(collision, world, client, previous, probe, harm)
        .ok()
        .and_then(|forecast| forecast.landing)
        .is_some_and(|landing| {
            (landing.y - to.y).abs() <= eq_client_core::movement::MAX_GROUNDED_STEP
                && (landing - to).with_y(0.0).length() <= ABOUT
        })
}

/// The running jump of the player's body at `speed`, from a stand: flown off
/// the brink of a floor over nothing, with `factor` as for [`leap`]. It goes over
/// gaps they can bear to fall into (`bearable_fall`). None for one who can't
/// jump so.
#[must_use]
pub fn flight(
    world: &ClientWorld,
    client: InstalledClient,
    body: &PlayerBody,
    speed: f32,
    factor: f32,
) -> Option<Leap> {
    /// The first sample from a stand, in slices: the last of them jumps.
    const SLICES: u8 = 2;
    let run = speed * SLICE * f32::from(SLICES - 1);
    let (back, side, deep) = (-1000.0, 1000.0, -1000.0);
    let floor = [
        [back, 0.0, -side],
        [back, 0.0, side],
        [run + 0.01, 0.0, side],
    ];
    let other = [floor[0], floor[2], [run + 0.01, 0.0, -side]];
    let bottom = [[back, deep, -side], [0.0, deep, side], [side, deep, -side]];
    let brink = CollisionWorld::new([floor, other, bottom]).ok()?;
    let mut physics = physics(&brink, world, client, body, Vec3::ZERO);
    physics.jump_speed *= factor;
    let (mut trial, mut at) = (AirborneController::default(), Vec3::ZERO);
    let mut slice = |jump: bool| {
        at = motion::fall_step_pressed(
            &mut trial,
            &brink,
            physics,
            client.falls().map(|_| physics.reach()),
            at,
            Vec3::X * speed * SLICE,
            SLICE,
            body.height,
            jump.then_some(0.0),
            false,
            None,
        );
        at
    };
    for _ in 1..SLICES {
        slice(false);
    }
    let arc = std::array::from_fn(|point| {
        let at = slice(point == 0);
        (at.x - run, at.y)
    });
    // Who misses falls from the height of the jump.
    let leap = Leap::new(run, arc)?;
    Some(leap.over_gaps(motion::bearable_fall(client, world) - leap.rise()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn floor(x: [f32; 2], z: [f32; 2], y: f32) -> [[[f32; 3]; 3]; 2] {
        let (near_left, near_right, far_right, far_left) = (
            [x[0], y, z[0]],
            [x[1], y, z[0]],
            [x[1], y, z[1]],
            [x[0], y, z[1]],
        );
        [
            [near_left, far_right, near_right],
            [near_left, far_left, far_right],
        ]
    }

    fn body() -> PlayerBody {
        PlayerBody {
            feet_offset: 3.75,
            height: 6.5,
            size: 6.0,
        }
    }

    fn physics() -> VerticalPhysics {
        motion::walking(
            motion::physics(InstalledClient::Titanium, None),
            InstalledClient::Titanium,
            &body(),
            1,
            (true, false),
        )
    }

    pub(crate) fn platform(with_floor: bool) -> CollisionWorld {
        let mut triangles = floor([-100.0, 100.0], [-100.0, 0.0], 53.0).to_vec();
        if with_floor {
            triangles.extend(floor([-1000.0, 1000.0], [-1000.0, 1000.0], 0.0));
        }
        CollisionWorld::new(triangles).unwrap()
    }

    fn leaving() -> Probe {
        Probe {
            feet: Vec3::new(0.0, 53.0, -0.1),
            delta: Vec3::Z * 1.5,
            seconds: SLICE,
            height: body().height,
            jump: None,
            physics: physics(),
        }
    }

    #[test]
    fn a_known_damaging_drop_requires_explicit_consent() {
        let collision = platform(true);
        let world = ClientWorld::default();
        let previous = AirborneController::default();
        assert_eq!(
            input(
                &collision,
                &world,
                InstalledClient::Titanium,
                Some(&previous),
                leaving(),
                false
            ),
            Err(TOO_HIGH)
        );
        let permitted = input(
            &collision,
            &world,
            InstalledClient::Titanium,
            Some(&previous),
            leaving(),
            true,
        )
        .unwrap();
        assert!(permitted.z > -0.1);
        assert_eq!(
            previous.peak(),
            None,
            "a forecast cannot advance accepted movement"
        );
        assert_eq!(previous.velocity(), 0.0);
        assert_eq!(previous.drift(), Vec3::ZERO);
    }

    #[test]
    fn consent_cannot_invent_a_landing_below_an_open_edge() {
        let collision = platform(false);
        assert_eq!(
            input(
                &collision,
                &ClientWorld::default(),
                InstalledClient::Titanium,
                None,
                leaving(),
                true
            ),
            Err(UNKNOWN_LANDING)
        );
    }

    #[test]
    fn ordinary_steps_and_slopes_remain_walkable_without_drop_consent() {
        let world = ClientWorld::default();
        let step = CollisionWorld::new(
            floor([-20.0, 0.0], [-20.0, 20.0], 0.0)
                .into_iter()
                .chain(floor([0.0, 20.0], [-20.0, 20.0], 1.5)),
        )
        .unwrap();
        leg(
            &step,
            &world,
            InstalledClient::Titanium,
            body(),
            Vec3::new(-5.0, 0.0, 0.0),
            Vec3::new(5.0, 1.5, 0.0),
            false,
        )
        .unwrap();
        let slope = CollisionWorld::new([
            [[-20.0, 0.0, -20.0], [20.0, 10.0, 20.0], [20.0, 10.0, -20.0]],
            [[-20.0, 0.0, -20.0], [-20.0, 0.0, 20.0], [20.0, 10.0, 20.0]],
        ])
        .unwrap();
        leg(
            &slope,
            &world,
            InstalledClient::Titanium,
            body(),
            Vec3::new(-10.0, 2.5, 0.0),
            Vec3::new(10.0, 7.5, 0.0),
            false,
        )
        .unwrap();
    }

    #[test]
    fn drop_consent_keeps_collision_walls_in_force() {
        let wall = [
            [
                [-100.0, -10.0, 0.0],
                [100.0, 100.0, 0.0],
                [100.0, -10.0, 0.0],
            ],
            [
                [-100.0, -10.0, 0.0],
                [-100.0, 100.0, 0.0],
                [100.0, 100.0, 0.0],
            ],
        ];
        let collision = CollisionWorld::new(
            floor([-100.0, 100.0], [-100.0, 100.0], 53.0)
                .into_iter()
                .chain(wall),
        )
        .unwrap();
        let mut probe = leaving();
        probe.feet.z = -2.0;
        probe.delta.z = 4.0;
        let end = input(
            &collision,
            &ClientWorld::default(),
            InstalledClient::Titanium,
            None,
            probe,
            true,
        )
        .unwrap();
        assert!(end.z < 0.0, "consent walked through a solid wall: {end:?}");
    }

    #[test]
    fn mapped_water_keeps_the_existing_zero_fall_damage_rule() {
        use eq_client_core::movement::{Liquid, Liquids};
        struct Water;
        impl Liquids for Water {
            fn liquid_at(&self, point: Vec3) -> Option<Liquid> {
                (point.y < 25.0).then_some(Liquid::Water)
            }
            fn passes_through(&self, from: Vec3, to: Vec3, liquid: Liquid) -> bool {
                liquid == Liquid::Water && from.y.min(to.y) < 25.0
            }
            fn within(&self, _: Vec3, _: Vec3) -> Option<Box<dyn Liquids>> {
                Some(Box::new(Self))
            }
        }
        let collision = platform(true).with_liquids(Water);
        assert!(
            input(
                &collision,
                &ClientWorld::default(),
                InstalledClient::Titanium,
                None,
                leaving(),
                false
            )
            .is_ok()
        );
    }

    #[test]
    fn an_ordinary_jump_keeps_its_existing_harmless_landing() {
        let collision = CollisionWorld::new(floor([-100.0, 100.0], [-100.0, 100.0], 0.0)).unwrap();
        let mut probe = leaving();
        probe.feet = Vec3::ZERO;
        probe.delta = Vec3::X * 0.5;
        probe.jump = Some(SLICE);
        assert!(
            input(
                &collision,
                &ClientWorld::default(),
                InstalledClient::Titanium,
                None,
                probe,
                false
            )
            .is_ok()
        );
    }

    #[test]
    fn a_previous_landings_pending_report_is_not_costed_as_a_new_drop() {
        let collision = CollisionWorld::new(floor([-100.0, 100.0], [-100.0, 100.0], 0.0)).unwrap();
        let mut previous = AirborneController::default();
        let mut feet = Vec3::Y * 53.0;
        for _ in 0..FORECAST_STEPS {
            feet = previous.step(
                &collision,
                feet,
                physics(),
                eq_client_core::movement::MotionStep {
                    horizontal: Vec3::ZERO,
                    jump: false,
                    seconds: SLICE,
                    height: body().height,
                },
            );
            if feet.y.abs() < 1e-3 && previous.peak().is_none() {
                break;
            }
        }
        assert!(feet.y.abs() < 1e-3);
        let mut prove_contact = previous.clone();
        assert!(prove_contact.take_landing().is_some());
        let mut probe = leaving();
        probe.feet = feet;
        probe.delta = Vec3::X * 0.5;
        assert!(
            input(
                &collision,
                &ClientWorld::default(),
                InstalledClient::Titanium,
                Some(&previous),
                probe,
                false
            )
            .is_ok()
        );
        assert!(
            previous.take_landing().is_some(),
            "forecast consumed accepted landing state"
        );
    }

    #[test]
    fn a_body_sphere_resting_on_a_steep_slope_is_a_known_footing() {
        use eq_client_core::movement::{BodySphere, HeadroomProbe};
        let world = ClientWorld::default();
        // A one-in-one slope: too steep for the plain support query, but the
        // body sphere stands and walks on it.
        let slope = CollisionWorld::new(vec![
            [
                [-50.0, 50.0, -20.0],
                [50.0, -50.0, 20.0],
                [50.0, -50.0, -20.0],
            ],
            [
                [-50.0, 50.0, -20.0],
                [-50.0, 50.0, 20.0],
                [50.0, -50.0, 20.0],
            ],
        ])
        .unwrap()
        .with_body_sphere(BodySphere::new(1.78, 3.75, 1.9))
        .with_body_room(
            HeadroomProbe {
                floor_radius: 0.375,
                ceiling_radius: 1.78,
                floor_bias: 0.001,
                floor_offset: 0.0,
                retreat: 0.001,
                permits_missing_floor: false,
                permits_missing_ceiling: true,
            },
            7.5,
            0.5,
        );
        for direction in [Vec3::X, -Vec3::X, Vec3::Z] {
            let end = leg(
                &slope,
                &world,
                InstalledClient::Titanium,
                body(),
                Vec3::ZERO,
                direction * 8.0,
                false,
            )
            .unwrap();
            assert!(
                (end - direction * 8.0).with_y(0.0).length() < 0.1,
                "{end:?}"
            );
        }
        // Walking off the slope's open side is still an unknown landing.
        assert_eq!(
            leg(
                &slope,
                &world,
                InstalledClient::Titanium,
                body(),
                Vec3::new(0.0, 0.0, 15.0),
                Vec3::new(0.0, 0.0, 25.0),
                false,
            ),
            Err(UNKNOWN_LANDING)
        );
    }
}
