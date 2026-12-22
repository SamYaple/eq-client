//! Measure the real authored controls after the default layout has settled.
use super::*;
use crate::{
    inventory::SlotButton,
    online::{OnlineState, testing},
};
use eq_client_core::{
    GameDialect,
    inventory::{InventorySlot, InventoryUpdate},
};

pub(super) fn add(scene: &mut Scene, id: WindowId) -> Entity {
    scene
        .app
        .world_mut()
        .run_system_once(move |mut commands: Commands| {
            let entity = frame(&mut commands, id, Node::default());
            commands.entity(entity).insert(InheritedVisibility::VISIBLE);
            entity
        })
        .unwrap()
}

fn carried_bags(scene: &mut Scene) {
    let mut online = OnlineState::new(true);
    testing::generation(&mut online, GameDialect::Titanium);
    testing::admit(&mut online, 7, testing::player(1));
    let template = crate::preview::items()
        .into_iter()
        .find(|item| item.details.id == 1)
        .unwrap();
    let bags = (22..=29)
        .map(|slot| {
            let mut bag = template.clone();
            bag.slot = InventorySlot(slot);
            bag.bag_slots = 10;
            bag.stack_count = None;
            bag
        })
        .collect();
    testing::inventory(&mut online, InventoryUpdate::Snapshot(bags));
    scene.app.insert_resource(online);
}

fn cells(scene: &mut Scene) -> Vec<(i32, Rect)> {
    let mut query = scene.app.world_mut().query::<(Entity, &SlotButton)>();
    let mut packs: Vec<_> = query
        .iter(scene.app.world())
        .map(|(entity, &SlotButton(InventorySlot(slot)))| (slot, entity))
        .filter(|(slot, _)| (22..=29).contains(slot))
        .map(|(slot, entity)| (slot, scene.rect(entity)))
        .collect();
    packs.sort_by_key(|&(slot, _)| slot);
    packs
}

fn drawn(scene: &Scene, entity: Entity) -> bool {
    scene
        .app
        .world()
        .get::<crate::skinned::Drawn>(entity)
        .is_some()
        && scene.rect(entity).size().min_element() > 0.0
}

fn saved(x: f32, y: f32) -> layout::Saved {
    layout::Saved {
        entity: Entity::PLACEHOLDER,
        edges: [px(x), px(y), Val::Auto, Val::Auto],
        margin: UiRect::ZERO,
        position_type: PositionType::Absolute,
        minimized: false,
        placed: true,
        size: None,
    }
}

// Isolate the Player overlap from the launcher. These coordinates reproduce
// the reported shape without assuming which positions a character saved.
fn player_case(name: &str, placed: bool, hidden: bool) -> (Scene, Entity) {
    let install = Install::new(
        name,
        "[ActionsWindow]\nXPos1280x720=1075\nYPos1280x720=520\n",
    );
    std::fs::write(
        install.0.join("uifiles/default/EQUI_PlayerWindow.xml"),
        r#"<XML><Screen item="PlayerWindow"><Location><X>516</X><Y>0</Y></Location><Size><CX>147</CX><CY>92</CY></Size></Screen></XML>"#,
    ).unwrap();
    let mut scene = Scene::new(&install.0, "default", UVec2::new(1280, 720), 100, 1.0);
    let player = add(&mut scene, WindowId::Player);
    {
        let mut layouts = scene.app.world_mut().resource_mut::<Layouts>();
        layouts.0.insert(WindowId::Player, saved(1133.0, 600.0));
        if placed {
            layouts
                .0
                .insert(WindowId::ActionsWindow, saved(1075.0, 520.0));
        }
    }
    scene.settle();
    assert!(drawn(&scene, player));
    assert!(drawn(&scene, scene.actions));
    let actions = scene.rect(scene.actions);
    let gauges = scene.rect(player);
    assert!(overlaps(actions, gauges));
    assert!(!overlaps(actions, scene.rect(scene.launcher)));
    if hidden {
        scene
            .app
            .world_mut()
            .entity_mut(player)
            .insert(Visibility::Hidden);
    }
    scene.enable();
    assert_eq!(scene.rect(player), gauges);
    assert_eq!(scene.rect(scene.actions).size(), actions.size());
    assert_eq!(
        scene
            .app
            .world()
            .get::<Frame>(scene.actions)
            .unwrap()
            .placed(),
        placed
    );
    if placed || hidden {
        assert_eq!(scene.rect(scene.actions), actions);
    }
    (scene, player)
}

#[test]
fn automatic_actions_clear_a_saved_player_without_a_launcher_collision() {
    let (scene, player) = player_case("player-automatic", false, false);
    assert!(!overlaps(scene.rect(scene.actions), scene.rect(player)));
    assert!(!overlaps(
        scene.rect(scene.actions),
        scene.rect(scene.launcher)
    ));
}

#[test]
fn explicit_actions_or_a_hidden_player_keep_the_existing_positions() {
    player_case("player-explicit", true, false);
    player_case("player-hidden", false, true);
}

fn deliberate_overlap(scene: &mut Scene, pack: Rect) -> bool {
    let id = WindowId::Bag(22);
    let bag = add(scene, id);
    scene.settle();
    scene.app.insert_resource(Moves(vec![(id, pack.min)]));
    scene
        .app
        .world_mut()
        .run_system_once(scripted_moves)
        .unwrap();
    scene.settle();
    let position = scene.rect(bag);
    scene.app.world_mut().entity_mut(bag).despawn();
    scene.settle();
    let reopened = add(scene, id);
    scene.settle();
    overlaps(position, pack)
        && scene.rect(reopened) == position
        && scene.app.world().get::<Frame>(reopened).unwrap().placed()
}

fn measure_layout(directory: &std::path::Path, skin: &str, size: UVec2) -> Vec<String> {
    let mut scene = Scene::new(directory, skin, size, 100, 1.0);
    // Slot visibility follows the real Inventory hierarchy.
    layout::visibility_tests::install(&mut scene.app);
    carried_bags(&mut scene);
    let player = add(&mut scene, WindowId::Player);
    scene.settle();
    let initial = scene.rect(scene.actions);
    scene.enable();
    let actions = scene.rect(scene.actions);
    let player_rect = scene.rect(player);
    let mut failures = Vec::new();
    println!(
        "{skin} {size:?} actions={initial:?} settled={actions:?} player={player_rect:?} launcher={:?}",
        scene.rect(scene.launcher)
    );
    if !drawn(&scene, player) || !drawn(&scene, scene.actions) || overlaps(actions, player_rect) {
        failures.push(format!(
            "{skin} {size:?} Actions {actions:?} vs Player {player_rect:?}"
        ));
    }
    let inventory = add(&mut scene, WindowId::Inventory);
    scene.settle();
    let packs = cells(&mut scene);
    println!(
        "{skin} {size:?} inventory={:?} packs={packs:?}",
        scene.rect(inventory)
    );
    if !drawn(&scene, inventory)
        || packs.len() != 8
        || packs
            .iter()
            .zip(22..=29)
            .any(|(&(slot, area), expected)| slot != expected || area.size().min_element() <= 0.0)
    {
        failures.push(format!(
            "{skin} {size:?} missing inventory controls {packs:?}"
        ));
    }
    for slot in 22..=29 {
        let bag = add(&mut scene, WindowId::Bag(slot));
        scene.settle();
        let rect = scene.rect(bag);
        let covered: Vec<_> = packs
            .iter()
            .filter_map(|&(number, area)| overlaps(rect, area).then_some(number))
            .collect();
        println!("{skin} {size:?} bag={slot} rect={rect:?} covered={covered:?}");
        if !drawn(&scene, bag) || !covered.is_empty() || cells(&mut scene) != packs {
            failures.push(format!("{skin} {size:?} bag {slot} vs slots {covered:?}"));
        }
        scene.app.world_mut().entity_mut(bag).despawn();
        scene.settle();
    }
    if let Some(&(_, pack)) = packs.first()
        && !deliberate_overlap(&mut scene, pack)
    {
        failures.push(format!(
            "{skin} {size:?} explicit bag overlap lost on reopen"
        ));
    }
    failures
}

pub(super) fn check(directory: &std::path::Path) {
    let mut failures = Vec::new();
    for skin in ["default", "velious"] {
        for size in [UVec2::new(1000, 900), UVec2::new(1280, 720)] {
            failures.extend(measure_layout(directory, skin, size));
        }
    }
    assert_eq!(failures, [] as [String; 0]);
}
