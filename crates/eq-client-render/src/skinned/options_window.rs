//! The Options window's buttons, and the Advanced Display window's: the
//! skin's checkboxes for the options this client keeps, the chat colour
//! swatches, the filter buttons and the few that act at once.
use super::controls::{RUN_SPEED_SLIDER, RUN_SPEED_VALUE, UI_SCALE_SLIDER, UI_SCALE_VALUE};
use super::{Bound, SkinButton, SkinWindow, bindings::option_checkbox, color_picker, option_lists};
use crate::controls_base::Button;
use crate::windows::WindowId;
use bevy::prelude::*;
use eq_client_core::corpses::ConsentAudience;
use eq_client_core::options::{DisplayChoice, Level};

/// A server-owned corpse auto-consent checkbox, greyed where the session
/// does not report it.
fn auto_consent(audience: ConsentAudience) -> Bound {
    Bound::carries(crate::options::AutoConsent(audience))
        .and(crate::outbox::Needs::AutoConsent(audience))
}

/// The Options window's sliders this client keeps settings for, with the
/// labels that show their values, by screen ID.
const LEVEL_SLIDERS: [(&str, &str, Level); 17] = [
    (
        "ODP_FadeDelaySlider",
        "ODP_FadeDelayValueLabel",
        Level::FadeDelay,
    ),
    (
        "ODP_FadeDurationSlider",
        "ODP_FadeDurationValueLabel",
        Level::FadeDuration,
    ),
    (
        "ODP_WindowAlphaSlider",
        "ODP_WindowAlphaValueLabel",
        Level::WindowAlpha,
    ),
    (
        "ODP_FadeToAlphaSlider",
        "ODP_FadeToAlphaValueLabel",
        Level::FadeToAlpha,
    ),
    (
        "ODP_ClipPlaneSlider",
        "ODP_ClipPlaneValueLabel",
        Level::ClipPlane,
    ),
    (
        "ODP_MaxFPSSlider",
        "ODP_MaxFPSSliderValueLabel",
        Level::MaxFps,
    ),
    (
        "OMP_MouseSensitivitySlider",
        "OMP_MouseSensitivityValueLabel",
        Level::MouseSensitivity,
    ),
    (
        "ODP_SpellParticlesOpacitySlider",
        "ODP_SpellParticlesOpacityValueLabel",
        Level::SpellParticleOpacity,
    ),
    (
        "ODP_EnvironmentParticlesOpacitySlider",
        "ODP_EnvironmentParticlesOpacityValueLabel",
        Level::EnvironmentParticleOpacity,
    ),
    (
        "ODP_ActorParticlesOpacitySlider",
        "ODP_ActorParticlesOpacityValueLabel",
        Level::ActorParticleOpacity,
    ),
    ("ODP_GammaSlider", "ODP_GammaValueLabel", Level::Gamma),
    (
        "ODP_LODBiasSlider",
        "ODP_LODBiasSliderValueLabel",
        Level::LodBias,
    ),
    (UI_SCALE_SLIDER, UI_SCALE_VALUE, Level::UiScale),
    (RUN_SPEED_SLIDER, RUN_SPEED_VALUE, Level::RunSpeed),
    (
        "OGP_SoundVolumeSlider",
        "OGP_SoundVolumeValueLabel",
        Level::SoundVolume,
    ),
    (
        "OGP_SoundRealismSlider",
        "OGP_SoundRealismValueLabel",
        Level::SoundRealism,
    ),
    (
        "OGP_MusicVolumeSlider",
        "OGP_MusicVolumeValueLabel",
        Level::MusicVolume,
    ),
];

/// How the Options window binds its skin's buttons.
pub(crate) struct Skin;

impl SkinWindow for Skin {
    // Titanium's has one fixed size: labelled departure `options-resizes`.
    fn resizing(&self) -> Option<super::Resizing> {
        Some(super::Resizing::Declared)
    }

    /// A colour the player may change shows as its swatch.
    fn plain_label(
        &self,
        name: &str,
        owner: WindowId,
        window: &mut ChildSpawnerCommands<'_>,
        node: &Node,
        size: crate::theme::Size,
    ) -> bool {
        let Some(channels) = color_picker::binding(name) else {
            return false;
        };
        color_picker::draw_swatch(window, owner, channels, node.clone(), size);
        true
    }

    fn tabs(&self) -> Option<super::TabRules> {
        Some(super::TabRules {
            wraps: true,
            ..Default::default()
        })
    }

    /// The authored pages first, then any missing client controls.
    fn pages(
        &self,
        tabs: &eq_client_assets::sidl::TabBox,
        size: Vec2,
    ) -> Option<Vec<eq_client_assets::sidl::Page>> {
        let mut pages = super::extensions::options_pages(tabs, size);
        let width = super::extensions::page_client_width(size.x, tabs.page_frame.as_ref());
        super::pack_options::append(&mut pages, width);
        Some(pages)
    }

    fn slider(&self, id: &str, _owner: WindowId) -> Option<super::Sets> {
        LEVEL_SLIDERS
            .iter()
            .find(|(slider, _, _)| *slider == id)
            .map(|(_, _, level)| super::Sets::Level(*level))
    }

    fn drop_down(&self, id: &str, _owner: WindowId) -> Option<super::Choosing> {
        use super::Choosing;
        Some(match id {
            "OGP_ItemDroppingCombobox" => Choosing::ItemDropping,
            "OGP_FontSelector" => Choosing::Font,
            "ODP_SkyCombobox" => Choosing::Display(DisplayChoice::Sky),
            "ODP_LoadScreenCombobox" => Choosing::Display(DisplayChoice::LoadingScreen),
            "OGP_PlayerTradeCombobox" => Choosing::PlayerTrade,
            "FilterComboBox" | "OFP_FilterComboBox" => Choosing::FilterMode(None),
            "ODP_SpellParticlesDensityCombobox" => {
                Choosing::OptionLevel(Level::SpellParticleDensity)
            }
            "ODP_EnvironmentParticlesDensityCombobox" => {
                Choosing::OptionLevel(Level::EnvironmentParticleDensity)
            }
            "ODP_ActorParticlesDensityCombobox" => {
                Choosing::OptionLevel(Level::ActorParticleDensity)
            }
            "ODP_SpellParticlesNearClipCombobox" => {
                Choosing::OptionLevel(Level::SpellParticleNearClip)
            }
            "ODP_EnvironmentParticlesNearClipCombobox" => {
                Choosing::OptionLevel(Level::EnvironmentParticleNearClip)
            }
            "ODP_ActorParticlesNearClipCombobox" => {
                Choosing::OptionLevel(Level::ActorParticleNearClip)
            }
            "ODP_SpellParticlesFilterCombobox" => Choosing::OptionLevel(Level::SpellParticleFilter),
            "ODP_ActorParticlesFilterCombobox" => Choosing::OptionLevel(Level::ActorParticleFilter),
            super::controls::KEY_FILTER => Choosing::KeyFilter,
            _ => return super::filters::authored(id).map(|c| Choosing::FilterMode(Some(c))),
        })
    }

    fn list(&self, id: &str, _owner: WindowId) -> Option<super::Listing> {
        use super::Listing;
        match id {
            "ColorChooseList" | "OCP_ColorChooseList" => Some(Listing::ChatColors),
            "FilterList" | "OFP_FilterList" => Some(Listing::FilterCategories),
            super::controls::KEY_LIST => Some(Listing::Keys),
            _ => None,
        }
    }

    /// A slider's value label shows its setting; one of a slider the
    /// client keeps nothing for shows no value, rather than the skin's
    /// sample.
    fn value_label(&self, name: &str) -> Option<super::ValueLabel> {
        use super::ValueLabel;
        if name == super::filters::NOTE_ID {
            return Some(ValueLabel::FilterNote);
        }
        if !name.ends_with("ValueLabel") {
            return None;
        }
        if let Some(category) = super::filters::filter_value(name) {
            return Some(ValueLabel::Filter(category));
        }
        Some(
            LEVEL_SLIDERS
                .iter()
                .find(|(_, label, _)| *label == name)
                .map(|(_, _, level)| *level)
                .map_or(ValueLabel::Blank, ValueLabel::Shows),
        )
    }

    fn label(
        &self,
        name: &str,
        _owner: crate::windows::WindowId,
    ) -> Option<crate::skinned::Labelled> {
        if let Some(line) = super::pack_options::label(name) {
            return Some(line);
        }
        (name == "OGP_CurrentFont").then(|| {
            crate::skinned::Labelled::carries(crate::theme::CurrentFont)
                .first()
                .bright()
        })
    }

    fn button(&self, id: &str, _owner: WindowId) -> Option<Bound> {
        if let Some(button) = super::pack_options::button(id) {
            return Some(button);
        }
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
    fn slider(&self, id: &str, _owner: WindowId) -> Option<super::Sets> {
        match id {
            "ADOW_ActorClipPlaneSlider" => Some(super::Sets::Level(Level::ActorClipPlane)),
            "ADOW_ShadowClipPlaneSlider" => Some(super::Sets::Level(Level::ShadowClipPlane)),
            _ => None,
        }
    }

    fn drop_down(&self, id: &str, _owner: WindowId) -> Option<super::Choosing> {
        use super::Choosing;
        match id {
            "ADOW_SkyReflectionSizeCombobox" => {
                Some(Choosing::Display(DisplayChoice::SkyReflectionSize))
            }
            "ADOW_SkyUpdateIntervalCombobox" => {
                Some(Choosing::Display(DisplayChoice::SkyUpdateInterval))
            }
            _ => None,
        }
    }

    fn button(&self, id: &str, _owner: WindowId) -> Option<Bound> {
        Some(option_checkbox(id).map_or_else(Bound::nothing, crate::options::skin_checkbox))
    }
}
