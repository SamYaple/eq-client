//! Textured quads whose mesh is built anew every frame: rain, snow and spell
//! particles.
use bevy::{
    asset::RenderAssetUsages,
    camera::visibility::NoFrustumCulling,
    mesh::{Indices, PrimitiveTopology},
    prelude::*,
};

/// One frame's quads.
#[derive(Default)]
pub(crate) struct Quads {
    pub(crate) positions: Vec<[f32; 3]>,
    pub(crate) colors: Vec<[f32; 4]>,
    pub(crate) uvs: Vec<[f32; 2]>,
    pub(crate) indices: Vec<u32>,
}

impl Quads {
    /// Adds one quad: its corners in turn around it, each with its place on
    /// the texture.
    pub(crate) fn push(&mut self, corners: [Vec3; 4], uvs: [[f32; 2]; 4], color: [f32; 4]) {
        let first = u32::try_from(self.positions.len()).expect("bounded particle mesh");
        self.positions
            .extend(corners.map(|corner| corner.to_array()));
        self.uvs.extend(uvs);
        self.colors.extend([color; 4]);
        self.indices
            .extend([0, 1, 2, 0, 2, 3].map(|index| first + index));
    }

    fn write(self, mesh: &mut Mesh) {
        mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, self.positions);
        mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, self.colors);
        mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, self.uvs);
        mesh.insert_indices(Indices::U32(self.indices));
    }
}

/// The entity drawing one texture's quads, from the first frame that has any.
///
/// A frame with none hides it and leaves its last mesh alone: Bevy 0.19's
/// mesh allocator skips a mesh with no vertices (`bevy_render`
/// `mesh/allocator.rs:374`) but still copies it (`allocator.rs:423`), and
/// logs a use-after-free error for it every frame.
pub(crate) struct Sprites {
    pub(crate) entity: Entity,
    mesh: Handle<Mesh>,
    shown: bool,
}

impl Sprites {
    /// Draws this frame's quads. `look` gives the material and whatever else
    /// the entity spawns with. It is asked until the entity is there, with
    /// quads or without, so a picture can start loading before it is needed.
    pub(crate) fn draw<Look: Bundle>(
        drawn: &mut Option<Self>,
        quads: Quads,
        commands: &mut Commands,
        meshes: &mut Assets<Mesh>,
        look: impl FnOnce() -> Option<Look>,
    ) {
        let any = !quads.indices.is_empty();
        let Some(sprites) = drawn else {
            if let Some(look) = look()
                && any
            {
                // Kept in the main world too: a mesh only the render world
                // has gives its data up there, and could not be rewritten.
                let mut mesh = Mesh::new(
                    PrimitiveTopology::TriangleList,
                    RenderAssetUsages::default(),
                );
                quads.write(&mut mesh);
                let mesh = meshes.add(mesh);
                // The quads move every frame, so the first bounds say nothing.
                let entity = commands
                    .spawn((Mesh3d(mesh.clone()), NoFrustumCulling, look))
                    .id();
                *drawn = Some(Self {
                    entity,
                    mesh,
                    shown: true,
                });
            }
            return;
        };
        if any && let Some(mut mesh) = meshes.get_mut(&sprites.mesh) {
            quads.write(&mut mesh);
        }
        if sprites.shown != any {
            sprites.shown = any;
            commands.entity(sprites.entity).insert(if any {
                Visibility::Inherited
            } else {
                Visibility::Hidden
            });
        }
    }

    /// Whether it had quads to draw in the last frame.
    pub(crate) const fn shown(&self) -> bool {
        self.shown
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::ecs::world::CommandQueue;

    #[test]
    fn a_frame_without_quads_hides_the_last_mesh_and_never_empties_it() {
        let mut world = World::new();
        let mut meshes = Assets::<Mesh>::default();
        let mut drawn = None;
        let mut frame = |quads: usize, ready: bool| {
            let mut batch = Quads::default();
            for _ in 0..quads {
                batch.push([Vec3::ZERO; 4], [[0.0; 2]; 4], [1.0; 4]);
            }
            let mut queue = CommandQueue::default();
            let mut commands = Commands::new(&mut queue, &world);
            let mut asked = false;
            Sprites::draw(&mut drawn, batch, &mut commands, &mut meshes, || {
                asked = true;
                ready.then_some(Name::new("look"))
            });
            queue.apply(&mut world);
            let now = drawn.as_ref().map(|sprites| {
                let shown = world.get::<Visibility>(sprites.entity) != Some(&Visibility::Hidden);
                assert_eq!(shown, sprites.shown());
                assert!(world.get::<Name>(sprites.entity).is_some());
                let mesh = meshes.get(&sprites.mesh).unwrap();
                assert!(mesh.asset_usage.contains(RenderAssetUsages::MAIN_WORLD));
                (shown, mesh.count_vertices())
            });
            (asked, now)
        };
        // Its look is asked for before it has a quad, and until it is there.
        assert_eq!(frame(0, true), (true, None));
        assert_eq!(frame(1, false), (true, None));
        assert_eq!(frame(1, true), (true, Some((true, 4))));
        assert_eq!(frame(3, true), (false, Some((true, 12))));
        assert_eq!(frame(0, true), (false, Some((false, 12))));
        assert_eq!(frame(0, true), (false, Some((false, 12))));
        assert_eq!(frame(2, true), (false, Some((true, 8))));
    }
}
