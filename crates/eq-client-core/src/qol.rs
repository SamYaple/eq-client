//! Quality-of-life fixes: where this client departs on purpose from the
//! official client, or from a server's defaults, to be friendlier to the
//! player. Everything else copies the official client, so each fix is a
//! labelled exception, defined once here: what it changes, where it may run,
//! and whether the player can turn it off.
//!
//! Code that carries a fix out asks [`Settings::on`] whether it is on, even
//! for a fix that is always on, so a fix moves between always on and a
//! setting by its definition alone.

use crate::{Capability, movement::RunSpeedMultiplier};

/// What a fix changes, which decides where it may run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Local presentation of installed assets and already received world
    /// state. It sends nothing different, so it runs on every server.
    Shows,
    /// Asks first, holds back or refuses before something the official
    /// client would do at once. It sends less or later, never more, so it
    /// runs on every server.
    Guards,
    /// Sends something on the player's behalf that the official client would
    /// not. Like every feature that sends, the session offers it only where
    /// the server type lists it ([`Fix::needs`]).
    Acts,
}

/// Whether the player can turn a fix off.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Availability {
    /// Always on: it only adds information or blocks a plain mistake, takes
    /// no extra step, and nobody would want it off.
    AlwaysOn,
    /// A setting on the Options window's quality-of-life page, kept per
    /// character.
    Setting {
        /// Whether it is on for a character who has not chosen.
        default: bool,
    },
}

/// A quality-of-life fix.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Fix {
    /// Leaves food and drink with modifiers for the player to eat or drink
    /// by hand when they turn hungry or thirsty; the official client eats
    /// and drinks whatever comes first.
    SkipModifiedFood,
    /// Draws a window the UI skin sizes to nothing, as the Velious skin does
    /// its windows from later expansions, as the default skin draws it.
    HiddenWindows,
    /// Asks Yes or No before a spell leaves the spell book for good; the
    /// official client's Delete key deletes the chosen spell at once.
    AskBeforeDeletingSpells,
    /// Starts each chat line with the time it arrived, by the computer's
    /// clock, as the chat log keeps it.
    ShowTimesInChat,
    /// Asks for the player's attention when a tell arrives while the client
    /// is not the focused window: on Windows its taskbar button flashes
    /// until the client is focused again.
    FlashOnTells,
    /// Lays a corpse's body along the floor under it, pitched and rolled to
    /// the slope, rather than level with its soles, where it sinks into a
    /// hillside ([`crate::corpse_tilt`]). Adam's choice (10-20); what the
    /// official client does is inferred, checklist item 6.282.
    CorpsesAlongGround,
    /// Lets the chase camera zoom out far past the 200 units behind the
    /// player the Titanium program allows (program read N2 of 11-01); turned
    /// off, the camera keeps to the program's limit. Its height above the
    /// player stays the program's either way. Adam's choice (11-01).
    LongChaseCamera,
    /// Offers the free camera: a user-assigned key detaches the camera from
    /// the character to fly it anywhere, through walls and terrain, until the
    /// key returns it; the character never moves and nothing is sent. The
    /// official client has no such camera. Adam's choice (11-01).
    FreeCamera,
    /// Lets the player see the scene clearly regardless of the outdoor
    /// hour: nights are lit as noon lights them, the zone's distance fog
    /// stays off the view, and any rain or snow stays out of sight.
    /// Nothing the world sees changes.
    ClearView,
    /// Lights every zone by this client's own look rather than the original
    /// engine's: lamps and carried lights shine per pixel with a soft
    /// falloff and a flame's flicker, the player's light casts shadows
    /// when [`Fix::TorchShadows`] asks for them, surfaces take a soft highlight and the camera a
    /// soft glow. Without a sky or a day, each room keeps its lamps' colours as a
    /// smooth wash, and where no day comes a tone curve takes the place of
    /// clipped colours; with both, the day is unchanged and the lamps and torches show by
    /// night. Experimental (Adam's request of 11-24); off, every zone draws
    /// as before.
    RichLighting,
    /// With Rich Lighting, the player's own carried light casts shadows all
    /// around it. Drawing them costs six shadow views a frame, the largest
    /// part of Rich Lighting's cost at night, so they are off unless asked
    /// for (Adam's frame-rate round, 11-25).
    TorchShadows,
    /// Draws water and lava surfaces with a richer look than the official
    /// client's flat flipbook: smooth flowing motion, see-through surfaces
    /// that reflect the sky at a glance and glint in the sun, depth tint,
    /// shoreline foam, and a haze when the camera is under the surface.
    /// Only the drawn scene changes. Adam's experiment (11-24).
    BetterWater,
    /// Shows the character last played running down a creature behind the
    /// login screens, rather than the installation's still picture (Adam,
    /// 12-22). The picture stays where the scene can't be shown or slows the
    /// computer. Nobody is logged in there, so the last played character's
    /// choice decides.
    LiveLoginScene,
    /// Loads the revamped version of a zone the installation carries both
    /// ways, such as Lavastorm, where the server's zone lines don't settle
    /// which one it runs (Adam's choice, 12-22). The original program always
    /// tries the revamped one first. It takes effect as the next zone loads.
    RevampedZones,
    /// Allows horizontal movement while stunned; other stun restrictions remain.
    WalkWhileWinded,
    /// The Feign Death press sends the feign request alone, without the
    /// lying posture both programs send first, so the player stays standing
    /// and moves while the server holds the feign; the next stand still goes
    /// out to end it. A feign by a spell, or a lying posture the server
    /// reports, is unchanged. Recording checklist 6.454.
    MoveWhileFeigned,
    /// Stay sitting or kneeling to loot when hit instead of standing.
    /// Off follows the original client; a lying player is never stood.
    StaySittingWhenHit,
    /// Stay seated through an ordinary hit during the current camp countdown.
    KeepCampingWhenHit,
    /// Opens newly slain nearby NPC corpses naming the player as killer and
    /// uses reply-driven Loot All. NO DROP items remain for manual looting.
    AutoLoot,
    /// While auto-attack is requested, faces the current valid target and
    /// approaches ordinary melee reach, yielding to the player's input.
    MeleePositioning,
    /// Walk through static object placements and ordinary door leaves.
    WalkThroughObjects,
    /// Lets the player pick a place on the map and have the character walk
    /// there by itself, over the route a script's walk takes. The player's own
    /// movement ends it. The original client has nothing like it (Adam's
    /// request of 12-22).
    WalkFromMap,
    /// Walks a route the shortest way the body allows, for a player who is
    /// chased: each new way is faced at once, and corners are run round
    /// without stopping to turn. Every walk that follows a route takes it,
    /// from the map or in a script. Adam's request (12-23).
    EfficientPathing,
    /// Draws received positive damage above known targets without changing chat.
    FloatingCombatText,
    /// Reads the spellbook without automatically sitting.
    ReadWhileStanding,
    /// Memorizes without automatic sitting or the client preparation pause.
    /// Existing source, admission and action validation still applies.
    MemorizeWhileStanding,
    /// Draws known invisible entities and marks names with parentheses.
    /// Reported visibility and interaction rules remain unchanged.
    ShowInvisible,
    /// Answers supported P99 presence polls after an application-selected delay.
    /// Joining a list and numeric challenges are separate actions.
    AnswerListPolls,
    /// Withholds supported client-computed hazard reports when enabled.
    /// Off reports normally; server-generated damage still applies.
    IgnoreEnvironmentalDamage,
    /// Disables local air depletion and the Air Remaining window.
    GillsForDays,
    /// Bounded flight using Jump to ascend and Duck to descend, retaining collision.
    Fly,
    /// Lets ordinary ground movement stand on mapped water and lava.
    JesusMode,
    /// Moves on while a root holds the player: the movement inputs leave
    /// the root out, so the player keeps the speed their other effects give,
    /// a snare included, and the Run a Little Faster cap still holds. The
    /// server still roots the player and may notice. Adam's choice (11-30).
    IgnoreRoots,
    /// Requests logout without sitting or camp preparation, then waits for its outcome.
    ExitAtOnce,
    /// Lets the player cross any zone line regardless of the level that
    /// zone asks for. That the official client reads a minimum level for
    /// each zone and turns players away below it is inferred, not read;
    /// this client gates no crossing and the world sets no level of its
    /// own, so the setting changes nothing until such a gate lands.
    ZoneAnywhere,
    /// Asks Yes or No in the confirmation window when another player
    /// challenges the player to a duel. Yes sends what `/duel` at the
    /// challenger sends; No closes the card and sends nothing. The
    /// Titanium program has no card: it says the challenge in the chat and
    /// takes only `/duel` (read R49-6a). Adam's choice (11-23), on by
    /// default; off, the client behaves as the program does.
    DuelAnswerCard,
    /// Lets the Use key use the nearest door, ground item or world container
    /// within reach, as this client did before, wherever the camera points.
    /// The Titanium program's key casts the ray through the centre of the 3D
    /// view and uses only what it hits: the first spawn, else a door (read
    /// R49-19). Off by default; the reach checks are the same either way.
    UsePicksNearest,
    /// Lets a Bard use an item's click effect while singing: the client stops
    /// the song, uses the item and presses the song's gem again, each as the
    /// player could by hand. The Titanium program refuses the item and asks
    /// for the song to be stopped first (0x51a306). Adam's choice (12-22).
    UseItemsWhileSinging,
    /// Shows the local frame-rate meter independently of diagnostic logging.
    ShowFps,
    /// Marks tracked entities on the compass, with turn hints beyond its visible strip.
    TrackedCompass,
    /// Opt in to the approved manual actions during an acknowledged cast.
    ActWhileCasting,
    /// Makes the local map and known entity positions available on every
    /// server, independently of the original client's map support.
    MapEverywhere,
    /// Starts the Options window's Max FPS at 60 frames a second rather than
    /// as fast as vsync allows; the slider and the installation's
    /// `eqclient.ini` still set another cap. What the official client does
    /// with no cap set is not checked.
    FrameCap,
    /// Greys out the controls for what the server type does not offer, and
    /// says on hover why a control is unavailable; the official client only
    /// ever knows its own server.
    GreyedControls,
    /// Counts down a camp's preparation on the action bar, besides what the
    /// chat says.
    CampCountdown,
    /// Says the same refusal at most once every 3 seconds, so one a held key
    /// repeats each frame does not fill the chat.
    QuietRepeats,
    /// Keeps a hotbar item button to the item it was made with, so another
    /// item later put in its place is not used by mistake (inferred: what
    /// the official client's button uses then is not checked).
    HotbarItemGuard,
    /// Counts down how long a buff has left in its tooltip, about, from what
    /// the server last said or from the spell's own duration.
    BuffTimeLeft,
    /// Shows a weapon's damage divided by its delay, the ratio players weigh
    /// weapons by, under those two in the item display.
    WeaponRatio,
    /// Opens the windows always on screen, until the player places them here
    /// or in the official client, where none covers another: each in a
    /// corner or along an edge of the screen. The official client opens each
    /// where the UI skin puts it.
    WindowsApart,
}

impl Fix {
    /// Every fix: the settings in the order the quality-of-life page lists
    /// them, then the fixes that are always on.
    pub const ALL: [Self; 50] = [
        Self::SkipModifiedFood,
        Self::HiddenWindows,
        Self::AskBeforeDeletingSpells,
        Self::ShowTimesInChat,
        Self::FlashOnTells,
        Self::CorpsesAlongGround,
        Self::LongChaseCamera,
        Self::FreeCamera,
        Self::ClearView,
        Self::RichLighting,
        Self::TorchShadows,
        Self::BetterWater,
        Self::LiveLoginScene,
        Self::RevampedZones,
        Self::WalkWhileWinded,
        Self::MoveWhileFeigned,
        Self::StaySittingWhenHit,
        Self::KeepCampingWhenHit,
        Self::AutoLoot,
        Self::MeleePositioning,
        Self::WalkThroughObjects,
        Self::WalkFromMap,
        Self::EfficientPathing,
        Self::FloatingCombatText,
        Self::ReadWhileStanding,
        Self::MemorizeWhileStanding,
        Self::ShowInvisible,
        Self::AnswerListPolls,
        Self::IgnoreEnvironmentalDamage,
        Self::GillsForDays,
        Self::Fly,
        Self::JesusMode,
        Self::IgnoreRoots,
        Self::ExitAtOnce,
        Self::ZoneAnywhere,
        Self::DuelAnswerCard,
        Self::UsePicksNearest,
        Self::UseItemsWhileSinging,
        Self::ShowFps,
        Self::TrackedCompass,
        Self::ActWhileCasting,
        Self::MapEverywhere,
        Self::FrameCap,
        Self::GreyedControls,
        Self::CampCountdown,
        Self::QuietRepeats,
        Self::HotbarItemGuard,
        Self::BuffTimeLeft,
        Self::WeaponRatio,
        Self::WindowsApart,
    ];

    /// The name an options file keeps it under.
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::SkipModifiedFood => "skip_modified_food",
            Self::HiddenWindows => "hidden_windows",
            // Retain the old settings key; an old false value is ignored
            // because this feature is now always on.
            Self::MapEverywhere => "map_where_off",
            Self::AskBeforeDeletingSpells => "ask_before_deleting_spells",
            Self::ShowTimesInChat => "chat_times",
            Self::FlashOnTells => "flash_on_tells",
            Self::IgnoreEnvironmentalDamage => "ignore_environmental_damage",
            Self::GillsForDays => "gills_for_days",
            Self::CorpsesAlongGround => "corpses_along_ground",
            Self::LongChaseCamera => "long_chase_camera",
            Self::FreeCamera => "free_camera",
            Self::ClearView => "clear_view",
            Self::RichLighting => "rich_lighting",
            Self::TorchShadows => "torch_shadows",
            Self::BetterWater => "better_water",
            Self::LiveLoginScene => "live_login_scene",
            Self::RevampedZones => "revamped_zones",
            Self::WalkWhileWinded => "walk_while_winded",
            Self::MoveWhileFeigned => "move_while_feigned",
            Self::ActWhileCasting => "act_while_casting",
            Self::StaySittingWhenHit => "stay_sitting_when_hit",
            Self::KeepCampingWhenHit => "keep_camping_when_hit",
            Self::AutoLoot => "auto_loot",
            Self::WalkThroughObjects => "walk_through_objects",
            Self::WalkFromMap => "walk_from_map",
            Self::EfficientPathing => "efficient_pathing",
            Self::MeleePositioning => "melee_positioning",
            Self::FloatingCombatText => "floating_combat_text",
            Self::ReadWhileStanding => "read_while_standing",
            Self::MemorizeWhileStanding => "memorize_while_standing",
            Self::ShowInvisible => "show_invisible",
            Self::AnswerListPolls => "answer_list_polls",
            Self::Fly => "fly",
            Self::JesusMode => "jesus_mode",
            Self::IgnoreRoots => "ignore_roots",
            Self::ExitAtOnce => "exit_at_once",
            Self::ZoneAnywhere => "zone_anywhere",
            Self::DuelAnswerCard => "duel_answer_card",
            Self::UsePicksNearest => "use_picks_nearest",
            Self::UseItemsWhileSinging => "use_items_while_singing",
            Self::FrameCap => "frame_cap",
            Self::ShowFps => "show_fps",
            Self::GreyedControls => "greyed_controls",
            Self::CampCountdown => "camp_countdown",
            Self::QuietRepeats => "quiet_repeats",
            Self::HotbarItemGuard => "hotbar_item_guard",
            Self::BuffTimeLeft => "buff_time_left",
            Self::WeaponRatio => "weapon_ratio",
            Self::WindowsApart => "windows_apart",
            Self::TrackedCompass => "tracked_compass",
        }
    }

    /// The fix whose file name this is.
    #[must_use]
    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|fix| fix.key() == key)
    }

    /// Its checkbox's words on the quality-of-life page and in the settings guide.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::SkipModifiedFood => "Skip Food With Modifiers",
            Self::HiddenWindows => "Draw Windows the Skin Hides",
            Self::MapEverywhere => "Maps on Every Server",
            Self::AskBeforeDeletingSpells => "Ask Before Deleting Spells",
            Self::ShowTimesInChat => "Show Times in Chat",
            Self::FlashOnTells => "Flash on Tells",
            Self::IgnoreEnvironmentalDamage => "Ignore Environmental Damage",
            Self::GillsForDays => "Gills for Days",
            Self::CorpsesAlongGround => "Corpses Lie Along the Ground",
            Self::LongChaseCamera => "Long Chase Camera",
            Self::FreeCamera => "Free Camera",
            Self::ClearView => "See the World Clearly",
            Self::RichLighting => "Rich Lighting",
            Self::TorchShadows => "Torch Shadows",
            Self::BetterWater => "Better Water",
            Self::LiveLoginScene => "Live Login Scene",
            Self::RevampedZones => "Revamped Zones",
            Self::WalkWhileWinded => "Walk While Winded",
            Self::MoveWhileFeigned => "Move While Feigned",
            Self::ActWhileCasting => "Act While Casting",
            Self::StaySittingWhenHit => "Stay Sitting When Hit",
            Self::KeepCampingWhenHit => "Keep Camping When Hit",
            Self::AutoLoot => "Loot Corpses Automatically",
            Self::WalkThroughObjects => "Walk Through Objects and Doors",
            Self::WalkFromMap => "Walk From the Map",
            Self::EfficientPathing => "Efficient Pathing",
            Self::MeleePositioning => "Stay in Melee Range",
            Self::FloatingCombatText => "Floating Combat Text",
            Self::ReadWhileStanding => "Read the Spellbook Standing",
            Self::MemorizeWhileStanding => "Memorize Without Sitting",
            Self::ShowInvisible => "Show Invisible Entities",
            Self::AnswerListPolls => "Answer List Presence Polls",
            Self::Fly => "Fly",
            Self::JesusMode => "Jesus Mode",
            Self::IgnoreRoots => "Ignore Roots",
            Self::ExitAtOnce => "Exit at Once",
            Self::ZoneAnywhere => "Zone Anywhere",
            Self::DuelAnswerCard => "Duel Answer Card",
            Self::UsePicksNearest => "Use Picks Nearest",
            Self::UseItemsWhileSinging => "Use Items While Singing",
            Self::FrameCap => "Cap Frames at 60",
            Self::ShowFps => "Show FPS",
            Self::GreyedControls => "Grey Out What Is Unavailable",
            Self::CampCountdown => "Count Down Camping",
            Self::QuietRepeats => "Say Each Refusal Once",
            Self::HotbarItemGuard => "Keep Hotbar Items to Their Item",
            Self::BuffTimeLeft => "Show Buff Time Left",
            Self::WeaponRatio => "Show Weapon Ratio",
            Self::WindowsApart => "Open Windows Apart",
            Self::TrackedCompass => "Tracked Compass Markers",
        }
    }

    /// What its checkbox says on hover.
    #[must_use]
    #[allow(
        clippy::too_many_lines,
        reason = "a table: one arm per fix, each its words"
    )]
    pub const fn tooltip(self) -> &'static str {
        match self {
            Self::SkipModifiedFood => {
                "Leave food and drink with modifiers for you to eat or drink by hand when you get hungry or thirsty."
            }
            Self::HiddenWindows => {
                "Draw the windows your UI skin hides, such as the Velious skin's Raid window, as the default skin draws them."
            }
            Self::MapEverywhere => {
                "Show the zone map and all known entity positions on every server."
            }
            Self::AskBeforeDeletingSpells => {
                "Ask Yes or No before a spell is deleted from your spell book for good."
            }
            Self::ShowTimesInChat => {
                "Start each chat line with the time it arrived, by your computer's clock."
            }
            Self::FlashOnTells => {
                "Flash the client's taskbar button when a tell arrives while another window is in front."
            }
            Self::IgnoreEnvironmentalDamage => {
                "Ignore supported falls, drowning and lava heat by withholding reports. Off reports normally. The air meter keeps running, and server-generated damage still applies."
            }
            Self::GillsForDays => {
                "Skip the local breath calculation and hide Air Remaining, so the client sends no drowning reports."
            }
            Self::CorpsesAlongGround => {
                "Lay each corpse along the slope of the ground under it, instead of level with its feet."
            }
            Self::LongChaseCamera => {
                "Let the mouse wheel zoom the chase camera out far past the 200 units the Titanium client allows. Turn it off to keep the Titanium client's limit."
            }
            Self::FreeCamera => {
                "Let the Toggle Free Camera key detach the camera from your character and fly it anywhere until the key returns it. Your character never moves. Turn it off to keep the camera on your character."
            }
            Self::ClearView => {
                "Light the night as if it were noon, brighten supported dark interiors, and hide distance fog, rain and snow in your view."
            }
            Self::RichLighting => {
                "Light every zone with soft, flickering lamp and torch light and a gentle glow; outdoors the lamps show at night. Torch Shadows adds shadows from your own light. Experimental: departs from the original client's look."
            }
            Self::TorchShadows => {
                "With Rich Lighting, let your own torch or light cast shadows all around you. Costs frame rate at night."
            }
            Self::BetterWater => {
                "Draw water and lava with flowing motion, sky reflections, sun glints, depth tint and shoreline foam, and haze the view under the surface. Turn it off to keep the original client's flat water."
            }
            Self::LiveLoginScene => {
                "Behind the login screen, show your last played character chasing down a creature. Turn it off for the original still picture. The picture also stays if this computer is too slow for the scene."
            }
            Self::RevampedZones => {
                "When your game folder has two versions of a zone, such as Lavastorm, you get the one that matches the server's own list of zone exits. Turn this on to get the newer version where that list doesn't settle it. Takes effect the next time you enter a zone."
            }
            Self::WalkWhileWinded => {
                "Allow horizontal movement while stunned. Attacks, spells, items and jumping still obey stun restrictions."
            }
            Self::MoveWhileFeigned => {
                "Feign Death without lying down: the press sends only the feign, and a Feign Death spell landing on you sends nothing, so you stay standing, others see you standing, and you move normally while the server keeps the feign. Your next stand ends it, as a duck or a sit does, and so does your first step if you pressed it sitting. A jump keeps it: it sends no duck or stand of its own. Departs from the original client, which lies you down."
            }
            Self::ActWhileCasting => {
                "Allow manual memorizing, scribing, bag opening, book reading, ground dropping, looting and Raid-row targeting during an acknowledged cast. Gem and item casts, strikes, ranged actions, unresolved requests and Bard song rules keep their normal holds. Hotbuttons themselves remain usable with either setting. The server still decides outcomes."
            }
            Self::StaySittingWhenHit => {
                "Stay sitting or kneeling to loot when hit. Off stands you up as the original client does; a lying player is never stood."
            }
            Self::KeepCampingWhenHit => {
                "Stay seated and continue the normal camp countdown when hit. Moving, standing, stun or death can still interrupt camp."
            }
            Self::AutoLoot => {
                "Open newly slain NPC corpses naming you as killer within 20 units and use Loot All. Leave NO DROP items for manual looting. Stop on refusal; supported item results are required."
            }
            Self::WalkThroughObjects => {
                "Pass through placed trees, rocks, structures and closed doors. Placed objects also stop supporting your feet. Zone terrain, lifts and ships stay solid."
            }
            Self::WalkFromMap => {
                "Right-click the map, or a character on it, to walk there by yourself: around walls, through doors, and by lifts and teleporter pads. Travel to... on the map walks to another zone. Your own movement keys or Stop Walking end it. Nothing fights, casts or avoids enemies for you."
            }
            Self::EfficientPathing => {
                "When your character walks by itself, turn to each new direction at once and run round corners without stopping, for when something is chasing you. Off turns at the pace of the turn keys and stops to do it. Doors, lifts and your own keys work the same. Other players see the sudden turns."
            }
            Self::MeleePositioning => {
                "While auto-attack is on, approach and face the current target on clear ground, then use strafe/turn keys to circle it. RMB turns only the camera while locked. Forward/back or autorun releases follow; attack on, a new target choice or toggling this setting rearms it. Jump suspends until landing. Typing, casting, questions and other steering keep priority. Stops at obstacles and zone/carrier boundaries; never selects a target or enables attack."
            }
            Self::FloatingCombatText => {
                "Draw positive damage reported by the server above known targets. Chat remains available and no combat outcome is predicted."
            }
            Self::ReadWhileStanding => {
                "Read the spellbook without automatically sitting, and keep it open while standing. Scribing and memorization use their separate rules."
            }
            Self::MemorizeWhileStanding => {
                "Memorize without automatic sitting or the client preparation pause. Scribing keeps its usual posture and delay. Server validation still applies."
            }
            Self::ShowInvisible => {
                "Draw known invisible entities with parentheses around their names. This changes presentation only and does not permit targeting through invisibility."
            }
            Self::Fly => {
                "Use Fly only while levitating. Otherwise, other players see you fall and snap back. Jump to rise and Duck to descend. Flight stays within bounds and stops at solid surfaces. Turn Fly off to restore gravity."
            }
            Self::JesusMode => {
                "Walk on mapped water and lava at your ordinary ground speed. Reach the surface from shore or above."
            }
            Self::IgnoreRoots => {
                "Keep moving while rooted, at the speed your other effects give you; a snare still slows you. The server still roots you and may notice."
            }
            Self::ExitAtOnce => {
                "Request logout without automatic sitting or the camp countdown. Wait for the server response before leaving the session."
            }
            Self::ZoneAnywhere => {
                "Cross any zone line whatever level the zone asks for. Nothing is blocked today, so this changes nothing yet."
            }
            Self::DuelAnswerCard => {
                "Ask Yes or No when another player challenges you to a duel: Yes accepts as /duel does, and No closes the card and sends nothing. The original client has no card and takes only /duel; turn this off to play it that way."
            }
            Self::UsePicksNearest => {
                "Let the Use key use the nearest door, item on the ground or world container within reach, wherever you face. The original client uses only what lies at the centre of your view; turn this off to play it that way."
            }
            Self::UseItemsWhileSinging => {
                "Let a Bard use an item's click effect while singing: one click stops the song, uses the item and starts the same song again. The song is silent meanwhile. The original client asks you to stop singing first."
            }
            Self::AnswerListPolls => {
                "Answer supported P99 list presence polls after a local delay. This does not join a list or answer numeric challenges."
            }
            Self::ShowFps => {
                "Show frame rate, mean and worst frame times, and hitch count in the corner of the screen."
            }
            Self::FrameCap => {
                "Start the Max FPS slider at 60 frames a second instead of drawing as fast as your monitor allows."
            }
            Self::GreyedControls => {
                "Grey out the buttons for what this server does not offer, and say why on hover."
            }
            Self::CampCountdown => "Count down the seconds until a camp ends on the action bar.",
            Self::QuietRepeats => {
                "Say the same refusal at most once every 3 seconds, so a held key does not fill the chat."
            }
            Self::HotbarItemGuard => {
                "Use a hotbar item button only for the item it was made with, never another item later put in its place."
            }
            Self::BuffTimeLeft => "Count down about how long each buff has left in its tooltip.",
            Self::WeaponRatio => {
                "Show a weapon's damage divided by its delay under them in the item display."
            }
            Self::WindowsApart => "Open the windows you have not moved where none covers another.",
            Self::TrackedCompass => {
                "Mark each tracked entity on the compass. Edge chevrons show which way to turn for bearings outside the strip; a downward chevron means directly behind. Uses only known positions and sends nothing."
            }
        }
    }

    /// What it changes.
    #[must_use]
    pub const fn kind(self) -> Kind {
        match self {
            Self::SkipModifiedFood
            | Self::AskBeforeDeletingSpells
            | Self::IgnoreEnvironmentalDamage
            | Self::HotbarItemGuard => Kind::Guards,
            // Departures the session takes only where the server type offers
            // them, plus looting, replies and a logout at a different time.
            Self::AnswerListPolls
            | Self::MemorizeWhileStanding
            | Self::WalkWhileWinded
            | Self::MoveWhileFeigned
            | Self::ActWhileCasting
            | Self::StaySittingWhenHit
            | Self::KeepCampingWhenHit
            | Self::AutoLoot
            | Self::WalkThroughObjects
            | Self::WalkFromMap
            | Self::EfficientPathing
            | Self::MeleePositioning
            | Self::Fly
            | Self::JesusMode
            | Self::IgnoreRoots
            | Self::GillsForDays
            | Self::ExitAtOnce
            | Self::UseItemsWhileSinging
            | Self::ZoneAnywhere => Kind::Acts,
            Self::HiddenWindows
            | Self::MapEverywhere
            | Self::ShowTimesInChat
            | Self::FlashOnTells
            | Self::CorpsesAlongGround
            | Self::LongChaseCamera
            | Self::FreeCamera
            | Self::ClearView
            | Self::RichLighting
            | Self::TorchShadows
            | Self::BetterWater
            | Self::LiveLoginScene
            | Self::RevampedZones
            | Self::ReadWhileStanding
            | Self::ShowInvisible
            | Self::FloatingCombatText
            | Self::TrackedCompass
            | Self::ShowFps
            | Self::FrameCap
            | Self::GreyedControls
            | Self::CampCountdown
            | Self::QuietRepeats
            | Self::BuffTimeLeft
            | Self::WeaponRatio
            | Self::WindowsApart
            // Yes sends what `/duel` at the challenger sends, at the
            // player's own press.
            | Self::DuelAnswerCard
            // The player's own press uses a door or object the key reaches
            // through the same reach checks, only not the one in view.
            | Self::UsePicksNearest => Kind::Shows,
        }
    }

    /// What the session must offer for the fix to matter, if anything:
    /// eating on its own needs meal support, only a session that
    /// deletes spells has one to ask about, tells come with talking, and
    /// only a session that takes the world's damage from the client has any
    /// to hold back.
    #[must_use]
    pub const fn needs(self) -> Option<Capability> {
        match self {
            Self::SkipModifiedFood => Some(Capability::Meals),
            Self::AskBeforeDeletingSpells => Some(Capability::DeletingSpells),
            Self::FlashOnTells => Some(Capability::Talking),
            Self::IgnoreEnvironmentalDamage => Some(Capability::EnvironmentalDamage),
            // All current server policies offer these opt-ins for testing.
            // The controls can still reflect a policy that withholds them.
            Self::WalkWhileWinded
            | Self::MoveWhileFeigned
            | Self::ActWhileCasting
            | Self::StaySittingWhenHit
            | Self::KeepCampingWhenHit
            | Self::Fly
            | Self::JesusMode
            | Self::IgnoreRoots
            | Self::GillsForDays
            | Self::MemorizeWhileStanding
            | Self::ZoneAnywhere
            | Self::WalkThroughObjects
            | Self::WalkFromMap
            | Self::EfficientPathing
            | Self::MeleePositioning => Some(Capability::GameplayDepartures),
            // A server with no looting has no corpse to open by itself.
            Self::AutoLoot => Some(Capability::Looting),
            Self::AnswerListPolls => Some(Capability::AnsweringListPolls),
            Self::ExitAtOnce => Some(Capability::Camping),
            Self::DuelAnswerCard => Some(Capability::Dueling),
            Self::ReadWhileStanding => Some(Capability::Spellbook),
            // The same presses as a melody's: a song stop, then a gem.
            Self::UseItemsWhileSinging => Some(Capability::Melody),
            Self::HiddenWindows
            | Self::MapEverywhere
            | Self::ShowTimesInChat
            | Self::CorpsesAlongGround
            | Self::LongChaseCamera
            | Self::FreeCamera
            | Self::ClearView
            | Self::RichLighting
            | Self::TorchShadows
            | Self::BetterWater
            | Self::LiveLoginScene
            | Self::RevampedZones
            | Self::ShowInvisible
            | Self::FloatingCombatText
            | Self::TrackedCompass
            | Self::ShowFps
            | Self::FrameCap
            | Self::GreyedControls
            | Self::CampCountdown
            | Self::QuietRepeats
            | Self::HotbarItemGuard
            | Self::BuffTimeLeft
            | Self::WeaponRatio
            | Self::UsePicksNearest
            | Self::WindowsApart => None,
        }
    }

    /// Whether it is always on or the player's choice: windows the skin
    /// hides stay hidden unless the player asks for them;
    /// chat lines read as the official client's do until the player asks
    /// for their times; the world's damage is taken until the player turns
    /// it off, as Adam chose; corpses lie along the ground until the player
    /// turns it off, as Adam chose; the chase camera zooms far until the player
    /// turns it off, as Adam asked; windows open apart, as Adam asked; and what
    /// only adds what the player could work out, or stops a plain mistake,
    /// is always on.
    #[must_use]
    pub const fn availability(self) -> Availability {
        match self {
            Self::SkipModifiedFood
            | Self::AskBeforeDeletingSpells
            | Self::FlashOnTells
            | Self::CorpsesAlongGround
            | Self::LongChaseCamera
            | Self::FreeCamera
            | Self::RichLighting
            | Self::BetterWater
            | Self::LiveLoginScene
            | Self::FloatingCombatText
            // Adam's choice (11-23): the card, on by default.
            | Self::DuelAnswerCard
            | Self::TrackedCompass => Availability::Setting { default: true },
            // A comfort the player has to ask for starts as the official
            // client behaves: off.
            Self::HiddenWindows
            | Self::StaySittingWhenHit
            | Self::IgnoreEnvironmentalDamage
            | Self::ShowTimesInChat
            | Self::ClearView
            | Self::TorchShadows
            | Self::RevampedZones
            | Self::WalkWhileWinded
            | Self::MoveWhileFeigned
            | Self::ActWhileCasting
            | Self::KeepCampingWhenHit
            | Self::AutoLoot
            | Self::WalkThroughObjects
            | Self::WalkFromMap
            | Self::EfficientPathing
            | Self::MeleePositioning
            | Self::ReadWhileStanding
            | Self::MemorizeWhileStanding
            | Self::ShowInvisible
            | Self::AnswerListPolls
            | Self::GillsForDays
            | Self::Fly
            | Self::JesusMode
            | Self::IgnoreRoots
            | Self::ExitAtOnce
            | Self::ZoneAnywhere
            // The program's centre ray unless the player asks (6.609).
            | Self::UsePicksNearest
            | Self::UseItemsWhileSinging
            | Self::ShowFps => Availability::Setting { default: false },
            Self::MapEverywhere
            | Self::FrameCap
            | Self::GreyedControls
            | Self::CampCountdown
            | Self::QuietRepeats
            | Self::HotbarItemGuard
            | Self::BuffTimeLeft
            | Self::WeaponRatio
            | Self::WindowsApart => Availability::AlwaysOn,
        }
    }

    /// Whether the player can turn it off on the quality-of-life page.
    #[must_use]
    pub const fn is_setting(self) -> bool {
        matches!(self.availability(), Availability::Setting { .. })
    }

    /// Whether this choice can raise an eyebrow, at the server or among the
    /// neighbours: what it withholds, reports, or does faster than the
    /// official client would. The page keeps these together under their own
    /// caption at its end, and the names stay clean.
    #[must_use]
    pub const fn is_unsafe(self) -> bool {
        matches!(
            self,
            Self::WalkWhileWinded
                | Self::WalkThroughObjects
                | Self::WalkFromMap
                | Self::EfficientPathing
                | Self::MeleePositioning
                | Self::MoveWhileFeigned
                | Self::ActWhileCasting
                | Self::StaySittingWhenHit
                | Self::KeepCampingWhenHit
                | Self::MemorizeWhileStanding
                | Self::IgnoreEnvironmentalDamage
                | Self::GillsForDays
                | Self::Fly
                | Self::JesusMode
                | Self::IgnoreRoots
                | Self::ExitAtOnce
                | Self::ZoneAnywhere
        )
    }

    /// The fixes the player can turn off, in the quality-of-life page's
    /// order.
    pub fn settings() -> impl Iterator<Item = Self> {
        Self::ALL.into_iter().filter(|fix| fix.is_setting())
    }
}

/// Quality-of-life choices, including the player's selected run speed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Settings {
    /// In-memory indices follow [`Fix::ALL`]; option files use [`Fix::key`].
    fixes: [bool; Fix::ALL.len()],
    /// The selected forward running multiplier.
    pub run_speed_multiplier: RunSpeedMultiplier,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            fixes: Fix::ALL.map(|fix| match fix.availability() {
                Availability::AlwaysOn => true,
                Availability::Setting { default } => default,
            }),
            run_speed_multiplier: RunSpeedMultiplier::NORMAL,
        }
    }
}

impl Settings {
    /// Whether the fix is on.
    #[must_use]
    pub const fn on(&self, fix: Fix) -> bool {
        match fix.availability() {
            Availability::AlwaysOn => true,
            Availability::Setting { .. } => self.fixes[fix as usize],
        }
    }

    /// Turns a setting on or off; one that is always on stays on.
    pub const fn set(&mut self, fix: Fix, on: bool) {
        if fix.is_setting() {
            self.fixes[fix as usize] = on;
        }
    }

    /// These choices without the Dangerous ones, the run speed included:
    /// what a new character takes over from the settings all characters
    /// start from. Each character chooses its own risks.
    #[must_use]
    pub fn without_dangerous(mut self) -> Self {
        for fix in Fix::settings().filter(|fix| fix.is_unsafe()) {
            self.set(fix, false);
        }
        self.run_speed_multiplier = RunSpeedMultiplier::NORMAL;
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_fix_is_defined_once_and_in_order() {
        for (index, fix) in Fix::ALL.into_iter().enumerate() {
            assert_eq!(fix as usize, index, "{fix:?} is out of order");
            assert_eq!(Fix::from_key(fix.key()), Some(fix));
            assert!(!fix.label().is_empty() && !fix.tooltip().is_empty());
            // A fix that sends on the player's behalf rides on a feature the
            // session offers only where its server type lists it.
            if fix.kind() == Kind::Acts {
                assert!(fix.needs().is_some(), "{fix:?} names no feature");
            }
        }
        // The settings come first, in the page's order.
        assert!(Fix::ALL.is_sorted_by_key(|fix| !fix.is_setting()));
        let mut keys: Vec<_> = Fix::ALL.iter().map(|fix| fix.key()).collect();
        keys.sort_unstable();
        keys.dedup();
        assert_eq!(keys.len(), Fix::ALL.len());
        assert_eq!(Fix::from_key("shiny"), None);
    }

    #[test]
    fn fly_warns_about_visible_drops_without_levitation() {
        let warning =
            "Use Fly only while levitating. Otherwise, other players see you fall and snap back.";
        assert!(Fix::Fly.tooltip().starts_with(warning));
        let guide = include_str!("../../../docs/settings.md");
        assert!(
            guide
                .lines()
                .any(|line| line.starts_with("| Fly |") && line.contains(warning))
        );
    }

    #[test]
    fn the_settings_guide_names_every_fix() {
        let guide = include_str!("../../../docs/settings.md");
        for fix in Fix::ALL {
            assert!(
                guide.contains(&format!("| {} |", fix.label())),
                "the settings guide's Quality of life section leaves out {fix:?}"
            );
        }
    }

    #[test]
    fn settings_start_as_defined_and_change_only_where_the_player_can() {
        let mut settings = Settings::default();
        assert!(settings.on(Fix::SkipModifiedFood));
        assert!(!settings.on(Fix::HiddenWindows));
        settings.set(Fix::HiddenWindows, true);
        settings.set(Fix::SkipModifiedFood, false);
        assert!(settings.on(Fix::HiddenWindows));
        assert!(!settings.on(Fix::SkipModifiedFood));
        assert_eq!(
            Fix::settings().collect::<Vec<_>>(),
            [
                Fix::SkipModifiedFood,
                Fix::HiddenWindows,
                Fix::AskBeforeDeletingSpells,
                Fix::ShowTimesInChat,
                Fix::FlashOnTells,
                Fix::CorpsesAlongGround,
                Fix::LongChaseCamera,
                Fix::FreeCamera,
                Fix::ClearView,
                Fix::RichLighting,
                Fix::TorchShadows,
                Fix::BetterWater,
                Fix::LiveLoginScene,
                Fix::RevampedZones,
                Fix::WalkWhileWinded,
                Fix::MoveWhileFeigned,
                Fix::StaySittingWhenHit,
                Fix::KeepCampingWhenHit,
                Fix::AutoLoot,
                Fix::MeleePositioning,
                Fix::WalkThroughObjects,
                Fix::WalkFromMap,
                Fix::EfficientPathing,
                Fix::FloatingCombatText,
                Fix::ReadWhileStanding,
                Fix::MemorizeWhileStanding,
                Fix::ShowInvisible,
                Fix::AnswerListPolls,
                Fix::IgnoreEnvironmentalDamage,
                Fix::GillsForDays,
                Fix::Fly,
                Fix::JesusMode,
                Fix::IgnoreRoots,
                Fix::ExitAtOnce,
                Fix::ZoneAnywhere,
                Fix::DuelAnswerCard,
                Fix::UsePicksNearest,
                Fix::UseItemsWhileSinging,
                Fix::ShowFps,
                Fix::TrackedCompass,
                Fix::ActWhileCasting,
            ]
        );
        // A fix that is always on stays on whatever is asked.
        for fix in Fix::ALL.into_iter().filter(|fix| !fix.is_setting()) {
            settings.set(fix, false);
            assert!(settings.on(fix), "{fix:?} turned off");
        }
    }

    #[test]
    fn gameplay_departures_and_local_comforts_require_opt_in() {
        let settings = Settings::default();
        for fix in [
            Fix::ClearView,
            Fix::TorchShadows,
            Fix::RevampedZones,
            Fix::WalkWhileWinded,
            Fix::MoveWhileFeigned,
            Fix::KeepCampingWhenHit,
            Fix::AutoLoot,
            Fix::MeleePositioning,
            Fix::WalkThroughObjects,
            Fix::WalkFromMap,
            Fix::EfficientPathing,
            Fix::ReadWhileStanding,
            Fix::MemorizeWhileStanding,
            Fix::ShowInvisible,
            Fix::AnswerListPolls,
            Fix::GillsForDays,
            Fix::Fly,
            Fix::JesusMode,
            Fix::IgnoreRoots,
            Fix::ExitAtOnce,
            Fix::ZoneAnywhere,
            Fix::UsePicksNearest,
            Fix::UseItemsWhileSinging,
            Fix::ShowFps,
        ] {
            assert!(!settings.on(fix), "{fix:?}");
        }
        assert_eq!(Fix::JesusMode.needs(), Some(Capability::GameplayDepartures));
        assert_eq!(
            Fix::IgnoreRoots.needs(),
            Some(Capability::GameplayDepartures)
        );
        // Skipping the air counter withholds drowning reports a session that
        // takes them expects, so it needs the capability like the others.
        assert_eq!(
            Fix::GillsForDays.needs(),
            Some(Capability::GameplayDepartures)
        );
        assert!(!settings.on(Fix::IgnoreEnvironmentalDamage));
        assert!(!settings.on(Fix::StaySittingWhenHit));
        // The duel card is Adam's choice, on until the player turns it off.
        assert!(settings.on(Fix::DuelAnswerCard));
        assert_eq!(Fix::DuelAnswerCard.needs(), Some(Capability::Dueling));
        assert!(!Fix::DuelAnswerCard.is_unsafe());
        // An ordinary convenience: it sends only what the player could.
        assert!(!Fix::UseItemsWhileSinging.is_unsafe());
    }

    #[test]
    fn the_worlds_damage_is_taken_unless_ignore_is_enabled() {
        let mut settings = Settings::default();
        assert!(!settings.on(Fix::IgnoreEnvironmentalDamage));
        // Greyed where the session takes none from the client.
        assert_eq!(
            Fix::IgnoreEnvironmentalDamage.needs(),
            Some(Capability::EnvironmentalDamage)
        );
        assert_eq!(Fix::IgnoreEnvironmentalDamage.kind(), Kind::Guards);
        // The choices that can raise an eyebrow sit together at the page's end
        // under their caption; the flag lives in the predicate, never in a name.
        assert_eq!(
            Fix::settings()
                .filter(|fix| fix.is_unsafe())
                .collect::<Vec<_>>(),
            [
                Fix::WalkWhileWinded,
                Fix::MoveWhileFeigned,
                Fix::StaySittingWhenHit,
                Fix::KeepCampingWhenHit,
                Fix::MeleePositioning,
                Fix::WalkThroughObjects,
                Fix::WalkFromMap,
                Fix::EfficientPathing,
                Fix::MemorizeWhileStanding,
                Fix::IgnoreEnvironmentalDamage,
                Fix::GillsForDays,
                Fix::Fly,
                Fix::JesusMode,
                Fix::IgnoreRoots,
                Fix::ExitAtOnce,
                Fix::ZoneAnywhere,
                Fix::ActWhileCasting
            ]
        );
        assert!(!Fix::ALL.iter().any(|fix| fix.label().contains("unsafe")));
        settings.set(Fix::IgnoreEnvironmentalDamage, true);
        assert!(settings.on(Fix::IgnoreEnvironmentalDamage));
    }

    #[test]
    fn every_dangerous_option_defaults_off() {
        let settings = Settings::default();
        for fix in Fix::settings().filter(|fix| fix.is_unsafe()) {
            assert_eq!(fix.availability(), Availability::Setting { default: false });
            assert!(!settings.on(fix), "{fix:?}");
        }
        let mut all = settings;
        for fix in Fix::settings() {
            all.set(fix, true);
        }
        all.run_speed_multiplier = RunSpeedMultiplier::MAX;
        let safe = all.without_dangerous();
        for fix in Fix::settings() {
            assert_eq!(safe.on(fix), !fix.is_unsafe(), "{fix:?}");
        }
        assert_eq!(safe.run_speed_multiplier, settings.run_speed_multiplier);
    }

    #[test]
    fn tracked_compass_is_harmless_default_on_and_preserves_both_saved_choices() {
        use crate::options::Options;
        assert_eq!(Fix::TrackedCompass.kind(), Kind::Shows);
        assert_eq!(Fix::TrackedCompass.needs(), None);
        assert!(!Fix::TrackedCompass.is_unsafe());
        assert_eq!(Fix::TrackedCompass.key(), "tracked_compass");
        let mut options = Options::default();
        assert!(options.qol.on(Fix::TrackedCompass));
        for on in [false, true] {
            options.qol.set(Fix::TrackedCompass, on);
            let loaded = Options::read(&options.text(), Options::default());
            assert_eq!(loaded.qol.on(Fix::TrackedCompass), on);
            assert_eq!(
                Options::read(&format!("tracked_compass = {on}"), Options::default())
                    .qol
                    .on(Fix::TrackedCompass),
                on
            );
        }
        assert!(
            Options::read("", Options::default())
                .qol
                .on(Fix::TrackedCompass)
        );
    }

    #[test]
    fn existing_qol_file_keys_keep_their_values_when_compass_ordinals_move() {
        use crate::options::Options;
        use std::fmt::Write as _;
        const LEGACY_KEYS: [&str; 43] = [
            "skip_modified_food",
            "hidden_windows",
            "map_where_off",
            "ask_before_deleting_spells",
            "chat_times",
            "flash_on_tells",
            "ignore_environmental_damage",
            "gills_for_days",
            "corpses_along_ground",
            "long_chase_camera",
            "free_camera",
            "clear_view",
            "rich_lighting",
            "torch_shadows",
            "better_water",
            "walk_while_winded",
            "move_while_feigned",
            "stay_sitting_when_hit",
            "keep_camping_when_hit",
            "auto_loot",
            "walk_through_objects",
            "melee_positioning",
            "floating_combat_text",
            "read_while_standing",
            "memorize_while_standing",
            "show_invisible",
            "answer_list_polls",
            "fly",
            "jesus_mode",
            "ignore_roots",
            "exit_at_once",
            "zone_anywhere",
            "duel_answer_card",
            "use_picks_nearest",
            "frame_cap",
            "show_fps",
            "greyed_controls",
            "camp_countdown",
            "quiet_repeats",
            "hotbar_item_guard",
            "buff_time_left",
            "weapon_ratio",
            "windows_apart",
        ];
        for invert in [false, true] {
            let mut text = String::new();
            for (index, key) in LEGACY_KEYS.iter().enumerate() {
                writeln!(text, "{key} = {}", index.is_multiple_of(2) != invert).unwrap();
            }
            let options = Options::read(&text, Options::default());
            assert_eq!(Fix::ALL.len(), LEGACY_KEYS.len() + 7);
            assert!(options.qol.on(Fix::TrackedCompass));
            assert!(options.qol.on(Fix::LiveLoginScene));
            assert!(!options.qol.on(Fix::ActWhileCasting));
            assert!(!options.qol.on(Fix::RevampedZones));
            assert!(!options.qol.on(Fix::UseItemsWhileSinging));
            assert!(!options.qol.on(Fix::WalkFromMap));
            assert!(!options.qol.on(Fix::EfficientPathing));
            for (index, key) in LEGACY_KEYS.iter().enumerate() {
                let fix = Fix::from_key(key).expect("existing named option");
                assert_eq!(fix.key(), *key);
                assert_eq!(
                    options.qol.on(fix),
                    !fix.is_setting() || index.is_multiple_of(2) != invert,
                    "{key}"
                );
            }
            let saved = Options::read(&options.text(), Options::default());
            for fix in Fix::ALL {
                assert_eq!(saved.qol.on(fix), options.qol.on(fix), "{fix:?}");
            }
        }
    }

    #[test]
    fn maps_are_local_and_always_on_even_with_an_old_disabled_setting() {
        let mut settings = Settings::default();
        settings.set(Fix::MapEverywhere, false);
        assert!(settings.on(Fix::MapEverywhere));
        assert_eq!(Fix::MapEverywhere.needs(), None);
    }
}
