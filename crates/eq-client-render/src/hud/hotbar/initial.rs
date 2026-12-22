//! One-time profile seeding, separate from saved-file parsing and ordinary defaults.
use super::Pages;
use crate::profile_files::CharacterProfile;
use eq_client_core::hotbar::{Hotbar, PAGES, SLOTS};

pub(super) const EMPTY: Pages = Pages([Hotbar([None; SLOTS]); PAGES]);

pub(super) fn load(
    settings: &crate::ViewerConfig,
    world: &eq_client_core::world::ClientWorld,
    profile: &CharacterProfile,
    socials: Option<&crate::socials::State>,
) -> Option<Pages> {
    use eq_client_assets::ui::HotbuttonFile;
    if let Some(official) = settings.official_settings() {
        if !Pages::uses_character_defaults(world.generation()) {
            return Some(
                Pages::official_with_socials(
                    &official.hotbutton_pages(&profile.character, &profile.world),
                    |slot| socials?.imported_id(slot),
                )
                .unwrap_or_default(),
            );
        }
        match official.hotbutton_file(&profile.character, &profile.world) {
            HotbuttonFile::Present(entries) => {
                return Some(
                    Pages::official_with_socials(&entries, |slot| socials?.imported_id(slot))
                        .unwrap_or(EMPTY),
                );
            }
            HotbuttonFile::Unavailable => return None,
            HotbuttonFile::Absent => {}
        }
    }
    let player = world.player()?;
    let class = player.class.and_then(|id| u8::try_from(id).ok());
    Pages::for_character(world.generation(), class, player.race)
}
