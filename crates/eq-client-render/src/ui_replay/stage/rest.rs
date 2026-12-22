//! What the client does to its interface while nothing happens.
//!
//! Bevy takes any write to a component as a change, the same value included:
//! a node written to is laid out, extracted and drawn again. So a frame with
//! nothing new must leave every node alone.
use super::*;
use bevy::ui::{UiGlobalTransform, widget::ImageNodeSize};

/// The interface's nodes that a frame marked, with the parts it wrote.
type Marked = BTreeMap<Entity, BTreeSet<&'static str>>;

fn marked<T: Component>(world: &mut World, before: bevy::ecs::change_detection::Tick) -> Marked {
    let now = world.change_tick();
    let part = std::any::type_name::<T>().rsplit("::").next().unwrap();
    world
        .query_filtered::<(Entity, Ref<T>), With<ComputedNode>>()
        .iter(world)
        .filter(|(_, written)| written.last_changed().is_newer_than(before, now))
        .map(|(entity, _)| (entity, BTreeSet::from([part])))
        .collect()
}

/// Runs one frame and tells what it wrote to the interface.
fn writes(stage: &mut Stage) -> Marked {
    let before = stage.app.world_mut().change_tick();
    stage.update(Duration::from_millis(16));
    let world = stage.app.world_mut();
    let mut all = Marked::new();
    for each in [
        marked::<Node>(world, before),
        marked::<ComputedNode>(world, before),
        marked::<UiGlobalTransform>(world, before),
        marked::<UiTransform>(world, before),
        marked::<BackgroundColor>(world, before),
        marked::<BorderColor>(world, before),
        marked::<Outline>(world, before),
        marked::<ImageNode>(world, before),
        marked::<ImageNodeSize>(world, before),
        marked::<Text>(world, before),
        marked::<TextColor>(world, before),
        marked::<TextFont>(world, before),
        marked::<Visibility>(world, before),
        marked::<InheritedVisibility>(world, before),
        marked::<ZIndex>(world, before),
        marked::<GlobalZIndex>(world, before),
    ] {
        for (entity, parts) in each {
            all.entry(entity).or_default().extend(parts);
        }
    }
    all
}

/// The client's own components on a node and on those it lies in.
fn describe(world: &World, entity: Entity) -> String {
    let mut words = String::new();
    let mut at = Some(entity);
    while let Some(entity) = at {
        let names: Vec<_> = world
            .inspect_entity(entity)
            .expect("the node is there")
            .map(|(_, part)| part.name().to_string())
            .filter(|name| name.contains("eq_client"))
            .map(|name| name.rsplit("::").next().unwrap_or(&name).to_owned())
            .collect();
        let _ = write!(words, " < {names:?}");
        at = world.get::<ChildOf>(entity).map(ChildOf::parent);
    }
    words
}

#[test]
fn a_frame_with_nothing_new_writes_to_no_node() {
    let setup = recording("dialog_replaced").setup;
    for scale in [1.0, 1.25] {
        for every in [false, true] {
            let mut stage = Stage::new(&Recording {
                setup: Setup {
                    scale,
                    ..setup.clone()
                },
                frames: Vec::new(),
            });
            if every {
                let mut shown = stage.app.world_mut().resource_mut::<Shown>();
                for id in shown.ids().collect::<Vec<_>>() {
                    shown.choose(id, true);
                }
            }
            for _ in 0..60 {
                stage.update(Duration::from_millis(16));
            }
            // What a clock moves now and then is not written in each of these.
            let mut always = writes(&mut stage);
            for _ in 0..4 {
                let next = writes(&mut stage);
                always.retain(|entity, _| next.contains_key(entity));
            }
            let world = stage.app.world_mut();
            let nodes = world.query::<&ComputedNode>().iter(world).count();
            let mut kinds = BTreeMap::<_, usize>::new();
            for (entity, parts) in &always {
                *kinds
                    .entry(format!("{parts:?}{}", describe(world, *entity)))
                    .or_default() += 1;
            }
            assert!(
                always.is_empty(),
                "desktop scale {scale}, every window {every}: each frame writes to {} of {nodes} \
                 nodes: {kinds:#?}",
                always.len()
            );
        }
    }
}
