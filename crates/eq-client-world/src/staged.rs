//! Assets made off the frame thread. Mip chains, block encoding and merged
//! meshes take long enough to stall a frame, so the job that reads a zone or
//! a model makes them too, already naming them by the handles they will be
//! drawn by. The frame thread only stores them.
use bevy::mesh::skinning::SkinnedMeshInverseBindposes;
use bevy::platform::collections::HashMap;
use bevy::{asset::AssetHandleProvider, ecs::system::SystemParam, prelude::*};
use std::ops::DerefMut;

/// Where new assets go: the app's own store, or [`Stage`] away from it.
pub trait Store<A: Asset> {
    /// Keeps `asset` and names it.
    fn add(&mut self, asset: A) -> Handle<A>;
    /// The asset `id` names here.
    fn get(&self, id: AssetId<A>) -> Option<&A>;
    /// The asset `id` names here, to change.
    fn get_mut(&mut self, id: AssetId<A>) -> Option<impl DerefMut<Target = A>>;
}

impl<A: Asset> Store<A> for Assets<A> {
    fn add(&mut self, asset: A) -> Handle<A> {
        Self::add(self, asset)
    }

    fn get(&self, id: AssetId<A>) -> Option<&A> {
        Self::get(self, id)
    }

    fn get_mut(&mut self, id: AssetId<A>) -> Option<impl DerefMut<Target = A>> {
        Self::get_mut(self, id)
    }
}

/// Assets of one kind made before the app's store holds them. Their handles
/// are the store's own, reserved, so whatever is built around them stays
/// valid once they are stored.
pub struct Stage<A: Asset> {
    names: AssetHandleProvider,
    /// Each with its handle, which keeps the reserved name until it is used.
    made: Vec<(Handle<A>, A)>,
    index: HashMap<AssetId<A>, usize>,
}

impl<A: Asset> Stage<A> {
    fn naming(names: AssetHandleProvider) -> Self {
        Self {
            names,
            made: Vec::new(),
            index: HashMap::default(),
        }
    }

    /// Stores everything made. `store` is the one that reserved the names.
    pub(crate) fn install(self, store: &mut Assets<A>) {
        for (handle, asset) in self.made {
            store
                .insert(&handle, asset)
                .expect("a staged asset's name is reserved until it is stored");
        }
    }
}

impl<A: Asset> Store<A> for Stage<A> {
    fn add(&mut self, asset: A) -> Handle<A> {
        let handle = self.names.reserve_handle().typed::<A>();
        self.index.insert(handle.id(), self.made.len());
        self.made.push((handle.clone(), asset));
        handle
    }

    fn get(&self, id: AssetId<A>) -> Option<&A> {
        self.index.get(&id).map(|at| &self.made[*at].1)
    }

    fn get_mut(&mut self, id: AssetId<A>) -> Option<impl DerefMut<Target = A>> {
        self.index.get(&id).map(|at| &mut self.made[*at].1)
    }
}

/// The app's stores for what a zone and its models are drawn with.
pub type Stores<'a> = (
    &'a mut Assets<Image>,
    &'a mut Assets<Mesh>,
    &'a mut Assets<StandardMaterial>,
    &'a mut Assets<SkinnedMeshInverseBindposes>,
);

/// One background job's images, meshes, materials and bind poses.
pub struct Staged {
    /// Textures with their mip chains.
    pub images: Stage<Image>,
    /// Geometry.
    pub meshes: Stage<Mesh>,
    /// Materials, which name the images.
    pub materials: Stage<StandardMaterial>,
    /// Skinned models' bind poses.
    pub bindposes: Stage<SkinnedMeshInverseBindposes>,
}

/// Reserves names in the app's stores for the jobs that make their assets.
#[derive(Clone)]
pub struct Stages {
    images: AssetHandleProvider,
    meshes: AssetHandleProvider,
    materials: AssetHandleProvider,
    bindposes: AssetHandleProvider,
}

impl Stages {
    /// The names of these stores.
    #[must_use]
    pub fn of(
        images: &Assets<Image>,
        meshes: &Assets<Mesh>,
        materials: &Assets<StandardMaterial>,
        bindposes: &Assets<SkinnedMeshInverseBindposes>,
    ) -> Self {
        Self {
            images: images.get_handle_provider(),
            meshes: meshes.get_handle_provider(),
            materials: materials.get_handle_provider(),
            bindposes: bindposes.get_handle_provider(),
        }
    }

    /// An empty stage for one job.
    #[must_use]
    pub fn stage(&self) -> Staged {
        Staged {
            images: Stage::naming(self.images.clone()),
            meshes: Stage::naming(self.meshes.clone()),
            materials: Stage::naming(self.materials.clone()),
            bindposes: Stage::naming(self.bindposes.clone()),
        }
    }
}

/// The app's stores, for a system that starts jobs and stores nothing itself.
#[derive(SystemParam)]
pub struct StoreNames<'w> {
    images: Res<'w, Assets<Image>>,
    meshes: Res<'w, Assets<Mesh>>,
    materials: Res<'w, Assets<StandardMaterial>>,
    bindposes: Res<'w, Assets<SkinnedMeshInverseBindposes>>,
}

impl StoreNames<'_> {
    /// Names for the jobs this system starts.
    #[must_use]
    pub fn stages(&self) -> Stages {
        Stages::of(&self.images, &self.meshes, &self.materials, &self.bindposes)
    }
}

impl Staged {
    /// Stores everything the job made, on the frame thread. The stores are
    /// those the stage was opened for.
    pub fn install(self, (images, meshes, materials, bindposes): Stores<'_>) {
        self.images.install(images);
        self.meshes.install(meshes);
        self.materials.install(materials);
        self.bindposes.install(bindposes);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app() -> App {
        let mut app = crate::testing::app();
        app.add_plugins(AssetPlugin::default()).init_asset::<Mesh>();
        app
    }

    fn mesh(points: usize) -> Mesh {
        Mesh::new(
            bevy::mesh::PrimitiveTopology::TriangleList,
            bevy::asset::RenderAssetUsages::default(),
        )
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, vec![[0.0_f32; 3]; points])
    }

    #[test]
    fn a_job_names_assets_the_store_then_holds_beside_its_own() {
        let mut app = app();
        let mut store = app.world_mut().resource_mut::<Assets<Mesh>>();
        let mut stage = Stage::naming(store.get_handle_provider());
        let early = store.add(mesh(1));
        let (stage, staged) = std::thread::spawn(move || {
            let handle = stage.add(mesh(2));
            stage
                .get_mut(handle.id())
                .unwrap()
                .insert_attribute(Mesh::ATTRIBUTE_POSITION, vec![[0.0_f32; 3]; 3]);
            (stage, handle)
        })
        .join()
        .unwrap();
        let late = store.add(mesh(4));
        assert!(store.get(&staged).is_none());
        stage.install(&mut store);
        let count = |handle| store.get(handle).unwrap().count_vertices();
        assert_eq!([&early, &staged, &late].map(count), [1, 3, 4]);
        app.update();
        let store = app.world().resource::<Assets<Mesh>>();
        assert_eq!(store.len(), 3);
        drop(staged);
        app.update();
        assert_eq!(app.world().resource::<Assets<Mesh>>().len(), 2);
    }

    /// A zone left before it finished loading: its job's names go back, and
    /// assets made since keep theirs.
    #[test]
    fn an_abandoned_job_leaves_nothing_behind() {
        let mut app = app();
        let mut store = app.world_mut().resource_mut::<Assets<Mesh>>();
        let mut stage = Stage::naming(store.get_handle_provider());
        let abandoned = stage.add(mesh(2)).id();
        let kept = store.add(mesh(5));
        drop(stage);
        app.update();
        let mut store = app.world_mut().resource_mut::<Assets<Mesh>>();
        assert!(store.get(abandoned).is_none());
        let mut next = Stage::naming(store.get_handle_provider());
        let reused = next.add(mesh(7));
        next.install(&mut store);
        assert_eq!(store.get(&kept).unwrap().count_vertices(), 5);
        assert_eq!(store.get(&reused).unwrap().count_vertices(), 7);
        assert_ne!(reused.id(), abandoned);
    }
}
