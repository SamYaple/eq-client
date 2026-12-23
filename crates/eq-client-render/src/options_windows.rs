//! The Options window's buttons, and the Advanced Display window's: the
//! skin's checkboxes for the options this client keeps, the chat colour
//! swatches, the filter buttons and the few that act at once.
pub(crate) mod bindings;
pub(crate) mod card_features;
pub(crate) mod color_picker;
pub(crate) mod colors;
pub(crate) mod extensions;
pub(crate) mod filters;
pub(crate) mod key_rows;
mod option_choices;
pub(crate) mod option_lists;
pub(crate) mod pack_options;
pub(crate) mod pack_refresh;
pub(crate) mod qol;

use crate::controls_base::Button;
use crate::skinned::{Bound, SkinButton, SkinWindow};
use crate::{
    chat::commands::{Handled, Line},
    skinned::{SkinPage, Tabs},
    windows::{Shown, Stack, WindowId},
};
use bevy::prelude::*;
use bindings::option_checkbox;
use eq_client_core::corpses::ConsentAudience;
use eq_client_core::options::{DisplayChoice, Level};
use eq_client_state::{ask, asks::Asks};
pub(crate) use key_rows::fill as fill_keys;
pub(crate) use option_choices::{KeyFilter, OptionChoice};
use qol::{RUN_SPEED_SLIDER, RUN_SPEED_VALUE, UI_SCALE_SLIDER, UI_SCALE_VALUE};

/// What the Options windows keep while they are open.
pub(crate) fn state(app: &mut App) {
    app.init_resource::<KeyFilter>()
        .init_resource::<option_lists::Selection>()
        .init_resource::<pack_options::Browser>()
        .init_resource::<color_picker::HexEdit>();
}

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

/// A `/filter`, waiting for [`open_filters`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct FilterPage;
ask!(FilterPage, Replaces, Taken, AnyWorld);

/// `/filter`, which reads no words and sends nothing (eqgame.exe 0x46a245,
/// read R49-2a).
pub(crate) fn command_line(line: &mut Line) -> Option<Handled> {
    line.words("filter").map(|_| line.ask(FilterPage))
}

/// Shows the Options window on its Filters page when `/filter` asks, as the
/// original's `/filter` shows the window and chooses its filter page
/// (eqgame.exe 0x46a245).
pub(crate) fn open_filters(
    mut asks: ResMut<Asks>,
    (mut shown, mut stack): (ResMut<Shown>, ResMut<Stack>),
    mut chosen: ResMut<Tabs>,
    pages: Query<&SkinPage, With<filters::FiltersPage>>,
) {
    if asks.take::<FilterPage>().is_none() {
        return;
    }
    shown.open(WindowId::Options);
    stack.raise(WindowId::Options);
    for page in &pages {
        chosen.choose_page(page);
    }
}

/// How the Options window binds its skin's buttons.
pub(crate) struct Skin;

/// Checked while the group's money is split.
fn split(world: &World, _button: Entity) -> crate::skinned::Standing {
    crate::skinned::Standing::on(
        world
            .resource::<crate::online::OnlineState>()
            .world()
            .auto_split()
            == Some(true),
    )
}

/// Checked while the player is anonymous.
fn anonymous(world: &World, _button: Entity) -> crate::skinned::Standing {
    crate::skinned::Standing::on(listed(world) & 1 != 0)
}

/// Checked while the player roleplays.
fn roleplaying(world: &World, _button: Entity) -> crate::skinned::Standing {
    crate::skinned::Standing::on(listed(world) & 2 != 0)
}

/// How `/who` lists the player, as the server sends it.
fn listed(world: &World) -> u32 {
    let online = world.resource::<crate::online::OnlineState>();
    let player = online.world().player();
    player.map_or(0, |player| player.listing.anonymity.wire())
}

impl SkinWindow for Skin {
    // Titanium's has one fixed size: labelled departure `options-resizes`.
    fn resizing(&self) -> Option<crate::skinned::Resizing> {
        Some(crate::skinned::Resizing::Declared)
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

    fn tabs(&self) -> Option<crate::skinned::TabRules> {
        Some(crate::skinned::TabRules {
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
        let mut pages = extensions::options_pages(tabs, size);
        let width = extensions::page_client_width(size.x, tabs.page_frame.as_ref());
        pack_options::append(&mut pages, width);
        Some(pages)
    }

    /// The page's list of filters, which `/filter` shows.
    fn page(&self, page: &eq_client_assets::sidl::Page, viewport: &mut EntityCommands<'_>) {
        use eq_client_assets::sidl::Element;
        let lists_filters = page.pieces.iter().any(|(_, element)| {
            matches!(element, Element::Listbox(list)
                if matches!(list.id.as_deref(), Some("FilterList" | "OFP_FilterList")))
        });
        if page.name == filters::PAGE || lists_filters {
            viewport.insert(filters::FiltersPage);
        }
    }

    fn page_additions(&self, page: &eq_client_assets::sidl::Page) -> Option<usize> {
        page.pieces
            .iter()
            .position(|(id, _)| id == extensions::START)
    }

    fn page_height(&self, page: &eq_client_assets::sidl::Page) -> Option<f32> {
        qol::content_height(page).or_else(|| filters::content_height(page))
    }

    fn slider(&self, id: &str, _owner: WindowId) -> Option<crate::skinned::Sets> {
        LEVEL_SLIDERS
            .iter()
            .find(|(slider, _, _)| *slider == id)
            .map(|(_, _, level)| crate::skinned::Sets::Level(*level))
    }

    fn drop_down(&self, id: &str, _owner: WindowId) -> Option<crate::skinned::Choice> {
        Some(crate::skinned::choice(match id {
            "OGP_ItemDroppingCombobox" => OptionChoice::ItemDropping,
            "OGP_FontSelector" => OptionChoice::Font,
            "ODP_SkyCombobox" => OptionChoice::Display(DisplayChoice::Sky),
            "ODP_LoadScreenCombobox" => OptionChoice::Display(DisplayChoice::LoadingScreen),
            "OGP_PlayerTradeCombobox" => OptionChoice::PlayerTrade,
            "FilterComboBox" | "OFP_FilterComboBox" => OptionChoice::FilterMode(None),
            "ODP_SpellParticlesDensityCombobox" => {
                OptionChoice::OptionLevel(Level::SpellParticleDensity)
            }
            "ODP_EnvironmentParticlesDensityCombobox" => {
                OptionChoice::OptionLevel(Level::EnvironmentParticleDensity)
            }
            "ODP_ActorParticlesDensityCombobox" => {
                OptionChoice::OptionLevel(Level::ActorParticleDensity)
            }
            "ODP_SpellParticlesNearClipCombobox" => {
                OptionChoice::OptionLevel(Level::SpellParticleNearClip)
            }
            "ODP_EnvironmentParticlesNearClipCombobox" => {
                OptionChoice::OptionLevel(Level::EnvironmentParticleNearClip)
            }
            "ODP_ActorParticlesNearClipCombobox" => {
                OptionChoice::OptionLevel(Level::ActorParticleNearClip)
            }
            "ODP_SpellParticlesFilterCombobox" => {
                OptionChoice::OptionLevel(Level::SpellParticleFilter)
            }
            "ODP_ActorParticlesFilterCombobox" => {
                OptionChoice::OptionLevel(Level::ActorParticleFilter)
            }
            key_rows::KEY_FILTER => OptionChoice::KeyFilter,
            _ => OptionChoice::FilterMode(Some(filters::authored(id)?)),
        }))
    }

    fn list(&self, id: &str, _owner: WindowId) -> Option<crate::skinned::Listed> {
        use crate::skinned::Listed;
        match id {
            "ColorChooseList" | "OCP_ColorChooseList" => Some(Listed::draws(|rows, columns| {
                option_lists::chat_rows(rows, &columns);
                rows.insert(option_lists::ColorRows);
            })),
            "FilterList" | "OFP_FilterList" => Some(Listed::carries(|columns| {
                option_lists::FilterRows::new(&columns)
            })),
            key_rows::KEY_LIST => Some(Listed::carries(key_rows::KeyRows::new)),
            _ => None,
        }
    }

    /// A slider's value label shows its setting; one of a slider the
    /// client keeps nothing for shows no value, rather than the skin's
    /// sample.
    fn value_label(&self, name: &str) -> Option<crate::skinned::ValueLabel> {
        use crate::skinned::ValueLabel;
        if name == filters::NOTE_ID {
            return Some(ValueLabel::FilterNote);
        }
        if !name.ends_with("ValueLabel") {
            return None;
        }
        if let Some(category) = filters::filter_value(name) {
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
        if let Some(line) = pack_options::label(name) {
            return Some(line);
        }
        (name == "OGP_CurrentFont").then(|| {
            crate::skinned::Labelled::carries(crate::theme::CurrentFont)
                .first()
                .bright()
        })
    }

    fn button(&self, id: &str, _owner: WindowId) -> Option<Bound> {
        if let Some(button) = pack_options::button(id) {
            return Some(button);
        }
        if let Some(kind) = colors::authored_kind(id) {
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
            "ODP_AdvancedButton" => crate::skinned::toggles(WindowId::AdvancedDisplay),
            "OGP_ChangeFont" => Bound::makes("AcceptFont", || crate::theme::ApplyFont),
            "OGP_LoadSkinButton" => {
                Bound::makes("SkinBrowser", || crate::load_skin::browser::Action::Open)
            }
            "OKP_DefaultKeysButton" => {
                Bound::makes("ReloadKeys", || crate::keys::bindings::ReloadDefaults)
            }
            "OGP_LootAutosplitCheckbox" => {
                crate::skinned::runs("/autosplit").and(crate::skinned::Stands(split))
            }
            "OGP_AutoConsentGroupCheckbox" => auto_consent(ConsentAudience::Group),
            "OGP_AutoConsentRaidCheckbox" => auto_consent(ConsentAudience::Raid),
            "OGP_AutoConsentGuildCheckbox" => auto_consent(ConsentAudience::Guild),
            "OGP_AnonymousCheckbox" => {
                crate::skinned::runs("/anonymous").and(crate::skinned::Stands(anonymous))
            }
            "OGP_RoleplayingCheckbox" => {
                crate::skinned::runs("/roleplay").and(crate::skinned::Stands(roleplaying))
            }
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
            qol::OUTLINE_TRACKED => Bound::makes("OutlineTracked", || crate::map::OutlineCheckbox),
            _ => match filters::filter_button(id) {
                Some(category) => Bound::carries(crate::options::FilterButton(category)),
                None => {
                    option_checkbox(id).map_or_else(Bound::nothing, crate::options::skin_checkbox)
                }
            },
        })
    }
}

/// How the Advanced Display window binds its skin's controls.
pub(crate) struct AdvancedSkin;

impl SkinWindow for AdvancedSkin {
    fn slider(&self, id: &str, _owner: WindowId) -> Option<crate::skinned::Sets> {
        match id {
            "ADOW_ActorClipPlaneSlider" => Some(crate::skinned::Sets::Level(Level::ActorClipPlane)),
            "ADOW_ShadowClipPlaneSlider" => {
                Some(crate::skinned::Sets::Level(Level::ShadowClipPlane))
            }
            _ => None,
        }
    }

    fn drop_down(&self, id: &str, _owner: WindowId) -> Option<crate::skinned::Choice> {
        match id {
            "ADOW_SkyReflectionSizeCombobox" => Some(crate::skinned::choice(
                OptionChoice::Display(DisplayChoice::SkyReflectionSize),
            )),
            "ADOW_SkyUpdateIntervalCombobox" => Some(crate::skinned::choice(
                OptionChoice::Display(DisplayChoice::SkyUpdateInterval),
            )),
            _ => None,
        }
    }

    fn list(&self, id: &str, _owner: WindowId) -> Option<crate::skinned::Listed> {
        (id == card_features::CARD_LIST)
            .then(|| crate::skinned::Listed::carries(|_| card_features::CardRows))
    }

    fn button(&self, id: &str, _owner: WindowId) -> Option<Bound> {
        Some(option_checkbox(id).map_or_else(Bound::nothing, crate::options::skin_checkbox))
    }
}
