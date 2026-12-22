//! Apply graphics to the current scene. The saved next-start order and a
//! one-run choice are independent. Only the latest explicit Apply can finish.
use super::pack_options::Browser;
use crate::{
    SceneEntity, SceneInfo, ViewerSettings,
    background::Background,
    gpu_assets::{ZoneGraphics, ZoneTextures},
    item_models::ItemLibrary,
    online::OnlineState,
    outfit::Wardrobe,
};
use bevy::prelude::*;
#[cfg(test)]
use eq_client_assets::ZoneAsset;
use eq_client_assets::{ZoneLayout, graphics_packs::GraphicsPacks};
use eq_client_world::character::graphics::{CharacterSources, CharacterTextures};
use std::path::PathBuf;

#[derive(PartialEq, Eq, Clone)]
struct Scene {
    entity: Entity,
    session: Option<u64>,
    zone: String,
    root: PathBuf,
    layout: ZoneLayout,
    active: Vec<String>,
}

impl Scene {
    fn current(world: &mut World) -> Option<Self> {
        let entity = world
            .query_filtered::<Entity, (With<ZoneTextures>, With<SceneEntity>)>()
            .single(world)
            .ok()?;
        let online = world.get_resource::<OnlineState>()?;
        let zone = &world.get_resource::<SceneInfo>()?.zone_name;
        let config = &world.get_resource::<ViewerSettings>()?.0;
        if zone.is_empty() || online.scene_loading() || (online.enabled && !online.in_world()) {
            return None;
        }
        Some(Self {
            entity,
            session: online.world().session_id(),
            zone: zone.clone(),
            root: config.eq_directory.clone()?,
            layout: config.zone_layout.get(),
            active: config.graphics_packs.clone(),
        })
    }

    // Startup can fall back to installed assets. An explicit Apply already has a
    // working scene to keep if either the zone or the characters fail to load.
    fn read(&self, wanted: &[String], actors: CharacterSources) -> Result<Loaded, String> {
        let packs = GraphicsPacks::open(&self.root, wanted).map_err(|e| e.to_string())?;
        let zone =
            eq_client_assets::load_zone_with_graphics(&self.root, &self.zone, self.layout, wanted)
                .map_err(|e| e.to_string())?
                .into();
        let characters = actors.read(&packs).map_err(|e| e.to_string())?;
        Ok(Loaded { zone, characters })
    }
}

struct Loaded {
    zone: ZoneGraphics,
    characters: CharacterTextures,
}

#[derive(Resource)]
pub(crate) struct Pending {
    scene: Scene,
    wanted: Vec<String>,
    load: Background<Result<Loaded, String>>,
}

pub(super) fn start(world: &mut World, wanted: Vec<String>) {
    // Drop the previous task and its receiver even if this request fails.
    world.remove_resource::<Pending>();
    let Some(scene) = Scene::current(world) else {
        report(world, "Apply needs a loaded zone.");
        return;
    };
    let actors = CharacterSources::capture(world);
    let mut load = Background::default();
    let source = scene.clone();
    let ids = wanted.clone();
    load.start(scene.session.unwrap_or_default(), move || {
        source.read(&ids, actors)
    });
    world.insert_resource(Pending {
        scene,
        wanted,
        load,
    });
}

fn report(world: &mut World, status: &'static str) {
    world.resource_scope(|world, mut browser: Mut<Browser>| {
        browser.finished(world.resource::<ViewerSettings>(), status);
    });
}

/// Runs exclusively after zone reception and before the item and wardrobe
/// readers. An offline scene has no session, but still has a unique entity.
pub(crate) fn poll(world: &mut World) {
    let current = Scene::current(world);
    let mut pending = world.resource_mut::<Pending>();
    if current.as_ref() != Some(&pending.scene) {
        world.remove_resource::<Pending>();
        report(world, "Scene changed. Apply again.");
        return;
    }
    let session = pending.scene.session.unwrap_or_default();
    let Some(result) = pending.load.poll(Some(session)) else {
        return;
    };
    let pending = world.remove_resource::<Pending>().expect("polled request");
    let loaded = match result {
        Ok(loaded) => loaded,
        Err(error) => {
            warn!("Could not refresh graphics: {error}");
            report(world, "Read failed. Kept active graphics.");
            return;
        }
    };
    if !loaded
        .characters
        .replace_scene(world, pending.scene.entity, loaded.zone, &pending.wanted)
    {
        report(world, "Draws changed. Apply again.");
        return;
    }
    world.resource_mut::<Wardrobe>().clear();
    world
        .resource_mut::<ItemLibrary>()
        .reload_graphics(&pending.wanted);
    world.resource_mut::<ViewerSettings>().0.graphics_packs = pending.wanted;
    report(world, "Applied for this run. Gear may load later.");
}

#[cfg(test)]
pub(crate) fn stage(world: &mut World, wanted: &[&str], zone: Result<ZoneAsset, String>) {
    let scene = Scene::current(world).unwrap();
    let result = zone.map(|zone| Loaded {
        zone: zone.into(),
        characters: CharacterSources::capture(world)
            .read(&GraphicsPacks::default())
            .unwrap(),
    });
    let mut load = Background::default();
    load.stage_ready(scene.session.unwrap_or_default(), result);
    world.insert_resource(Pending {
        scene,
        wanted: wanted.iter().map(|s| (*s).to_owned()).collect(),
        load,
    });
}
