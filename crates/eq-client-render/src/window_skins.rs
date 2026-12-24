//! How each window binds the controls its skin draws. This is the one table
//! that names every window's module: the skin toolkit takes it as it is
//! ([`crate::skinned::Skins`]) and names none.
use crate::skinned::{self, SkinWindow, Skins};
use crate::windows::WindowId;

/// The windows of the app.
pub(crate) const fn all() -> Skins {
    Skins::new(skin, crate::item_slots::slot)
}

/// The module that answers for a window; one with no controls of its own
/// binds nothing.
fn skin(id: WindowId) -> &'static dyn SkinWindow {
    match id {
        WindowId::Chat | WindowId::ChatGroup(_) => &crate::chat::boxes::Skin,
        WindowId::BazaarSearch => &crate::bazaar::Skin,
        WindowId::AlternateAdvancement => &crate::purchases::aa_skin::Skin,
        WindowId::Map => &crate::map::Skin,
        WindowId::MapToolbar => &crate::map::ToolbarSkin,
        WindowId::EditLabel => &crate::map::LabelSkin,
        WindowId::ColorPicker => &crate::map::PickerSkin,
        WindowId::Alarm => &crate::alarm::Skin,
        WindowId::Story => &crate::story::Skin,
        WindowId::Help => &crate::help::Skin,
        WindowId::Tips => &crate::tips::Skin,
        WindowId::MusicPlayer => &crate::music_player::Skin,
        WindowId::FileSelection => &crate::file_window::Skin,
        WindowId::TextEntry => &crate::text_entry::Skin,
        WindowId::Bandolier => &crate::bandolier::Skin,
        WindowId::Friends => &crate::contacts::window::Skin,
        WindowId::BugReport | WindowId::Feedback => &crate::report_windows::Skin,
        WindowId::SocialEdit => &crate::socials::editor::Skin,
        WindowId::Loot | WindowId::Merchant => &crate::trade::Skin,
        WindowId::Inventory => &crate::inventory::Skin,
        WindowId::Quantity => &crate::inventory::quantity::Skin,
        WindowId::Item => &crate::items::Skin,
        WindowId::Training => &crate::training::Skin,
        WindowId::TaskOffer => &crate::task_offer::Skin,
        WindowId::TaskJournal => &crate::task_journal::Skin,
        WindowId::Confirmation => &crate::confirm::Skin,
        WindowId::PetInfo => &crate::pet::Skin,
        WindowId::Group => &crate::group::Skin,
        WindowId::Player => &crate::target::health::Player,
        WindowId::Raid => &crate::raid::Skin,
        WindowId::RaidOptions => &crate::raid::colors::Skin,
        WindowId::Spellbook => &crate::spellbook::skinned::Skin,
        WindowId::CharacterSelect => &crate::character_select::Skin,
        WindowId::Selector => &crate::windows::selector::Skin,
        WindowId::Tracking => &crate::tracking::skin::Skin,
        WindowId::Effects => &crate::buffs::Skin(eq_client_core::buffs::EffectWindow::Long),
        WindowId::ShortEffects => &crate::buffs::Skin(eq_client_core::buffs::EffectWindow::Short),
        WindowId::Actions => &crate::hud::hotbar::Skin,
        WindowId::Book => &crate::reading::Skin,
        WindowId::Bank => &crate::coins::BankSkin,
        WindowId::Give | WindowId::Trade => &crate::give::Skin,
        WindowId::LoadSkin => &crate::load_skin::browser::Skin,
        WindowId::ActionsWindow => &crate::actions_window::Skin,
        WindowId::Bag(_) | WindowId::WorldContainer => &crate::item_slots::BagSkin,
        WindowId::Spells => &crate::spell_gems::Skin,
        WindowId::Options => &crate::options_windows::Skin,
        WindowId::AdvancedDisplay => &crate::options_windows::AdvancedSkin,
        WindowId::Target | WindowId::TargetOfTarget => &crate::target::Skin,
        WindowId::Compass => &crate::compass::Skin,
        WindowId::Note => &crate::reading::NoteSkin,
        WindowId::PlayerNotes => &crate::player_notes::Skin,
        WindowId::Guild => &crate::guild::Skin,
        WindowId::Skills | WindowId::SkillSelect => &crate::skills::Skin,
        _ => &skinned::Plain,
    }
}

/// A window with what its module says of its skin, for a test.
#[cfg(test)]
pub(crate) fn owner(id: WindowId) -> skinned::Owner {
    all().owner(id)
}
