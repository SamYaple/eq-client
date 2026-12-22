//! Keep a model on the outline camera alone when the ordinary scene has
//! clipped it. These roots have no `RemoteEntity`, nameplate or picking entry.
use super::{MASK_LAYER, Mask, NearbyEntities, OrbitCamera, WatchState};
use crate::{
    character,
    entities::{Drawn, DrawnSpawn, Resolve},
    online::OnlineState,
};
use bevy::{camera::visibility::RenderLayers, prelude::*};
use eq_client_core::{
    SpawnKind, render_position,
    world::{ClientWorld, Spawn},
};
use eq_client_world::staged::{Stages, StoreNames};

#[cfg(test)]
#[path = "distant_tests.rs"]
mod tests;

#[derive(Component)]
pub(crate) struct Distant {
    id: u16,
    source: DrawnSpawn,
    session: Option<u64>,
    zone_scale: Option<u32>,
    scale: f32,
    height: f32,
}

impl Distant {
    fn current(&self, world: &ClientWorld, spawn: &Spawn) -> bool {
        self.session == world.session_id()
            && self.zone_scale == world.classic_model_scale_flag()
            && self.source == DrawnSpawn::of(spawn)
    }
}

/// Keep the same perspective, expanding only the silhouette camera's far plane.
pub(super) fn projection(view: &Projection, reach: f32) -> Projection {
    let mut copy = view.clone();
    if let Projection::Perspective(lens) = &mut copy {
        lens.far = lens.far.max(reach);
    }
    copy
}

struct View<'a> {
    eye: &'a Transform,
    lens: &'a PerspectiveProjection,
    pixels: f32,
}

impl View<'_> {
    fn depth(&self, point: Vec3) -> f32 {
        (point - self.eye.translation).dot(*self.eye.forward())
    }

    // An edge filter cannot find a silhouette that falls between samples.
    // Keep a distant body's height at least eight mask pixels at its bearing.
    fn place(&self, model: &Distant, pose: Transform, mask: &mut Mask) -> Transform {
        let depth = self.depth(pose.translation);
        let span = 2.0 * depth * (self.lens.fov * 0.5).tan();
        let height = model.height.max(8.0 * span / self.pixels);
        mask.reach = mask.reach.max(depth + 2.0 * height);
        pose.with_scale(Vec3::splat(model.scale * height / model.height))
    }
}

fn candidate(
    world: &ClientWorld,
    spawn: &Spawn,
    reveal: bool,
    hidden: Option<&crate::corpses::HiddenCorpses>,
    tracked: bool,
) -> bool {
    let s = &spawn.state;
    tracked
        && !matches!(s.kind, SpawnKind::Unknown(_))
        && world.player().is_some_and(|p| p.spawn_id != s.spawn_id)
        && world.carriers().latest(s.spawn_id).is_none()
        && eq_client_core::races::drawn(s.race)
        && (reveal || (world.can_see(s) && !world.hides_by_body(s)))
        && !hidden.is_some_and(|list| list.hides(s.spawn_id))
}

fn create(
    commands: &mut Commands,
    (nearby, stages): (&mut NearbyEntities, &Stages),
    world: &ClientWorld,
    settings: &crate::ViewerSettings,
    spawn: &Spawn,
) -> Option<(Entity, Distant)> {
    let s = &spawn.state;
    let client = settings.0.installed_client;
    let chosen = nearby.luclin?;
    let model = nearby.resolve(
        world,
        settings.0.eq_directory.as_deref()?,
        (s.race, s.gender, s.kind),
        chosen,
        false,
        stages,
    )?;
    let asset = model.asset?;
    let drawn = Drawn::of(client, world, (model.race, s.gender, s.size));
    let scale = drawn.scale.max(0.01);
    let root = commands.spawn(Visibility::Inherited).id();
    character::spawn_on_layers(
        commands,
        root,
        &asset,
        drawn.feet() / scale,
        &RenderLayers::layer(MASK_LAYER),
    );
    commands.entity(root).remove::<crate::names::Overhead>();
    if matches!(s.kind, SpawnKind::PlayerCorpse | SpawnKind::NpcCorpse) {
        commands.entity(root).insert(character::Corpse {
            fell: world.died_at(s.spawn_id),
            length: asset.lying().map(|length| length * scale),
            tilt: None,
        });
    }
    Some((
        root,
        Distant {
            id: s.spawn_id,
            source: DrawnSpawn::of(spawn),
            session: world.session_id(),
            zone_scale: world.classic_model_scale_flag(),
            scale,
            height: (asset.height() * scale).max(0.01),
        },
    ))
}

type Copies<'w, 's> =
    Query<'w, 's, (Entity, &'static Distant, &'static mut Transform), Without<OrbitCamera>>;

pub(super) fn update(
    mut commands: Commands,
    (online, options, watches, loading): (
        Res<OnlineState>,
        Res<crate::map::Presentation>,
        Res<WatchState>,
        Option<Res<crate::loading::Loading>>,
    ),
    (settings, config, hidden, real): (
        Res<crate::ViewerSettings>,
        Res<crate::options::OptionsState>,
        Option<Res<crate::corpses::HiddenCorpses>>,
        crate::real_clock::RealClock,
    ),
    (mut nearby, mut mask, names): (ResMut<NearbyEntities>, ResMut<Mask>, StoreNames),
    cameras: Query<(&Camera, &Transform, &Projection), With<OrbitCamera>>,
    visibility: Query<&Visibility>,
    mut copies: Copies,
) {
    mask.reach = 0.0;
    mask.replaced.clear();
    let mut old = std::collections::BTreeMap::new();
    for (entity, model, pose) in &mut copies {
        old.insert(model.id, (entity, model, pose));
    }
    let world = online.world();
    if super::enabled(&online, &options, &watches, loading.as_deref())
        && let Ok((camera, eye, Projection::Perspective(lens))) = cameras.single()
        && camera.is_active
    {
        let size = camera
            .physical_viewport_size()
            .and_then(super::texture_size)
            .unwrap_or(UVec2::splat(super::MAX_MASK_EDGE));
        let view = View {
            eye,
            lens,
            pixels: f32::from(u16::try_from(size.y.max(1)).expect("bounded mask height")),
        };
        let reveal = config
            .options
            .qol
            .on(eq_client_core::qol::Fix::ShowInvisible);
        // Use the ordinary loader's cache and allow at most one new model per frame.
        let mut created = false;
        let now = real.now();
        for (&id, spawn) in world.spawns() {
            if !candidate(
                world,
                spawn,
                reveal,
                hidden.as_deref(),
                watches.tracks(&spawn.state.name),
            ) {
                continue;
            }
            let at = spawn.carried(crate::generations::speaks(settings.0.installed_client), now);
            let point = Vec3::from_array(render_position(at));
            let depth = view.depth(point);
            let root = nearby.rendered.get(&id).copied();
            let shown =
                root.is_some_and(|e| visibility.get(e).is_ok_and(|v| *v != Visibility::Hidden));
            if !needs_copy(depth, lens, shown) || !at.heading.is_finite() {
                continue;
            }
            let pose = Transform::from_translation(point).with_rotation(Quat::from_rotation_y(
                eq_client_core::render_heading(at.heading),
            ));
            if old
                .get(&id)
                .is_some_and(|(_, model, _)| model.current(world, spawn))
                && let Some((_, model, mut transform)) = old.remove(&id)
            {
                transform.set_if_neq(view.place(model, pose, &mut mask));
            } else if !created
                && let Some((entity, model)) = create(
                    &mut commands,
                    (&mut nearby, &names.stages()),
                    world,
                    &settings,
                    spawn,
                )
            {
                commands
                    .entity(entity)
                    .insert((view.place(&model, pose, &mut mask), model));
                created = true;
            } else {
                continue;
            }
            mask.replaced.extend(root);
        }
    }
    for (entity, _, _) in old.into_values() {
        commands.entity(entity).despawn();
    }
}

fn needs_copy(depth: f32, lens: &PerspectiveProjection, shown: bool) -> bool {
    depth.is_finite() && depth > lens.near && (!shown || depth > lens.far)
}
