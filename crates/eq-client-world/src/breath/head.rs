//! Titanium's admitted head reference, separate from the movement capsule.
//!
//! Titanium `eqgame.exe` at 0x47fa9e initializes the 6.2 head reference and
//! reads `ROffset` through 0x4b6d42 and 0x4b6c31, with 3.125 at 0x64b86c for
//! an absent key. The scale comes from 0x47a0e9. The Froglok adjustment is
//! at 0x47a239 and the head-region query uses the difference at 0x489b0a.
use super::Unavailable;
use bevy::prelude::Component;
use eq_client_assets::scale::{TITANIUM, ZoneScale};
use eq_client_core::{PlayerState, world::ClientWorld};
use std::path::Path;

/// The model's checked native reference above its soles before scaling.
#[derive(Clone, Copy, Component)]
pub struct Basis(f32);

impl Basis {
    /// Read the installed model metadata once as the zone prepares its body.
    /// A placeholder or unsupported model supplies no basis.
    #[must_use]
    pub fn load(directory: &Path, player: &PlayerState, model: Option<&str>) -> Option<Self> {
        if !matches!(player.race, 1..=12 | 128 | 130 | 330) || player.gender > 1 {
            return None;
        }
        let model = model?;
        Self::load_model(directory, model)
    }

    /// The same native reference for a checked creature model, including
    /// corpses whose model declares its own `ROffset` (read 6.698).
    #[must_use]
    pub fn load_model(directory: &Path, model: &str) -> Option<Self> {
        let text = std::fs::read_to_string(directory.join("Resources").join("moddat.ini")).ok()?;
        reference(&text, model)
    }

    /// The reference at a drawn scale, where it is a positive number.
    #[must_use]
    pub fn scaled(self, scale: f32) -> Option<f32> {
        let offset = self.0 * scale;
        (offset.is_finite() && offset > 0.0).then_some(offset)
    }

    /// How far under the head the player's model reference sits now.
    ///
    /// # Errors
    ///
    /// Says why the drawn model or the zone's scale cannot place the head.
    pub fn for_player(self, world: &ClientWorld, player: &PlayerState) -> Result<f32, Unavailable> {
        if world.own_model_changed() {
            return Err(Unavailable::ModelChanged);
        }
        if world.spawn(player.spawn_id).is_some_and(|spawn| {
            let model = &spawn.state;
            (model.race, model.gender, model.size.to_bits())
                != (player.race, player.gender, player.size.to_bits())
        }) {
            return Err(Unavailable::ModelMismatch);
        }
        let flag = world
            .classic_model_scale_flag()
            .ok_or(Unavailable::MissingZoneScale)?;
        self.offset(player, flag)
            .ok_or(Unavailable::InvalidHeadOffset)
    }

    fn offset(self, player: &PlayerState, zone_flag: u32) -> Option<f32> {
        if !player.size.is_finite() || player.size < 0.0 {
            return None;
        }
        let scale = TITANIUM.drawn_scale(
            player.race,
            player.gender,
            player.size,
            ZoneScale {
                classic_reduced: zone_flag != 0,
            },
        );
        let top = 6.2 * scale * if player.race == 330 { 0.75 } else { 1.0 };
        let offset = top - self.0 * scale;
        (offset.is_finite() && offset > 0.0).then_some(offset)
    }
}

/// The `ROffset` of `model` in the text of `moddat.ini`; None for none, a
/// repeated key or an unreadable value.
#[must_use]
pub fn reference(text: &str, model: &str) -> Option<Basis> {
    let mut section = false;
    let mut offset = None;
    for line in text.trim_start_matches('\u{feff}').lines() {
        let line = line.split(';').next()?.trim();
        if let Some(name) = line.strip_prefix('[') {
            section = match name.strip_suffix(']') {
                Some(name) => name.trim().eq_ignore_ascii_case(model),
                None if name.trim().eq_ignore_ascii_case(model) => return None,
                None => false,
            };
        } else if section
            && let Some((key, value)) = line.split_once('=')
            && key.trim().eq_ignore_ascii_case("roffset")
        {
            if offset.is_some() {
                return None;
            }
            let value = value.trim().parse::<f32>().ok()?;
            if !value.is_finite() || value <= 0.0 {
                return None;
            }
            offset = Some(value);
        }
    }
    // Titanium uses this authored reference when the key is absent.
    Some(Basis(offset.unwrap_or(3.125)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use eq_client_state::online::testing;

    #[test]
    fn native_head_uses_the_models_reference_and_zone_scale() {
        let mut player = testing::player(7);
        player.size = 6.5;
        let basis = reference("[Example]\nROffset=3.2\n[Other]\nROffset=1.0", "Example").unwrap();
        assert!((basis.offset(&player, 0).unwrap() - 3.9).abs() < 0.00001);
        assert!((basis.offset(&player, 1).unwrap() - 3.0).abs() < 0.00001);
        assert_eq!(
            reference("[Example]\nFPCOffset=1", "Example").unwrap().0,
            3.125
        );
        assert!(reference("[Example]\nROffset=invalid", "Example").is_none());
        assert!(Basis::load(Path::new("."), &player, None).is_none());
        player.size = 0.0;
        assert!((basis.offset(&player, 0).unwrap() - 3.6).abs() < 0.00001);
        player.size = f32::NAN;
        assert_eq!(basis.offset(&player, 0), None);
    }

    #[test]
    fn head_probe_distinguishes_missing_scale_from_a_conflicting_spawn() {
        use crate::online::OnlineState;

        let mut online = OnlineState::new(true);
        let player = testing::player(7);
        testing::admit(&mut online, 5, player.clone());
        let basis = Basis(3.125);
        assert_eq!(
            basis.for_player(online.world(), &player),
            Err(Unavailable::MissingZoneScale)
        );
        let mut spawn = testing::pet(7, 9);
        spawn.kind = eq_client_core::SpawnKind::Player;
        spawn.pet_owner = None;
        spawn.race = player.race;
        spawn.gender = player.gender;
        spawn.size = 8.0;
        testing::spawns(&mut online, vec![spawn]);
        assert_eq!(
            basis.for_player(online.world(), &player),
            Err(Unavailable::ModelMismatch)
        );
        testing::admit(&mut online, 6, player.clone());
        assert_eq!(
            basis.for_player(online.world(), &player),
            Err(Unavailable::MissingZoneScale)
        );
    }

    #[test]
    fn an_unrelated_broken_header_does_not_lose_the_checked_model() {
        let text = "[Example]\nROffset=3.2\n[Broken\nROffset=1";
        assert_eq!(reference(text, "Example").map(|basis| basis.0), Some(3.2));
        assert!(reference(text, "Broken").is_none());
        assert!(reference("[Example\nROffset=3.2", "Example").is_none());
    }
}
