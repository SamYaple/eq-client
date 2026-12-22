//! Every window the client draws, described in one place: its title, where it
//! opens, which layer it draws in, how the player opens it, whether Escape
//! closes it and whether its placement is kept. A new window is a new
//! [`WindowId`], and each rule below must say what it does for it.
use std::borrow::Cow;

use bevy::prelude::*;

/// A window the client draws. The id keys its saved placement, its place in
/// the stack of floating windows, its toggle and its Escape rule.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum WindowId {
    /// The zone, the status line and the interaction prompt.
    Status,
    /// The target's name and health.
    Target,
    /// The player's name and bars.
    Player,
    /// The memorized spell gems.
    Spells,
    /// The bound action slots.
    Actions,
    /// The installed casting window, open while the player casts.
    CastBar,
    Breath,
    /// The player's lasting effects.
    Effects,
    /// The skin's short effects window: songs and other short effects, open
    /// while the player has one.
    ShortEffects,
    /// Chat.
    Chat,
    /// A detached chat group, keyed by its layout slot.
    ChatGroup(u8),
    /// The inventory and, drawn by the client's own chrome, the bank.
    Inventory,
    /// The bank, drawn from the skin, while a banker is near.
    Bank,
    /// A bag's contents, drawn from the skin: the bag in this inventory
    /// slot (Titanium's numbering).
    Bag(i32),
    /// The spellbook.
    Spellbook,
    /// An inspected item.
    Item,
    /// A corpse being looted.
    Loot,
    /// A merchant's wares.
    Merchant,
    /// The give window: what the player hands an NPC, drawn from the skin.
    Give,
    /// The trade window between two players, drawn from the skin.
    Trade,
    /// The skin's quantity window: how many of a stack, or of a kind of
    /// coins, to pick up, open while the player chooses.
    Quantity,
    /// The skin's Actions window: its Main page's sit, stand and camp, and
    /// the abilities on its Combat and Abilities pages.
    ActionsWindow,
    /// The skin's Pet Info window: the pet's health, its commands and its
    /// buffs, open while the player has a pet.
    PetInfo,
    /// The skin's Group window: the other members' names and health, and
    /// buttons to invite, follow, decline and disband, open while the player
    /// is in a group or invited to one.
    Group,
    /// The skin's Raid window: the raid's members, by raid group, and
    /// buttons to invite, leave, accept and decline.
    Raid,
    /// The installed raid loot-rule and early-looter window.
    RaidOptions,
    /// The received guild roster, with no membership or rank controls.
    Guild,
    /// Read-only Bazaar search and its received results.
    BazaarSearch,
    /// The local Friends and Ignore lists.
    Friends,
    /// The skin's Options window: the options the player sets, on its pages,
    /// and a page of the options only this client has.
    Options,
    /// The stock Advanced Display Options dialog.
    AdvancedDisplay,
    /// The installed skin selection dialog opened from Options.
    LoadSkin,
    /// The skin's Training window: the skills a guildmaster teaches, open
    /// while the player trains.
    Training,
    /// The skin's track window: the spawns Tracking finds, open from the
    /// press until Track follows one or the player closes it.
    Tracking,
    /// The skin's skills picker: the abilities an Actions window button can
    /// hold, open from the button until the player chooses one (read R17).
    SkillSelect,
    /// The skin's Skills window: the player's skills and their values,
    /// opened from the inventory's Skills button.
    Skills,
    /// The disciplines the player knows, each used by a click, as the
    /// official client's Combat Abilities window uses them (read R48 c).
    /// Drawn by this client: the skin's own is not read yet.
    CombatAbilities,
    /// Alternate Advancement ranks offered for training in this admission.
    AlternateAdvancement,
    /// The adventure merchant offers received for this visit.
    AdventureMerchant,
    /// The player's group and raid leadership ranks.
    Leadership,
    /// The skin's confirmation dialog: a question to answer Yes or No, such
    /// as a resurrection's.
    Confirmation,
    /// A quest or other dialog received from the server.
    ServerDialog,
    /// The equipment report received for a player.
    PlayerInspection,
    /// The skin's task select window: the tasks an NPC offers, open until
    /// the player answers.
    TaskOffer,
    /// The skin's Quest Journal: the tasks held and the quests finished.
    TaskJournal,
    /// The skin's note window: a note or scroll being read.
    Note,
    /// The skin's bug report window, which `/bugreport` opens (read R49-23).
    BugReport,
    /// The skin's feedback window, which `/feedback` opens (read R49-23).
    Feedback,
    /// Edits the social selected from the Actions window.
    SocialEdit,
    /// The skin's book window: a book being read, two pages at a time.
    Book,
    /// The skin's container window for the world container open for the
    /// player, such as a forge.
    WorldContainer,
    /// The local map and known entities, available on every server.
    Map,
    /// The skin's map toolbar: the map's line and label tools, opened from
    /// the map's Toolbar button.
    MapToolbar,
    /// The skin's label dialog: a map label's words, size and colour.
    EditLabel,
    /// The skin's colour picker, opened from the label dialog.
    ColorPicker,
    /// The skin's Alarm window, offered at the run's first world entry.
    Alarm,
    /// The skin's Story window: the installation's storyline articles.
    Story,
    /// The skin's Help/Customer Service window, whose first tab is the
    /// installation's help pages.
    Help,
    /// The skin's Tip of the Day window, offered at the first zone entry
    /// after the character list.
    Tips,
    /// The skin's Notes window, which `/note` opens.
    PlayerNotes,
    /// The skin's Music Player window, which `/mp3` and Alt+K open.
    MusicPlayer,
    /// The skin's file window, which the Music Player's Add and Save open.
    FileSelection,
    /// The compass showing the player’s current heading.
    Compass,
    /// The corner EQ menu that opens the other windows.
    Selector,
    /// The character list.
    CharacterSelect,
    /// The scenario editor and execution monitor, also available before login.
    Scripts,
    /// A test harness's current checklist and reported results.
    Runbook,
    /// Shared cast, spellbook and camping progress drawn by this client.
    ActionProgress,
}

/// Where a window opens before the player moves it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Placement {
    /// Laid out in its row of the bottom HUD.
    Docked,
    /// This far from the left and top edges, in logical pixels.
    TopLeft(f32, f32),
    /// This far from the right and top edges.
    TopRight(f32, f32),
    /// This far from the left and bottom edges.
    BottomLeft(f32, f32),
    /// This far from the right and bottom edges.
    BottomRight(f32, f32),
    /// Centred across the screen, this far from the top; the window's width
    /// centres it.
    TopCentre { top: f32, width: f32 },
    /// Centred across the screen, this far from the bottom.
    BottomCentre { bottom: f32, width: f32 },
    /// Over the whole screen.
    Fill,
}

impl Placement {
    /// Writes the placement's edges into a node.
    pub(crate) fn apply(self, node: &mut Node) {
        let absolute = |node: &mut Node| {
            node.position_type = PositionType::Absolute;
            node.left = Val::Auto;
            node.top = Val::Auto;
            node.right = Val::Auto;
            node.bottom = Val::Auto;
            node.margin = UiRect::ZERO;
        };
        match self {
            Self::Docked => (),
            Self::TopLeft(left, top) => {
                absolute(node);
                node.left = px(left);
                node.top = px(top);
            }
            Self::TopRight(right, top) => {
                absolute(node);
                node.right = px(right);
                node.top = px(top);
            }
            Self::BottomLeft(left, bottom) => {
                absolute(node);
                node.left = px(left);
                node.bottom = px(bottom);
            }
            Self::BottomRight(right, bottom) => {
                absolute(node);
                node.right = px(right);
                node.bottom = px(bottom);
            }
            Self::TopCentre { top, width } => {
                absolute(node);
                node.left = percent(50);
                node.top = px(top);
                node.margin = UiRect::left(px(-width / 2.0));
            }
            Self::BottomCentre { bottom, width } => {
                absolute(node);
                node.left = percent(50);
                node.bottom = px(bottom);
                node.margin = UiRect::left(px(-width / 2.0));
            }
            Self::Fill => {
                absolute(node);
                node.left = px(0);
                node.top = px(0);
                node.width = percent(100);
                node.height = percent(100);
            }
        }
    }

    /// Where it puts the top left corner of a window this size on a screen
    /// this size, in logical pixels; None for a docked window, which its row
    /// lays out.
    #[cfg(test)]
    pub(crate) fn corner(self, size: Vec2, screen: Vec2) -> Option<Vec2> {
        Some(match self {
            Self::Docked => return None,
            Self::TopLeft(left, top) => Vec2::new(left, top),
            Self::TopRight(right, top) => Vec2::new(screen.x - right - size.x, top),
            Self::BottomLeft(left, bottom) => Vec2::new(left, screen.y - bottom - size.y),
            Self::BottomRight(right, bottom) => screen - Vec2::new(right, bottom) - size,
            Self::TopCentre { top, width } => Vec2::new((screen.x - width) / 2.0, top),
            Self::BottomCentre { bottom, width } => {
                Vec2::new((screen.x - width) / 2.0, screen.y - bottom - size.y)
            }
            Self::Fill => Vec2::ZERO,
        })
    }
}

/// The drawing layer a window belongs to; the stack orders the floating
/// windows within theirs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Layer {
    /// The always-there HUD: status, target, the bottom row.
    Hud,
    /// Windows the player opens and moves; the clicked one comes to the front.
    Floating,
    /// Item and player inspectors, stacked above ordinary windows.
    Popup,
    /// A server dialog, above the inspectors.
    Dialog,
    /// Screens that replace the game, such as the character list.
    Screen,
    /// Floating tools raised above the login and character screens before play.
    Tool,
}

impl Layer {
    /// Windows whose order follows the player's clicks and opens.
    pub(crate) const fn stacked(self) -> bool {
        matches!(self, Self::Floating | Self::Popup | Self::Tool)
    }

    /// The first global z-index of the layer.
    pub(crate) const fn base(self) -> i32 {
        match self {
            Self::Hud => 10,
            Self::Floating => 20,
            Self::Popup => 60,
            Self::Dialog => 65,
            Self::Screen => 500,
            Self::Tool => 800,
        }
    }
}

/// Where a window opens while neither the player nor the official client's
/// UI file has placed it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Opening {
    /// Where the skin puts it, when the skin draws it, as the official
    /// client opens it; at its own placement otherwise. Every window opens
    /// so unless its description says otherwise.
    Skin,
    /// At its own placement, even when the skin draws it.
    Own,
}

/// What the client knows about a window before it is drawn.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Description {
    /// The title bar's text; empty for a window without one.
    pub title: &'static str,
    pub placement: Placement,
    pub layer: Layer,
    /// What the player does with it from the selector and its key in the
    /// key map.
    pub toggle: Toggle,
    /// Whether Escape closes it, the top one first.
    pub closes_on_escape: bool,
    /// Whether its placement is kept between runs.
    pub persists: bool,
    /// Where it opens while neither the player nor the official client's UI
    /// file has placed it.
    pub opening: Opening,
    /// The names its placement was saved under before windows had ids.
    pub saved_as: &'static [&'static str],
    /// Whether the player's choice to show it is kept for the character
    /// between runs, as the official client keeps the "Show" of a window
    /// whose constructor asks for it (eqgame.exe 0x5a3670, mask bit 8).
    pub keeps_show: bool,
}

/// What the player does with a window from the selector and its key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Toggle {
    /// Nothing: the client or the server opens and closes it.
    Never,
    /// Opens and closes it.
    Opens,
    /// Hides it and shows it again, though something else opens it: the
    /// hotbar and spell gems are always there, and the short effects window
    /// opens with a short effect. Its close box,
    /// Done button and Escape hide it too, and hidden, it stays hidden until
    /// the player shows it.
    Hides,
}

/// Where a bag opens until it is moved: carried bags side by side right of
/// the inventory, below the target window; bank bags side by side right of
/// the bank, five to a row, each row a little lower.
const fn bag_placement(slot: i32) -> Placement {
    // A skin's bag window is about 100 pixels wide.
    const STEP: f32 = 98.0;
    #[allow(clippy::cast_precision_loss)] // Slot offsets are small.
    if slot >= 2000 {
        let index = (slot - 2000).rem_euclid(16);
        Placement::TopLeft(
            778.0 + (index % 5) as f32 * STEP,
            100.0 + (index / 5) as f32 * 24.0,
        )
    } else {
        Placement::TopLeft(484.0 + (slot - 22).rem_euclid(8) as f32 * STEP, 300.0)
    }
}

/// A window of the always-there HUD.
const fn hud(
    title: &'static str,
    placement: Placement,
    saved_as: &'static [&'static str],
) -> Description {
    Description {
        title,
        placement,
        layer: Layer::Hud,
        toggle: Toggle::Never,
        closes_on_escape: false,
        persists: true,
        opening: Opening::Skin,
        saved_as,
        keeps_show: false,
    }
}
/// A window the player opens, moves and closes.
const fn floating(
    title: &'static str,
    placement: Placement,
    toggled: bool,
    saved_as: &'static [&'static str],
) -> Description {
    Description {
        title,
        placement,
        layer: Layer::Floating,
        toggle: if toggled {
            Toggle::Opens
        } else {
            Toggle::Never
        },
        closes_on_escape: true,
        persists: true,
        opening: Opening::Skin,
        saved_as,
        keeps_show: false,
    }
}

impl WindowId {
    pub(crate) fn close_tooltip(self) -> crate::tooltip::Tooltip {
        let label = if self == Self::Scripts {
            "Close; a running script continues."
        } else {
            "Close"
        };
        crate::tooltip::Tooltip(label.into())
    }

    /// Scripts and Options can open or close. Neither can collapse.
    /// The track window's one box is its close box: the program's closes
    /// it, and drawing only one, the client keeps that one; the skills
    /// picker's too.
    pub(crate) const fn can_minimize(self) -> bool {
        !matches!(
            self,
            Self::Scripts
                | Self::Options
                | Self::ChatGroup(_)
                | Self::Tracking
                | Self::SkillSelect
                | Self::ServerDialog
                | Self::AlternateAdvancement
                | Self::AdventureMerchant
                | Self::Leadership
                | Self::ActionProgress
        )
    }

    /// The primary chat and its detached instances use the same authored widgets.
    pub(crate) const fn is_chat(self) -> bool {
        matches!(self, Self::Chat | Self::ChatGroup(_))
    }

    /// Every singleton window, in the order the selector lists the toggled ones.
    /// Bags are left out: there is one for each slot that can hold a bag
    /// (see [`WindowId::bags`]), and none of them is toggled.
    pub(crate) const ALL: [Self; 66] = [
        Self::Status,
        Self::Target,
        Self::Player,
        Self::Spells,
        Self::Actions,
        Self::CastBar,
        Self::Breath,
        Self::Effects,
        Self::ShortEffects,
        Self::Chat,
        Self::Inventory,
        Self::Bank,
        Self::Spellbook,
        Self::Item,
        Self::Loot,
        Self::Merchant,
        Self::Give,
        Self::Trade,
        Self::Quantity,
        Self::ActionsWindow,
        Self::PetInfo,
        Self::Group,
        Self::Raid,
        Self::RaidOptions,
        Self::Guild,
        Self::BazaarSearch,
        Self::Friends,
        Self::Options,
        Self::AdvancedDisplay,
        Self::LoadSkin,
        Self::Training,
        Self::Tracking,
        Self::SkillSelect,
        Self::Skills,
        Self::CombatAbilities,
        Self::AlternateAdvancement,
        Self::AdventureMerchant,
        Self::Leadership,
        Self::Confirmation,
        Self::ServerDialog,
        Self::PlayerInspection,
        Self::TaskOffer,
        Self::TaskJournal,
        Self::Note,
        Self::BugReport,
        Self::Feedback,
        Self::SocialEdit,
        Self::Book,
        Self::WorldContainer,
        Self::Map,
        Self::MapToolbar,
        Self::EditLabel,
        Self::ColorPicker,
        Self::Alarm,
        Self::Story,
        Self::Help,
        Self::Tips,
        Self::PlayerNotes,
        Self::MusicPlayer,
        Self::FileSelection,
        Self::Compass,
        Self::Selector,
        Self::CharacterSelect,
        Self::Scripts,
        Self::Runbook,
        Self::ActionProgress,
    ];

    /// The windows of the bags in the slots that hold one: carried, then
    /// in the bank.
    pub(crate) fn bags() -> impl Iterator<Item = Self> {
        (22..=29).chain(2000..=2015).map(Self::Bag)
    }

    /// `EQType` identifies the source even when a skin embeds the gauge in another window.
    pub(crate) fn hp_gauge_owner(kind: u32) -> Option<&'static dyn crate::skinned::SkinWindow> {
        match kind {
            6 => Some(Self::Target.skin()),
            _ => None,
        }
    }

    /// How the window binds the controls its skin draws: the one table that
    /// names each window's module, so the skin toolkit names none.
    pub(crate) fn skin(self) -> &'static dyn crate::skinned::SkinWindow {
        match self {
            Self::BazaarSearch => &crate::bazaar::Skin,
            Self::AlternateAdvancement => &crate::purchases::aa_skin::Skin,
            Self::Map => &crate::map::Skin,
            Self::MapToolbar => &crate::map::ToolbarSkin,
            Self::EditLabel => &crate::map::LabelSkin,
            Self::ColorPicker => &crate::map::PickerSkin,
            Self::Alarm => &crate::alarm::Skin,
            Self::Story => &crate::story::Skin,
            Self::Help => &crate::help::Skin,
            Self::Tips => &crate::tips::Skin,
            Self::MusicPlayer => &crate::music_player::Skin,
            Self::FileSelection => &crate::file_window::Skin,
            Self::Friends => &crate::contacts::window::Skin,
            Self::BugReport | Self::Feedback => &crate::report_windows::Skin,
            Self::SocialEdit => &crate::socials::editor::Skin,
            Self::Loot | Self::Merchant => &crate::trade::Skin,
            Self::Inventory => &crate::inventory::Skin,
            Self::Quantity => &crate::inventory::QuantitySkin,
            Self::Item => &crate::items::Skin,
            Self::Training => &crate::training::Skin,
            Self::TaskOffer => &crate::task_offer::Skin,
            Self::TaskJournal => &crate::task_journal::Skin,
            Self::Confirmation => &crate::confirm::Skin,
            Self::PetInfo => &crate::pet::Skin,
            Self::Group => &crate::group::Skin,
            Self::Raid => &crate::raid::Skin,
            Self::RaidOptions => &crate::raid::colors::Skin,
            Self::Spellbook => &crate::spellbook::skinned::Skin,
            Self::CharacterSelect => &crate::character_select::Skin,
            Self::Selector => &crate::windows::selector::Skin,
            Self::Tracking => &crate::tracking::skin::Skin,
            Self::Effects => &crate::buffs::Skin(eq_client_core::buffs::EffectWindow::Long),
            Self::ShortEffects => &crate::buffs::Skin(eq_client_core::buffs::EffectWindow::Short),
            Self::Actions => &crate::hud::hotbar::Skin,
            Self::Book => &crate::reading::Skin,
            Self::Bank => &crate::coins::BankSkin,
            Self::Give | Self::Trade => &crate::give::Skin,
            Self::LoadSkin => &crate::skin::browser::Skin,
            Self::ActionsWindow => &crate::skinned::actions_main::Skin,
            Self::Bag(_) | Self::WorldContainer => &crate::skinned::BagSkin,
            Self::Spells => &crate::skinned::gem::Skin,
            Self::Options => &crate::skinned::options_window::Skin,
            Self::AdvancedDisplay => &crate::skinned::options_window::AdvancedSkin,
            Self::Target => &crate::target::Skin,
            Self::Compass => &crate::compass::Skin,
            Self::Note => &crate::reading::NoteSkin,
            Self::PlayerNotes => &crate::player_notes::Skin,
            Self::Guild => &crate::guild::Skin,
            Self::Skills | Self::SkillSelect => &crate::skills::Skin,
            _ => &crate::skinned::Plain,
        }
    }

    /// Windows with no frame until they open: built when they open and gone
    /// when they close.
    pub(crate) const fn framed_while_open(self) -> bool {
        matches!(
            self,
            Self::Bank
                | Self::Bag(_)
                | Self::Give
                | Self::Trade
                | Self::Quantity
                | Self::ActionsWindow
                | Self::PetInfo
                | Self::Group
                | Self::Raid
                | Self::RaidOptions
                | Self::ShortEffects
                | Self::CastBar
                | Self::Breath
                | Self::Options
                | Self::AdvancedDisplay
                | Self::Training
                | Self::TaskOffer
                | Self::TaskJournal
                | Self::Skills
                | Self::LoadSkin
                | Self::Confirmation
                | Self::Note
                | Self::Book
                | Self::BugReport
                | Self::Friends
                | Self::Feedback
                | Self::SocialEdit
                | Self::MapToolbar
                | Self::EditLabel
                | Self::ColorPicker
                | Self::Alarm
                | Self::Story
                | Self::Help
                | Self::Tips
                | Self::PlayerNotes
                | Self::MusicPlayer
                | Self::FileSelection
                | Self::WorldContainer
                | Self::Compass
                | Self::Map
                | Self::CharacterSelect
        )
    }

    /// Windows the player closes here, with their close box or Escape, that
    /// nothing toggles: those framed while open, and the track window and the
    /// skills picker, whose own systems give them their frames and follow the
    /// closing ([`crate::tracking::window`], [`crate::abilities::picker`]).
    pub(crate) const fn closes_here(self) -> bool {
        self.framed_while_open()
            || matches!(
                self,
                Self::Tracking | Self::SkillSelect | Self::AlternateAdvancement
            )
    }

    /// The official client's name for the window's screen in the skin's
    /// files; also its section in a character's UI file, except a bag's
    /// (see [`WindowId::section`]).
    pub(crate) const fn official(self) -> Option<&'static str> {
        match self {
            Self::Target => Some("TargetWindow"),
            Self::Player => Some("PlayerWindow"),
            Self::Spells => Some("CastSpellWnd"),
            Self::Actions => Some("HotButtonWnd"),
            Self::CastBar => Some("CastingWindow"),
            Self::Breath => Some("BreathWindow"),
            Self::Effects => Some("BuffWindow"),
            Self::ShortEffects => Some("ShortDurationBuffWindow"),
            Self::Chat | Self::ChatGroup(_) => Some("ChatWindow"),
            Self::Inventory => Some("InventoryWindow"),
            Self::Bank => Some("BankWnd"),
            Self::Bag(_) | Self::WorldContainer => Some("ContainerWindow"),
            Self::Spellbook => Some("SpellBookWnd"),
            Self::Item => Some("ItemDisplayWindow"),
            Self::Loot => Some("LootWnd"),
            Self::Merchant => Some("MerchantWnd"),
            Self::Give => Some("GiveWnd"),
            Self::Trade => Some("TradeWnd"),
            Self::Quantity => Some("QuantityWnd"),
            Self::ActionsWindow => Some("ActionsWindow"),
            Self::PetInfo => Some("PetInfoWindow"),
            Self::Group => Some("GroupWindow"),
            Self::Raid => Some("RaidWindow"),
            Self::RaidOptions => Some("RaidOptionsWindow"),
            Self::Guild => Some("GuildManagementWnd"),
            Self::BazaarSearch => Some("BazaarSearchWnd"),
            Self::Friends => Some("FriendsWindow"),
            Self::Options => Some("OptionsWindow"),
            Self::AdvancedDisplay => Some("AdvancedDisplayOptionsWindow"),
            Self::Training => Some("TrainWindow"),
            Self::TaskOffer => Some("TaskSelectWnd"),
            Self::TaskJournal => Some("TaskWnd"),
            Self::Tracking => Some("TrackingWnd"),
            Self::SkillSelect => Some("SkillsSelectWindow"),
            Self::LoadSkin => Some("LoadskinWnd"),
            Self::Skills => Some("SkillsWindow"),
            Self::AlternateAdvancement => Some("AAWindow"),
            Self::AdventureMerchant => Some("PointMerchantWnd"),
            Self::Leadership => Some("LeadershipWindow"),
            Self::Confirmation => Some("ConfirmationDialogBox"),
            Self::Note => Some("NoteWindow"),
            Self::BugReport => Some("BugReportWindow"),
            Self::Feedback => Some("FeedbackWindow"),
            Self::SocialEdit => Some("SocialEditWnd"),
            Self::Book => Some("BookWindow"),
            Self::Compass => Some("CompassWindow"),
            Self::Map => Some("MapViewWnd"),
            Self::MapToolbar => Some("MapToolbarWnd"),
            Self::EditLabel => Some("EditLabelWnd"),
            Self::ColorPicker => Some("ColorPickerWnd"),
            Self::Alarm => Some("AlarmWnd"),
            Self::Story => Some("StoryWnd"),
            Self::Help => Some("TicketWindow"),
            Self::Tips => Some("TipWindow"),
            Self::PlayerNotes => Some("PlayerNotesWindow"),
            Self::MusicPlayer => Some("MusicPlayerWnd"),
            Self::FileSelection => Some("FileSelectionWnd"),
            Self::Selector => Some("SelectorWindow"),
            Self::CharacterSelect => Some("CharacterSelectWindow"),
            Self::Status
            | Self::ActionProgress
            | Self::Scripts
            | Self::Runbook
            | Self::CombatAbilities
            | Self::ServerDialog
            | Self::PlayerInspection => None,
        }
    }

    /// Its section in a character's UI file: each bag keeps its own place,
    /// `BagInv1` to `BagInv8` carried and `BagBank1` on in the bank.
    pub(crate) fn section(self) -> Option<Cow<'static, str>> {
        match self {
            // The chat manager keeps the main chat window's place under its
            // own name; `ChatWindow` is the skin's name for every chat window.
            Self::Chat => Some(Cow::Borrowed("MainChat")),
            Self::Bag(slot @ 22..=29) => Some(Cow::Owned(format!("BagInv{}", slot - 21))),
            Self::Bag(slot @ 2000..=2015) => Some(Cow::Owned(format!("BagBank{}", slot - 1999))),
            // Detached chat and world containers keep their own placements.
            Self::ChatGroup(_) | Self::Bag(_) | Self::WorldContainer => None,
            // Drawn by this client, not the skin, but the official client
            // keeps its settings under its screen name.
            Self::CombatAbilities => Some(Cow::Borrowed("CombatAbilityWnd")),
            _ => self.official().map(Cow::Borrowed),
        }
    }

    /// The window with this saved name, including a detached chat group.
    pub(crate) fn named(name: &str) -> Option<Self> {
        if let Some(slot) = name.strip_prefix("chat-group-") {
            let slot: u8 = slot.parse().ok()?;
            let limit = eq_client_core::chat::ChatTab::ALL.len();
            return (slot != 0 && usize::from(slot) <= limit).then_some(Self::ChatGroup(slot));
        }
        Self::ALL.into_iter().find(|id| id.key() == name)
    }

    /// The name its placement is saved under; each bag's names its slot.
    pub(crate) fn key(self) -> Cow<'static, str> {
        Cow::Borrowed(match self {
            Self::Status => "status",
            Self::Target => "target",
            Self::Player => "player",
            Self::Spells => "spells",
            Self::Actions => "actions",
            Self::CastBar => "cast-bar",
            Self::Breath => "breath",
            Self::Effects => "effects",
            Self::ShortEffects => "short-effects",
            Self::Chat => "chat",
            Self::ChatGroup(slot) => return Cow::Owned(format!("chat-group-{slot}")),
            Self::Inventory => "inventory",
            Self::Bank => "bank",
            Self::Bag(slot) => return Cow::Owned(format!("bag-{slot}")),
            Self::Spellbook => "spellbook",
            Self::Item => "item",
            Self::Loot => "loot",
            Self::Merchant => "merchant",
            Self::Give => "give",
            Self::Trade => "trade",
            Self::Quantity => "quantity",
            Self::ActionsWindow => "actions-window",
            Self::PetInfo => "pet-info",
            Self::Group => "group",
            Self::Raid => "raid",
            Self::RaidOptions => "raid-options",
            Self::Guild => "guild",
            Self::BazaarSearch => "bazaar",
            Self::Friends => "friends",
            Self::Options => "options",
            Self::AdvancedDisplay => "advanced_display",
            Self::Training => "training",
            Self::Tracking => "tracking",
            Self::SkillSelect => "skill-select",
            Self::LoadSkin => "load_skin",
            Self::Skills => "skills",
            Self::CombatAbilities => "combat-abilities",
            Self::AlternateAdvancement => "alternate-advancement",
            Self::AdventureMerchant => "adventure-merchant",
            Self::Leadership => "leadership",
            Self::Confirmation => "confirmation",
            Self::ServerDialog => "server-dialog",
            Self::PlayerInspection => "player-inspection",
            Self::TaskOffer => "task-offer",
            Self::TaskJournal => "quest-journal",
            Self::Note => "note",
            Self::BugReport => "bug-report",
            Self::Feedback => "feedback",
            Self::SocialEdit => "social-edit",
            Self::Book => "book",
            Self::WorldContainer => "world-container",
            Self::Compass => "compass",
            Self::Map => "map",
            Self::MapToolbar => "map-toolbar",
            Self::EditLabel => "edit-label",
            Self::ColorPicker => "color-picker",
            Self::Alarm => "alarm",
            Self::Story => "story",
            Self::Help => "help",
            Self::Tips => "tip-of-the-day",
            Self::PlayerNotes => "player-notes",
            Self::MusicPlayer => "music-player",
            Self::FileSelection => "file-selection",
            Self::Selector => "selector",
            Self::CharacterSelect => "character-select",
            Self::Scripts => "scripts",
            Self::Runbook => "runbook",
            Self::ActionProgress => "action-progress",
        })
    }

    /// The window whose placement is saved under this name, now or before
    /// windows had ids.
    pub(crate) fn saved_under(name: &str) -> Option<Self> {
        if name.starts_with("chat-group-") {
            return Self::named(name);
        }
        if name.starts_with("bag-") {
            return Self::bags().find(|bag| bag.key() == name);
        }
        Self::ALL
            .into_iter()
            .find(|id| id.key() == name || id.describe().saved_as.contains(&name))
    }

    /// Where the window opens and how it behaves. The default placements are
    /// laid out so that no two windows that can be open together cover each
    /// other on a 1280 by 720 screen.
    #[allow(clippy::too_many_lines)] // The slot offset is const.
    pub(crate) const fn describe(self) -> Description {
        match self {
            // Clear of the skin's spell gems along the left edge.
            Self::Scripts => Description {
                layer: Layer::Tool,
                opening: Opening::Own,
                ..floating("SCRIPTS", Placement::TopLeft(80.0, 48.0), true, &[])
            },
            Self::Runbook => Description {
                opening: Opening::Own,
                ..floating("RUNBOOK", Placement::TopRight(20.0, 120.0), true, &[])
            },
            Self::Status => hud("", Placement::TopLeft(56.0, 16.0), &["POSITION"]),
            Self::Target => Description {
                toggle: Toggle::Hides,
                keeps_show: true,
                ..hud(
                    "",
                    Placement::TopCentre {
                        top: 16.0,
                        width: 280.0,
                    },
                    &["TARGET"],
                )
            },
            Self::Player => Description {
                toggle: Toggle::Hides,
                keeps_show: true,
                ..hud("", Placement::Docked, &["CHARACTER"])
            },
            Self::Spells => Description {
                toggle: Toggle::Hides,
                keeps_show: true,
                ..hud("SPELLS", Placement::Docked, &["SPELLS"])
            },
            // Named apart from the skin's Actions window; placements saved
            // under its old title still find it.
            Self::Actions => Description {
                toggle: Toggle::Hides,
                keeps_show: true,
                ..hud("HOTBAR", Placement::Docked, &["ACTIONS"])
            },
            Self::ActionProgress => Description {
                opening: Opening::Own,
                ..hud(
                    "",
                    Placement::BottomCentre {
                        bottom: 232.0,
                        width: 300.0,
                    },
                    &[],
                )
            },
            Self::CastBar => Description {
                persists: false,
                ..hud(
                    "",
                    Placement::BottomCentre {
                        bottom: 232.0,
                        width: 300.0,
                    },
                    &[],
                )
            },
            Self::Breath => hud(
                "Air Remaining",
                Placement::TopCentre {
                    top: 70.0,
                    width: 160.0,
                },
                &[],
            ),
            Self::Chat => hud("CHAT", Placement::BottomLeft(20.0, 16.0), &["CHAT"]),
            Self::ChatGroup(slot) => Description {
                opening: Opening::Own,
                ..floating(
                    "CHAT",
                    Placement::TopLeft(
                        36.0 + (slot % 12) as f32 * 20.0,
                        48.0 + (slot % 12) as f32 * 20.0,
                    ),
                    false,
                    &[],
                )
            },
            Self::Selector => Description {
                persists: false,
                opening: Opening::Own,
                ..hud("", Placement::BottomRight(12.0, 12.0), &[])
            },
            // The official client leaves the effects window up; Escape does
            // not close it.
            Self::Effects => Description {
                closes_on_escape: false,
                keeps_show: true,
                ..floating(
                    "EFFECTS",
                    Placement::TopRight(340.0, 96.0),
                    true,
                    &["BUFFS"],
                )
            },
            // Drawn only from the skin, where the skin places it, under the
            // effects window; it opens with the first short effect and
            // closes with the last.
            Self::ShortEffects => Description {
                toggle: Toggle::Hides,
                closes_on_escape: false,
                keeps_show: true,
                ..floating("", Placement::TopRight(340.0, 400.0), false, &[])
            },
            Self::Inventory => Description {
                ..floating(
                    "INVENTORY",
                    // Clear of the skin's spell gems along the left edge.
                    Placement::TopLeft(56.0, 100.0),
                    true,
                    &["INVENTORY"],
                )
            },
            // Right of where the skin puts the player and target windows, so
            // the banker stays in view; a banker's window opens and closes
            // with the banker's reach.
            Self::Bank => floating("BANK", Placement::TopLeft(666.0, 100.0), false, &[]),
            // Each bag keeps its own place, as in the official client. The
            // skin's container window has one place, which would stack every
            // bag never placed on the others; where the official client
            // opens such a bag is not checked yet.
            Self::Bag(slot) => Description {
                opening: Opening::Own,
                ..floating("", bag_placement(slot), false, &[])
            },
            Self::Spellbook => Description {
                ..floating(
                    "SPELLBOOK",
                    Placement::TopRight(16.0, 56.0),
                    true,
                    &["SPELLBOOK [B]"],
                )
            },
            // Loot and merchant open right of where the skin puts the player
            // and target windows; a merchant open at the same time sits a
            // little lower, so both titles show.
            Self::Loot => floating("LOOT", Placement::TopLeft(676.0, 206.0), false, &["LOOT"]),
            Self::Merchant => floating(
                "MERCHANT",
                Placement::TopLeft(688.0, 236.0),
                false,
                &["MERCHANT"],
            ),
            // Right of the effects window, clear of the inventory and its
            // bags, where the items to give come from.
            Self::Give => floating("GIVE", Placement::TopRight(220.0, 100.0), false, &[]),
            // Where the give window opens: the two never show at once.
            Self::Trade => floating("TRADE", Placement::TopRight(220.0, 100.0), false, &[]),
            // Where the skin places it (EQUI_QuantityWnd.xml); it opens while
            // the player chooses how many to pick up.
            Self::Quantity => floating("", Placement::TopLeft(300.0, 10.0), false, &[]),
            // Where the skin places it, right of the player and target windows.
            // Its Show is kept, and it starts shown (eqgame.exe 0x5a3670,
            // mask 0xffffffff).
            Self::ActionsWindow => Description {
                keeps_show: true,
                ..floating("ACTIONS", Placement::TopLeft(516.0, 292.0), true, &[])
            },
            // Where the skin places it, right of the hotbar. Its key shows it
            // and closes it whether or not there is a pet (eqgame.exe
            // 0x4619cd, key command 0xa8); a pet's arrival and loss open and
            // close it while the player wants that (see `crate::pet`).
            Self::PetInfo => Description {
                keeps_show: true,
                ..floating("PET", Placement::TopLeft(56.0, 160.0), true, &[])
            },
            // Where the skin places it, which gives it no close box. Its key
            // shows it and closes it whatever the group, and neither a group
            // nor an invitation opens it (eqgame.exe 0x4619cd, key command
            // 0x98). Escape leaves it (inferred from the missing close box).
            Self::Group => Description {
                closes_on_escape: false,
                keeps_show: true,
                ..floating("GROUP", Placement::TopLeft(516.0, 78.0), true, &[])
            },
            // Where the skin places it; Alt+R and `/raidwindow` open and
            // close it, as the official client's notes on raids say
            // (`raidsdoc.txt`), and an invitation opens it (inferred: the
            // installed line for one points the player to its Accept button).
            // Its Show is kept; it starts hidden (mask 0xfffffdff).
            Self::Raid => Description {
                keeps_show: true,
                ..floating("RAID", Placement::TopLeft(100.0, 78.0), true, &[])
            },
            Self::RaidOptions => {
                floating("Raid Options", Placement::TopLeft(160.0, 110.0), true, &[])
            }
            Self::Friends => floating("FRIENDS", Placement::TopLeft(196.0, 50.0), true, &[]),
            Self::Guild => floating("GUILD", Placement::TopLeft(100.0, 80.0), true, &[]),
            Self::BazaarSearch => {
                floating("BAZAAR SEARCH", Placement::TopLeft(100.0, 50.0), true, &[])
            }
            // Where the skin places it; Alt+O opens and closes it, as in the
            // official client.
            Self::Options => floating("OPTIONS", Placement::TopLeft(90.0, 47.0), true, &[]),
            Self::AdvancedDisplay => floating(
                "Advanced Options",
                Placement::TopLeft(146.0, 70.0),
                true,
                &[],
            ),
            // Where the skin places it; it opens with a guildmaster's answer
            // and closes when training ends.
            Self::Training => floating("TRAINING", Placement::TopLeft(120.0, 20.0), false, &[]),
            // Where the skin places it; an NPC's offer opens it.
            Self::TaskOffer => floating("TASKS", Placement::TopLeft(120.0, 25.0), false, &[]),
            // Where the skin places it. Whether its Show is kept is unread.
            Self::TaskJournal => {
                floating("QUEST JOURNAL", Placement::TopLeft(20.0, 25.0), true, &[])
            }
            // Where the skin places it; the Tracking press opens it.
            Self::Tracking => floating("TRACKING", Placement::TopLeft(0.0, 20.0), false, &[]),
            // Both installed skins put it here, overlapping the Actions window.
            // The default skin names it "Choose a skill"; Velious omits the title.
            Self::SkillSelect => floating(
                "Choose a skill",
                Placement::TopLeft(400.0, 250.0),
                false,
                &[],
            ),
            Self::LoadSkin => floating("Load a skin", Placement::TopLeft(196.0, 50.0), false, &[]),
            // Where the skin places it, over the chat; the inventory's
            // Skills button opens it too.
            Self::Skills => floating("SKILLS", Placement::TopLeft(120.0, 445.0), true, &[]),
            Self::AlternateAdvancement => floating(
                "Alternate Advancement",
                Placement::TopLeft(280.0, 140.0),
                true,
                &[],
            ),
            Self::AdventureMerchant => Description {
                opening: Opening::Own,
                ..floating(
                    "Adventure Merchant",
                    Placement::TopLeft(320.0, 100.0),
                    false,
                    &[],
                )
            },
            Self::Leadership => Description {
                opening: Opening::Own,
                ..floating("Leadership", Placement::TopLeft(300.0, 160.0), true, &[])
            },
            // Its Show is kept; it starts hidden (mask 0xfffffdff).
            Self::CombatAbilities => Description {
                opening: Opening::Own,
                keeps_show: true,
                ..floating(
                    "COMBAT ABILITIES",
                    Placement::TopLeft(740.0, 292.0),
                    true,
                    &[],
                )
            },
            // Where the skin places it, above the other windows until it is
            // answered; Escape leaves the question open.
            Self::Confirmation => Description {
                // Also used at character selection: it must sit above screens.
                layer: Layer::Tool,
                closes_on_escape: false,
                persists: false,
                ..floating("", Placement::TopLeft(550.0, 350.0), false, &[])
            },
            Self::ServerDialog => Description {
                layer: Layer::Dialog,
                closes_on_escape: true,
                persists: false,
                ..floating(
                    "",
                    Placement::TopCentre {
                        top: 80.0,
                        width: 460.0,
                    },
                    false,
                    &[],
                )
            },
            Self::PlayerInspection => Description {
                layer: Layer::Popup,
                persists: false,
                ..floating(
                    "PLAYER INSPECTION",
                    Placement::TopLeft(125.0, 105.0),
                    false,
                    &[],
                )
            },
            // Where the skin places them; they open with a text to read.
            // The Notes window: where the skin places it
            // (EQUI_PlayerNotesWindow.xml); `/note` shows it, and its Show
            // is not kept (mask 0xfffffeff, read eq-60l).
            Self::Note | Self::PlayerNotes => {
                floating("", Placement::TopLeft(100.0, 80.0), false, &[])
            }
            // Where the skin places them (EQUI_BugReportWnd.xml,
            // EQUI_FeedbackWnd.xml); they open by their commands.
            Self::BugReport => floating("", Placement::TopLeft(70.0, 70.0), false, &[]),
            Self::SocialEdit => floating("", Placement::TopLeft(200.0, 100.0), false, &[]),
            Self::Feedback => floating("", Placement::TopLeft(50.0, 50.0), false, &[]),
            Self::Book => floating("", Placement::TopLeft(120.0, 20.0), false, &[]),
            // Its Show is kept like the other toggled HUD windows; its
            // constructor's mask (eqgame.exe 0x5a3670) is still to be read.
            Self::Compass => Description {
                keeps_show: true,
                closes_on_escape: false,
                ..floating("COMPASS", Placement::TopLeft(0.0, 24.0), true, &["COMPASS"])
            },
            // Where the skin places it (EQUI_MapViewWnd.xml).
            // Its Show is kept; it starts hidden (mask 0xfffffdff).
            Self::Map => Description {
                keeps_show: true,
                ..floating("MAP", Placement::TopLeft(100.0, 80.0), true, &["MAP"])
            },
            // Where the skin places them (EQUI_MapToolbarWnd.xml,
            // EQUI_EditLabelWnd.xml). The toolbar opens from the map's
            // Toolbar button; the label dialog from its Add and Edit Label.
            // The toolbar's Show is kept, as the map's (mask 0xfffffdff).
            Self::MapToolbar => Description {
                keeps_show: true,
                ..floating("", Placement::TopLeft(0.0, 0.0), false, &[])
            },
            // Both dialogs draw above the windows, as popups do.
            Self::EditLabel => Description {
                layer: Layer::Popup,
                persists: false,
                ..floating("", Placement::TopLeft(0.0, 0.0), false, &[])
            },
            // Where the skin places it (EQUI_ColorPickerWnd.xml); its Show
            // is not kept (mask 0xfffffeff).
            Self::ColorPicker => Description {
                layer: Layer::Popup,
                persists: false,
                ..floating("", Placement::TopLeft(260.0, 140.0), false, &[])
            },
            // Where the skin places it (EQUI_AlarmWnd.xml), above the
            // windows as a dialog; the program offers it, so its Show is
            // not kept.
            Self::Alarm => Description {
                layer: Layer::Popup,
                ..floating("", Placement::TopLeft(150.0, 100.0), false, &[])
            },
            // Where the skin places it (EQUI_StoryWnd.xml); its Show is
            // kept (mask 0xfffffdff, read eq-fdr). The title names its EQ
            // menu entry, "Storyline" as the program's menu says (0x4424a1);
            // the skin draws its own.
            Self::Story => Description {
                keeps_show: true,
                ..floating("STORYLINE", Placement::TopLeft(50.0, 100.0), true, &[])
            },
            // Where the skin places it (EQUI_TicketWindow.xml); its Show
            // is kept (mask 0xfffffdff, read eq-1dl). The title names its
            // EQ menu entry, "Help" (0x44268b); the skin's title label stays
            // blank.
            Self::Help => Description {
                keeps_show: true,
                ..floating("HELP", Placement::TopLeft(40.0, 40.0), true, &[])
            },
            // Where the skin places it (EQUI_MusicPlayerWnd.xml, 200,78);
            // its Show is kept (mask 0xfffffdff, read eq-0c4).
            Self::MusicPlayer => Description {
                keeps_show: true,
                ..floating("MUSIC PLAYER", Placement::TopLeft(200.0, 78.0), true, &[])
            },
            // Where the skin places it (EQUI_FileSelectionWnd.xml); the
            // Music Player's Add and Save open it, so its Show is not kept.
            Self::FileSelection => floating("", Placement::TopLeft(300.0, 120.0), false, &[]),
            // Where the skin places it (EQUI_TipWnd.xml); the program
            // offers it, so its Show is not kept (mask 0xfffffeff, read
            // eq-1dl).
            Self::Tips => floating("", Placement::TopLeft(280.0, 0.0), false, &[]),
            // Where the skin places its container window (EQUI_Container.xml).
            Self::WorldContainer => floating("", Placement::TopLeft(350.0, 100.0), false, &[]),
            Self::Item => Description {
                layer: Layer::Popup,
                ..floating(
                    "ITEM",
                    Placement::TopCentre {
                        top: 100.0,
                        width: 310.0,
                    },
                    false,
                    &["ITEM"],
                )
            },
            // Drawn from the skin, where the skin places it, over the
            // client's cover; without the skin, the client draws its own list.
            // It can be dragged within a run, but its place is not kept: no
            // character is chosen yet whose files could hold it.
            Self::CharacterSelect => Description {
                layer: Layer::Screen,
                closes_on_escape: false,
                persists: false,
                opening: Opening::Skin,
                ..floating("", Placement::Fill, false, &[])
            },
        }
    }

    /// Where a panel opens while the skin draws the HUD and neither the
    /// player nor the official client's UI file placed it, in place of where
    /// the skin puts it: the spell gems in the top left corner, the player
    /// window beside them with the group and pet windows below it, the
    /// target window at the top centre, the effects windows
    /// down the right edge, the hotbar in the bottom left corner, the chat at
    /// the bottom centre with the casting window above it, and the client's
    /// own Status panel beside the EQ menu in the bottom right corner. Each place follows from
    /// the sizes the windows are drawn at (`size`, zero for a window the skin
    /// hides), so that none covers another on a screen with room for the
    /// windows along each edge; a panel keeps its place while it is closed.
    /// None for a window that opens where the skin puts it.
    pub(crate) fn arranged(self, mut size: impl FnMut(Self) -> Vec2) -> Option<Placement> {
        Some(match self {
            Self::Spells => Placement::TopLeft(0.0, 0.0),
            Self::Player => Placement::TopLeft(size(Self::Spells).x, 0.0),
            Self::Group => Placement::TopLeft(size(Self::Spells).x, size(Self::Player).y),
            Self::PetInfo => Placement::TopLeft(
                size(Self::Spells).x,
                size(Self::Player).y + size(Self::Group).y,
            ),
            Self::Selector => Placement::BottomRight(12.0, 12.0),
            Self::Target => Placement::TopCentre {
                top: 0.0,
                width: size(Self::Target).x,
            },
            Self::Effects => Placement::TopRight(0.0, 0.0),
            Self::ShortEffects => Placement::TopRight(0.0, size(Self::Effects).y),
            Self::Actions => Placement::BottomLeft(0.0, 0.0),
            Self::Chat => Placement::BottomCentre {
                bottom: 0.0,
                width: size(Self::Chat).x,
            },
            Self::CastBar => Placement::BottomCentre {
                bottom: size(Self::Chat).y,
                width: size(Self::CastBar).x,
            },
            Self::Status => Placement::BottomRight(64.0, 0.0),
            _ => return None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Only the pages of tabs that wrap follow their window: the others keep
    /// the size they were drawn at.
    #[test]
    fn a_window_the_player_resizes_has_pages_that_follow_it() {
        for id in WindowId::ALL {
            let skin = id.skin();
            assert!(
                skin.resizing().is_none() || skin.tabs().is_none_or(|tabs| tabs.wraps),
                "{id:?}"
            );
        }
    }

    #[test]
    fn a_script_names_every_window_by_the_registrys_key() {
        let keys: Vec<_> = WindowId::ALL.into_iter().map(WindowId::key).collect();
        assert_eq!(keys, crate::script::WINDOW_KEYS);
        for name in [
            "chat-group-0",
            "chat-group-1",
            "chat-group-99",
            "chat-group-x",
            "skills",
            "no-such",
        ] {
            assert_eq!(
                WindowId::named(name).is_some(),
                crate::script::names_window(name),
                "{name}"
            );
        }
    }

    #[test]
    fn every_window_has_one_key_and_old_names_find_it() {
        let windows: Vec<_> = WindowId::ALL.into_iter().chain(WindowId::bags()).collect();
        let mut keys: Vec<_> = windows.iter().map(|id| id.key()).collect();
        keys.sort_unstable();
        keys.dedup();
        assert_eq!(keys.len(), windows.len());
        for id in windows {
            assert_eq!(WindowId::saved_under(&id.key()), Some(id));
            for old in id.describe().saved_as {
                assert_eq!(WindowId::saved_under(old), Some(id), "{old}");
            }
        }
        assert_eq!(
            WindowId::saved_under("SPELLBOOK [B]"),
            Some(WindowId::Spellbook)
        );
        assert_eq!(WindowId::saved_under("unknown"), None);
        assert_eq!(WindowId::saved_under("bag-"), None);
        assert_eq!(WindowId::saved_under("bag-31"), None);
    }

    #[test]
    fn action_progress_is_persistent_but_has_no_close_toggle_or_skin_authority() {
        let id = WindowId::named("action-progress").expect("registered action progress");
        let description = id.describe();
        assert!(description.persists);
        assert_eq!(description.toggle, Toggle::Never);
        assert!(!description.closes_on_escape);
        assert!(!id.can_minimize());
        assert!(!id.framed_while_open());
        assert_eq!(id.official(), None);
        assert_ne!(id, WindowId::CastBar);
        assert_eq!(WindowId::CastBar.official(), Some("CastingWindow"));
        assert!(!WindowId::CastBar.describe().persists);
        assert_eq!(
            description.placement,
            Placement::BottomCentre {
                bottom: 232.0,
                width: 300.0
            }
        );
    }

    #[test]
    fn each_bag_has_the_official_clients_section() {
        let section = |slot| WindowId::Bag(slot).section().map(Cow::into_owned);
        assert_eq!(section(22).as_deref(), Some("BagInv1"));
        assert_eq!(section(29).as_deref(), Some("BagInv8"));
        assert_eq!(section(2000).as_deref(), Some("BagBank1"));
        assert_eq!(section(2500), None);
        assert_eq!(
            WindowId::Inventory.section().as_deref(),
            Some("InventoryWindow")
        );
    }

    #[test]
    fn the_main_chat_keeps_the_chat_managers_place_and_the_skins_name() {
        assert_eq!(WindowId::Chat.section().as_deref(), Some("MainChat"));
        assert_eq!(WindowId::Chat.official(), Some("ChatWindow"));
    }

    #[test]
    fn a_placement_puts_a_windows_corner_from_its_edges() {
        let (size, screen) = (Vec2::new(100.0, 50.0), Vec2::new(800.0, 600.0));
        let corner = |placement: Placement| placement.corner(size, screen);
        assert_eq!(
            corner(Placement::TopLeft(4.0, 5.0)),
            Some(Vec2::new(4.0, 5.0))
        );
        assert_eq!(
            corner(Placement::TopRight(4.0, 5.0)),
            Some(Vec2::new(696.0, 5.0))
        );
        assert_eq!(
            corner(Placement::BottomLeft(4.0, 5.0)),
            Some(Vec2::new(4.0, 545.0))
        );
        assert_eq!(
            corner(Placement::BottomRight(4.0, 5.0)),
            Some(Vec2::new(696.0, 545.0))
        );
        assert_eq!(
            corner(Placement::TopCentre {
                top: 5.0,
                width: 100.0
            }),
            Some(Vec2::new(350.0, 5.0))
        );
        assert_eq!(
            corner(Placement::BottomCentre {
                bottom: 5.0,
                width: 100.0
            }),
            Some(Vec2::new(350.0, 545.0))
        );
        assert_eq!(corner(Placement::Docked), None);
        let mut node = Node::default();
        Placement::BottomRight(4.0, 5.0).apply(&mut node);
        assert_eq!(
            (node.left, node.top, node.right, node.bottom),
            (Val::Auto, Val::Auto, px(4.0), px(5.0))
        );
        assert_eq!(node.position_type, PositionType::Absolute);
    }

    #[test]
    fn the_arranged_panels_cover_nothing_and_stay_on_screen() {
        use WindowId as W;
        // Sizes made up to the shapes of the default skin's narrow panels,
        // and of Velious's wide ones, which hides short effects and casting
        // windows; the Status panel and corner menu are the client's own.
        let narrow = [
            (W::Spells, (50.0, 300.0)),
            (W::Player, (150.0, 90.0)),
            (W::Group, (150.0, 200.0)),
            (W::PetInfo, (155.0, 140.0)),
            (W::Selector, (42.0, 42.0)),
            (W::Target, (150.0, 50.0)),
            (W::Effects, (105.0, 400.0)),
            (W::ShortEffects, (105.0, 160.0)),
            (W::Actions, (100.0, 260.0)),
            (W::Chat, (420.0, 200.0)),
            (W::CastBar, (140.0, 60.0)),
            (W::Status, (300.0, 100.0)),
        ];
        let wide = [
            (W::Spells, (130.0, 220.0)),
            (W::Player, (270.0, 70.0)),
            (W::Group, (260.0, 220.0)),
            (W::PetInfo, (145.0, 140.0)),
            (W::Selector, (42.0, 42.0)),
            (W::Target, (270.0, 70.0)),
            (W::Effects, (200.0, 380.0)),
            (W::ShortEffects, (0.0, 0.0)),
            (W::Actions, (220.0, 220.0)),
            (W::Chat, (420.0, 200.0)),
            (W::CastBar, (0.0, 0.0)),
            (W::Status, (300.0, 100.0)),
        ];
        for sizes in [narrow, wide] {
            let size = |id| {
                sizes
                    .iter()
                    .find(|(window, _)| *window == id)
                    .map_or(Vec2::ZERO, |(_, (width, height))| {
                        Vec2::new(*width, *height)
                    })
            };
            for screen in [Vec2::new(1280.0, 720.0), Vec2::new(1920.0, 1080.0)] {
                let placed: Vec<(W, Rect)> = W::ALL
                    .into_iter()
                    .filter(|id| size(*id).min_element() > 0.0)
                    .filter_map(|id| {
                        let corner = id.arranged(size)?.corner(size(id), screen)?;
                        Some((id, Rect::from_corners(corner, corner + size(id))))
                    })
                    .collect();
                let drawn = sizes.iter().filter(|(_, (width, _))| *width > 0.0);
                assert_eq!(placed.len(), drawn.count(), "every panel is arranged");
                for (id, place) in &placed {
                    assert!(
                        place.min.cmpge(Vec2::ZERO).all() && place.max.cmple(screen).all(),
                        "{id:?} leaves a {screen} screen"
                    );
                    for (other, theirs) in placed.iter().filter(|(other, _)| other != id) {
                        let shared = place.intersect(*theirs);
                        assert!(
                            shared.width() <= 0.0 || shared.height() <= 0.0,
                            "{id:?} covers {other:?} on a {screen} screen"
                        );
                    }
                }
            }
        }
        // Windows the player opens keep the skin's places.
        assert_eq!(W::Inventory.arranged(|_| Vec2::ONE), None);
        assert_eq!(W::Bag(22).arranged(|_| Vec2::ONE), None);
    }
}
