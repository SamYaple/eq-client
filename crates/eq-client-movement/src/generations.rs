//! Every decision this crate makes by generation, in one table.
//!
//! A generation is a server's dialect ([`GameDialect`]) or the official client an installation holds
//! ([`InstalledClient`]). Feature code
//! asks a named rule here and never names a generation itself, so a new
//! difference between generations is one more row and a new generation is
//! one more column. A source test in `eq-client-core` (`generations_tests.rs`)
//! holds every crate to that.
//!
//! `RoF2` is a placeholder: each of its answers without a read of its
//! program is absent or Titanium's, inferred (recording checklist 6.489).
use eq_client_assets::ui::InstalledClient;
use eq_client_core::GameDialect;

/// The rules for a server's dialect.
pub(crate) const fn dialect(dialect: GameDialect) -> &'static Dialect {
    match dialect {
        GameDialect::Titanium => &DIALECT_TITANIUM,
        GameDialect::EqMac => &DIALECT_EQMAC,
        GameDialect::Rof2 => &DIALECT_ROF2,
    }
}

/// The rules for an installed client.
pub(crate) const fn installed(client: InstalledClient) -> &'static Installed {
    match client {
        InstalledClient::Titanium => &INSTALLED_TITANIUM,
        InstalledClient::EqMac => &INSTALLED_EQMAC,
        InstalledClient::Rof2 => &INSTALLED_ROF2,
    }
}

/// Water, swimming and breath follow this client's program as read, in
/// drawing as in moving.
#[must_use]
pub const fn water_read(client: InstalledClient) -> bool {
    installed(client).water_read
}

/// What this crate decides by the server's dialect, one yes or no for each rule.
#[expect(
    clippy::struct_excessive_bools,
    reason = "a table of yes-or-no rules, one column for each generation"
)]
pub(crate) struct Dialect {
    /// An initial position update can repeat the zone entry in eighths.
    pub(crate) packed_entry: bool,
    /// Key turning is applied per timed frame.
    pub(crate) frame_turns: bool,
    /// Ordinary ground frames follow the read velocity recurrence.
    pub(crate) ground_frames_read: bool,
    /// Melee range is the Mac-era program's fixed rule; elsewhere it is the reach of the two
    /// bodies.
    pub(crate) mac_melee_range: bool,
    /// A step whose endpoint is outside the zone's region tree is refused, unless the body
    /// already is outside it.
    pub(crate) region_tree_bounds_steps: bool,
    /// Swimming frames follow the read recurrence.
    pub(crate) swim_frames_read: bool,
}

/// Titanium's column.
const DIALECT_TITANIUM: Dialect = Dialect {
    packed_entry: true,
    frame_turns: true,
    ground_frames_read: true,
    mac_melee_range: false,
    region_tree_bounds_steps: true,
    swim_frames_read: true,
};

/// The Mac-era client's column.
const DIALECT_EQMAC: Dialect = Dialect {
    packed_entry: false,
    frame_turns: false,
    ground_frames_read: false,
    mac_melee_range: true,
    region_tree_bounds_steps: false,
    swim_frames_read: false,
};

/// `RoF2`'s column.
const DIALECT_ROF2: Dialect = Dialect {
    packed_entry: false,
    frame_turns: false,
    ground_frames_read: false,
    mac_melee_range: false,
    region_tree_bounds_steps: false,
    swim_frames_read: false,
};

/// What this crate decides by the installed client, one yes or no for each rule.
#[expect(
    clippy::struct_excessive_bools,
    reason = "a table of yes-or-no rules, one column for each generation"
)]
pub(crate) struct Installed {
    /// Check Safe Fall against the skill table and read the full skill word.
    pub(crate) trained_safe_fall: bool,
    /// The headroom rule arms whatever the posture and option.
    pub(crate) always_arms_headroom: bool,
    /// The body walks as the program's sphere; elsewhere as the capsule.
    pub(crate) body_sphere: bool,
    /// Walking on a carrier uses the program's walking sweep.
    pub(crate) carrier_walking_sweep: bool,
    /// The automatic duck reads `AllowAutoDuck`; elsewhere `AllowAutoStand`.
    pub(crate) duck_reads_auto_duck: bool,
    /// A body below the floor is held, the retained `RoF2` movement policy.
    pub(crate) holds_below_floor: bool,
    /// Levitation's own movement is read for this generation.
    pub(crate) levitation_read: bool,
    /// A ducked body's room to stand is the Mac-era rule's.
    pub(crate) mac_duck_room: bool,
    /// The headroom probe's radius is a quarter of the stand height; elsewhere a tenth.
    pub(crate) mac_headroom_radius: bool,
    /// The headroom probe permits a missing floor in the three zones the program names.
    pub(crate) missing_floor_zones: bool,
    /// Standing to ducking is itself tested against the room.
    pub(crate) tests_duck: bool,
    /// The fall below the world is checked before a frame, as the program does.
    pub(crate) underworld_read: bool,
    /// Water, swimming and breath follow the program as read.
    pub(crate) water_read: bool,
}

/// Titanium's column.
const INSTALLED_TITANIUM: Installed = Installed {
    trained_safe_fall: true,
    always_arms_headroom: false,
    body_sphere: true,
    carrier_walking_sweep: true,
    duck_reads_auto_duck: true,
    holds_below_floor: false,
    levitation_read: true,
    mac_duck_room: false,
    mac_headroom_radius: false,
    missing_floor_zones: true,
    tests_duck: true,
    underworld_read: true,
    water_read: true,
};

/// The Mac-era client's column.
const INSTALLED_EQMAC: Installed = Installed {
    trained_safe_fall: false,
    always_arms_headroom: true,
    body_sphere: false,
    carrier_walking_sweep: false,
    duck_reads_auto_duck: false,
    holds_below_floor: false,
    levitation_read: false,
    mac_duck_room: true,
    mac_headroom_radius: true,
    missing_floor_zones: false,
    tests_duck: false,
    underworld_read: false,
    water_read: false,
};

/// `RoF2`'s column.
const INSTALLED_ROF2: Installed = Installed {
    trained_safe_fall: false,
    always_arms_headroom: false,
    body_sphere: false,
    carrier_walking_sweep: false,
    duck_reads_auto_duck: false,
    holds_below_floor: true,
    levitation_read: false,
    mac_duck_room: false,
    mac_headroom_radius: false,
    missing_floor_zones: true,
    tests_duck: true,
    underworld_read: false,
    water_read: false,
};
