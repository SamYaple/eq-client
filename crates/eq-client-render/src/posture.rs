//! Ducked collision and the manual posture transition's clearance.
#[cfg(test)]
pub(super) use crate::motion::stance::headroom_dimensions;
#[cfg(test)]
pub(super) use crate::motion::stance::jump_posture;
pub(super) use crate::motion::stance::{headroom_probe, movement_height, stand_height};
use crate::{Player, PlayerBody, ViewerSettings, online::OnlineState, outbox::Outbox};
use bevy::prelude::*;
use eq_client_assets::ui::InstalledClient;
use eq_client_core::{Posture, PostureState, world::ClientWorld};

/// Admission-local geometry shared by every command source. Query the current
/// world position at dispatch, rather than caching a permission at an old XYZ.
#[derive(Clone)]
pub(super) struct Context {
    admission: u64,
    client: InstalledClient,
    body: PlayerBody,
    collision: eq_client_core::movement::CollisionWorld,
    /// A resolved summon-mount buff is a proxy for the native actor link,
    /// which this client does not hold (the separate headroom work's gap).
    mounted: bool,
}

impl crate::outbox::PostureCheck for Context {
    fn allows(&self, world: &ClientWorld, posture: Posture) -> bool {
        let Some(player) = world.player() else {
            return true;
        };
        if world.session_id() != Some(self.admission) {
            return true;
        }
        let current = world.posture(player.spawn_id);
        let ducking = crate::generations::installed(self.client).ducks_from_standing
            && (current.is_none_or(|posture| posture == PostureState::Standing)
                && posture == Posture::Ducking);
        let tested = if crate::generations::installed(self.client).tests_sitting {
            matches!(posture, Posture::Standing | Posture::Sitting)
        } else {
            posture == Posture::Standing
        };
        if !ducking && (current != Some(PostureState::Ducking) || !tested) {
            return true;
        }
        let Some(rule) = self.client.headroom() else {
            return true;
        };
        let stand = stand_height(self.client, world, &self.body);
        let origin = Vec3::from_array(eq_client_core::render_position(player.position));
        let probe = headroom_probe(self.client, world, stand);
        let bounds = self.collision.probe_headroom(origin, probe);
        if ducking {
            // Our origin never loses the native standing lift when ducking,
            // so a rejected transition needs no compensating origin raise.
            return probe.fits(bounds, rule.needed(stand, true, self.mounted), rule.margin);
        }
        probe.fits(bounds, rule.needed(stand, false, self.mounted), rule.margin)
            && bounds
                .ceiling
                .is_none_or(|ceiling| ceiling - origin.y >= stand)
    }
}

/// Refresh after scene collision reconciliation and before any typed, scripted
/// or pressed command. Losing the admission/body/geometry withdraws the context.
pub(super) fn refresh(
    online: Res<OnlineState>,
    settings: Res<ViewerSettings>,
    collision: crate::scene_collision::PlayerCollision,
    players: Query<&PlayerBody, With<Player>>,
    outbox: ResMut<Outbox>,
    spells: Option<Res<crate::spellbook::SpellNames>>,
) {
    let mounted = on_mount(online.world(), spells.as_deref());
    let view = collision.view(&online);
    let context = online
        .world()
        .session_id()
        .zip(players.single().ok())
        .zip(view.as_deref())
        .map(|((admission, body), collision)| Context {
            admission,
            client: settings.0.installed_client,
            body: *body,
            collision: collision.clone(),
            mounted,
        });
    match context {
        Some(context) => outbox.set_posture_check(context),
        None => outbox.clear_posture_check(),
    }
}

/// A resolved summon-mount buff stands in for the native actor mount link,
/// which this client does not hold. Unknown spells do not establish a mount.
pub(super) fn on_mount(world: &ClientWorld, spells: Option<&crate::spellbook::SpellNames>) -> bool {
    use eq_client_core::world::SpellCatalog;
    spells.is_some_and(|spells| {
        world.buffs().spells().any(|spell| {
            spells
                .effect_ids(spell)
                .is_some_and(|effects| effects.contains(&113))
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::online::testing;
    use eq_client_core::{ClientCommand, WorldEvent, WorldPosition};
    use eq_client_core::{PostureCommand, stamp::Stamp, stamp::Stamped};
    use std::{sync::mpsc, time::Instant};

    const HUMAN: PlayerBody = PlayerBody {
        feet_offset: 3.75,
        height: 6.677_319_5,
        size: 6.0,
    };

    fn admitted(flag: Option<u8>) -> OnlineState {
        let mut state = OnlineState::new(true);
        let mut player = testing::player(7);
        player.race = 1;
        player.size = 6.0;
        player.position = WorldPosition {
            z: 3.75,
            ..WorldPosition::default()
        };
        testing::admit(&mut state, 11, player);
        testing::news(
            &mut state,
            [WorldEvent::Posture {
                spawn_id: 7,
                posture: PostureState::Ducking,
            }],
        );
        if let Some(flag) = flag {
            let mut header = [0; 700];
            header[592] = flag;
            testing::news(
                &mut state,
                [WorldEvent::ZoneDescription(
                    eq_client_core::zones::titanium_description(&header).unwrap(),
                )],
            );
        }
        state
    }

    fn context(client: InstalledClient, ceiling: f32) -> Context {
        let plane = |y| {
            [
                [[-20.0, y, -20.0], [20.0, y, 20.0], [20.0, y, -20.0]],
                [[-20.0, y, -20.0], [-20.0, y, 20.0], [20.0, y, 20.0]],
            ]
        };
        Context {
            admission: 11,
            client,
            body: HUMAN,
            mounted: false,
            collision: eq_client_core::movement::CollisionWorld::new(plane(0.0).into_iter().chain(
                plane(ceiling).map(|mut face| {
                    face.swap(1, 2);
                    face
                }),
            ))
            .unwrap(),
        }
    }

    #[test]
    fn standing_to_duck_is_tested_on_titanium_and_silent_for_every_command_source() {
        for client in [InstalledClient::Titanium, InstalledClient::EqMac] {
            // These are authored planes, not returned bounds: the floor bias
            // and Titanium's engine retreat also consume clearance. Exact
            // compared-value equality is covered by the core headroom tests.
            for (ceiling, clears) in [(5.25, false), (5.26, true)] {
                for scripted in [false, true] {
                    let mut state = admitted(Some(0));
                    testing::news(
                        &mut state,
                        [WorldEvent::Posture {
                            spawn_id: 7,
                            posture: PostureState::Standing,
                        }],
                    );
                    let (tx, rx) = mpsc::sync_channel(4);
                    let outbox = Outbox::new(Some(tx));
                    outbox.set_posture_check(context(client, ceiling));
                    let script = outbox.for_script(Some(11));
                    let sender = if scripted { &script } else { &outbox };
                    sender
                        .post(state.world(), |stamp| {
                            ClientCommand::Posture(stamp.on(PostureCommand::Set {
                                spawn_id: 7,
                                posture: Posture::Ducking,
                            }))
                        })
                        .unwrap();
                    let sent = rx.try_recv().is_ok();
                    assert_eq!(sent, client == InstalledClient::EqMac || clears);
                    assert_eq!(state.world().posture(7), Some(PostureState::Standing));
                }
            }
        }
    }

    #[test]
    fn ducked_top_is_per_generation_and_standing_is_bitwise_unchanged() {
        let state = admitted(Some(0));
        for (client, top) in [
            (InstalledClient::Titanium, 5.25),
            (InstalledClient::EqMac, 4.4),
            (InstalledClient::Rof2, 5.25),
        ] {
            let height =
                movement_height(client, state.world(), &HUMAN, Some(PostureState::Ducking));
            assert!((height + 0.85 - top).abs() < 1e-5, "{client:?}: {height}");
            for posture in [
                None,
                Some(PostureState::Standing),
                Some(PostureState::Sitting),
            ] {
                assert_eq!(
                    movement_height(client, state.world(), &HUMAN, posture).to_bits(),
                    HUMAN.height.to_bits()
                );
            }
        }
        let classic = admitted(Some(1));
        let height = movement_height(
            InstalledClient::Titanium,
            classic.world(),
            &HUMAN,
            Some(PostureState::Ducking),
        );
        assert!((height + 0.85 - (3.75 / 1.3 + 1.5)).abs() < 1e-5);
        let mac = movement_height(
            InstalledClient::EqMac,
            classic.world(),
            &HUMAN,
            Some(PostureState::Ducking),
        );
        // Mac's model-scale table does not apply Titanium's zone reduction.
        assert!((mac + 0.85 - 4.4).abs() < 1e-5);
    }

    #[test]
    fn manual_and_script_transitions_share_the_silent_generation_specific_guard() {
        for client in [
            InstalledClient::Titanium,
            InstalledClient::EqMac,
            InstalledClient::Rof2,
        ] {
            for scripted in [false, true] {
                for target in [Posture::Standing, Posture::Sitting] {
                    for (ceiling, clears) in [(6.0, false), (9.0, true)] {
                        let state = admitted(Some(0));
                        let (tx, rx) = mpsc::sync_channel(4);
                        let outbox = Outbox::new(Some(tx));
                        outbox.set_posture_check(context(client, ceiling));
                        let script = outbox.for_script(Some(11));
                        let sender = if scripted { &script } else { &outbox };
                        assert!(
                            sender
                                .post(state.world(), |stamp| ClientCommand::Posture(
                                    Stamp {
                                        session_id: stamp.session_id,
                                        created: Instant::now()
                                    }
                                    .on(PostureCommand::Set {
                                        spawn_id: 7,
                                        posture: target
                                    })
                                ))
                                .is_ok()
                        );
                        let allowed = clears
                            || client == InstalledClient::EqMac && target == Posture::Sitting;
                        assert_eq!(
                            rx.try_recv().is_ok(),
                            allowed,
                            "{client:?}, script={scripted}, {target:?}, ceiling={ceiling}"
                        );
                        assert_eq!(outbox.take_refused(), Vec::<crate::outbox::Refusal>::new());
                        assert_eq!(state.world().posture(7), Some(PostureState::Ducking));
                    }
                }
            }
        }
    }

    #[test]
    fn an_old_admissions_geometry_never_refuses_the_new_admissions_transition() {
        let state = admitted(None);
        let mut old_context = context(InstalledClient::Titanium, 6.0);
        old_context.admission = 10;
        assert!(crate::outbox::PostureCheck::allows(
            &old_context,
            state.world(),
            Posture::Standing
        ));
    }

    #[test]
    fn a_ducked_jump_carries_the_one_tested_stand_decision_on_both_generations() {
        for (client, generation) in [
            (
                InstalledClient::Titanium,
                eq_client_core::GameDialect::Titanium,
            ),
            (InstalledClient::EqMac, eq_client_core::GameDialect::EqMac),
        ] {
            for (ceiling, expected) in [
                (6.0, eq_client_core::JumpPosture::Keep),
                (9.0, eq_client_core::JumpPosture::StandIfDucked),
            ] {
                let mut state = admitted(Some(0));
                testing::generation(&mut state, generation);
                let (tx, rx) = mpsc::sync_channel(4);
                let outbox = Outbox::new(Some(tx));
                outbox.set_posture_check(context(client, ceiling));
                let answer = jump_posture(state.world(), &outbox);
                assert_eq!(answer, expected, "{client:?}, ceiling={ceiling}");
                outbox
                    .post(state.world(), |stamp| {
                        ClientCommand::Posture(stamp.on(PostureCommand::Jump { posture: answer }))
                    })
                    .unwrap();
                assert!(
                    matches!(rx.try_recv(), Ok(ClientCommand::Posture(Stamped { command: PostureCommand::Jump { posture, .. }, .. })) if posture==expected)
                );
                assert!(rx.try_recv().is_err());
                assert_eq!(outbox.take_refused(), Vec::new());
                assert_eq!(state.world().posture(7), Some(PostureState::Ducking));
            }
        }
    }
}
