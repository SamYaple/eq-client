//! Windows drawn from the installed skin's definitions: the player, target
//! and spell windows, and the windows that hold items. Each keeps its place
//! in the window registry and its behaviour; the skin decides its size,
//! frame and pieces, and what each gauge and label shows follows the
//! official client's numbering. A skin without the window, or a viewer
//! without an installation, keeps the client's own chrome.
#[cfg(test)]
mod aa_tests;
mod extensions;
mod filters;
#[cfg(test)]
mod hotbar_drag_tests;
pub(crate) mod option_lists;
mod qol;
#[cfg(test)]
mod raid_window_tests;
mod tree;
#[cfg(test)]
use qol::pages as with_qol_page;
use tree::draw;
#[cfg(test)]
use tree::{augment_section, text_box};

mod presentation;
pub(crate) use presentation::target_name;
/// The skin's normal HP fill tint, restored after a negative-HP branch.
#[derive(Component)]
pub(crate) struct HpFillTint(Color);
pub(crate) use presentation::show;
#[cfg(test)]
use presentation::{fraction, gauge_text, raid_text, shown_now};

pub(crate) mod actions_main;
mod bindings;
use bindings::{Does, buff_label, does, pet_posture_button};
#[cfg(test)]
use bindings::{GroupButton, RaidButton, effect_label, selector_button};
pub(crate) mod color_picker;
mod colors;
mod controls;
mod fit;
mod frame;
pub(crate) mod gem;
mod items;
#[cfg(test)]
pub(crate) use items::testing_loot_slot;
mod bazaar_fit;
#[cfg(test)]
mod bazaar_tests;
pub(crate) mod looks;
#[cfg(test)]
mod merchant_grid_tests;
#[cfg(test)]
mod outline_checkbox_tests;
mod perimeter;
mod reflow;
#[cfg(test)]
mod trade_accept_tests;
pub(crate) use reflow::update as reflow_layout;
mod pixel_edges;
pub(crate) fn register_border_pixels(app: &mut App) {
    pixel_edges::register(app);
    bazaar_fit::register(app);
}
#[cfg(test)]
mod perimeter_tests;
pub(crate) mod scrollbar;

pub(crate) use controls::{
    AmountBox, Choosing, DropDown, DropDownChoice, KeyFilter, Sets, SkinSlider, bazaar_combo,
    drop_downs, fill_lists, headings, light_choices, scroll_lists, show_amount, show_choices,
    show_sliders, slide, type_amount,
};

pub(crate) use items::{
    Closes, Content as SlotContent, TheirSlot, close, closes_here, contents, draw as draw_item,
    frames, loot, quantity, theirs, toggle_bag,
};

use super::{hud::hotbar, windows::WindowId};
use crate::theme::{self, Size};
use bevy::prelude::*;
use eq_client_assets::{
    sidl::{Align, Anchor, Anchors, ButtonLook, Element, Gauge, Label, Library, Piece, Screen},
    ui::Area,
};
#[cfg(test)]
use eq_client_core::hotbar::Binding;
use eq_client_core::{
    buffs::EffectWindow,
    inventory::InventorySlot,
    money::{Coin, CoinPlace},
    qol::Fix,
};
use std::collections::HashMap;

/// The skin's file for a window the client draws from the skin, and the
/// window's name in it.
fn source(id: WindowId) -> Option<(&'static str, &'static str)> {
    let file = match id {
        WindowId::Player => "EQUI_PlayerWindow.xml",
        WindowId::Target => "EQUI_TargetWindow.xml",
        WindowId::Spells => "EQUI_CastSpellWnd.xml",
        WindowId::Inventory => "EQUI_Inventory.xml",
        WindowId::Bank => "EQUI_BankWnd.xml",
        WindowId::Bag(_) | WindowId::WorldContainer => "EQUI_Container.xml",
        WindowId::Give => "EQUI_GiveWnd.xml",
        WindowId::Trade => "EQUI_TradeWnd.xml",
        WindowId::Loot => "EQUI_LootWnd.xml",
        WindowId::Merchant => "EQUI_MerchantWnd.xml",
        WindowId::Item => "EQUI_ItemDisplay.xml",
        WindowId::Quantity => "EQUI_QuantityWnd.xml",
        WindowId::Spellbook => "EQUI_SpellBookWnd.xml",
        WindowId::CharacterSelect => "EQUI_CharacterSelect.xml",
        WindowId::ActionsWindow => "EQUI_ActionsWindow.xml",
        WindowId::PetInfo => "EQUI_PetInfoWindow.xml",
        WindowId::Group => "EQUI_GroupWindow.xml",
        WindowId::Raid => "EQUI_RaidWindow.xml",
        WindowId::RaidOptions => "EQUI_RaidOptionsWindow.xml",
        WindowId::Guild => "EQUI_GuildManagementWnd.xml",
        WindowId::BazaarSearch => "EQUI_BazaarSearchWnd.xml",
        WindowId::Selector => "EQUI_SelectorWnd.xml",
        WindowId::CastBar => "EQUI_CastingWindow.xml",
        WindowId::Breath => "EQUI_BreathWindow.xml",
        WindowId::Effects => "EQUI_BuffWindow.xml",
        WindowId::ShortEffects => "EQUI_ShortDurationBuffWindow.xml",
        WindowId::Options => "EQUI_OptionsWindow.xml",
        WindowId::AdvancedDisplay => "EQUI_AdvancedDisplayOptionsWnd.xml",
        WindowId::AlternateAdvancement => "EQUI_AAWindow.xml",
        WindowId::Training => "EQUI_TrainWindow.xml",
        WindowId::Tracking => "EQUI_TrackingWnd.xml",
        WindowId::SkillSelect => "EQUI_SkillsSelectWindow.xml",
        WindowId::Skills => "EQUI_SkillsWindow.xml",
        WindowId::LoadSkin => "EQUI_LoadskinWnd.xml",
        WindowId::Confirmation => "EQUI_ConfirmationDialog.xml",
        WindowId::Note => "EQUI_NoteWindow.xml",
        WindowId::BugReport => "EQUI_BugReportWnd.xml",
        WindowId::Friends => "EQUI_FriendsWnd.xml",
        WindowId::Feedback => "EQUI_FeedbackWnd.xml",
        WindowId::SocialEdit => "EQUI_SocialEditWnd.xml",
        WindowId::Book => "EQUI_BookWindow.xml",
        WindowId::Compass => "EQUI_CompassWnd.xml",
        WindowId::Map => "EQUI_MapViewWnd.xml",
        WindowId::MapToolbar => "EQUI_MapToolbarWnd.xml",
        WindowId::EditLabel => "EQUI_EditLabelWnd.xml",
        WindowId::ColorPicker => "EQUI_ColorPickerWnd.xml",
        WindowId::Alarm => "EQUI_AlarmWnd.xml",
        WindowId::Story => "EQUI_StoryWnd.xml",
        WindowId::Help => "EQUI_TicketWindow.xml",
        WindowId::Tips => "EQUI_TipWnd.xml",
        WindowId::PlayerNotes => "EQUI_PlayerNotesWindow.xml",
        WindowId::MusicPlayer => "EQUI_MusicPlayerWnd.xml",
        WindowId::FileSelection => "EQUI_FileSelectionWnd.xml",
        WindowId::Actions => "EQUI_HotButtonWnd.xml",
        WindowId::Chat | WindowId::ChatGroup(_) => "EQUI_ChatWindow.xml",
        WindowId::Status
        | WindowId::Scripts
        | WindowId::Runbook
        | WindowId::CombatAbilities
        | WindowId::AdventureMerchant
        | WindowId::Leadership
        | WindowId::ServerDialog
        | WindowId::PlayerInspection => return None,
    };
    Some((file, id.official()?))
}

/// What a piece of a skinned window shows, in the official client's
/// numbering (`EQType`).
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Shows {
    /// A gauge's fill, as wide as its fraction.
    Fill(u32),
    /// The Music Player's song timer's fill (`SongTimer`): how far the
    /// current song has played ([`crate::music_player`]).
    SongTime,
    /// A gauge's progress within the current fifth.
    LinesFill(u32),
    /// A gauge's text.
    GaugeText(u32),
    /// A label's text.
    Label(u32),
    /// The custom skin's reported experience percentage.
    ExperiencePercent,
    /// The box that shows the player is attacking.
    Attacking,
    /// The coins of one kind in a place: the purse, the bank or the give
    /// or trade window.
    Coins(CoinPlace, Coin),
    /// The coins of one kind the other player put in the trade.
    Offered(Coin),
    /// The banker the bank is open at.
    Banker,
    /// The character the give or trade window is with, lit once they click
    /// Trade.
    Partner,
    /// The player in the trade window, lit once they click Trade.
    Trader,
    /// The pet window's Sit button (false) or its Stand button (true): the
    /// skin keeps one under the other, and the one that does something
    /// shows.
    WhilePetSits(bool),
    /// The Actions window shows Stand while seated and Sit otherwise.
    WhilePlayerSits(bool),
    /// A pet buff slot, shown only while it holds a buff: the skin stacks
    /// slots 15 to 29 over slots 0 to 14, so an empty slot would hide the
    /// buff under it.
    PetBuff(usize),
    /// A button of an effects window, shown only while its slot holds a
    /// buff, as the official client leaves an empty slot blank.
    Buff(EffectWindow, u32),
    /// The name of the buff on this button of an effects window.
    BuffName(EffectWindow, u32),
    /// The name of the spell memorized in this gem, counted from 0.
    GemName(u8),
    /// The player's practice points, which the Training window counts.
    PracticePoints,
    /// The name of the corpse the loot window is open on.
    Corpse,
    /// The name of the merchant the merchant window is open at.
    Merchant,
    /// The name of the item chosen in the merchant window.
    ChosenName,
    /// The price the merchant asks for the ware chosen in its window.
    ChosenPrice,
    /// The merchant window's Sell button (true) or its Buy button: the skin
    /// keeps one over the other, and the one for what is chosen shows.
    WhileSelling(bool),
    /// The name of the spell in this place on the spellbook's open pages.
    BookName(u8),
    /// The number of the spellbook's right page (true) or its left.
    BookPage(bool),
    /// The player's pet's gauge, shown only while they have a pet in view,
    /// as a group member's pet's is (inferred): the skins lay it over the
    /// player's own gauges.
    Pet,
    /// A group member's gauge, shown only while their place in the group
    /// window, counted from 0, holds a member.
    Member(usize),
    /// A group member's pet's gauge, shown only while the member in this
    /// place has a pet in view.
    MemberPet(usize),
    /// The sign after a group member's health, said only while their health
    /// shows.
    MemberPercent(usize),
    /// The group window's Follow and Decline buttons (true) or its Invite
    /// and Disband: the skin keeps each pair in the other's places, and the
    /// one for whether an invitation waits shows.
    WhileInvited(bool),
    /// The Raid window's Accept and Decline buttons (true) or its Invite and
    /// Disband, kept in the same places: the one for whether a raid
    /// invitation waits shows.
    WhileRaidInvited(bool),
    /// The Raid window's Unlock button (true) or its Lock, kept in one
    /// place: the one for whether the raid is locked shows.
    WhileRaidLocked(bool),
    /// How many are in the player's raid.
    RaidCount,
    /// The average level in the player's raid.
    RaidLevel,
}

/// What a skinned window is drawn for: the window, and the paperdoll's
/// picture for the inventory's figure.
#[derive(Clone, Copy)]
struct Context<'a> {
    id: WindowId,
    paperdoll: Option<&'a super::paperdoll::PaperdollImage>,
    /// How many tab boxes the pieces lie in: a tab box on a page has its
    /// own tabs and its own page shown.
    depth: u8,
    /// The skin's frame for tabs the client draws that the window's file
    /// defines none of, as the chat's.
    tab_frame: Option<&'a eq_client_assets::sidl::FrameLook>,
}

/// A skin as read from one installation's folder.
type SkinKey = (std::path::PathBuf, String);

/// The skin's windows as read, by installation folder, skin and screen:
/// read once, whatever rebuilds the frames they are drawn in.
#[derive(Resource, Default)]
#[allow(clippy::struct_field_names)] // The screen cache is distinct from libraries and defaults.
pub(crate) struct Screens {
    libraries: HashMap<SkinKey, Option<Library>>,
    screens: HashMap<(SkinKey, &'static str), Option<Screen>>,
    defaults:
        HashMap<std::path::PathBuf, Option<std::sync::Arc<eq_client_assets::ui::WindowDefaults>>>,
}

impl Screens {
    fn defaults(
        &mut self,
        settings: &crate::ViewerSettings,
    ) -> Option<std::sync::Arc<eq_client_assets::ui::WindowDefaults>> {
        let directory = settings.0.eq_directory.as_ref()?;
        self.defaults
            .entry(directory.clone())
            .or_insert_with(|| {
                settings
                    .0
                    .official_settings()?
                    .window_defaults()
                    .map(std::sync::Arc::new)
            })
            .clone()
    }

    /// A window as this skin defines it, if it does.
    fn get(&mut self, directory: &std::path::Path, skin: &str, id: WindowId) -> Option<&Screen> {
        let (file, name) = source(id)?;
        self.screen(directory, skin, (file, name))
    }

    /// Whether this skin defines a window, before its frame is ever drawn.
    pub(crate) fn defines(
        &mut self,
        directory: &std::path::Path,
        skin: &str,
        id: WindowId,
    ) -> bool {
        self.get(directory, skin, id).is_some()
    }

    /// A screen of this skin's file, if the file defines it: a window's, or
    /// one that is no window, as the cursor's attachment.
    pub(crate) fn screen(
        &mut self,
        directory: &std::path::Path,
        skin: &str,
        (file, name): (&str, &'static str),
    ) -> Option<&Screen> {
        let library = Self::library(&mut self.libraries, directory, skin);
        self.screens
            .entry(((directory.to_owned(), skin.to_owned()), name))
            .or_insert_with(|| {
                library?
                    .window(directory, skin, file, name)
                    .inspect_err(|error| warn!("Skin {skin} draws no {name}: {error}"))
                    .ok()
            })
            .as_ref()
    }

    /// One of the skin's pictures by its animation's name.
    fn piece(&mut self, directory: &std::path::Path, skin: &str, name: &str) -> Option<Piece> {
        Self::library(&mut self.libraries, directory, skin)?.named_piece(name)
    }

    /// The skin's animations and templates, read once.
    fn library<'a>(
        libraries: &'a mut HashMap<SkinKey, Option<Library>>,
        directory: &std::path::Path,
        skin: &str,
    ) -> Option<&'a Library> {
        libraries
            .entry((directory.to_owned(), skin.to_owned()))
            .or_insert_with(|| {
                Library::read(directory, skin)
                    .inspect_err(|error| warn!("UI skin {skin} unreadable: {error}"))
                    .ok()
            })
            .as_ref()
    }
}

/// The skin's file and screen for what rides the cursor.
const CURSOR_ATTACHMENT: (&str, &str) = ("EQUI_CursorAttachment.xml", "CursorAttachment");

/// What the skin draws for what rides the cursor (`EQUI_CursorAttachment.xml`);
/// none where it draws none, as without an installation, so the client's own
/// shows.
#[derive(Resource, Default)]
pub(crate) struct CursorLook(pub(crate) Option<CursorPlace>);

/// The skin's cursor attachment: a box that follows the pointer, where the
/// item's picture sits in it, and the skin's pictures of coins.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct CursorPlace {
    /// The box's size.
    pub(crate) size: Vec2,
    /// Where the picture sits in the box.
    pub(crate) icon: Area,
    /// Each kind of coin's picture, as the purse shows it: platinum, gold,
    /// silver and copper.
    pub(crate) coins: [Option<Piece>; 4],
}

impl CursorPlace {
    /// The skin's picture of a kind of coin.
    pub(crate) const fn coin(&self, coin: Coin) -> Option<&Piece> {
        self.coins[coin_index(coin)].as_ref()
    }
}

/// A kind of coin's place in the order of their pictures' names.
const fn coin_index(coin: Coin) -> usize {
    match coin {
        Coin::Platinum => 0,
        Coin::Gold => 1,
        Coin::Silver => 2,
        Coin::Copper => 3,
    }
}

/// The skin's names for its pictures of each kind of coin, in that order.
const COIN_PICTURES: [&str; 4] = [
    "A_PlatinumCoin",
    "A_GoldCoin",
    "A_SilverCoin",
    "A_CopperCoin",
];

/// The cursor attachment in a screen: its size and where its first picture
/// (`CA_Anim`) sits, which the official client fills with what rides the
/// cursor (inferred: the skin's sample there is a buff icon).
fn cursor_place(screen: &Screen, coins: [Option<Piece>; 4]) -> Option<CursorPlace> {
    let icon = screen
        .pieces
        .iter()
        .find_map(|(name, element)| match element {
            Element::Image { area, .. } if name == "CA_Anim" => Some(*area),
            _ => None,
        })?;
    Some(CursorPlace {
        size: Vec2::new(screen.area.width, screen.area.height),
        icon,
        coins,
    })
}

/// Reads the skin's cursor attachment again when the skin changes.
#[allow(clippy::needless_pass_by_value)] // Bevy system parameters are value wrappers.
pub(crate) fn cursor_look(
    skin: Res<super::skin::UiSkin>,
    settings: Res<super::ViewerSettings>,
    mut screens: ResMut<Screens>,
    mut look: ResMut<CursorLook>,
) {
    if !skin.is_changed() {
        return;
    }
    let Some(directory) = settings.0.eq_directory.as_deref() else {
        return;
    };
    let coins = COIN_PICTURES.map(|name| screens.piece(directory, &skin.0, name));
    let place = screens
        .screen(directory, &skin.0, CURSOR_ATTACHMENT)
        .and_then(|screen| cursor_place(screen, coins));
    if look.0 != place {
        look.0 = place;
    }
}

/// The skin a frame is drawn in, and how many places the container it
/// shows has, where its window fits its container ([`fit`]).
#[derive(Component)]
pub(crate) struct Drawn(String, Option<u8>);

/// Help's service-page mode when drawn; other windows have no such mode.
#[derive(Component)]
pub(crate) struct TicketMode(Option<bool>);

/// The windows drawn from the skin.
#[derive(Resource, Default)]
pub(crate) struct Skinned(std::collections::BTreeSet<WindowId>);

impl Skinned {
    /// Whether this window is drawn from the skin.
    pub(crate) fn has(&self, id: WindowId) -> bool {
        self.0.contains(&id)
    }

    /// These windows drawn from the skin, for a test.
    #[cfg(test)]
    pub(crate) fn of(ids: &[WindowId]) -> Self {
        Self(ids.iter().copied().collect())
    }
}

/// A skin's button by what its window's file calls it (`ScreenID`), as a
/// script names it.
#[derive(Component)]
pub(crate) struct SkinId {
    pub(crate) window: WindowId,
    pub(crate) id: String,
}

/// A button drawn from the skin, with its piece for each state.
#[derive(Component, Clone)]
pub(crate) struct SkinButton(pub(crate) ButtonLook);

/// A box on a skinned window's title bar: its close box, or its minimize box.
#[derive(Component, Clone, Copy)]
pub(crate) struct TitleBox {
    pub(crate) window: WindowId,
    pub(crate) close: bool,
}

/// A skin button that cannot be used right now, drawn in its disabled look,
/// as Combine is while a combine waits for the server.
#[derive(Component)]
pub(crate) struct Greyed;

/// What a skin's control this client does not have yet carries, over the
/// skin's disabled look: the same reason on hover in every window. It is a
/// button that does nothing, so a press on it stays there rather than
/// dragging its window.
fn missing() -> (crate::outbox::Needs, Button) {
    (crate::outbox::Needs::Missing, Button)
}

/// Window frames, with what the skin changes on them and the skin they are
/// drawn in.
type Frames<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static WindowId,
        &'static mut Node,
        &'static mut BackgroundColor,
        &'static mut BorderColor,
        Option<&'static Drawn>,
        &'static mut super::windows::Frame,
        Option<&'static TicketMode>,
    ),
    Without<crate::map::FallbackMap>,
>;

/// The skin a window is drawn from: the player's, or the default skin where
/// the player's sizes the window to nothing and the player asks to see the
/// windows their skin hides.
fn drawn_from(
    screens: &mut Screens,
    directory: &std::path::Path,
    (skin, id): (&str, WindowId),
    hidden_too: bool,
) -> String {
    let default = eq_client_assets::ui::DEFAULT_SKIN;
    let hidden = hidden_too
        && skin != default
        && screens
            .get(directory, skin, id)
            .is_some_and(|screen| screen.area.width <= 0.0 || screen.area.height <= 0.0);
    if hidden { default } else { skin }.to_owned()
}

/// Draws each skinned window from the skin: a frame just built, or one
/// drawn in another skin, is drawn again. A window the skin sizes to
/// nothing is drawn as the default skin draws it while the player asks for
/// such windows ([`eq_client_core::qol::Fix::HiddenWindows`]).
#[allow(clippy::needless_pass_by_value)] // Bevy system parameters are value wrappers.
pub(crate) fn apply(
    mut commands: Commands,
    (skin, options): (Res<super::skin::UiSkin>, Res<super::options::OptionsState>),
    (settings, windows): (
        Res<super::ViewerSettings>,
        Query<&Window, With<bevy::window::PrimaryWindow>>,
    ),
    mut screens: ResMut<Screens>,
    mut frames: Frames,
    mut art: crate::sheets::Art,
    (paperdoll, mut skinned, online): (
        Option<Res<super::paperdoll::PaperdollImage>>,
        ResMut<Skinned>,
        Option<Res<crate::online::OnlineState>>,
    ),
) {
    let Some(directory) = settings.0.eq_directory.as_deref() else {
        return;
    };
    let defaults = screens.defaults(&settings);
    let viewport = DefaultViewports::new(windows.single().ok(), &options);
    let hidden_too = options.options.qol.on(Fix::HiddenWindows);
    for (frame, id, mut node, mut background, mut border, drawn, mut state, mode) in &mut frames {
        let from = drawn_from(
            &mut screens,
            directory,
            (&skin.0, *id),
            hidden_too || *id == WindowId::Map || id.is_chat(),
        );
        let places = online
            .as_deref()
            .and_then(|online| fit::places(online.world(), *id));
        let ticket_mode = crate::help::frame_mode(*id, online.as_deref());
        if drawn.is_some_and(|drawn| drawn.0 == from && drawn.1 == places)
            && mode.and_then(|mode| mode.0) == ticket_mode
        {
            continue;
        }
        let arranged = if state.placed() {
            None
        } else {
            arranged(
                &mut screens,
                directory,
                (&skin.0, *id),
                &options.options.qol,
            )
        };
        let screen = screens.get(directory, &from, *id);
        if *id == WindowId::AlternateAdvancement
            && !screen.is_some_and(crate::purchases::aa_skin::usable)
        {
            restore_aa_fallback(&mut commands, &mut skinned, frame, drawn.is_some());
            continue;
        }
        let Some(screen) = screen else {
            continue;
        };
        // Keep a recoverable chat if neither skin defines a usable screen.
        if id.is_chat() && (screen.area.width <= 0.0 || screen.area.height <= 0.0) {
            continue;
        }
        let fitted = places.and_then(|places| fit::fitted(screen, places));
        let screen = fitted.as_ref().unwrap_or(screen);
        let mut effective = effective_screen(screen, *id, ticket_mode);
        // Retain the authored frame/list while offering only received roster
        // fields. Unimplemented management widgets and sample labels are omitted.
        if *id == WindowId::Guild && !crate::guild::roster::adapt(&mut effective) {
            continue;
        }
        let (sizing, query_minimum) = prepare_size(&mut state, &from, *id, screen, &mut effective);
        let screen = &effective;
        let arranged =
            default_place(defaults.as_deref(), viewport.size(*id), *id, screen.area).or(arranged);
        commands.entity(frame).insert(Drawn(from.clone(), places));
        art.draw_in((from != skin.0).then(|| from.clone()));
        skinned.0.insert(*id);
        reshape(&mut node, screen, state.placed(), (*id, arranged));
        if sizing.is_some()
            && let Some(height) = query_minimum
        {
            node.min_height = px(height);
            if let Val::Px(current) = node.height {
                node.height = px(current.max(height));
            }
        }
        commands.entity(frame).insert(TicketMode(ticket_mode));
        if *id == WindowId::Map {
            node.min_width = px(400);
            node.min_height = px(340);
            if let Some(size) = state.preferred_size() {
                node.width = px(size.x);
                node.height = px(size.y);
            }
        }
        super::windows::drag_anywhere(&mut commands, frame, *id);
        background.0 = Color::NONE;
        *border = BorderColor::all(Color::NONE);
        commands.entity(frame).despawn_children();
        let mut title_bottom = None;
        let book_footer =
            *id == WindowId::Spellbook && screen.area.width > 0.0 && screen.area.height > 0.0;
        if let Some(height) = footer_height(*id, screen) {
            node.height = px(height);
        }
        commands.entity(frame).with_children(|window| {
            let context = Context {
                id: *id,
                paperdoll: paperdoll.as_deref(),
                depth: 0,
                tab_frame: screen.tab_frame.as_deref(),
            };
            title_bottom = draw(window, screen, &mut art, &context);
            fit::bag_footer(window, &mut art, *id, screen, &mut node);
            draw_frame_controls(window, frame, *id, screen, sizing.is_some(), book_footer);
        });
        art.draw_in(None);
        state.drawn_from_skin(&mut node, title_bottom);
    }
}

/// Retain the existing size preference and Query fit without adding a width fit.
fn prepare_size(
    state: &mut crate::windows::Frame,
    skin: &str,
    id: WindowId,
    screen: &Screen,
    effective: &mut Screen,
) -> (Option<u64>, Option<f32>) {
    let query_minimum = (id == WindowId::BazaarSearch)
        .then(|| bazaar_fit::minimum_height(screen))
        .flatten();
    let sizing = reflow::eligible_scope(skin, id, screen);
    state.sizing(
        sizing,
        Vec2::new(
            effective.area.width,
            effective.area.height.max(query_minimum.unwrap_or(0.0)),
        ),
    );
    if let Some(size) = state.preferred_size().filter(|_| id != WindowId::Map) {
        effective.area.width = size.x;
        effective.area.height = size.y;
    }
    (sizing, query_minimum)
}

/// Keep local footer space separate from the skin's authored control area.
fn footer_height(id: WindowId, screen: &Screen) -> Option<f32> {
    if id != WindowId::Spellbook || screen.area.width <= 0.0 || screen.area.height <= 0.0 {
        return None;
    }
    Some(screen.area.height + crate::spellbook::search::FOOTER_HEIGHT)
}

struct DefaultViewports {
    game: Option<UVec2>,
    screen: Option<UVec2>,
}

impl DefaultViewports {
    fn new(window: Option<&Window>, options: &crate::options::OptionsState) -> Self {
        // HUD frames can be constructed hidden under an official loading
        // screen. Its temporary pixel scale must not become their cached place.
        let game_scale = f32::from(
            options
                .options
                .level(eq_client_core::options::Level::UiScale),
        ) / 100.0;
        Self {
            game: window.and_then(|window| default_viewport(window, game_scale)),
            // Preserve the existing full-screen defaults convention.
            screen: window.map(Window::physical_size),
        }
    }

    fn size(&self, id: WindowId) -> Option<UVec2> {
        match id.describe().layer {
            crate::windows::Layer::Screen => self.screen,
            crate::windows::Layer::Hud
            | crate::windows::Layer::Floating
            | crate::windows::Layer::Popup
            | crate::windows::Layer::Dialog
            | crate::windows::Layer::Tool => self.game,
        }
    }
}

/// Skin positions, sizes and saved placements use UI units. `Window::size` has
/// already removed desktop DPI; remove the user's UI scale once as well. The
/// ordinary skinned windows use the full-window UI target, whose measured
/// inverse scale later constrains them after layout.
fn default_viewport(window: &Window, ui_scale: f32) -> Option<UVec2> {
    if !ui_scale.is_finite() || ui_scale <= 0.0 {
        return None;
    }
    let logical = window.size() / ui_scale;
    // INI resolution keys and the native remap use integral extents. Do not
    // select a larger logical canvas when DPI leaves a fractional last unit.
    (logical.is_finite() && logical.min_element() >= 1.0).then(|| logical.floor().as_uvec2())
}

/// An installed first-run position takes precedence over the client's arrangement.
fn default_place(
    defaults: Option<&eq_client_assets::ui::WindowDefaults>,
    viewport: Option<UVec2>,
    id: WindowId,
    area: Area,
) -> Option<crate::windows::Placement> {
    let (defaults, viewport) = defaults.zip(viewport)?;
    let (left, top) = defaults.position(&id.section()?, (viewport.x, viewport.y), area)?;
    Some(crate::windows::Placement::TopLeft(left, top))
}

/// Shared frame controls accompany the authored window contents.
fn draw_frame_controls(
    window: &mut ChildSpawnerCommands,
    frame: Entity,
    id: WindowId,
    screen: &Screen,
    resizable: bool,
    book_footer: bool,
) {
    if id == WindowId::Map && resizable {
        super::windows::resize_border(window, frame);
    }
    if id == WindowId::Guild {
        crate::guild::roster::labels(window, screen.area.width, screen.area.height);
    }
    if book_footer {
        let base_height = screen.area.height + crate::spellbook::search::FOOTER_HEIGHT;
        crate::spellbook::search::spawn(
            window,
            at(
                0.0,
                screen.area.height,
                screen.area.width,
                crate::spellbook::search::FOOTER_HEIGHT,
            ),
        );
        crate::spellbook::sets::ui::spawn(window, Some((frame, screen.area.width, base_height)));
    }
}

/// A window's size as drawn: from the skin it is drawn from, zero where that
/// skin draws no such window or sizes it to nothing.
fn drawn_size(
    screens: &mut Screens,
    directory: &std::path::Path,
    (skin, id): (&str, WindowId),
    hidden_too: bool,
) -> Vec2 {
    let from = drawn_from(screens, directory, (skin, id), hidden_too);
    screens
        .get(directory, &from, id)
        .map_or(Vec2::ZERO, |screen| {
            effects_size(id, screen).max(Vec2::ZERO)
        })
}

/// Apply the window's existing effective size and its received content mode.
fn effective_screen(screen: &Screen, id: WindowId, ticket_mode: Option<bool>) -> Screen {
    let mut effective = screen.clone();
    if ticket_mode == Some(false) {
        crate::help::text_mode_screen(&mut effective);
    }
    let size = effects_size(id, screen);
    effective.area.width = size.x;
    effective.area.height = size.y;
    effective
}

/// Leave room for a skin's fixed buff rows and columns inside the clipped client area.
/// Hidden windows and buttons whose position follows the frame keep their sizing.
/// Whether the official client expands or clips these windows is unread
/// (inferred, recording checklist 6.406 for width and 6.474 for height).
fn effects_size(id: WindowId, screen: &Screen) -> Vec2 {
    let size = Vec2::new(screen.area.width, screen.area.height);
    if !matches!(id, WindowId::Effects | WindowId::ShortEffects) || size.x <= 0.0 || size.y <= 0.0 {
        return size;
    }
    let inset = screen.template.as_ref().map_or(Vec2::ZERO, |template| {
        let mut inset = Vec2::ZERO;
        if screen.border {
            let border = border_insets(&template.border);
            inset = Vec2::new(border.left + border.right, border.top + border.bottom);
        }
        if screen.title_bar.is_some()
            && let Some(middle) = &template.title[1]
        {
            inset.y += to_f32(middle.height);
        }
        inset
    });
    screen.pieces.iter().fold(size, |size, (_, element)| {
        let Element::Button(button) = element else {
            return size;
        };
        if button.placed
            && button.anchors.is_none()
            && matches!(
                does(button.id.as_deref().unwrap_or_default(), id),
                Some(Does::Buff(..))
            )
        {
            size.max(
                Vec2::new(
                    button.area.x + button.area.width,
                    button.area.y + button.area.height,
                ) + inset,
            )
        } else {
            size
        }
    })
}

/// Where the client's arrangement opens a window drawn from the skin
/// ([`WindowId::arranged`]), by the sizes the windows are drawn at, while
/// Open Windows Apart is on ([`eq_client_core::qol::Fix::WindowsApart`]);
/// None where the window opens where the skin puts it.
fn arranged(
    screens: &mut Screens,
    directory: &std::path::Path,
    (skin, id): (&str, WindowId),
    qol: &eq_client_core::qol::Settings,
) -> Option<super::windows::Placement> {
    use eq_client_core::qol::Fix;
    if !qol.on(Fix::WindowsApart) {
        return None;
    }
    let hidden_too = qol.on(Fix::HiddenWindows);
    id.arranged(|other| drawn_size(screens, directory, (skin, other), hidden_too))
}

fn restore_aa_fallback(
    commands: &mut Commands,
    skinned: &mut Skinned,
    frame: Entity,
    was_drawn: bool,
) {
    // A skin reload can remove Drawn before replacing the old children.
    if skinned.0.remove(&WindowId::AlternateAdvancement) || was_drawn {
        commands.entity(frame).despawn();
    }
}

/// Sizes the frame as the skin does. A window placed neither by the player
/// nor by the official client's UI file opens where it opens by default
/// ([`open_by_default`]), unless its description declares a place of its
/// own (`Description::opening`).
fn reshape(
    node: &mut Node,
    screen: &Screen,
    placed: bool,
    (id, arranged): (WindowId, Option<super::windows::Placement>),
) {
    node.width = px(screen.area.width);
    node.height = px(screen.area.height);
    if id == WindowId::BazaarSearch
        && let Some(height) = bazaar_fit::minimum_height(screen)
    {
        node.height = px(height);
    }
    // The skin's size is the window's: no caps or scrolling of the client's own.
    node.min_width = Val::Auto;
    node.min_height = Val::Auto;
    node.max_width = Val::Auto;
    node.max_height = Val::Auto;
    node.overflow = Overflow::visible();
    node.padding = UiRect::ZERO;
    node.border = UiRect::ZERO;
    node.row_gap = Val::ZERO;
    if !placed && id.describe().opening == super::windows::Opening::Skin {
        open_by_default(node, screen, arranged);
    }
}

/// Puts a window drawn from the skin where it opens by default: where the
/// client's arrangement puts it ([`WindowId::arranged`]), or else where the
/// skin puts it, as the official client opens it.
fn open_by_default(node: &mut Node, screen: &Screen, arranged: Option<super::windows::Placement>) {
    if let Some(place) = arranged {
        place.apply(node);
        return;
    }
    node.position_type = PositionType::Absolute;
    node.left = px(screen.area.x);
    node.top = px(screen.area.y);
    node.right = Val::Auto;
    node.bottom = Val::Auto;
    node.margin = UiRect::ZERO;
}

/// Keeps the client's own panels, which no skin draws, where the arrangement
/// puts them while the skin draws the HUD and the player has not placed
/// them ([`WindowId::arranged`], [`eq_client_core::qol::Fix::WindowsApart`]):
/// the Status panel in the bottom right corner, clear of the skin's windows.
#[allow(clippy::needless_pass_by_value)] // Bevy system parameters are value wrappers.
pub(crate) fn place_own(
    (skinned, options): (Res<Skinned>, Res<super::options::OptionsState>),
    mut frames: Query<(&WindowId, &mut Node, &super::windows::Frame), Without<Drawn>>,
) {
    if !skinned.has(WindowId::Player)
        || !options
            .options
            .qol
            .on(eq_client_core::qol::Fix::WindowsApart)
    {
        return;
    }
    for (id, mut node, frame) in &mut frames {
        if frame.placed() || id.official().is_some() {
            continue;
        }
        let Some(place) = id.arranged(|_| Vec2::ZERO) else {
            continue;
        };
        let mut wanted = node.clone();
        place.apply(&mut wanted);
        if wanted != *node {
            *node = wanted;
        }
    }
}

/// A text box's words, which scroll inside it.
#[derive(Component)]
pub(crate) struct ScrolledText;

/// Shows the start of a text box's words whenever they change, as when the
/// item display shows another item or a book turns its page.
#[allow(clippy::needless_pass_by_value)] // Bevy system parameters are value wrappers.
pub(crate) fn rewind(
    changed: Query<&ChildOf, Changed<Text>>,
    mut boxes: Query<&mut ScrollPosition, With<ScrolledText>>,
) {
    for parent in &changed {
        if let Ok(mut position) = boxes.get_mut(parent.parent())
            && position.y != 0.0
        {
            position.y = 0.0;
        }
    }
}

/// A window within a window that scrolls its pieces.
#[derive(Component)]
pub(crate) struct ScrolledView;

/// The height of a tab that shows its page's words.
pub(crate) const WORD_TAB_HEIGHT: f32 = 18.0;

/// Windows whose tab boxes show every page, a tab for each.
const TABBED: [WindowId; 6] = [
    WindowId::AlternateAdvancement,
    WindowId::ActionsWindow,
    WindowId::Options,
    WindowId::Friends,
    WindowId::Help,
    WindowId::Raid,
];

/// A tab of a skinned window's tab box: the page it shows. Each tab box
/// keeps its own choice, by the name the skin gives it; one on another's
/// page has a depth of one.
#[derive(Component, Clone, PartialEq, Eq)]
pub(crate) struct SkinTab {
    pub(crate) window: WindowId,
    /// The tab box's name.
    pub(crate) tab_box: std::sync::Arc<str>,
    pub(crate) depth: u8,
    pub(crate) index: usize,
}

/// A page of a skinned window's tab box.
#[derive(Component, Clone, PartialEq, Eq)]
pub(crate) struct SkinPage(SkinTab);

/// One of a tab's two pictures: the active one shows on the page shown.
#[derive(Component, Clone)]
pub(crate) struct TabFace {
    tab: SkinTab,
    active: bool,
}

/// A tab's words, in the page's two colours: the first while another page
/// shows, the second while it does.
#[derive(Component, Clone)]
pub(crate) struct TabWords {
    tab: SkinTab,
    colors: [Color; 2],
}

/// The page each tab box of a tabbed window shows, by the tab box's name:
/// its first until another is chosen.
#[derive(Resource, Default)]
pub(crate) struct Tabs(
    std::collections::BTreeMap<(WindowId, std::sync::Arc<str>), usize>,
    Option<crate::help::TicketTab>,
);

impl Tabs {
    pub(crate) fn request_ticket_page(&mut self, page: crate::help::TicketTab) {
        self.1 = Some(page);
    }

    /// Selects a page by the identity attached while the actual skin was built.
    pub(crate) fn choose_page(&mut self, page: &SkinPage) {
        self.choose(&page.0, page.0.index);
    }
    /// Shows this page of the tab's tab box.
    pub(crate) fn choose(&mut self, tab: &SkinTab, index: usize) {
        self.0.insert((tab.window, tab.tab_box.clone()), index);
    }

    fn shows(&self, tab: &SkinTab) -> bool {
        self.0
            .get(&(tab.window, tab.tab_box.clone()))
            .copied()
            .unwrap_or(0)
            == tab.index
    }
}

/// Puts a tab of words in the skin's tab frame: the frame's pieces around
/// it, and room for the words inside them. The chat's tabs are framed so
/// too.
pub(crate) fn frame_tab(
    cell: &mut EntityCommands,
    art: &mut crate::sheets::Art,
    look: &eq_client_assets::sidl::FrameLook,
    node: Node,
) {
    let insets = frame::insets(look);
    cell.insert(Node {
        padding: UiRect {
            left: px(insets.left + 4.0),
            right: px(insets.right + 4.0),
            top: px(insets.top),
            bottom: px(insets.bottom),
        },
        ..node
    });
    cell.with_children(|cell| {
        frame::around(cell, art, look);
    });
}

/// Shows the Options window on its Filters page when `/filter` asks, as the
/// original's `/filter` shows the window and chooses its filter page
/// (eqgame.exe 0x46a245).
#[allow(clippy::needless_pass_by_value)] // Bevy system parameters are value wrappers.
pub(crate) fn open_filters(
    mut chat: ResMut<crate::chat::ChatState>,
    (mut shown, mut stack): (ResMut<crate::windows::Shown>, ResMut<crate::windows::Stack>),
    mut chosen: ResMut<Tabs>,
    pages: Query<&SkinPage, With<filters::FiltersPage>>,
) {
    if chat.filter_page.take().is_none() {
        return;
    }
    shown.open(WindowId::Options);
    stack.raise(WindowId::Options);
    for SkinPage(tab) in &pages {
        chosen
            .0
            .insert((tab.window, tab.tab_box.clone()), tab.index);
    }
}

/// Shows the page each tabbed window has chosen, and its tab lit; a clicked
/// tab chooses its page.
#[allow(clippy::needless_pass_by_value)] // Bevy system parameters are value wrappers.
pub(crate) fn tabs(
    mut chosen: ResMut<Tabs>,
    clicks: crate::clicks::Clicks<SkinTab>,
    mut pages: Query<(&SkinPage, &mut Node), Without<TabFace>>,
    mut faces: Query<(&TabFace, &mut Node), Without<SkinPage>>,
    mut words: Query<(&TabWords, &mut TextColor)>,
    tickets: Query<(&crate::help::TicketTab, &SkinPage)>,
) {
    // Resolve once against this frame. Missing custom pages leave the
    // selection alone, and a later manual click always wins.
    if let Some(wanted) = chosen.1.take()
        && let Some((_, page)) = tickets.iter().find(|(kind, _)| **kind == wanted)
    {
        chosen.choose_page(page);
    }
    for tab in clicks.iter() {
        chosen
            .0
            .insert((tab.window, tab.tab_box.clone()), tab.index);
    }
    let display = |shown: bool| if shown { Display::Flex } else { Display::None };
    for (SkinPage(tab), mut node) in &mut pages {
        let wanted = display(chosen.shows(tab));
        if node.display != wanted {
            node.display = wanted;
        }
    }
    for (face, mut node) in &mut faces {
        let wanted = display(chosen.shows(&face.tab) == face.active);
        if node.display != wanted {
            node.display = wanted;
        }
    }
    for (tab, mut color) in &mut words {
        let wanted = tab.colors[usize::from(chosen.shows(&tab.tab))];
        if color.0 != wanted {
            color.0 = wanted;
        }
    }
}

/// A gem in the skin's holder uses the same cast and right-click forget
/// gestures as the fallback gems. It greys out where the server takes no casts.
fn spell_gem(
    window: &mut ChildSpawnerCommands,
    art: &mut crate::sheets::Art,
    gem: &eq_client_assets::sidl::SpellGem,
    inside: &Area,
) {
    let Some(index) = gem
        .id
        .as_deref()
        .and_then(|id| id.strip_prefix("CSPW_Spell"))
        .and_then(|number| number.parse::<u8>().ok())
        .filter(|index| *index < 8)
    else {
        return;
    };
    let area = gem.area;
    let mut node = at(
        inside.x + area.x,
        inside.y + area.y,
        area.width,
        area.height,
    );
    node.justify_content = JustifyContent::Center;
    node.align_items = AlignItems::Center;
    window
        .spawn((
            Button,
            super::hud::SpellGem(index),
            hotbar::Pickable(hotbar::Source::Gem(index)),
            crate::outbox::Needs::Capability(eq_client_core::Capability::Casting),
            BackgroundColor(Color::NONE),
            node,
        ))
        .with_children(|gem_node| {
            let skin = art.drawing_skin();
            let whole = at(0.0, 0.0, area.width, area.height);
            let mut piece = |gem_node: &mut ChildSpawnerCommands, part: Option<&Piece>, which| {
                if let Some(image) = part.and_then(|part| art.cut(part)) {
                    gem_node.spawn((image, whole.clone(), which));
                }
            };
            piece(gem_node, gem.background.as_ref(), gem::GemPiece::Background);
            gem_node.spawn((
                super::spell_icons::gem_artwork(usize::from(index), gem, skin),
                gem::GemPiece::Icon,
            ));
            piece(gem_node, gem.highlight.as_ref(), gem::GemPiece::Highlight);
            piece(gem_node, gem.holder.as_ref(), gem::GemPiece::Holder);
        });
}

/// A coin box's count, right of its coin's picture.
fn coin_count(inner: &mut ChildSpawnerCommands, area: Area, shows: Shows, ink: Color) {
    aligned(
        inner,
        at(0.0, 5.0, area.width - 6.0, area.height - 5.0),
        Align::Right,
        (shows, theme::text("", Size::Body, ink)),
    );
}

/// The gem, counted from 0, whose spell a label names, by the label's number
/// (`EQType`): 60 for the first gem to 67 for the eighth, in whichever
/// window it is. The skins that name their gems' spells give the label
/// beside each gem these numbers in the gems' order; that the official
/// client fills them so is inferred.
fn gem_label(kind: u32) -> Option<u8> {
    match kind {
        60..=67 => u8::try_from(kind - 60).ok(),
        _ => None,
    }
}

/// The name of the spell memorized in this gem, or nothing while the gem is
/// empty.
fn gem_name(
    world: &eq_client_core::world::ClientWorld,
    names: &super::spellbook::SpellNames,
    gem: u8,
) -> String {
    world
        .gem(usize::from(gem))
        .map_or_else(String::new, |spell| names.label(spell))
}

/// Artwork paired with a hotbutton for its unbound state, from the same skin.
#[derive(Component)]
pub(crate) struct EmptyHotbutton {
    index: usize,
    image: ImageNode,
    skin: Option<String>,
}

impl EmptyHotbutton {
    fn from_pieces(
        index: usize,
        pieces: &[(String, Element)],
        art: &mut crate::sheets::Art,
    ) -> Option<Self> {
        let id = format!("HB_InvSlot{}", index + 1);
        let piece = pieces.iter().find_map(|(_, element)| match element {
            Element::InvSlot(slot) if slot.id.as_deref() == Some(id.as_str()) => {
                slot.background.as_ref()
            }
            _ => None,
        })?;
        Some(Self {
            index,
            image: art.cut(piece)?,
            skin: art.drawing_skin(),
        })
    }

    fn draw(
        &self,
        bound: bool,
        piece: Option<&Piece>,
        art: &mut crate::sheets::Art,
    ) -> Option<ImageNode> {
        if !bound {
            return Some(self.image.clone());
        }
        art.draw_in(self.skin.clone());
        let image = piece.and_then(|piece| art.cut(piece));
        art.draw_in(None);
        image
    }
}

/// A skin's button: what the client does with it, or greyed out where it
/// does nothing yet.
fn button(
    window: &mut ChildSpawnerCommands,
    art: &mut crate::sheets::Art,
    button: &eq_client_assets::sidl::Button,
    inside: &Area,
    owner: WindowId,
    pieces: &[(String, Element)],
) {
    let Some(does) = does(button.id.as_deref().unwrap_or_default(), owner) else {
        return;
    };
    let area = button_area(button, does, inside);
    let node = at(
        inside.x + area.x,
        inside.y + area.y,
        area.width,
        area.height,
    );
    let look = match does {
        Does::Nothing => button
            .look
            .disabled
            .as_ref()
            .or(button.look.normal.as_ref()),
        // The item display's icon button draws the item's icon as its
        // Normal piece, with nothing of the template under it (from the
        // program, Titanium sitting 9e).
        Does::ItemIcon => None,
        _ => button.look.normal.as_ref(),
    };
    // A button the skin draws only under the pointer, as the default
    // spellbook's close mark, starts unseen (`buttons`).
    let unseen = look.is_none() && !matches!(does, Does::Nothing | Does::ItemIcon);
    let look = look.or_else(|| button.look.flyby.as_ref().filter(|_| unseen));
    let image = if matches!(does, Does::BookPlace(_)) {
        art.named("A_SpellBookSlot")
            .or_else(|| look.and_then(|piece| art.cut(piece)))
    } else {
        look.and_then(|piece| art.cut(piece))
    };
    let empty = match does {
        Does::HotButton(index) => EmptyHotbutton::from_pieces(index, pieces, art),
        _ => None,
    };
    let image = image.or_else(|| empty.as_ref().map(|face| face.image.clone()));
    let mut drawn = match image {
        Some(mut image) => {
            if unseen {
                image.color.set_alpha(0.0);
            }
            window.spawn((image, node))
        }
        None => window.spawn(node),
    };
    if reflow::retains_geometry(owner)
        && let Some(anchors) = button.anchors
    {
        drawn.insert(reflow::Geometry(anchors));
    }
    if let Some(empty) = empty {
        drawn.insert(empty);
    }
    behave(&mut drawn, does, (button, area), owner);
    if owner == WindowId::Raid
        && let Some(control) = button
            .id
            .as_deref()
            .and_then(crate::raid::controls::Control::of)
    {
        drawn.insert(control);
    }
    if let Some(id) = &button.id {
        drawn.insert(SkinId {
            window: owner,
            id: id.clone(),
        });
    }
    if let Some(shows) = paired(does, owner) {
        drawn.insert((shows, Visibility::Hidden));
    }
    if matches!(does, Does::Main(_)) {
        drawn.insert(Visibility::Hidden);
    }
    let ink = match does {
        Does::Nothing | Does::Main(actions_main::Button::Find) => theme::INK_DIM,
        _ => button.text_color.map_or(theme::INK_BRIGHT, rgb),
    };
    drawn.with_children(|inner| {
        // The skin's still decal, under the caption. A grid decal is no
        // picture of its own (`decal_grid`, R29 (a)), and where the window
        // sets the button's picture, the skin's decal is never drawn under
        // it (R29 (e)).
        if let (Some(decal), Some(place)) = (&button.decal, button.decal_area)
            && !does.sets_picture()
        {
            picture(
                inner,
                art,
                decal,
                at(place.x, place.y, place.width, place.height),
            );
        }
        caption(inner, does, (button, area), owner, ink);
    });
}

/// Where a skin's button sits in its window: where the skin places it or
/// its anchors put it. A buff slot the skin does neither for, an effects
/// window's or the pet window's, is stacked ([`stacked`]); any other such
/// button keeps the skin's default place, the window's top left.
fn button_area(button: &eq_client_assets::sidl::Button, does: Does, inside: &Area) -> Area {
    let slot = match does {
        Does::Buff(_, index) => Some(index),
        Does::PetBuff(slot) => u32::try_from(slot).ok(),
        _ => None,
    };
    match slot {
        Some(slot) if !button.placed && button.anchors.is_none() => {
            stacked(button.area, slot, inside)
        }
        _ => button.area_in(inside.width, inside.height),
    }
}

/// Where a buff slot's button goes when the skin gives it no place and no
/// anchors: down the window's right edge in one column, a pixel in from the
/// right and the top and a pixel apart, in the slots' order. Slots past the
/// window's bottom wait below it, as the skins that leave these buttons
/// unplaced number their slots on down. That is where those skins draw the
/// numbered slots, and the project owner saw the official client fill them;
/// that it places such buttons so is inferred (a recording item).
fn stacked(area: Area, slot: u32, inside: &Area) -> Area {
    Area {
        x: inside.width - area.width - 1.0,
        y: 1.0 + to_f32(slot) * (area.height + 1.0),
        ..area
    }
}

/// When a button the skin keeps in another's place shows: the pet's Stand
/// under its Sit, the group window's Follow and Decline over Invite and
/// Disband, and the Raid window's Accept and Decline over its Invite and
/// Disband, and its Unlock over its Lock. One of each pair shows at a time.
fn paired(does: Does, owner: WindowId) -> Option<Shows> {
    use crate::raid::RaidAction;
    match does {
        Does::Slash(command) => pet_posture_button(command).map(Shows::WhilePetSits),
        Does::Bound(hotbar::Action::Sit | hotbar::Action::Stand)
            if owner == WindowId::ActionsWindow =>
        {
            Some(Shows::WhilePlayerSits(matches!(
                does,
                Does::Bound(hotbar::Action::Stand)
            )))
        }
        Does::Group(group) if owner == WindowId::Group => {
            Some(Shows::WhileInvited(group.answers()))
        }
        Does::Raid(raid) => Some(Shows::WhileRaidInvited(raid.answers())),
        Does::RaidAction(RaidAction::Disband) => Some(Shows::WhileRaidInvited(false)),
        Does::RaidAction(RaidAction::Lock(lock)) => Some(Shows::WhileRaidLocked(!lock)),
        _ => None,
    }
}

/// What a pressed skin button does, and the state it shows.
#[allow(clippy::too_many_lines)] // One arm for each kind of button.
fn behave(
    drawn: &mut EntityCommands,
    does: Does,
    (button, area): (&eq_client_assets::sidl::Button, Area),
    owner: WindowId,
) {
    use eq_client_core::Capability;
    let skin = || SkinButton(button.look.clone());
    match does {
        Does::Toggles(toggles) => {
            if toggles == WindowId::RaidOptions {
                drawn.insert(crate::outbox::Needs::Capability(Capability::Raiding));
            }
            if let Some(gate) = crate::windows::selector::Gate::for_target(toggles) {
                drawn.insert(crate::outbox::Needs::Selector(gate));
            }
            drawn.insert((Button, super::windows::SelectorButton(toggles), skin()))
        }
        Does::Closes => drawn.insert((Button, items::Closes(owner), skin())),
        Does::Gives => drawn.insert((Button, super::give::GiveButton, skin())),
        Does::ChangesCoins => drawn.insert((
            Button,
            super::coins::ChangeButton,
            skin(),
            crate::outbox::Needs::Capability(Capability::BankerChange),
        )),
        Does::Coins(place, coin) => drawn.insert((Button, super::coins::CoinBox { place, coin })),
        Does::Bound(binding) => {
            drawn.insert((
                Button,
                skin(),
                hotbar::Pickable(hotbar::Source::Fixed(binding)),
                hotbar::need(Some(binding)),
            ));
            // The button and its hotbutton run one command, from one table;
            // Melee Attack, which has none, toggles in `combat::input`.
            match hotbar::command(binding) {
                Some(command) => drawn.insert(SlashButton(command)),
                None => drawn.insert(AttackButton),
            }
        }
        Does::Main(action) => {
            let binding = match action {
                actions_main::Button::Invite => Some(hotbar::Action::Invite),
                actions_main::Button::Follow => Some(hotbar::Action::AcceptGroup),
                actions_main::Button::Disband => Some(hotbar::Action::Disband),
                _ => None,
            };
            if let Some(binding) = binding {
                drawn.insert(hotbar::Pickable(hotbar::Source::Fixed(binding)));
            }
            if action == actions_main::Button::Find {
                drawn.insert(crate::outbox::Needs::Missing);
            }
            drawn.insert((Button, action, skin()))
        }
        Does::SocialEdit(control) => drawn.insert((
            Button,
            control,
            skin(),
            crate::socials::editor::Ink(button.text_color.map_or(theme::INK_BRIGHT, rgb)),
        )),
        Does::Social(control) => {
            drawn.insert((Button, control, skin(), crate::outbox::Needs::Nothing))
        }
        Does::Ability(place) => drawn.insert((
            Button,
            place,
            hotbar::Pickable(hotbar::Source::Ability(place)),
            skin(),
            crate::outbox::Needs::Capability(Capability::Abilities),
        )),
        Does::Slash(command) => drawn.insert((Button, SlashButton(command), skin())),
        Does::Group(bindings::GroupButton::Follow) => drawn.insert((
            Button,
            super::group::JoinButton,
            skin(),
            crate::outbox::Needs::Capability(Capability::Grouping),
        )),
        Does::Group(group) => drawn.insert((
            Button,
            SlashButton(group.command()),
            skin(),
            crate::outbox::Needs::Capability(Capability::Grouping),
        )),
        Does::Raid(raid) => drawn.insert((
            Button,
            SlashButton(raid.command()),
            skin(),
            crate::outbox::Needs::Capability(Capability::Raiding),
        )),
        Does::RaidFind => drawn.insert((
            Button,
            crate::raid::find_pc::FindButton,
            skin(),
            crate::outbox::Needs::RaidFind,
        )),
        Does::RaidDump => drawn.insert((Button, crate::raid::DumpButton, skin())),
        Does::Bazaar(action) => drawn.insert((Button, action, skin())),
        Does::RaidClass(index) => drawn.insert((
            Button,
            crate::raid::colors::Swatch(index),
            skin(),
            crate::outbox::Needs::Capability(Capability::Raiding),
        )),
        Does::RaidText(action) => {
            drawn.insert((Button, action, skin(), crate::outbox::Needs::RaidLeader))
        }
        Does::RaidAction(action) => drawn.insert((
            Button,
            action,
            skin(),
            match action {
                crate::raid::RaidAction::Looter(_) => crate::outbox::Needs::RaidLooter,
                crate::raid::RaidAction::Delegate(role) => crate::outbox::Needs::RaidDelegate(role),
                _ => crate::outbox::Needs::Capability(Capability::Raiding),
            },
        )),
        Does::Unoffered(capability) => {
            drawn.insert((Button, skin(), crate::outbox::Needs::Capability(capability)))
        }
        Does::PetBuff(slot) => drawn.insert((Shows::PetBuff(slot), Visibility::Hidden)),
        // Hovering a buff names it, as the client's own window does.
        Does::Buff(window, index) => drawn.insert((
            Shows::Buff(window, index),
            Visibility::Hidden,
            Interaction::default(),
            super::tooltip::Tooltip::default(),
        )),
        Does::Filter(category) => {
            drawn.insert((Button, super::options::FilterButton(category), skin()))
        }
        Does::ChatColor(kind) => drawn.insert((Button, color_picker::Swatch::chat(kind), skin())),
        Does::ChangeColor => drawn.insert((
            Button,
            option_lists::ChangeColor,
            color_picker::Swatch::selected(),
            skin(),
        )),
        Does::SkinBrowser(action) => drawn.insert((Button, action, skin())),
        Does::AcceptFont => drawn.insert((Button, crate::theme::ApplyFont, skin())),
        Does::ReloadKeys => drawn.insert((Button, crate::keys::bindings::ReloadDefaults, skin())),
        Does::ScreenMode(full) => {
            drawn.insert((Button, crate::window_mode::SetFullscreen(full), skin()))
        }
        Does::ResetColors => drawn.insert((Button, color_picker::ResetColors, skin())),
        Does::OutlineTracked => drawn.insert((Button, crate::map::OutlineCheckbox, skin())),
        Does::AutoConsent(audience) => drawn.insert((
            Button,
            super::options::AutoConsent(audience),
            crate::outbox::Needs::AutoConsent(audience),
            skin(),
        )),
        Does::Option(toggle) => {
            drawn.insert((Button, super::options::OptionCheckbox(toggle), skin()));
            // Greyed where the session does not offer what it is for.
            match crate::outbox::Needs::of(toggle) {
                Some(needs) => drawn.insert(needs),
                None => drawn,
            }
        }
        Does::TrainAa => drawn.insert((Button, crate::purchases::BuyButton(owner), skin())),
        Does::Trains => drawn.insert((
            Button,
            super::training::TrainButton,
            skin(),
            crate::outbox::Needs::Capability(Capability::Training),
        )),
        Does::LinkLoot => drawn.insert((Button, super::chat::loot_links::LinkAll, skin())),
        Does::Tracks => drawn.insert((
            Button,
            super::tracking::TrackButton,
            skin(),
            crate::outbox::Needs::Capability(Capability::Tracking),
        )),
        // It closes the window as any Done does, and stops tracking too.
        Does::StopsTracking => drawn.insert((
            Button,
            super::tracking::StopButton,
            items::Closes(owner),
            skin(),
        )),
        // A question shows only where the session offers what it is about.
        Does::Answers(accept) => {
            drawn.insert((Button, super::confirm::AnswerButton(accept), skin()))
        }
        Does::Acknowledges => drawn.insert((Button, super::confirm::OkButton, skin())),
        // The skin lists the bug report's drop-down last, over the left of
        // Location (x 130-196 of both installed skins, live look 11-24). The
        // button stays on top so all of it takes a click; the program's own
        // stacking there is unread, so this is inferred.
        Does::Report(button @ crate::report_windows::ReportButton::Location) => {
            drawn.insert((Button, button, skin(), ZIndex(1)))
        }
        Does::Contact(action) => drawn.insert((Button, action, skin())),
        Does::Report(button) => drawn.insert((Button, button, skin())),
        Does::TurnsPage(forward) => {
            drawn.insert((Button, super::reading::PageButton(forward), skin()))
        }
        Does::Combines(container) => drawn.insert((
            Button,
            super::tradeskills::CombineButton(container),
            skin(),
            crate::outbox::Needs::Capability(eq_client_core::tradeskills::combine_capability(
                container,
            )),
        )),
        Does::Maps(action) => drawn.insert((Button, action, skin())),
        Does::MapLabel(control) => drawn.insert((Button, control, skin())),
        Does::Alarm(control) => drawn.insert((Button, control, skin())),
        Does::Story => drawn.insert((Button, crate::story::AutomaticButton, skin())),
        Does::Help(control) => drawn.insert((Button, control, skin())),
        // The Tip of the Day window hides its "Don't show this tip again"
        // box, which only the context tips show.
        Does::Tips(control @ crate::tips::Control::NoShowThis) => {
            drawn.insert((Button, control, Visibility::Hidden, skin()))
        }
        Does::Tips(control) => drawn.insert((Button, control, skin())),
        Does::MusicPlayer(control) => drawn.insert((Button, control, skin())),
        Does::FileWindow(control) => drawn.insert((Button, control, skin())),
        Does::PicksColor(control) => {
            if let crate::map::PickerControl::Preset(_) = control {
                let [r, g, b] = button.text_color.unwrap_or([0, 0, 0]);
                drawn.insert(crate::map::PickerPreset([r, g, b]));
            }
            drawn.insert((Button, control, skin()))
        }
        Does::HotButton(index) => drawn.insert((
            Button,
            hotbar::Slot(index),
            hotbar::Pickable(hotbar::Source::Slot(index)),
            skin(),
            crate::outbox::Needs::Nothing,
        )),
        Does::HotbarPage(forward) => drawn.insert((
            Button,
            hotbar::page::Button(forward),
            skin(),
            crate::outbox::Needs::Nothing,
        )),
        Does::Picks(action) => drawn.insert((Button, action, skin())),
        Does::Destroys => drawn.insert((
            Button,
            super::inventory::destruction::Action::Select,
            skin(),
        )),
        Does::Trades(action) => {
            trades(drawn, action, skin());
            &mut *drawn
        }
        Does::Chosen => {
            chosen_picture(drawn, button, area);
            &mut *drawn
        }
        // The icon fills the whole button, as its Normal piece would.
        Does::ItemIcon => drawn.insert(super::items::ItemIcon {
            x: 0.0,
            y: 0.0,
            size: area.width.min(area.height),
        }),
        Does::BookPlace(_)
        | Does::TurnsSpellbook(_)
        | Does::CharacterSlot(_)
        | Does::DeletesCharacter
        | Does::EntersWorld
        | Does::Quits => {
            listed(drawn, does, skin());
            &mut *drawn
        }
        Does::Offered(_) | Does::BagIcon => drawn,
        Does::Nothing => drawn.insert(missing()),
    };
    if let Some(tooltip) = &button.tooltip
        && !matches!(does, Does::Nothing)
    {
        drawn.insert(crate::tooltip::Tooltip(tooltip.clone()));
    }
}

/// A spellbook's or the character list's button: a place on the book's
/// open pages, which hovering names (`spellbook::book_present`), an arrow
/// that turns the pages, a character's button, which hovering says the level
/// of (`character_select::names`), Enter World or Quit.
fn listed(drawn: &mut EntityCommands, does: Does, skin: SkinButton) {
    use crate::character_select::Action;
    let tooltip = crate::tooltip::Tooltip::default;
    match does {
        Does::BookPlace(place) => drawn.insert((
            Button,
            crate::spellbook::BookPlace(place),
            skin,
            crate::outbox::Needs::Capability(eq_client_core::Capability::Spellbook),
            tooltip(),
        )),
        Does::TurnsSpellbook(forward) => {
            drawn.insert((Button, crate::spellbook::TurnsPages(forward), skin))
        }
        Does::CharacterSlot(slot) => drawn.insert((Button, Action::Choose(slot), skin, tooltip())),
        Does::DeletesCharacter => drawn.insert((Button, Action::Delete, skin)),
        Does::EntersWorld => drawn.insert((Button, Action::Enter, skin)),
        Does::Quits => drawn.insert((Button, Action::Quit, skin)),
        _ => drawn,
    };
}

/// A loot or merchant window's button that does this; the skin keeps the
/// merchant window's Sell over its Buy, and the one for what is chosen shows.
fn trades(drawn: &mut EntityCommands, action: crate::trade::Action, skin: SkinButton) {
    use crate::trade::Action;
    drawn.insert((
        Button,
        action,
        skin,
        crate::outbox::Needs::Capability(crate::trade::needs(action)),
    ));
    match action {
        Action::BuyChosen => drawn.insert((Shows::WhileSelling(false), Visibility::Hidden)),
        Action::SellChosen => drawn.insert((Shows::WhileSelling(true), Visibility::Hidden)),
        _ => drawn,
    };
}

/// The merchant window's box for the chosen item, its picture where the
/// skin's sample sits; hovering it names the item.
fn chosen_picture(drawn: &mut EntityCommands, button: &eq_client_assets::sidl::Button, area: Area) {
    let (x, y, size) = decal_place(button, area);
    drawn.insert((
        crate::trade::ChosenPicture { x, y, size },
        Interaction::default(),
    ));
}

/// Where a buff slot's icon goes in its button: where the skin puts the
/// button's picture (its decal), or else just inside the button at its
/// height; its left and top, and its size.
fn buff_icon_place(button: &eq_client_assets::sidl::Button, area: Area) -> ((f32, f32), f32) {
    if button.decal_area.is_some() {
        let (x, y, size) = decal_place(button, area);
        ((x, y), size)
    } else {
        (super::spell_icons::INSET, area.height.min(area.width) - 4.0)
    }
}

/// Where a button's picture of an item goes: where the skin puts its
/// sample picture, or else just inside the button as laid out (`area`);
/// its left, top and size.
fn decal_place(button: &eq_client_assets::sidl::Button, area: Area) -> (f32, f32, f32) {
    let place = button.decal_area.unwrap_or(Area {
        x: 1.0,
        y: 1.0,
        width: area.width - 2.0,
        height: area.height - 2.0,
    });
    (place.x, place.y, place.width.min(place.height))
}

/// What a skin button shows on itself: its words, a count of coins, an
/// ability's name or a bag's picture.
#[allow(
    clippy::too_many_lines,
    reason = "one exhaustive skin-button caption mapping"
)]
fn caption(
    inner: &mut ChildSpawnerCommands,
    does: Does,
    (button, area): (&eq_client_assets::sidl::Button, Area),
    owner: WindowId,
    ink: Color,
) {
    // A square button's words wrap, as the Actions window's do; a wide one
    // keeps them on one line, centred.
    let words = |text: &str| {
        (
            theme::text(text, Size::Small, ink),
            TextLayout::new(Justify::Center, LineBreak::WordBoundary),
            at(1.0, 2.0, area.width - 2.0, area.height - 4.0),
        )
    };
    match does {
        Does::TrainAa => {
            if let Some(text) = &button.text {
                let caption = crate::purchases::aa_skin::TrainCaption(ink);
                if area.height >= 30.0 && area.width < area.height * 1.5 {
                    inner.spawn((words(text), caption));
                } else {
                    aligned(
                        inner,
                        at(0.0, (area.height - 12.0) / 2.0, area.width, 12.0),
                        Align::Center,
                        (theme::text(text.as_str(), Size::Small, ink), caption),
                    );
                }
            }
        }
        Does::Coins(place, coin) => coin_count(inner, area, Shows::Coins(place, coin), ink),
        Does::Offered(coin) => coin_count(inner, area, Shows::Offered(coin), ink),
        Does::BagIcon => {
            let part = match owner {
                WindowId::Bag(bag) => Some(items::BagPart::Icon(InventorySlot(bag))),
                WindowId::WorldContainer => Some(items::BagPart::WorldIcon),
                _ => None,
            };
            // The bag's icon replaces the button's decal, a cell of the
            // skin's item icons where the skin puts the decal, over the
            // Normal piece (a recessed box in the installed client's skins;
            // program read R29 (b)).
            let place = button.decal_area.unwrap_or(Area {
                x: 0.0,
                y: 0.0,
                width: area.width,
                height: area.height,
            });
            if let Some(part) = part {
                inner.spawn((
                    part,
                    ImageNode::default(),
                    at(place.x, place.y, place.width, place.height),
                ));
            }
        }
        Does::Social(crate::socials::page::Control::Slot(slot)) => {
            inner.spawn((crate::socials::page::Caption(slot), words("")));
        }
        Does::Ability(place) => {
            inner.spawn((super::abilities::AbilityLabel(place), words("")));
        }
        Does::HotButton(index) => hotbar::contents(inner, index, Some(decal_place(button, area))),
        Does::PetBuff(slot) => {
            let (place, size) = buff_icon_place(button, area);
            inner.spawn(super::spell_icons::artwork_at(
                super::spell_icons::Source::PetBuff(slot),
                place,
                size,
            ));
        }
        // The spell's picture, where the skin puts its sample, and the
        // mark that shows a right click chose it (`spellbook::present`).
        Does::BookPlace(place) => {
            let (x, y, size) = decal_place(button, area);
            inner.spawn(super::spell_icons::artwork_at(
                super::spell_icons::Source::BookPlace(place),
                (x, y),
                size,
            ));
            inner.spawn((
                crate::spellbook::ChosenMark(place),
                Node {
                    border: UiRect::all(px(2)),
                    display: Display::None,
                    ..at(0.0, 0.0, area.width, area.height)
                },
                BorderColor::all(theme::EDGE_HOVER),
                bevy::ui::FocusPolicy::Pass,
            ));
        }
        Does::Buff(window, index) => {
            let (place, size) = buff_icon_place(button, area);
            inner.spawn(super::spell_icons::artwork_at(
                super::spell_icons::Source::Window(window, index),
                place,
                size,
            ));
        }
        // A box with a picture shows a value, such as the bank's coins;
        // the skin's text there is only a sample, so it stays blank until
        // the client has the value.
        // The item's picture is drawn over it (`trade::picture`,
        // `items::icon`).
        Does::Chosen | Does::ItemIcon => (),
        // A preset's colour, or the colour chosen, painted inside it.
        Does::PicksColor(
            control @ (crate::map::PickerControl::Preset(_) | crate::map::PickerControl::Swatch),
        ) => {
            let [r, g, b] = button.text_color.unwrap_or([0, 0, 0]);
            inner.spawn((
                crate::map::PickerPaint(control),
                BackgroundColor(Color::srgb_u8(r, g, b)),
                bevy::ui::FocusPolicy::Pass,
                at(
                    2.0,
                    2.0,
                    (area.width - 4.0).max(0.0),
                    (area.height - 4.0).max(0.0),
                ),
            ));
        }
        Does::RaidClass(index) => {
            inner.spawn((
                crate::raid::colors::PaintSwatch(index),
                BackgroundColor(Color::WHITE),
                bevy::ui::FocusPolicy::Pass,
                at(
                    2.0,
                    2.0,
                    (area.width - 4.0).max(0.0),
                    (area.height - 4.0).max(0.0),
                ),
            ));
        }
        Does::CharacterSlot(slot) => slot_name(inner, slot, (button, area), ink),
        Does::Nothing if button.decal.is_some() || button.decal_grid.is_some() => (),
        Does::Toggles(_)
        | Does::Closes
        | Does::Gives
        | Does::ChangesCoins
        | Does::Bound(_)
        | Does::Main(_)
        | Does::Slash(_)
        | Does::Group(_)
        | Does::Raid(_)
        | Does::RaidText(_)
        | Does::RaidDump
        | Does::RaidFind
        | Does::RaidAction(_)
        | Does::Unoffered(_)
        | Does::ChatColor(_)
        | Does::ChangeColor
        | Does::SkinBrowser(_)
        | Does::ReloadKeys
        | Does::ScreenMode(_)
        | Does::AcceptFont
        | Does::ResetColors
        | Does::OutlineTracked
        | Does::Option(_)
        | Does::AutoConsent(_)
        | Does::Filter(_)
        | Does::Trains
        | Does::Tracks
        | Does::LinkLoot
        | Does::StopsTracking
        | Does::Answers(_)
        | Does::Acknowledges
        | Does::Contact(_)
        | Does::Bazaar(_)
        | Does::Report(_)
        | Does::TurnsPage(_)
        | Does::Combines(_)
        | Does::Maps(_)
        | Does::MapLabel(_)
        | Does::PicksColor(_)
        | Does::Alarm(_)
        | Does::Story
        | Does::Help(_)
        | Does::Tips(_)
        | Does::MusicPlayer(_)
        | Does::FileWindow(_)
        | Does::Social(crate::socials::page::Control::Turn(_))
        | Does::SocialEdit(_)
        | Does::HotbarPage(_)
        | Does::Destroys
        | Does::Picks(_)
        | Does::Trades(_)
        | Does::TurnsSpellbook(_)
        | Does::DeletesCharacter
        | Does::EntersWorld
        | Does::Quits
        | Does::Nothing => {
            if let Some(text) = &button.text {
                if area.height >= 30.0 && area.width < area.height * 1.5 {
                    inner.spawn(words(text));
                } else {
                    aligned(
                        inner,
                        at(0.0, (area.height - 12.0) / 2.0, area.width, 12.0),
                        Align::Center,
                        theme::text(text.as_str(), Size::Small, ink),
                    );
                }
            }
        }
    }
}

/// A character button's words: the character's name, or the skin's words
/// for an empty slot (`character_select::names`).
fn slot_name(
    inner: &mut ChildSpawnerCommands,
    slot: u8,
    (button, area): (&eq_client_assets::sidl::Button, Area),
    ink: Color,
) {
    let empty = button.text.clone().unwrap_or_default();
    aligned(
        inner,
        at(0.0, (area.height - 12.0) / 2.0, area.width, 12.0),
        Align::Center,
        (
            theme::text(empty.as_str(), Size::Small, ink),
            crate::character_select::SlotName { slot, empty, ink },
        ),
    );
}

/// The skin's melee attack button, lit while the player attacks.
#[derive(Component)]
pub(crate) struct AttackButton;

/// A skin button that runs a game slash command.
#[derive(Component, Clone, Copy)]
pub(crate) struct SlashButton(pub(crate) &'static str);

/// Runs a clicked slash button's command, as typing it would; a refusal
/// shows in chat.
#[allow(clippy::needless_pass_by_value)] // Bevy system parameters are value wrappers.
pub(crate) fn slash(
    mut online: ResMut<super::online::OnlineState>,
    outbox: ResMut<crate::outbox::Outbox>,
    mut chat: ResMut<super::chat::ChatState>,
    (buttons, actions): (
        crate::clicks::Clicks<SlashButton>,
        crate::clicks::Clicks<actions_main::Button>,
    ),
    (options, mut controls): (
        Option<Res<crate::options::OptionsState>>,
        Option<ResMut<crate::motion::Controls>>,
    ),
    mut guide: Option<ResMut<crate::map::find::Guide>>,
    (script, authored): (
        Option<Res<crate::script::Script>>,
        Option<Res<crate::script::AuthoredInput>>,
    ),
) {
    let mut buttons = buttons.iter().peekable();
    let mut actions = actions.iter().peekable();
    if buttons.peek().is_none() && actions.peek().is_none() {
        return;
    }
    let qol = options
        .as_ref()
        .map_or_else(Default::default, |options| options.options.qol);
    let admission = if authored.as_ref().is_some_and(|input| input.left_button) {
        script.as_ref().and_then(|script| script.chat_admission())
    } else {
        None
    };
    let dispatch = outbox.for_script(admission);
    for SlashButton(command) in buttons {
        if crate::tracking::skin::filter_bit(command).is_some()
            && !crate::tracking::skin::Select::Sort.available(online.world())
        {
            continue;
        }

        super::chat::run_game_command(command, &mut online, &dispatch, &mut chat, &qol);
    }
    for action in actions {
        if admission.is_some_and(|id| online.world().session_id() != Some(id)) {
            break;
        }
        actions_main::activate(
            *action,
            &mut online,
            &dispatch,
            &mut chat,
            &qol,
            (controls.as_deref_mut(), guide.as_deref_mut()),
        );
    }
}

/// The dialogs whose boxes [`buttons`] shows checked.
type DialogStates<'w> = (
    Option<Res<'w, crate::alarm::Alarm>>,
    Option<Res<'w, crate::story::Stories>>,
    Option<Res<'w, crate::music_player::Playlist>>,
);

/// The skin buttons that show a state, with what decides it.
type Stateful<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static SkinButton,
        Option<&'static super::windows::SelectorButton>,
        Has<AttackButton>,
        Option<&'static super::options::OptionCheckbox>,
        Has<crate::map::OutlineCheckbox>,
        (
            Option<&'static SlashButton>,
            Option<&'static crate::options::FilterButton>,
            Option<&'static crate::options::AutoConsent>,
            Has<Greyed>,
            Has<crate::hud::hotbar::scripts::Latched>,
            Has<crate::abilities::StealthSelected>,
            Option<&'static crate::character_select::Action>,
            Option<&'static crate::report_windows::ReportButton>,
            Option<&'static actions_main::Button>,
            Option<&'static EmptyHotbutton>,
            Option<&'static crate::map::MapButton>,
            Option<&'static crate::map::LabelControl>,
            Option<&'static crate::alarm::Control>,
            Has<crate::story::AutomaticButton>,
            (
                Option<&'static crate::tips::Control>,
                Option<&'static crate::music_player::Control>,
            ),
        ),
        &'static Interaction,
        &'static mut ImageNode,
    ),
    Without<crate::spellbook::BookPlace>,
>;

/// Draws each skin button in its state: on while its window is open, the
/// player attacks, its option is on or its character is chosen, lit under
/// the pointer, and in its disabled look while greyed.
#[allow(clippy::needless_pass_by_value)] // Bevy system parameters are value wrappers.
#[allow(clippy::too_many_lines)] // One query's parts, unpacked in one place.
pub(crate) fn buttons(
    (shown, options, online): (
        Res<super::windows::Shown>,
        Res<super::options::OptionsState>,
        Res<super::online::OnlineState>,
    ),
    (combat, reports, controls): (
        Res<super::combat::CombatState>,
        Res<crate::report_windows::ReportWindows>,
        Option<Res<crate::motion::Controls>>,
    ),
    (guide, bindings): (
        Option<Res<crate::map::find::Guide>>,
        Option<Res<hotbar::Bindings>>,
    ),
    mut art: crate::sheets::Art,
    (map, view, label): (
        Res<crate::map::Presentation>,
        Option<Res<crate::map::MapView>>,
        Option<Res<crate::map::LabelDialog>>,
    ),
    mut buttons: Stateful,
    ((alarm, stories, playlist), mut trace): (
        DialogStates<'_>,
        Option<ResMut<crate::button_trace::Drawn>>,
    ),
) {
    let finding = guide
        .as_deref()
        .is_some_and(crate::map::find::Guide::active);
    let chosen = online
        .selection
        .as_ref()
        .and_then(crate::character_select::Selection::chosen);
    for (
        entity,
        SkinButton(look),
        selector,
        attack,
        checkbox,
        outline_checkbox,
        (
            slash,
            filter,
            consent,
            greyed,
            latched,
            stealth,
            character,
            report,
            action,
            empty_face,
            map_button,
            label_control,
            alarm_control,
            story_automatic,
            (tips_control, music_control),
        ),
        interaction,
        mut image,
    ) in &mut buttons
    {
        let on = match (selector, checkbox, character) {
            // The map's check boxes and the active layer's radio buttons,
            // and the label dialog's size.
            _ if let Some(on) = map_checked(
                (map_button, label_control),
                (view.as_deref(), label.as_deref()),
            ) =>
            {
                on
            }
            // The Music Player's Random box.
            _ if music_control == Some(&crate::music_player::Control::Random) => playlist
                .as_deref()
                .is_some_and(crate::music_player::Playlist::random),
            // The Tip of the Day window's "Don't show any tips" box.
            _ if tips_control == Some(&crate::tips::Control::NoShow) => !options
                .options
                .get(eq_client_core::options::Toggle::ShowTipOfTheDay),
            // The Story window's "automatically display" box.
            _ if story_automatic => stories
                .as_deref()
                .is_some_and(crate::story::Stories::automatic),
            // The Alarm window's "do not show" box.
            _ if let Some(on) = alarm_control
                .zip(alarm.as_deref())
                .and_then(|(control, alarm)| alarm.checked(*control)) =>
            {
                on
            }
            // The bug report's check boxes show what they carry.
            _ if let Some(report) = report => reports.checked(*report),
            _ if let Some(on) = slash.and_then(|slash| match slash.0 {
                "/autosplit" => online.world().auto_split(),
                "/anonymous" => online
                    .world()
                    .player()
                    .map(|p| p.listing.anonymity.wire() & 1 != 0),
                "/roleplay" => online
                    .world()
                    .player()
                    .map(|p| p.listing.anonymity.wire() & 2 != 0),
                command => crate::tracking::skin::filter_bit(command)
                    .map(|bit| options.track_filter.0 & bit != 0),
            }) =>
            {
                on
            }
            _ if let Some(consent) = consent => consent.checked(online.world()).unwrap_or(false),
            _ if let Some(filter) = filter => {
                options.options.chat_filters.get(filter.0)
                    == eq_client_core::filters::FilterMode::Show
            }
            _ if outline_checkbox => map.outlines(),
            (Some(selector), ..) => shown.displayed(selector.0),
            (None, Some(checkbox), _) => options.on(checkbox.0),
            (None, None, Some(crate::character_select::Action::Choose(slot))) => {
                chosen == Some(*slot)
            }
            (None, None, _) => latched || stealth || (attack && combat.auto_attack),
        };
        let greyed = greyed
            || selector.is_some_and(|button| !button.offered(online.world()))
            || (slash
                .and_then(|s| crate::tracking::skin::filter_bit(s.0))
                .is_some()
                && !crate::tracking::skin::Select::Sort.available(online.world()))
            || action.is_some_and(|action| {
                !action.enabled(online.world(), controls.as_deref(), finding)
            });
        let hovered = *interaction != Interaction::None;
        let down = on || *interaction == Interaction::Pressed;
        let piece = match (greyed, down, hovered) {
            (true, _, _) => look.disabled.as_ref(),
            (false, true, true) => look.pressed_flyby.as_ref().or(look.pressed.as_ref()),
            (false, true, false) => look.pressed.as_ref(),
            (false, false, true) => look.flyby.as_ref(),
            (false, false, false) => None,
        }
        .or(look.normal.as_ref());
        if let Some(trace) = &mut trace {
            trace.piece(entity, look, piece, on, greyed);
        }
        let wanted = if let Some(face) = empty_face {
            face.draw(
                bindings
                    .as_ref()
                    .is_some_and(|bar| bar.0[face.index].is_some()),
                piece,
                &mut art,
            )
        } else {
            piece.and_then(|piece| art.cut(piece))
        };
        paint_button(&mut image, wanted, empty_face.is_some());
    }
}

/// Whether a map check box, the active layer's radio button or a size of
/// the label dialog shows as on; None for any other button.
fn map_checked(
    (button, control): (
        Option<&crate::map::MapButton>,
        Option<&crate::map::LabelControl>,
    ),
    (view, label): (
        Option<&crate::map::MapView>,
        Option<&crate::map::LabelDialog>,
    ),
) -> Option<bool> {
    button
        .zip(view)
        .and_then(|(button, view)| view.checked(*button))
        .or_else(|| {
            control
                .zip(label)
                .and_then(|(control, label)| label.checked(*control))
        })
}

fn paint_button(image: &mut ImageNode, wanted: Option<ImageNode>, swap_sheet: bool) {
    if let Some(wanted) = wanted {
        if swap_sheet && image.image != wanted.image {
            image.image = wanted.image;
        }
        if image.rect != wanted.rect {
            image.rect = wanted.rect;
        }
        if image.color.alpha() == 0.0 {
            image.color.set_alpha(1.0);
        }
    } else if image.color.alpha() != 0.0 {
        // A button the skin draws only under the pointer.
        image.color.set_alpha(0.0);
    }
}

/// The client area starts beyond the largest authored piece on each side.
/// Transparent pixels remain part of a piece's dimensions.
fn border_insets(border: &eq_client_assets::sidl::Border) -> frame::Insets {
    let size = |piece: &Option<Piece>| {
        piece.as_ref().map_or((0.0, 0.0), |piece| {
            (to_f32(piece.width), to_f32(piece.height))
        })
    };
    frame::Insets {
        left: size(&border.left_top)
            .0
            .max(size(&border.left).0)
            .max(size(&border.left_bottom).0),
        top: size(&border.top_left)
            .1
            .max(size(&border.top).1)
            .max(size(&border.top_right).1),
        right: size(&border.right_top)
            .0
            .max(size(&border.right).0)
            .max(size(&border.right_bottom).0),
        bottom: size(&border.bottom_left)
            .1
            .max(size(&border.bottom).1)
            .max(size(&border.bottom_right).1),
    }
}

/// The border's corners and its edges stretched between them; what lies
/// inside it is the window's.
pub(crate) fn border(
    window: &mut ChildSpawnerCommands,
    art: &mut crate::sheets::Art,
    border: &eq_client_assets::sidl::Border,
    (width, height): (f32, f32),
) -> Area {
    let frame::Insets {
        left,
        top,
        right,
        bottom,
    } = border_insets(border);
    perimeter::draw(window, art, border, (width, height));
    Area {
        x: left,
        y: top,
        width: (width - left - right).max(0.0),
        height: (height - top - bottom).max(0.0),
    }
}

/// The title bar along the top of what lies inside the border, which then
/// begins below it, with the window's title on it where the skin gives one.
fn title(
    window: &mut ChildSpawnerCommands,
    art: &mut crate::sheets::Art,
    (screen, template, bar): (
        &Screen,
        &eq_client_assets::sidl::WindowTemplate,
        eq_client_assets::sidl::TitleBar,
    ),
    inside: &mut Area,
    owner: WindowId,
) {
    let [left, middle, right] = &template.title;
    let Some(middle) = middle else {
        return;
    };
    let tall = to_f32(middle.height);
    let wide = |piece: &Option<Piece>| piece.as_ref().map_or(0.0, |piece| to_f32(piece.width));
    let (left_width, right_width) = (wide(left), wide(right));
    let parent = Vec2::new(screen.area.width, screen.area.height);
    let picture = |window: &mut ChildSpawnerCommands,
                   art: &mut crate::sheets::Art,
                   piece: &Piece,
                   node: Node,
                   horizontal: reflow::Axis| {
        let geometry = reflow::Geometry::from_area(
            Area {
                x: if let Val::Px(x) = node.left { x } else { 0.0 },
                y: inside.y,
                width: if let Val::Px(width) = node.width {
                    width
                } else {
                    0.0
                },
                height: tall,
            },
            parent,
            horizontal,
            reflow::Axis::Start,
        );
        if let Some(image) = art.cut(piece) {
            window.spawn((image, node, geometry));
        }
    };
    if let Some(piece) = left {
        picture(
            window,
            art,
            piece,
            at(inside.x, inside.y, left_width, tall),
            reflow::Axis::Start,
        );
    }
    let middle_width = inside.width - left_width - right_width;
    picture(
        window,
        art,
        middle,
        at(inside.x + left_width, inside.y, middle_width, tall),
        reflow::Axis::Stretch,
    );
    // Where the official client writes it on the bar is not checked yet:
    // after the bar's left end, in the middle of its height.
    let node = Node {
        align_items: AlignItems::Center,
        ..at(inside.x + left_width, inside.y, middle_width, tall)
    };
    let ink = screen.title_color.map_or(theme::INK_BRIGHT, rgb);
    let words = screen
        .title
        .as_deref()
        .or_else(|| (owner == WindowId::SkillSelect).then_some(owner.describe().title));
    if let Some(words) = words {
        let text = theme::text(words, font(screen.font), ink);
        window
            .spawn((
                node,
                reflow::Geometry::from_area(
                    Area {
                        x: inside.x + left_width,
                        y: inside.y,
                        width: middle_width,
                        height: tall,
                    },
                    parent,
                    reflow::Axis::Stretch,
                    reflow::Axis::Start,
                ),
            ))
            .with_child((text, TextLayout::new(Justify::Left, LineBreak::NoWrap)));
    } else if owner == WindowId::Item {
        // The item display gives no words of its own: the item's name goes
        // there (`items::update`).
        let text = (
            theme::text("", font(screen.font), ink),
            super::items::ItemTitle,
        );
        aligned(window, node, Align::Left, text);
    }
    if let Some(piece) = right {
        let x = inside.x + inside.width - right_width;
        picture(
            window,
            art,
            piece,
            at(x, inside.y, right_width, tall),
            reflow::Axis::End,
        );
    }
    title_boxes(window, art, (template, bar), (inside, tall, parent), owner);
    inside.y += tall;
    inside.height -= tall;
}

/// The title bar's close and minimize boxes, where the skin's window has
/// them: at the bar's right end, the close box rightmost, each in the
/// middle of the bar's height. Where the official client puts them is not
/// checked yet. A close box closes the window as its Done button would;
/// on a window this client keeps open, it stays greyed.
fn title_boxes(
    window: &mut ChildSpawnerCommands,
    art: &mut crate::sheets::Art,
    (template, bar): (
        &eq_client_assets::sidl::WindowTemplate,
        eq_client_assets::sidl::TitleBar,
    ),
    (inside, tall, parent): (&Area, f32, Vec2),
    owner: WindowId,
) {
    let frame = window.target_entity();
    let closes = owner.describe().toggle != crate::windows::Toggle::Never || closes_here(owner);
    let mut right = inside.x + inside.width;
    for (wanted, look, close) in [
        (
            bar.close_box || matches!(owner, WindowId::ChatGroup(_)),
            &template.close_box,
            true,
        ),
        (
            bar.minimize_box && owner.can_minimize(),
            &template.minimize_box,
            false,
        ),
    ] {
        let button = look.as_ref().filter(|_| wanted).and_then(|look| {
            let normal = look.normal.as_ref()?;
            let (width, height) = (to_f32(normal.width), to_f32(normal.height));
            right -= width;
            Some((look, width, height, art.cut(normal)?))
        });
        let Some((look, width, height, image)) = button else {
            if close && matches!(owner, WindowId::ChatGroup(_)) {
                chat_close_box(window, (inside, tall, parent), owner);
            }
            continue;
        };
        let node = at(
            right,
            inside.y + (tall - height).max(0.0) / 2.0,
            width,
            height,
        );
        let mut drawn = window.spawn((
            image,
            node,
            reflow::Geometry::from_area(
                Area {
                    x: right,
                    y: inside.y + (tall - height).max(0.0) / 2.0,
                    width,
                    height,
                },
                parent,
                reflow::Axis::End,
                reflow::Axis::Start,
            ),
            Button,
            SkinButton(look.clone()),
            TitleBox {
                window: owner,
                close,
            },
        ));
        match (close, closes) {
            // The loot and merchant windows close as their Done buttons do,
            // ending the loot or the shopping.
            (true, _) if owner == WindowId::Loot => drawn.insert(crate::trade::Action::EndLoot),
            (true, _) if owner == WindowId::Merchant => drawn.insert(crate::trade::Action::EndShop),
            // The item display closes as the client's own panel's Close does.
            (true, _) if owner == WindowId::Item => drawn.insert(super::items::CloseItem),
            (true, _) if matches!(owner, WindowId::ChatGroup(_)) => {
                drawn.insert(crate::chat::CloseGroup(owner))
            }
            (true, true) => drawn.insert(items::Closes(owner)),
            // The client keeps this window open: its close box is one more
            // control the client does not have yet.
            (true, false) => drawn.insert((Greyed, missing())),
            (false, _) => drawn.insert(super::windows::Minimize(frame)),
        };
    }
}

/// Keeps the detached window's close action reachable when the skin omits its art.
fn chat_close_box(
    window: &mut ChildSpawnerCommands,
    (inside, tall, parent): (&Area, f32, Vec2),
    owner: WindowId,
) {
    let width = 18.0;
    let area = Area {
        x: (inside.x + inside.width - width).max(inside.x),
        y: inside.y,
        width,
        height: tall,
    };
    window
        .spawn((
            Button,
            TitleBox {
                window: owner,
                close: true,
            },
            crate::chat::CloseGroup(owner),
            Node {
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..at(area.x, area.y, area.width, area.height)
            },
            reflow::Geometry::from_area(area, parent, reflow::Axis::End, reflow::Axis::Start),
            BackgroundColor(theme::BUTTON),
        ))
        .with_child(theme::text("×", Size::Body, theme::INK_BRIGHT));
}

/// Whose a gauge is, for one that shows only while its owner is there, by
/// its number (`EQType`): 11 to 15 the group members' in their places, 16
/// the player's pet's, 17 to 21 the members' pets'.
const fn owned_gauge(kind: u32) -> Option<Shows> {
    match kind {
        11..=15 => Some(Shows::Member((kind - 11) as usize)),
        16 => Some(Shows::Pet),
        17..=21 => Some(Shows::MemberPet((kind - 17) as usize)),
        _ => None,
    }
}

/// Where a gauge's bar and its ends lie in the gauge, each piece at its own
/// size from where the skin starts the bar: the left end, then the bar, as
/// long as its background (or its fill, without one), then the right end.
#[derive(Clone, Copy, Debug, PartialEq)]
struct BarParts {
    left: Option<Area>,
    bar: Area,
    right: Option<Area>,
}

/// Lays out a gauge's bar. The pieces keep their own sizes rather than
/// stretching to the gauge (inferred): the skins fit their gauges to them.
/// The default skin's gauges are exactly as wide as their ends and bar, and
/// its pet line, as wide as the hit point gauge but with no ends, lies under
/// that bar's middle only at its pieces' size. The Velious skin's hit point
/// background sits in a gauge wider than its window, and only at its own
/// size does it end where the bar's fill does.
fn bar_parts(gauge: &Gauge) -> BarParts {
    let look = &gauge.look;
    let (x, y) = (gauge.bar_left, gauge.bar_offset);
    let sized = |piece: &Piece, x: f32| Area {
        x,
        y,
        width: to_f32(piece.width),
        height: to_f32(piece.height),
    };
    let left = look.cap_left.as_ref().map(|cap| sized(cap, x));
    let start = x + left.map_or(0.0, |cap| cap.width);
    let pieces = [&look.background, &look.fill, &look.lines, &look.lines_fill];
    let mut middle = pieces.iter().copied().flatten();
    let bar = Area {
        x: start,
        y,
        width: middle.next().map_or(0.0, |piece| to_f32(piece.width)),
        height: pieces
            .iter()
            .copied()
            .flatten()
            .map(|piece| to_f32(piece.height))
            .fold(0.0, f32::max),
    };
    let right = look
        .cap_right
        .as_ref()
        .map(|cap| sized(cap, start + bar.width));
    BarParts { left, bar, right }
}

/// A step of a bar the skin builds from gauges stacked over one another,
/// each its own colour: one whose fill starts left of its box and is wider
/// than the box, as each part of the Velious skin's hit point bars past its
/// first fifth is. Its fill shows whole, from the bar's start to the level,
/// only while the level ends past the box's left edge, so the highest step
/// the level reaches colours the whole filled part (inferred from how the
/// project owner saw the official client; a recording item). Decided from
/// the gauge alone.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub(crate) struct Step {
    /// How far along the bar the box starts, as a fraction of the bar.
    from: f32,
}

impl Step {
    /// The step a gauge is, if it is one.
    fn of(gauge: &Gauge, parts: &BarParts) -> Option<Self> {
        let fill = gauge.look.fill.as_ref()?;
        (parts.bar.x < 0.0 && to_f32(fill.width) > gauge.area.width).then_some(Self {
            from: -parts.bar.x / parts.bar.width,
        })
    }

    /// Whether the fill shows at this fraction: once the level ends past
    /// the box's left edge. Both are fractions of the bar, so at an exact
    /// step they are equal and the lower colour shows.
    fn shows(self, fraction: f32) -> bool {
        fraction > self.from
    }
}

/// A gauge: its text, then its bar, filled as far as its fraction. The
/// gauge cuts off whatever lies outside it, as the skins expect (inferred):
/// both skins move the pet gauge's text out of its two pixel high box. A
/// [`Step`]'s fill is the one thing that crosses its box's sides, drawn
/// between what lies under it and over it, both still cut.
fn gauge(
    window: &mut ChildSpawnerCommands,
    art: &mut crate::sheets::Art,
    gauge: &Gauge,
    inside: &Area,
) {
    gauge_showing(
        window,
        art,
        gauge,
        inside,
        gauge.eq_type.map_or(Shows::Fill(0), Shows::Fill),
    );
}

/// A gauge whose fill shows this.
fn gauge_showing(
    window: &mut ChildSpawnerCommands,
    art: &mut crate::sheets::Art,
    gauge: &Gauge,
    inside: &Area,
    fill: Shows,
) {
    let area = gauge.area;
    let parts = bar_parts(gauge);
    let step = Step::of(gauge, &parts);
    let mut root = window.spawn(Node {
        overflow: if step.is_some() {
            Overflow::clip_y()
        } else {
            Overflow::clip()
        },
        ..at(
            inside.x + area.x,
            inside.y + area.y,
            area.width,
            area.height,
        )
    });
    if fill == Shows::SongTime {
        // A click seeks the song to where it lands.
        root.insert((
            Interaction::default(),
            bevy::ui::RelativeCursorPosition::default(),
            crate::music_player::SongTimer,
        ));
    }
    if let Some(shows) = gauge.eq_type.and_then(owned_gauge) {
        root.insert((shows, Visibility::Hidden));
    }
    root.with_children(|root| {
        if step.is_none() {
            gauge_layer(root, art, gauge, &parts, (Layer::Whole, fill));
            return;
        }
        let cut = || Node {
            overflow: Overflow::clip(),
            ..at(0.0, 0.0, area.width, area.height)
        };
        root.spawn(cut())
            .with_children(|under| gauge_layer(under, art, gauge, &parts, (Layer::Under, fill)));
        gauge_layer(root, art, gauge, &parts, (Layer::Fill(step), fill));
        root.spawn(cut())
            .with_children(|over| gauge_layer(over, art, gauge, &parts, (Layer::Over, fill)));
    });
}

/// The pieces of a gauge one drawing pass puts down.
#[derive(Clone, Copy)]
enum Layer {
    /// Everything, in order: the text, the background, the fill, the lines
    /// and the ends.
    Whole,
    /// The text and the background.
    Under,
    /// The fill alone, a step's.
    Fill(Option<Step>),
    /// The lines and the ends.
    Over,
}

/// Retains the skin tint while native negative gauge values use a grey line.
#[derive(Component)]
pub(crate) struct LinesFillTint(u32, Color);

/// Both fill layers clip their natural artwork to the live value.
fn gauge_fill(
    bar: &mut ChildSpawnerCommands,
    art: &mut crate::sheets::Art,
    gauge: &Gauge,
    piece: &Piece,
    (shows, tint, step): (Shows, Option<[u8; 3]>, Option<Step>),
) {
    let mut node = bar.spawn((
        shows,
        Node {
            position_type: PositionType::Absolute,
            left: px(0),
            top: px(0),
            width: percent(0),
            height: px(piece.height),
            overflow: Overflow::clip(),
            ..default()
        },
    ));
    if let Some(step) = step {
        node.insert(step);
    }
    node.with_children(|fill| {
        if let Some(mut image) = art.cut(piece) {
            image.color = tint.map_or(Color::WHITE, rgb);
            let mut image = fill.spawn((
                image,
                at(0.0, 0.0, to_f32(piece.width), to_f32(piece.height)),
            ));
            if let Shows::LinesFill(kind) = shows {
                image.insert(LinesFillTint(kind, tint.map_or(Color::WHITE, rgb)));
            }
            if shows == Shows::Fill(1) {
                image.insert(HpFillTint(tint.map_or(Color::WHITE, rgb)));
            }
            if shows == Shows::Fill(8) && gauge.area.width > 0.0 && gauge.area.height > 0.0 {
                image.insert(crate::breath::NativeGauge);
            }
        }
    });
}

/// Puts down a gauge's pieces of this layer, each where the skin starts it.
fn gauge_layer(
    parent: &mut ChildSpawnerCommands,
    art: &mut crate::sheets::Art,
    gauge: &Gauge,
    parts: &BarParts,
    (layer, fill_shows): (Layer, Shows),
) {
    let look = &gauge.look;
    let natural = |piece: &Piece| at(0.0, 0.0, to_f32(piece.width), to_f32(piece.height));
    let placed = |place: Area| at(place.x, place.y, place.width, place.height);
    let (under, fill, over) = match layer {
        Layer::Whole => (true, Some(None), true),
        Layer::Under => (true, None, false),
        Layer::Fill(step) => (false, Some(step), false),
        Layer::Over => (false, None, true),
    };
    if under && let Some(kind) = gauge.eq_type {
        let ink = gauge.text_color.map_or(theme::INK_BRIGHT, rgb);
        let (x, y) = gauge.text_offset;
        if kind != 6 {
            parent.spawn((
                Shows::GaugeText(kind),
                theme::text("", Size::Small, ink),
                at(x, y, gauge.area.width, 12.0),
                TextLayout::new(Justify::Left, LineBreak::NoWrap),
            ));
        } else if (-gauge.area.width..gauge.area.width).contains(&x) {
            // Some skins park the gauge's name outside it and supply a
            // separate label. Leave that gauge name hidden.
            super::target::centered_line(
                parent,
                at(0.0, y, gauge.area.width, 12.0),
                (
                    Shows::GaugeText(kind),
                    Text::default(),
                    theme::bold_font(Size::Small),
                    TextColor(ink),
                ),
            );
        }
    }
    parent.spawn(placed(parts.bar)).with_children(|bar| {
        if under && let Some(piece) = &look.background {
            picture(bar, art, piece, natural(piece));
        }
        if let (Some(step), Some(piece)) = (fill, &look.fill) {
            gauge_fill(bar, art, gauge, piece, (fill_shows, gauge.fill_tint, step));
        }
        if over && let Some(piece) = &look.lines {
            picture(bar, art, piece, natural(piece));
        }
        if over
            && gauge.draw_lines_fill
            && let Some(piece) = &look.lines_fill
            && let Some(kind) = gauge.eq_type
        {
            gauge_fill(
                bar,
                art,
                gauge,
                piece,
                (Shows::LinesFill(kind), gauge.lines_fill_tint, None),
            );
        }
    });
    if over {
        for (piece, place) in [(&look.cap_left, parts.left), (&look.cap_right, parts.right)] {
            if let (Some(piece), Some(place)) = (piece, place) {
                picture(parent, art, piece, placed(place));
            }
        }
    }
}

/// What a loot, merchant or spellbook window's label shows: the corpse's
/// or the merchant's name, the chosen item's name or price, or a spell's
/// name or a page's number on the spellbook's open pages.
fn window_label(owner: WindowId, name: &str) -> Option<Shows> {
    if owner == WindowId::Spellbook {
        return match name {
            "SBW_LeftPageNum" => Some(Shows::BookPage(false)),
            "SBW_RightPageNum" => Some(Shows::BookPage(true)),
            _ => name
                .strip_prefix("SBW_SpellName")
                .and_then(|place| place.parse::<u8>().ok())
                .filter(|place| usize::from(*place) < crate::spellbook::PLACES)
                .map(Shows::BookName),
        };
    }
    if owner == WindowId::Raid {
        return match name {
            "RAID_PlayerCountLabel" => Some(Shows::RaidCount),
            "RAID_LevelAverageLabel" => Some(Shows::RaidLevel),
            _ => None,
        };
    }
    if owner == WindowId::Group {
        return name
            .strip_prefix("GW_HPPercLabel")
            .and_then(|place| place.parse::<usize>().ok())
            .filter(|place| (1..=5).contains(place))
            .map(|place| Shows::MemberPercent(place - 1));
    }
    Some(match (owner, name) {
        (WindowId::Loot, "LW_CorpseName") => Shows::Corpse,
        (WindowId::Merchant, "MW_MerchantName") => Shows::Merchant,
        (WindowId::Merchant, "MW_SelectedItemLabel") => Shows::ChosenName,
        (WindowId::Merchant, "MW_SelectedPriceLabel") => Shows::ChosenPrice,
        _ => return None,
    })
}

/// The training window's practice points or carried coin value.
fn training_label(owner: WindowId, name: &str) -> Option<Shows> {
    match name {
        "TRNW_PracticeCount" if owner == WindowId::Training => Some(Shows::PracticePoints),
        _ if owner == WindowId::Training => name
            .strip_prefix("TRNW_CoinCount")
            .and_then(|index| index.parse::<usize>().ok())
            .and_then(|index| Coin::ALL.get(index))
            .map(|coin| Shows::Coins(CoinPlace::Purse, *coin)),
        _ => None,
    }
}

/// A label: fixed text, or what its number says it shows; a bag's window
/// names its bag.
#[allow(
    clippy::too_many_lines,
    reason = "Keep the skin label's mutually exclusive roles together"
)]
fn label(
    window: &mut ChildSpawnerCommands,
    name: &str,
    label: &Label,
    inside: &Area,
    owner: WindowId,
) {
    // The Tip of the Day window hides its "Don't show this tip again"
    // label with its box (read eq-1dl follow-up 4).
    if (owner, name) == (WindowId::Tips, "TIP_NoShowThisLabel") {
        return;
    }
    if label.client_value == Some(eq_client_assets::sidl::LabelValue::ExperiencePercent) {
        aligned_in(
            window,
            label_node(label, inside),
            label.align,
            (
                Shows::ExperiencePercent,
                theme::text(
                    "",
                    font(label.font),
                    label.color.map_or(theme::INK_BRIGHT, rgb),
                ),
            ),
            owner
                .is_chat()
                .then(|| label.anchors.map(reflow::Geometry))
                .flatten(),
        );
        return;
    }

    let bag = match owner {
        WindowId::Bag(bag) if name == "Container_Label" => {
            Some(items::BagPart::Name(InventorySlot(bag)))
        }
        WindowId::WorldContainer if name == "Container_Label" => Some(items::BagPart::WorldName),
        _ => None,
    };
    let banker = owner == WindowId::Bank && name == "BW_BankerName";
    let partner = matches!(
        (owner, name),
        (WindowId::Give, "GVW_NPCName") | (WindowId::Trade, "TRDW_HisName")
    );
    // The player's own name in the trade window, lit once they click Trade.
    let trader = owner == WindowId::Trade && name == "TRDW_MyName";
    if (owner, name) == (WindowId::Options, "OGP_CurrentFont") {
        aligned_in(
            window,
            label_node(label, inside),
            label.align,
            (
                crate::theme::CurrentFont,
                theme::text("", font(label.font), theme::INK_BRIGHT),
            ),
            None::<reflow::Geometry>,
        );
        return;
    }
    if owner == WindowId::MusicPlayer
        && let Some(part) = crate::music_player::Clock::of(name)
    {
        aligned_in(
            window,
            label_node(label, inside),
            label.align,
            (
                part,
                theme::text(
                    "",
                    font(label.font),
                    label.color.map_or(theme::INK_BRIGHT, rgb),
                ),
            ),
            None::<reflow::Geometry>,
        );
        return;
    }
    if owner == WindowId::RaidOptions && name == "RAIDOPTIONS_CurrentLootType" {
        aligned_in(
            window,
            label_node(label, inside),
            label.align,
            (
                crate::raid::details::Mode,
                theme::text(
                    "",
                    font(label.font),
                    label.color.map_or(theme::INK_BRIGHT, rgb),
                ),
            ),
            None::<reflow::Geometry>,
        );
        return;
    }
    let named = window_label(owner, name);
    // The Training window's practice points and the coins the player carries.
    let counted = training_label(owner, name);
    // The book window's page numbers.
    let page_number = match (owner, name) {
        (WindowId::Book, "BOOK_Page0Number") => Some(0),
        (WindowId::Book, "BOOK_Page1Number") => Some(1),
        _ => None,
    };
    let social_page = owner == WindowId::ActionsWindow && name == "ASP_CurrentSocialPageLabel";
    let hotbar_page = owner == WindowId::Actions && name == "HB_CurrentPageLabel";
    // The bug report's place and target, and the feedback window's name.
    let reported = crate::report_windows::ReportLabel::of(name, owner);
    let filled = label.eq_type.is_some()
        || reported.is_some()
        || bag.is_some()
        || banker
        || partner
        || trader
        || named.is_some()
        || counted.is_some()
        || page_number.is_some()
        || hotbar_page
        || social_page;
    let words = if filled { "" } else { label.text.as_str() };
    let size = font(label.font);
    let ink = label.color.map_or(theme::INK_BRIGHT, rgb);
    let node = label_node(label, inside);
    if owner == WindowId::Target && label.eq_type == Some(28) {
        super::target::centered_line(
            window,
            node,
            (
                Shows::Label(28),
                Text::new(words),
                theme::bold_font(size),
                TextColor(ink),
            ),
        );
        return;
    }
    let text = theme::text(words, size, ink);
    let geometry = owner
        .is_chat()
        .then(|| label.anchors.map(reflow::Geometry))
        .flatten();
    match (label.eq_type, bag) {
        _ if social_page => aligned_in(
            window,
            node,
            label.align,
            (text, crate::socials::page::Number),
            geometry,
        ),
        _ if hotbar_page => aligned_in(
            window,
            node,
            label.align,
            (text, hotbar::page::Number),
            geometry,
        ),
        (Some(6), _) => stamina_label(
            window,
            node,
            label.align,
            (text, numbered_label(owner, 6)),
            geometry,
        ),
        (Some(kind), _) => aligned_in(
            window,
            node,
            label.align,
            (text, numbered_label(owner, kind)),
            geometry,
        ),
        (None, Some(bag)) => aligned_in(window, node, label.align, (text, bag), geometry),
        (None, None) if banker => {
            aligned_in(window, node, label.align, (text, Shows::Banker), geometry);
        }
        (None, None) if let Some(side) = page_number => {
            aligned_in(
                window,
                node,
                label.align,
                (text, super::reading::Text::Number(side)),
                geometry,
            );
        }
        (None, None) if let Some(shows) = counted => {
            aligned_in(window, node, label.align, (text, shows), geometry);
        }
        (None, None) if partner => {
            aligned_in(window, node, label.align, (text, Shows::Partner), geometry);
        }
        (None, None) if trader => {
            aligned_in(window, node, label.align, (text, Shows::Trader), geometry);
        }
        (None, None) if let Some(shows) = named => {
            // A book name's authored top follows its icon. Some skins give
            // individual rows taller text boxes even when NoWrap is set;
            // centering in those boxes shifts only those names down a row.
            let vertical = if matches!(shows, Shows::BookName(_)) && !label.wraps {
                AlignItems::FlexStart
            } else {
                AlignItems::Center
            };
            aligned_vertically(window, node, label.align, (text, shows), geometry, vertical);
        }
        (None, None) if let Some(reported) = reported => {
            aligned_in(window, node, label.align, (text, reported), geometry);
        }
        (None, None) => plain_label(window, name, label, text, node, geometry, owner),
    }
}

/// Resolves a skin's numeric label, including its buff and gem name bindings.
fn numbered_label(owner: WindowId, kind: u32) -> Shows {
    if let Some((effects, index)) = buff_label(owner, Some(kind)) {
        Shows::BuffName(effects, index)
    } else if let Some(gem) = gem_label(kind) {
        Shows::GemName(gem)
    } else {
        Shows::Label(kind)
    }
}

/// The authored label rectangle, including its wrapping anchor policy.
pub(crate) fn label_node(label: &Label, inside: &Area) -> Node {
    let area = label.anchors.map_or(label.area, |anchors| {
        anchors.within(inside.width, inside.height)
    });
    let mut node = at(
        inside.x + area.x,
        inside.y + area.y,
        area.width,
        area.height,
    );
    // Wrapping words in a box stretching down the window start at its top.
    if line_at_top(label.anchors, label.wraps) {
        node.height = Val::Auto;
    }
    node
}

/// Draws a label with no live domain binding, including option slider values.
fn plain_label(
    window: &mut ChildSpawnerCommands,
    name: &str,
    label: &Label,
    text: impl Bundle,
    node: Node,
    geometry: Option<reflow::Geometry>,
    owner: WindowId,
) {
    if owner == WindowId::Options
        && let Some(channels) = color_picker::binding(name)
    {
        color_picker::draw_swatch(window, owner, channels, node, font(label.font));
        return;
    }
    match controls::value_label(name, owner) {
        Some(controls::ValueLabel::Shows(level)) => aligned_in(
            window,
            node,
            label.align,
            (text, controls::LevelValue(level)),
            geometry,
        ),
        Some(controls::ValueLabel::Filter(category)) => aligned_in(
            window,
            node,
            label.align,
            (text, crate::options::FilterValue(category)),
            geometry,
        ),
        Some(controls::ValueLabel::FilterNote) => aligned_in(
            window,
            node,
            label.align,
            (text, crate::options::FilterNote),
            geometry,
        ),
        Some(controls::ValueLabel::Blank) => aligned_in(
            window,
            node,
            label.align,
            theme::text("", font(label.font), theme::INK_DIM),
            geometry,
        ),
        None if label.wraps => wrapped_in(window, node, label.align, text, geometry),
        None => aligned_in(window, node, label.align, text, geometry),
    }
}

/// Text whose skin label says `NoWrap` false: its words wrap within the
/// label's width from the box's top, aligned as the skin aligns them. A
/// label that says nothing stays on one line, as the program's label loader
/// seeds `NoWrap` true (0x5d4bc3).
fn wrapped_in(
    window: &mut ChildSpawnerCommands,
    mut node: Node,
    align: Align,
    text: impl Bundle,
    geometry: Option<reflow::Geometry>,
) {
    let justify = match align {
        Align::Left => Justify::Left,
        Align::Center => Justify::Center,
        Align::Right => Justify::Right,
    };
    node.align_items = AlignItems::FlexStart;
    node.overflow = Overflow::clip();
    let mut drawn = window.spawn(node);
    if let Some(geometry) = geometry {
        drawn.insert(geometry);
    }
    drawn.with_child((
        text,
        TextLayout::new(justify, LineBreak::WordBoundary),
        Node {
            width: percent(100),
            ..default()
        },
    ));
}

/// Whether a label's text sits at the top of its box: one whose words wrap
/// in a box stretching down its window, from its top to near its foot, as
/// the merchant window's name, which the skins follow with the list just
/// under that top (inferred, recording item 6.220). Any other box,
/// including a one-line row filling its container, centres its line.
fn line_at_top(anchors: Option<Anchors>, wraps: bool) -> bool {
    wraps
        && anchors.is_some_and(|anchors| {
            matches!(
                (anchors.top, anchors.bottom),
                (Anchor::Start(_), Anchor::End(_))
            )
        })
}

/// Text in a box the skin sizes, aligned in it as the skin aligns it, on
/// one line in the middle of the box's height.
pub(crate) fn aligned(
    window: &mut ChildSpawnerCommands,
    node: Node,
    align: Align,
    text: impl Bundle,
) {
    aligned_in(window, node, align, text, None);
}

/// Help belongs to the authored value box, including space around its glyphs.
fn stamina_label(
    window: &mut ChildSpawnerCommands,
    mut node: Node,
    align: Align,
    text: impl Bundle,
    geometry: Option<reflow::Geometry>,
) {
    node.justify_content = match align {
        Align::Left => JustifyContent::FlexStart,
        Align::Center => JustifyContent::Center,
        Align::Right => JustifyContent::FlexEnd,
    };
    node.align_items = AlignItems::Center;
    node.overflow = Overflow::clip();
    let mut drawn = window.spawn((
        node,
        Interaction::None,
        // Preserve the ordinary label container's blocking of controls behind it.
        bevy::ui::FocusPolicy::Block,
        crate::tooltip::Tooltip("Stamina. ~ marks an estimate from known stats.".into()),
    ));
    if let Some(geometry) = geometry {
        drawn.insert(geometry);
    }
    drawn.with_child((
        text,
        TextLayout::new(Justify::Left, LineBreak::NoWrap),
        bevy::ui::FocusPolicy::Pass,
    ));
}

fn aligned_in(
    window: &mut ChildSpawnerCommands,
    node: Node,
    align: Align,
    text: impl Bundle,
    geometry: Option<reflow::Geometry>,
) {
    aligned_vertically(window, node, align, text, geometry, AlignItems::Center);
}

fn aligned_vertically(
    window: &mut ChildSpawnerCommands,
    mut node: Node,
    align: Align,
    text: impl Bundle,
    geometry: Option<reflow::Geometry>,
    vertical: AlignItems,
) {
    node.justify_content = match align {
        Align::Left => JustifyContent::FlexStart,
        Align::Center => JustifyContent::Center,
        Align::Right => JustifyContent::FlexEnd,
    };
    // Ordinary labels, including gem names, center in their own boxes.
    // Spellbook names instead follow their authored row tops.
    node.align_items = vertical;
    node.overflow = Overflow::clip();
    let mut drawn = window.spawn(node);
    if let Some(geometry) = geometry {
        drawn.insert(geometry);
    }
    drawn.with_child((text, TextLayout::new(Justify::Left, LineBreak::NoWrap)));
}

/// A piece of the skin, stretched over this node.
pub(crate) fn picture(
    parent: &mut ChildSpawnerCommands,
    art: &mut crate::sheets::Art,
    piece: &Piece,
    node: Node,
) {
    if let Some(image) = art.cut(piece) {
        parent.spawn((image, node));
    }
}

/// A node at this place and size in its parent.
pub(crate) fn at(x: f32, y: f32, width: f32, height: f32) -> Node {
    Node {
        position_type: PositionType::Absolute,
        left: px(x),
        top: px(y),
        width: px(width.max(0.0)),
        height: px(height.max(0.0)),
        ..default()
    }
}

/// The client's size for one of the official client's fonts.
pub(crate) const fn font(number: Option<u8>) -> Size {
    match number {
        None | Some(0..=1) => Size::Small,
        Some(2) => Size::Body,
        Some(3) => Size::Label,
        Some(_) => Size::Heading,
    }
}

pub(crate) fn rgb([red, green, blue]: [u8; 3]) -> Color {
    Color::srgb_u8(red, green, blue)
}

#[allow(clippy::cast_precision_loss, reason = "texture sizes are small")]
const fn to_f32(value: u32) -> f32 {
    value as f32
}

#[cfg(test)]
mod tests;
