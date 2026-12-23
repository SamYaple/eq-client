use super::*;
use crate::movement::{Liquid, Liquids};

const PEOPLE: Size = Size {
    hunter: 6.0,
    quarry: 5.0,
    across: 3.0,
};
const FRAME: f32 = 1.0 / 30.0;

fn chase(ground: &CollisionWorld, start: Vec3, seed: u64) -> Option<Chase> {
    views(start).find_map(|spot| Chase::new(ground, &spot, seed, PEOPLE, Clear::default()))
}

/// Ways to look at the ground at and round `at`.
fn views(at: Vec3) -> impl Iterator<Item = Spot> {
    let round = [
        [0.0, 0.0],
        [30.0, 0.0],
        [0.0, 30.0],
        [-30.0, 0.0],
        [0.0, -30.0],
    ];
    round.into_iter().flat_map(move |[x, z]| {
        (0..40_u8).map(move |view| Spot {
            zone: "",
            at: (at + Vec3::new(x, 0.0, z)).to_array(),
            bearing: f32::from(view % 10) * 0.63,
            pitch: 0.2 + f32::from(view / 10) * 0.18,
            ..SPOTS[0]
        })
    })
}

pub(super) type Triangle = [[f32; 3]; 3];

/// A square of floor, `half` each way, at `height(x, z)` on its corners.
pub(super) fn floor(half: f32, height: impl Fn(f32, f32) -> f32) -> Vec<Triangle> {
    let corner = |x: f32, z: f32| [x, height(x, z), z];
    let (a, b, c, d) = (
        corner(-half, -half),
        corner(-half, half),
        corner(half, half),
        corner(half, -half),
    );
    vec![[a, b, c], [a, c, d]]
}

/// A wall between two corners, both faces solid.
pub(super) fn wall(from: [f32; 2], to: [f32; 2], top: f32) -> Vec<Triangle> {
    let low = |[x, z]: [f32; 2]| [x, -5.0, z];
    let high = |[x, z]: [f32; 2]| [x, top, z];
    vec![
        [low(from), high(from), high(to)],
        [low(from), high(to), low(to)],
        [low(from), high(to), high(from)],
        [low(from), low(to), high(to)],
    ]
}

pub(super) fn world(triangles: Vec<Triangle>) -> CollisionWorld {
    CollisionWorld::new(triangles).unwrap()
}

/// Water a unit deep beyond x 80.
struct Lake;

impl Liquids for Lake {
    fn liquid_at(&self, point: Vec3) -> Option<Liquid> {
        (point.x > 80.0 && point.y < 1.0).then_some(Liquid::Water)
    }

    fn passes_through(&self, from: Vec3, to: Vec3, _: Liquid) -> bool {
        [from, to].iter().any(|at| self.liquid_at(*at).is_some())
    }

    fn within(&self, _: Vec3, _: Vec3) -> Option<Box<dyn Liquids>> {
        Some(Box::new(Self))
    }
}

/// Runs `seconds` of chases, one creature after another, and checks each frame
/// against the one before; gives how many creatures fell.
fn run(ground: &CollisionWorld, start: Vec3, seconds: f32, worn: f32) -> u32 {
    let mut chase = chase(ground, start, 7).expect("room to run");
    let mut last = chase.step(0.0, ground);
    let mut fell = 0;
    let mut elapsed = 0.0;
    while elapsed < seconds {
        elapsed += FRAME;
        let frame = chase.step(FRAME, ground);
        for (now, before) in [(frame.hunter, last.hunter), (frame.quarry, last.quarry)] {
            assert!(now.feet.is_finite() && now.yaw.is_finite());
            let floor = ground
                .ground(now.feet, 4.0, 4.0)
                .unwrap_or_else(|| panic!("over a floor at {elapsed}: {now:?}"));
            assert!((floor - now.feet.y).abs() <= worn, "{elapsed}: {now:?}");
            let moved = now.feet.with_y(0.0).distance(before.feet.with_y(0.0));
            assert!(moved <= 34.0 * FRAME, "{elapsed}: moved {moved}");
            let climbed = (now.feet.y - before.feet.y).abs();
            assert!(climbed <= 1.2, "{elapsed}: climbed {climbed}");
            let turned = track::between(before.yaw, now.yaw).abs();
            assert!(turned <= TURN * FRAME + 0.001, "{elapsed}: turned {turned}");
        }
        assert_eq!((frame.eye, frame.look_at), (last.eye, last.look_at));
        last = frame;
        if frame.over {
            fell += 1;
            chase.next(ground, u64::from(fell), PEOPLE);
            let next = chase.step(0.0, ground);
            assert_eq!((next.eye, next.look_at), (frame.eye, frame.look_at));
            assert!(next.hunter.feet.distance(frame.hunter.feet) < 0.01);
            assert_eq!(next.hunter.yaw, frame.hunter.yaw);
            assert!(!next.over);
            last.quarry = next.quarry;
        }
    }
    fell
}

#[test]
fn a_flat_plain_holds_chases_for_ten_minutes_near_where_they_started() {
    // The edge is well past where a chase turns back.
    let ground = world(floor(300.0, |_, _| 0.0));
    let fell = run(&ground, Vec3::ZERO, 600.0, 0.01);
    assert!((12..40).contains(&fell), "{fell} fell");
}

#[test]
fn a_blow_lands_before_the_creature_is_struck_and_the_last_one_kills() {
    let ground = world(floor(300.0, |_, _| 0.0));
    for seed in 0..20 {
        let mut chase = chase(&ground, Vec3::ZERO, seed).unwrap();
        let mut seen: Vec<Act> = Vec::new();
        let mut lay = 0.0;
        let mut longest: f32 = 0.0;
        for _ in 0..3000 {
            let frame = chase.step(FRAME, &ground);
            let apart = frame.hunter.feet.distance(frame.quarry.feet);
            longest = longest.max(apart);
            if frame.hunter.act != Act::Moves {
                assert!((3.0..8.0).contains(&apart), "struck from {apart}");
                let faces = track::toward(frame.hunter.feet, frame.quarry.feet).unwrap();
                assert!(track::between(frame.hunter.yaw, faces).abs() < 0.3);
            }
            for act in [frame.hunter.act, frame.quarry.act] {
                if act != Act::Moves && !seen.contains(&act) {
                    seen.push(act);
                }
            }
            if frame.quarry.act == Act::Dead {
                lay += FRAME;
            }
            if frame.over {
                break;
            }
        }
        let blows = blows(seed);
        let mut wanted = Vec::new();
        for count in 1..=blows {
            wanted.push(Act::Strikes { count });
            wanted.push(if count == blows {
                Act::Dead
            } else {
                Act::Struck { count }
            });
        }
        assert_eq!(seen, wanted, "seed {seed}");
        assert!((2.9..3.2).contains(&lay), "lay {lay}");
        assert!((14.0..32.0).contains(&longest), "got {longest} away");
    }
}

#[test]
fn slopes_and_stairs_are_climbed_without_popping() {
    let slope = world(floor(300.0, |x, _| x * 0.4));
    assert!(run(&slope, Vec3::ZERO, 120.0, 0.5) > 1);
    // Stairs two units high and eight deep, up along x.
    let mut stairs = Vec::new();
    for step in -40_i16..40 {
        let (low, high) = (f32::from(step) * 8.0, f32::from(step + 1) * 8.0);
        let top = f32::from(step) * 2.0;
        let rise = |x, y| [[x, y, -300.0], [x, y, 300.0]];
        let [near, far] = rise(low, top);
        let [near_edge, far_edge] = rise(high, top);
        let [near_top, far_top] = rise(high, top + 2.0);
        stairs.extend([
            [near, far, far_edge],
            [near, far_edge, near_edge],
            [near_edge, far_edge, far_top],
            [near_edge, far_top, near_top],
        ]);
    }
    assert!(run(&world(stairs), Vec3::new(4.0, 0.0, 0.0), 120.0, 2.0) > 1);
}

#[test]
fn walls_and_trees_are_run_round_and_never_through() {
    let mut triangles = floor(300.0, |_, _| 0.0);
    // A room 180 wide with a wall across part of it, and trunks about.
    let corners = [[-90.0, -90.0], [90.0, -90.0], [90.0, 90.0], [-90.0, 90.0]];
    for side in 0..4 {
        triangles.extend(wall(corners[side], corners[(side + 1) % 4], 40.0));
    }
    triangles.extend(wall([-90.0, 40.0], [20.0, 40.0], 40.0));
    for [x, z] in [[30.0, -30.0], [-40.0, -40.0], [50.0, 10.0], [-30.0, 10.0]] {
        triangles.extend(wall([x - 1.5, z], [x + 1.5, z], 40.0));
        triangles.extend(wall([x, z - 1.5], [x, z + 1.5], 40.0));
    }
    let ground = world(triangles);
    assert!(run(&ground, Vec3::ZERO, 300.0, 0.01) > 3);
    let mut chase = chase(&ground, Vec3::ZERO, 3).unwrap();
    let mut last = chase.step(0.0, &ground);
    for _ in 0..6000 {
        let frame = chase.step(FRAME, &ground);
        for (now, before) in [(frame.hunter, last.hunter), (frame.quarry, last.quarry)] {
            let up = Vec3::Y * 2.0;
            let moved = now.feet - before.feet;
            if let Some(way) = moved.try_normalize() {
                let hit = ground.ray_distance(before.feet + up, way, moved.length());
                assert_eq!(hit, None, "{now:?}");
            }
        }
        last = frame;
        if frame.over {
            chase.next(&ground, 5, PEOPLE);
            last = chase.step(0.0, &ground);
        }
    }
}

#[test]
fn an_island_and_a_lake_shore_are_never_left() {
    let island = world(floor(80.0, |_, _| 0.0));
    assert!(run(&island, Vec3::ZERO, 300.0, 0.01) > 3);
    let shore = world(floor(300.0, |_, _| 0.0)).with_liquids(Lake);
    let mut chase = chase(&shore, Vec3::ZERO, 1).unwrap();
    for turn in 0..9000 {
        let frame = chase.step(FRAME, &shore);
        assert!(frame.quarry.feet.x < 80.0 && frame.hunter.feet.x < 80.0);
        if frame.over {
            chase.next(&shore, turn, PEOPLE);
        }
    }
}

#[test]
fn no_chase_starts_without_a_floor_or_room() {
    let start = |ground: &CollisionWorld, at| chase(ground, at, 1).is_some();
    assert!(!start(&world(floor(15.0, |_, _| 0.0)), Vec3::ZERO));
    let plain = world(floor(300.0, |_, _| 0.0));
    assert!(start(&plain, Vec3::ZERO));
    assert!(!start(&plain, Vec3::new(500.0, 0.0, 0.0)));
    assert!(!start(&plain, Vec3::new(0.0, 50.0, 0.0)));
    assert!(!start(&plain, Vec3::NAN));
}

#[test]
fn any_frame_time_is_followed_and_a_seed_gives_one_chase() {
    let ground = world(floor(300.0, |_, _| 0.0));
    let play = |seed| {
        let mut chase = chase(&ground, Vec3::ZERO, seed).unwrap();
        let mut last = chase.step(0.0, &ground);
        for seconds in [0.0, 1.0, 0.001, 30.0, f32::NAN, -1.0, 0.016, 1.0, 1.0] {
            let frame = chase.step(seconds, &ground);
            let actors = [
                frame.hunter.feet,
                frame.quarry.feet,
                frame.eye,
                frame.look_at,
            ];
            assert!(actors.iter().all(|place| place.is_finite()));
            assert!(frame.hunter.feet.distance(last.hunter.feet) <= RUN + 1.0);
            last = frame;
        }
        last
    };
    assert_eq!(play(4), play(4));
    assert_ne!(play(4), play(5));
}

/// Where each of the two is seen, across and up from the middle of the
/// picture, in the picture's own half widths and heights, feet and head.
fn drawn(frame: &Frame, wide: f32) -> [Vec3; 4] {
    let high = (22.5_f32).to_radians().tan();
    let ahead = (frame.look_at - frame.eye).normalize();
    let right = ahead.cross(Vec3::Y).normalize();
    let up = right.cross(ahead);
    let place = |point: Vec3| {
        let way = point - frame.eye;
        let deep = way.dot(ahead);
        let across = way.dot(right) / deep / (high * wide);
        Vec3::new(across, way.dot(up) / deep / high, deep)
    };
    let (hunter, quarry) = (frame.hunter.feet, frame.quarry.feet);
    [
        place(hunter),
        place(hunter + Vec3::Y * PEOPLE.hunter),
        place(quarry),
        place(quarry + Vec3::Y * PEOPLE.quarry),
    ]
}

#[test]
fn both_run_about_whole_left_of_the_form_in_every_window() {
    let plain = world(floor(300.0, |_, _| 0.0));
    let slope = world(floor(300.0, |x, _| x * 0.4));
    // Each window's shape, and the share of it the form leaves clear.
    for (wide, free) in [(4.0 / 3.0, 0.58), (16.0 / 9.0, 0.65), (21.0 / 9.0, 0.83)] {
        let clear = Clear::left_of(free, wide, std::f32::consts::FRAC_PI_4);
        // With the ground in the middle of the picture, and at its foot.
        for (ground, low) in [(&plain, 0.0), (&slope, 0.0), (&plain, 1.0), (&slope, 1.0)] {
            let mut chase = (views(Vec3::ZERO)
                .find_map(|spot| Chase::new(ground, &Spot { low, ..spot }, 2, PEOPLE, clear)))
            .unwrap();
            let (mut comes, mut least, mut most) = (false, Vec3::INFINITY, Vec3::NEG_INFINITY);
            for turn in 0..4500 {
                let frame = chase.step(FRAME, ground);
                let [low, top, feet, head] = drawn(&frame, wide);
                assert!(inside(low, free) && inside(top, free), "{low} {top}");
                // A creature that comes in is in the picture once it is.
                comes &= !(inside(feet, free) && inside(head, free));
                assert!(
                    comes || inside(feet, free) && inside(head, free),
                    "{turn}: {feet}"
                );
                (least, most) = (least.min(low), most.max(low));
                if frame.over {
                    chase.next(ground, turn, PEOPLE);
                    let new = drawn(&chase.step(0.0, ground), wide);
                    assert!(new[2].x.abs() > 1.0, "seen at {}", new[2]);
                    comes = true;
                }
            }
            // They run all about it, not on one spot.
            assert!((most - least).x > free, "{least} to {most}");
        }
    }
}

#[test]
fn a_camera_aimed_up_shows_the_same_ground_lower() {
    let ground = world(floor(300.0, |_, _| 0.0));
    for (wide, free) in [(4.0 / 3.0, 0.58), (16.0 / 9.0, 0.65), (21.0 / 9.0, 0.83)] {
        let clear = Clear::left_of(free, wide, std::f32::consts::FRAC_PI_4);
        let feet = [0.0, 0.5, 1.0].map(|low| {
            let spot = Spot {
                at: [0.0; 3],
                pitch: 0.05,
                low,
                ..SPOTS[0]
            };
            let mut chase = Chase::new(&ground, &spot, 2, PEOPLE, clear).unwrap();
            drawn(&chase.step(0.0, &ground), wide)[0].y
        });
        assert!(feet[1] < feet[0] - 0.1, "{feet:?}");
        assert!(feet[2] < feet[1] - 0.1, "{feet:?}");
    }
}

#[test]
fn from_farther_off_creatures_still_come_in_from_outside() {
    let ground = world(floor(300.0, |_, _| 0.0));
    let spot = Spot {
        at: [0.0; 3],
        pitch: 0.05,
        low: 1.0,
        off: 100.0,
        ..SPOTS[0]
    };
    for (wide, free) in [(4.0 / 3.0, 0.58), (16.0 / 9.0, 0.65), (21.0 / 9.0, 0.83)] {
        let clear = Clear::left_of(free, wide, std::f32::consts::FRAC_PI_4);
        let mut chase = Chase::new(&ground, &spot, 2, PEOPLE, clear).unwrap();
        let mut frame = chase.step(0.0, &ground);
        assert!(frame.eye.distance(Vec3::ZERO) > 95.0, "{}", frame.eye);
        for _ in 0..3 {
            while !frame.over {
                frame = chase.step(FRAME, &ground);
            }
            assert!(chase.next(&ground, 3, PEOPLE));
            frame = chase.step(0.0, &ground);
            let feet = drawn(&frame, wide)[2];
            assert!(feet.x.abs() > 1.0, "seen at {feet}");
        }
    }
}

/// Whether a place is drawn in the share `free` of the window.
fn inside(at: Vec3, free: f32) -> bool {
    at.z > 0.0 && (-1.0..2.0 * free - 1.0).contains(&at.x) && at.y.abs() < 1.0
}

#[test]
fn a_window_of_another_shape_moves_the_camera_at_once_and_nothing_else_does() {
    let ground = world(floor(300.0, |_, _| 0.0));
    let mut chase = chase(&ground, Vec3::ZERO, 2).unwrap();
    let before = chase.step(0.0, &ground);
    let narrow = Clear::left_of(0.5, 4.0 / 3.0, std::f32::consts::FRAC_PI_4);
    chase.draw_in(narrow);
    let after = chase.step(0.0, &ground);
    assert_eq!((after.hunter, after.quarry), (before.hunter, before.quarry));
    assert!(after.eye.distance(after.hunter.feet) > before.eye.distance(before.hunter.feet));
    chase.draw_in(narrow);
    assert_eq!(chase.step(0.0, &ground), after);
}

/// Rolling hills this high over their feet, this far apart, in squares of ten,
/// with trunks about.
fn hills(high: f32, apart: f32, trunks: bool) -> CollisionWorld {
    let mut triangles = Vec::new();
    for square in 0..3600_u16 {
        let (x, z) = (
            f32::from(square % 60) * 10.0 - 300.0,
            f32::from(square / 60) * 10.0 - 300.0,
        );
        let corner = |x: f32, z: f32| [x, hill(high, apart, x, z), z];
        let near = [corner(x, z), corner(x, z + 10.0)];
        let far = [corner(x + 10.0, z), corner(x + 10.0, z + 10.0)];
        triangles.extend([[near[0], near[1], far[1]], [near[0], far[1], far[0]]]);
        if trunks && square % 37 == 0 {
            triangles.extend(wall([x + 3.5, z + 5.0], [x + 6.5, z + 5.0], 60.0));
            triangles.extend(wall([x + 5.0, z + 3.5], [x + 5.0, z + 6.5], 60.0));
        }
    }
    world(triangles)
}

fn hill(high: f32, apart: f32, x: f32, z: f32) -> f32 {
    let round = std::f32::consts::TAU / apart;
    high / 4.0 * ((x * round).sin() + (z * round * 0.8).cos())
}

#[test]
fn hills_and_trunks_never_hide_the_chase() {
    // Low hills with trunks, then dunes as steep as can be run.
    for (high, apart, trunks) in [(40.0, 157.0, true), (90.0, 180.0, false)] {
        let ground = hills(high, apart, trunks);
        let mut chases = 0;
        for seed in 0..24_u8 {
            let (x, z) = (
                f32::from(seed) * 9.0 - 100.0,
                f32::from(seed % 5) * 40.0 - 80.0,
            );
            let start = Vec3::new(x, hill(high, apart, x, z), z);
            let Some(mut chase) = chase(&ground, start, seed.into()) else {
                continue;
            };
            chases += 1;
            let mut comes = false;
            let mut still = 0;
            for turn in 0..1800 {
                let frame = chase.step(FRAME, &ground);
                let floor = ground.ground(frame.eye, 0.0, 400.0).unwrap();
                assert!(frame.eye.y - floor > 1.9);
                let [low, top, feet, head] = drawn(&frame, 16.0 / 9.0);
                let seen = |feet: Vec3, low, top| {
                    let way = feet + Vec3::Y * 3.5 - frame.eye;
                    let hit = ground.ray_distance(frame.eye, way.normalize(), way.length() * 0.95);
                    hit.is_none() && inside(low, 0.75) && inside(top, 0.75)
                };
                assert!(seen(frame.hunter.feet, low, top), "{seed} {turn}: {low}");
                let there = seen(frame.quarry.feet, feet, head);
                comes &= chase.phase == Phase::Comes;
                assert!(comes || there, "{seed} {turn}: {feet}");
                still += u16::from(chase.quarry.speed < 1.0);
                if frame.over {
                    chase.next(&ground, turn, PEOPLE);
                    comes = true;
                }
            }
            // Never stuck for long: blows and the dead take what is left.
            assert!(still < 600, "{high} {seed}: {still} of 1800 standing");
        }
        assert!(chases > 20, "{chases}");
    }
}

#[test]
fn everyone_in_the_chase_has_a_model() {
    for (index, creature) in CREATURES.iter().enumerate() {
        let model = crate::races::model(creature.race, creature.gender);
        assert!(model.is_some(), "{}", creature.name);
        for seed in 0..50 {
            assert_ne!(super::creature(seed, Some(index)), index);
        }
    }
    let picked: std::collections::HashSet<_> = (0..500).map(|seed| creature(seed, None)).collect();
    assert_eq!(picked.len(), CREATURES.len());
    let strangers: Vec<_> = (0..500).map(stranger).collect();
    for someone in &strangers {
        assert!(crate::races::race_name(someone.race).is_some());
        assert!(someone.gender < 2 && someone.face < 8 && someone.weapon > 0);
        let weapons: Vec<_> = weapons_from(someone.weapon).collect();
        assert_eq!((weapons[0], weapons.len()), (someone.weapon, WEAPONS.len()));
    }
    let kinds: std::collections::HashSet<_> =
        strangers.iter().map(|one| (one.race, one.gender)).collect();
    assert_eq!(kinds.len(), 24);
}

#[test]
fn every_start_may_take_any_spot_and_tries_each_once() {
    let mut first = Vec::new();
    for seed in 0..SPOTS.len() as u64 {
        let order: Vec<_> = spots(seed).copied().collect();
        assert_eq!(order.len(), SPOTS.len());
        assert!(SPOTS.iter().all(|spot| order.contains(spot)));
        first.push(order[0]);
    }
    assert_eq!(first, SPOTS);
}

/// A garden path this much to each side between two hedges, with a house
/// across its end, and the ways to look along it in windows of three shapes.
fn garden(half: f32) -> (CollisionWorld, Spot, [(f32, Clear); 3]) {
    let spot = Spot {
        zone: "",
        at: [0.0; 3],
        bearing: 0.0,
        pitch: 0.25,
        ..SPOTS[0]
    };
    let along = track::direction(spot.bearing);
    let side = Vec3::new(along.z, 0.0, -along.x);
    let corner = |right: f32, deep: f32| {
        let at = side * right + along * deep;
        [at.x, at.z]
    };
    let mut garden = floor(300.0, |_, _| 0.0);
    garden.extend(wall(corner(-half, -200.0), corner(-half, 200.0), 12.0));
    garden.extend(wall(corner(half, -200.0), corner(half, 200.0), 12.0));
    garden.extend(wall(corner(-half, 45.0), corner(half, 45.0), 40.0));
    let windows =
        [(4.0 / 3.0, 0.58), (16.0 / 9.0, 0.65), (21.0 / 9.0, 0.83)].map(|(wide, free)| {
            (
                wide,
                Clear::left_of(free, wide, std::f32::consts::FRAC_PI_4),
            )
        });
    (world(garden), spot, windows)
}

const SPIDER: Size = Size {
    across: 9.0,
    ..PEOPLE
};

#[test]
fn between_hedges_every_creature_still_comes_from_outside() {
    for (half, size) in [
        (24.0, PEOPLE),
        (30.0, PEOPLE),
        (40.0, PEOPLE),
        (60.0, SPIDER),
    ] {
        let (ground, spot, windows) = garden(half);
        for (wide, clear) in windows {
            let mut chase = Chase::new(&ground, &spot, 3, size, clear).expect("room to run");
            let mut fell = 0;
            for turn in 0..9000 {
                if chase.step(FRAME, &ground).over {
                    fell += 1;
                    assert!(chase.next(&ground, turn, size), "{wide} {half}: {fell}");
                    let at = drawn(&chase.step(0.0, &ground), wide)[2];
                    assert!(at.x.abs() > 1.0 || at.z < 0.0, "{wide} {half}: {at}");
                }
            }
            assert!(fell > 5, "{wide} {half}: {fell}");
        }
    }
}

#[test]
fn a_hunter_shut_in_by_fences_goes_round_them_to_the_next_creature() {
    // A pen the camera sees over, with a gap in a corner of its right side.
    let mut fenced = floor(300.0, |_, _| 0.0);
    for (from, to) in [
        ([-22.0, -2.0], [6.0, -2.0]),
        ([-22.0, 10.0], [6.0, 10.0]),
        ([-22.0, -2.0], [-22.0, 10.0]),
        ([6.0, -2.0], [6.0, 5.0]),
    ] {
        fenced.extend(wall(from, to, 3.4));
    }
    let spot = Spot {
        at: [0.0; 3],
        bearing: 0.0,
        pitch: 0.4,
        ..SPOTS[0]
    };
    // On a plain, and on a hill that climbs steeply away from the camera.
    for steep in [0.0, 0.8] {
        let sheared = |corners: &Triangle| corners.map(|[x, y, z]| [x, y + steep * z, z]);
        let ground = world(fenced.iter().map(sheared).collect());
        for (wide, free) in [(16.0 / 9.0, 0.65), (21.0 / 9.0, 0.83)] {
            let clear = Clear::left_of(free, wide, std::f32::consts::FRAC_PI_4);
            for seed in 0..4 {
                let mut chase = Chase::new(&ground, &spot, seed, PEOPLE, clear).unwrap();
                let mut last = chase.step(0.0, &ground).hunter.feet;
                let mut fell = 0;
                for turn in 0..9000 {
                    let frame = chase.step(FRAME, &ground);
                    let moved = (frame.hunter.feet - last).with_y(0.0);
                    assert!(moved.length() <= 34.0 * FRAME, "{turn}: moved {moved}");
                    last = frame.hunter.feet;
                    if frame.over {
                        fell += 1;
                        let came = chase.next(&ground, turn, PEOPLE);
                        assert!(came, "{steep} {wide} {seed}: {turn}");
                    }
                }
                assert!(fell > 7, "{steep} {wide} {seed}: {fell}");
            }
        }
    }
}

#[test]
fn a_creature_too_wide_to_pass_beside_the_camera_leaves_the_last_one_lying() {
    let (ground, spot, [.., (_, wide)]) = garden(24.0);
    let mut chase = Chase::new(&ground, &spot, 3, PEOPLE, wide).unwrap();
    while !chase.step(FRAME, &ground).over {}
    let before = chase.step(0.0, &ground);
    for seed in 0..20 {
        assert!(!chase.next(&ground, seed, SPIDER));
        assert_eq!(chase.step(0.0, &ground), before);
    }
    assert!(chase.next(&ground, 1, PEOPLE));
}

#[test]
fn a_creature_that_wouldnt_show_or_would_hide_the_hunter_is_left_out() {
    let named = |name| CREATURES.iter().find(|one| one.name == name).unwrap();
    let (human, dwarf) = (1, 8);
    assert!(!shows(named("giant snake"), "lavastorm", human));
    assert!(shows(named("giant snake"), "oasis", human));
    assert!(!shows(named("giant spider"), "oasis", dwarf));
    assert!(shows(named("giant spider"), "oasis", human));
    assert!(shows(named("wolf"), "lavastorm", dwarf));
}
