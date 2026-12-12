//! Continuous actor effects on authored points of drawn held items.
use super::{
    Actor, Bodies, Drawing, Particles, SpellParticles, Spray, TOTAL_CAP, caster_visible, draw,
    rate_scale,
};
use bevy::{prelude::*, transform::helper::TransformHelper};
use eq_client_assets::{
    items::{ActorTiming, ItemEmitter},
    spells::effects::{ActorEmission, ImageFamily},
    ui::InstalledClient,
};
use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

/// A rigid item with points supplied by the same installed archive as its mesh.
#[derive(Component)]
pub(crate) struct Mounted {
    emitters: Arc<[ItemEmitter]>,
    rig: Option<HeldRig>,
}

struct HeldRig {
    shape: Arc<crate::item_models::Rig>,
    joints: Vec<Entity>,
}

#[derive(Component)]
pub(crate) struct ItemJoint;

impl Mounted {
    #[cfg(test)]
    pub(crate) const fn new(emitters: Arc<[ItemEmitter]>) -> Self {
        Self {
            emitters,
            rig: None,
        }
    }

    pub(crate) fn on_item(
        emitters: Arc<[ItemEmitter]>,
        rig: Option<(Arc<crate::item_models::Rig>, Vec<Entity>)>,
    ) -> Self {
        Self {
            emitters,
            rig: rig.map(|(shape, joints)| HeldRig { shape, joints }),
        }
    }

    fn carrier(&self, origin: Entity, bone: Option<usize>) -> Option<Entity> {
        match bone {
            None => Some(origin),
            Some(index) => self.rig.as_ref()?.joints.get(index).copied(),
        }
    }
}

/// Poses each rigged item on its own bones from the animation its owner drew.
/// This runs even with actor particles disabled.
pub(crate) fn pose_equipment(
    bodies: Bodies,
    mounted: Query<&Mounted>,
    mut joints: Query<&mut Transform, With<ItemJoint>>,
) {
    for (body, _, _) in &bodies {
        let (clip, elapsed, length) = body.effect_pose();
        for held in body.held.iter().flatten() {
            let Ok(mounted) = mounted.get(held.entity) else {
                continue;
            };
            let Some(rig) = &mounted.rig else { continue };
            let asset = &rig.shape.asset;
            let (clip, looping) = if asset.clip_seconds(clip).is_some() {
                (clip, length.is_some())
            } else {
                (eq_client_assets::characters::STANDING_CLIP, true)
            };
            for (&entity, matrix) in rig.joints.iter().zip(asset.joints(clip, elapsed, looping)) {
                if let Ok(mut joint) = joints.get_mut(entity) {
                    joint.set_if_neq(Transform::from_matrix(matrix));
                }
            }
        }
    }
}

struct ItemSpray {
    offset: Vec3,
    bone: Option<usize>,
    floor: bool,
    timing: ActorTiming,
    emission: ActorEmission,
    playback: Option<Playback>,
    window: Option<Window>,
    spray: Spray,
}

#[derive(Clone, Copy)]
struct Playback {
    clip: &'static str,
    at: f32,
    cycle: f32,
}

impl Playback {
    fn new((clip, elapsed, length): (&'static str, f32, Option<f32>)) -> Self {
        let (at, cycle) = length
            .filter(|length| *length > 0.0)
            .map_or((elapsed, 0.0), |length| {
                (elapsed % length, (elapsed / length).floor())
            });
        Self { clip, at, cycle }
    }

    fn started_after(self, last: Self) -> bool {
        self.clip != last.clip || self.cycle.total_cmp(&last.cycle).is_ne() || self.at < last.at
    }
}

pub(super) struct Window {
    first: f32,
    end: f32,
    initial: bool,
    next_tick: f32,
}

impl Window {
    pub(super) fn new(first: f32, end: f32) -> Self {
        Self {
            first,
            end,
            initial: true,
            next_tick: first,
        }
    }

    #[allow(
        clippy::cast_sign_loss,
        clippy::cast_possible_truncation,
        reason = "nonnegative bounded particle counts"
    )]
    pub(super) fn births(
        &mut self,
        now: f32,
        step: f32,
        emission: ActorEmission,
        density: f32,
    ) -> usize {
        if now < self.first {
            return 0;
        }
        // Some installed hit effects request just 1 ms and only an initial
        // batch. A rendered frame crossing that marker still gives the batch
        // its one turn. A missed window older than this frame stays expired.
        let crossed = self.initial && now - step <= self.first;
        if now >= self.end && !crossed {
            return 0;
        }
        let interval = tick_interval(emission, density);
        if std::mem::take(&mut self.initial) {
            let initial = f32::from(emission.initial);
            self.next_tick = now + interval;
            return (initial * density).floor().max(initial.min(16.0)) as usize;
        }
        if now < self.next_tick || !interval.is_finite() {
            return 0;
        }
        let ticks = ((now - self.next_tick) / interval).floor() + 1.0;
        self.next_tick += ticks * interval;
        let batch = f32::from(emission.batch);
        let batch = if emission.batch < 16 {
            batch
        } else {
            (batch * density).floor()
        };
        (ticks * batch) as usize
    }
}

fn tick_interval(emission: ActorEmission, density: f32) -> f32 {
    let rate = if emission.batch < 16 {
        emission.ticks * density
    } else {
        emission.ticks
    };
    rate.recip()
}

impl ItemSpray {
    fn new(source: &ItemEmitter, seed: u32) -> Self {
        Self {
            offset: Vec3::from_array(source.offset),
            bone: source.bone,
            floor: source.floor,
            timing: source.timing,
            emission: source.emission,
            playback: None,
            window: None,
            spray: Spray {
                emitter: source.emitter.clone(),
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

    fn action(&mut self, now: f32, playing: Playback) {
        let begins = self
            .playback
            .replace(playing)
            .is_none_or(|last| playing.started_after(last));
        match self.timing {
            ActorTiming::Continuous if self.window.is_none() => {
                self.window = Some(Window::new(now + self.emission.delay, f32::INFINITY));
            }
            ActorTiming::Animation {
                clip,
                delay,
                duration,
            } if begins && playing.clip == clip => {
                let start = now - playing.at + delay;
                let length = if self.emission.duration < 0.0 {
                    -self.emission.duration
                } else if duration > 0.0 {
                    duration
                } else {
                    self.emission.duration
                };
                self.window = Some(Window::new(start + self.emission.delay, start + length));
            }
            ActorTiming::Animation { .. } | ActorTiming::Continuous => {}
        }
    }
}

fn sprays(emitters: &[ItemEmitter], id: Entity) -> Vec<ItemSpray> {
    emitters
        .iter()
        .enumerate()
        .map(|(index, emitter)| {
            let seed = id.index().index() ^ u32::try_from(index).unwrap_or_default();
            ItemSpray::new(emitter, seed)
        })
        .collect()
}

/// Presentation ownership follows the exact item entity and current admission.
#[derive(Resource, Default)]
pub(crate) struct HeldEffects {
    scene: Option<(u64, String)>,
    items: HashMap<Entity, Vec<ItemSpray>>,
}

fn remove_sprays(commands: &mut Commands, sprays: &mut [ItemSpray]) {
    for item in sprays {
        if let Some(drawn) = item.spray.drawn.take() {
            commands.entity(drawn.entity).try_despawn();
        }
    }
}

impl HeldEffects {
    fn clear(&mut self, commands: &mut Commands) {
        for (_, mut sprays) in self.items.drain() {
            remove_sprays(commands, &mut sprays);
        }
    }
}

type Held<'w, 's> =
    Query<'w, 's, (&'static Mounted, &'static Visibility), With<crate::character::HeldItem>>;
type Models<'w, 's> = (Bodies<'w, 's>, Held<'w, 's>, TransformHelper<'w, 's>);
type ActorFrame<'w> = (
    Res<'w, crate::online::OnlineState>,
    Res<'w, crate::ViewerSettings>,
    Res<'w, crate::options::OptionsState>,
    Res<'w, Time>,
);

struct Frame<'a> {
    now: f32,
    dt: f32,
    rate: f32,
    facing: (Vec3, Vec3),
    paint: (f32, Option<(Vec3, f32)>),
    terrain: Option<&'a crate::scene_collision::TerrainSurface>,
}

type Scenery<'w, 's> = (
    Query<'w, 's, &'static GlobalTransform, With<crate::OrbitCamera>>,
    Option<Res<'w, crate::scene_collision::TerrainSurface>>,
);

#[allow(
    clippy::needless_pass_by_value,
    clippy::too_many_lines,
    reason = "Bevy actor ownership and attachment frame"
)]
pub(crate) fn update(
    mut commands: Commands,
    (online, settings, options, time): ActorFrame,
    (mut effects, mut pictures): (ResMut<HeldEffects>, ResMut<SpellParticles>),
    (bodies, items, poses): Models,
    (camera, terrain): Scenery,
    (mut meshes, mut materials, mut images): Drawing,
) {
    let world = online.world();
    let admission = world.session_id().filter(|_| world.connected());
    if !effects
        .scene
        .as_ref()
        .is_some_and(|(id, zone)| Some(*id) == admission && zone == world.zone())
    {
        effects.clear(&mut commands);
        effects.scene = admission.map(|id| (id, world.zone().to_owned()));
    }
    let supported = match settings.0.installed_client {
        InstalledClient::Titanium => admission.is_some(),
        InstalledClient::EqMac | InstalledClient::Rof2 => false,
    };
    let rate = rate_scale(options.options.actor_particle_density);
    let opacity = f32::from(options.options.actor_particle_opacity.min(100)) / 100.0;
    let Some(eye) = camera
        .iter()
        .next()
        .filter(|_| supported && rate > 0.0 && opacity > 0.0)
    else {
        effects.clear(&mut commands);
        return;
    };
    let near = 2.0 * f32::from(1 + options.options.actor_particle_near_clip.min(3));
    let frame = Frame {
        now: time.elapsed_secs(),
        dt: time.delta_secs().min(0.1),
        rate,
        facing: (eye.right().into(), eye.up().into()),
        paint: (opacity, Some((eye.translation(), near * near))),
        terrain: terrain.as_deref(),
    };
    let mut live = HashSet::new();
    let mut room = TOTAL_CAP.saturating_sub(
        effects
            .items
            .values()
            .flatten()
            .map(|item| item.spray.particles.len())
            .sum(),
    );
    for (character, remote, own) in &bodies {
        let id = if own {
            world.player().map(|player| player.spawn_id)
        } else {
            remote.map(|remote| remote.id)
        };
        let Some(actor) = id.and_then(|id| Actor::of(world, id, own)) else {
            continue;
        };
        if !caster_visible(world, actor.id, options.options.actor_particle_filter) {
            continue;
        }
        let playing = Playback::new(character.effect_pose());
        let emitters = character.asset.actor_emitters();
        if !emitters.is_empty() {
            let entity = character.model;
            live.insert(entity);
            let state = effects
                .items
                .entry(entity)
                .or_insert_with(|| sprays(emitters, entity));
            for item in state {
                let bone = item.bone.and_then(|index| character.bone_entity(index));
                if let Ok(pose) = poses.compute_global_transform(bone.unwrap_or(entity)) {
                    step_item(
                        item,
                        &frame,
                        playing,
                        pose.transform_point(item.offset),
                        &mut room,
                        (
                            &mut commands,
                            &mut pictures,
                            &mut materials,
                            &mut images,
                            &mut meshes,
                            &character.layers,
                        ),
                    );
                }
            }
        }
        for held in character.held.iter().flatten() {
            let Ok((mounted, Visibility::Inherited | Visibility::Visible)) = items.get(held.entity)
            else {
                continue;
            };
            live.insert(held.entity);
            let sprays = effects
                .items
                .entry(held.entity)
                .or_insert_with(|| sprays(&mounted.emitters, held.entity));
            for item in sprays {
                let Some(carrier) = mounted.carrier(held.entity, item.bone) else {
                    continue;
                };
                let Ok(pose) = poses.compute_global_transform(carrier) else {
                    continue;
                };
                step_item(
                    item,
                    &frame,
                    playing,
                    pose.transform_point(item.offset),
                    &mut room,
                    (
                        &mut commands,
                        &mut pictures,
                        &mut materials,
                        &mut images,
                        &mut meshes,
                        &character.layers,
                    ),
                );
            }
        }
    }
    effects.items.retain(|item, sprays| {
        if live.contains(item) {
            return true;
        }
        remove_sprays(&mut commands, sprays);
        false
    });
}

type Paint<'a, 'w, 's> = (
    &'a mut Commands<'w, 's>,
    &'a mut SpellParticles,
    &'a mut Assets<StandardMaterial>,
    &'a mut Assets<Image>,
    &'a mut Assets<Mesh>,
    &'a bevy::camera::visibility::RenderLayers,
);

fn step_item(
    item: &mut ItemSpray,
    frame: &Frame<'_>,
    playback: Playback,
    mut position: Vec3,
    room: &mut usize,
    (commands, pictures, materials, images, meshes, layers): Paint<'_, '_, '_>,
) {
    item.action(frame.now, playback);
    let spray = &mut item.spray;
    spray
        .particles
        .step(&spray.emitter, position, frame.dt, 0.0, room);
    let floor = !item.floor
        || frame
            .terrain
            .and_then(|terrain| terrain.height_below(position.x, position.z, position.y + 0.1))
            .is_some_and(|height| {
                position.y = height;
                true
            });
    if floor && let Some(window) = item.window.as_mut() {
        let count = window.births(frame.now, frame.dt, item.emission, frame.rate);
        spray.particles.burst(&spray.emitter, position, count, room);
    }
    if spray.particles.len() > 0 || spray.drawn.is_some() {
        draw(
            commands,
            spray,
            (pictures, materials, images),
            meshes,
            (frame.facing, layers),
            frame.paint,
        );
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::{
        character::{self, HeldItem},
        online::{OnlineState, testing},
        spell_effects::Picture,
    };
    use bevy::ecs::system::RunSystemOnce;
    use eq_client_assets::{characters::Attachment, spells::effects::Emitter};
    use std::{path::PathBuf, time::Duration};

    #[test]
    fn attack_and_cast_windows_start_once_and_stop_at_authored_deadlines() {
        let (mut world, root) = scene();
        mount(&mut world, root);
        let mut query = world.query::<&Mounted>();
        let mut source = query.single(&world).unwrap().emitters[0].clone();
        source.timing = ActorTiming::Animation {
            clip: "C05",
            delay: 0.5,
            duration: 0.25,
        };
        source.emission.initial = 3;
        let mut attack = ItemSpray::new(&source, 1);
        let play = |clip, at| Playback::new((clip, at, None));
        attack.action(1.0, play("P01", 0.0));
        assert!(attack.window.is_none());
        attack.action(1.0, play("C05", 0.0));
        let births = |spray: &mut ItemSpray, now| {
            spray
                .window
                .as_mut()
                .unwrap()
                .births(now, 0.01, spray.emission, 1.0)
        };
        assert_eq!(births(&mut attack, 1.49), 0);
        assert_eq!(births(&mut attack, 1.50), 3);
        attack.action(1.51, play("C05", 0.51));
        assert_eq!(births(&mut attack, 1.51), 0);
        assert_eq!(births(&mut attack, 1.75), 0);
        attack.action(2.0, play("C05", 0.0));
        assert_eq!(births(&mut attack, 2.5), 3);

        source.timing = ActorTiming::Animation {
            clip: "T04",
            delay: 0.0,
            duration: 5.0,
        };
        source.emission.duration = -0.25;
        let mut cast = ItemSpray::new(&source, 1);
        cast.action(3.0, play("C05", 0.0));
        assert!(cast.window.is_none());
        cast.action(3.0, play("T04", 0.0));
        assert_eq!(births(&mut cast, 3.0), 3);
        assert_eq!(births(&mut cast, 3.25), 0);
    }

    #[test]
    fn a_frame_crossing_a_subframe_attack_emits_the_initial_batch_once() {
        let emission = ActorEmission {
            initial: 15,
            ..ActorEmission::default()
        };
        let mut burst = Window::new(1.2, 1.201);
        assert_eq!(burst.births(1.19, 0.03, emission, 1.0), 0);
        assert_eq!(burst.births(1.22, 0.03, emission, 1.0), 15);
        assert_eq!(burst.births(1.23, 0.03, emission, 1.0), 0);
        let mut missed = Window::new(1.2, 1.201);
        assert_eq!(missed.births(1.4, 0.1, emission, 1.0), 0);
    }

    pub(in crate::spell_effects) fn scene() -> (World, Entity) {
        let mut world = World::new();
        character::testing::stores(&mut world);
        world.init_resource::<HeldEffects>();
        world.init_resource::<Time>();
        world.init_resource::<crate::ViewerSettings>();
        world.init_resource::<crate::options::OptionsState>();
        let material = world
            .resource_mut::<Assets<StandardMaterial>>()
            .add(StandardMaterial::default());
        world.insert_resource(SpellParticles {
            directory: Some(PathBuf::from("synthetic")),
            images: [(
                (ImageFamily::Actor, "test.tga".into()),
                Picture::Ready(material),
            )]
            .into_iter()
            .collect(),
            ..SpellParticles::default()
        });
        let mut online = OnlineState::new(true);
        testing::admit(&mut online, 7, testing::player(12));
        world.insert_resource(online);

        world.spawn((
            crate::OrbitCamera {
                focus: Vec3::ZERO,
                radius: 10.0,
                yaw: 0.0,
                pitch: 0.0,
                pulled: None,
                view: default(),
                look: 0.0,
            },
            GlobalTransform::IDENTITY,
        ));
        let prepared = character::testing::prepared(&mut world);
        let root = character::testing::drawn(&mut world, &prepared);
        world.entity_mut(root).insert(crate::Player);
        (world, root)
    }

    fn mount(world: &mut World, root: Entity) -> Entity {
        let item = world
            .spawn((
                HeldItem,
                Mounted::new(Arc::from([ItemEmitter {
                    offset: [1.0, 0.0, 0.0],
                    bone: None,
                    timing: ActorTiming::Continuous,
                    floor: false,
                    emission: ActorEmission {
                        initial: 1,
                        batch: 1,
                        ticks: 20.0,
                        ..ActorEmission::default()
                    },
                    emitter: Emitter {
                        name: "Synthetic".into(),
                        image: "test.tga".into(),
                        rate: 20.0,
                        life: 1.0,
                        spread: 0.0,
                        velocity: [0.0; 3],
                        acceleration: [0.0; 3],
                        size: 0.5,
                        colors: [[255; 3]; 2],
                        cells: 1,
                    },
                }])),
                Transform::from_xyz(10.0, 0.0, 0.0),
                Visibility::Inherited,
                ChildOf(root),
            ))
            .id();
        world
            .get_mut::<character::AnimatedCharacter>(root)
            .unwrap()
            .held[0] = Some(character::Held {
            number: 10749,
            entity: item,
            point: Attachment::RightHand,
        });
        item
    }

    fn tick(world: &mut World) {
        world
            .resource_mut::<Time>()
            .advance_by(Duration::from_millis(50));
        world.run_system_once(update).unwrap();
    }

    #[test]
    fn actor_particles_follow_the_held_pose_and_clear_with_the_item_and_admission() {
        let (mut world, root) = scene();
        let item = mount(&mut world, root);
        tick(&mut world);
        let position = |world: &World| {
            world.resource::<HeldEffects>().items[&item][0]
                .spray
                .particles
                .live
                .last()
                .unwrap()
                .position
        };
        assert_eq!(position(&world), Vec3::new(11.0, 0.0, 0.0));
        let first_mesh = world.resource::<HeldEffects>().items[&item][0]
            .spray
            .drawn
            .as_ref()
            .unwrap()
            .entity;
        world.get_mut::<Transform>(item).unwrap().translation.x = 20.0;
        tick(&mut world);
        assert_eq!(position(&world), Vec3::new(21.0, 0.0, 0.0));

        world.despawn(item);
        tick(&mut world);
        assert_eq!(world.resource::<HeldEffects>().items.len(), 0);
        assert!(world.get_entity(first_mesh).is_err());

        let replacement = mount(&mut world, root);
        tick(&mut world);
        assert_eq!(world.resource::<HeldEffects>().items.len(), 1);
        testing::connect(&mut world.resource_mut::<OnlineState>(), false);
        tick(&mut world);
        assert_eq!(world.resource::<HeldEffects>().items.len(), 0);
        assert!(world.get_entity(replacement).is_ok());
    }

    #[test]
    fn actor_particle_filter_and_near_clip_use_the_owner_and_camera() {
        let (mut world, root) = scene();
        let item = mount(&mut world, root);
        // The draw origin is 4 units from the camera after its EQPT offset.
        world.get_mut::<Transform>(item).unwrap().translation.x = 3.0;
        world.entity_mut(root).remove::<crate::Player>();
        world
            .entity_mut(root)
            .insert(crate::entities::RemoteEntity::new(9, None, 6.0));
        testing::spawn_entry(
            &mut world.resource_mut::<OnlineState>(),
            9,
            testing::pet(9, 0),
        );

        world
            .resource_mut::<crate::options::OptionsState>()
            .options
            .actor_particle_near_clip = 3;
        tick(&mut world);
        let is_drawn = |world: &World| {
            world.resource::<HeldEffects>().items[&item][0]
                .spray
                .drawn
                .is_some()
        };
        assert!(!is_drawn(&world));
        world
            .resource_mut::<crate::options::OptionsState>()
            .options
            .actor_particle_near_clip = 0;
        tick(&mut world);
        assert!(is_drawn(&world));
        world
            .resource_mut::<crate::options::OptionsState>()
            .options
            .actor_particle_filter = 0;
        tick(&mut world);
        assert_eq!(world.resource::<HeldEffects>().items.len(), 0);
    }

    #[test]
    fn actor_particle_density_and_opacity_stop_the_held_producer() {
        let (mut world, root) = scene();
        mount(&mut world, root);
        tick(&mut world);
        assert_eq!(world.resource::<HeldEffects>().items.len(), 1);
        world
            .resource_mut::<crate::options::OptionsState>()
            .options
            .actor_particle_density = 0;
        tick(&mut world);
        assert_eq!(world.resource::<HeldEffects>().items.len(), 0);
        world
            .resource_mut::<crate::options::OptionsState>()
            .options
            .actor_particle_density = 3;
        world
            .resource_mut::<crate::options::OptionsState>()
            .options
            .actor_particle_opacity = 0;
        tick(&mut world);
        assert_eq!(world.resource::<HeldEffects>().items.len(), 0);
    }
}
