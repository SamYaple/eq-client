//! Installed skin identifiers mapped to typed game actions.
//! Entity construction and input handling belong to the skin presentation layer.
use crate::windows::WindowId;
use eq_client_core::buffs::EffectWindow;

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
