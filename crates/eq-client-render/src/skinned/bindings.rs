//! Installed skin identifiers mapped to typed game actions.
//! Entity construction and input handling belong to the skin presentation layer.
use crate::{hud::hotbar, windows::WindowId};
use eq_client_core::{
    buffs::EffectWindow,
    hotbar::Binding,
    inventory::InventorySlot,
    money::{Coin, CoinPlace},
};

/// A button of the group window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum GroupButton {
    Invite,
    Follow,
    Disband,
    Decline,
}

impl GroupButton {
    /// What it does, as the Actions window's group buttons do: Invite
    /// invites the target, and Decline disbands, which with an invitation
    /// waiting declines it, as the installed string for an invitation says.
    pub(super) const fn binding(self) -> Binding {
        match self {
            Self::Invite => Binding::Invite,
            Self::Follow => Binding::Follow,
            Self::Disband | Self::Decline => Binding::Disband,
        }
    }

    /// The slash command it runs, from the one table its Actions window
    /// button and a hotbutton read.
    pub(super) fn command(self) -> &'static str {
        hotbar::command(self.binding()).unwrap_or_default()
    }

    /// Whether it answers an invitation, and so shows in the group window
    /// only while one waits.
    pub(super) const fn answers(self) -> bool {
        matches!(self, Self::Follow | Self::Decline)
    }
}

/// A button of the Raid window that runs a raid slash command.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum RaidButton {
    Invite,
    Accept,
    Decline,
}

impl RaidButton {
    /// The slash command it runs: Invite invites the target, as
    /// `/raidinvite` with no name does.
    pub(super) const fn command(self) -> &'static str {
        match self {
            Self::Invite => "/raidinvite",
            Self::Accept => "/raidaccept",
            Self::Decline => "/raiddecline",
        }
    }

    /// Whether it answers an invitation, and so shows only while one waits.
    pub(super) const fn answers(self) -> bool {
        matches!(self, Self::Accept | Self::Decline)
    }
}

/// What a skin's button does in the client.
#[derive(Clone, Copy)]
pub(super) enum Does {
    /// Opens and closes a window.
    Toggles(WindowId),
    /// Closes its own window.
    Closes,
    /// Hands what the give window holds over.
    Gives,
    /// Asks the banker to change the coins: the bank window's Change.
    ChangesCoins,
    /// Holds coins of one kind in a place, which a click picks up or puts
    /// down.
    Coins(CoinPlace, Coin),
    /// Shows the coins of one kind the other player put in the trade.
    Offered(Coin),
    /// Shows a bag's picture.
    BagIcon,
    /// Does what a hotbutton bound to it does, which a hold picks up: the
    /// Actions window's Melee Attack, Sit, Stand, Camp, Invite, Follow and
    /// Disband.
    Bound(Binding),
    /// A state-dependent main-page action in the Actions window.
    Main(super::actions_main::Button),
    /// Uses the ability it holds.
    Ability(crate::abilities::AbilityButton),
    Social(crate::socials::page::Control),
    SocialEdit(crate::socials::editor::Control),
    /// Runs a game slash command, as the pet window's buttons do.
    Slash(&'static str),
    /// Invites, follows, disbands or declines, as the group window's buttons
    /// do.
    Group(GroupButton),
    /// Invites, accepts or declines, as the Raid window's buttons do.
    Raid(RaidButton),
    /// Does a Raid window button's work for the member chosen in it.
    RaidAction(crate::raid::RaidAction),
    RaidText(crate::raid::details::EditAction),
    /// Opens the shared accept/cancel picker for one Raid class swatch.
    RaidClass(u8),
    /// Queues the existing local roster export, without a game command.
    RaidDump,
    /// Find the selected living player through the current server.
    RaidFind,
    /// An explicit read-only search or local form action.
    Bazaar(crate::bazaar::Action),
    /// Something no server type offers yet, which the client has no command
    /// for: drawn under the veil of what the session does not offer.
    Unoffered(eq_client_core::Capability),
    /// Shows the pet's buff in this slot.
    PetBuff(usize),
    /// Shows the player's buff on this button of an effects window.
    Buff(EffectWindow, u32),
    /// Turns an option on or off, and shows which.
    Option(eq_client_core::options::Toggle),
    /// A reported server corpse auto-consent option.
    AutoConsent(eq_client_core::corpses::ConsentAudience),
    /// The Map preference for outlining tracked names.
    OutlineTracked,
    ResetColors,
    ChangeColor,
    ChatColor(u8),
    ReloadKeys,
    SkinBrowser(crate::skin::browser::Action),
    ScreenMode(bool),
    AcceptFont,
    /// Steps the mode of one kind of server filter, on this client's
    /// Filters page.
    Filter(eq_client_core::filters::FilterCategory),
    /// Practices the skill chosen in the Training window.
    Trains,
    /// Trains the selected received alternate advancement rank.
    TrainAa,
    /// Follows the spawn chosen in the track window.
    Tracks,
    /// Inserts received corpse item links into the active chat editor.
    LinkLoot,
    /// Stops tracking and closes the track window: its Cancel.
    StopsTracking,
    /// Answers the confirmation dialog's question: Yes (true) or No.
    Answers(bool),
    /// Dismisses the confirmation dialog's notice: its Ok.
    Acknowledges,
    /// A button of the bug report or feedback window.
    Report(crate::report_windows::ReportButton),
    Contact(crate::contacts::window::Action),
    /// Turns a book's pages forward (true) or back.
    TurnsPage(bool),
    /// Combines what the tradeskill container in this pack slot holds.
    Combines(InventorySlot),
    /// Zooms, pans or toggles the map, or edits its labels.
    Maps(crate::map::MapButton),
    /// A control of the map's label dialog.
    MapLabel(crate::map::LabelControl),
    /// A preset, the swatch or Accept of the colour picker.
    PicksColor(crate::map::PickerControl),
    /// A button of the Alarm window.
    Alarm(crate::alarm::Control),
    /// The Story window's "automatically display" box.
    Story,
    /// A button of the Help window's Quick Help page.
    Help(crate::help::Control),
    /// A button of the Tip of the Day window.
    Tips(crate::tips::Control),
    /// A button of the Music Player window.
    MusicPlayer(crate::music_player::Control),
    /// The file window's Up, OK and Cancel.
    FileWindow(crate::file_window::Control),
    /// Uses the action bound to this slot of the action bar, and shows it.
    HotButton(usize),
    /// Selects the next (true) or previous page of the first hotbar.
    HotbarPage(bool),
    /// Does this to the quantity window's amount, as Accept takes it.
    Picks(crate::inventory::SplitAction),
    /// Explicit cursor-item destruction through the inventory confirmation.
    Destroys,
    /// Does this to the loot open on a corpse or the merchant open, as the
    /// loot window's Done ends the loot and the merchant window's Buy buys.
    Trades(crate::trade::Action),
    /// Shows the item chosen in the merchant window.
    Chosen,
    /// Shows the picture of the item the item display shows.
    ItemIcon,
    /// Shows the spell in this place on the spellbook's open pages, which a
    /// click picks up or scribes into.
    BookPlace(u8),
    /// Turns the spellbook's pages forward (true) or back.
    TurnsSpellbook(bool),
    /// Shows the character in this slot of the character list, which a
    /// click chooses.
    CharacterSlot(u8),
    /// Enters the world with the chosen character.
    EntersWorld,
    /// Opens the ordinary named character-deletion confirmation.
    DeletesCharacter,
    /// Leaves the game, from the character list.
    Quits,
    /// Nothing yet: drawn greyed out, as the client's own windows show what
    /// it or the server lacks.
    Nothing,
}

impl Does {
    /// Whether the window sets this button's picture itself, so the skin's
    /// decal, a still picture or a grid, is never drawn under it: the
    /// program writes its own picture over the button's `NormalDecal`, or
    /// clears it (program read R29 (e): the buff windows at 0x4e955b, pet
    /// buffs 0x542620, the merchant's chosen item 0x537fce and cleared at
    /// 0x537c13 and 0x537b4c, the spellbook's places 0x558521, the item
    /// display's icon 0x4f8cbc and the bag's icon 0x4fc9a4). The potion
    /// belt (0x548b9d) and bandolier (0x4dbbc0) do too; this client has
    /// neither yet.
    pub(super) const fn sets_picture(self) -> bool {
        matches!(
            self,
            Self::PetBuff(_)
                | Self::Buff(..)
                | Self::Chosen
                | Self::ItemIcon
                | Self::BookPlace(_)
                | Self::BagIcon
        )
    }
}

/// What a loot or merchant window's button does: the loot window's Done
/// ends the loot, and the merchant window's Buy and Sell act on what it has
/// chosen. Link All composes item links from received loot.
pub(super) fn trading_button(id: &str, owner: WindowId) -> Option<Does> {
    use crate::trade::Action;
    Some(match (owner, id) {
        (WindowId::Loot, "BroadcastButton") => Does::LinkLoot,
        (WindowId::Loot, "DoneButton") => Does::Trades(Action::EndLoot),
        (WindowId::Merchant, "MW_Buy_Button") => Does::Trades(Action::BuyChosen),
        (WindowId::Merchant, "MW_Sell_Button") => Does::Trades(Action::SellChosen),
        (WindowId::Merchant, "MW_Done_Button" | "DoneButton") => Does::Trades(Action::EndShop),
        (WindowId::Merchant, "MW_SelectedItem") => Does::Chosen,
        (WindowId::Loot | WindowId::Merchant, _) => Does::Nothing,
        _ => return None,
    })
}

/// What a window's Done button, or the give or trade window's Cancel, does:
/// it closes the window, even one whose other buttons do nothing yet. The
/// track window's Cancel also stops tracking, as `/stoptracking` does: the
/// window's constructor (0x5663a4) binds `DoneButton` to that routine
/// (0x566312).
fn closing_button(id: &str, owner: WindowId) -> Option<Does> {
    match id {
        "DoneButton" if owner == WindowId::Tracking => Some(Does::StopsTracking),
        "DoneButton" | "GVW_Cancel_Button" | "TRDW_Cancel_Button" => Some(Does::Closes),
        _ => None,
    }
}

/// The inventory's Destroy, and the bug report and feedback windows'
/// buttons.
fn window_button(id: &str, owner: WindowId) -> Option<Does> {
    if owner == WindowId::Inventory {
        match id {
            "IW_Destroy" => return Some(Does::Destroys),
            "IW_AltAdvBtn" => return Some(Does::Toggles(WindowId::AlternateAdvancement)),
            _ => {}
        }
    }
    if owner == WindowId::Friends {
        return crate::contacts::window::Action::named(id).map(Does::Contact);
    }
    crate::report_windows::ReportButton::of(id, owner).map(Does::Report)
}

/// The social editor's controls, and the Actions window's Socials page.
fn social_button(id: &str, owner: WindowId) -> Option<Does> {
    match owner {
        WindowId::SocialEdit => crate::socials::editor::Control::of(id).map(Does::SocialEdit),
        WindowId::ActionsWindow => crate::socials::page::Control::of(id).map(Does::Social),
        _ => None,
    }
}

/// The map's, its toolbar's, the label dialog's and the colour picker's
/// buttons, and the Alarm window's. The toolbar's line tools, Auto Map and clearing buttons are not
/// built yet: drawn greyed.
fn map_button(id: &str, owner: WindowId) -> Option<Does> {
    Some(match owner {
        WindowId::Map | WindowId::MapToolbar => {
            crate::map::button_for_screen(id).map_or(Does::Nothing, Does::Maps)
        }
        WindowId::ColorPicker => {
            crate::map::PickerControl::of(id).map_or(Does::Nothing, Does::PicksColor)
        }
        WindowId::EditLabel => {
            crate::map::LabelControl::of(id).map_or(Does::Nothing, Does::MapLabel)
        }
        WindowId::Alarm => crate::alarm::Control::of(id).map_or(Does::Nothing, Does::Alarm),
        WindowId::Story if id == "AutomaticButton" => Does::Story,
        WindowId::Help => crate::help::Control::of(id).map_or(Does::Nothing, Does::Help),
        WindowId::Tips => crate::tips::Control::of(id).map_or(Does::Nothing, Does::Tips),
        WindowId::MusicPlayer => {
            crate::music_player::Control::of(id).map_or(Does::Nothing, Does::MusicPlayer)
        }
        WindowId::FileSelection => {
            crate::file_window::Control::of(id).map_or(Does::Nothing, Does::FileWindow)
        }
        _ => return None,
    })
}

/// What the client does with a skin's button; None for one it leaves out.
pub(super) fn does(id: &str, owner: WindowId) -> Option<Does> {
    if owner == WindowId::BazaarSearch {
        return Some(if id == "BZR_DoneButton" {
            Does::Closes
        } else {
            crate::bazaar::Action::named(id).map_or(Does::Nothing, Does::Bazaar)
        });
    }
    if owner == WindowId::RaidOptions
        && let Some(index) = crate::raid::colors::swatch(id)
    {
        return Some(Does::RaidClass(index));
    }
    if owner == WindowId::AlternateAdvancement {
        return Some(match id {
            "TrainButton" => Does::TrainAa,
            "DoneButton" => Does::Closes,
            _ => Does::Nothing,
        });
    }
    if let Some((place, coin)) = coin_box(id) {
        return Some(Does::Coins(place, coin));
    }
    if let Some(coin) = their_coin_box(id) {
        return Some(Does::Offered(coin));
    }
    if let Some(does) = social_button(id, owner) {
        return Some(does);
    }
    if let Some(button) = ability_button(id) {
        return Some(Does::Ability(button));
    }
    if let Some(does) = trading_button(id, owner) {
        return Some(does);
    }
    if let Some(does) = window_button(id, owner) {
        return Some(does);
    }
    if owner == WindowId::Item {
        return Some(if id == "IconButton" {
            Does::ItemIcon
        } else {
            Does::Nothing
        });
    }
    if let Some(does) = closing_button(id, owner) {
        return Some(does);
    }
    if has_own_buttons(owner) {
        return own_button(id, owner);
    }
    // An effects window's buttons, `Buff0` on, are its slots in order.
    if let Some(window) = effect_window(owner) {
        return Some(
            id.strip_prefix("Buff")
                .and_then(|button| button.parse().ok())
                .map_or(Does::Nothing, |button| Does::Buff(window, button)),
        );
    }
    if owner == WindowId::Training && id == "TrainButton" {
        return Some(Does::Trains);
    }
    if let Some(does) = map_button(id, owner) {
        return Some(does);
    }
    // The first hotbar's ten buttons and page arrows share ordinary behavior.
    if owner == WindowId::Actions {
        return Some(match id {
            "HB_PageLeftButton" => Does::HotbarPage(false),
            "HB_PageRightButton" => Does::HotbarPage(true),
            _ => hot_button(id).map_or(Does::Nothing, Does::HotButton),
        });
    }
    if let Some(button) = dialog_button(owner, id) {
        return Some(button);
    }
    if owner == WindowId::Quantity {
        return Some(match id {
            "QTYW_Accept_Button" => Does::Picks(crate::inventory::SplitAction::Confirm),
            _ => Does::Nothing,
        });
    }
    // Yes and No answer a question; Ok shows alone for a notice
    // ([`crate::confirm::faces`]).
    if owner == WindowId::Confirmation {
        return match id {
            "Yes_Button" => Some(Does::Answers(true)),
            "No_Button" => Some(Does::Answers(false)),
            "OK_Button" | "CD_OK_Button" => Some(Does::Acknowledges),
            _ => None,
        };
    }
    if owner == WindowId::Options {
        return Some(options_button(id));
    }
    common_button(id, owner)
}

fn common_button(id: &str, owner: WindowId) -> Option<Does> {
    Some(match id {
        "CSPW_SpellBook" => Does::Toggles(WindowId::Spellbook),
        "IW_Skills" => Does::Toggles(WindowId::Skills),
        "GVW_Give_Button" | "TRDW_Trade_Button" => Does::Gives,
        "ACP_MeleeAttackButton" => Does::Bound(Binding::Attack),
        "ACP_RangeAttackButton" => Does::Bound(Binding::RangedAttack),
        "AMP_SitButton" => Does::Bound(Binding::Sit),
        "AMP_StandButton" => Does::Bound(Binding::Stand),
        "AMP_CampButton" => Does::Bound(Binding::Camp),
        "AMP_InviteButton" => Does::Main(super::actions_main::Button::Invite),
        "AMP_FollowButton" => Does::Main(super::actions_main::Button::Follow),
        "AMP_DisbandButton" => Does::Main(super::actions_main::Button::Disband),
        "AMP_RunButton" => Does::Main(super::actions_main::Button::Pace { walking: false }),
        "AMP_WalkButton" => Does::Main(super::actions_main::Button::Pace { walking: true }),
        "AMP_FindButton" => Does::Main(super::actions_main::Button::Find),
        "AMP_EndFindButton" => Does::Main(super::actions_main::Button::EndFind),
        "Container_Icon" if matches!(owner, WindowId::Bag(_) | WindowId::WorldContainer) => {
            Does::BagIcon
        }
        // Shown only while the bag is a tradeskill container; see
        // `tradeskills::show`.
        "Container_Combine" => match owner {
            WindowId::Bag(bag) => Does::Combines(InventorySlot(bag)),
            WindowId::WorldContainer => {
                Does::Combines(eq_client_core::tradeskills::WORLD_CONTAINER)
            }
            _ => return None,
        },
        _ => Does::Nothing,
    })
}

fn dialog_button(owner: WindowId, id: &str) -> Option<Does> {
    Some(match (owner, id) {
        (WindowId::AdvancedDisplay, id) => option_checkbox(id).map_or(Does::Nothing, Does::Option),
        (WindowId::LoadSkin, "INIButton") => {
            Does::Option(eq_client_core::options::Toggle::KeepSkinLayout)
        }
        (WindowId::LoadSkin, "LoadButton") => {
            Does::SkinBrowser(crate::skin::browser::Action::Apply)
        }
        (WindowId::Book, "LeftButton") => Does::TurnsPage(false),
        (WindowId::Book, "RightButton") => Does::TurnsPage(true),
        (WindowId::Bank, "ChangeButton") => Does::ChangesCoins,
        _ => return None,
    })
}

/// What a button of the skin's spellbook does: its places show the open
/// pages' spells and its arrows turn the pages. Its Mem. This Page and
/// Meditate buttons, which the skin parks at a pixel's size, are left out.
pub(super) fn spellbook_button(id: &str) -> Option<Does> {
    Some(match id {
        "SBW_PageUp_Button" => Does::TurnsSpellbook(true),
        "SBW_PageDown_Button" => Does::TurnsSpellbook(false),
        "SBW_MemPage0_Button" | "SBW_MemPage1_Button" | "MeditateButton" => return None,
        _ => id
            .strip_prefix("SBW_Spell")
            .and_then(|place| place.parse::<u8>().ok())
            .filter(|place| usize::from(*place) < crate::spellbook::PLACES)
            .map_or(Does::Nothing, Does::BookPlace),
    })
}

/// Whether a window's buttons are its own (`own_button`): the pet window's,
/// the group and Raid windows', the spellbook's, the character list's, the
/// selector's and the track window's.
pub(super) const fn has_own_buttons(owner: WindowId) -> bool {
    matches!(
        owner,
        WindowId::PetInfo
            | WindowId::Group
            | WindowId::Raid
            | WindowId::Spellbook
            | WindowId::CharacterSelect
            | WindowId::Selector
            | WindowId::Tracking
    )
}

/// What a button does in a window whose buttons are its own; None for one
/// the client leaves out.
pub(super) fn own_button(id: &str, owner: WindowId) -> Option<Does> {
    match owner {
        WindowId::PetInfo => Some(pet_button(id)),
        WindowId::Group => group_button(id),
        WindowId::Raid => Some(raid_button(id)),
        WindowId::Spellbook => spellbook_button(id),
        WindowId::CharacterSelect => Some(character_button(id)),
        WindowId::Selector => Some(selector_button(id).map_or(Does::Nothing, Does::Toggles)),
        WindowId::Tracking => Some(match id {
            "TRW_TrackButton" => Does::Tracks,
            _ => crate::tracking::skin::filter_command(id).map_or(Does::Nothing, Does::Slash),
        }),
        _ => None,
    }
}

/// What a button of the skin's character list does: its eight character
/// buttons show the slots of the server's list in order, Enter World enters
/// with the chosen one and Quit leaves the game. Empty slots open creation.
/// Rotating characters, the tutorial, exploring and returning
/// home are not in this client yet.
pub(super) fn character_button(id: &str) -> Does {
    match id {
        "Enter_World_Button" => Does::EntersWorld,
        "Delete_Button" => Does::DeletesCharacter,
        "Quit_Button" => Does::Quits,
        _ => id
            .strip_prefix("Char")
            .and_then(|rest| rest.strip_suffix("_Button"))
            .and_then(|number| number.parse::<u8>().ok())
            .filter(|number| (1..=8).contains(number))
            .map_or(Does::Nothing, |number| Does::CharacterSlot(number - 1)),
    }
}

fn options_button(id: &str) -> Does {
    if let Some(kind) = super::colors::authored_kind(id) {
        return Does::ChatColor(kind);
    }
    match id {
        "ODP_SetWindowedButton" => Does::ScreenMode(false),
        "ODP_AdvancedButton" => Does::Toggles(WindowId::AdvancedDisplay),
        "OGP_ChangeFont" => Does::AcceptFont,
        "ODP_SetFullscreenButton" => Does::ScreenMode(true),
        "OGP_LoadSkinButton" => Does::SkinBrowser(crate::skin::browser::Action::Open),
        "OKP_DefaultKeysButton" => Does::ReloadKeys,
        "OGP_LootAutosplitCheckbox" => Does::Slash("/autosplit"),
        "OGP_AutoConsentGroupCheckbox" => {
            Does::AutoConsent(eq_client_core::corpses::ConsentAudience::Group)
        }
        "OGP_AutoConsentRaidCheckbox" => {
            Does::AutoConsent(eq_client_core::corpses::ConsentAudience::Raid)
        }
        "OGP_AutoConsentGuildCheckbox" => {
            Does::AutoConsent(eq_client_core::corpses::ConsentAudience::Guild)
        }
        "OGP_AnonymousCheckbox" => Does::Slash("/anonymous"),
        "OGP_RoleplayingCheckbox" => Does::Slash("/roleplay"),
        "OCP_UserColorDefault" | "UserColorDefault" => Does::ResetColors,
        "OCP_UserColorChange" | "UserColorChange" => Does::ChangeColor,
        super::qol::OUTLINE_TRACKED => Does::OutlineTracked,
        _ => super::filters::filter_button(id).map_or_else(
            || option_checkbox(id).map_or(Does::Nothing, Does::Option),
            Does::Filter,
        ),
    }
}

/// The action bar slot a Hot Button window button holds, from
/// `HB_Button1` to `HB_Button10`.
pub(super) fn hot_button(id: &str) -> Option<usize> {
    id.strip_prefix("HB_Button")?
        .parse::<usize>()
        .ok()
        .filter(|number| (1..=10).contains(number))
        .map(|number| number - 1)
}

/// The skin's Options window checkboxes for the official client's options
/// this client keeps, by screen ID.
const OPTION_CHECKBOXES: [(&str, eq_client_core::options::Toggle); 26] = {
    use eq_client_core::options::Toggle;
    [
        ("OGP_AllowAutoDuckCheckbox", Toggle::AutoDuck),
        ("OGP_LeftClickHelpText", Toggle::TargetClickHelp),
        ("OGP_AllowContextMenusCheckbox", Toggle::ContextMenus),
        ("OGP_UseTellWindowsCheckbox", Toggle::TellWindows),
        ("OGP_GuildInvitesCheckbox", Toggle::ReceiveGuildInvites),
        ("OGP_Autojoin", Toggle::JoinGeneralChannels),
        ("OGP_AANoConfirmCheckbox", Toggle::FastAaPurchase),
        (
            "OGP_AdvMerchantNoConfirmCheckbox",
            Toggle::FastAdventurePurchase,
        ),
        (
            "OGP_LeadershipNoConfirmCheckbox",
            Toggle::FastLeadershipPurchase,
        ),
        ("OGP_FastItemDestroyCheckbox", Toggle::FastItemDestroy),
        ("OGP_EnvSoundsCheckbox", Toggle::EnvironmentSounds),
        ("OGP_PetWindowPopupCheckbox", Toggle::PetWindowPopup),
        ("OGP_AllowAutoStandCheckbox", Toggle::AutoStand),
        ("ODP_ShowTargetRingCheckbox", Toggle::TargetRing),
        ("ODP_LevelOfDetailCheckbox", Toggle::LevelOfDetail),
        ("ADOW_ShadowsCheckbox", Toggle::SceneShadows),
        ("ADOW_AdvancedLightingCheckbox", Toggle::AdvancedLighting),
        ("ODP_ShowHelmCheckbox", Toggle::ShowHelm),
        ("ODP_PCNamesCheckbox", Toggle::PcNames),
        ("ODP_NPCNamesCheckbox", Toggle::NpcNames),
        ("OMP_InvertYAxisCheckbox", Toggle::InvertY),
        ("OMP_MouseHandedness", Toggle::RightHandedMouse),
        ("OMP_MouseWheelZoomCheckbox", Toggle::WheelZoom),
        (LOOK_SPRING_CHECKBOX, Toggle::LookSpring),
        (super::qol::LOOK_SPRING_FALLBACK, Toggle::LookSpring),
        ("EQC_SpellEffectsCheckbox", Toggle::SpellEffects),
    ]
};

/// The Mouse page's Look Spring checkbox, by its screen ID on the installed
/// skins' Options window; where a skin has none, this client adds its own
/// under Invert Y Axis, or on the quality-of-life page.
pub(super) const LOOK_SPRING_CHECKBOX: &str = "OMP_LookSpringCheckbox";

/// The option an Options window checkbox turns on and off: one of the
/// official client's options this client keeps, or a quality-of-life
/// setting.
pub(super) fn option_checkbox(id: &str) -> Option<eq_client_core::options::Toggle> {
    qol_checkbox(id)
        .map(eq_client_core::options::Toggle::Qol)
        .or_else(|| {
            OPTION_CHECKBOXES
                .iter()
                .find(|(checkbox, _)| *checkbox == id)
                .map(|(_, toggle)| *toggle)
        })
}

/// How the screen IDs of the quality-of-life page's checkboxes begin; each
/// ends with its fix's file name.
const QOL_CHECKBOX: &str = "EQC_QoL_";

/// The screen ID of a quality-of-life setting's checkbox.
pub(super) fn qol_checkbox_id(fix: eq_client_core::qol::Fix) -> String {
    format!("{QOL_CHECKBOX}{}", fix.key())
}

/// The quality-of-life setting a checkbox turns on and off.
pub(super) fn qol_checkbox(id: &str) -> Option<eq_client_core::qol::Fix> {
    eq_client_core::qol::Fix::from_key(id.strip_prefix(QOL_CHECKBOX)?)
}

/// The window an official selector button opens and closes, or hides and
/// shows again; those for windows this client does not have do nothing.
pub(super) fn selector_button(id: &str) -> Option<WindowId> {
    Some(match id {
        "SELW_ActionsToggleButton" => WindowId::ActionsWindow,
        "SELW_InventoryToggleButton" => WindowId::Inventory,
        "SELW_FriendsToggleButton" => WindowId::Friends,
        "SELW_OptionsToggleButton" => WindowId::Options,
        "SELW_BuffToggleButton" => WindowId::Effects,
        "SELW_MapToggleButton" => WindowId::Map,
        "SELW_GuildToggleButton" => WindowId::Guild,
        "SELW_CombatSkillsToggleButton" => WindowId::CombatAbilities,
        "SELW_StoryToggleButton" => WindowId::Story,
        "SELW_HelpToggleButton" => WindowId::Help,
        // Windows something else opens, which these hide and show again.
        "SELW_HotboxToggleButton" => WindowId::Actions,
        "SELW_CastSpellToggleButton" => WindowId::Spells,
        "SELW_PetInfoToggleButton" => WindowId::PetInfo,
        "SELW_SDBuffToggleButton" => WindowId::ShortEffects,
        _ => return None,
    })
}

/// The effects window a window is, if it is one.
pub(super) const fn effect_window(id: WindowId) -> Option<EffectWindow> {
    match id {
        WindowId::Effects => Some(EffectWindow::Long),
        WindowId::ShortEffects => Some(EffectWindow::Short),
        _ => None,
    }
}

/// The buff whose name a label of an effects window shows, by the label's
/// number (`EQType`): 500 on for the long window's buttons and 600 on for
/// the short one's, as the skins that name their buffs number them. Other
/// windows' labels keep their own numbering.
pub(super) const fn effect_label(kind: u32) -> Option<(EffectWindow, u32)> {
    match kind {
        500..=599 => Some((EffectWindow::Long, kind - 500)),
        600..=699 => Some((EffectWindow::Short, kind - 600)),
        _ => None,
    }
}

/// The buff a label names, if its window is an effects window.
pub(super) fn buff_label(owner: WindowId, eq_type: Option<u32>) -> Option<(EffectWindow, u32)> {
    effect_window(owner).and(eq_type).and_then(effect_label)
}

/// Whether a pet command's button shows only while the pet sits (Stand) or
/// while it does not (Sit); the skin keeps the two in one place.
pub(super) fn pet_posture_button(command: &str) -> Option<bool> {
    match command {
        "/pet stand up" => Some(true),
        "/pet sit down" => Some(false),
        _ => None,
    }
}

/// The Pet Info window's buttons: each command as `/pet` gives it, and the
/// pet's buff slots.
pub(super) fn pet_button(id: &str) -> Does {
    if let Some(slot) = id
        .strip_prefix("PetBuff")
        .and_then(|slot| slot.parse().ok())
    {
        return Does::PetBuff(slot);
    }
    eq_client_core::pet::BUTTONS
        .iter()
        .find(|(button, _)| *button == id)
        .map_or(Does::Nothing, |(_, command)| Does::Slash(command))
}

/// The group window's buttons. The skin parks Looking For Group at a
/// pixel's size.
pub(super) fn group_button(id: &str) -> Option<Does> {
    Some(Does::Group(match id {
        "InviteButton" => GroupButton::Invite,
        "FollowButton" => GroupButton::Follow,
        "DisbandButton" => GroupButton::Disband,
        "DeclineButton" => GroupButton::Decline,
        "LFGButton" => return None,
        _ => return Some(Does::Nothing),
    }))
}

/// The Raid window's buttons: Invite, Accept and Decline run the raid slash
/// commands; Disband, Lock and Unlock, the twelve group buttons, No Group
/// and Make Leader act for the member chosen. Taking a group leader's mark
/// is offered by no server type. Loot, options and text controls use the
/// native leader/selection paths. Dump uses the existing local roster writer;
/// Assist and Mark depend on received effective raid ranks.
pub(super) fn raid_button(id: &str) -> Does {
    use crate::raid::RaidAction;
    use eq_client_core::raid::delegation::Role;
    match id {
        "RAID_MainAssistButton" => Does::RaidAction(RaidAction::Delegate(Role::MainAssist)),
        "RAID_MarkNPCButton" => Does::RaidAction(RaidAction::Delegate(Role::MarkNpc)),
        "RAID_InviteButton" => Does::Raid(RaidButton::Invite),
        "RAID_AcceptButton" => Does::Raid(RaidButton::Accept),
        "RAID_DeclineButton" => Does::Raid(RaidButton::Decline),
        "RAID_DisbandButton" => Does::RaidAction(RaidAction::Disband),
        "RAID_LockButton" => Does::RaidAction(RaidAction::Lock(true)),
        "RAID_UnlockButton" => Does::RaidAction(RaidAction::Lock(false)),
        "RAID_NoGroupButton" => Does::RaidAction(RaidAction::Move(None)),
        "RAID_MakeLeaderButton" => Does::RaidAction(RaidAction::MakeLeader),
        "RAID_AddLooterButton" => Does::RaidAction(RaidAction::Looter(true)),
        "RAID_RemoveLooterButton" => Does::RaidAction(RaidAction::Looter(false)),
        "RAID_OptionsButton" => Does::Toggles(WindowId::RaidOptions),
        "RAID_FindPCButton" => Does::RaidFind,
        "RAID_DumpButton" => Does::RaidDump,
        "RAID_UpdateMOTDButton" | "UpdateMOTDButton" => {
            Does::RaidText(crate::raid::details::EditAction::Motd)
        }
        "RAID_NoteUpdateButton" | "NoteUpdateButton" => {
            Does::RaidText(crate::raid::details::EditAction::Note)
        }
        "RAID_RemoveLeaderButton" => Does::Unoffered(eq_client_core::Capability::RaidGroupLeaders),
        _ => raid_group(id).map_or(Does::Nothing, |group| {
            Does::RaidAction(RaidAction::Move(Some(group)))
        }),
    }
}

/// The raid group a Raid window group button moves into, from 0: its
/// `RAID_Group1Button` to `RAID_Group12Button`.
pub(super) fn raid_group(id: &str) -> Option<u8> {
    id.strip_prefix("RAID_Group")?
        .strip_suffix("Button")?
        .parse::<u8>()
        .ok()
        .filter(|number| (1..=12).contains(number))
        .map(|number| number - 1)
}

/// The Actions window's ability buttons: the Combat page's first to fourth
/// and the Abilities page's first to sixth.
pub(super) fn ability_button(id: &str) -> Option<crate::abilities::AbilityButton> {
    use crate::abilities::{AbilityButton, Page};
    const PLACES: [&str; 6] = ["First", "Second", "Third", "Fourth", "Fifth", "Sixth"];
    let (page, rest) = match id.strip_prefix("ACP_") {
        Some(rest) => (Page::Combat, rest),
        None => (Page::Abilities, id.strip_prefix("AAP_")?),
    };
    let place = rest.strip_suffix("AbilityButton")?;
    let index = PLACES.iter().position(|name| *name == place)?;
    Some(AbilityButton { page, index })
}

/// The place and kind a skin's coin box holds, by its name: the purse's
/// (`IW_Money0` platinum to `IW_Money3` copper), the bank's and the give
/// window's.
pub(super) fn coin_box(id: &str) -> Option<(CoinPlace, Coin)> {
    let (place, index) = [
        ("IW_Money", CoinPlace::Purse),
        ("BW_Money", CoinPlace::Bank),
        ("GVW_MyMoney", CoinPlace::Trade),
        ("TRDW_MyMoney", CoinPlace::Trade),
    ]
    .into_iter()
    .find_map(|(prefix, place)| Some((place, id.strip_prefix(prefix)?)))?;
    let coin = *Coin::ALL.get(index.parse::<usize>().ok()?)?;
    Some((place, coin))
}

/// The coin a trade window's box for the other player's coins shows,
/// numbered platinum to copper as the player's own.
pub(super) fn their_coin_box(id: &str) -> Option<Coin> {
    let index = id.strip_prefix("TRDW_HisMoney")?.parse::<usize>().ok()?;
    Coin::ALL.get(index).copied()
}
