//! Titanium's ground clips, by one rule for every spawn: its pickers never
//! ask whether the spawn is the player's own (0x44fa8f, 0x4868ee). Clip
//! selection has no movement or network authority.

use super::{Reported, TICKS_PER_SECOND, Water, reported_motion};
use eq_client_core::{SpawnState, world::ClientWorld};
use eq_client_movement::{Controls, pose::Forward};
use std::time::Instant;

pub struct Motion {
    race: u32,
    /// The signed forward input, its spawn +0x48: only its sign is read here.
    forward: f32,
    velocity: [f32; 3],
    vertical: Option<f32>,
}

impl Motion {
    /// The player's own motion as it is drawn, or as the pace they chose
    /// where no drawn velocity says: in flight, and ordinary wading.
    pub fn own(
        world: &ClientWorld,
        controls: &Controls,
        asked: impl FnOnce() -> f32,
    ) -> Option<Self> {
        if !eq_client_state::generations::dialect(world.generation()).remote_motion_read {
            return None;
        }
        let drawn = controls
            .drawn_stride()
            .filter(|drawn| drawn.horizontal.is_finite() && drawn.vertical.is_finite());
        let (velocity, forward) = drawn.map_or_else(
            || ([asked(), 0.0, 0.0], 1.0),
            |drawn| {
                (
                    [drawn.horizontal.x, drawn.horizontal.y, drawn.vertical],
                    match drawn.forward {
                        Forward::None => 0.0,
                        Forward::Run | Forward::Walk => 1.0,
                        Forward::Back => -1.0,
                    },
                )
            },
        );
        Some(Self {
            race: world.player()?.race,
            forward,
            velocity,
            vertical: None,
        })
    }

    /// Another player's motion, carried on from its latest report.
    pub fn of(
        world: &ClientWorld,
        remote: &crate::entities::RemoteEntity,
        now: Instant,
    ) -> Option<Self> {
        let spawn = world.spawn(remote.id)?;
        if !eq_client_state::generations::dialect(world.generation()).remote_motion_read {
            return None;
        }
        if spawn.state.kind != eq_client_core::SpawnKind::Player {
            return None;
        }
        let carried = remote.carried_velocity(spawn.reported);
        let velocity = carried.unwrap_or_else(|| {
            eq_client_core::entities::carried_since(
                world.generation(),
                &spawn.state,
                now.saturating_duration_since(spawn.reported),
            )
            .velocity
        });
        Some(Self {
            race: spawn.state.race,
            forward: spawn.state.forward,
            velocity,
            vertical: carried.and(remote.carried_vertical()),
        })
    }

    pub fn reported(&self) -> Reported {
        // The pickers read live velocity, not input as a separate moving
        // gate (eqgame.exe 0x44fa8f, 0x488ecd). Carry has already applied
        // input since the report, including servers sending zero deltas.
        reported_motion(self.velocity, 0.0, self.race, self.vertical)
    }

    pub fn clip(
        &self,
        selected: (&'static str, bool),
        asset: &eq_client_assets::characters::CharacterAsset,
    ) -> (&'static str, bool) {
        // 0x4868ee requests BWLK; 0x48960d reverses WALK only when the
        // authored backward track is absent and lookup falls back to WALK.
        if selected.0 == "L01"
            && self.forward < 0.0
            && asset.has_root_bone()
            && asset.clip_seconds("BWLK").is_some()
        {
            ("BWLK", selected.1)
        } else {
            selected
        }
    }

    pub fn rate(
        &self,
        clip: &str,
        asset: &eq_client_assets::characters::CharacterAsset,
        scale: f32,
    ) -> Option<f32> {
        if !matches!(clip, "L01" | "L02" | "BWLK") {
            return None;
        }
        // Old controller (0x44fa8f): 1 + half the horizontal speed in
        // native 50 ms units. Negative input reverses the ground track.
        let [x, y, z] = self.velocity.map(|speed| speed / TICKS_PER_SECOND);
        let rate = if asset.has_root_bone() {
            // New controller (0x4868ee): full live speed / actor scale,
            // with distinct authored walk/run factors (exact float bits).
            if !scale.is_finite() || scale <= 0.0 {
                return None;
            }
            let z = self.vertical.filter(|z| z.is_finite()).unwrap_or(z);
            let factor = f32::from_bits(if clip == "L02" {
                0x3f2b_cfe4
            } else {
                0x3fb9_81db
            });
            (x * x + y * y + z * z).sqrt() * factor / scale
        } else {
            1.0 + 0.5 * x.hypot(y)
        };
        Some(if self.forward < 0.0 && clip != "BWLK" {
            -rate
        } else {
            rate
        })
    }
}

/// Once moving, both controllers choose the ground clip by signed input
/// even when the report has horizontal velocity. Mounts take precedence
/// over the newer controller's raised threshold for certain NPCs on land.
pub(super) fn runs(state: &SpawnState, root_bone: bool, water: Water) -> bool {
    let threshold = if matches!(state.race, 216 | 472) {
        state.walk_speed + 0.5 * (state.run_speed - state.walk_speed)
    } else if root_bone
        && water == Water::Dry
        && state.kind == eq_client_core::SpawnKind::Npc
        && matches!(state.race, 403 | 405..)
    {
        state.walk_speed * 1.4
    } else {
        state.walk_speed
    };
    state.forward > threshold
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remote_player_mount_midpoint_does_not_change_the_normal_walk_threshold() {
        use eq_client_core::SpawnKind;
        let mut state = eq_client_state::online::testing::pet(5, 7);
        state.walk_speed = 0.5;
        state.run_speed = 1.5;
        for kind in [SpawnKind::Npc, SpawnKind::Player] {
            state.kind = kind;
            for race in [1, 216, 472] {
                state.race = race;
                for input in [0.75, 1.0, 1.0_f32.next_up()] {
                    state.forward = input;
                    for root_bone in [false, true] {
                        assert_eq!(
                            runs(&state, root_bone, Water::Dry),
                            race == 1 || input > 1.0
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn the_new_npc_threshold_applies_only_on_dry_ground() {
        let mut state = eq_client_state::online::testing::pet(5, 7);
        state.race = 403;
        state.walk_speed = 0.5;
        state.forward = 0.6;
        assert!(!runs(&state, true, Water::Dry));
        assert!(runs(&state, true, Water::Wading));
        assert!(runs(&state, true, Water::Swimming));
    }
}
