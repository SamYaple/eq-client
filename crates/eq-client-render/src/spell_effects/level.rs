//! Actor appearances requested by the zone. The numeric emitter belongs to the
//! installed actor EDD, and the attachment slot belongs to the visible model.
use super::{
    Actor, Background, Bodies, Drawing, Particles, SpellParticles, Spray, TOTAL_CAP, actor::Window,
    caster_visible, draw, rate_scale,
};
use crate::{online::OnlineState, real_clock::RealClock, scene_collision::TerrainSurface};
use bevy::{prelude::*, transform::helper::TransformHelper};
use eq_client_assets::{
    spells::effects::{ActorEffects, ActorEmission, Emitter, ImageFamily},
    ui::InstalledClient,
};
use eq_client_core::{effects::Particle, world::ClientWorld};
use std::time::Instant;

/// The native actor request lasts 5,000 seconds unless the EDD overrides it.
const REQUEST_WINDOW: f32 = 5_000.0;

#[derive(Resource, Default)]
pub(crate) struct LevelParticles {
    read: Background<Option<ActorEffects>>,
    started: bool,
    finished: bool,
    catalog: Option<ActorEffects>,
    effects: Vec<Appearance>,
}

struct Appearance {
    actor: Actor,
    zone: Box<str>,
    slot: u8,
    effect: u32,
    ground: bool,
    received: Instant,
    running: Option<Running>,
    report: super::EffectReport,
}

impl Appearance {
    fn remove_mesh(&self, commands: &mut Commands) {
        if let Some(mesh) = self.running.as_ref().and_then(|r| r.spray.drawn.as_ref()) {
            commands.entity(mesh.entity).try_despawn();
        }
    }

    fn decision(&mut self, state: &'static str) {
        self.report
            .record("level", self.actor.id, self.effect, state);
    }

    fn visible(&self, world: &ClientWorld, filter: u16) -> bool {
        self.zone.as_ref() == world.zone()
            && self.actor.current(world)
            && caster_visible(world, self.actor.id, filter)
    }
}

struct Running {
    spray: Spray,
    emission: ActorEmission,
    window: Window,
    end: f32,
}

impl LevelParticles {
    fn remaining_room(&self) -> usize {
        let live = self
            .effects
            .iter()
            .filter_map(|appearance| appearance.running.as_ref())
            .map(|running| running.spray.particles.len())
            .sum();
        TOTAL_CAP.saturating_sub(live)
    }

    pub(crate) fn receive(
        &mut self,
        world: &ClientWorld,
        spawn_id: u16,
        rows: &[Particle],
        now: Instant,
    ) {
        let own = world.player().is_some_and(|p| p.spawn_id == spawn_id);
        let actor = Actor::of(world, spawn_id, own);
        debug!(target: "eq_spawn_effect", phase = "lookup", kind = "level", spawn_id, found = actor.is_some(), rows = rows.len());
        let Some(actor) = actor else {
            return;
        };
        for row in rows.iter().take(5) {
            let Ok(slot @ 0..=9) = u8::try_from(row.slot) else {
                continue;
            };
            if !(1..=0x7fff_ffff).contains(&row.effect) || self.effects.len() >= TOTAL_CAP {
                continue;
            }
            self.effects.push(Appearance {
                actor,
                zone: world.zone().into(),
                slot,
                effect: row.effect,
                ground: row.ground.to_le_bytes()[0] != 0,
                received: now,
                running: None,
                report: super::EffectReport::default(),
            });
        }
    }
}

#[allow(clippy::needless_pass_by_value, reason = "Bevy system parameters")]
pub(crate) fn load(settings: Res<crate::ViewerSettings>, mut level: ResMut<LevelParticles>) {
    if !level.started {
        match settings.0.installed_client {
            InstalledClient::Titanium => {}
            InstalledClient::EqMac | InstalledClient::Rof2 => return,
        }
        let Some(directory) = settings.0.eq_directory.clone() else {
            return;
        };
        level.started = true;
        level
            .read
            .start(0, move || match ActorEffects::read(&directory) {
                Ok(effects) => Some(effects),
                Err(error) => {
                    warn!("actor appearance definitions unavailable: {error}");
                    None
                }
            });
    }
    if let Some(catalog) = level.read.poll(Some(0)) {
        level.catalog = catalog;
        level.finished = true;
    }
}

impl Running {
    fn new(emitter: &Emitter, emission: ActorEmission, seed: u32) -> Self {
        let end = if emission.duration < 0.0 {
            -emission.duration
        } else {
            REQUEST_WINDOW
        };
        Self {
            window: Window::new(emission.delay, end),
            end,
            emission,
            spray: Spray {
                emitter: emitter.clone(),
                family: ImageFamily::Actor,
                anchor: None,
                floor: None,
                nimbus: None,
                source: 0,
                caster: false,
                until: None,
                particles: Particles::new(seed),
                drawn: None,
            },
        }
    }
}

fn ground_position(origin: Vec3, height: Option<f32>) -> Option<Vec3> {
    let height = height.filter(|height| *height <= origin.y && *height >= origin.y - 1000.0)?;
    Some(Vec3::new(origin.x, height + 0.05, origin.z))
}

fn placement(
    spray: &mut Spray,
    slot: u8,
    ground: bool,
    character: &crate::character::AnimatedCharacter,
    poses: &TransformHelper,
    terrain: Option<&TerrainSurface>,
) -> Option<Vec3> {
    if let Some(fixed) = spray.floor {
        return Some(fixed);
    }
    let joint = character
        .asset
        .spell_point(slot)
        .and_then(|idx| character.bone_entity(idx))?;
    let position = poses.compute_global_transform(joint).ok()?.translation();
    if !ground {
        return Some(position);
    }
    let height = terrain?.height_below(position.x, position.z, position.y);
    spray.floor = ground_position(position, height);
    spray.floor
}

/// The local model and remote models occupy distinct render roots.
fn renders(actor: Actor, own: bool, remote: Option<&crate::entities::RemoteEntity>) -> bool {
    match (actor.incarnation, own) {
        (None, true) => true,
        (Some(_), false) => remote.is_some_and(|remote| remote.id == actor.id),
        (None, false) | (Some(_), true) => false,
    }
}

type View<'w, 's> = (
    Query<'w, 's, &'static GlobalTransform, With<crate::OrbitCamera>>,
    Option<Res<'w, TerrainSurface>>,
);
type State<'w> = (
    Res<'w, OnlineState>,
    Res<'w, crate::ViewerSettings>,
    Res<'w, crate::options::OptionsState>,
    Res<'w, Time>,
    RealClock<'w>,
);

#[allow(clippy::needless_pass_by_value, reason = "Bevy system parameters")]
pub(crate) fn update(
    mut commands: Commands,
    (online, settings, options, time, clock): State,
    (mut level, mut pictures): (ResMut<LevelParticles>, ResMut<SpellParticles>),
    (bodies, poses): (Bodies, TransformHelper),
    (camera, terrain): View,
    (mut meshes, mut materials, mut images): Drawing,
) {
    let world = online.world();
    let supported = match settings.0.installed_client {
        InstalledClient::Titanium => true,
        InstalledClient::EqMac | InstalledClient::Rof2 => false,
    };
    let options = &options.options;
    let rate = rate_scale(options.actor_particle_density);
    let opacity = f32::from(options.actor_particle_opacity.min(100)) / 100.0;
    let near = 2.0 * f32::from(1 + options.actor_particle_near_clip.min(3));
    let eye = camera.iter().next();
    let now = clock.now();
    let mut room = level.remaining_room();
    let LevelParticles {
        effects,
        catalog,
        finished,
        ..
    } = &mut *level;
    effects.retain_mut(|effect| {
        let mut state = "culled";
        let keep = (|| {
            if !supported
                || rate == 0.0
                || opacity == 0.0
                || !effect.visible(world, options.actor_particle_filter)
            {
                return None;
            }
            let Some(definitions) = catalog.as_ref() else {
                state = if *finished {
                    "catalog_unavailable"
                } else {
                    "waiting_catalog"
                };
                return (!*finished).then_some(());
            };
            state = "missing_emitter";
            let (emitter, emission) = definitions.get(effect.effect)?;
            let seed = effect.effect ^ u32::from(effect.actor.id);
            let running = effect
                .running
                .get_or_insert_with(|| Running::new(emitter, *emission, seed));
            let elapsed = now.saturating_duration_since(effect.received).as_secs_f32();
            state = "expired";
            if elapsed >= running.end + emitter.life {
                return None;
            }
            let model = bodies
                .iter()
                .find(|(_, remote, own)| renders(effect.actor, *own, *remote));
            let (Some(eye), Some((character, _, _))) = (eye.filter(|_| world.connected()), model)
            else {
                // Admission, the camera and the render rig can become ready in
                // different frames. Keep an unstarted stage only until its own
                // birth deadline; it must never flash later on a fresh clock.
                state = if model.is_none() {
                    "waiting_model"
                } else {
                    "waiting_view"
                };
                return (elapsed < running.end && running.spray.drawn.is_none()).then_some(());
            };
            if effect.ground && terrain.is_none() && running.spray.floor.is_none() {
                state = "waiting_terrain";
                return (elapsed < running.end).then_some(());
            }
            let spray = &mut running.spray;
            state = "missing_attachment_or_floor";
            let origin = placement(
                spray,
                effect.slot,
                effect.ground,
                character,
                &poses,
                terrain.as_deref(),
            )?;
            let dt = time.delta_secs().min(0.1);
            spray.particles.step(emitter, origin, dt, 0.0, &mut room);
            let births = running.window.births(elapsed, dt, running.emission, rate);
            spray.particles.burst(emitter, origin, births, &mut room);
            state = "expired";
            if elapsed >= running.end && spray.particles.len() == 0 {
                return None;
            }
            draw(
                &mut commands,
                spray,
                (&mut pictures, &mut materials, &mut images),
                &mut meshes,
                ((eye.right().into(), eye.up().into()), &character.layers),
                (opacity, Some((eye.translation(), near * near))),
            );
            state = super::trace::draw_decision(spray.drawn.as_ref(), spray.particles.len());
            Some(())
        })()
        .is_some();
        effect.decision(state);
        if !keep {
            effect.remove_mesh(&mut commands);
        }
        keep
    });
}

#[cfg(test)]
mod tests;
