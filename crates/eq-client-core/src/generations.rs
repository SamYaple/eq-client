//! Every decision this crate makes by generation, in one table.
//!
//! A generation is a server's dialect ([`GameDialect`]). Feature code
//! asks a named rule here and never names a generation itself, so a new
//! difference between generations is one more row and a new generation is
//! one more column. A source test in `eq-client-core` (`generations_tests.rs`)
//! holds every crate to that.
//!
//! `RoF2` is a placeholder: each of its answers without a read of its
//! program is absent or Titanium's, inferred (recording checklist 6.489).
use crate::{GameDialect, server_rules::Server};

/// The rules for a server's dialect.
pub(crate) const fn dialect(dialect: GameDialect) -> &'static Dialect {
    match dialect {
        GameDialect::Titanium => &DIALECT_TITANIUM,
        GameDialect::EqMac => &DIALECT_EQMAC,
        GameDialect::Rof2 => &DIALECT_ROF2,
    }
}

/// The server whose rules a world without one is played by, as the offline
/// viewer's is: the emulator of the client program played.
#[must_use]
pub const fn stand_in(dialect: GameDialect) -> Server {
    match dialect {
        GameDialect::Titanium => Server::EqEmu,
        GameDialect::EqMac => Server::Takp,
        GameDialect::Rof2 => Server::EqEmuRof2,
    }
}

/// What this crate decides by the server's dialect, one yes or no for each rule.
#[expect(
    clippy::struct_excessive_bools,
    reason = "a table of yes-or-no rules, one column for each generation"
)]
pub(crate) struct Dialect {
    /// First-run hotbuttons use the verified sparse class and race defaults.
    pub(crate) seeds_character_hotbar: bool,
    /// The target's target supplies the health gauge and label.
    pub(crate) target_of_target_health: bool,
    /// Manual meal submissions print the original local food or drink lines.
    pub(crate) manual_meal_chat: bool,
    /// Gems, songs and clicked items follow the program's own target rules
    /// (0x411f3d); elsewhere they are unread.
    pub(crate) cast_target_rules_read: bool,
    /// The read-only Bazaar search presentation exists.
    pub(crate) bazaar_search_window: bool,
    /// An item-shaped object click may solicit a supported SDK-authorized container answer.
    pub(crate) solicits_item_container_answers: bool,
    /// The tracking list is built by the client when the skill is pressed (TAKP read 10c);
    /// elsewhere the server sends it.
    pub(crate) builds_track_list: bool,
    /// A witnessed living-to-corpse conversion ends inherited flight.
    pub(crate) corpse_conversion_clears_flight: bool,
    /// Spell damage is described to the player it lands on or comes from.
    pub(crate) describes_spell_impacts: bool,
    /// Damage plays a motion on the spawn it hits.
    pub(crate) flinches: bool,
    /// Discipline commands use the SDK's ordinary cast wait.
    pub(crate) discipline_cast_wait: bool,
    /// The displayed weight is the program's own sum with carried coins; elsewhere it is the
    /// movement weight.
    pub(crate) display_weight_read: bool,
    /// A local Hide or Sneak cancellation is displayed.
    pub(crate) displays_stealth: bool,
    /// A door use path exists at all; `RoF2` has none yet.
    pub(crate) door_use_built: bool,
    /// A recognized native aggregate makes the cached profile guard unknown.
    pub(crate) guards_profile_type: bool,
    /// The program's own chat filters hide local notices here; the other programs are unread
    /// and hide nothing.
    pub(crate) hides_filtered_notices: bool,
    /// An illusion record whose gender byte is 0xff leaves the actor's gender as it is.
    pub(crate) illusion_keeps_gender: bool,
    /// An interruption the server names is printed as the program's `OP_InterruptCast` tail
    /// does (0x45e233, reads R49-51 and R49-51b).
    pub(crate) interrupt_print_read: bool,
    /// Each gem has a clock of its own, as in the Titanium program, or P99's early start
    /// where the spell data selects it.
    pub(crate) keeps_gem_clocks: bool,
    /// Looting continues from the item-taken reply; elsewhere a receipt only retires a view.
    pub(crate) loot_continues_on_reply: bool,
    /// The server's loot-closed reply clears the target (0x52b026, read 6.698).
    pub(crate) loot_reply_clears_target: bool,
    /// Which abilities a player has and which recover comes from the Mac-era program's table,
    /// not from skills alone.
    pub(crate) mac_ability_table: bool,
    /// `/guildstatus` refuses by the Mac-era program's rules.
    pub(crate) mac_guild_status_refusals: bool,
    /// One health packet comes as hit points and as a percent, for every spawn: the hit points
    /// serve the player and the percent serves the others.
    pub(crate) pairs_health_reports: bool,
    /// Environmental damage is said in the Titanium program's lines (reads R49-3 e and
    /// R49-3b).
    pub(crate) prints_hazard_lines: bool,
    /// Rewards, yells and levels are said in the lines read R49-6 found in the Titanium
    /// program.
    pub(crate) prints_reward_lines: bool,
    /// The session's alternate advancement answers are read; `RoF2` sends none yet (6.565).
    pub(crate) reads_advancement: bool,
    /// A language practice the program resolves itself is said by this client (6.597).
    pub(crate) says_language_practice: bool,
    /// The own spawn's level is distinct from the character's gate level.
    pub(crate) separate_spawn_level: bool,
    /// Bind and game-master action notices are shown.
    pub(crate) shows_bind_and_gm_notices: bool,
    /// A camera shake the server names is shown; elsewhere it is logged as not shown.
    pub(crate) shows_camera_shake: bool,
    /// Nimbus and particle effects the server names are shown; elsewhere they are logged as
    /// not shown.
    pub(crate) shows_spawn_effects: bool,
    /// Whether a door holds the player up or stops them comes from its open type, as the
    /// program reads it; elsewhere a door does both.
    pub(crate) solidity_by_open_type: bool,
    /// An incoming duel acceptance is told in this client's line; the Titanium program has no
    /// case for it (read R49-6).
    pub(crate) tells_duel_accepted: bool,
    /// A refused zone entry that restores the character selection is told to the player.
    pub(crate) tells_entry_refused: bool,
    /// Another caster's cast beginning is told in the program's line.
    pub(crate) tells_others_cast_begin: bool,
    /// Buff updates feed the active discipline's state.
    pub(crate) tracks_active_discipline: bool,
    /// Door hinges follow the server's state as received, with this client's own hinge clock
    /// (the Mac-era rule).
    pub(crate) tracks_hinges: bool,
    /// The verified player-trade readiness and item-notice rules apply (send 0x569e4e,
    /// receive 0x454380).
    pub(crate) verified_trade_rules: bool,
    /// Input waits while an ability's reply is outstanding in the zone.
    pub(crate) waits_for_ability_reply: bool,
    /// Verified input-origin casting rules for the Bind Wound controls.
    pub(crate) bandage_input_rules: bool,
}

/// Titanium's column.
const DIALECT_TITANIUM: Dialect = Dialect {
    target_of_target_health: true,
    seeds_character_hotbar: true,
    manual_meal_chat: true,
    cast_target_rules_read: true,
    bazaar_search_window: true,
    solicits_item_container_answers: true,
    builds_track_list: false,
    corpse_conversion_clears_flight: true,
    describes_spell_impacts: true,
    flinches: true,
    discipline_cast_wait: true,
    display_weight_read: true,
    displays_stealth: true,
    door_use_built: true,
    guards_profile_type: true,
    hides_filtered_notices: true,
    illusion_keeps_gender: true,
    interrupt_print_read: true,
    keeps_gem_clocks: true,
    loot_continues_on_reply: true,
    loot_reply_clears_target: true,
    mac_ability_table: false,
    mac_guild_status_refusals: false,
    pairs_health_reports: false,
    prints_hazard_lines: true,
    prints_reward_lines: true,
    reads_advancement: true,
    says_language_practice: false,
    separate_spawn_level: false,
    shows_bind_and_gm_notices: true,
    shows_camera_shake: true,
    shows_spawn_effects: true,
    solidity_by_open_type: true,
    tells_duel_accepted: false,
    tells_entry_refused: true,
    tells_others_cast_begin: true,
    tracks_active_discipline: true,
    tracks_hinges: false,
    verified_trade_rules: true,
    waits_for_ability_reply: true,
    bandage_input_rules: true,
};

/// The Mac-era client's column.
const DIALECT_EQMAC: Dialect = Dialect {
    target_of_target_health: false,
    seeds_character_hotbar: false,
    manual_meal_chat: false,
    cast_target_rules_read: false,
    bazaar_search_window: false,
    solicits_item_container_answers: false,
    builds_track_list: true,
    corpse_conversion_clears_flight: false,
    describes_spell_impacts: false,
    flinches: false,
    discipline_cast_wait: false,
    display_weight_read: false,
    displays_stealth: false,
    door_use_built: true,
    guards_profile_type: false,
    hides_filtered_notices: false,
    illusion_keeps_gender: false,
    interrupt_print_read: false,
    keeps_gem_clocks: false,
    loot_continues_on_reply: false,
    loot_reply_clears_target: false,
    mac_ability_table: true,
    mac_guild_status_refusals: true,
    pairs_health_reports: true,
    prints_hazard_lines: false,
    prints_reward_lines: false,
    reads_advancement: true,
    says_language_practice: true,
    separate_spawn_level: true,
    shows_bind_and_gm_notices: false,
    shows_camera_shake: false,
    shows_spawn_effects: false,
    solidity_by_open_type: false,
    tells_duel_accepted: true,
    tells_entry_refused: false,
    tells_others_cast_begin: false,
    tracks_active_discipline: false,
    tracks_hinges: true,
    verified_trade_rules: false,
    waits_for_ability_reply: false,
    bandage_input_rules: false,
};

/// `RoF2`'s column.
const DIALECT_ROF2: Dialect = Dialect {
    target_of_target_health: false,
    seeds_character_hotbar: false,
    manual_meal_chat: false,
    cast_target_rules_read: false,
    bazaar_search_window: false,
    solicits_item_container_answers: false,
    builds_track_list: false,
    corpse_conversion_clears_flight: false,
    describes_spell_impacts: false,
    flinches: false,
    discipline_cast_wait: false,
    display_weight_read: false,
    displays_stealth: false,
    door_use_built: false,
    guards_profile_type: false,
    hides_filtered_notices: false,
    illusion_keeps_gender: false,
    interrupt_print_read: false,
    keeps_gem_clocks: false,
    loot_continues_on_reply: false,
    loot_reply_clears_target: false,
    mac_ability_table: false,
    mac_guild_status_refusals: false,
    pairs_health_reports: false,
    prints_hazard_lines: false,
    prints_reward_lines: false,
    reads_advancement: false,
    says_language_practice: false,
    separate_spawn_level: false,
    shows_bind_and_gm_notices: false,
    shows_camera_shake: false,
    shows_spawn_effects: false,
    solidity_by_open_type: false,
    tells_duel_accepted: true,
    tells_entry_refused: false,
    tells_others_cast_begin: false,
    tracks_active_discipline: false,
    tracks_hinges: false,
    verified_trade_rules: false,
    waits_for_ability_reply: false,
    bandage_input_rules: false,
};

#[cfg(test)]
#[path = "generations_tests.rs"]
mod tests;
