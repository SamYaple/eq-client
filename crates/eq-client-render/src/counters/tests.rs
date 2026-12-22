use super::*;
use crate::profile_files::Scratch;

#[derive(Component)]
struct Lamp;

fn component(census: &Value, name: &str) -> u64 {
    let components = census["components"].as_object().expect("components");
    let mut found = components.iter().filter(|(key, _)| key.ends_with(name));
    let count = found
        .next()
        .map_or(0, |(_, count)| count.as_u64().expect("a component count"));
    assert!(found.next().is_none(), "one component is named {name}");
    count
}

#[test]
fn a_census_follows_entities_as_they_come_and_go() {
    let mut world = World::new();
    let empty = census(&world)["entities"].as_u64().expect("entities");
    let lamps: Vec<_> = (0..3).map(|_| world.spawn(Lamp).id()).collect();
    world.spawn((Lamp, Name::new("named")));
    let full = census(&world);
    assert_eq!(full["entities"], empty + 4);
    assert_eq!(component(&full, "::Lamp"), 4);
    for lamp in lamps {
        world.despawn(lamp);
    }
    let after = census(&world);
    assert_eq!(after["entities"], empty + 1);
    assert_eq!(component(&after, "::Lamp"), 1);
}

#[test]
fn asset_counts_tell_an_empty_collection_from_a_missing_one() {
    let mut world = World::new();
    assert!(assets(&world)["mesh"].is_null());
    world.init_resource::<Assets<Mesh>>();
    assert_eq!(assets(&world)["mesh"], 0);
    let kept = world.resource_mut::<Assets<Mesh>>().add(Cuboid::default());
    assert_eq!(assets(&world)["mesh"], 1);
    world.resource_mut::<Assets<Mesh>>().remove(&kept);
    assert_eq!(assets(&world)["mesh"], 0);
}

#[test]
fn lines_come_at_the_pace_with_only_their_own_frames() {
    let folder = Scratch::new();
    let path = folder.0.join("counts.jsonl");
    let mut counters = Counters::new(&path, Duration::from_secs(2)).expect("a new file");
    let second = Duration::from_secs(1);
    assert!(counters.frame(second, second).is_none());
    assert_eq!(counters.frame(second * 2, second).expect("due").len(), 2);
    assert!(counters.frame(second * 3, second).is_none());
    assert_eq!(counters.frame(second * 4, second).expect("due").len(), 2);

    for index in 0..2 {
        counters.write(&json!({ "index": index }));
        block_on(counters.writing.take().expect("a write")).expect("written");
    }
    let text = std::fs::read_to_string(&path).expect("the file");
    assert_eq!(text, "{\"index\":0}\n{\"index\":1}\n");
    assert!(
        Counters::new(&path, second).is_err(),
        "never replaces a file"
    );
}

#[test]
fn the_pace_is_a_minute_unless_given_in_whole_seconds() {
    assert_eq!(pace(None), Some(Duration::from_mins(1)));
    assert_eq!(pace(Some("5")), Some(Duration::from_secs(5)));
    assert_eq!(pace(Some("3600")), Some(Duration::from_hours(1)));
    for bad in ["", "0", "-1", "1.5", "soon", "3601"] {
        assert_eq!(pace(Some(bad)), None, "{bad:?}");
    }
}

#[test]
fn a_full_file_takes_no_more_lines() {
    let folder = Scratch::new();
    let path = folder.0.join("counts.jsonl");
    let mut counters = Counters::new(&path, Duration::from_secs(1)).expect("a new file");
    let row = json!({ "index": 0 });
    let line = format!("{row}\n");
    counters.room = Some(line.len() as u64);
    counters.write(&row);
    block_on(counters.writing.take().expect("a write")).expect("written");
    assert!(
        counters
            .frame(Duration::from_secs(1), Duration::from_secs(1))
            .is_some()
    );
    counters.write(&row);
    assert!(counters.writing.is_none(), "the line did not fit");
    assert!(
        counters
            .frame(Duration::from_secs(9), Duration::from_secs(1))
            .is_none()
    );
    assert_eq!(std::fs::read_to_string(&path).expect("the file"), line);
}

#[test]
fn allocations_are_added_up_by_kind_with_the_smallest_together() {
    let names: Vec<_> = (0..KINDS + 2)
        .map(|index| format!("kind-{index}"))
        .collect();
    let small = names.iter().map(|name| (name.as_str(), 10));
    let slabs = [
        ("general mesh slab 1 (vertex buffer)", 100),
        ("general mesh slab 27 (vertex buffer)", 200),
        ("zone texture", 50),
    ];
    let report = by_kind(small.chain(slabs));
    let largest = report["largest"].as_object().expect("kinds");
    assert_eq!(largest.len(), KINDS);
    assert_eq!(
        largest["general mesh slab (vertex buffer)"],
        json!({ "count": 2, "bytes": 300 })
    );
    assert_eq!(largest["zone texture"], json!({ "count": 1, "bytes": 50 }));
    assert_eq!(report["other"], json!({ "count": 4, "bytes": 40 }));
}
