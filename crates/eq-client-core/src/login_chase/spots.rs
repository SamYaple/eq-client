//! The spots the chase may be set at; a start picks one at random (Adam,
//! 12-23). Each goes in by its picture: some distance and sky, no
//! steep slope before the camera and nothing close behind the runners.
use crate::clock::{Fog, ZoneSky};
use std::f32::consts::{FRAC_PI_2, FRAC_PI_3, PI};

/// A piece of ground and how the camera stands before it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spot {
    /// The zone's short name.
    pub zone: &'static str,
    /// The ground's middle, in the renderer's frame.
    pub at: [f32; 3],
    /// The way the camera looks, as a turn about the up axis; 0 faces +Z.
    pub bearing: f32,
    /// How far down it looks, in radians.
    pub pitch: f32,
    /// How low in the picture the ground lies, from 0 in the middle to 1 at the
    /// bottom; the camera is aimed up for it, for what stands behind.
    pub low: f32,
    /// How far off the camera stands at least; it goes back farther where the
    /// ground doesn't fit the window otherwise.
    pub off: f32,
    /// The zone's sky, time type and fog, as Project 1999 sends them where
    /// that is known, or else worked out from `EQEmu`'s zone table; or `HAZE`.
    pub sky: ZoneSky,
    /// How far the zone is drawn at most.
    pub clip: f32,
}

const fn spot(
    zone: &'static str,
    at: [f32; 3],
    (bearing, pitch): (f32, f32),
    (sky, clip): (ZoneSky, f32),
) -> Spot {
    Spot {
        zone,
        at,
        bearing,
        pitch,
        low: 0.0,
        off: 0.0,
        sky,
        clip,
    }
}

impl Spot {
    /// The same spot with the camera aimed up by this much, as `low`.
    const fn low(mut self, low: f32) -> Self {
        self.low = low;
        self
    }

    /// The same spot from at least this far off, as `off`.
    const fn off(mut self, off: f32) -> Self {
        self.off = off;
        self
    }
}

/// A zone's looks, in the order of the zone table: sky, time type, the fog's
/// colour, start and end, and how far it is drawn.
const fn looks(
    (sky, time_type): (u8, u8),
    color: [u8; 3],
    (near, far): (f32, f32),
    clip: f32,
) -> (ZoneSky, f32) {
    let fog = Fog { color, near, far };
    let sky = ZoneSky {
        sky,
        time_type,
        fog: [fog; 4],
    };
    (sky, clip)
}

/// One light haze in the sky's own colour under a clear sky, for the spots Adam
/// liked better so: East Commons, and the forests whose own fog hides them.
const HAZE: (ZoneSky, f32) = looks((1, 1), [0; 3], (350.0, 1150.0), 1150.0);

/// The deserts' looks, south of Freeport.
const DESERT: (ZoneSky, f32) = looks((2, 2), [250, 250, 180], (10.0, 800.0), 1400.0);

/// The looks of Kunark's open zones.
const KUNARK: (ZoneSky, f32) = looks((1, 1), [235, 235, 235], (200.0, 800.0), 1000.0);

/// Lavastorm's looks.
const LAVASTORM: (ZoneSky, f32) = looks((1, 2), [255, 50, 10], (10.0, 800.0), 1400.0);

/// The looks of the Karanas and Qeynos Hills.
const KARANA: (ZoneSky, f32) = looks((1, 1), [200, 200, 220], (10.0, 800.0), 1400.0);

/// The looks of the Eastern Wastes.
const WASTES: (ZoneSky, f32) = looks((1, 1), [200, 200, 200], (200.0, 1800.0), 1800.0);

/// Unrest's looks.
const UNREST: (ZoneSky, f32) = looks((0, 5), [40, 10, 60], (10.0, 300.0), 325.0);

/// The spots. A number a run names one by is its place here, from 1.
pub const SPOTS: &[Spot] = &[
    // By the path under East Commons' trees.
    spot("ecommons", [-8.3, -55.3, -1619.6], (0.6283, 0.2), HAZE),
    // South Karana, before the Aviaks' village.
    spot(
        "southkarana",
        [-6997.7, -4.0, -682.3],
        (2.3562, 0.02),
        KARANA,
    )
    .low(1.0),
    // North Ro.
    spot("nro", [3626.3, -28.0, -285.2], (5.236, 0.2), DESERT),
    // Oasis of Marr.
    spot("oasis", [427.4, 2.4, 163.9], (5.236, 0.2), DESERT).low(1.0),
    // Everfrost.
    spot(
        "everfrost",
        [1305.5, -63.9, 6345.2],
        (4.1888, 0.12),
        looks((1, 1), [200, 230, 255], (10.0, 500.0), 550.0),
    )
    .low(0.7),
    // Toxxulia Forest.
    spot("tox", [303.9, -13.7, 395.7], (FRAC_PI_2, 0.2), HAZE),
    // The Feerrott.
    spot("feerrott", [1109.3, 24.3, -922.1], (4.1888, 0.2), HAZE),
    // By the bridge in Nektulos.
    spot(
        "nektulos",
        [-1193.4, -8.8, 123.6],
        (2.6, 0.28),
        looks((1, 1), [80, 90, 70], (10.0, 350.0), 350.0),
    )
    .low(0.3),
    // The Field of Bone.
    spot(
        "fieldofbone",
        [-781.6, -78.7, -1204.9],
        (5.236, 0.2),
        KUNARK,
    ),
    // Lake of Ill Omen.
    spot(
        "lakeofillomen",
        [341.9, 138.9, 2569.9],
        (4.7124, 0.12),
        KUNARK,
    )
    .low(0.7),
    // The Swamp of No Hope.
    spot(
        "swampofnohope",
        [1069.1, -9.1, 1302.2],
        (0.0, 0.2),
        looks((1, 1), [210, 200, 210], (60.0, 400.0), 500.0),
    )
    .low(1.0),
    // Eastern Wastes.
    spot("eastwastes", [-4540.1, 556.6, 5817.8], (PI, 0.2), WASTES),
    // Innothule.
    spot(
        "innothule",
        [-1759.7, -28.9, -932.2],
        (FRAC_PI_3, 0.26),
        looks((1, 2), [170, 160, 90], (10.0, 500.0), 550.0),
    ),
    // Lavastorm.
    spot("lavastorm", [-985.2, 3.1, 752.9], (3.6652, 0.2), LAVASTORM),
    // An orc camp in East Commons.
    spot(
        "ecommons",
        [981.6, -55.3, -2674.6],
        (0.3354, 0.2),
        looks((1, 2), [200, 200, 220], (10.0, 800.0), 1400.0),
    ),
    // A dervish camp in North Ro.
    spot("nro", [-1196.0, 4.1, -1238.2], (4.0906, 0.2), DESERT),
    // Before Crushbone's tunnel in Greater Faydark, in less fog than its own.
    spot(
        "gfaydark",
        [2275.4, -11.8, 24.5],
        (2.0323, -0.12),
        looks((1, 2), [230, 255, 200], (100.0, 700.0), 725.0),
    )
    .low(1.0),
    // The wizard spires in the Dreadlands.
    spot(
        "dreadlands",
        [2891.0, 1045.5, -9970.0],
        (0.4636, 0.05),
        looks((1, 1), [235, 235, 235], (200.0, 600.0), 650.0),
    )
    .low(1.0),
    // The path to Unrest's manor.
    spot("unrest", [343.3, 0.0, 0.0], (1.4208, 0.2), UNREST),
    // Before the tunnel to the Temple of Veeshan in the Western Wastes.
    spot(
        "westwastes",
        [375.0, -231.2, -698.0],
        (FRAC_PI_2, -0.03),
        looks((1, 1), [128, 128, 160], (200.0, 1800.0), 1800.0),
    )
    .low(1.0)
    .off(100.0),
    // By the lava in Lavastorm.
    spot(
        "lavastorm",
        [-1046.8, -7.8, -1220.1],
        (5.3478, 0.28),
        LAVASTORM,
    ),
    // The bridge in East Karana.
    spot("eastkarana", [0.2, -28.2, -754.6], (2.9442, 0.2), KARANA),
    // The stone dragon by the Sleeper's Tomb.
    spot(
        "eastwastes",
        [-7331.0, 142.9, -562.0],
        (6.2232, 0.02),
        WASTES,
    ),
    // Outside the main gate of North Qeynos.
    spot(
        "qeynos2",
        [520.0, 4.0, -125.0],
        (4.7124, 0.0),
        looks((1, 2), [200, 200, 220], (10.0, 450.0), 450.0),
    ),
    // The guard tower and the wizard spires in North Karana.
    spot(
        "northkarana",
        [-3867.3, 43.0, -747.0],
        (3.395, 0.08),
        KARANA,
    ),
    // The standing stones round the Splitpaw mound in South Karana.
    spot(
        "southkarana",
        [-3915.7, 0.0, -723.9],
        (1.5926, 0.05),
        KARANA,
    ),
    // The first room of the Temple of Veeshan.
    spot(
        "templeveeshan",
        [-2086.0, -40.0, 494.5],
        (1.687, 0.15),
        looks((0, 0), [60, 10, 10], (30.0, 1200.0), 1200.0),
    )
    .low(0.5),
    // The towers of Firiona Vie.
    spot("firiona", [-3560.9, -80.9, -2580.0], (1.8112, 0.15), KUNARK),
    // The yard behind Unrest's hedges.
    spot("unrest", [431.2, 0.0, -64.7], (0.4854, 0.1), UNREST),
];

/// Every spot once, in an order `seed` gives.
pub fn spots(seed: u64) -> impl Iterator<Item = &'static Spot> {
    let first = usize::try_from(seed % SPOTS.len() as u64).unwrap_or(0);
    SPOTS.iter().cycle().skip(first).take(SPOTS.len())
}
