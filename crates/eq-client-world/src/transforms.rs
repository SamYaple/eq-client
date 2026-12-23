//! Hands each parent's place in the world down to its children, on one thread.
//!
//! Bevy's own system shares this work among all its compute threads, and each
//! of them spins until the last one is done. When another program holds up one
//! of them, the whole frame waits, for 40 ms and more. The client moves a few
//! thousand joints a frame, which one thread does in less time than it takes to
//! share them.

use bevy::{
    ecs::schedule::{ScheduleCleanupPolicy, ScheduleError},
    prelude::*,
    transform::{
        TransformSystems,
        components::TransformTreeChanged,
        systems::{mark_dirty_trees, propagate_parent_transforms, sync_simple_transforms},
    },
};

/// Puts the client's own system in the place of Bevy's.
///
/// # Errors
///
/// When the app has no `TransformPlugin`, whose system this replaces.
pub fn install(app: &mut App) -> Result<(), ScheduleError> {
    app.remove_systems_in_set(
        PostUpdate,
        propagate_parent_transforms,
        ScheduleCleanupPolicy::RemoveSystemsOnly,
    )?;
    app.add_systems(
        PostUpdate,
        propagate
            .after(mark_dirty_trees)
            .before(sync_simple_transforms)
            .in_set(TransformSystems::Propagate),
    );
    Ok(())
}

/// What is still to be placed: an entity, where its parent is, and whether the
/// parent moved.
type Waiting = Vec<(Entity, GlobalTransform, bool)>;

/// What placing an entity reads and writes. `Below` is how its children come.
type Placed<'a, Below> = (
    &'a Transform,
    &'a mut GlobalTransform,
    Below,
    Ref<'a, TransformTreeChanged>,
);

/// Updates the [`GlobalTransform`] of everything below a root that changed.
/// `mark_dirty_trees` has marked each changed entity and all that it hangs from.
fn propagate(
    mut roots: Query<Placed<&Children>, Without<ChildOf>>,
    mut nodes: Query<Placed<Option<&Children>>, With<ChildOf>>,
    mut waiting: Local<Waiting>,
) {
    for (transform, mut global, children, tree) in &mut roots {
        if !tree.is_changed() {
            continue;
        }
        *global = GlobalTransform::from(*transform);
        waiting.extend(children.iter().map(|child| (child, *global, true)));
        while let Some((entity, parent, parent_moved)) = waiting.pop() {
            let Ok((transform, mut global, children, tree)) = nodes.get_mut(entity) else {
                continue;
            };
            if !tree.is_changed() && !parent_moved {
                continue;
            }
            global.set_if_neq(parent.mul_transform(*transform));
            if let Some(children) = children {
                let (place, moved) = (*global, global.is_changed());
                waiting.extend(children.iter().map(|child| (child, place, moved)));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::{
        ecs::system::ScheduleSystem,
        tasks::{ComputeTaskPool, TaskPool},
        transform::systems::StaticTransformOptimizations,
    };

    #[derive(Resource, Default)]
    struct Moved(usize);

    /// The three systems that place everything, with `middle` as the second.
    fn frame<M>(middle: impl IntoScheduleConfigs<ScheduleSystem, M>) -> (World, Schedule) {
        ComputeTaskPool::get_or_init(TaskPool::default);
        let mut world = World::new();
        world.init_resource::<StaticTransformOptimizations>();
        world.init_resource::<Moved>();
        let mut schedule = Schedule::default();
        schedule.add_systems(
            (
                mark_dirty_trees.into_configs(),
                middle.into_configs(),
                sync_simple_transforms.into_configs(),
                (|moved: Query<(), Changed<GlobalTransform>>, mut count: ResMut<Moved>| {
                    count.0 = moved.iter().count();
                })
                .into_configs(),
            )
                .chain(),
        );
        (world, schedule)
    }

    /// The same small numbers in every run.
    struct Dice(u32);

    impl Dice {
        fn below(&mut self, limit: usize) -> usize {
            self.0 = self.0.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            (self.0 >> 16) as usize % limit
        }

        fn transform(&mut self) -> Transform {
            let mut part = || f32::from(u8::try_from(self.below(100)).unwrap()) / 10.0;
            Transform::from_xyz(part(), part(), part())
                .with_rotation(Quat::from_rotation_y(part()))
                .with_scale(Vec3::splat(0.5 + part()))
        }
    }

    /// Runs thirty frames in which entities move, change parents, lose them,
    /// arrive and go, and gives every place and how many changed, each frame.
    fn play<M>(
        middle: impl IntoScheduleConfigs<ScheduleSystem, M>,
    ) -> Vec<(usize, Vec<(Entity, GlobalTransform)>)> {
        let (mut world, mut schedule) = frame(middle);
        let mut dice = Dice(7);
        // An entity's parent is always an older one, so there is no cycle.
        let mut all = Vec::new();
        let mut frames = Vec::new();
        for _ in 0..30 {
            for _ in 0..12 {
                let transform = dice.transform();
                let entity = world.spawn(transform).id();
                if !all.is_empty() && dice.below(5) != 0 {
                    let parent = all[dice.below(all.len())];
                    world.entity_mut(entity).insert(ChildOf(parent));
                }
                all.push(entity);
            }
            for _ in 0..6 {
                let transform = dice.transform();
                let entity = all[dice.below(all.len())];
                *world.get_mut::<Transform>(entity).unwrap() = transform;
            }
            let (young, old) = (dice.below(all.len()), dice.below(all.len()));
            let mut entity = world.entity_mut(all[young.max(old)]);
            if young == old || dice.below(3) == 0 {
                entity.remove::<ChildOf>();
            } else {
                entity.insert(ChildOf(all[young.min(old)]));
            }
            world.despawn(all[dice.below(all.len())]);
            all.retain(|&entity| world.get_entity(entity).is_ok());
            schedule.run(&mut world);
            world.clear_trackers();
            let places = all
                .iter()
                .map(|&entity| (entity, *world.get::<GlobalTransform>(entity).unwrap()))
                .collect();
            frames.push((world.resource::<Moved>().0, places));
        }
        frames
    }

    #[test]
    fn it_places_and_marks_everything_as_bevys_own_system_does() {
        let (ours, bevys) = (play(propagate), play(propagate_parent_transforms));
        assert!(ours.last().unwrap().1.len() > 50);
        for (frame, (ours, bevys)) in ours.iter().zip(&bevys).enumerate() {
            assert_eq!(ours, bevys, "frame {frame}");
        }
    }
}
