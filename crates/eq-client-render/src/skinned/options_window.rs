//! The Options window's buttons, and the Advanced Display window's: the
//! skin's checkboxes for the options this client keeps, the chat colour
//! swatches, the filter buttons and the few that act at once.
use super::{Bound, SkinButton, SkinWindow, bindings::option_checkbox, color_picker, option_lists};
use crate::windows::WindowId;
use bevy::prelude::*;
use eq_client_core::corpses::ConsentAudience;

/// A server-owned corpse auto-consent checkbox, greyed where the session
/// does not report it.
fn auto_consent(audience: ConsentAudience) -> Bound {
    Bound::carries(crate::options::AutoConsent(audience))
        .and(crate::outbox::Needs::AutoConsent(audience))
}

/// How the Options window binds its skin's buttons.
pub(crate) struct Skin;

impl SkinWindow for Skin {
    fn button(&self, id: &str, _owner: WindowId) -> Option<Bound> {
        if let Some(kind) = super::colors::authored_kind(id) {
            return Some(Bound::makes(("ChatColor", kind), move || {
                color_picker::Swatch::chat(kind)
            }));
        }
        Some(match id {
            "ODP_SetWindowedButton" => {
                Bound::makes("Windowed", || crate::window_mode::SetFullscreen(false))
            }
            "ODP_SetFullscreenButton" => {
                Bound::makes("Fullscreen", || crate::window_mode::SetFullscreen(true))
            }
            "ODP_AdvancedButton" => super::toggles(WindowId::AdvancedDisplay),
            "OGP_ChangeFont" => Bound::makes("AcceptFont", || crate::theme::ApplyFont),
            "OGP_LoadSkinButton" => {
                Bound::makes("SkinBrowser", || crate::skin::browser::Action::Open)
            }
            "OKP_DefaultKeysButton" => {
                Bound::makes("ReloadKeys", || crate::keys::bindings::ReloadDefaults)
            }
            "OGP_LootAutosplitCheckbox" => super::runs("/autosplit"),
            "OGP_AutoConsentGroupCheckbox" => auto_consent(ConsentAudience::Group),
            "OGP_AutoConsentRaidCheckbox" => auto_consent(ConsentAudience::Raid),
            "OGP_AutoConsentGuildCheckbox" => auto_consent(ConsentAudience::Guild),
            "OGP_AnonymousCheckbox" => super::runs("/anonymous"),
            "OGP_RoleplayingCheckbox" => super::runs("/roleplay"),
            "OCP_UserColorDefault" | "UserColorDefault" => {
                Bound::makes("ResetColors", || color_picker::ResetColors)
            }
            "OCP_UserColorChange" | "UserColorChange" => {
                Bound::new("ChangeColor", |drawn, site| {
                    drawn.insert((
                        Button,
                        option_lists::ChangeColor,
                        color_picker::Swatch::selected(),
                        SkinButton(site.button.look.clone()),
                    ));
                })
            }
            super::qol::OUTLINE_TRACKED => {
                Bound::makes("OutlineTracked", || crate::map::OutlineCheckbox)
            }
            _ => match super::filters::filter_button(id) {
                Some(category) => Bound::carries(crate::options::FilterButton(category)),
                None => {
                    option_checkbox(id).map_or_else(Bound::nothing, crate::options::skin_checkbox)
                }
            },
        })
    }
}

/// How the Advanced Display window binds its skin's checkboxes.
pub(crate) struct AdvancedSkin;

impl SkinWindow for AdvancedSkin {
    fn button(&self, id: &str, _owner: WindowId) -> Option<Bound> {
        Some(option_checkbox(id).map_or_else(Bound::nothing, crate::options::skin_checkbox))
    }
}
