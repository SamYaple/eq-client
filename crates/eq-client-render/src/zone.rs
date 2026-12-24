//! Showing a zone, the same way offline and online. Every entry first leaves
//! the zone shown before, even one whose assets then fail to load, so nothing
//! of the old zone lingers: its drawn scene, collision, terrain, regions and
//! door models.
use super::{
    Collision, OrbitCamera, Player, SceneEntity, SceneInfo, TerrainSurface, ViewerSettings,
    character, doors, hud, zone_navmesh::ZoneNavMesh,
};
use bevy::{ecs::system::SystemParam, prelude::*};
use eq_client_assets::regions::ZoneRegions;
use eq_client_core::world::Reset;

use eq_client_world::staged::{Staged, Stages};
pub(super) use eq_client_world::zone::{Entry, PreparedEntry, Preparing, layout, placement};

/// What a zone's entry spawns: its scene, the player and the HUD.
use crate::start_scene::spawn_player_and_hud;
use crate::status_box::HudText;

type Roots = Or<(With<SceneEntity>, With<HudText>, With<hud::HudRoot>)>;

/// The zone shown, and what entering and leaving one builds and clears.
#[derive(SystemParam)]
pub(super) struct Scene<'w, 's> {
    roots: Query<'w, 's, Entity, Roots>,
    players: Query<'w, 's, &'static mut Transform, With<Player>>,
    cameras: Query<'w, 's, (Entity, &'static mut OrbitCamera)>,
    projections: Query<'w, 's, &'static Projection>,
    images: ResMut<'w, Assets<Image>>,
    meshes: ResMut<'w, Assets<Mesh>>,
    materials: ResMut<'w, Assets<StandardMaterial>>,
    bindposes: ResMut<'w, Assets<bevy::mesh::skinning::SkinnedMeshInverseBindposes>>,
    nearby: Option<ResMut<'w, super::entities::NearbyEntities>>,
    wardrobe: Option<ResMut<'w, super::outfit::Wardrobe>>,
    items: Option<ResMut<'w, super::item_models::ItemLibrary>>,
    navmesh: Option<ResMut<'w, ZoneNavMesh>>,
    settings: Option<Res<'w, ViewerSettings>>,
    texture_cache: Option<Res<'w, crate::texture_cache::Preference>>,
    warmup: Option<ResMut<'w, eq_client_world::zone::Warmup>>,
}

fn install_native_bases(
    commands: &mut Commands,
    player: Entity,
    (body, head): (
        Option<super::motion::body_model::Selected>,
        Option<super::breath::head::Basis>,
    ),
) {
    if let Some(source) = body {
        commands.entity(player).insert(source);
    }
    if let Some(basis) = head {
        commands.entity(player).insert(basis);
    }
}

impl Scene<'_, '_> {
    pub(super) fn texture_cache(&self) -> Option<eq_client_world::gpu_assets::ZoneCache> {
        self.texture_cache.as_deref()?.cache()
    }

    /// Background work shared by the highlighted character and zone entry.
    pub(super) fn warmup(&mut self) -> Option<&mut eq_client_world::zone::Warmup> {
        self.warmup.as_deref_mut()
    }

    /// Forgets the spawns drawn for an admission the world forgot: a new one,
    /// a camp, or a session that ended.
    pub(super) fn forget(&mut self, reason: Reset, commands: &mut Commands) {
        for (_, mut camera) in &mut self.cameras {
            camera.reset_view();
            camera.level_look();
        }
        let gone = matches!(
            reason,
            Reset::Entered | Reset::Camped | Reset::Lost { ended: true, .. }
        );
        if gone
            && !matches!(reason, Reset::Entered)
            && let Some(read) = self.warmup()
        {
            read.clear();
        }
        if gone {
            for (entity, _) in &self.cameras {
                commands
                    .entity(entity)
                    .remove::<super::camera::FreeCamera>();
            }
            if let Some(nearby) = self.nearby.as_mut() {
                nearby.forget(commands);
            }
            if let Some(wardrobe) = self.wardrobe.as_mut() {
                wardrobe.clear();
            }
            if let Some(items) = self.items.as_mut() {
                items.clear_shapes();
            }
        }
    }

    /// Leaves the zone shown: its scene, the player and the HUD, and
    /// everything built from the zone's assets.
    pub(super) fn leave(&mut self, commands: &mut Commands, regions: &mut ZoneRegions) {
        for entity in &self.roots {
            commands.entity(entity).despawn();
        }
        commands.insert_resource(Collision(None));
        commands.remove_resource::<super::scene_collision::BareTerrain>();
        commands.insert_resource(TerrainSurface(Vec::new()));
        commands.insert_resource(super::weather::Cover::default());
        commands.remove_resource::<super::lighting::SceneLights>();
        commands.remove_resource::<super::water::Sheets>();
        commands.insert_resource(doors::Models::default());
        commands.insert_resource(SceneInfo {
            zone_name: String::new(),
        });
        *regions = ZoneRegions::default();
        if let Some(navmesh) = self.navmesh.as_mut() {
            navmesh.leave();
        }
    }

    /// Draws one shape of each kind of surface, behind the login screen.
    pub(super) fn spawn_surface_shapes(&mut self, commands: &mut Commands) {
        eq_client_world::surface_shapes::spawn(
            commands,
            &mut self.meshes,
            &mut self.materials,
            &mut self.bindposes,
        );
    }

    /// Where a job makes the assets of the entry it prepares.
    pub(super) fn stage(&self) -> Staged {
        self.stages().stage()
    }

    /// Names for a job that makes assets more than once.
    pub(super) fn stages(&self) -> Stages {
        Stages::of(&self.images, &self.meshes, &self.materials, &self.bindposes)
    }

    /// Stores what a job made besides an entry.
    pub(super) fn install(&mut self, staged: Staged) {
        staged.install((
            &mut self.images,
            &mut self.meshes,
            &mut self.materials,
            &mut self.bindposes,
        ));
    }

    /// The archives the spawns' models are read from, which the player's own
    /// model shares.
    pub(super) fn archives(&self) -> eq_client_assets::characters::CharacterArchives {
        self.nearby
            .as_ref()
            .map_or_else(Default::default, |nearby| nearby.archives.clone())
    }

    /// Shows a zone with the player in it, the camera on them, and returns
    /// the player, who exists once the commands apply.
    pub(super) fn enter(
        &mut self,
        commands: &mut Commands,
        prepared: PreparedEntry,
        regions: &mut ZoneRegions,
    ) -> Entity {
        let PreparedEntry {
            zone_name,
            layout,
            regions: zone_regions,
            bounds: _,
            scene,
            character,
            staged,
            placed,
            body,
            native_head,
            native_body,
            scale,
            zone_scale,
            collision,
            bare,
            terrain,
            cover,
            navmesh,
        } = prepared;
        // A clone shares the world's geometry.
        let world = collision.0.clone();
        commands.insert_resource(collision);
        if let Some(bare) = bare {
            commands.insert_resource(bare);
        } else {
            commands.remove_resource::<super::scene_collision::BareTerrain>();
        }
        commands.insert_resource(terrain);
        commands.insert_resource(cover);
        *regions = zone_regions;
        if let (Some(triangles), Some(mesh)) = (navmesh, self.navmesh.as_mut()) {
            let directory = self
                .settings
                .as_ref()
                .and_then(|settings| settings.0.settings_directory.clone());
            let client = self
                .settings
                .as_ref()
                .map_or_else(Default::default, |settings| settings.0.installed_client);
            mesh.start(
                (&zone_name, layout),
                triangles,
                world,
                directory,
                crate::zone_navmesh::settings(client, zone_scale),
            );
        }
        commands.insert_resource(SceneInfo { zone_name });
        self.install(staged);
        scene.spawn(commands);
        let player = spawn_player_and_hud(
            commands,
            placed.translation,
            character.is_none(),
            body,
            &mut self.meshes,
            &mut self.materials,
        );
        if let Some(prepared) = character {
            character::spawn(commands, player, prepared, body.feet_offset, scale);
            install_native_bases(commands, player, (native_body, native_head));
        }
        commands.entity(player).insert(placed);
        self.focus(placed.translation);
        // Each zone entry starts the camera behind the player's new heading;
        // its pitch and zoom stay as chosen. Inferred, item 6.240.
        for (_, mut camera) in &mut self.cameras {
            camera.reset_view();
            camera.level_look();
            super::start_behind(&mut camera, &placed);
        }
        player
    }

    /// Puts the player down somewhere else in the zone, facing as `placed`
    /// says, and turns the view with them: whoever moved them, the server, a
    /// pad or the zone's safe point. First person looks the way they now
    /// face. A chase orbit keeps the offset it had from the last drawn actor,
    /// rather than from the older accepted heading. Whether a view turned.
    pub(super) fn relocate(&mut self, commands: &mut Commands, placed: Transform) -> bool {
        let mut carried = false;
        if let Some(previous) = self.player() {
            let from = previous.rotation.to_euler(EulerRot::YXZ).0;
            let to = placed.rotation.to_euler(EulerRot::YXZ).0;
            let (sine, cosine) = (to - from).sin_cos();
            let turn = sine.atan2(cosine);
            for (entity, mut camera) in &mut self.cameras {
                // No projection is the camera system's existing perspective
                // fallback. Detached transforms use their own free-view yaw;
                // only their retained return-to-chase orbit changes here.
                let perspective = self.projections.get(entity).map_or(true, |projection| {
                    matches!(projection, Projection::Perspective(_))
                });
                if perspective {
                    if camera.is_first_person() {
                        super::start_behind(&mut camera, &placed);
                    } else {
                        camera.yaw += turn;
                    }
                    carried = true;
                }
            }
        }
        self.place(commands, placed, None);
        carried
    }

    /// Places the player without changing the view's yaw; `entered` is a player
    /// this batch spawned, who only exists once the commands apply.
    pub(super) fn place(
        &mut self,
        commands: &mut Commands,
        placed: Transform,
        entered: Option<Entity>,
    ) {
        if let Some(entity) = entered {
            commands.entity(entity).insert(placed);
        } else if let Ok(mut transform) = self.players.single_mut() {
            *transform = placed;
        }
        self.focus(placed.translation);
    }

    /// Where the player is drawn now.
    pub(super) fn player(&self) -> Option<Transform> {
        self.players.single().ok().copied()
    }

    fn focus(&mut self, point: Vec3) {
        for (_, mut camera) in &mut self.cameras {
            camera.focus = point;
        }
    }
}
