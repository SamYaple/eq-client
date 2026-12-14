//! Availability of the installed selector's Guild and Combat Skills buttons.
use super::WindowId;
use eq_client_core::{GameDialect, world::ClientWorld};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Gate {
    Guild,
    CombatSkills,
}

impl Gate {
    pub(crate) const fn for_target(target: WindowId) -> Option<Self> {
        match target {
            WindowId::Guild => Some(Self::Guild),
            WindowId::CombatAbilities => Some(Self::CombatSkills),
            _ => None,
        }
    }

    pub(crate) const fn screen_id(self) -> &'static str {
        match self {
            Self::Guild => "SELW_GuildToggleButton",
            Self::CombatSkills => "SELW_CombatSkillsToggleButton",
        }
    }

    pub(crate) fn offered(self, world: &ClientWorld) -> bool {
        if !world.connected() || world.player().is_none() {
            return false;
        }
        match world.generation() {
            GameDialect::Titanium => match self {
                // The constructor enables the control from the world's expansion mask:
                // 0x552eb5 reads bit 4 stored at 0x4538ba.
                Self::Guild => world.expansions().is_some_and(|mask| mask.includes(5)),
                // The class test (0x552f0c -> 0x4bc547) is the discipline class list.
                Self::CombatSkills => world
                    .player()
                    .and_then(|p| p.class)
                    .is_some_and(|class| crate::disciplines::CLASSES.contains(&class)),
            },
            // Preserve the existing in-world window menu on these generations.
            GameDialect::EqMac | GameDialect::Rof2 => true,
        }
    }
}

/// Other selector entries keep their ordinary availability.
pub(super) fn allowed(target: WindowId, world: &ClientWorld) -> bool {
    Gate::for_target(target).is_none_or(|gate| gate.offered(world))
}

/// The window a selector button opens and closes.
pub(crate) fn button(id: &str) -> Option<WindowId> {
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

/// How the selector binds its skin's buttons: each opens and closes its
/// window, and any other is one the client lacks.
pub(crate) struct Skin;

impl crate::skinned::SkinWindow for Skin {
    fn button(&self, id: &str, _owner: WindowId) -> Option<crate::skinned::Bound> {
        Some(button(id).map_or_else(crate::skinned::Bound::nothing, crate::skinned::toggles))
    }
}

#[cfg(test)]
mod tests;
