//! Titanium's received combat and animation sounds. Race slots are installed
//! data. The item model determines the weapon sound family independently of
//! the attack skill reported by the server.
pub(super) mod ambient;
use super::{Acoustics, RaceSounds, Sounds};
use bevy::prelude::Vec3;
use eq_client_core::{
    SpawnKind, WorldEvent, WorldUpdate,
    combat::{Damage, DamageOutcome},
    outfit::TextureSlot,
    render_position,
    world::{Changes, ClientWorld, Notice},
};
use std::{
    hash::{BuildHasher, RandomState},
    time::Instant,
};

#[derive(Default)]
pub(super) struct CombatSounds {
    pub(super) races: RaceSounds,
    seed: RandomState,
    samples: u64,
}

impl CombatSounds {
    fn roll(&mut self, faces: u32) -> u32 {
        self.samples = self.samples.wrapping_add(1);
        u32::try_from(self.seed.hash_one(self.samples) % u64::from(faces)).unwrap_or_default()
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Voice {
    race: u32,
    gender: u32,
    own: bool,
    at: Vec3,
    size: f32,
    level: u8,
    hp: Option<i32>,
    primary: Weapon,
    secondary: Weapon,
}

impl Voice {
    fn get(world: &ClientWorld, id: u16, now: Instant) -> Option<Self> {
        let player = world.player()?;
        if id == player.spawn_id {
            if world.death().is_some() {
                return None;
            }
            let model = |slot| {
                world.held_model_estimate(slot).map_or_else(
                    || player.appearance.material(slot),
                    |hand| u32::from(hand.material()),
                )
            };
            return Some(Self {
                race: player.race,
                gender: player.gender,
                own: true,
                at: Vec3::from(render_position(player.position)),
                size: player.size,
                level: player.level,
                hp: world.vitals().reported_hp.map(|hp| hp.current),
                primary: weapon(model(TextureSlot::Primary)),
                secondary: weapon(model(TextureSlot::Secondary)),
            });
        }
        let spawn = world.spawn(id)?;
        let body = &spawn.state;
        if !matches!(body.kind, SpawnKind::Player | SpawnKind::Npc) {
            return None;
        }
        Some(Self {
            race: body.race,
            gender: body.gender,
            own: false,
            at: Vec3::from(render_position(spawn.carried(world.generation(), now))),
            size: body.size,
            level: body.level,
            hp: None,
            primary: weapon(body.appearance.material(TextureSlot::Primary)),
            secondary: weapon(body.appearance.material(TextureSlot::Secondary)),
        })
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Weapon {
    Empty,
    Other,
    Blade,
    Shield,
    Bow,
    Whip,
}

// The model lookup at 0x438af2 is shared by both hands.
const fn weapon(model: u32) -> Weapon {
    match model {
        0 => Weapon::Empty,
        1..=3
        | 5
        | 7
        | 9
        | 16..=17
        | 19..=20
        | 23..=25
        | 30
        | 34..=35
        | 37
        | 39..=44
        | 50..=51
        | 53
        | 57..=60
        | 62 => Weapon::Blade,
        4 => Weapon::Bow,
        61 | 10778 => Weapon::Whip,
        200..=300 => Weapon::Shield,
        _ => Weapon::Other,
    }
}

impl CombatSounds {
    fn slot(&self, voice: Voice, slot: usize) -> Option<u32> {
        self.races.number(voice.race, voice.gender, slot)
    }

    // Sent motions 1–11 have their own sound even when the blow misses.
    fn swing(&mut self, voice: Voice, action: u16) -> [Option<u32>; 2] {
        let simple = match action {
            1 => 126,
            2 | 3 if voice.primary == Weapon::Whip => 150,
            2 => 122,
            4 => 121,
            6 => match voice.secondary {
                Weapon::Whip => 150,
                Weapon::Shield => 124,
                Weapon::Empty => 129,
                _ => 118,
            },
            7 if voice.secondary == Weapon::Shield => 124,
            3 | 7 => 119,
            9 => 116,
            11 | 45 => 128,
            46 | 47 => 130,
            42..=44 => return [self.slot(voice, 17), None],
            5 | 8 | 10 => return self.hand_swing(voice, action),
            _ => return [None; 2],
        };
        [Some(simple), None]
    }

    fn hand_swing(&mut self, voice: Voice, action: u16) -> [Option<u32>; 2] {
        let voiced = self.roll(3) == 0 || voice.own;
        let mut sound = voiced.then(|| self.slot(voice, 15)).flatten();
        let armed = voice.primary != Weapon::Empty;
        let swing = armed && (voice.primary != Weapon::Whip || action == 10);
        if voice.primary == Weapon::Whip && action != 10 {
            sound = Some(150);
        } else if armed && sound == Some(130) {
            sound = None;
        } else if !armed && (sound.is_none() || action == 10) {
            sound = Some(match self.roll(5) {
                0 => 126,
                1 => 122,
                2 => 130,
                3 => 129,
                _ => 118,
            });
        }
        if action == 5 && matches!(voice.race, 49 | 122) {
            sound = self.slot(voice, 15);
        }
        [swing.then_some(118), sound]
    }

    fn damage(&mut self, voice: Voice, attacker: Option<Voice>, hit: &Damage) -> [Option<u32>; 2] {
        match hit.outcome {
            DamageOutcome::Hit(amount) if amount != 0 => {
                let flesh = self
                    .slot(voice, 4)
                    .filter(|id| (32..=89).contains(id))
                    .and_then(|_| {
                        let basis = if voice.own {
                            u32::try_from(voice.hp?).ok()?
                        } else {
                            u32::from(voice.level) * 30
                        };
                        Some(if basis / amount < 10 { 148 } else { 147 })
                    });
                let variant = usize::try_from(self.roll(4)).unwrap_or_default();
                [flesh, self.slot(voice, 4 + variant)]
            }
            DamageOutcome::Block | DamageOutcome::Parry | DamageOutcome::Riposte => {
                let defense = attacker.map(|source| {
                    if voice.secondary == Weapon::Shield && self.roll(2) == 0 {
                        125
                    } else if source.primary == Weapon::Blade && voice.primary == Weapon::Blade {
                        120
                    } else {
                        132
                    }
                });
                [defense, None]
            }
            DamageOutcome::Rune => [Some(132), None],
            _ => [None; 2],
        }
    }
}

fn titanium(world: &ClientWorld) -> bool {
    crate::generations::dialect(world.generation()).combat_sounds && world.in_world()
}

impl Sounds {
    /// Preserve the living actor's body before the death reducer replaces it.
    pub(crate) fn death_voice(
        world: &ClientWorld,
        update: &WorldUpdate,
        now: Instant,
    ) -> Option<Voice> {
        let WorldUpdate::Game(WorldEvent::Death(death)) = update else {
            return None;
        };
        titanium(world)
            .then(|| Voice::get(world, u16::try_from(death.spawn_id).ok()?, now))
            .flatten()
    }

    pub(crate) fn combat_news(
        &mut self,
        world: &ClientWorld,
        update: &WorldUpdate,
        changes: &Changes,
        death: Option<Voice>,
        now: Instant,
    ) {
        if let Some(voice) = death.filter(|_| !changes.ignored()) {
            let number = self.combat.slot(voice, 10);
            self.voice(voice, [number, None]);
        }
        if !titanium(world) {
            return;
        }
        if let WorldUpdate::Game(WorldEvent::Animation(motion)) = update
            && !changes.ignored()
            && let Some(voice) = Voice::get(world, motion.spawn_id, now)
        {
            let sounds = self.combat.swing(voice, motion.action);
            self.voice(voice, sounds);
        }
        for notice in &changes.notices {
            if let Notice::Damage { damage, .. } = notice
                && damage.kind < eq_client_core::combat::SPELL_DAMAGE_KIND
                && let Some(voice) = Voice::get(world, damage.target_id, now)
            {
                let source = Voice::get(world, damage.source_id, now);
                let sounds = self.combat.damage(voice, source, damage);
                self.voice(voice, sounds);
            }
        }
    }

    fn voice(&mut self, voice: Voice, numbers: [Option<u32>; 2]) {
        let near = voice.size * 0.5;
        if !near.is_finite() || near <= 0.0 {
            return;
        }
        let acoustics = Acoustics {
            near,
            far: near * 24.0,
            gain: if voice.own { 0.8 } else { 1.0 },
        };
        for number in numbers.into_iter().flatten() {
            if let Some(name) = self.numbers.name(number).map(str::to_owned) {
                self.play_at(&name, Some(voice.at), acoustics);
            }
        }
    }
}

#[cfg(test)]
mod tests;
