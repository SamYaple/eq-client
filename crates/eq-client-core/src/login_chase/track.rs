//! The track the creature lays about the stage and both run on: points no more
//! than a unit apart, each on a floor that can be walked to from the one
//! before.
use super::{cast::Dice, stage::Stage};
use crate::movement::CollisionWorld;
use glam::{Vec2, Vec3};
use std::collections::VecDeque;
use std::f32::consts::{PI, TAU};

#[cfg(test)]
mod tests;

/// The most the floor may rise or fall over one unit: a stair.
const STAIR: f32 = 2.5;
/// How far a look along a way goes, and in what strides.
const LOOK: f32 = 10.0;
const STRIDE: f32 = 2.5;
/// How far the track runs between looks.
const LOOK_EVERY: u32 = 3;
/// The tightest the track bends where nothing forces it, in radians a unit.
const BEND: f32 = 1.0 / 7.0;
/// How near a goal the track goes before it picks another, and how far it
/// runs for one at most.
const REACHED: f32 = 7.0;
const TIRED: u32 = 45;
/// How near the hunter the track keeps from turning toward it.
const WARY: f32 = 14.0;
/// Half as wide as the way must be clear.
const SHOULDER: f32 = 1.5;
/// The heights over the ground the way must be clear at.
const KNEE: f32 = 2.2;
const CHEST: f32 = 3.2;
/// How much of the track stays behind the hunter, for smoothing and to go back
/// by.
const BEHIND: usize = 40;
/// Where on the track the hunter stands as it is laid anew.
pub(super) const STANDS: f32 = 3.0;
/// How far the creature keeps to its own way in once that is the track's, so
/// that both ways are worn as smooth where it changes over.
const SHARED: f32 = 4.0;
/// The farthest off the stage a creature comes from.
const OUTSIDE: u8 = 100;
/// The ways it may come by, turned from straight across toward the camera, and
/// where each meets the stage, turned from that way.
const WAYS_IN: [f32; 3] = [0.0, 0.6, 1.0];
const GATES: [f32; 5] = [0.0, 0.52, -0.52, 0.93, -0.93];
/// The strides in which a way round is looked for, and the most places it is
/// looked for from: all of the largest stage is fewer.
const ASIDE: f32 = 1.0;
const SOUGHT: usize = 4000;

/// The way `yaw` faces.
pub(super) fn direction(yaw: f32) -> Vec3 {
    Vec3::new(yaw.sin(), 0.0, yaw.cos())
}

/// The yaw that faces `to` from `from`; None where they stand together.
pub(super) fn toward(from: Vec3, to: Vec3) -> Option<f32> {
    let way = (to - from).with_y(0.0);
    (way.length_squared() > 0.01).then(|| way.x.atan2(way.z))
}

/// An angle as its equal within half a turn of zero.
pub(super) fn wrapped(angle: f32) -> f32 {
    (angle + PI).rem_euclid(TAU) - PI
}

/// The shorter turn from one yaw to another.
pub(super) fn between(from: f32, to: f32) -> f32 {
    wrapped(to - from)
}

/// The floor one stride or stair on from `from`, if it can be walked to: no
/// wall, no water, nothing too steep.
fn walk(ground: &CollisionWorld, from: Vec3, to: Vec3, steep: f32) -> Option<Vec3> {
    let to = to.with_y(ground.ground(to.with_y(from.y), steep, steep)?);
    if ground.liquid_at(to + Vec3::Y * 0.5).is_some() || ground.liquid_at(to).is_some() {
        return None;
    }
    let way = to - from;
    let length = way.length();
    let along = way.try_normalize()?;
    let side = along.cross(Vec3::Y).normalize_or_zero() * SHOULDER;
    let clear = |offset: Vec3| ground.ray_distance(from + offset, along, length).is_none();
    (clear(Vec3::Y * KNEE) && clear(Vec3::Y * CHEST + side) && clear(Vec3::Y * CHEST - side))
        .then_some(to)
}

/// The points of a straight walk after `from`, no more than a unit apart;
/// None where something is in the way.
fn straight(ground: &CollisionWorld, from: Vec3, to: Vec3) -> Option<Vec<Vec3>> {
    let way = (to - from).with_y(0.0);
    let steps = count(way.length().ceil());
    let mut at = from;
    (0..steps)
        .map(|step| {
            at = walk(ground, at, at + way / f32::from(steps), STAIR)?;
            // The last is where it was to lead.
            (step + 1 < steps || (at.y - to.y).abs() < STAIR).then_some(at)
        })
        .collect()
}

/// Where a track may go, and whom it shuns.
#[derive(Clone, Copy)]
pub(super) struct Bounds<'a> {
    pub(super) ground: &'a CollisionWorld,
    pub(super) stage: &'a Stage,
    /// How far the creature reaches beyond a person.
    pub(super) beyond: f32,
    /// Where the hunter is.
    pub(super) hunter: Option<Vec3>,
}

impl Bounds<'_> {
    /// The floor one stride on, on the stage and in the camera's sight.
    fn walk(&self, from: Vec3, to: Vec3, steep: f32) -> Option<Vec3> {
        walk(self.ground, from, to, steep)
            .filter(|to| self.stage.holds(*to, self.beyond) && self.stage.sees(self.ground, *to))
    }

    /// A straight walk in the camera's sight.
    fn straight(&self, from: Vec3, to: Vec3) -> Option<Vec<Vec3>> {
        straight(self.ground, from, to)
            .filter(|way| way.iter().all(|at| self.stage.sees(self.ground, *at)))
    }

    /// The way by these stops, from the last to the first, cut short wherever
    /// a straight one leads on.
    fn shortest(&self, stops: &[Vec3]) -> Vec<Vec3> {
        let mut way = Vec::new();
        let mut at = stops.len() - 1;
        while at > 0 {
            let on = (0..at).find_map(|to| Some((to, self.straight(stops[at], stops[to])?)));
            // Points of a track are a step apart, whatever that step is.
            let (to, on) = on.unwrap_or_else(|| (at - 1, vec![stops[at - 1]]));
            way.extend(on);
            at = to;
        }
        way
    }

    /// How far the way is clear from `from`, up to [`LOOK`].
    fn look(&self, from: Vec3, yaw: f32) -> f32 {
        let stride = direction(yaw) * STRIDE;
        let mut at = from;
        let mut clear = 0.0;
        while clear < LOOK {
            let Some(next) = self.walk(at, at + stride, STRIDE) else {
                break;
            };
            at = next;
            clear += STRIDE;
        }
        clear
    }

    /// How much a way toward the hunter is shunned.
    fn shunned(&self, from: Vec3, yaw: f32) -> f32 {
        let Some(hunter) = self.hunter else {
            return 0.0;
        };
        let near = 1.0 - from.with_y(0.0).distance(hunter.with_y(0.0)) / WARY;
        match toward(from, hunter) {
            Some(back) if near > 0.0 => near * 24.0 * (between(yaw, back).cos() - 0.3).max(0.0),
            _ => 0.0,
        }
    }

    /// A place on the stage's floor.
    fn floor(&self, at: Vec2) -> Option<Vec3> {
        let place = self.stage.place(at, self.beyond);
        let place = place.with_y(self.ground.ground(place, 16.0, 16.0)?);
        let dry = self.ground.liquid_at(place + Vec3::Y * 0.5).is_none();
        (dry && self.stage.holds(place, self.beyond) && self.stage.sees(self.ground, place))
            .then_some(place)
    }
}

/// The way a creature comes onto the stage: its own until it meets the way the
/// hunter takes after it.
struct Entrance {
    points: Vec<Vec3>,
    /// Which of them is on the track, and where on the track that is.
    meets: usize,
    at: f32,
}

pub(super) struct Track {
    points: VecDeque<Vec3>,
    entrance: Option<Entrance>,
    /// Where the last point heads, and the way picked from there.
    yaw: f32,
    wanted: f32,
    /// Points since the last look, and since the goal was picked.
    since_look: u32,
    since_goal: u32,
    goal: Vec3,
    /// The side of the stage the goal is on: they run from side to side.
    side: f32,
    dice: Dice,
}

impl Track {
    /// A track `room` long on this stage; None where nothing that long can be
    /// laid.
    pub(super) fn new(bounds: &Bounds, seed: u64, room: f32) -> Option<Self> {
        let mut dice = Dice::new(seed);
        let starts = std::iter::once(Vec2::ZERO).chain((0..6).map(|_| dice.within() * 0.7));
        let starts: Vec<_> = starts.filter_map(|at| bounds.floor(at)).collect();
        starts.into_iter().find_map(|start| {
            let mut track = Self::from(start, 0.0, dice);
            track.pick_goal(bounds, start);
            track.yaw = track.clearest(bounds, start)?;
            track.wanted = track.yaw;
            (track.extend(bounds, room) >= room).then_some(track)
        })
    }

    fn from(start: Vec3, yaw: f32, dice: Dice) -> Self {
        Self {
            points: VecDeque::from([start]),
            entrance: None,
            yaw,
            wanted: yaw,
            since_look: 0,
            since_goal: 0,
            goal: start,
            side: 1.0,
            dice,
        }
    }

    /// How far the track goes, from its first point.
    pub(super) fn end(&self) -> f32 {
        length(self.points.len() - 1)
    }

    /// Lays the track on to `wanted` along it, or as far as it can go, and
    /// says how far that is.
    pub(super) fn extend(&mut self, bounds: &Bounds, wanted: f32) -> f32 {
        while self.end() < wanted {
            if !self.lay(bounds) {
                break;
            }
        }
        self.end()
    }

    /// Lays one more point; false where no way leads on.
    fn lay(&mut self, bounds: &Bounds) -> bool {
        let last = *self.points.back().expect("a track has a first point");
        if self.since_look == 0 {
            self.pick(bounds, last);
        }
        self.since_look = (self.since_look + 1) % LOOK_EVERY;
        self.since_goal += 1;
        self.yaw = wrapped(self.yaw + between(self.yaw, self.wanted).clamp(-BEND, BEND));
        let next = bounds
            .walk(last, last + direction(self.yaw), STAIR)
            .or_else(|| {
                // Shut in: turn on the spot to the clearest way.
                self.yaw = self.clearest(bounds, last)?;
                self.wanted = self.yaw;
                self.since_look = 1;
                bounds.walk(last, last + direction(self.yaw), STAIR)
            });
        if let Some(next) = next {
            self.points.push_back(next);
        } else {
            self.since_look = 0;
        }
        next.is_some()
    }

    /// Picks the way on: toward the goal, by an open way that bends little and
    /// doesn't lead back into the hunter's arms.
    fn pick(&mut self, bounds: &Bounds, from: Vec3) {
        let reached = from.with_y(0.0).distance(self.goal.with_y(0.0)) < REACHED;
        if reached || self.since_goal > TIRED {
            self.pick_goal(bounds, from);
        }
        let mut best = (f32::NEG_INFINITY, self.yaw);
        for step in -8..=8_i8 {
            let turned = f32::from(step) * 0.32;
            let yaw = wrapped(self.yaw + turned);
            let worth = self.worth(bounds, from, yaw) - 2.0 * turned.abs();
            if worth > best.0 {
                best = (worth, yaw);
            }
        }
        self.wanted = best.1;
    }

    fn worth(&self, bounds: &Bounds, from: Vec3, yaw: f32) -> f32 {
        let along = toward(from, self.goal).map_or(0.0, |goal| between(yaw, goal).cos());
        bounds.look(from, yaw) + 5.0 * along - bounds.shunned(from, yaw)
    }

    /// Picks somewhere on the other side of the stage to make for, far from
    /// here and from the hunter.
    fn pick_goal(&mut self, bounds: &Bounds, from: Vec3) {
        self.since_goal = 0;
        let away = |place: &Vec3| {
            let hunter = bounds.hunter.unwrap_or(from);
            place.distance(from) + 0.5 * place.distance(hunter)
        };
        self.side = -self.side;
        self.goal = (0..5)
            .map(|_| self.dice.within() * 0.95)
            .filter_map(|at| bounds.floor(at.with_x(self.side * at.x.abs().clamp(0.6, 0.95))))
            .max_by(|a, b| away(a).total_cmp(&away(b)))
            .unwrap_or(from);
    }

    /// The best way of all round, if one leads anywhere.
    fn clearest(&self, bounds: &Bounds, from: Vec3) -> Option<f32> {
        (0..24_u8)
            .map(|way| wrapped(self.yaw + f32::from(way) * TAU / 24.0))
            .filter(|yaw| bounds.look(from, *yaw) >= STRIDE)
            .max_by(|a, b| {
                let worth = |yaw| self.worth(bounds, from, yaw);
                worth(*a).total_cmp(&worth(*b))
            })
    }

    /// Lays a way in from outside the window for a creature reaching `reach`,
    /// and one for the hunter, who stands at `at`, to go after it. Gives where
    /// the creature starts, measured as on the track: before its first point,
    /// maybe; the hunter stands at [`STANDS`] then. None where no way leads in; the
    /// track is then as it was.
    pub(super) fn enter(&mut self, bounds: &Bounds, at: f32, reach: f32) -> Option<f32> {
        let stands = self.feet(at);
        let hunter = stands.with_y(bounds.ground.ground(stands, STAIR, STAIR)?);
        let side = if self.dice.below(2) == 0 { 1.0 } else { -1.0 };
        let gates = WAYS_IN.into_iter().flat_map(|turned| {
            [side, -side].into_iter().flat_map(move |side| {
                let out = move |turned: f32| Vec2::new(side * turned.cos(), -turned.sin());
                GATES.map(|gate| (out(turned), out(turned + gate) * 0.93))
            })
        });
        let ways = gates.filter_map(|(outward, gate)| {
            let gate = bounds.floor(gate)?;
            let outward = bounds.stage.way(outward);
            let mut points = outside(bounds, gate, outward, reach)?;
            points.reverse();
            let mut on = Self::from(gate, wrapped(outward.x.atan2(outward.z) + PI), self.dice);
            on.pick_goal(bounds, gate);
            on.extend(bounds, 40.0);
            Some((points, on))
        });
        let mut closed = Vec::new();
        let mut open = None;
        for (points, on) in ways {
            if let Some((index, way)) = on.joined(bounds, hunter) {
                open = Some((points, on, index, way));
                break;
            }
            closed.push((points, on));
        }
        let (mut points, mut on, index, mut way) = open.or_else(|| {
            let (kept, index, way) = self.round(bounds, at, hunter, &closed)?;
            let (points, on) = closed.swap_remove(kept);
            Some((points, on, index, way))
        })?;
        // Its last point is where the ways meet.
        way.pop();
        let meets = points.len() + index;
        points.extend(
            on.points
                .iter()
                .take(index + 2 * usize::from(count(SHARED))),
        );
        on.points.drain(..index);
        // Enough of where they stand to be worn to that place.
        let stand = std::iter::repeat_n(stands, 2 * usize::from(count(STANDS)) + 1);
        for point in way.into_iter().rev().chain(stand) {
            on.points.push_front(point);
        }
        let at = length(
            on.points
                .iter()
                .take_while(|at| **at != points[meets])
                .count(),
        );
        on.entrance = Some(Entrance { points, meets, at });
        *self = on;
        Some(at - length(meets))
    }

    /// A way round for the hunter, who stands at `at`, to one of these tracks,
    /// looked for ever farther from where they stand: which of them, which of
    /// its points, and the way there. They may also go back by this track,
    /// which leads out of wherever it led in.
    fn round(
        &self,
        bounds: &Bounds,
        at: f32,
        hunter: Vec3,
        tracks: &[(Vec<Vec3>, Self)],
    ) -> Option<(usize, usize, Vec<Vec3>)> {
        let mut trodden = self.points.iter().take(usize::from(count(at)) + 1).rev();
        // Each place that can be come to, and which one from. The last they
        // come to by going back is `back`.
        let mut places = vec![(hunter, 0)];
        let mut back = 0;
        let known = |places: &[(Vec3, usize)], to: Vec3| {
            (places.iter()).any(|(at, _)| at.distance_squared(to) < 0.5 * ASIDE * ASIDE)
        };
        let mut place = 0;
        while place < SOUGHT
            && let Some(&(from, _)) = places.get(place)
        {
            let met = tracks.iter().enumerate().find_map(|(kept, (_, on))| {
                let points = on.points.iter().take(on.meetable()).enumerate();
                let (index, point) = { points }.find(|(_, at)| at.distance(from) < ASIDE)?;
                bounds.straight(from, *point)?;
                Some((kept, index, *point))
            });
            if let Some((kept, index, point)) = met {
                let mut stops = vec![point, from];
                while place != 0 {
                    place = places[place].1;
                    stops.push(places[place].0);
                }
                return Some((kept, index, bounds.shortest(&stops)));
            }
            if place == back
                && let Some(at) = trodden.next()
            {
                back = places.len();
                places.push((*at, place));
            }
            for turn in 0..8_u8 {
                let to = from + direction(f32::from(turn) * TAU / 8.0) * ASIDE;
                if known(&places, to) {
                    continue;
                }
                let way = bounds.straight(from, to);
                if let Some(to) = way.and_then(|way| way.last().copied())
                    && bounds.stage.holds(to, 0.0)
                    // On a slope this may be a place they know, at its height.
                    && !known(&places, to)
                {
                    places.push((to, place));
                }
            }
            place += 1;
        }
        None
    }

    /// How many of its first points the hunter may come to it at, leaving
    /// enough of it to run on.
    fn meetable(&self) -> usize {
        self.points.len().saturating_sub(11).min(30)
    }

    /// The straight way from `from` to where this track passes nearest, and
    /// which of its points that is; None where none can be walked in sight, or
    /// too little of the track is left there.
    fn joined(&self, bounds: &Bounds, from: Vec3) -> Option<(usize, Vec<Vec3>)> {
        let mut passes: Vec<_> = (self.points.iter().copied().enumerate())
            .take(self.meetable())
            .map(|(index, point)| (point.distance_squared(from), index, point))
            .collect();
        passes.sort_by(|a, b| a.0.total_cmp(&b.0));
        passes
            .into_iter()
            .step_by(3)
            .find_map(|(_, index, point)| bounds.straight(from, point).map(|way| (index, way)))
    }

    /// Drops the track beyond `at`, to lay it on some other way.
    pub(super) fn cut(&mut self, at: f32) {
        self.points.truncate(usize::from(count(at)) + 5);
        self.since_look = 0;
        self.since_goal = TIRED;
        self.yaw = self.yaw(self.end()).unwrap_or(self.yaw);
    }

    /// Drops what lies well behind `at`, and says how much that was.
    pub(super) fn forget(&mut self, at: f32) -> f32 {
        let passed = usize::from(count(at)).saturating_sub(BEHIND);
        self.points.drain(..passed);
        let passed = length(passed);
        if let Some(entrance) = &mut self.entrance {
            entrance.at -= passed;
        }
        passed
    }

    /// Where soles are at `at`: the track with its corners and stairs worn
    /// smooth.
    pub(super) fn feet(&self, at: f32) -> Vec3 {
        smooth(|along| point(&self.points, at + along))
    }

    /// Where the creature's are, which comes in by a way of its own.
    pub(super) fn creature(&self, at: f32) -> Vec3 {
        match &self.entrance {
            Some(entrance) if at < entrance.at + SHARED => {
                let at = at - entrance.at + length(entrance.meets);
                smooth(|along| point(&entrance.points, at + along))
            }
            _ => self.feet(at),
        }
    }

    /// The way the track runs at `at`.
    pub(super) fn yaw(&self, at: f32) -> Option<f32> {
        toward(point(&self.points, at - 2.0), point(&self.points, at + 2.0))
    }

    /// The way the creature runs there.
    pub(super) fn creature_yaw(&self, at: f32) -> Option<f32> {
        toward(self.creature(at - 1.0), self.creature(at + 1.0))
    }
}

/// The points of a way straight out from `gate` until a creature there is out
/// of the window; None where it can't be walked.
fn outside(bounds: &Bounds, gate: Vec3, outward: Vec3, reach: f32) -> Option<Vec<Vec3>> {
    let mut at = gate;
    let mut points = Vec::new();
    for _ in 0..OUTSIDE {
        at = walk(bounds.ground, at, at + outward, STAIR)?;
        points.push(at);
        if bounds.stage.out_of_sight(at, reach) {
            return Some(points);
        }
        if bounds.stage.looms(at, reach) {
            return None;
        }
    }
    None
}

/// The place `at` along these points.
fn point<P: std::ops::Index<usize, Output = Vec3> + Points>(points: &P, at: f32) -> Vec3 {
    let last = points.count() - 1;
    let at = at.clamp(0.0, length(last));
    let before = usize::from(count(at));
    points[before].lerp(points[(before + 1).min(last)], at.fract())
}

/// Points kept one way or another.
trait Points {
    fn count(&self) -> usize;
}

impl Points for VecDeque<Vec3> {
    fn count(&self) -> usize {
        self.len()
    }
}

impl Points for Vec<Vec3> {
    fn count(&self) -> usize {
        self.len()
    }
}

/// A place worn smooth by those a little before and after it.
fn smooth(point: impl Fn(f32) -> Vec3) -> Vec3 {
    let mean = |reach: i8| {
        let steps = f32::from(2 * reach + 1);
        (-reach..=reach)
            .map(|step| point(f32::from(step)))
            .sum::<Vec3>()
            / steps
    };
    mean(1).with_y(mean(3).y)
}

/// The whole units in a short way.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "a cast to a smaller type stops at its ends"
)]
fn count(way: f32) -> u16 {
    way as u16
}

/// A number of points as a way along them.
fn length(points: usize) -> f32 {
    f32::from(u16::try_from(points).unwrap_or(u16::MAX))
}
