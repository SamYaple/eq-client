//! Counts the pairs of the client's systems that share data and run in no
//! fixed order. Bevy may then run either first, so a feature can work on one
//! PC and be a frame late, or lose a key, on another.
use super::*;
use crate::assembly_tests::{Launch, assembled};
use bevy::ecs::{component::ComponentId, schedule::ScheduleLabel, schedule::Schedules};
use std::collections::HashMap;

/// The most open pairs each schedule may hold. Lower a number whenever the
/// test says so. A new pair needs a place instead: a [`Slot`] or a `Stage`,
/// a `Keyboard` turn, or an edge to the system it follows.
const CEILINGS: [(&str, usize); 4] = [
    ("PreUpdate", 0),
    ("Update", 1274),
    ("PostUpdate", 0),
    // Notices and the exit's saves, each against what only observes a frame.
    ("Last", 10),
];

/// The components that only draw. Two systems that share nothing else fill
/// different windows, and Bevy only can't tell.
fn drawn(world: &World) -> Vec<ComponentId> {
    macro_rules! ids {
        ($($component:ty),* $(,)?) => {
            [$(world.component_id::<$component>()),*]
        };
    }
    ids![
        BackgroundColor,
        BorderColor,
        ImageNode,
        Node,
        Outline,
        Text,
        TextColor,
        TextFont,
        TextLayout,
        TextSpan,
        Visibility,
        ZIndex,
        bevy::text::LineHeight,
    ]
    .into_iter()
    .flatten()
    .collect()
}

/// A pair of systems and the names of what they share. One that takes the
/// whole world shares everything and names nothing.
type Pair = (String, String, Vec<String>);

/// The open pairs of `label` between two of the client's own systems.
fn open_pairs(app: &mut App, label: impl ScheduleLabel) -> Vec<Pair> {
    let label = label.intern();
    let mut schedule = app
        .world_mut()
        .resource_mut::<Schedules>()
        .remove(label)
        .expect("the schedule exists");
    schedule.initialize(app.world_mut()).unwrap();
    let drawn = drawn(app.world());
    let names: HashMap<_, _> = schedule
        .systems()
        .unwrap()
        .map(|(key, system)| (key, system.name().to_string()))
        .collect();
    let ours = |name: &String| name.starts_with("eq_client");
    let mut pairs: Vec<Pair> = schedule
        .graph()
        .conflicting_systems()
        .0
        .iter()
        .filter(|(.., shared)| shared.is_empty() || shared.iter().any(|id| !drawn.contains(id)))
        .map(|(one, other, shared)| {
            let components = app.world().components();
            let shared = shared
                .iter()
                .map(|id| components.get_name(*id).unwrap().to_string())
                .collect();
            (names[one].clone(), names[other].clone(), shared)
        })
        .filter(|(one, other, _)| ours(one) && ours(other))
        .collect();
    pairs.sort();
    pairs
}

#[test]
fn systems_that_share_data_keep_a_fixed_order() {
    let (mut app, _far) = assembled(Launch::Scripted);
    let mut over = Vec::new();
    for (name, ceiling) in CEILINGS {
        let pairs = match name {
            "PreUpdate" => open_pairs(&mut app, PreUpdate),
            "Update" => open_pairs(&mut app, Update),
            "PostUpdate" => open_pairs(&mut app, PostUpdate),
            _ => open_pairs(&mut app, Last),
        };
        // Two boxes in no order can both take a key, or neither.
        let typing = std::any::type_name::<keys::Typing>();
        let boxes: Vec<_> = pairs
            .iter()
            .filter(|(.., shared)| shared.iter().any(|name| name == typing))
            .collect();
        assert!(
            boxes.is_empty(),
            "these share the keyboard in no fixed order; give each its turn in \
             keys::Keyboard: {boxes:#?}"
        );
        let found = pairs.len();
        if found < ceiling {
            println!("{name}: lower the ceiling from {ceiling} to {found}");
        }
        if found > ceiling {
            over.push(format!(
                "{name}: {found} open pairs, over the ceiling of {ceiling}. All of them: {pairs:#?}"
            ));
        }
    }
    assert!(over.is_empty(), "{}", over.join("\n"));
}
