use super::super::{Acoustics, Playing, Sounds, VOICES, settings};
use crate::{character::AnimatedCharacter, entities::RemoteEntity, online::OnlineState};
use bevy::{
    audio::{PlaybackMode, SpatialListener},
    prelude::*,
};
use std::collections::HashMap;

#[derive(Default)]
pub(crate) struct Idle {
    key: Option<(u32, u32, &'static str)>,
    number: Option<u32>,
    playing: Option<Entity>,
    volume: f32,
}

impl Idle {
    fn select(
        &mut self,
        race: u32,
        gender: u32,
        clip: &'static str,
        audio: &mut super::CombatSounds,
    ) -> Option<u32> {
        let key = (race, gender, clip);
        if self.key != Some(key) {
            self.key = Some(key);
            let variant = if clip == "O01" {
                let slot = if audio.roll(100) < 49 { 1 } else { 2 };
                audio.races.number(race, gender, slot)
            } else {
                None
            };
            self.number = if race == 29 && matches!(clip, "P02" | "O03") {
                None
            } else {
                variant.or_else(|| audio.races.number(race, gender, 0))
            };
        }
        self.number
    }

    fn stop(&mut self, commands: &mut Commands) {
        if let Some(voice) = self.playing.take() {
            commands.entity(voice).try_despawn();
        }
    }
}

type Audio<'w> = (
    Res<'w, Time<bevy::time::Real>>,
    Res<'w, Assets<AudioSource>>,
    Option<ResMut<'w, Assets<super::super::SpatialSound>>>,
);

/// A living remote actor owns one emitter. Moving its model moves its sound;
/// replacing that model removes its child voice. The body selects another
/// sample only when its displayed pose changes.
pub(crate) fn update(
    mut commands: Commands,
    (online, mut sounds): (Option<Res<OnlineState>>, ResMut<Sounds>),
    (clock, sources, mut spatial): Audio,
    ears: Query<&GlobalTransform, With<SpatialListener>>,
    actors: Query<(Entity, &RemoteEntity, &AnimatedCharacter, &GlobalTransform)>,
    voices: Query<(), With<Playing>>,
    mut states: Local<HashMap<Entity, Idle>>,
) {
    let world = online
        .as_ref()
        .map(|online| online.world())
        .filter(|w| super::titanium(w));
    let ears = ears.iter().next().map(GlobalTransform::translation);
    let mut remaining = VOICES.saturating_sub(voices.iter().len());
    states.retain(|root, state| {
        let present = actors.contains(*root);
        if !present {
            state.stop(&mut commands);
        }
        present
    });
    if sounds.bank.is_none() {
        return;
    }
    for (root, remote, model, position) in &actors {
        let state = states.entry(root).or_default();
        let Some(actor) = world.and_then(|w| w.spawn(remote.id)).filter(|spawn| {
            matches!(
                spawn.state.kind,
                eq_client_core::SpawnKind::Npc | eq_client_core::SpawnKind::Player
            )
        }) else {
            state.stop(&mut commands);
            state.key = None;
            continue;
        };
        let old = state.number;
        let body = &actor.state;
        let number = state.select(
            body.race,
            body.gender,
            model.effect_pose().0,
            &mut sounds.combat,
        );
        let near = (body.size * 0.5).max(2.0);
        let acoustics = Acoustics {
            near,
            far: near * 24.0,
            gain: 1.0,
        };
        let audible = sounds.volume > 0.0
            && !sounds.no_output
            && ears.is_some_and(|ears| ears.distance(position.translation()) <= acoustics.far);
        if old != number || !audible || state.volume.to_bits() != sounds.volume.to_bits() {
            state.stop(&mut commands);
        }
        state.volume = sounds.volume;
        if !audible || state.playing.is_some_and(|id| voices.contains(id)) || remaining == 0 {
            continue;
        }
        let Some(name) = number
            .and_then(|id| sounds.numbers.name(id))
            .map(str::to_owned)
        else {
            continue;
        };
        let Some(source) = sounds.source(&name) else {
            continue;
        };
        let mut voice = commands.spawn((
            ChildOf(root),
            Transform::default(),
            Playing {
                generation: sounds.generation,
                mp3: false,
                started_by: clock.elapsed_secs() + super::super::SILENT,
                until: f32::INFINITY,
            },
            PlaybackSettings {
                mode: PlaybackMode::Loop,
                ..settings(true, sounds.volume, acoustics)
            },
        ));
        if !sounds.realism.attach(
            &mut voice,
            sources.get(&source),
            spatial.as_deref_mut(),
            true,
        ) {
            voice.insert(AudioPlayer(source));
        }
        state.playing = Some(voice.id());
        remaining -= 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pose_chooses_an_idle_variant_once_and_missing_variants_fall_back() {
        let mut state = Idle::default();
        let mut audio = super::super::CombatSounds {
            races: eq_client_assets::sounds::RaceSounds::parse("3^21^22^23\n4^24\n29^25"),
            ..super::super::CombatSounds::default()
        };
        assert_eq!(state.select(3, 0, "P01", &mut audio), Some(21));
        let variant = state.select(3, 0, "O01", &mut audio);
        assert!(matches!(variant, Some(22 | 23)));
        assert_eq!(state.select(3, 0, "O01", &mut audio), variant);
        assert_eq!(state.select(4, 0, "O01", &mut audio), Some(24));
        assert_eq!(state.select(29, 0, "P02", &mut audio), None);
    }
}
