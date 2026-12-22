//! The server's spell-effect controller runs the three installed stages on a
//! receipt clock. Each authored slot chooses the caster, target or a fixed point.
use super::{Actor, HashMap, Running, SpellEffects, Spray};
use bevy::prelude::*;
use eq_client_assets::spells::effects::{ImageFamily, Slot};
use eq_client_core::{effects::Effect, world::ClientWorld};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Key {
    caster: Actor,
    target_id: u16,
    effect: u32,
}

pub(super) struct Attachment {
    key: Key,
    expires: Instant,
    report: super::EffectReport,
}

impl Attachment {
    pub(super) fn rendered(&mut self, decision: &'static str) {
        self.report
            .record("nimbus", self.key.caster.id, self.key.effect, decision);
    }
}

struct Sequence {
    key: Key,
    zone: String,
    target: Option<Actor>,
    started: Instant,
    initial: Duration,
    final_at: Duration,
    final_length: Duration,
    previous: Duration,
    initial_pending: bool,
}

impl Sequence {
    fn stages(&mut self, now: Instant) -> [Option<(usize, Duration)>; 3] {
        let elapsed = now.saturating_duration_since(self.started);
        let crossed = |boundary| self.previous < boundary && elapsed > boundary;
        let stages = [
            std::mem::take(&mut self.initial_pending).then_some((0, self.initial)),
            crossed(self.initial).then_some((1, self.final_at)),
            crossed(self.final_at).then_some((2, self.final_at.saturating_add(self.final_length))),
        ];
        self.previous = elapsed;
        stages
    }
}

#[derive(Default)]
pub(crate) struct Nimbuses {
    sequences: Vec<Sequence>,
    stopped: Vec<Key>,
}

impl Nimbuses {
    pub(crate) fn receive(&mut self, world: &ClientWorld, event: &Effect, now: Instant) {
        let Effect::Nimbus {
            effect,
            caster_id,
            target_id,
            duration,
            finish_delay,
            final_duration,
            operation,
        } = event
        else {
            return;
        };
        let caster = Actor::of(world, *caster_id, world.is_player(*caster_id));
        let target = Actor::of(world, *target_id, world.is_player(*target_id));
        debug!(target: "eq_spawn_effect", phase = "lookup", kind = "nimbus", effect, caster_id, target_id, caster_found = caster.is_some(), target_found = target.is_some(), operation);
        let Some(caster) = caster else {
            return;
        };
        let key = Key {
            caster,
            target_id: *target_id,
            effect: *effect,
        };
        if *operation == 0 {
            if !self.sequences.iter().any(|s| s.key == key) {
                return;
            }
            self.sequences.retain(|s| s.key != key);
            self.stopped.push(key);
        } else {
            self.sequences.push(Sequence {
                key,
                zone: world.zone().to_owned(),
                target,
                started: now,
                initial: *duration,
                final_at: duration.saturating_add(*finish_delay),
                final_length: *final_duration,
                previous: Duration::ZERO,
                initial_pending: true,
            });
        }
    }

    #[cfg(test)]
    pub(super) fn advance(
        &mut self,
        world: &ClientWorld,
        effects: Option<&SpellEffects>,
        running: &mut HashMap<Actor, Running>,
        now: Instant,
        scene_now: f32,
        drawn: bool,
    ) {
        self.advance_at(
            world,
            effects,
            running,
            now,
            scene_now,
            drawn,
            &super::points::Scene::default(),
        );
    }

    #[allow(
        clippy::too_many_arguments,
        reason = "received stage clocks and one current point snapshot"
    )]
    pub(super) fn advance_at(
        &mut self,
        world: &ClientWorld,
        effects: Option<&SpellEffects>,
        running: &mut HashMap<Actor, Running>,
        now: Instant,
        scene_now: f32,
        drawn: bool,
        point_scene: &super::points::Scene<'_>,
    ) {
        for state in running.values_mut() {
            for spray in &mut state.sprays {
                if spray.nimbus.as_ref().is_some_and(|a| {
                    now >= a.expires
                        || !a.key.caster.current(world)
                        || self.stopped.contains(&a.key)
                }) {
                    spray.until = Some(scene_now);
                }
            }
        }
        self.stopped.clear();
        self.sequences.retain_mut(|s| {
            if !s.key.caster.current(world) || s.zone != world.zone() {
                return false;
            }
            // A zone admission can supply effects before the installed EFF file
            // finishes loading. Use the original receipt clock when it arrives.
            if effects.is_none() && drawn {
                let waiting = now.saturating_duration_since(s.started) < s.final_at.saturating_add(s.final_length);
                if !waiting {
                    debug!(target: "eq_spawn_effect", phase = "stage", effect = s.key.effect, decision = "catalog_unavailable_at_expiry");
                }
                return waiting;
            }
            let stages = s.stages(now);
            if stages.iter().any(Option::is_some) {
                debug!(target: "eq_spawn_effect", phase = "stage", effect = s.key.effect, ?stages, enabled = drawn, definition = effects.is_some_and(|catalog| catalog.effect(s.key.effect).is_some()));
            }
            if let Some((effects, effect)) = effects
                .and_then(|e| Some((e, e.effect(s.key.effect)?)))
                .filter(|_| drawn)
                && let Some((origin, level)) = actor_origin(world, s.key.caster)
            {
                for (stage, deadline) in stages.into_iter().flatten() {
                    let left = deadline.saturating_sub(s.previous);
                    if left.is_zero() {
                        continue;
                    }
                    for slot in effect.stage_slots(stage, level) {
                        if let Some((owner, spray)) = make_spray(
                            s,
                            slot,
                            effects,
                            (world, point_scene, origin),
                            (
                                scene_now + left.as_secs_f32(),
                                s.started.checked_add(deadline),
                            ),
                        ) && owner.current(world)
                        {
                            debug!(target: "eq_spawn_effect", phase = "emitter", kind = "nimbus", effect = s.key.effect, stage, emitter = slot.emitter, spawn_id = owner.id);
                            running
                                .entry(owner)
                                .or_insert_with(|| Running {
                                    landing: world
                                        .landing_on(owner.id)
                                        .map(|landing| landing.count),
                                    ..Running::default()
                                })
                                .sprays
                                .push(spray);
                        }
                    }
                }
            }
            s.previous <= s.final_at
        });
    }
}

/// A player casts at their received level. NPC and corpse visuals use level one.
fn actor_origin(world: &ClientWorld, actor: Actor) -> Option<(Vec3, u8)> {
    Some((
        super::points::position(world, actor)?,
        super::points::source_level(world, Some(actor)),
    ))
}

fn make_spray(
    s: &Sequence,
    slot: &Slot,
    effects: &SpellEffects,
    (world, point_scene, origin): (&ClientWorld, &super::points::Scene<'_>, Vec3),
    (until, expires): (f32, Option<Instant>),
) -> Option<(Actor, Spray)> {
    let (owner, anchor) =
        point_scene.attach(world, slot, Some(s.key.caster), s.target, Some(origin))?;
    let key = s.key;
    Some((
        owner,
        Spray {
            emitter: effects.emitter(slot.emitter)?.clone(),
            family: ImageFamily::Spell,
            anchor: Some(anchor),
            floor: None,
            nimbus: Some(Attachment {
                key,
                expires: expires?,
                report: super::EffectReport::default(),
            }),
            source: key.caster.id,
            caster: false,
            until: Some(until),
            particles: super::Particles::new(slot.emitter),
            drawn: None,
        },
    ))
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::online::{OnlineState, testing};

    fn fixture() -> (OnlineState, SpellEffects) {
        let mut online = OnlineState::new(true);
        testing::enter(&mut online, 1, testing::player(7), None);
        testing::spawns(&mut online, vec![testing::pet(9, 7)]);
        let mut file = vec![0; 268 * 2];
        for (index, mode, point) in [(0, 1_u32, 4_u32), (1, 0, 0), (2, 3, 8)] {
            let at = 268 + 68 + index * 68;
            file[at..at + 4].copy_from_slice(&1_u32.to_le_bytes());
            file[at + 8..at + 12].copy_from_slice(&mode.to_le_bytes());
            file[at + 12..at + 16].copy_from_slice(&point.to_le_bytes());
        }
        let mut em = b"EDD\x00110\0".to_vec();
        em.resize(8 + 416 * 2, 0);
        let at = 8 + 416;
        em[at + 64..at + 72].copy_from_slice(b"test.tga");
        for (field, value) in [(0x88, 40.0_f32), (0x94, 0.2), (0xcc, 1.0)] {
            em[at + field..at + field + 4].copy_from_slice(&value.to_le_bytes());
        }
        (online, SpellEffects::parse(&file, &em).unwrap())
    }
    fn event(operation: u8) -> Effect {
        Effect::Nimbus {
            effect: 1,
            caster_id: 7,
            target_id: 9,
            duration: Duration::from_millis(500),
            finish_delay: Duration::from_millis(100),
            final_duration: Duration::from_secs(3),
            operation,
        }
    }
    #[test]
    fn decoded_nimbus_uses_direct_definition_three_stages_and_received_final_lifetime() {
        let (online, effects) = fixture();
        let world = online.world();
        let caster = Actor::of(world, 7, true).unwrap();
        let target = Actor::of(world, 9, false).unwrap();
        let mut running =
            HashMap::from([(caster, Running::default()), (target, Running::default())]);
        let mut n = Nimbuses::default();
        let start = Instant::now();
        n.receive(world, &event(1), start);
        let advance = |n: &mut Nimbuses, running: &mut HashMap<Actor, Running>, ms: u64| {
            let span = Duration::from_millis(ms);
            n.advance(
                world,
                Some(&effects),
                running,
                start + span,
                span.as_secs_f32(),
                true,
            );
        };
        advance(&mut n, &mut running, 0);
        assert!(matches!(
            running[&caster].sprays[0].anchor,
            Some(super::super::points::Anchor::Fixed(_))
        ));
        assert_eq!(running[&target].sprays.len(), 0);
        advance(&mut n, &mut running, 501);
        assert_eq!(running[&caster].sprays.len(), 2);
        advance(&mut n, &mut running, 601);
        let spray = &running[&target].sprays[0];
        assert!(matches!(
            spray.anchor,
            Some(super::super::points::Anchor::Fixed(_))
        ));
        assert!((spray.until.unwrap() - 3.6).abs() < 0.00001);
        assert_eq!(n.sequences.len(), 0);
    }
    #[test]
    fn a_replaced_scene_requires_a_new_spell_effect_even_with_the_same_actor_ids() {
        let (mut online, effects) = fixture();
        let start = Instant::now();
        let mut n = Nimbuses::default();
        n.receive(online.world(), &event(1), start);
        testing::news(
            &mut online,
            [eq_client_core::WorldEvent::Entered {
                capabilities: Vec::new(),
                choices: Vec::new(),
                session_id: 1,
                zone: "qeynos".into(),
                zone_id: 1,
                player: Box::new(testing::player(7)),
                far_clip: None,
                server: eq_client_core::server_rules::Server::EqEmu,
            }],
        );
        let mut running = HashMap::new();
        n.advance(
            online.world(),
            Some(&effects),
            &mut running,
            start,
            1.0,
            true,
        );
        assert_eq!(running.len(), 0);
        assert_eq!(n.sequences.len(), 0);
    }

    #[test]
    fn stopped_and_replayed_nimbuses_preserve_actor_and_admission_ownership() {
        let (mut online, effects) = fixture();
        let start = Instant::now();
        let actor = Actor::of(online.world(), 7, true).unwrap();
        let mut running = HashMap::from([(actor, Running::default())]);
        let mut n = Nimbuses::default();
        n.receive(online.world(), &event(1), start);
        n.advance(
            online.world(),
            Some(&effects),
            &mut running,
            start,
            1.0,
            true,
        );
        n.receive(online.world(), &event(0), start);
        n.advance(
            online.world(),
            Some(&effects),
            &mut running,
            start,
            1.1,
            true,
        );
        assert_eq!(running[&actor].sprays[0].until, Some(1.1));
        assert_eq!(n.sequences.len(), 0);
        n.receive(online.world(), &event(1), start);
        testing::enter(&mut online, 2, testing::player(7), None);
        let new_actor = Actor::of(online.world(), 7, true).unwrap();
        running.insert(new_actor, Running::default());
        n.advance(
            online.world(),
            Some(&effects),
            &mut running,
            start,
            2.0,
            true,
        );
        assert_eq!(n.sequences.len(), 0);
        assert_eq!(running[&new_actor].sprays.len(), 0);
        n.receive(online.world(), &event(1), start);
        n.advance(
            online.world(),
            Some(&effects),
            &mut running,
            start,
            2.0,
            true,
        );
        assert_eq!(running[&new_actor].sprays.len(), 1);
    }
}
