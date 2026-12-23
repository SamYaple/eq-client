//! The player's options: those of the official Options window this client
//! keeps itself, and its quality-of-life settings ([`crate::qol`]). A file
//! keeps them as one `name = value` line each, so a file from an older
//! client still reads.

use crate::{
    Capability,
    exchange::PlayerTrade,
    food::AutoEat,
    movement::RunSpeedMultiplier,
    names::ShowNames,
    no_drop::LootNoDrop,
    player_models::LuclinModels,
    qol::{self, Fix},
    track_options::{TrackFilter, TrackPlayers, TrackSort},
};

/// The first line of an options file.
pub const HEADER: &str = "# eq-client options v1";

/// The name a file keeps [`Options::show_names`] under.
const SHOW_NAMES: &str = "show_names";

/// The name a file keeps [`Options::loot_no_drop`] under.
const LOOT_NO_DROP: &str = "loot_no_drop";
const NO_SAFE_DROP: &str = "NoSafeDrop";

/// The original Titanium `[Options] NoSafeDrop` preference.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum NoSafeDrop {
    /// Ask before an ordinary cursor drop.
    #[default]
    Ask,
    /// Submit an ordinary cursor drop immediately.
    Fast,
    /// Refuse an ordinary cursor drop.
    Never,
}

impl NoSafeDrop {
    /// Reads the original numeric setting. Invalid values safely ask.
    #[must_use]
    pub const fn from_saved(value: i8) -> Self {
        match value {
            1 => Self::Fast,
            -1 => Self::Never,
            _ => Self::Ask,
        }
    }

    /// The original numeric representation.
    #[must_use]
    pub const fn saved(self) -> i8 {
        match self {
            Self::Ask => 0,
            Self::Fast => 1,
            Self::Never => -1,
        }
    }
}
/// The name a file keeps the Luclin model keys set on under.
const LUCLIN_MODELS: &str = "luclin_models";
/// The name a file keeps the Luclin model keys set off under.
const CLASSIC_MODELS: &str = "classic_models";
/// The name a file keeps [`LuclinModels::all_off`] under.
const ALL_LUCLIN_MODELS_OFF: &str = "all_luclin_models_off";

/// The name a file keeps [`Options::attack_on_assist`] under.
const ATTACK_ON_ASSIST: &str = "attack_on_assist";
/// The names a file keeps the track window's options under.
const TRACK_SORT: &str = "track_sort";
const TRACK_FILTER: &str = "track_filter";
const TRACK_PLAYERS: &str = "track_players";
/// The name a file keeps [`Options::channel_autojoin`] under.
const CHANNEL_AUTOJOIN: &str = "channel_autojoin";
const PLAYER_TRADE: &str = "player_trade";

fn migrate_legacy_qol(text: &str, settings: &mut qol::Settings) {
    // Migrate the former positive keys first; a valid current key wins
    // regardless of file order. Only current keys are written back.
    for line in text.lines() {
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let Some(fix) = legacy_qol(key.trim()) else {
            continue;
        };
        if let Ok(on) = value.trim().parse::<bool>() {
            settings.set(fix, !on);
        }
    }
}

/// The setting a former positive key was the opposite of.
fn legacy_qol(key: &str) -> Option<Fix> {
    match key {
        "stand_when_hit" => Some(Fix::StaySittingWhenHit),
        "take_environmental_damage" => Some(Fix::IgnoreEnvironmentalDamage),
        _ => None,
    }
}

/// An option the player turns on or off.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Toggle {
    /// Opens the pet's window when the player gets a pet (the General page's
    /// Pet Window Popup).
    PetWindowPopup,
    /// Stands a sitting player up when they move forward (the General page's
    /// Allow Auto-Stand, under Allow Auto-Duck). The official client keeps it
    /// as `AllowAutoStand` in `eqclient.ini`, on unless set off (Titanium
    /// 0x4af32c, 0x4ae721); this client per character. Off, a sitting player
    /// stays put until they stand.
    AutoStand,
    /// Automatically crouch when a standing step is blocked by a low ceiling.
    AutoDuck,
    /// Destroy an eligible held item immediately when Destroy is pressed.
    FastItemDestroy,
    /// Draws a ring at the target's feet (the Display page's Show 3D Target
    /// Ring).
    TargetRing,
    /// Shows the player's own helm (the Display page's Show My Helm). Where
    /// the session sends it on (`EQEmu` and P99, from the Titanium program)
    /// the server hears each change and keeps it, and an admission takes the
    /// server's choice; elsewhere it changes only how the player sees
    /// themselves.
    ShowHelm,
    /// Draws players' names over their heads (the Display page's Show PC
    /// Names).
    PcNames,
    /// Draws the names of creatures, merchants and every other non-player
    /// over their heads (the Display page's Show NPC Names).
    NpcNames,
    /// Turns the camera the other way when the mouse moves up or down (the
    /// Mouse page's Invert Y Axis).
    InvertY,
    /// Zooms the camera with the mouse wheel (the Mouse page's Mouse Wheel
    /// Zoom).
    WheelZoom,
    /// Brings the first-person view back level when no look key or mouse
    /// look holds it. The official client keeps it as `LookSpring` in
    /// `[Options]` of `eqclient.ini`, off unless set on (Titanium 0x4af32c,
    /// read R13); this client per character.
    LookSpring,
    /// Uses the primary button for ordinary clicks and the secondary button for look.
    RightHandedMouse,
    /// Logs the chat, as the official client's `/log` does; it keeps the
    /// choice in `eqclient.ini`, this client per character.
    Log,
    /// Plays sounds; the official client keeps the choice as `Sound` in
    /// `eqclient.ini`, this client per character.
    Sound,
    /// Plays the zone's music. The official client keeps its music volume
    /// as `Music` in `eqclient.ini` (read R49-7 c), a 0 there seeding this
    /// off [I: the scale is unread]; this client keeps it per character, on
    /// by default.
    Music,
    /// Plays the zone's ambient sounds, its emitters. The official client
    /// keeps `EnvSounds` in `eqclient.ini` (read R49-7 c), taken as a
    /// TRUE or FALSE [I: its reader is unread]; this client keeps it per
    /// character, on by default.
    EnvironmentSounds,
    /// Plays combat music, as the official client's `CombatMusic` in
    /// `eqclient.ini` (TRUE when missing) and its `/combatmusic` (read R49-7
    /// c; the command's forms R49-22c, 0x4689a2). This client keeps it per
    /// character; it plays no combat music yet (row 6.525a).
    CombatMusic,
    /// Plays the installation's spell-effect particles, as the official
    /// client's does; the official client keeps the choice as
    /// `ShowSpellEffects` in `eqclient.ini` (and as a zero
    /// `SpellParticleDensity`), this client per character. The Options
    /// window's Particles page is its official home.
    SpellEffects,
    /// Inspects another player (or the player themself) on a right-click,
    /// as the official client's `InspectOthers` in `[Defaults]` of
    /// `eqclient.ini` and its `/toggleinspect` (read R49-16; TRUE when
    /// missing). It gates only the player's own right-click inspects, not
    /// answering others'. This client keeps it per character.
    InspectOthers,
    /// Shows the Alarm window at the first world entry of each run of the
    /// program, as the official client's `ShowAlarmWindow` in `[Defaults]`
    /// of `eqclient.ini` (read eq-ka8; on when its first letter is t, T or
    /// 1, TRUE when missing). The window's own checkbox turns it off. This
    /// client keeps it per character and never writes the installation's
    /// file.
    ShowAlarmWindow,
    /// Shows the Tip of the Day window at the first zone entry after
    /// entering the world from the character list, as the official
    /// client's `ShowTOTD` in `[Tips]`. When the setting is missing, this
    /// client defaults to off. Titanium defaults to on.
    /// The window's "Don't show any tips" box and the Help
    /// window's Reset Tips set it. This client keeps it per character and
    /// never writes the installation's file.
    ShowTipOfTheDay,
    /// Swaps to a bandolier set as soon as its row is picked, as the
    /// Bandolier window's Auto Swap box does; the official client keeps it
    /// as `AutoSwap` in the character's UI file (0x4db4aa), this client per
    /// character. The window's own box sets it.
    BandolierAutoSwap,
    /// Open contextual action menus from a window.
    ContextMenus,
    /// Open private conversations in separate windows.
    TellWindows,
    /// Describe a target and its available interaction when clicked.
    TargetClickHelp,
    /// Keep window placements when a different skin loads.
    KeepSkinLayout,
    /// Receive offers to join another guild.
    ReceiveGuildInvites,
    /// Join channels from the installed Titanium `AutoChannels` rules.
    JoinGeneralChannels,
    /// Skip the confirmation in the interactive AA purchase window.
    FastAaPurchase,
    /// Skip the confirmation in the adventure point merchant window.
    FastAdventurePurchase,
    /// Skip the confirmation in the leadership purchase window.
    FastLeadershipPurchase,
    /// Use cheaper model animation at a distance.
    LevelOfDetail,
    /// Cast scene shadows from the sun.
    SceneShadows,
    /// Apply the scene's native dynamic vertex lighting.
    AdvancedLighting,
    /// Shows a member's pet's health under theirs in the group window, as
    /// that window's right-click menu sets it (Titanium 0x50c0da). The
    /// official client keeps it as `Petbars` in the window's section of the
    /// character's own ini (0x50bd96), on unless set off; this client in the
    /// character's options.
    GroupPetBars,
    /// Shows the player's pet's health in the player window, which has a
    /// menu, a choice and a `Petbars` of its own (Titanium 0x545192).
    PlayerPetBars,
    /// A quality-of-life setting, on the Options window's quality-of-life
    /// page, which only this client has.
    Qol(Fix),
}

impl Toggle {
    /// The official client's own toggles, in the order a file lists them; a
    /// file is read back by name, so the order is only how it is written.
    pub const OFFICIAL: [Self; 36] = [
        Self::PetWindowPopup,
        Self::AutoStand,
        Self::AutoDuck,
        Self::FastItemDestroy,
        Self::TargetRing,
        Self::ShowHelm,
        Self::PcNames,
        Self::NpcNames,
        Self::InvertY,
        Self::WheelZoom,
        Self::LookSpring,
        Self::RightHandedMouse,
        Self::Log,
        Self::Sound,
        // Music and Environment Sounds are listed as the official client's
        // own, but their official names, form and defaults are unread
        // [inferred, item 6.503, pending R49-7 c].
        Self::Music,
        Self::EnvironmentSounds,
        Self::CombatMusic,
        Self::SpellEffects,
        Self::InspectOthers,
        Self::ShowAlarmWindow,
        Self::ShowTipOfTheDay,
        Self::BandolierAutoSwap,
        Self::ContextMenus,
        Self::TellWindows,
        Self::TargetClickHelp,
        Self::KeepSkinLayout,
        Self::ReceiveGuildInvites,
        Self::JoinGeneralChannels,
        Self::FastAaPurchase,
        Self::FastAdventurePurchase,
        Self::FastLeadershipPurchase,
        Self::LevelOfDetail,
        Self::SceneShadows,
        Self::AdvancedLighting,
        Self::GroupPetBars,
        Self::PlayerPetBars,
    ];

    /// Every toggle, in the order a file lists them: the official client's,
    /// then each quality-of-life setting.
    pub fn all() -> impl Iterator<Item = Self> {
        Self::OFFICIAL
            .into_iter()
            .chain(Fix::settings().map(Self::Qol))
    }

    /// The name a file keeps it under.
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::PetWindowPopup => "pet_window_popup",
            Self::AutoStand => "allow_auto_stand",
            Self::AutoDuck => "allow_auto_duck",
            Self::FastItemDestroy => "fast_item_destroy",
            Self::TargetRing => "target_ring",
            Self::ShowHelm => "show_helm",
            Self::PcNames => "pc_names",
            Self::NpcNames => "npc_names",
            Self::InvertY => "invert_y",
            Self::WheelZoom => "wheel_zoom",
            Self::LookSpring => "look_spring",
            Self::RightHandedMouse => "right_handed_mouse",
            Self::Log => "log",
            Self::Sound => "sound",
            Self::Music => "music",
            Self::EnvironmentSounds => "environment_sounds",
            Self::CombatMusic => "combat_music",
            Self::SpellEffects => "spell_effects",
            Self::InspectOthers => "inspect_others",
            Self::ShowAlarmWindow => "show_alarm_window",
            Self::ShowTipOfTheDay => "show_tip_of_the_day",
            Self::BandolierAutoSwap => "bandolier_auto_swap",
            Self::ContextMenus => "context_menus",
            Self::TellWindows => "tell_windows",
            Self::TargetClickHelp => "target_click_help",
            Self::KeepSkinLayout => "keep_skin_layout",
            Self::ReceiveGuildInvites => "receive_guild_invites",
            Self::JoinGeneralChannels => "join_general_channels",
            Self::FastAaPurchase => "fast_aa_purchase",
            Self::FastAdventurePurchase => "fast_adventure_purchase",
            Self::FastLeadershipPurchase => "fast_leadership_purchase",
            Self::LevelOfDetail => "level_of_detail",
            Self::SceneShadows => "scene_shadows",
            Self::AdvancedLighting => "advanced_lighting",
            Self::GroupPetBars => "group_pet_bars",
            Self::PlayerPetBars => "player_pet_bars",
            Self::Qol(fix) => fix.key(),
        }
    }

    /// What the session must offer for the toggle to matter, if anything; a
    /// checkbox for one it does not offer is greyed out.
    #[must_use]
    pub const fn needs(self) -> Option<Capability> {
        match self {
            Self::PetWindowPopup
            | Self::AutoStand
            | Self::AutoDuck
            | Self::FastItemDestroy
            | Self::TargetRing
            | Self::ShowHelm
            | Self::PcNames
            | Self::NpcNames
            | Self::InvertY
            | Self::WheelZoom
            | Self::LookSpring
            | Self::RightHandedMouse
            | Self::Log
            | Self::Sound
            | Self::Music
            | Self::EnvironmentSounds
            | Self::CombatMusic
            | Self::SpellEffects
            | Self::InspectOthers
            | Self::ShowAlarmWindow
            | Self::ShowTipOfTheDay
            | Self::LevelOfDetail
            | Self::SceneShadows
            | Self::ContextMenus
            | Self::TellWindows
            | Self::TargetClickHelp
            | Self::KeepSkinLayout
            | Self::AdvancedLighting
            | Self::GroupPetBars
            | Self::PlayerPetBars => None,
            Self::BandolierAutoSwap => Some(Capability::BandolierSwap),
            Self::ReceiveGuildInvites => Some(Capability::GuildRoster),
            Self::JoinGeneralChannels => Some(Capability::ChatChannels),
            Self::FastAaPurchase => Some(Capability::AlternateAdvancement),
            Self::FastAdventurePurchase | Self::FastLeadershipPurchase => {
                Some(Capability::PointPurchases)
            }
            Self::Qol(fix) => fix.needs(),
        }
    }
}

/// An option the player sets along one of the Options window's sliders.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Level {
    /// Opacity of spell particles, in percent.
    SpellParticleOpacity,
    /// Environment particle opacity.
    EnvironmentParticleOpacity,
    /// Actor particle opacity.
    ActorParticleOpacity,
    /// Spell emission rate, from off to high.
    SpellParticleDensity,
    /// Environment particle density.
    EnvironmentParticleDensity,
    /// Actor particle density.
    ActorParticleDensity,
    /// Camera near clipping preset for spell particles.
    SpellParticleNearClip,
    /// Environment particle near clipping preset.
    EnvironmentParticleNearClip,
    /// Actor particle near clipping preset.
    ActorParticleNearClip,
    /// Index of the selected caster group on the Spell page.
    SpellParticleFilter,
    /// Actor particle filter.
    ActorParticleFilter,
    /// Global window background override for fade delay ms.
    FadeDelay,
    /// Global window background override for fade duration ms.
    FadeDuration,
    /// Global window background override for window alpha.
    WindowAlpha,
    /// Global window background override for fade to alpha.
    FadeToAlpha,

    /// How far away spawns are drawn, as a percentage of the farthest the
    /// zone and the client allow (the Display page's Far Clip Plane).
    ClipPlane,
    /// Display gamma in hundredths, with neutral at 100.
    Gamma,
    /// How far from the camera full-rate actor posing extends.
    LodBias,
    /// How much of the scene far distance remote actors can be drawn across.
    ActorClipPlane,
    /// How much of the shadow distance is rendered.
    ShadowClipPlane,
    /// The most frames drawn each second, or 0 to leave the rate to the
    /// display (the Display page's Max. Frames Per Second).
    MaxFps,
    /// How fast the camera turns as the mouse drags it, from 0 to 100
    /// across the program's sensitivity 1 to 8, its eight steps (the Mouse
    /// page's Mouselook Sensitivity; see [`mouse_step`] and
    /// [`Options::turn_per_pixel`]).
    MouseSensitivity,
    /// How large this client's windows are drawn, as a percentage of the
    /// desktop's scaling (the Interface scale on the quality-of-life page); the installation's
    /// own full-window screens keep the official client's size.
    UiScale,
    /// Forward running speed in hundredths of the calibrated speed.
    RunSpeed,
    /// How loud sounds play, as a percentage of their files' own loudness.
    /// The official client keeps a `SoundVolume` in `eqclient.ini` on a
    /// scale not yet known, so this client's own starts at 100 (inferred, item
    /// 6.259).
    SoundVolume,
    /// Spatial samples' reverberation send, from dry to full in 5% steps.
    SoundRealism,
    /// How loud the zone's music plays, as a percentage of the synthesizer's
    /// own loudness (the General page's music volume slider). The official
    /// client's key, scale and default are pending read R49-7 c (recording
    /// checklist 6.503); this client's own starts at 100.
    MusicVolume,
    /// Floating damage outgoing colour channel, in percent.
    CombatTextOutgoingRed,
    /// Floating damage outgoing colour channel, in percent.
    CombatTextOutgoingGreen,
    /// Floating damage outgoing colour channel, in percent.
    CombatTextOutgoingBlue,
    /// Floating damage incoming colour channel, in percent.
    CombatTextIncomingRed,
    /// Floating damage incoming colour channel, in percent.
    CombatTextIncomingGreen,
    /// Floating damage incoming colour channel, in percent.
    CombatTextIncomingBlue,
}

/// The fewest frames a second the Max FPS slider offers.
const MIN_FPS: u16 = 10;
/// The most frames a second the Max FPS slider offers below its far right,
/// which leaves the rate to the display.
const MAX_FPS: u16 = 200;
/// The steps between the Max FPS slider's rates.
const FPS_STEP: usize = 5;
/// The smallest and largest interface scales, in percent, and the steps
/// between them.
const MIN_UI_SCALE: u16 = 50;
const MAX_UI_SCALE: u16 = 200;
const UI_SCALE_STEP: usize = 5;
const MIN_RUN_SPEED: u16 = RunSpeedMultiplier::NORMAL.percent();
const MAX_RUN_SPEED: u16 = RunSpeedMultiplier::MAX.percent();

impl Level {
    /// Every level, in the order a file lists them.
    pub const ALL: [Self; 33] = [
        Self::SpellParticleOpacity,
        Self::EnvironmentParticleOpacity,
        Self::ActorParticleOpacity,
        Self::SpellParticleDensity,
        Self::EnvironmentParticleDensity,
        Self::ActorParticleDensity,
        Self::SpellParticleNearClip,
        Self::EnvironmentParticleNearClip,
        Self::ActorParticleNearClip,
        Self::SpellParticleFilter,
        Self::ActorParticleFilter,
        Self::FadeDelay,
        Self::FadeDuration,
        Self::WindowAlpha,
        Self::FadeToAlpha,
        Self::ClipPlane,
        Self::Gamma,
        Self::LodBias,
        Self::ActorClipPlane,
        Self::ShadowClipPlane,
        Self::MaxFps,
        Self::MouseSensitivity,
        Self::UiScale,
        Self::RunSpeed,
        Self::SoundVolume,
        Self::SoundRealism,
        Self::MusicVolume,
        Self::CombatTextOutgoingRed,
        Self::CombatTextOutgoingGreen,
        Self::CombatTextOutgoingBlue,
        Self::CombatTextIncomingRed,
        Self::CombatTextIncomingGreen,
        Self::CombatTextIncomingBlue,
    ];

    /// The name a file keeps it under.
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::FadeDelay => "fade_delay_ms",
            Self::FadeDuration => "fade_duration_ms",
            Self::WindowAlpha => "window_alpha",
            Self::FadeToAlpha => "fade_to_alpha",
            Self::ClipPlane => "clip_plane",
            Self::Gamma => "gamma",
            Self::LodBias => "lod_bias",
            Self::ActorClipPlane => "actor_clip_plane",
            Self::ShadowClipPlane => "shadow_clip_plane",
            Self::MaxFps => "max_fps",
            Self::MouseSensitivity => "mouse_sensitivity",
            Self::UiScale => "ui_scale",
            Self::RunSpeed => "run_boost",
            Self::SoundVolume => "sound_volume",
            Self::SpellParticleOpacity => "spell_particle_opacity",
            Self::EnvironmentParticleOpacity => "environment_particle_opacity",
            Self::ActorParticleOpacity => "actor_particle_opacity",
            Self::SpellParticleDensity => "spell_particle_density",
            Self::EnvironmentParticleDensity => "environment_particle_density",
            Self::ActorParticleDensity => "actor_particle_density",
            Self::SpellParticleNearClip => "spell_particle_near_clip",
            Self::EnvironmentParticleNearClip => "environment_particle_near_clip",
            Self::ActorParticleNearClip => "actor_particle_near_clip",
            Self::SpellParticleFilter => "spell_particle_filter",
            Self::ActorParticleFilter => "actor_particle_filter",
            Self::SoundRealism => "sound_realism",
            Self::MusicVolume => "music_volume",
            Self::CombatTextOutgoingRed => "combat_text_outgoing_red",
            Self::CombatTextOutgoingGreen => "combat_text_outgoing_green",
            Self::CombatTextOutgoingBlue => "combat_text_outgoing_blue",
            Self::CombatTextIncomingRed => "combat_text_incoming_red",
            Self::CombatTextIncomingGreen => "combat_text_incoming_green",
            Self::CombatTextIncomingBlue => "combat_text_incoming_blue",
        }
    }

    /// The session capability required to use the slider, if any.
    #[must_use]
    pub const fn needs(self) -> Option<Capability> {
        match self {
            Self::RunSpeed => Some(Capability::GameplayDepartures),
            _ => None,
        }
    }

    /// Whether setting it lays the interface out again at another size, so
    /// a window and its slider move under a pointer that holds still: its
    /// slider keeps what a drag chooses until the press ends rather than
    /// feeding each frame's choice back into the layout it reads.
    #[must_use]
    pub const fn rescales_layout(self) -> bool {
        matches!(self, Self::UiScale)
    }

    /// The values its slider stops at, from its left.
    fn stops(self) -> Vec<u16> {
        match self {
            Self::FadeDelay | Self::FadeDuration => (0..=10000).step_by(100).collect(),
            Self::WindowAlpha | Self::FadeToAlpha => (0..=255).rev().collect(),
            Self::SoundRealism => (0..=100).step_by(5).collect(),
            Self::Gamma => (50..=200).step_by(5).collect(),
            Self::ClipPlane
            | Self::LodBias
            | Self::ActorClipPlane
            | Self::ShadowClipPlane
            | Self::MouseSensitivity
            | Self::SoundVolume
            | Self::MusicVolume
            | Self::SpellParticleOpacity
            | Self::EnvironmentParticleOpacity
            | Self::ActorParticleOpacity
            | Self::CombatTextOutgoingRed
            | Self::CombatTextOutgoingGreen
            | Self::CombatTextOutgoingBlue
            | Self::CombatTextIncomingRed
            | Self::CombatTextIncomingGreen
            | Self::CombatTextIncomingBlue => (0..=100).collect(),
            Self::SpellParticleDensity
            | Self::SpellParticleNearClip
            | Self::EnvironmentParticleDensity
            | Self::EnvironmentParticleNearClip
            | Self::ActorParticleDensity
            | Self::ActorParticleNearClip => (0..=3).collect(),
            Self::SpellParticleFilter | Self::ActorParticleFilter => (0..=7).collect(),
            Self::MaxFps => (MIN_FPS..=MAX_FPS)
                .step_by(FPS_STEP)
                .chain(std::iter::once(0))
                .collect(),
            Self::UiScale => (MIN_UI_SCALE..=MAX_UI_SCALE)
                .step_by(UI_SCALE_STEP)
                .collect(),
            Self::RunSpeed => (MIN_RUN_SPEED..=MAX_RUN_SPEED).collect(),
        }
    }

    /// Where along its slider a value sits, from 0 at its left to 1 at its
    /// right.
    #[must_use]
    pub fn fraction(self, value: u16) -> f32 {
        match self {
            Self::FadeDelay | Self::FadeDuration => f32::from(value.min(10000)) / 10000.0,
            Self::WindowAlpha | Self::FadeToAlpha => {
                f32::from(255_u16.saturating_sub(value)) / 255.0
            }
            Self::ClipPlane
            | Self::LodBias
            | Self::ActorClipPlane
            | Self::ShadowClipPlane
            | Self::MouseSensitivity
            | Self::SoundVolume
            | Self::MusicVolume
            | Self::SpellParticleOpacity
            | Self::EnvironmentParticleOpacity
            | Self::ActorParticleOpacity
            | Self::CombatTextOutgoingRed
            | Self::CombatTextOutgoingGreen
            | Self::CombatTextOutgoingBlue
            | Self::CombatTextIncomingRed
            | Self::CombatTextIncomingGreen
            | Self::CombatTextIncomingBlue
            | Self::SoundRealism => f32::from(value.min(100)) / 100.0,
            Self::SpellParticleDensity
            | Self::SpellParticleNearClip
            | Self::EnvironmentParticleDensity
            | Self::EnvironmentParticleNearClip
            | Self::ActorParticleDensity
            | Self::ActorParticleNearClip => f32::from(value.min(3)) / 3.0,
            Self::SpellParticleFilter | Self::ActorParticleFilter => f32::from(value.min(7)) / 7.0,
            Self::Gamma => f32::from(value.clamp(50, 200) - 50) / 150.0,
            Self::MaxFps if value == 0 => 1.0,
            Self::MaxFps => {
                let span = f32::from(MAX_FPS - MIN_FPS);
                // The far right is the display's rate, so a rate the slider
                // does not offer stops just short of it.
                (f32::from(value.clamp(MIN_FPS, MAX_FPS) - MIN_FPS) / span) * 0.975
            }
            Self::UiScale => {
                let span = f32::from(MAX_UI_SCALE - MIN_UI_SCALE);
                f32::from(value.clamp(MIN_UI_SCALE, MAX_UI_SCALE) - MIN_UI_SCALE) / span
            }
            Self::RunSpeed => {
                let span = f32::from(MAX_RUN_SPEED - MIN_RUN_SPEED);
                f32::from(value.clamp(MIN_RUN_SPEED, MAX_RUN_SPEED) - MIN_RUN_SPEED) / span
            }
        }
    }

    /// The value at a point along its slider, from 0 at its left to 1 at
    /// its right: the stop nearest it.
    #[must_use]
    pub fn at(self, fraction: f32) -> u16 {
        let fraction = if fraction.is_finite() {
            fraction.clamp(0.0, 1.0)
        } else {
            0.0
        };
        self.stops()
            .into_iter()
            .min_by(|a, b| {
                (self.fraction(*a) - fraction)
                    .abs()
                    .total_cmp(&(self.fraction(*b) - fraction).abs())
            })
            .unwrap_or_default()
    }

    /// The value as the slider's label shows it.
    #[must_use]
    pub fn words(self, value: u16) -> String {
        match self {
            Self::FadeDelay | Self::FadeDuration => format!("{:.1}", f32::from(value) / 1000.0),
            Self::MouseSensitivity => mouse_step(value).to_string(),
            Self::Gamma => format!("{:.2}", f32::from(value) / 100.0),
            Self::ClipPlane
            | Self::LodBias
            | Self::ActorClipPlane
            | Self::ShadowClipPlane
            | Self::UiScale
            | Self::SoundRealism
            | Self::SoundVolume
            | Self::MusicVolume
            | Self::SpellParticleOpacity
            | Self::EnvironmentParticleOpacity
            | Self::ActorParticleOpacity
            | Self::CombatTextOutgoingRed
            | Self::CombatTextOutgoingGreen
            | Self::CombatTextOutgoingBlue
            | Self::CombatTextIncomingRed
            | Self::CombatTextIncomingGreen
            | Self::CombatTextIncomingBlue => {
                format!("{value} %")
            }
            Self::MaxFps if value == 0 => "Display".to_owned(),
            Self::WindowAlpha | Self::FadeToAlpha => format!(
                "{} %",
                (u32::from(255_u16.saturating_sub(value)) * 100 + 127) / 255
            ),
            Self::SpellParticleDensity
            | Self::EnvironmentParticleDensity
            | Self::ActorParticleDensity
            | Self::SpellParticleNearClip
            | Self::EnvironmentParticleNearClip
            | Self::ActorParticleNearClip
            | Self::SpellParticleFilter
            | Self::ActorParticleFilter
            | Self::MaxFps => value.to_string(),
            Self::RunSpeed => format!("{}.{:02}x", value / 100, value % 100),
        }
    }

    /// Whether this setting accepts the supplied value from a file or a control.
    #[must_use]
    pub fn accepts(self, value: u16) -> bool {
        match self {
            Self::FadeDelay | Self::FadeDuration => value <= 10000,
            Self::WindowAlpha | Self::FadeToAlpha => value <= 255,
            Self::SoundRealism => value <= 100 && value.is_multiple_of(5),
            Self::Gamma => (50..=200).contains(&value),
            Self::ClipPlane
            | Self::LodBias
            | Self::ActorClipPlane
            | Self::ShadowClipPlane
            | Self::MouseSensitivity
            | Self::SoundVolume
            | Self::MusicVolume
            | Self::SpellParticleOpacity
            | Self::EnvironmentParticleOpacity
            | Self::ActorParticleOpacity
            | Self::CombatTextOutgoingRed
            | Self::CombatTextOutgoingGreen
            | Self::CombatTextOutgoingBlue
            | Self::CombatTextIncomingRed
            | Self::CombatTextIncomingGreen
            | Self::CombatTextIncomingBlue => value <= 100,
            Self::SpellParticleDensity
            | Self::SpellParticleNearClip
            | Self::EnvironmentParticleDensity
            | Self::EnvironmentParticleNearClip
            | Self::ActorParticleDensity
            | Self::ActorParticleNearClip => value <= 3,
            Self::SpellParticleFilter | Self::ActorParticleFilter => value <= 7,
            Self::MaxFps => value == 0 || (1..=1000).contains(&value),
            Self::UiScale => (MIN_UI_SCALE..=MAX_UI_SCALE).contains(&value),
            Self::RunSpeed => RunSpeedMultiplier::from_percent(value).is_some(),
        }
    }

    /// Reads the saved value, including the original run speed checkbox.
    fn parse(self, value: &str) -> Option<u16> {
        match (self, value.trim()) {
            (Self::RunSpeed, "true") => Some(110),
            (Self::RunSpeed, "false") => Some(MIN_RUN_SPEED),
            (_, value) => value.parse().ok().filter(|n| self.accepts(*n)),
        }
    }
}

/// The chat server channels `/autojoin` keeps: the words after it, as
/// typed, such as `general, trade:secret`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AutoJoin {
    bytes: [u8; AutoJoin::MAX],
    len: u8,
}

impl AutoJoin {
    /// The longest list kept: this client's own bound, since the program's
    /// is unread (inferred).
    pub const MAX: usize = 255;

    /// The list, trimmed; None when it is empty, longer than [`Self::MAX`],
    /// or holds a line break, which an options file could not keep.
    #[must_use]
    pub fn new(list: &str) -> Option<Self> {
        let list = list.trim();
        if list.is_empty() || list.len() > Self::MAX || list.contains(['\n', '\r']) {
            return None;
        }
        let mut bytes = [0; Self::MAX];
        bytes[..list.len()].copy_from_slice(list.as_bytes());
        Some(Self {
            bytes,
            len: u8::try_from(list.len()).ok()?,
        })
    }

    /// The list as typed.
    #[must_use]
    pub fn as_str(&self) -> &str {
        // Built only from a whole `&str`, so always whole characters.
        std::str::from_utf8(&self.bytes[..usize::from(self.len)]).unwrap_or_default()
    }
}

mod presentation;
pub use presentation::{DisplayChoice, Presentation, UiFont};

/// Every option the client keeps.
#[derive(Clone, Copy, Debug, PartialEq)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "each is one of the Options window's checkboxes"
)]
pub struct Options {
    /// Display and interface presentation settings.
    pub presentation: Presentation,
    /// Override of imported fade delay ms where explicitly set.
    pub fade_delay_ms: Option<u16>,
    /// Override of imported fade duration ms where explicitly set.
    pub fade_duration_ms: Option<u16>,
    /// Override of imported window alpha where explicitly set.
    pub window_alpha: Option<u16>,
    /// Override of imported fade to alpha where explicitly set.
    pub fade_to_alpha: Option<u16>,

    /// See [`Toggle::PetWindowPopup`].
    pub pet_window_popup: bool,
    /// See [`Toggle::AutoStand`].
    pub allow_auto_stand: bool,
    /// See [`Toggle::AutoDuck`].
    pub allow_auto_duck: bool,
    /// See [`Toggle::FastItemDestroy`].
    pub fast_item_destroy: bool,
    /// See [`Toggle::TargetRing`].
    pub target_ring: bool,
    /// See [`Toggle::ShowHelm`].
    pub show_helm: bool,
    /// See [`Toggle::PcNames`].
    pub pc_names: bool,
    /// See [`Toggle::NpcNames`].
    pub npc_names: bool,
    /// See [`Toggle::InvertY`].
    pub invert_y: bool,
    /// See [`Toggle::WheelZoom`].
    pub wheel_zoom: bool,
    /// See [`Toggle::LookSpring`].
    pub look_spring: bool,
    /// See [`Toggle::RightHandedMouse`].
    pub right_handed_mouse: bool,
    /// See [`Toggle::Log`].
    pub log: bool,
    /// See [`Toggle::Sound`].
    pub sound: bool,
    /// See [`Toggle::Music`].
    pub music: bool,
    /// See [`Toggle::EnvironmentSounds`].
    pub environment_sounds: bool,
    /// See [`Toggle::CombatMusic`].
    pub combat_music: bool,
    /// See [`Toggle::SpellEffects`].
    pub spell_effects: bool,
    /// See [`Toggle::InspectOthers`].
    pub inspect_others: bool,
    /// See [`Toggle::ShowAlarmWindow`].
    pub show_alarm_window: bool,
    /// See [`Toggle::ShowTipOfTheDay`].
    pub show_tip_of_the_day: bool,
    /// See [`Toggle::BandolierAutoSwap`].
    pub bandolier_auto_swap: bool,
    /// See [`Toggle::GroupPetBars`].
    pub group_pet_bars: bool,
    /// See [`Toggle::PlayerPetBars`].
    pub player_pet_bars: bool,
    /// See [`Toggle::ContextMenus`].
    pub context_menus: bool,
    /// See [`Toggle::TellWindows`].
    pub tell_windows: bool,
    /// See [`Toggle::TargetClickHelp`].
    pub target_click_help: bool,
    /// See [`Toggle::KeepSkinLayout`].
    pub keep_skin_layout: bool,
    /// See [`Toggle::ReceiveGuildInvites`].
    pub receive_guild_invites: bool,
    /// Which incoming player trade requests to take.
    pub player_trade: PlayerTrade,
    /// See [`Toggle::JoinGeneralChannels`].
    pub join_general_channels: bool,
    /// Whether to skip the interactive AA purchase confirmation.
    pub fast_aa_purchase: bool,
    /// Whether to skip the adventure merchant confirmation.
    pub fast_adventure_purchase: bool,
    /// Whether to skip the leadership confirmation.
    pub fast_leadership_purchase: bool,
    /// Which quality-of-life fixes are on ([`Toggle::Qol`]).
    pub qol: qol::Settings,
    /// How much of a player's name shows over their head, as `/shownames`
    /// sets it; the official client keeps it in `eqclient.ini`, this client
    /// per character.
    pub show_names: ShowNames,
    /// When a loot click on a NO DROP item asks first, as `/lootnodrop`
    /// sets it; the official client keeps it in `eqclient.ini`, this client
    /// per character.
    pub loot_no_drop: LootNoDrop,
    /// Original ground-drop preference, persisted per character.
    pub no_safe_drop: NoSafeDrop,
    /// Whether the answer to an assist starts auto attack as it targets, as
    /// `/assist on` and `/assist off` set it (Titanium 0x45f40a, read
    /// R49-8 d). The official client keeps it in `eqclient.ini`
    /// (`[Defaults]` `AttackOnAssist`), this client per character. Its
    /// default there is unread, so it starts off (inferred, checklist
    /// 6.490).
    pub attack_on_assist: bool,
    /// How a Ranger's track list is ordered, as `/tracksort` sets it and
    /// saves at once ([`crate::track_options`]).
    pub track_sort: TrackSort,
    /// The colours a Ranger's track list hides when the character starts
    /// playing. `/trackfilter` changes the list for the session without
    /// saving, as the program's does; the file sets it.
    pub track_filter: TrackFilter,
    /// Which players a track list shows, as `/trackplayers` sets it and
    /// saves at once.
    pub track_players: TrackPlayers,
    /// The chat server channels joined at each login, as `/autojoin` sets
    /// them (read R49-12 c, checklist 6.616). The official client writes
    /// `[ChatManager]` `ChannelAutoJoin` to the character's own ini; this
    /// client keeps it here, per character, and never writes that file.
    /// None until the player sets it, when the installation's keys are the
    /// defaults.
    pub channel_autojoin: Option<AutoJoin>,
    /// See [`Level::ClipPlane`].
    pub clip_plane: u16,
    /// See [`Level::MaxFps`].
    pub max_fps: u16,
    /// See [`Level::MouseSensitivity`].
    pub mouse_sensitivity: u16,
    /// See [`Level::UiScale`].
    pub ui_scale: u16,
    /// See [`Level::SoundVolume`].
    pub sound_volume: u16,
    /// See [`Level::SoundRealism`].
    pub sound_realism: u16,
    /// The chat's font size, 0 to 6, as `/chatfontsize` sets it; none
    /// keeps the one the official UI file names. Labelled departure
    /// `one-chat-font-size`: the official client sets only the active chat window's size and keeps it
    /// with that window's layout (read R49-22c, 0x46b099); this client sets
    /// one size for the whole chat and keeps it per character.
    pub chat_font_size: Option<u8>,
    /// The pointer speed modifier `/mousespeed` sets, kept as typed; the
    /// official client keeps it as `MousePointerSpeedMod` in `eqclient.ini`
    /// (read R49-22c, 0x471974). This client uses the system's pointer, so
    /// it is kept and reported but moves nothing.
    pub mouse_pointer_speed: Option<f64>,
    /// Each colour kind's colour as `/usercolor` set it, by the kind's
    /// number; none keeps the installation's. The official client keeps
    /// them as `User_<kind>_Red`, `_Green` and `_Blue` in `[TextColors]` of
    /// `eqclient.ini` (read R49-22c, 0x46b1b2), this client per character.
    pub user_colors: [Option<[u8; 3]>; USER_COLOR_KINDS],
    /// Background tint for bag cells beyond the received capacity.
    pub bag_warning_color: [u8; 3],
    /// Raid Options class swatches, in the authored control order.
    /// Stored only in this client's character profile; unknown classes stay white.
    pub raid_class_colors: [[u8; 3]; 16],
    /// Opacity of spell particles, in percent.
    pub spell_particle_opacity: u16,
    /// Environment particle opacity.
    pub environment_particle_opacity: u16,
    /// Actor particle opacity.
    pub actor_particle_opacity: u16,
    /// Spell emission rate, from off to high.
    pub spell_particle_density: u16,
    /// Environment particle density.
    pub environment_particle_density: u16,
    /// Actor particle density.
    pub actor_particle_density: u16,
    /// Camera near clipping preset for spell particles.
    pub spell_particle_near_clip: u16,
    /// Environment particle near clipping preset.
    pub environment_particle_near_clip: u16,
    /// Actor particle near clipping preset.
    pub actor_particle_near_clip: u16,
    /// Index of the selected caster group on the Spell page.
    pub spell_particle_filter: u16,
    /// Actor particle filter.
    pub actor_particle_filter: u16,
    /// See [`Level::MusicVolume`].
    pub music_volume: u16,
    /// RGB percentages for damage to other known targets.
    pub combat_text_outgoing: [u16; 3],
    /// RGB percentages for damage to this player.
    pub combat_text_incoming: [u16; 3],
    /// The Luclin model keys per race and gender, and the all-off key, as
    /// the official client keeps them in `eqclient.ini` (read R49-44 a):
    /// every key unset by default, so the server's mask decides
    /// ([`crate::player_models::generation`]). A file's keys lie over the
    /// ini's seed key by key.
    pub luclin_models: LuclinModels,
    /// The server filters, per character ([`crate::chat_filters`]).
    pub chat_filters: crate::chat_filters::ChatFilters,
}

/// How many colour kinds `/usercolor` takes: 0 to 86, as the program's
/// range check reads (0x46b87b).
pub const USER_COLOR_KINDS: usize = 87;

/// The names a file keeps the chat font size and the pointer speed under.
const CHAT_FONT_SIZE: &str = "chat_font_size";
const MOUSE_POINTER_SPEED: &str = "mouse_pointer_speed";
/// The prefix a file keeps each colour kind's colour under.
const USER_COLOR: &str = "user_color_";

impl Default for Options {
    /// The client's defaults: the pet's window pops up, a sitting player
    /// stands to move, the target ring, the
    /// player's helm and everyone's names show, the mouse is not inverted and its wheel
    /// zooms, the view does not spring back level, the chat is logged, sound and music start at half volume, each
    /// quality-of-life fix starts as it is
    /// defined, players' names show in full, spawns draw as far as the zone
    /// allows, at most 60 frames a second ([`Fix::FrameCap`]), the camera
    /// turns at the client's own speed, and windows are drawn at the
    /// desktop's scaling.
    fn default() -> Self {
        let qol = qol::Settings::default();
        Self {
            pet_window_popup: true,
            allow_auto_stand: true,
            allow_auto_duck: true,
            fast_item_destroy: false,
            target_ring: true,
            show_helm: true,
            pc_names: true,
            npc_names: true,
            invert_y: false,
            wheel_zoom: true,
            look_spring: false,
            right_handed_mouse: true,
            log: true,
            sound: true,
            music: true,
            environment_sounds: true,
            combat_music: true,
            spell_effects: true,
            inspect_others: true,
            show_alarm_window: true,
            show_tip_of_the_day: false,
            bandolier_auto_swap: false,
            group_pet_bars: true,
            player_pet_bars: true,
            context_menus: true,
            tell_windows: true,
            target_click_help: true,
            keep_skin_layout: true,
            receive_guild_invites: true,
            player_trade: PlayerTrade::Everyone,
            join_general_channels: true,
            fast_aa_purchase: false,
            fast_adventure_purchase: false,
            fast_leadership_purchase: false,
            qol,
            show_names: ShowNames::Everything,
            loot_no_drop: LootNoDrop::Ask,
            no_safe_drop: NoSafeDrop::Ask,
            attack_on_assist: false,
            track_sort: TrackSort::Normal,
            track_filter: TrackFilter(0),
            track_players: TrackPlayers::On,
            channel_autojoin: None,
            clip_plane: 100,
            presentation: Presentation::default(),
            max_fps: if qol.on(Fix::FrameCap) { 60 } else { 0 },
            // The program's default sensitivity, 4 (R49-24 d).
            mouse_sensitivity: 43,
            ui_scale: 100,
            fade_delay_ms: None,
            fade_duration_ms: None,
            window_alpha: None,
            fade_to_alpha: None,
            sound_volume: 50,
            sound_realism: 5,
            chat_font_size: None,
            mouse_pointer_speed: None,
            user_colors: [None; USER_COLOR_KINDS],
            bag_warning_color: [255, 0, 0],
            raid_class_colors: [[255; 3]; 16],
            spell_particle_opacity: 100,
            environment_particle_opacity: 100,
            actor_particle_opacity: 100,
            spell_particle_density: 3,
            environment_particle_density: 3,
            actor_particle_density: 3,
            spell_particle_near_clip: 0,
            environment_particle_near_clip: 0,
            actor_particle_near_clip: 0,
            spell_particle_filter: 7,
            actor_particle_filter: 7,
            music_volume: 50,
            combat_text_outgoing: [100, 90, 30],
            combat_text_incoming: [100, 30, 25],
            luclin_models: LuclinModels::NONE,
            chat_filters: crate::chat_filters::ChatFilters::default(),
        }
    }
}

/// The program's mouse-look sensitivity, a whole step from 1 to 8, for the
/// setting's `share` from 0 to 100: the nearest step, with 50, this client's
/// default before the steps, kept at the program's default 4 (R49-24 d).
#[must_use]
pub const fn mouse_step(share: u16) -> u16 {
    if share == 50 {
        return 4;
    }
    let share = if share > 100 { 100 } else { share };
    (share * 7 + 50) / 100 + 1
}

impl Options {
    /// Whether the toggle is on.
    #[must_use]
    pub const fn get(&self, toggle: Toggle) -> bool {
        match toggle {
            Toggle::PetWindowPopup => self.pet_window_popup,
            Toggle::AutoStand => self.allow_auto_stand,
            Toggle::AutoDuck => self.allow_auto_duck,
            Toggle::FastItemDestroy => self.fast_item_destroy,
            Toggle::TargetRing => self.target_ring,
            Toggle::ShowHelm => self.show_helm,
            Toggle::PcNames => self.pc_names,
            Toggle::NpcNames => self.npc_names,
            Toggle::InvertY => self.invert_y,
            Toggle::WheelZoom => self.wheel_zoom,
            Toggle::LookSpring => self.look_spring,
            Toggle::RightHandedMouse => self.right_handed_mouse,
            Toggle::Log => self.log,
            Toggle::Sound => self.sound,
            Toggle::Music => self.music,
            Toggle::EnvironmentSounds => self.environment_sounds,
            Toggle::CombatMusic => self.combat_music,
            Toggle::SpellEffects => self.spell_effects,
            Toggle::InspectOthers => self.inspect_others,
            Toggle::ShowAlarmWindow => self.show_alarm_window,
            Toggle::ShowTipOfTheDay => self.show_tip_of_the_day,
            Toggle::BandolierAutoSwap => self.bandolier_auto_swap,
            Toggle::ContextMenus => self.context_menus,
            Toggle::TellWindows => self.tell_windows,
            Toggle::TargetClickHelp => self.target_click_help,
            Toggle::KeepSkinLayout => self.keep_skin_layout,
            Toggle::ReceiveGuildInvites => self.receive_guild_invites,
            Toggle::JoinGeneralChannels => self.join_general_channels,
            Toggle::FastAaPurchase => self.fast_aa_purchase,
            Toggle::FastAdventurePurchase => self.fast_adventure_purchase,
            Toggle::FastLeadershipPurchase => self.fast_leadership_purchase,
            Toggle::LevelOfDetail => self.presentation.lod,
            Toggle::SceneShadows => self.presentation.shadows,
            Toggle::AdvancedLighting => self.presentation.advanced_lighting,
            Toggle::GroupPetBars => self.group_pet_bars,
            Toggle::PlayerPetBars => self.player_pet_bars,
            Toggle::Qol(fix) => self.qol.on(fix),
        }
    }

    /// Turns the toggle on or off.
    pub const fn set(&mut self, toggle: Toggle, on: bool) {
        let option = match toggle {
            Toggle::PetWindowPopup => &mut self.pet_window_popup,
            Toggle::AutoStand => &mut self.allow_auto_stand,
            Toggle::AutoDuck => &mut self.allow_auto_duck,
            Toggle::FastItemDestroy => &mut self.fast_item_destroy,
            Toggle::TargetRing => &mut self.target_ring,
            Toggle::ShowHelm => &mut self.show_helm,
            Toggle::PcNames => &mut self.pc_names,
            Toggle::NpcNames => &mut self.npc_names,
            Toggle::InvertY => &mut self.invert_y,
            Toggle::WheelZoom => &mut self.wheel_zoom,
            Toggle::LookSpring => &mut self.look_spring,
            Toggle::RightHandedMouse => &mut self.right_handed_mouse,
            Toggle::Log => &mut self.log,
            Toggle::Sound => &mut self.sound,
            Toggle::Music => &mut self.music,
            Toggle::EnvironmentSounds => &mut self.environment_sounds,
            Toggle::CombatMusic => &mut self.combat_music,
            Toggle::SpellEffects => &mut self.spell_effects,
            Toggle::InspectOthers => &mut self.inspect_others,
            Toggle::ShowAlarmWindow => &mut self.show_alarm_window,
            Toggle::ShowTipOfTheDay => &mut self.show_tip_of_the_day,
            Toggle::BandolierAutoSwap => &mut self.bandolier_auto_swap,
            Toggle::ContextMenus => &mut self.context_menus,
            Toggle::TellWindows => &mut self.tell_windows,
            Toggle::TargetClickHelp => &mut self.target_click_help,
            Toggle::KeepSkinLayout => &mut self.keep_skin_layout,
            Toggle::ReceiveGuildInvites => &mut self.receive_guild_invites,
            Toggle::JoinGeneralChannels => &mut self.join_general_channels,
            Toggle::FastAaPurchase => &mut self.fast_aa_purchase,
            Toggle::FastAdventurePurchase => &mut self.fast_adventure_purchase,
            Toggle::FastLeadershipPurchase => &mut self.fast_leadership_purchase,
            Toggle::LevelOfDetail => &mut self.presentation.lod,
            Toggle::SceneShadows => &mut self.presentation.shadows,
            Toggle::AdvancedLighting => &mut self.presentation.advanced_lighting,
            Toggle::GroupPetBars => &mut self.group_pet_bars,
            Toggle::PlayerPetBars => &mut self.player_pet_bars,
            Toggle::Qol(fix) => {
                self.qol.set(fix, on);
                return;
            }
        };
        *option = on;
    }

    /// A slider's value.
    #[must_use]
    pub const fn level(&self, level: Level) -> u16 {
        match level {
            Level::ClipPlane => self.clip_plane,
            Level::Gamma => self.presentation.gamma,
            Level::LodBias => self.presentation.lod_bias,
            Level::ActorClipPlane => self.presentation.actor_clip,
            Level::ShadowClipPlane => self.presentation.shadow_clip,
            Level::MaxFps => self.max_fps,
            Level::MouseSensitivity => self.mouse_sensitivity,
            Level::UiScale => self.ui_scale,
            Level::RunSpeed => self.qol.run_speed_multiplier.percent(),
            Level::FadeDelay => match self.fade_delay_ms {
                Some(n) => n,
                None => 2000,
            },
            Level::FadeDuration => match self.fade_duration_ms {
                Some(n) => n,
                None => 500,
            },
            Level::WindowAlpha => match self.window_alpha {
                Some(n) => n,
                None => 255,
            },
            Level::FadeToAlpha => match self.fade_to_alpha {
                Some(n) => n,
                None => 255,
            },
            Level::SoundVolume => self.sound_volume,
            Level::SpellParticleOpacity => self.spell_particle_opacity,
            Level::EnvironmentParticleOpacity => self.environment_particle_opacity,
            Level::ActorParticleOpacity => self.actor_particle_opacity,
            Level::SpellParticleDensity => self.spell_particle_density,
            Level::EnvironmentParticleDensity => self.environment_particle_density,
            Level::ActorParticleDensity => self.actor_particle_density,
            Level::SpellParticleNearClip => self.spell_particle_near_clip,
            Level::EnvironmentParticleNearClip => self.environment_particle_near_clip,
            Level::ActorParticleNearClip => self.actor_particle_near_clip,
            Level::SpellParticleFilter => self.spell_particle_filter,
            Level::ActorParticleFilter => self.actor_particle_filter,
            Level::SoundRealism => self.sound_realism,
            Level::MusicVolume => self.music_volume,
            Level::CombatTextOutgoingRed => self.combat_text_outgoing[0],
            Level::CombatTextOutgoingGreen => self.combat_text_outgoing[1],
            Level::CombatTextOutgoingBlue => self.combat_text_outgoing[2],
            Level::CombatTextIncomingRed => self.combat_text_incoming[0],
            Level::CombatTextIncomingGreen => self.combat_text_incoming[1],
            Level::CombatTextIncomingBlue => self.combat_text_incoming[2],
        }
    }

    /// Sets a slider's value.
    pub const fn set_level(&mut self, level: Level, value: u16) {
        let option = match level {
            Level::ClipPlane => &mut self.clip_plane,
            Level::Gamma => &mut self.presentation.gamma,
            Level::LodBias => &mut self.presentation.lod_bias,
            Level::ActorClipPlane => &mut self.presentation.actor_clip,
            Level::ShadowClipPlane => &mut self.presentation.shadow_clip,
            Level::MaxFps => &mut self.max_fps,
            Level::MouseSensitivity => &mut self.mouse_sensitivity,
            Level::UiScale => &mut self.ui_scale,
            Level::RunSpeed => {
                if let Some(multiplier) = RunSpeedMultiplier::from_percent(value) {
                    self.qol.run_speed_multiplier = multiplier;
                }
                return;
            }
            Level::FadeDelay => {
                self.fade_delay_ms = Some(value);
                return;
            }
            Level::FadeDuration => {
                self.fade_duration_ms = Some(value);
                return;
            }
            Level::WindowAlpha => {
                self.window_alpha = Some(value);
                return;
            }
            Level::FadeToAlpha => {
                self.fade_to_alpha = Some(value);
                return;
            }
            Level::SoundVolume => &mut self.sound_volume,
            Level::SpellParticleOpacity => &mut self.spell_particle_opacity,
            Level::EnvironmentParticleOpacity => &mut self.environment_particle_opacity,
            Level::ActorParticleOpacity => &mut self.actor_particle_opacity,
            Level::SpellParticleDensity => &mut self.spell_particle_density,
            Level::EnvironmentParticleDensity => &mut self.environment_particle_density,
            Level::ActorParticleDensity => &mut self.actor_particle_density,
            Level::SpellParticleNearClip => &mut self.spell_particle_near_clip,
            Level::EnvironmentParticleNearClip => &mut self.environment_particle_near_clip,
            Level::ActorParticleNearClip => &mut self.actor_particle_near_clip,
            Level::SpellParticleFilter => &mut self.spell_particle_filter,
            Level::ActorParticleFilter => &mut self.actor_particle_filter,
            Level::SoundRealism => &mut self.sound_realism,
            Level::MusicVolume => &mut self.music_volume,
            Level::CombatTextOutgoingRed => &mut self.combat_text_outgoing[0],
            Level::CombatTextOutgoingGreen => &mut self.combat_text_outgoing[1],
            Level::CombatTextOutgoingBlue => &mut self.combat_text_outgoing[2],
            Level::CombatTextIncomingRed => &mut self.combat_text_incoming[0],
            Level::CombatTextIncomingGreen => &mut self.combat_text_incoming[1],
            Level::CombatTextIncomingBlue => &mut self.combat_text_incoming[2],
        };
        *option = value;
    }

    /// The share of the farthest drawing distance the scene is drawn within:
    /// the clip plane, never below a twentieth.
    #[must_use]
    pub fn clip_share(&self) -> f32 {
        (f32::from(self.clip_plane.min(100)) / 100.0).max(0.05)
    }

    /// How loud sounds play, from 0 for silent to 1 for their files' own
    /// loudness: nothing when sounds are off.
    #[must_use]
    pub fn sound_volume(&self) -> f32 {
        if self.sound {
            f32::from(self.sound_volume.min(100)) / 100.0
        } else {
            0.0
        }
    }

    /// How loud the zone's ambient sounds play: the sound volume, nothing
    /// when sounds or environment sounds are off.
    #[must_use]
    pub fn environment_volume(&self) -> f32 {
        if self.environment_sounds {
            self.sound_volume()
        } else {
            0.0
        }
    }

    /// How loud the zone's music plays, from 0 for silent to 1 for the
    /// synthesizer's own loudness: nothing when music is off.
    #[must_use]
    pub fn music_volume(&self) -> f32 {
        if self.music {
            f32::from(self.music_volume.min(100)) / 100.0
        } else {
            0.0
        }
    }

    /// The most frames a second, if the client holds the rate down at all.
    #[must_use]
    pub fn frame_cap(&self) -> Option<u32> {
        (self.max_fps > 0).then(|| u32::from(self.max_fps))
    }

    /// How far the camera turns, in radians, for each pixel the mouse drags
    /// it on a screen `width` pixels wide. The program turns
    /// (0.5 + 1.5 × (s − 1) / 7) × dx / width × 512 heading units, a whole
    /// turn being 512, for its sensitivity s, a whole step from 1 to 8
    /// (Titanium 0x4929dd, read R49-24 d). The setting's 0 to 100 spans
    /// those steps ([`mouse_step`]), so a drag across the whole screen turns
    /// from half a turn to two. A width that is no width turns nothing.
    #[must_use]
    pub fn turn_per_pixel(&self, width: f32) -> f32 {
        if !(width.is_finite() && width >= 1.0) {
            return 0.0;
        }
        let share = f32::from(mouse_step(self.mouse_sensitivity) - 1) / 7.0;
        (0.5 + 1.5 * share) * std::f32::consts::TAU / width
    }

    /// What the session may eat and drink on its own.
    #[must_use]
    pub const fn auto_eat(&self) -> AutoEat {
        if self.qol.on(Fix::SkipModifiedFood) {
            AutoEat::Plain
        } else {
            AutoEat::Anything
        }
    }

    /// The options a file's text holds, over these defaults: a line it cannot
    /// read, or an option it does not name, keeps the default.
    #[must_use]
    pub fn read(text: &str, defaults: Self) -> Self {
        Self::read_keeping(text, defaults).0
    }

    /// [`Self::read`], and the lines naming no option of this client, such
    /// as a newer one's, for the file to keep.
    #[must_use]
    pub fn read_keeping(text: &str, defaults: Self) -> (Self, Vec<String>) {
        let mut options = defaults;
        migrate_legacy_qol(text, &mut options.qol);
        // The file's Luclin model keys, laid over the seed once read.
        let mut file_models: Option<LuclinModels> = None;
        let mut unknown = Vec::new();
        for line in text.lines() {
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            let (key, value) = (key.trim(), value.trim());
            if key == LUCLIN_MODELS || key == CLASSIC_MODELS {
                let keys = file_models.get_or_insert(LuclinModels::NONE);
                keys.read(value, key == LUCLIN_MODELS);
            } else if !options.read_line(key, value) && legacy_qol(key).is_none() {
                unknown.push(line.to_owned());
            }
        }
        if let Some(keys) = file_models {
            options.luclin_models = keys.over(options.luclin_models);
        }
        (options, unknown)
    }

    /// Reads one option's line; whether the key was one.
    fn read_line(&mut self, key: &str, value: &str) -> bool {
        match key {
            ALL_LUCLIN_MODELS_OFF => {
                if let Ok(off) = value.parse() {
                    self.luclin_models.all_off = off;
                }
            }
            SHOW_NAMES => {
                if let Some(level) = ShowNames::parse(value) {
                    self.show_names = level;
                }
            }
            LOOT_NO_DROP => {
                if let Ok(level) = value.parse() {
                    self.loot_no_drop = LootNoDrop::from_level(level);
                }
            }
            NO_SAFE_DROP => {
                self.no_safe_drop = value
                    .parse::<i8>()
                    .map_or(NoSafeDrop::Ask, NoSafeDrop::from_saved);
            }
            PLAYER_TRADE => {
                self.player_trade = match value {
                    "everyone" => PlayerTrade::Everyone,
                    "party_only" => PlayerTrade::PartyOnly,
                    "no_one" => PlayerTrade::NoOne,
                    _ => self.player_trade,
                };
            }
            CHANNEL_AUTOJOIN => self.channel_autojoin = AutoJoin::new(value),
            ATTACK_ON_ASSIST => {
                if let Ok(on) = value.parse() {
                    self.attack_on_assist = on;
                }
            }
            _ => {
                return self.read_chat_setting(key, value)
                    || self.presentation.read(key, value)
                    || self.read_track_option(key, value)
                    || self.chat_filters.read(key, value)
                    || self.read_level(key, value)
                    || self.read_toggle(key, value);
            }
        }
        true
    }

    /// Reads a slider's line; whether the key was one.
    fn read_level(&mut self, key: &str, value: &str) -> bool {
        let level = Level::ALL.into_iter().find(|level| level.key() == key);
        if let Some(level) = level
            && let Some(number) = level.parse(value)
        {
            self.set_level(level, number);
        }
        level.is_some()
    }

    /// Reads a checkbox's line; whether the key was one.
    fn read_toggle(&mut self, key: &str, value: &str) -> bool {
        let toggle = Toggle::all().find(|toggle| toggle.key() == key);
        if let Some(toggle) = toggle
            && let Ok(on) = value.parse()
        {
            self.set(toggle, on);
        }
        toggle.is_some()
    }

    /// Reads a track window option's line; whether the key was one of those.
    fn read_track_option(&mut self, key: &str, value: &str) -> bool {
        match key {
            TRACK_SORT => {
                if let Some(sort) = TrackSort::saved(value) {
                    self.track_sort = sort;
                }
            }
            TRACK_FILTER => {
                if let Ok(mask) = value.parse() {
                    self.track_filter = TrackFilter(mask);
                }
            }
            TRACK_PLAYERS => self.track_players = TrackPlayers::saved(value),
            _ => return false,
        }
        true
    }

    /// Reads a chat font size, pointer speed or colour line; whether the key
    /// was one of those.
    fn read_chat_setting(&mut self, key: &str, value: &str) -> bool {
        if key == CHAT_FONT_SIZE {
            if let Some(size) = value.parse().ok().filter(|size| *size <= 6) {
                self.chat_font_size = Some(size);
            }
        } else if key == MOUSE_POINTER_SPEED {
            if let Some(speed) = value.parse::<f64>().ok().filter(|speed| speed.is_finite()) {
                self.mouse_pointer_speed = Some(speed);
            }
        } else if key == "bag_warning_color" {
            let mut parts = value.split_whitespace().map(str::parse::<u8>);
            if let (Some(Ok(r)), Some(Ok(g)), Some(Ok(b)), None) =
                (parts.next(), parts.next(), parts.next(), parts.next())
            {
                self.bag_warning_color = [r, g, b];
            }
        } else if let Some(index) = key.strip_prefix("raid_class_color_") {
            let mut parts = value.split_whitespace().map(str::parse::<u8>);
            if let (Some(slot), Some(Ok(r)), Some(Ok(g)), Some(Ok(b)), None) = (
                index
                    .parse::<usize>()
                    .ok()
                    .and_then(|index| self.raid_class_colors.get_mut(index)),
                parts.next(),
                parts.next(),
                parts.next(),
                parts.next(),
            ) {
                *slot = [r, g, b];
            }
        } else if let Some(kind) = key.strip_prefix(USER_COLOR) {
            let rgb: Vec<u8> = value
                .split_whitespace()
                .filter_map(|part| part.parse().ok())
                .collect();
            if let (Some(slot), &[red, green, blue]) = (
                kind.parse::<usize>()
                    .ok()
                    .and_then(|kind| self.user_colors.get_mut(kind)),
                rgb.as_slice(),
            ) {
                *slot = Some([red, green, blue]);
            }
        } else {
            return false;
        }
        true
    }

    /// The text a file keeps: the header, then every option.
    #[must_use]
    pub fn text(&self) -> String {
        use std::fmt::Write as _;
        let mut text = format!("{HEADER}\n");
        for toggle in Toggle::all() {
            text.push_str(toggle.key());
            text.push_str(if self.get(toggle) {
                " = true\n"
            } else {
                " = false\n"
            });
        }
        for part in [SHOW_NAMES, " = ", self.show_names.word(), "\n"] {
            text.push_str(part);
        }
        let loot_no_drop = self.loot_no_drop.level().to_string();
        let _ = writeln!(text, "{NO_SAFE_DROP} = {}", self.no_safe_drop.saved());
        for part in [LOOT_NO_DROP, " = ", &loot_no_drop, "\n"] {
            text.push_str(part);
        }
        let attack_on_assist = self.attack_on_assist.to_string();
        for part in [ATTACK_ON_ASSIST, " = ", &attack_on_assist, "\n"] {
            text.push_str(part);
        }
        let _ = writeln!(text, "{TRACK_SORT} = {}", self.track_sort.word());
        let _ = writeln!(text, "{TRACK_FILTER} = {}", self.track_filter.0);
        let _ = writeln!(text, "{TRACK_PLAYERS} = {}", self.track_players.word());
        let trade = match self.player_trade {
            PlayerTrade::Everyone => "everyone",
            PlayerTrade::PartyOnly => "party_only",
            PlayerTrade::NoOne => "no_one",
        };
        for part in [PLAYER_TRADE, " = ", trade, "\n"] {
            text.push_str(part);
        }
        if let Some(list) = &self.channel_autojoin {
            for part in [CHANNEL_AUTOJOIN, " = ", list.as_str(), "\n"] {
                text.push_str(part);
            }
        }
        self.presentation.write(&mut text);
        for level in Level::ALL {
            if matches!(level, Level::FadeDelay if self.fade_delay_ms.is_none())
                || matches!(level, Level::FadeDuration if self.fade_duration_ms.is_none())
                || matches!(level, Level::WindowAlpha if self.window_alpha.is_none())
                || matches!(level, Level::FadeToAlpha if self.fade_to_alpha.is_none())
            {
                continue;
            }
            for part in [level.key(), " = ", &self.level(level).to_string(), "\n"] {
                text.push_str(part);
            }
        }
        if let Some(size) = self.chat_font_size {
            let _ = writeln!(text, "{CHAT_FONT_SIZE} = {size}");
        }
        if let Some(speed) = self.mouse_pointer_speed {
            let _ = writeln!(text, "{MOUSE_POINTER_SPEED} = {speed}");
        }
        let [r, g, b] = self.bag_warning_color;
        let _ = writeln!(text, "bag_warning_color = {r} {g} {b}");
        for (index, [r, g, b]) in self.raid_class_colors.iter().enumerate() {
            let _ = writeln!(text, "raid_class_color_{index} = {r} {g} {b}");
        }
        for (kind, color) in self.user_colors.iter().enumerate() {
            if let Some([red, green, blue]) = color {
                let _ = writeln!(text, "{USER_COLOR}{kind} = {red} {green} {blue}");
            }
        }
        for part in [LUCLIN_MODELS, " = ", &self.luclin_models.words(true), "\n"] {
            text.push_str(part);
        }
        let classic = self.luclin_models.words(false);
        if !classic.is_empty() {
            let _ = writeln!(text, "{CLASSIC_MODELS} = {classic}");
        }
        // Written either way, so a file's false keeps over an ini seed's
        // true, as the per-key lines do.
        let _ = writeln!(
            text,
            "{ALL_LUCLIN_MODELS_OFF} = {}",
            self.luclin_models.all_off
        );
        text.push_str(&self.chat_filters.text());
        text
    }
}

#[cfg(test)]
mod tests;
