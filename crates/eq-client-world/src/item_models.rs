//! The installed item models on the GPU, shared by everything that draws an
//! item: items on the ground, items held in hand and projectile models.
use crate::asset_loads::{Asset, Loads};
use crate::gpu_assets::BuiltTextures;
use bevy::camera::visibility::RenderLayers;
use bevy::mesh::skinning::SkinnedMeshInverseBindposes;
use bevy::prelude::*;
use eq_client_assets::characters::CharacterAsset;
use eq_client_assets::items::ItemModels;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

/// A drawable item model.
pub struct Shape {
    /// The model's meshes and materials, uploaded.
    pub primitives: crate::doors::Primitives,
    /// Bounds in model space, when the model has geometry.
    pub bounds: Option<(Vec3, Vec3)>,
    /// Whether the model is flat like a shield.
    pub flat: bool,
    /// The particle emitters the model's actor definition carries.
    pub actor_emitters: Arc<[eq_client_assets::items::ItemEmitter]>,
    /// The held pose uses these joints; ground items keep their bind mesh.
    pub rig: Option<Arc<Rig>>,
}

/// A drawn primitive belongs to the resolved equipment model, including when
/// an unrecognised drop was drawn with the default bag. Zone props are separate.
#[derive(Component)]
pub struct Surface {
    pub(crate) model: Arc<str>,
    index: usize,
    count: usize,
    mounted: bool,
}

impl Shape {
    // Rigs and emitters belong to the attachment, not its individual meshes.
    fn mounted(&self) -> bool {
        self.rig.is_some() || !self.actor_emitters.is_empty()
    }

    /// Attach the source of each item surface without relying on child order.
    pub fn surfaces(
        &self,
        key: &str,
    ) -> impl Iterator<Item = (Mesh3d, MeshMaterial3d<StandardMaterial>, Surface)> {
        let model: Arc<str> = Arc::from(key);
        let count = self.primitives.len();
        let mounted = self.mounted();
        self.primitives
            .iter()
            .enumerate()
            .map(move |(index, (mesh, material))| {
                (
                    Mesh3d(mesh.clone()),
                    MeshMaterial3d(material.clone()),
                    Surface {
                        model: Arc::clone(&model),
                        index,
                        count,
                        mounted,
                    },
                )
            })
    }
}

/// A held item's own skeleton, for models that move with joints.
pub struct Rig {
    /// The skeleton and its clips.
    pub asset: CharacterAsset,
    /// The skeleton's inverse bind poses, uploaded.
    pub inverse_bindposes: Handle<SkinnedMeshInverseBindposes>,
}

/// The installed item models, opened when the first one is needed, and the
/// shapes built during this admission. Archive access can outlive zones.
#[derive(Resource, Default)]
pub struct ItemLibrary {
    source: Arc<Mutex<Source>>,
    directory: Option<PathBuf>,
    packs: Arc<[String]>,
    refreshing: bool,
    loads: Loads<String, Decoded>,
    shapes: HashMap<String, Option<Arc<Shape>>>,
}

/// The asset stores systems that build item shapes take as parameters.
pub type GpuAssets<'a> = (
    ResMut<'a, Assets<Image>>,
    ResMut<'a, Assets<Mesh>>,
    ResMut<'a, Assets<StandardMaterial>>,
);

/// Where item shapes are built.
pub type Gpu<'a, 'b, 'c> = (
    &'a mut Assets<Image>,
    &'b mut Assets<Mesh>,
    &'c mut Assets<StandardMaterial>,
);

/// An item model as its job hands it over, its textures built.
struct Decoded {
    /// The model, without its textures.
    model: eq_client_assets::items::ItemModel,
    textures: BuiltTextures,
}

impl Decoded {
    fn of(mut model: eq_client_assets::items::ItemModel) -> Self {
        let textures = BuiltTextures::of(std::mem::take(&mut model.textures), "item texture");
        Self { model, textures }
    }
}

/// Archive ownership is shared only by background jobs; the frame never locks it.
#[derive(Default)]
struct Source {
    models: Option<ItemModels>,
    attempted: Option<u64>,
    failed_open_retry: bool,
    actor_attempted: bool,
    actor_items: Option<eq_client_assets::items::ActorItems>,
}

impl Source {
    fn load(
        &mut self,
        directory: &Path,
        key: &str,
        generation: u64,
        packs: &[String],
    ) -> Option<eq_client_assets::items::ItemModel> {
        if self.models.is_none() && self.attempted != Some(generation) {
            self.attempted = Some(generation);
            self.models = crate::zone::read_textures(packs, |ids| {
                let result =
                    ItemModels::open_with_archive_fallback(directory, ids, |name, error| {
                        warn!("Using installed equipment textures for {name}: {error}");
                    });
                self.failed_open_retry = ids != packs && result.is_err();
                result
            })
            .inspect_err(|error| warn!("Item models unavailable: {error}"))
            .ok();
        }
        // A successful archive retry restores the ordinary installed lookup,
        // including actor-only items. Image retries belong to one item.
        if self.failed_open_retry {
            return None;
        }
        let mut retried = false;
        if let Some(models) = &mut self.models {
            let item = crate::zone::read_textures(packs, |ids| {
                if ids == packs {
                    models.model(key)
                } else {
                    retried = true;
                    models.installed_model(key)
                }
            })
            .inspect_err(|error| warn!("Item model {key} unavailable: {error}"));
            if let Ok(Some(model)) = item {
                return Some(model);
            }
        }
        // A pack failure does not move an item to the separate EQG library.
        if retried {
            return None;
        }
        if !self.actor_attempted {
            self.actor_attempted = true;
            self.actor_items = eq_client_assets::items::ActorItems::open(directory)
                .inspect_err(|error| warn!("EQG actor equipment unavailable: {error}"))
                .ok()
                .flatten();
        }
        self.actor_items
            .as_mut()?
            .model(key)
            .inspect_err(|error| warn!("Item model {key} unavailable: {error}"))
            .ok()
            .flatten()
    }
}

impl ItemLibrary {
    fn select_graphics(&mut self, packs: &[String]) {
        if self.packs.as_ref() != packs {
            self.reload_graphics(packs);
        }
    }

    /// Reopen even the same selection on explicit refresh. Installed files
    /// and pack contents can change without their directory names changing.
    pub fn reload_graphics(&mut self, packs: &[String]) {
        self.packs = Arc::from(packs);
        self.reset(true);
        self.refreshing = true;
    }

    /// Releases cached shapes and obsolete reads; active entities retain handles.
    pub fn clear_shapes(&mut self) {
        // A pack may have changed in place. Keep only unmodified installation
        // readers across admissions.
        self.reset(!self.packs.is_empty());
    }

    fn reset(&mut self, reopen: bool) {
        self.refreshing = false;
        self.shapes.clear();
        self.loads.clear();
        if reopen {
            self.source = Arc::default();
        }
    }

    /// Looks up a shape or requests its decode without doing archive work here.
    pub fn shape(&mut self, key: &str, directory: Option<&Path>) -> Asset<Arc<Shape>> {
        if self.directory.as_deref() != directory {
            self.reset(true);
            self.directory = directory.map(Path::to_owned);
        }
        if let Some(shape) = self.shapes.get(key) {
            return shape.clone().map_or(Asset::Missing, Asset::Ready);
        }
        let Some(directory) = self.directory.clone() else {
            self.shapes.insert(key.to_owned(), None);
            return Asset::Missing;
        };
        let source = Arc::clone(&self.source);
        let packs = Arc::clone(&self.packs);
        let name = key.to_owned();
        let generation = self.loads.generation();
        self.loads.request(name.clone(), move || {
            eq_client_core::locks::lock(&source)
                .load(&directory, &name, generation, &packs)
                .map(Decoded::of)
        });
        Asset::Pending
    }

    /// Adds an already built shape, for tests.
    #[cfg(any(test, feature = "testing"))]
    pub fn insert(&mut self, key: &str, shape: Shape) {
        self.shapes.insert(key.to_owned(), Some(Arc::new(shape)));
    }
}

/// Installs at most one decoded item each frame, before ground and held items.
pub fn poll(
    mut library: ResMut<ItemLibrary>,
    settings: Res<eq_client_state::ViewerSettings>,
    (mut images, mut meshes, mut materials): GpuAssets,
    mut binds: ResMut<Assets<SkinnedMeshInverseBindposes>>,
) {
    // Switch before taking any old result or servicing this frame's lookups.
    library.select_graphics(&settings.0.graphics_packs);
    if let Some((key, decoded)) = library.loads.poll() {
        let shape = decoded.map(|decoded| {
            Arc::new(build(
                decoded,
                (&mut images, &mut meshes, &mut materials),
                &mut binds,
            ))
        });
        library.shapes.insert(key, shape);
    }
}

type DrawnSurfaces<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static mut Surface,
        &'static mut Mesh3d,
        &'static mut MeshMaterial3d<StandardMaterial>,
        Option<&'static ChildOf>,
        Option<&'static RenderLayers>,
    ),
>;

impl Surface {
    fn accepts(&self, shape: &Shape, has_parent: bool) -> bool {
        if self.mounted || shape.mounted() {
            // The installed actor's existing rig and emitters must stay together.
            return self.mounted == shape.mounted() && self.count == shape.primitives.len();
        }
        !shape.primitives.is_empty() && (self.count == shape.primitives.len() || has_parent)
    }
}

/// Wait for the full drawn set before replacing equipment. Keep each item's
/// attachment, transforms and gameplay pick box while changing its visual parts.
pub fn refresh(
    mut commands: Commands,
    mut library: ResMut<ItemLibrary>,
    settings: Res<eq_client_state::ViewerSettings>,
    mut surfaces: DrawnSurfaces,
) {
    if !library.refreshing {
        return;
    }
    let directory = settings.0.eq_directory.as_deref();
    if library.directory.as_deref() != directory {
        library.refreshing = false;
        return;
    }
    let mut pending = false;
    for (_, surface, _, _, parent, _) in &surfaces {
        match library.shape(&surface.model, directory) {
            Asset::Ready(shape) if surface.accepts(&shape, parent.is_some()) => {}
            Asset::Pending => pending = true,
            Asset::Missing | Asset::Ready(_) => {
                warn!(
                    "Keeping previous equipment: {} is missing or incompatible",
                    surface.model
                );
                library.refreshing = false;
                return;
            }
        }
    }
    if pending {
        return;
    }
    for (entity, mut surface, mut mesh, mut material, parent, layers) in &mut surfaces {
        let Some(Some(shape)) = library.shapes.get(surface.model.as_ref()) else {
            continue;
        };
        let Some((next_mesh, next_material)) = shape.primitives.get(surface.index) else {
            commands.entity(entity).despawn();
            continue;
        };
        material.0 = next_material.clone();
        if surface.mounted {
            continue;
        }
        mesh.0 = next_mesh.clone();
        // Only the first existing part adds siblings. Other children of the
        // attachment (and their order) do not belong to this refresh.
        if surface.index == 0
            && surface.count < shape.primitives.len()
            && let Some(parent) = parent
        {
            for part in shape.surfaces(&surface.model).skip(surface.count) {
                let mut child = commands.spawn((part, ChildOf(parent.parent())));
                if let Some(layers) = layers {
                    child.insert(layers.clone());
                }
            }
        }
        surface.count = shape.primitives.len();
    }
    library.refreshing = false;
}

fn build(
    Decoded { model, textures }: Decoded,
    (images, meshes, materials): Gpu,
    binds: &mut Assets<SkinnedMeshInverseBindposes>,
) -> Shape {
    let bounds = bounds(model.primitives.iter().flat_map(|part| &part.positions));
    let textures = textures.store(images);
    // Held items hang under a spawn. The same geometry remains available in
    // the render world for ground items and projectiles.
    let primitives = crate::gpu_assets::create_render_primitives(
        model.primitives,
        &[],
        &textures,
        meshes,
        materials,
        true,
        crate::character::ON_A_SPAWN,
    );
    crate::actor_light::take_light(&primitives, materials);
    let rig = model.rig.and_then(|asset| {
        let inverse = asset.inverse_bind()?.to_vec();
        if primitives.iter().enumerate().any(|(index, (mesh, _))| {
            meshes
                .get_mut(mesh)
                .and_then(|mut mesh| crate::character::bind(&mut mesh, asset.skin(index)?))
                .is_none()
        }) {
            return None;
        }
        Some(Arc::new(Rig {
            asset: *asset,
            inverse_bindposes: binds.add(SkinnedMeshInverseBindposes::from(inverse)),
        }))
    });
    Shape {
        primitives,
        bounds,
        flat: model.flat,
        actor_emitters: model.actor_emitters.into(),
        rig,
    }
}

/// The smallest box around some points.
pub fn bounds<'a>(points: impl Iterator<Item = &'a [f32; 3]>) -> Option<(Vec3, Vec3)> {
    points
        .map(|point| Vec3::from_array(*point))
        .fold(None, |bounds, point| {
            Some(bounds.map_or((point, point), |(min, max): (Vec3, Vec3)| {
                (min.min(point), max.max(point))
            }))
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn leaving_releases_cached_shapes_but_not_active_owners() {
        let mut library = ItemLibrary::default();
        library.insert(
            "IT1",
            Shape {
                primitives: Vec::new(),
                bounds: None,
                flat: false,
                actor_emitters: std::sync::Arc::default(),
                rig: None,
            },
        );
        let active = library.shapes["IT1"].as_ref().unwrap().clone();
        let lifetime = Arc::downgrade(&active);
        let source = Arc::clone(&library.source);
        library.clear_shapes();
        assert!(library.shapes.is_empty());
        assert!(Arc::ptr_eq(&source, &library.source));
        assert!(lifetime.upgrade().is_some());
        drop(active);
        assert!(lifetime.upgrade().is_none());
    }
    #[test]
    fn equipment_cache_follows_ordered_packs_and_reopens_them_on_reload() {
        let mut library = ItemLibrary::default();
        let a = String::from("first");
        let b = String::from("second");
        let mut packs = [a, b];
        for ids in [&packs[..], &packs[..1], &packs[..]] {
            check_switch(&mut library, ids);
        }
        packs.reverse();
        check_switch(&mut library, &packs);
        let source = Arc::clone(&library.source);
        library.clear_shapes();
        assert!(!Arc::ptr_eq(&source, &library.source));
        check_switch(&mut library, &[]);
    }

    fn check_switch(library: &mut ItemLibrary, ids: &[String]) {
        let source = Arc::clone(&library.source);
        let generation = library.loads.generation();
        library.shapes.insert("IT63".into(), None);
        library.select_graphics(ids);
        assert_ne!(library.loads.generation(), generation);
        assert!(!Arc::ptr_eq(&source, &library.source));
        assert!(library.shapes.is_empty());

        let selected = Arc::clone(&library.source);
        let current = library.loads.generation();
        library.shapes.insert("IT63".into(), None);
        library.select_graphics(ids);
        assert!(Arc::ptr_eq(&selected, &library.source));
        assert_eq!(library.loads.generation(), current);
        assert!(library.shapes.contains_key("IT63"));
    }

    #[test]
    fn equipment_refresh_grows_and_shrinks_only_its_own_surfaces() {
        use bevy::ecs::system::RunSystemOnce;
        let mut world = World::new();
        world.insert_resource(eq_client_state::ViewerSettings::default());
        world.init_resource::<ItemLibrary>();
        let mut meshes = Assets::<Mesh>::default();
        let mut materials = Assets::<StandardMaterial>::default();
        let mut shape = |count| Shape {
            primitives: (0..count)
                .map(|_| {
                    (
                        meshes.add(Mesh::new(
                            bevy::mesh::PrimitiveTopology::TriangleList,
                            RenderAssetUsages::default(),
                        )),
                        materials.add(StandardMaterial::default()),
                    )
                })
                .collect(),
            bounds: None,
            flat: false,
            actor_emitters: Arc::default(),
            rig: None,
        };
        let parent = world.spawn_empty().id();
        let unrelated = world.spawn(ChildOf(parent)).id();
        let layers = RenderLayers::layer(7);
        let first = world
            .spawn((
                shape(1).surfaces("IT63").next().unwrap(),
                ChildOf(parent),
                layers.clone(),
            ))
            .id();
        for count in [3, 2, 1] {
            let next = shape(count);
            let expected = next.primitives.clone();
            let mut library = world.resource_mut::<ItemLibrary>();
            library.reload_graphics(&["same".into()]);
            library.insert("IT63", next);
            world.run_system_once(refresh).unwrap();
            let children = world.get::<Children>(parent).unwrap();
            assert_eq!(children.len(), count + 1);
            assert!(children.contains(&unrelated));
            assert!(children.contains(&first));
            for &child in children {
                if child == unrelated {
                    continue;
                }
                assert_eq!(world.get::<RenderLayers>(child), Some(&layers));
                let surface = world.get::<Surface>(child).unwrap();
                assert_eq!(surface.count, count);
                let (mesh, material) = &expected[surface.index];
                assert_eq!(&world.get::<Mesh3d>(child).unwrap().0, mesh);
                assert_eq!(
                    &world
                        .get::<MeshMaterial3d<StandardMaterial>>(child)
                        .unwrap()
                        .0,
                    material
                );
            }
        }
    }

    #[test]
    fn an_incomplete_equipment_switch_keeps_every_drawn_material() {
        use bevy::ecs::system::RunSystemOnce;
        let mut world = World::new();
        world.insert_resource(eq_client_state::ViewerSettings::default());
        world.init_resource::<ItemLibrary>();
        let mut materials = Assets::<StandardMaterial>::default();
        let installed = materials.add(StandardMaterial::default());
        let selected = materials.add(StandardMaterial::default());
        let shape = |material: &Handle<StandardMaterial>| Shape {
            primitives: vec![(Handle::default(), material.clone())],
            bounds: None,
            flat: false,
            actor_emitters: Arc::default(),
            rig: None,
        };
        let first = world
            .spawn(shape(&installed).surfaces("IT42").next().unwrap())
            .id();
        let second = world
            .spawn(shape(&installed).surfaces("IT63").next().unwrap())
            .id();
        let other = world.spawn(MeshMaterial3d(installed.clone())).id();
        for (index, pack) in ["missing", "mismatch", "valid"].into_iter().enumerate() {
            let mut library = world.resource_mut::<ItemLibrary>();
            library.select_graphics(&[pack.into()]);
            library.insert("IT42", shape(&selected));
            if index != 0 {
                let mut bag = shape(&selected);
                if index == 1 {
                    bag.primitives.clear();
                }
                library.insert("IT63", bag);
            }
            world.run_system_once(refresh).unwrap();
            for entity in [first, second, other] {
                let drawn = world
                    .get::<MeshMaterial3d<StandardMaterial>>(entity)
                    .unwrap();
                let expected = if index == 2 && entity != other {
                    &selected
                } else {
                    &installed
                };
                assert_eq!(&drawn.0, expected, "{pack}");
            }
        }
    }

    #[test]
    fn after_a_pack_open_retry_an_absent_classic_item_still_checks_actor_items() {
        let mut source = Source::default();
        for key in ["IT63", "IT10"] {
            assert!(
                source
                    .load(Path::new("absent-equipment"), key, 1, &["..".into()])
                    .is_none()
            );
            assert!(source.actor_attempted);
            assert!(
                source.models.is_some(),
                "retry opening the installed library once"
            );
        }
    }

    #[test]
    fn unreadable_installed_equipment_after_pack_failure_keeps_the_original_refusal() {
        let root = Scratch::new();
        std::fs::write(root.0.join("gequip.s3d"), b"bad archive").unwrap();
        let mut source = Source::default();
        for key in ["IT63", "IT10"] {
            assert!(source.load(&root.0, key, 1, &["..".into()]).is_none());
            assert!(source.models.is_none());
            assert!(!source.actor_attempted);
        }
    }

    struct Scratch(PathBuf);

    impl Scratch {
        fn new() -> Self {
            for n in 0_u64.. {
                let root =
                    std::env::temp_dir().join(format!("equipment-{}-{n}", std::process::id()));
                match std::fs::create_dir(&root) {
                    Ok(()) => return Self(root),
                    Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
                    Err(e) => panic!("{e}"),
                }
            }
            unreachable!()
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    // These two installed members come from different classic archives. A
    // broken image in the first must not change even the next model there.
    fn check_archive_isolation(root: &Path) {
        let color = [13_u8, 29, 71, 255];
        let marker = image::RgbaImage::from_pixel(1, 1, image::Rgba(color));
        for damaged in ["damaged", "unreadable"] {
            let ids = [damaged.to_owned()];
            let pack = root.join("graphics/packs").join(damaged);
            let other = pack.join("gequip5.s3d");
            std::fs::create_dir(&other).unwrap();
            marker
                .save_with_format(other.join("it1040handle.dds"), image::ImageFormat::Png)
                .unwrap();
            if damaged == "damaged" {
                marker
                    .save_with_format(pack.join("gequip.s3d/flat.bmp"), image::ImageFormat::Png)
                    .unwrap();
            }
            let mut source = Source::default();
            let bag = source.load(root, "IT63", 1, &ids).unwrap();
            assert_eq!(bag.textures[0].name, "sack1.bmp");
            let stock = Source::default().load(root, "IT63", 1, &[]).unwrap();
            assert_eq!(bag.textures[0].rgba8, stock.textures[0].rgba8);
            if damaged == "damaged" {
                let same = source.load(root, "IT1", 1, &ids).unwrap();
                assert_eq!(same.textures[0].rgba8, color);
            }
            let held = source.load(root, "IT10400", 1, &ids).unwrap();
            assert_eq!(held.textures[0].name, "it1040handle.dds");
            assert_eq!(
                held.textures[0].width, 1,
                "{damaged}: gequip5 lost its replacement"
            );
            assert_eq!(held.textures[0].rgba8, color);
            assert!(!source.actor_attempted);
            assert!(source.load(root, "IT10750", 1, &ids).unwrap().rig.is_some());
        }
    }

    // Use a disposable subset of the supplied equipment. An image failure
    // belongs to this item only. A bad archive affects only its own readers.
    fn check_installed_item_retries(directory: &Path) {
        use std::fs;
        let root = Scratch::new();
        let stock = Source::default().load(directory, "IT63", 1, &[]).unwrap();
        let bitmap = &stock.textures[0].name;
        assert!(
            bitmap
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"._- ".contains(&c))
        );
        assert!(!matches!(bitmap.as_str(), "" | "." | ".."));
        let packs = root.0.join("graphics/packs");
        fs::create_dir_all(packs.join("unreadable")).unwrap();
        for file in ["gequip.s3d", "gequip2.s3d"] {
            fs::copy(directory.join(file), root.0.join(file)).unwrap();
            fs::write(packs.join("unreadable").join(file), b"bad archive").unwrap();
            let member = packs.join("damaged").join(file);
            fs::create_dir_all(&member).unwrap();
            fs::write(member.join(bitmap), b"bad image").unwrap();
        }
        for file in [
            "ActorEmittersNew.edd",
            "omensequip.eqg",
            "donequip.eqg",
            "dodequip.eqg",
        ] {
            if directory.join(file).try_exists().unwrap() {
                fs::copy(directory.join(file), root.0.join(file)).unwrap();
            }
        }
        fs::copy(directory.join("gequip5.s3d"), root.0.join("gequip5.s3d")).unwrap();
        check_archive_isolation(&root.0);
        let ids = ["damaged".to_owned()];
        let mut selected =
            eq_client_assets::items::ItemModels::open_with_graphics(&root.0, &ids).unwrap();
        assert!(matches!(
            selected.model("IT63"),
            Err(eq_client_assets::LoadError::GraphicsPack(_))
        ));
        assert!(!selected.contains("IT10750"));
        let mut source = Source::default();
        let item = source.load(&root.0, "IT63", 1, &ids).unwrap();
        assert_eq!(item.textures[0].rgba8, stock.textures[0].rgba8);
        assert!(!source.actor_attempted);
        assert!(
            source
                .load(&root.0, "IT10750", 1, &ids)
                .unwrap()
                .rig
                .is_some()
        );

        let ids = ["unreadable".to_owned()];
        assert!(matches!(
            eq_client_assets::items::ItemModels::open_with_graphics(&root.0, &ids),
            Err(eq_client_assets::LoadError::GraphicsPack(_))
        ));
        let mut source = Source::default();
        assert!(source.load(&root.0, "IT63", 1, &ids).is_some());
        assert!(!source.actor_attempted);
        let actor = source
            .load(&root.0, "IT10750", 1, &ids)
            .expect("actor-only item after archive retry");
        assert!(actor.rig.is_some());
        assert!(source.actor_attempted);
    }

    use bevy::asset::RenderAssetUsages;
    use eq_client_assets::{MaterialMode, ZonePrimitive, items::ItemModel};

    #[test]
    #[ignore = "requires EQ_PROBE_INSTALL with the installed Titanium equipment archives"]
    fn installed_skeletal_item_uploads_weighted_geometry_and_cast_poses() {
        use bevy::mesh::VertexAttributeValues;

        let directory = PathBuf::from(std::env::var_os("EQ_PROBE_INSTALL").unwrap());
        check_installed_item_retries(&directory);
        let mut items = eq_client_assets::items::ActorItems::open(&directory)
            .unwrap()
            .unwrap();
        let model = items.model("IT10750").unwrap().unwrap();
        let (mut images, mut meshes, mut materials, mut binds) = (
            Assets::default(),
            Assets::default(),
            Assets::default(),
            Assets::default(),
        );
        let mut source = Source::default();
        let whip = source
            .load(&directory, "IT10778", 1, &[])
            .expect("skeletal whip without particle data");
        assert!(source.actor_attempted);
        assert!(!whip.flat);
        assert!(whip.actor_emitters.is_empty());
        assert!(!whip.textures.is_empty());
        let held = build(
            Decoded::of(whip),
            (&mut images, &mut meshes, &mut materials),
            &mut binds,
        );
        let (mesh, material) = held.primitives.first().expect("a drawn whip surface");
        assert!(meshes.get(mesh).unwrap().count_vertices() > 0);
        assert!(
            materials
                .get(material)
                .unwrap()
                .base_color_texture
                .is_some()
        );
        assert!(held.rig.is_some());
        let shape = build(
            Decoded::of(model),
            (&mut images, &mut meshes, &mut materials),
            &mut binds,
        );
        let rig = shape.rig.as_ref().unwrap();
        assert_eq!(binds.get(&rig.inverse_bindposes).unwrap().len(), 9);
        // This hinged item assigns each vertex to one of several joints.
        let assigned: std::collections::HashSet<_> = shape
            .primitives
            .iter()
            .flat_map(|(handle, _)| {
                let mesh = meshes.get(handle).unwrap();
                let Some(VertexAttributeValues::Uint16x4(joints)) =
                    mesh.attribute(Mesh::ATTRIBUTE_JOINT_INDEX)
                else {
                    panic!("missing joint attributes");
                };
                joints.iter().map(|vertex| vertex[0])
            })
            .collect();
        assert!(assigned.len() > 1);
        let bones: Vec<_> = shape
            .actor_emitters
            .iter()
            .filter(|row| {
                matches!(
                    row.timing,
                    eq_client_assets::items::ActorTiming::Animation { clip: "T04", .. }
                )
            })
            .filter_map(|row| row.bone)
            .collect();
        let length = rig.asset.clip_seconds("T04").unwrap();
        let start = rig.asset.joints("T04", 0.0, false);
        let moved = (1_u16..=4).any(|step| {
            let at = length * f32::from(step) / 5.0;
            let posed = rig.asset.joints("T04", at, false);
            bones
                .iter()
                .any(|&bone| !posed[bone].abs_diff_eq(start[bone], 0.001))
        });
        assert!(moved);
    }

    #[test]
    fn shapes_keep_their_vertices_where_clicks_are_picked() {
        let mut images = Assets::<Image>::default();
        let mut meshes = Assets::<Mesh>::default();
        let mut materials = Assets::<StandardMaterial>::default();
        let model = ItemModel {
            name: "IT1".into(),
            primitives: vec![ZonePrimitive {
                positions: vec![[-1.0, -1.0, 0.0], [1.0, -1.0, 0.0], [0.0, 1.0, 0.0]],
                normals: Vec::new(),
                texture_coordinates: Vec::new(),
                indices: vec![0, 1, 2],
                texture: None,
                material_mode: MaterialMode::Opaque,
                light: Vec::new(),
            }],
            textures: Vec::new(),
            flat: false,
            actor_emitters: Vec::new(),
            rig: None,
        };
        let shape = build(
            Decoded::of(model),
            (&mut images, &mut meshes, &mut materials),
            &mut Assets::default(),
        );
        assert_eq!(shape.primitives.len(), 1);
        for (mesh, _) in &shape.primitives {
            let usage = meshes.get(mesh).unwrap().asset_usage;
            assert!(
                usage.contains(RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD)
            );
        }
    }
}
