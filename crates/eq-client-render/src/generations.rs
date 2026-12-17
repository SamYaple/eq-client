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

/// The wire generation an installed client speaks.
pub(crate) const fn speaks(client: InstalledClient) -> GameDialect {
    match client {
        InstalledClient::Titanium => GameDialect::Titanium,
        InstalledClient::EqMac => GameDialect::EqMac,
        InstalledClient::Rof2 => GameDialect::Rof2,
    }
}

/// The character creation rules an installed client's preview uses.
pub(crate) const fn creation(client: InstalledClient) -> eq_client_core::creation::Rules {
    match client {
        // Titanium's, inferred for RoF2 (6.489).
        InstalledClient::Titanium | InstalledClient::Rof2 => {
            eq_client_core::creation::Rules::Titanium
        }
        InstalledClient::EqMac => eq_client_core::creation::Rules::EqMac,
    }
}

/// How far the installed generation's program reaches a merchant, where
/// it is read: TAKP's 3-D 20 (eq-network's reach table); Titanium's is
/// unread (6.312), and the server alone decides.
pub(crate) const fn merchant_reach(
    client: InstalledClient,
) -> Option<eq_client_core::reach::Reach> {
    match client {
        // Titanium's, inferred for RoF2 (6.489).
        InstalledClient::Titanium | InstalledClient::Rof2 => {
            eq_client_core::reach::TITANIUM.merchants
        }
        InstalledClient::EqMac => eq_client_core::reach::EQMAC.merchants,
    }
}

/// The verified skills picker uses the installed Skills-window presence rule.
/// Other programs retain their previous learned-skill picker until independently read.
pub(crate) const fn picker_uses_skill_presence(client: InstalledClient) -> bool {
    match client {
        InstalledClient::Titanium => true,
        InstalledClient::EqMac | InstalledClient::Rof2 => false,
    }
}

/// What this crate decides by the server's dialect, one yes or no for each rule.
#[expect(
    clippy::struct_excessive_bools,
    reason = "a table of yes-or-no rules, one column for each generation"
)]
pub(crate) struct Dialect {
    /// AA window opening uses the admitted profile's expansion/GM evidence.
    pub(crate) aa_profile_window: bool,
    /// Alternate advancement purchases are offered.
    pub(crate) aa_purchases: bool,
    /// An arrival on a boat sweeps down by the read depth; elsewhere by the old fixed drop.
    pub(crate) boat_sweep_depth_read: bool,
    /// The body walks as the program's sphere; elsewhere as the capsule.
    pub(crate) body_sphere: bool,
    /// Spellbook taps and holds are handled as the program's gestures.
    pub(crate) book_gestures: bool,
    /// An open spellbook keeps the seat on the program's cadence.
    pub(crate) book_seat_cadence: bool,
    /// A spellbook press takes any item on the cursor and refuses one that is not a usable
    /// scroll (R27 check 4).
    pub(crate) book_takes_any_cursor_item: bool,
    /// The breath departure option is offered.
    pub(crate) breath_departure: bool,
    /// The breath counter runs as the program's.
    pub(crate) breath_read: bool,
    /// Casting gauges count down from the program's remaining time.
    pub(crate) cast_gauge_counts_down: bool,
    /// A door click sends the clicked point; elsewhere the door opens by distance.
    pub(crate) clicks_door_point: bool,
    /// Combat sounds play by the program's rules.
    pub(crate) combat_sounds: bool,
    /// Auto-attack follows the program's ticks (checklist 6.625).
    pub(crate) combat_ticks_read: bool,
    /// A Consider press with no target says the program's own line.
    pub(crate) consider_whom_line: bool,
    /// Damage is said in the Titanium program's lines.
    pub(crate) damage_lines_read: bool,
    /// Door sounds play by the program's rules.
    pub(crate) door_sounds: bool,
    /// Sliding doors are drawn moving.
    pub(crate) draws_slides: bool,
    /// `/duel` takes the current target (read R49-6h, TAKP read 11g).
    pub(crate) duel_target_read: bool,
    /// `/duel` takes the target whatever words follow (0x472a67); the Mac era's words are
    /// unread.
    pub(crate) duel_words_read: bool,
    /// Which end a door stands at comes from the program's mover (read R49-28b); elsewhere
    /// from the server's state.
    pub(crate) endpoint_from_mover: bool,
    /// Local game-master fixture helpers run; they are Titanium `EQEmu`'s.
    pub(crate) gm_fixtures: bool,
    /// The ranked `/guildstatus` line names the guild as well.
    pub(crate) guild_status_names_guild: bool,
    /// `/help` answers as the program does.
    pub(crate) help_read: bool,
    /// The inspect note is read from and kept in the installed client's own settings.
    pub(crate) inspect_note_read: bool,
    /// A sit request sets the local sit and autorun latch (read R19).
    pub(crate) latches_seat: bool,
    /// A loot row can be linked in chat.
    pub(crate) loot_item_links: bool,
    /// Unknown languages are garbled with the Mac-era letters.
    pub(crate) mac_letters: bool,
    /// A scribe press keeps this client's earlier order of checks.
    pub(crate) mac_scribe_order: bool,
    /// The memorize gauge shows what remains, not what is done.
    pub(crate) memorize_gauge_counts_down: bool,
    /// `/corpse` on the player's own corpse is offered.
    pub(crate) own_corpse_pull: bool,
    /// An item in the inventory can be linked in chat.
    pub(crate) owned_item_links: bool,
    /// A sliding door's opening counts as a passage.
    pub(crate) passage_slides: bool,
    /// `/consider` with no words takes the current target or says the program's line
    /// (0x466a73).
    pub(crate) plain_consider: bool,
    /// The raid window's find-player request is offered.
    pub(crate) raid_find_player: bool,
    /// Other players' motion between reports follows the read rule.
    pub(crate) remote_motion_read: bool,
    /// A gem still refreshing repeats its wait line.
    pub(crate) repeats_gem_wait: bool,
    /// `/bug`, `/feedback` and the petition commands answer as read R49-23 found.
    pub(crate) report_commands_read: bool,
    /// Ordinary players and corpses are drawn at the program's rise.
    pub(crate) rise_read: bool,
    /// A route may open an ordinary sliding door.
    pub(crate) routes_through_slides: bool,
    /// An expired Sacrifice consent is said.
    pub(crate) says_sacrifice_expired: bool,
    /// This client's own unconfirmed song stop line is shown; the Titanium program says each
    /// stop itself (read R49-21).
    pub(crate) says_unconfirmed_song_stop: bool,
    /// A slash line that resolves to nothing gets the program's line 0x305c.
    pub(crate) says_unknown_command: bool,
    /// A scribe press tests in the program's own order (R27).
    pub(crate) scribe_press_read: bool,
    /// The selector's Guild and Combat Skills buttons are offered by expansion and class
    /// (0x552eb5, 0x552f0c); elsewhere always.
    pub(crate) selector_by_expansion: bool,
    /// `/shield` is the Titanium program's as read R49-22d found it.
    pub(crate) shield_read: bool,
    /// The carrying capacity is shown even when the projection is not exact.
    pub(crate) shows_inexact_capacity: bool,
    /// `/duel`, `/lfg`, `/motd` and `/charinfo` are the Titanium program's as read R49-6
    /// found them.
    pub(crate) social_commands_read: bool,
    /// The stamina label is the program's text; elsewhere the base attribute.
    pub(crate) stamina_text_read: bool,
    /// The targeted commands answer as read R49-18 found.
    pub(crate) targeted_commands_read: bool,
    /// The session is told each door model's radius.
    pub(crate) tells_door_radii: bool,
    /// Memorization is driven by updates and stays active while standing or casting another
    /// gem.
    pub(crate) update_driven_memorizing: bool,
    /// The Use key casts the centre ray, unless the player chose the nearest rule (U6).
    pub(crate) use_by_ray: bool,
}

/// Titanium's column.
const DIALECT_TITANIUM: Dialect = Dialect {
    aa_profile_window: true,
    aa_purchases: true,
    boat_sweep_depth_read: true,
    body_sphere: true,
    book_gestures: true,
    book_seat_cadence: true,
    book_takes_any_cursor_item: true,
    breath_departure: true,
    breath_read: true,
    cast_gauge_counts_down: true,
    clicks_door_point: true,
    combat_sounds: true,
    combat_ticks_read: true,
    consider_whom_line: true,
    damage_lines_read: true,
    door_sounds: true,
    draws_slides: true,
    duel_target_read: true,
    duel_words_read: true,
    endpoint_from_mover: true,
    gm_fixtures: true,
    guild_status_names_guild: false,
    help_read: true,
    inspect_note_read: true,
    latches_seat: true,
    loot_item_links: true,
    mac_letters: false,
    mac_scribe_order: false,
    memorize_gauge_counts_down: true,
    own_corpse_pull: true,
    owned_item_links: true,
    passage_slides: true,
    plain_consider: true,
    raid_find_player: true,
    remote_motion_read: true,
    repeats_gem_wait: true,
    report_commands_read: true,
    rise_read: true,
    routes_through_slides: true,
    says_sacrifice_expired: true,
    says_unconfirmed_song_stop: false,
    says_unknown_command: true,
    scribe_press_read: true,
    selector_by_expansion: true,
    shield_read: true,
    shows_inexact_capacity: true,
    social_commands_read: true,
    stamina_text_read: true,
    targeted_commands_read: true,
    tells_door_radii: true,
    update_driven_memorizing: true,
    use_by_ray: true,
};

/// The Mac-era client's column.
const DIALECT_EQMAC: Dialect = Dialect {
    aa_profile_window: false,
    aa_purchases: false,
    boat_sweep_depth_read: false,
    body_sphere: false,
    book_gestures: false,
    book_seat_cadence: false,
    book_takes_any_cursor_item: false,
    breath_departure: false,
    breath_read: false,
    cast_gauge_counts_down: false,
    clicks_door_point: false,
    combat_sounds: false,
    combat_ticks_read: false,
    consider_whom_line: false,
    damage_lines_read: false,
    door_sounds: false,
    draws_slides: false,
    duel_target_read: true,
    duel_words_read: false,
    endpoint_from_mover: false,
    gm_fixtures: false,
    guild_status_names_guild: true,
    help_read: false,
    inspect_note_read: false,
    latches_seat: false,
    loot_item_links: false,
    mac_letters: true,
    mac_scribe_order: true,
    memorize_gauge_counts_down: false,
    own_corpse_pull: false,
    owned_item_links: false,
    passage_slides: false,
    plain_consider: false,
    raid_find_player: false,
    remote_motion_read: false,
    repeats_gem_wait: false,
    report_commands_read: false,
    rise_read: false,
    routes_through_slides: false,
    says_sacrifice_expired: false,
    says_unconfirmed_song_stop: true,
    says_unknown_command: false,
    scribe_press_read: false,
    selector_by_expansion: false,
    shield_read: false,
    shows_inexact_capacity: false,
    social_commands_read: false,
    stamina_text_read: false,
    targeted_commands_read: false,
    tells_door_radii: false,
    update_driven_memorizing: false,
    use_by_ray: false,
};

/// `RoF2`'s column.
const DIALECT_ROF2: Dialect = Dialect {
    aa_profile_window: false,
    aa_purchases: false,
    boat_sweep_depth_read: false,
    body_sphere: false,
    book_gestures: false,
    book_seat_cadence: false,
    book_takes_any_cursor_item: true,
    breath_departure: false,
    breath_read: false,
    cast_gauge_counts_down: false,
    clicks_door_point: true,
    combat_sounds: false,
    combat_ticks_read: false,
    consider_whom_line: false,
    damage_lines_read: false,
    door_sounds: false,
    draws_slides: true,
    duel_target_read: false,
    duel_words_read: false,
    endpoint_from_mover: true,
    gm_fixtures: false,
    guild_status_names_guild: false,
    help_read: false,
    inspect_note_read: false,
    latches_seat: false,
    loot_item_links: false,
    mac_letters: false,
    mac_scribe_order: false,
    memorize_gauge_counts_down: false,
    own_corpse_pull: false,
    owned_item_links: false,
    passage_slides: false,
    plain_consider: false,
    raid_find_player: false,
    remote_motion_read: false,
    repeats_gem_wait: false,
    report_commands_read: false,
    rise_read: false,
    routes_through_slides: false,
    says_sacrifice_expired: false,
    says_unconfirmed_song_stop: true,
    says_unknown_command: false,
    scribe_press_read: true,
    selector_by_expansion: false,
    shield_read: false,
    shows_inexact_capacity: false,
    social_commands_read: false,
    stamina_text_read: false,
    targeted_commands_read: false,
    tells_door_radii: true,
    update_driven_memorizing: false,
    use_by_ray: true,
};

/// What this crate decides by the installed client, one yes or no for each rule.
#[expect(
    clippy::struct_excessive_bools,
    reason = "a table of yes-or-no rules, one column for each generation"
)]
pub(crate) struct Installed {
    /// Actor spell particles are drawn.
    pub(crate) actor_particles: bool,
    /// A zone's environment particle list is read and drawn.
    pub(crate) ambient_particles: bool,
    /// Body definitions are read from the installation's model data.
    pub(crate) body_definitions: bool,
    /// Spell icons are the book's; elsewhere the gem's.
    pub(crate) book_icons: bool,
    /// The casting window shows while the program's remaining time runs; elsewhere while a
    /// spell is being cast.
    pub(crate) cast_window_by_remaining: bool,
    /// An open trade closes when the partner is out of range.
    pub(crate) closes_distant_trade: bool,
    /// Combat music plays.
    pub(crate) combat_music: bool,
    /// A button's tooltip waits for the hover delay.
    pub(crate) delays_button_tips: bool,
    /// A duck request is tested only from standing.
    pub(crate) ducks_from_standing: bool,
    /// Find Path data is loaded from the installation.
    pub(crate) find_path: bool,
    /// Without a sky the view clears to the fog colour (EQGraphicsDX9.dll 0x1007f0d6).
    pub(crate) fog_clear_read: bool,
    /// `/guildstatus` answers as the installed program does (R49-6k; Mac read 6.575m,
    /// 0x4f4bb1).
    pub(crate) guild_status_read: bool,
    /// Language zero with no mapped name is withheld from the list.
    pub(crate) hides_unmapped_common: bool,
    /// Movement keys are imported from the installation's key files.
    pub(crate) imports_movement_keys: bool,
    /// Interior lighting applies in a zone with no sky.
    pub(crate) interior_light: bool,
    /// Language zero's name follows the server's selector.
    pub(crate) language_zero_selector: bool,
    /// Level-gain particles are loaded and drawn.
    pub(crate) level_particles: bool,
    /// The loading screen's alternative pictures are read from the installation.
    pub(crate) loading_alternatives: bool,
    /// Dropping to the ground is decided locally by the cursor gesture.
    pub(crate) local_ground_drop: bool,
    /// A loot window closes when the corpse is out of range.
    pub(crate) loot_range: bool,
    /// The map draws the Mac-era arrow.
    pub(crate) mac_map_arrow: bool,
    /// Buying and selling are checked against the merchant's reach.
    pub(crate) merchant_range_checked: bool,
    /// The scene is darkened by what the observer can see.
    pub(crate) observer_dark: bool,
    /// `/played` answers as the installed program does.
    pub(crate) played_read: bool,
    /// Race-specific sounds are read from the installation.
    pub(crate) race_sounds: bool,
    /// Clearing a target says the program's line (0x4619cd).
    pub(crate) says_target_cleared: bool,
    /// This client's own WASD movement keys are seeded, where the program is P99's.
    pub(crate) seeds_wasd: bool,
    /// Pressing Target Self while targeting oneself moves to one's pet.
    pub(crate) self_key_cycles_pet: bool,
    /// Sitting is tested as standing is; elsewhere only standing.
    pub(crate) tests_sitting: bool,
    /// Water, swimming and breath follow the program as read.
    pub(crate) water_read: bool,
}

/// Titanium's column.
const INSTALLED_TITANIUM: Installed = Installed {
    actor_particles: true,
    ambient_particles: true,
    body_definitions: true,
    book_icons: true,
    cast_window_by_remaining: true,
    closes_distant_trade: true,
    combat_music: true,
    delays_button_tips: true,
    ducks_from_standing: true,
    find_path: true,
    fog_clear_read: true,
    guild_status_read: true,
    hides_unmapped_common: false,
    imports_movement_keys: true,
    interior_light: true,
    language_zero_selector: true,
    level_particles: true,
    loading_alternatives: true,
    local_ground_drop: true,
    loot_range: true,
    mac_map_arrow: false,
    merchant_range_checked: true,
    observer_dark: true,
    played_read: true,
    race_sounds: true,
    says_target_cleared: true,
    seeds_wasd: true,
    self_key_cycles_pet: true,
    tests_sitting: true,
    water_read: true,
};

/// The Mac-era client's column.
const INSTALLED_EQMAC: Installed = Installed {
    actor_particles: false,
    ambient_particles: false,
    body_definitions: false,
    book_icons: false,
    cast_window_by_remaining: false,
    closes_distant_trade: false,
    combat_music: false,
    delays_button_tips: false,
    ducks_from_standing: false,
    find_path: false,
    fog_clear_read: false,
    guild_status_read: true,
    hides_unmapped_common: true,
    imports_movement_keys: false,
    interior_light: false,
    language_zero_selector: false,
    level_particles: false,
    loading_alternatives: false,
    local_ground_drop: false,
    loot_range: false,
    mac_map_arrow: true,
    merchant_range_checked: false,
    observer_dark: false,
    played_read: false,
    race_sounds: false,
    says_target_cleared: false,
    seeds_wasd: false,
    self_key_cycles_pet: false,
    tests_sitting: false,
    water_read: false,
};

/// `RoF2`'s column.
const INSTALLED_ROF2: Installed = Installed {
    actor_particles: false,
    ambient_particles: false,
    body_definitions: false,
    book_icons: true,
    cast_window_by_remaining: false,
    closes_distant_trade: false,
    combat_music: false,
    delays_button_tips: false,
    ducks_from_standing: true,
    find_path: false,
    fog_clear_read: false,
    guild_status_read: false,
    hides_unmapped_common: false,
    imports_movement_keys: false,
    interior_light: true,
    language_zero_selector: false,
    level_particles: false,
    loading_alternatives: false,
    local_ground_drop: false,
    loot_range: false,
    mac_map_arrow: false,
    merchant_range_checked: true,
    observer_dark: true,
    played_read: false,
    race_sounds: false,
    says_target_cleared: false,
    seeds_wasd: false,
    self_key_cycles_pet: false,
    tests_sitting: true,
    water_read: false,
};
