#![doc = "Engine-independent state shared by EQ client front ends and network adapters."]

pub use eq_client_axes as axes;

pub mod alternate_advancement;
pub mod atlas;
pub mod atomic_file;
pub mod bandolier;
pub mod breath;
pub mod buffs;
pub mod camp;
pub mod chat;
pub mod chat_filters;
pub mod classes;
pub mod contacts;
pub mod daylight;
pub mod doors;
pub mod emotes;
pub mod entities;
pub mod environment;
pub mod file_names;
pub mod gaps;
mod generations;
pub mod ground;
pub mod hotbar;
pub mod locks;
pub mod login_chase;
pub mod logs;
pub mod machine;
pub mod maps;
pub mod movement;
pub mod names;
pub mod no_drop;
pub mod options;
pub mod outbox;
pub mod outfit;
pub mod pet;
pub mod player_models;
/// Admission-scoped adventure and leadership purchase state.
pub mod purchases;
pub mod qol;
pub mod races;
pub mod reading;
pub mod resources;
pub mod select_spots;
pub mod services;
pub mod skills;
pub mod spell_tables;
pub mod targeting;
pub mod tasks;
pub mod tongues;
pub mod track_options;
pub mod whereabouts;
pub mod who;
pub mod world;
pub use eq_network_game::GameDialect;
pub use eq_network_game::abilities;
pub use eq_network_game::appearance;
pub use eq_network_game::bazaar;
pub use eq_network_game::bind_wound;
pub use eq_network_game::boats;
pub use eq_network_game::books;
pub use eq_network_game::characters::{CharacterChoice, CharacterLook};
pub use eq_network_game::chat::{OutboundChat, Tongue};
pub use eq_network_game::clock;
pub use eq_network_game::combat;
pub use eq_network_game::command::GameCommand as ClientCommand;
pub use eq_network_game::command::{JumpPosture, Posture, PostureCommand};
pub use eq_network_game::confirmations;
pub use eq_network_game::control;
pub use eq_network_game::corpses;
pub use eq_network_game::creation;
pub use eq_network_game::deletion;
pub use eq_network_game::disciplines;
pub use eq_network_game::filters;
pub use eq_network_game::movement::RootRules;
pub use eq_network_game::played;
pub use eq_network_game::rules;
pub use eq_network_game::vision;
pub use generations::stand_in as stand_in_server;
pub mod character_creation;
pub use eq_network_game::effects;
pub use eq_network_game::exchange;
pub use eq_network_game::food;
pub use eq_network_game::group;
pub use eq_network_game::guild;
pub use eq_network_game::hazards;
pub use eq_network_game::inventory;
pub use eq_network_game::items;
pub use eq_network_game::knights;
pub use eq_network_game::listing;
pub use eq_network_game::loot;
pub use eq_network_game::merchant;
pub use eq_network_game::money;
pub use eq_network_game::movement::{
    BackwardCalibration, DiagonalAlong, DiagonalRates, EqMacFatigueInputs, GroundState,
    GroundedDiagonal, HeadingUpdate, MotionCalibration, MovementMode, MovementRequest, Pace,
    SpeedInputAcceptance, SpeedInputState, SpeedInputUnavailable, SpeedInputs, StepCommand,
    StrafeCalibration, StrafeSide, Support, WalkCalibration,
};
pub use eq_network_game::pets;
pub use eq_network_game::poisons;
pub use eq_network_game::popups::Marquee;
pub use eq_network_game::raid;
pub use eq_network_game::reach;
pub use eq_network_game::reports;
pub use eq_network_game::resurrection;
pub use eq_network_game::server_rules;
pub use eq_network_game::servers;
pub use eq_network_game::settings;
pub use eq_network_game::socials;
pub use eq_network_game::spells::BookActionStatus;
pub use eq_network_game::spells::CastAnswer;
pub use eq_network_game::spells::CastCommand;
pub use eq_network_game::spells::CastingOptions;
pub use eq_network_game::spells::SpellBook;
pub use eq_network_game::spells::SpellUpdate;
pub use eq_network_game::spells::{BardMemorization, MemorizationInputs, MemorizationProgress};
pub use eq_network_game::spells::{CastProducerKey, CastProducerOutcome};
pub use eq_network_game::spells::{
    SpellbookAction, SpellbookAnswer, SpellbookCommand, SpellbookOptions,
};
/// The places on the spellbook's two open pages, eight on each, as the
/// official client's window numbers them (`SBW_Spell0` to `SBW_Spell15`).
pub const BOOK_PLACES: usize = 16;
pub use eq_network_game::stamp;
pub use eq_network_game::stats;
pub use eq_network_game::sysinfo::{Machine, SysInfo, WindowsVersion};
pub use eq_network_game::targets;
pub use eq_network_game::tracking;
pub use eq_network_game::tradeskills;
pub use eq_network_game::training;
pub use eq_network_game::zones;
pub use eq_network_game::zoning::ZoneOffer;
pub use eq_network_game::zoning::ZoneRejection;
pub use eq_network_game::zoning::ZoningAnswer;
pub use eq_network_game::zoning::{
    LeaveCommand, LocalPadCompletion, LocalPadCrossing, PadArrivalStep, PadLines,
    SameZoneRelocation, ZoneLineDestination, ZoningCommand,
};
pub use eq_network_game::{inspection, popups};

pub use eq_network_game::buffs::{Buff, BuffUpdate, InvisibilityStep, SpellEffect};
pub use eq_network_game::world::{
    BaseAttributes, CampEnd, CampStatus, Capability, Coins, ItemHitPoints, PlayerState,
    Position as WorldPosition, PostureState, SpawnKind, SpawnState, WorldEvent,
};

/// A worker's on-demand submitted-position counter, separate from motion admission.
#[derive(Clone, Copy, Debug)]
pub struct MovementPacketSnapshot {
    /// Exact zone admission that answered the read-only request.
    pub session_id: u64,
    /// Host correlation identity; not a movement creation stamp.
    pub request_id: u64,
    /// Typed worker attempt; counts from different attempts cannot be compared.
    pub run_id: u64,
    /// Successful player-position transport submissions, not accepted proposals.
    pub sent: u64,
    /// Monotonic worker observation time in this process.
    pub observed: std::time::Instant,
    /// Wall-clock log coordinate, not an elapsed-time authority.
    pub unix_timestamp_ms: i64,
}

/// Exact receive freshness from the current worker, outside ordered gameplay news.
/// This is the transport owner's processing clock, not an inferred packet arrival
/// or proof that the server is silent. Never retain it across worker replacement.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TransportFreshness {
    /// The actual SDK run bound to this worker's observation.
    pub run_id: u64,
    /// The exact zone admission for which the receive owner is active.
    pub session_id: u64,
    /// The transport's exact monotonic accepted-receive timestamp in this process.
    pub received_at: std::time::Instant,
}

impl TransportFreshness {
    /// Reads age only for the consumer's current admitted session. Obtain this
    /// snapshot from that session's current live worker; a matching numeric
    /// admission alone does not establish worker identity. Future timestamps
    /// and missing or lagging admission are unknown, never a healthy zero.
    #[must_use]
    pub fn age_at(
        self,
        admission: Option<u64>,
        now: std::time::Instant,
    ) -> Option<std::time::Duration> {
        if admission == Some(self.session_id) {
            now.checked_duration_since(self.received_at)
        } else {
            None
        }
    }
}

/// The connection's round trip times in milliseconds, as `/netstats` shows
/// them under "Ping Times"; every one is 0 until measured.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct PingTimes {
    /// The round trip the session reports to the server as its own.
    pub master: u32,
    /// The mean statistics round trip.
    pub average: u32,
    /// The shortest statistics round trip.
    pub low: u32,
    /// The longest statistics round trip.
    pub high: u32,
    /// The latest statistics round trip.
    pub last: u32,
    /// The mean time from a reliable packet's send to its acknowledgment.
    pub reliable_average: u32,
}

/// Messages crossing the worker/presentation boundary. Queues are bounded by the host.
#[derive(Clone, Debug)]
pub enum WorldUpdate {
    /// Read-only diagnostic boundary; never advances accepted movement.
    MovementPacketSnapshot(MovementPacketSnapshot),
    /// A producer-bound installed-spell provider fact, independent of admission.
    SpellTable(spell_tables::Envelope),
    /// A typed game-state change.
    Game(WorldEvent),
    /// The connection's round trip times, with each status the session
    /// makes (every 30 seconds in a zone); no gameplay authority.
    PingTimes(PingTimes),
    /// Where the connection stands; anything but connected disables local
    /// gameplay input immediately.
    Connection(world::Link),
    /// Local file-check progress: completed operands, total operands, bytes read.
    /// No gameplay authority; `None` only clears the temporary indication.
    CheckingFiles(Option<(usize, usize, u64)>),
    /// The server let the player in but named installed game files that
    /// aren't the ones it expects. No gameplay authority.
    FilesOutdated(Vec<String>),
    /// A decoded line for the on-screen communication log.
    Chat(chat::ChatLine),
    /// A server string-table message; presentation resolves the ID locally.
    ServerMessage {
        /// Index into the user's installed `eqstr_us.txt`.
        string_id: u32,
        /// Ordered `%1`, `%2`, ... substitutions supplied by the server.
        arguments: Vec<chat::RichText>,
        /// The message type the server gave it, by which the official client
        /// colours its line; None where a generation's layout is not checked.
        message_type: Option<u32>,
    },
}

/// Converts an EQ position to the renderer's frame. `eq_client_axes` owns the
/// conversion, the reflection between EQ's frame and the renderer's included;
/// this and [`world_position`] adapt it to protocol positions.
pub fn render_position(position: WorldPosition) -> [f32; 3] {
    eq_client_axes::from_world(glam::Vec3::new(position.x, position.y, position.z)).to_array()
}

/// Converts an EQ direction or offset, such as a velocity, to the
/// renderer's frame, by the same axes as [`render_position`].
#[must_use]
pub fn render_vector(vector: [f32; 3]) -> [f32; 3] {
    eq_client_axes::from_world(glam::Vec3::from_array(vector)).to_array()
}

/// Heading conversions, derived from the same axes as [`render_position`].
pub use eq_client_axes::{FULL_TURN, model_yaw, render_heading, static_yaw, world_heading};

/// `EQEmu`'s per-model exceptions to its 3.125 z offset factor, in its order, with
/// the IDs of the `Race::` constants it names in the comments (common/races.h).
const Z_FACTORS: [(u32, f32); 46] = [
    (436, 0.577), // Basilisk
    (430, 0.5),   // Drake2
    (432, 1.9),   // Drake3
    (435, 0.93),  // Dragon
    (450, 0.938), // LavaSpider
    (479, 0.8),   // Alligator2
    (451, 0.816), // LavaSpiderQueen
    (437, 0.527), // Dragon2
    (439, 1.536), // Puma2
    (415, 1.0),   // Rat
    (438, 0.776), // Dragon3
    (452, 0.776), // Dragon4
    (441, 0.816), // SpiderQueen
    (440, 0.938), // Spider
    (46, 1.0),    // Imp
    (468, 1.0),   // Snake
    (459, 1.0),   // Corathus
    (462, 1.5),   // DrachnidCocoon
    (530, 1.2),   // Dragon5
    (549, 0.5),   // Goo4
    (548, 0.5),   // Goo3
    (547, 0.5),   // Goo2
    (604, 1.2),   // Dracolich
    (653, 5.9),   // Telmira
    (658, 4.0),   // MorellThule
    (323, 5.0),   // AnimatedArmor
    (663, 5.0),   // Amygdalan
    (147, 4.0),   // IksarSpirit
    (664, 4.0),   // Sandman
    (49, 9.0),    // LavaDragon
    (703, 9.0),   // AlaranSentryStone
    (668, 5.0),   // Rabbit
    (158, 7.0),   // Wurm
    (669, 7.0),   // BlindDreamer
    (187, 0.5),   // Siren
    (90, 0.5),    // HalasCitizen
    (190, 0.5),   // Othmir
    (183, 0.6),   // Coldain
    (14, 1.2),    // Werewolf
    (8, 0.7),     // Dwarf
    (216, 1.4),   // Horse
    (175, 1.75),  // EnchantedArmor
    (63, 1.75),   // Tiger
    (66, 1.0),    // StatueOfRallosZek
    (687, 2.0),   // Goral
    (686, 2.0),   // Selyrah
];

/// The size `EQEmu` uses for a spawn sent with size 0, as players are (common/
/// races.cpp `GetRaceGenderDefaultHeight`, the same for both genders of these
/// races). Only playable races are listed; other models use 6, as `EQEmu` does
/// past the end of its table.
fn default_size(race: u32) -> f32 {
    match race {
        2 | 130 => 7.0,     // Barbarian, Vah Shir
        4 | 6 | 330 => 5.0, // Wood Elf, Dark Elf, Froglok
        7 => 5.5,           // Half Elf
        8 => 4.0,           // Dwarf
        9 => 8.0,           // Troll
        10 => 9.0,          // Ogre
        11 => 3.5,          // Halfling
        12 => 3.0,          // Gnome
        _ => 6.0,           // Human, Erudite, High Elf, Iksar and other models
    }
}

/// How far above its feet a spawn's reported position sits: 0.2 × size × a
/// per-model factor, exactly as `EQEmu` places mobs it moves (zone/waypoints.cpp
/// `Mob::GetZOffset`), with the race's default size when none was sent. Used
/// only for the player's own body, whose z we send; remote models are drawn by
/// [`drawn_feet_offset`]. What a non-human player sends is recording item 1.11.
/// Unverified against a P99 capture.
#[must_use]
pub fn z_offset(race: u32, size: f32) -> f32 {
    let factor = Z_FACTORS
        .iter()
        .find(|(model, _)| *model == race)
        .map_or(3.125, |(_, factor)| *factor);
    0.2 * size_or_default(race, size) * factor
}

/// The height above its soles at which a model hangs from its spawn's
/// reported position, in the model's own units, before its drawn scale: the
/// Mac-era program starts a spawn's stand height at this and multiplies it
/// by the scale it draws the model at (program read N1, 0x51f79b). The
/// Titanium program takes the height from the model (0x4b6d42), not yet
/// read: this stands in for it there (recording checklist 6.347).
pub const STAND_HEIGHT: f32 = 3.125;

/// How far under a remote spawn's reported position its soles are drawn, its
/// stand height: [`STAND_HEIGHT`] × the scale its model is drawn at, which is
/// 0.625 × size for a classic model drawn at size × 0.2. A local server's
/// static spawns of five humanoid races in four cities, short races
/// included, all sat at floor + 0.625 × their own size, and the classic
/// meshes share one shape about their origin, so `EQEmu`'s per-model factors
/// (applied by the server only to mobs it moves) play no part here. A mob
/// the server has moved to its own lower height draws into the floor, as the
/// official client is expected to draw it (recording item 6.231).
#[must_use]
pub fn drawn_feet_offset(scale: f32) -> f32 {
    STAND_HEIGHT * scale
}

/// Where a remote model's soles are drawn, in renderer coordinates: on the
/// floor of `world` when one lies above `soles` (the reported position less
/// [`drawn_feet_offset`]) by up to 0.6 × size or below it by up to 0.5, else at
/// `soles`. `EQEmu` places a spawn it has moved at its own per-model height, up
/// to (0.625 − 0.2 × factor) × size under where a standing one sits, and
/// nothing in the spawn says which rule produced its z, so the floor decides.
/// The fix only ever raises a model: a standing spawn's soles already sit a
/// little over the floor, so the reach down is kept short, and a low flyer, a
/// mob on a lift or a door (doors are not in this geometry) or one over ground
/// this geometry lacks stays where the server says. `size` is the size the
/// model is drawn by: the size sent, or its race's default, as the installed
/// client takes it. Inferred; recording item 6.231.
#[must_use]
pub fn grounded_soles(world: &movement::CollisionWorld, soles: glam::Vec3, size: f32) -> f32 {
    let reach = 0.6 * size;
    world.ground(soles, reach, 0.5).unwrap_or(soles.y)
}

/// How a carried spawn on the ground falls between the server's reports, in
/// the program's own units: its fall speed is in units a 50 ms step.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CarriedFall {
    /// What the fall speed gains each step: the zone header's gravity, 0.4
    /// by default.
    pub gravity: f32,
    /// The share of the fall speed each call keeps, the vertical D: 0.99.
    pub kept: f32,
    /// Where a spawn that falls under the zone is put back, once its zone's
    /// header has come: None leaves it falling.
    pub underworld: Option<UnderworldReturn>,
}

/// A zone's top and lowest heights, as its header gives them. The Titanium
/// program copies the header into its zone block at 0x9239e0 (the classic
/// model scale flag at +592 lands at 0x9239e0 + 0x250, read N1b), so the
/// globals it tests a fall against, 0x923bd8 and 0x923bdc, are the header's
/// +504 and +508, these two (inferred from the offsets).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ZoneHeights {
    /// The height the emulators' structs name `max_z`; the Titanium program
    /// keeps it at 0x923bd8.
    pub top: f32,
    /// The height below which a body is under the world; the Titanium
    /// program keeps it at 0x923bdc.
    pub underworld: f32,
}

/// Where a carried spawn that falls with no floor under it is put back. The
/// Titanium program finds no floor there (its floor finder gives -1e27), so
/// the spawn falls every step and nothing lands it, as an NPC carried over a
/// hole or off the collision's edge does, since only the player is refused
/// those (R-t, 0x48bb4e); once its feet pass the zone's lowest height, the
/// landing routine (0x48b6c5), for a spawn other than the player's, finds
/// the zone's top surface at the spawn's spot, straight down from 32,000,
/// and puts the spawn on it if that surface is more than 10 under the zone's
/// top, else leaves it be (R-s Titanium addendum, section 5: 0x923bdc,
/// 0x439f26, 0x923bd8, 0x478474). The program does so only in zones with a
/// flag at 0x923b88 whose meaning is unread, here taken as set in every
/// zone; `EQMac` is taken to do the same until read (checklist 6.362).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UnderworldReturn {
    /// The zone's lowest height: the zone header's underworld, which the
    /// program's zone block keeps at 0x923bdc.
    pub underworld: f32,
    /// The zone's top surface must lie under this height for the spawn to be
    /// put on it: the header's `max_z` (the program's 0x923bd8), less 10.
    pub highest: f32,
    /// The height the search for the top surface starts from: 32,000.
    pub search_from: f32,
}

impl UnderworldReturn {
    /// The height a spawn fallen under the zone at `spot` is put back at: the
    /// first surface straight down from [`Self::search_from`], if it lies
    /// under [`Self::highest`]. None leaves it be, as where no surface lies
    /// under that spot at all (the program's search then gives -1e27, so a
    /// spawn it puts there is lost from view either way).
    #[must_use]
    pub fn put_back(&self, world: &movement::CollisionWorld, spot: glam::Vec2) -> Option<f32> {
        let from = glam::Vec3::new(spot.x, self.search_from, spot.y);
        world
            .ground(from, 0.0, 2.0 * self.search_from.abs())
            .filter(|&top| top < self.highest)
    }
}

/// Where a carried model's soles were drawn the frame before, since its
/// latest report.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DrawnSoles {
    /// Their height, in renderer coordinates.
    pub height: f32,
    /// Their spot across the ground.
    pub spot: glam::Vec2,
    /// Its fall speed, in units a 50 ms step, downward negative: 0 while it
    /// stands on a floor. None until it has stood on one since the report.
    pub fall: Option<f32>,
}

/// Where a remote model's soles are drawn, in renderer coordinates, as the
/// client carries it on between the server's reports, `steps` 50 ms steps
/// after the frame before (`previous`), as both programs draw a spawn on the
/// ground: its height falls from where it was drawn under the zone's gravity
/// (the fall speed gains `fall.gravity` × steps, then keeps `fall.kept` of
/// itself, and the height moves by it × steps, steps held to 3), and where
/// its soles pass a floor, or one lies above them within its stand height
/// ([`z_offset`]), it stands on the floor nearest the height it was drawn
/// at, its fall stopped. So it rises to the floor at once, comes down a slope or off a
/// ledge under gravity, a little behind the floor going down, and with no
/// floor under it falls until the next report, or until it passes under the
/// zone and is put back on its top surface ([`UnderworldReturn`]). Read for Titanium (Decompile
/// R-z, 11-01, and the 12-01 read: the gravity in the motion step 0x4bfe0f,
/// which R-z took for 0x4850a0, the spawn's constructor; the landing check 0x48b6c5 and
/// the floor finder 0x48a0fc, which takes a face at any angle) and in part
/// for `EQMac` (0x50ba07, 0x4b3a84, 0x4b479e). The reach up is read too:
/// both programs sweep for the floor from the spawn's origin, its stand
/// height above its feet (6.344): `stand`, its [`drawn_feet_offset`]
/// (Titanium's height inferred, 6.347), the `EQMac` sweep starting a further 0.5 up, which
/// is left out here; the sweep's radius is applied as `falls::TITANIUM` reads it
/// for Titanium and is otherwise left out (6.336). Neither `EQEmu` nor P99 sends vertical motion while
/// its own z follows the floor, so a model drawn at its reported height
/// would float down a slope and sink into one going up until the next
/// report.
///
/// It falls only once a floor has come within that stand height of its
/// carried soles, above or below, since its latest report: at the report it stands
/// on such a floor above them, or falls from them onto one below, as the
/// program falls from a reported height. Without an established gravity mode,
/// one reported further off the floor keeps its carried height (`soles`), as
/// a flyer does, until a floor comes within that reach. A caller that knows
/// the report belongs to a gravity-enabled spawn starts it with
/// [`reported_soles`], including a speed of zero. The fallback remains inferred
/// for spawns whose gravity mode is not established (checklist 6.337), the stand
/// height's reach down included. A P99 player running downhill is reported up to 1.4 over our
/// floor at a 0.625 × size feet offset (pair 967 of the 11-01 sitting).
#[must_use]
pub fn carried_soles(
    world: &movement::CollisionWorld,
    previous: Option<DrawnSoles>,
    soles: glam::Vec3,
    stand: f32,
    fall: CarriedFall,
    steps: f32,
) -> DrawnSoles {
    let reach = stand;
    let spot = glam::Vec2::new(soles.x, soles.z);
    if let Some(DrawnSoles {
        height,
        fall: Some(speed),
        ..
    }) = previous
    {
        let steps = if steps.is_finite() {
            steps.clamp(0.0, 3.0)
        } else {
            0.0
        };
        let speed = (speed - fall.gravity * steps) * fall.kept;
        if speed > 0.0 {
            // On its way up it leaves the floor under it. A ceiling over
            // its origin stops it, a hair short, and leaves its speed for
            // gravity to take; a floor that comes over its soles, under
            // its origin, it lands on.
            const HAIR: f32 = 0.001;
            let origin = glam::Vec3::new(soles.x, height + stand, soles.z);
            let rise = speed * steps;
            let rise = world
                .ray_distance(origin, glam::Vec3::Y, rise + HAIR)
                .map_or(rise, |room| (room - HAIR).clamp(0.0, rise));
            let height = height + rise;
            let from = glam::Vec3::new(soles.x, height, soles.z);
            return match world.nearest_ground(from, reach, 0.0) {
                Some(floor) if floor > height && floor < height + stand => DrawnSoles {
                    height: floor,
                    spot,
                    fall: Some(0.0),
                },
                _ => DrawnSoles {
                    height,
                    spot,
                    fall: Some(speed),
                },
            };
        }
        let below = -speed * steps;
        let from = glam::Vec3::new(soles.x, height, soles.z);
        if let Some(floor) = world.nearest_ground(from, reach, below) {
            return DrawnSoles {
                height: floor,
                spot,
                fall: Some(0.0),
            };
        }
        // A fall ends in water or lava: the program's water takes most of
        // a vertical speed each call, so a spawn that comes down into it
        // stops under the surface instead of going on to the bed. Drawn
        // here as held where its origin is in the liquid and no floor
        // lies within its stand height under it; the program's own
        // slowing over its first calls is left out. One with such a floor
        // under it comes down onto it and wades, as before.
        if world
            .liquid_at(glam::Vec3::new(soles.x, height + stand, soles.z))
            .is_some()
            && world.nearest_ground(from, reach, reach).is_none()
        {
            return DrawnSoles {
                height,
                spot,
                fall: Some(0.0),
            };
        }
        let height = height - below;
        // Whether the program's move (0x478474) also stops the fall is
        // unread: the next step stands it on that surface either way.
        let height = fall
            .underworld
            .filter(|underworld| height < underworld.underworld)
            .and_then(|underworld| underworld.put_back(world, spot))
            .unwrap_or(height);
        return DrawnSoles {
            height,
            spot,
            fall: Some(speed),
        };
    }
    reported_soles(world, soles, stand, None)
}

/// Where a remote model's soles are drawn as a report puts them, or while no
/// floor has come within its stand height since ([`carried_soles`], which
/// carries them on from here). `rise` is the vertical speed the report gave
/// a gravity-enabled spawn, in units a 50 ms step, upward positive.
/// `Some(0.0)` starts an ordinary fall from rest even far above the floor;
/// `None` retains the conservative floor-based behavior for an unknown mode
/// or one the server keeps out of gravity.
///
/// A report sets a spawn's speed outright, its vertical speed too (TAKP
/// read R1 (b); Titanium: the decoder 0x465304 writes the same field the
/// motion step 0x4bfe0f takes gravity from, read 12-01). That step runs
/// once a frame for every spawn with gravity on, which is every spawn in
/// move mode 0: its vertical speed loses the zone's gravity × the frame's
/// 50 ms spans, keeps 0.99 of itself once a call, and moves the height by
/// itself × the spans; the landing check 0x48b6c5 stops it and stands it
/// on the floor only when its feet are under the floor, so one on a floor
/// with a speed upward leaves it. So a spawn reported in the air with a
/// vertical speed of its own, as a jumping player is, goes on from the
/// reported height at that speed: up, over and down onto the floor,
/// however far under it the floor is ([`carried_soles`] carries it, with
/// `fall.gravity` and `fall.kept`). Zero speed does not disable gravity in
/// mode 0. Without a speed/mode distinction a jumper is drawn falling
/// from rest at each report, or hanging at the report's height when the
/// floor is more than its stand height under it.
///
/// The program's collision sweep (0x48acef) stops a spawn's rise at a
/// ceiling and leaves its speed for gravity; [`carried_soles`] casts a ray
/// up from its origin for that, so a head can still enter a ceiling by its
/// height over the origin. Left out: the program stops the speed of a
/// spawn held in place for three calls, and of a player's spawn in
/// animation 0x19 or 0x25 with a speed between 0 and 1. Ours: one reported
/// under the floor within its stand height is stood on the floor at once,
/// as before, and keeps a speed upward, where the program would stop it if
/// its first move left its feet under the floor; our floor is not the
/// program's to the hair.
///
/// One whose origin is in water or lava keeps the rule it had, since the
/// program's water takes most of a vertical speed each call (0.2 or 0.15
/// kept) and this client carries no remote spawn through a liquid yet.
#[must_use]
pub fn reported_soles(
    world: &movement::CollisionWorld,
    soles: glam::Vec3,
    stand: f32,
    rise: Option<f32>,
) -> DrawnSoles {
    let reach = stand;
    let spot = glam::Vec2::new(soles.x, soles.z);
    let rise = rise.filter(|speed| {
        speed.is_finite() && world.liquid_at(soles + glam::Vec3::Y * stand).is_none()
    });
    let speed = rise.unwrap_or(0.0);
    match world.ground(soles, reach, reach) {
        // A floor above the soles, or at them, it stands on at once, and
        // leaves if it is on its way up.
        Some(floor) if floor >= soles.y => DrawnSoles {
            height: floor,
            spot,
            fall: Some(speed.max(0.0)),
        },
        // One under them it falls onto from there, or rises from there.
        Some(_) => DrawnSoles {
            height: soles.y,
            spot,
            fall: Some(speed),
        },
        None if rise.is_some() => DrawnSoles {
            height: soles.y,
            spot,
            fall: Some(speed),
        },
        None => DrawnSoles {
            height: soles.y,
            spot,
            fall: None,
        },
    }
}

/// How long a drawn model takes to slide from where it was drawn onto a new
/// report's carried point: 0.1 s.
pub const CORRECTION_SECONDS: f32 = 0.1;

/// The part of a report's correction a drawn model still has to make. The
/// official client draws a spawn at its carried point, which each report
/// moves outright (Titanium read R2, `EQMac` R1); this client draws it at
/// that point plus what is left of the jump the report made, which shrinks
/// evenly to nothing over [`CORRECTION_SECONDS`], so a correction shows as a
/// short slide and steady motion is drawn where the program draws it, not
/// behind it. Display only, and ours (checklist 6.345).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Correction {
    /// The jump left to make: where the model was drawn less where the
    /// report put it.
    offset: glam::Vec3,
    /// The seconds of the slide left.
    left: f32,
}

impl Correction {
    /// No correction left to make.
    pub const NONE: Self = Self {
        offset: glam::Vec3::ZERO,
        left: 0.0,
    };

    /// Starts the slide from where the model was `drawn` onto a report's
    /// carried point, `target`.
    #[must_use]
    pub fn new(drawn: glam::Vec3, target: glam::Vec3) -> Self {
        let offset = drawn - target;
        if offset.is_finite() {
            Self {
                offset,
                left: CORRECTION_SECONDS,
            }
        } else {
            Self::default()
        }
    }

    /// Where the model is drawn `seconds` on, when its carried point is
    /// `target` then.
    pub fn advance(&mut self, target: glam::Vec3, seconds: f32) -> glam::Vec3 {
        if seconds.is_finite() && seconds > 0.0 {
            self.left = (self.left - seconds).max(0.0);
        }
        target + self.offset * (self.left / CORRECTION_SECONDS)
    }
}

/// How far a corpse leans to lie along the floor under it, each way, at
/// most: 35°.
pub const MOST_TILT: f32 = 35.0 * std::f32::consts::PI / 180.0;

/// How a corpse's body leans to lie along the floor under it, in the
/// renderer's frame, as turns about its root's own axes after its heading:
/// the root's rotation becomes heading × pitch × roll ([`Self::rotation`]).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Tilt {
    /// The turn about the root's side-to-side axis (its X), in radians: a
    /// negative pitch raises the way it faces (its Z).
    pub pitch: f32,
    /// The turn about the way it faces (its Z), in radians: a positive roll
    /// raises its X side.
    pub roll: f32,
}

impl Tilt {
    /// The lean as a rotation in the root's own frame, pitch then roll, to
    /// follow its heading.
    #[must_use]
    pub fn rotation(self) -> glam::Quat {
        glam::Quat::from_rotation_x(self.pitch) * glam::Quat::from_rotation_z(self.roll)
    }

    /// This share of the lean, from none at 0 to all of it at 1, as a body
    /// falling into it.
    #[must_use]
    pub fn share(self, share: f32) -> Self {
        let share = share.clamp(0.0, 1.0);
        Self {
            pitch: self.pitch * share,
            roll: self.roll * share,
        }
    }

    /// Whether it leans not at all, as a body on flat ground.
    #[must_use]
    pub fn upright(self) -> bool {
        self.pitch == 0.0 && self.roll == 0.0
    }
}

/// How a corpse leans to lie along the floor of `world` under it: its soles
/// at `soles` (as [`carried_soles`] draws them), its root turned `yaw` about
/// the renderer's Y, and its body lying `length` from its soles along the
/// way it faces in its death clip's last frame (negative where it lies
/// behind them), in world units. The floor is sampled where the body is: at
/// the soles, at half the length and at the length along the side the body
/// lies, and at two points across the body from its middle, an eighth of
/// the length to each side (half of a side span a quarter of the length),
/// each with a reach of up 0.6 × size and down 0.5 plus the distance from
/// the soles. The pitch is the
/// least-squares slope of the floor along the body over the samples it has,
/// and the roll the slope between the two side samples, each clamped to
/// [`MOST_TILT`]. A sample with no floor in reach is skipped: with no floor
/// at the soles the body stays upright, with no other sample along the body
/// the pitch stays level, and with either side sample missing the roll
/// stays level. Adam's choice (10-20); what the official client does is
/// inferred, checklist item 6.282.
#[must_use]
pub fn corpse_tilt(
    world: &movement::CollisionWorld,
    soles: glam::Vec3,
    yaw: f32,
    length: f32,
    size: f32,
) -> Tilt {
    let reach = 0.6 * size;
    let floor =
        |offset: glam::Vec3| world.nearest_ground(soles + offset, reach, 0.5 + offset.length());
    if !length.is_finite() || length == 0.0 || floor(glam::Vec3::ZERO).is_none() {
        return Tilt::default();
    }
    let facing = glam::Vec3::new(yaw.sin(), 0.0, yaw.cos());
    let across = glam::Vec3::new(yaw.cos(), 0.0, -yaw.sin());
    // The way the body lies from its soles, as its death clip lays it.
    let body = facing * length.signum();
    let reach_along = length.abs();
    // The floor along the body, by distance from the soles, fitted by least
    // squares; a fit needs the soles and one more.
    let along: Vec<(f32, f32)> = [0.0, reach_along / 2.0, reach_along]
        .into_iter()
        .filter_map(|distance| Some((distance, floor(body * distance)?)))
        .collect();
    let rise = (along.len() >= 2).then(|| {
        #[allow(clippy::cast_precision_loss, reason = "at most three samples")]
        let count = along.len() as f32;
        let mean = |pick: fn(&(f32, f32)) -> f32| along.iter().map(pick).sum::<f32>() / count;
        let (x, y) = (mean(|sample| sample.0), mean(|sample| sample.1));
        let covariance: f32 = along.iter().map(|(at, h)| (at - x) * (h - y)).sum();
        let variance: f32 = along.iter().map(|(at, _)| (at - x).powi(2)).sum();
        covariance / variance
    });
    // The rise toward the root's Z is what the pitch lowers.
    let pitch = rise.map_or(0.0, |rise| {
        -(rise * length.signum()).atan().clamp(-MOST_TILT, MOST_TILT)
    });
    let middle = body * (reach_along / 2.0);
    let offset = reach_along / 8.0;
    let roll = floor(middle + across * offset)
        .zip(floor(middle - across * offset))
        .map_or(0.0, |(raised, lowered)| {
            (raised - lowered)
                .atan2(2.0 * offset)
                .clamp(-MOST_TILT, MOST_TILT)
        });
    Tilt { pitch, roll }
}

/// The size sent, or the race's default when it is missing or not positive:
/// the height a spawn of the race is drawn at, as `EQEmu` sizes players.
#[must_use]
pub fn size_or_default(race: u32, size: f32) -> f32 {
    if size.is_finite() && size > 0.0 {
        size
    } else {
        default_size(race)
    }
}

/// Converts a renderer position back to EQ world coordinates, undoing
/// [`render_position`].
pub fn world_position(position: [f32; 3], heading: f32) -> WorldPosition {
    let world = eq_client_axes::to_world(glam::Vec3::from_array(position));
    WorldPosition {
        x: world.x,
        y: world.y,
        z: world.z,
        heading,
    }
}

/// Server death notification retained during the bind-transfer lifecycle.
pub use eq_network_game::zoning::Death;
/// Preserved item link and server-supplied inspection result.
pub use eq_network_game::{
    chat::ItemLink,
    items::{EquipmentRules, ItemBonuses, ItemDetails, ItemStat},
};

#[cfg(test)]
mod tests;
