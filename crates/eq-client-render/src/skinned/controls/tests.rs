use super::*;
use crate::keys::Holder;

#[test]
fn raid_loot_menu_preserves_authored_labels_and_keeps_unknown_received_modes_unselected() {
    let labels = raid_choices(&[
        "First".into(),
        "Second".into(),
        "Third".into(),
        "Extra".into(),
    ]);
    assert_eq!(labels, ["First", "Second", "Third"]);
    assert_eq!(
        raid_choices(&["Custom".into(), " ".into()]),
        ["Custom", "2", "3"]
    );
    let mut raid = eq_client_core::world::Raid::default();
    assert_eq!(raid_label(&raid, &labels), None);
    for mode in [0, 4, u32::MAX] {
        raid.loot_type = Some(mode);
        assert_eq!(raid_label(&raid, &labels), None);
    }
    raid.loot_type = Some(2);
    assert_eq!(raid_label(&raid, &labels).as_deref(), Some("Second"));
    raid.requested_loot_type = Some(eq_client_core::raid::LootType::Selected);
    assert_eq!(raid_label(&raid, &labels).as_deref(), Some("Third"));
    assert_eq!(raid.loot_type, Some(2));
}

#[test]
fn the_run_speed_slider_updates_the_setting_and_value_label() {
    let mut app = App::new();
    app.init_resource::<OptionsState>()
        .init_resource::<InventoryState>()
        .insert_resource(crate::online::OnlineState::new(false))
        .add_systems(Update, (slide, show_sliders).chain());
    let slider = SkinSlider::test_level(Level::RunSpeed);
    let input = app
        .world_mut()
        .spawn((
            Interaction::Pressed,
            slider,
            RelativeCursorPosition::default(),
        ))
        .id();
    let label = app
        .world_mut()
        .spawn((LevelValue(Level::RunSpeed), Text::default()))
        .id();
    for (along, percent, words) in [
        (0.5, 120, "1.20x"),
        (1.0, 140, "1.40x"),
        (0.0, 100, "1.00x"),
    ] {
        app.world_mut()
            .get_mut::<RelativeCursorPosition>(input)
            .unwrap()
            .normalized = Some(Vec2::new(slider.across(along), 0.0));
        app.update();
        assert_eq!(
            app.world()
                .resource::<OptionsState>()
                .options
                .level(Level::RunSpeed),
            percent
        );
        assert_eq!(app.world().get::<Text>(label).unwrap().0, words);
    }
}

/// The interface scale each frame the options changed, after the first.
#[derive(Resource, Default)]
struct Changes(Vec<u16>);

fn count_changes(state: Res<OptionsState>, mut changes: ResMut<Changes>) {
    if state.is_changed() && !state.is_added() {
        changes.0.push(state.options.level(Level::UiScale));
    }
}

/// An app with the interface scale slider and its value label, the
/// slider pressed.
fn scale_slider() -> (App, Entity, Entity) {
    let mut app = App::new();
    app.init_resource::<OptionsState>()
        .init_resource::<InventoryState>()
        .init_resource::<Changes>()
        .init_resource::<ButtonInput<MouseButton>>()
        .insert_resource(crate::online::OnlineState::new(false))
        .add_systems(Update, (slide, show_sliders, count_changes).chain());
    let input = app
        .world_mut()
        .spawn((
            Interaction::Pressed,
            SkinSlider::test_level(Level::UiScale),
            RelativeCursorPosition::default(),
        ))
        .id();
    let label = app
        .world_mut()
        .spawn((LevelValue(Level::UiScale), Text::default()))
        .id();
    (app, input, label)
}

fn point(app: &mut App, slider: Entity, value: u16) {
    let across = SkinSlider::test_level(Level::UiScale).across(Level::UiScale.fraction(value));
    app.world_mut()
        .get_mut::<RelativeCursorPosition>(slider)
        .unwrap()
        .normalized = Some(Vec2::new(across, 0.0));
}

fn scale(app: &App) -> u16 {
    app.world()
        .resource::<OptionsState>()
        .options
        .level(Level::UiScale)
}

#[test]
fn the_interface_scale_holds_a_drag_and_sets_it_once_as_the_press_ends() {
    let (mut app, slider, label) = scale_slider();
    // A scale set mid-drag would move the slider under the pointer, so
    // the pointer reads near one end and then the other frame after
    // frame. Held, none of it reaches the setting or the layout.
    for value in [200, 50, 200, 50, 125] {
        point(&mut app, slider, value);
        app.update();
        assert_eq!(scale(&app), 100);
        assert_eq!(
            app.world().get::<Text>(label).unwrap().0,
            format!("{value} %")
        );
    }
    assert_eq!(app.world().resource::<Changes>().0, Vec::<u16>::new());
    *app.world_mut().get_mut::<Interaction>(slider).unwrap() = Interaction::None;
    app.update();
    app.update();
    assert_eq!(scale(&app), 125);
    assert_eq!(app.world().get::<Text>(label).unwrap().0, "125 %");
    assert_eq!(app.world().resource::<Changes>().0, [125]);
}

#[test]
fn a_one_frame_press_on_the_interface_scale_sets_it_once() {
    let (mut app, slider, _) = scale_slider();
    point(&mut app, slider, 150);
    app.update();
    *app.world_mut().get_mut::<Interaction>(slider).unwrap() = Interaction::None;
    for _ in 0..3 {
        app.update();
    }
    assert_eq!(scale(&app), 150);
    assert_eq!(app.world().resource::<Changes>().0, [150]);
}

#[test]
fn closing_the_window_mid_drag_keeps_the_interface_scale() {
    let (mut app, slider, label) = scale_slider();
    point(&mut app, slider, 200);
    app.update();
    app.world_mut().despawn(slider);
    app.update();
    assert_eq!(scale(&app), 100);
    assert_eq!(app.world().get::<Text>(label).unwrap().0, "100 %");
    assert_eq!(app.world().resource::<Changes>().0, Vec::<u16>::new());
}

#[test]
fn a_right_click_returns_the_interface_scale_to_its_default() {
    let (mut app, slider, _) = scale_slider();
    app.world_mut()
        .resource_mut::<OptionsState>()
        .options
        .set_level(Level::UiScale, 50);
    *app.world_mut().get_mut::<Interaction>(slider).unwrap() = Interaction::Hovered;
    app.update();
    assert_eq!(scale(&app), 50);
    app.world_mut()
        .resource_mut::<ButtonInput<MouseButton>>()
        .press(MouseButton::Right);
    app.update();
    assert_eq!(scale(&app), 100);
    // Away from the slider a right-click leaves the scale alone.
    app.world_mut()
        .resource_mut::<OptionsState>()
        .options
        .set_level(Level::UiScale, 50);
    *app.world_mut().get_mut::<Interaction>(slider).unwrap() = Interaction::None;
    let mut mouse = app.world_mut().resource_mut::<ButtonInput<MouseButton>>();
    mouse.release(MouseButton::Right);
    mouse.clear();
    mouse.press(MouseButton::Right);
    app.update();
    assert_eq!(scale(&app), 50);
}

#[test]
fn a_scripts_right_click_returns_the_interface_scale_to_its_default() {
    // A script's right-click marks the slider pressed where it points, as
    // its left click does; the right button makes it the reset, with
    // nothing held to set as the press ends.
    let (mut app, slider, _) = scale_slider();
    app.world_mut()
        .resource_mut::<OptionsState>()
        .options
        .set_level(Level::UiScale, 50);
    point(&mut app, slider, 125);
    app.world_mut()
        .resource_mut::<ButtonInput<MouseButton>>()
        .press(MouseButton::Right);
    app.update();
    assert_eq!(scale(&app), 100);
    app.world_mut().resource_mut::<Changes>().0.clear();
    // The right button held, then let go: nothing more is set.
    app.world_mut()
        .resource_mut::<ButtonInput<MouseButton>>()
        .clear();
    app.update();
    app.world_mut()
        .resource_mut::<ButtonInput<MouseButton>>()
        .release(MouseButton::Right);
    *app.world_mut().get_mut::<Interaction>(slider).unwrap() = Interaction::None;
    app.update();
    app.update();
    assert_eq!(scale(&app), 100);
    assert_eq!(app.world().resource::<Changes>().0, Vec::<u16>::new());
}

#[test]
fn the_held_interface_scale_waits_for_the_left_button() {
    // The press can lose its pressed mark while the button still holds
    // it; the held size waits for the button.
    let (mut app, slider, label) = scale_slider();
    app.world_mut()
        .resource_mut::<ButtonInput<MouseButton>>()
        .press(MouseButton::Left);
    point(&mut app, slider, 175);
    app.update();
    *app.world_mut().get_mut::<Interaction>(slider).unwrap() = Interaction::None;
    app.world_mut()
        .get_mut::<RelativeCursorPosition>(slider)
        .unwrap()
        .normalized = None;
    app.update();
    assert_eq!(scale(&app), 100);
    assert_eq!(app.world().get::<Text>(label).unwrap().0, "175 %");
    app.world_mut()
        .resource_mut::<ButtonInput<MouseButton>>()
        .release(MouseButton::Left);
    app.update();
    assert_eq!(scale(&app), 175);
    assert_eq!(app.world().resource::<Changes>().0, [175]);
}

#[test]
fn camera_key_rows_offer_editable_bindings_and_show_the_captured_key() {
    use crate::keys::{Act, bindings};
    let mut app = crate::testing::app();
    app.world_mut()
        .resource_mut::<crate::windows::Shown>()
        .open(WindowId::Options);
    app.world_mut().resource_mut::<KeyFilter>().0 = Some("Camera".to_owned());
    let list = app
        .world_mut()
        .spawn((
            Node::default(),
            ListRows {
                listing: Listing::Keys,
                columns: vec![180.0, 90.0, 90.0],
                filled: false,
                filter: None,
            },
        ))
        .id();
    app.add_systems(Update, (bindings::capture, fill_lists).chain());
    app.update();
    // Free Camera and its movement, the look keys, zoom and the attached views.
    assert_eq!(app.world().get::<Children>(list).unwrap().len(), 11);
    let world = app.world_mut();
    let mut cells = world.query::<(Entity, &bindings::Assignment)>();
    let (button, _) = cells
        .iter(world)
        .find(|(_, cell)| cell.act == Act::FreeCamera && cell.slot == 0)
        .unwrap();
    assert_eq!(crate::list_cells::words(world, button), "");
    crate::clicks::testing::click(&mut app, button);
    let world = app.world_mut();
    assert!(
        world
            .query::<&Text>()
            .iter(world)
            .any(|text| text.0 == "Press key...")
    );
    world
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::F8);
    app.update();
    let world = app.world_mut();
    assert!(
        world
            .query::<(Entity, &bindings::Assignment)>()
            .iter(world)
            .any(|(entity, cell)| cell.act == Act::FreeCamera
                && cell.slot == 0
                && crate::list_cells::words(world, entity) == "F8")
    );
}

#[test]
fn a_scripted_press_lands_where_the_setting_is() {
    let slider = SkinSlider {
        sets: Sets::Level(Level::MaxFps),
        width: 100.0,
        thumb: 10.0,
        held: None,
    };
    for fraction in [0.0, 0.25, 1.0] {
        assert!((slider.fraction(slider.across(fraction)) - fraction).abs() < 1e-6);
    }
}

#[test]
fn the_thumbs_middle_follows_the_pointer() {
    let slider = SkinSlider {
        sets: Sets::Level(Level::ClipPlane),
        width: 100.0,
        thumb: 10.0,
        held: None,
    };
    // The pointer at the left edge holds the thumb against it.
    assert!(slider.fraction(-0.5) < 0.0);
    assert_eq!(Level::ClipPlane.at(slider.fraction(-0.5)), 0);
    // Halfway across is halfway along.
    assert!((slider.fraction(0.0) - 0.5).abs() < 1e-6);
    assert_eq!(Level::ClipPlane.at(slider.fraction(0.5)), 100);
}

#[test]
fn only_the_controls_the_client_keeps_something_for_are_wired() {
    assert_eq!(
        slider_sets(Some("ODP_MaxFPSSlider"), WindowId::Options),
        Some(Sets::Level(Level::MaxFps))
    );
    assert_eq!(
        slider_sets(Some("OGP_SoundVolumeSlider"), WindowId::Options),
        Some(Sets::Level(Level::SoundVolume))
    );
    assert_eq!(
        slider_sets(Some("OGP_SoundRealismSlider"), WindowId::Options),
        Some(Sets::Level(Level::SoundRealism))
    );
    assert_eq!(
        slider_sets(Some("OGP_MusicVolumeSlider"), WindowId::Options),
        Some(Sets::Level(Level::MusicVolume))
    );
    assert_eq!(
        slider_sets(Some("ODP_GammaSlider"), WindowId::Options),
        Some(Sets::Level(Level::Gamma))
    );
    assert_eq!(
        slider_sets(Some("ODP_MaxFPSSlider"), WindowId::Inventory),
        None
    );
    assert_eq!(
        slider_sets(Some(QUANTITY_SLIDER), WindowId::Quantity),
        Some(Sets::Quantity)
    );
    assert_eq!(slider_sets(Some(QUANTITY_SLIDER), WindowId::Options), None);
    assert!(matches!(
        value_label("OMP_MouseSensitivityValueLabel", WindowId::Options),
        Some(ValueLabel::Shows(Level::MouseSensitivity))
    ));
    assert!(matches!(
        value_label("ODP_GammaValueLabel", WindowId::Options),
        Some(ValueLabel::Shows(Level::Gamma))
    ));
    assert!(value_label("ODP_GammaLabel", WindowId::Options).is_none());
    assert_eq!(
        choosing(Some(KEY_FILTER), WindowId::Options),
        Some(Choosing::KeyFilter)
    );
    assert_eq!(
        choosing(Some("ODP_SkyCombobox"), WindowId::Options),
        Some(Choosing::Display(DisplayChoice::Sky))
    );
    assert_eq!(
        choosing(
            Some("ADOW_SkyReflectionSizeCombobox"),
            WindowId::AdvancedDisplay
        ),
        Some(Choosing::Display(DisplayChoice::SkyReflectionSize))
    );
    assert_eq!(
        slider_sets(Some("ADOW_ActorClipPlaneSlider"), WindowId::AdvancedDisplay),
        Some(Sets::Level(Level::ActorClipPlane))
    );
    assert_eq!(
        choosing(Some("OGP_FontSelector"), WindowId::Options),
        Some(Choosing::Font)
    );
    assert_eq!(
        choosing(Some("BugTypes"), WindowId::BugReport),
        Some(Choosing::BugType)
    );
    assert_eq!(choosing(Some("BugTypes"), WindowId::Options), None);
    assert_eq!(
        listing(Some(KEY_LIST), WindowId::Options),
        Some(Listing::Keys)
    );
    assert_eq!(
        listing(Some("OFP_FilterList"), WindowId::Options),
        Some(Listing::FilterCategories)
    );
    assert_eq!(listing(Some("FilterList"), WindowId::Inventory), None);
    assert_eq!(
        listing(Some("MemberList"), WindowId::Guild),
        Some(Listing::Guild)
    );
    assert_eq!(listing(Some("NoteList"), WindowId::Guild), None);
    assert_eq!(listing(Some("TributeList"), WindowId::Guild), None);
}

#[test]
fn the_number_box_has_the_keyboard_as_the_window_opens() {
    use eq_client_core::money::{Coin, CoinPlace};
    let mut app = crate::testing::app();
    app.add_systems(Update, (type_amount, show_amount).chain());
    let number_box = app
        .world_mut()
        .spawn((Button, AmountBox, Interaction::None))
        .id();
    let number = app.world_mut().spawn((Amount, Text::default())).id();
    crate::online::testing::news(
        &mut app.world_mut().resource_mut::<crate::online::OnlineState>(),
        [eq_client_core::WorldEvent::Coins(eq_client_core::Coins {
            gold: 40,
            ..Default::default()
        })],
    );
    let pick = |app: &mut App| {
        app.world_mut()
            .resource_mut::<InventoryState>()
            .select_coins(CoinPlace::Purse, Coin::Gold, 40);
        app.update();
    };
    let press = |app: &mut App, key: KeyCode| {
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(key);
        app.update();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .reset_all();
    };
    let shown = |app: &App| app.world().get::<Text>(number).unwrap().0.clone();
    let picked = |app: &App| app.world().resource::<InventoryState>().picked();
    let counting = |app: &App| app.world().resource::<Typing>().has(Holder::Quantity);
    let highlighted = |app: &App| {
        app.world()
            .get::<bevy::text::TextBackgroundColor>(number)
            .is_some()
    };
    // Opening it gives the box the keyboard, with no click, and selects the
    // number; the game's keys wait.
    app.world_mut().resource_mut::<Typing>().composing = true;
    pick(&mut app);
    app.update();
    assert!(counting(&app));
    assert!(!app.world().resource::<Typing>().composing);
    let mut keys = bevy::ecs::system::SystemState::<crate::keys::Keys>::new(app.world_mut());
    assert!(!keys.get(app.world()).unwrap().has_keyboard());
    assert_eq!(shown(&app), "40");
    assert!(highlighted(&app));
    // The first digit replaces it; typing goes on from its end, and a
    // letter types nothing.
    press(&mut app, KeyCode::Numpad1);
    assert_eq!(shown(&app), "1|");
    app.update();
    assert!(!highlighted(&app));
    press(&mut app, KeyCode::KeyI);
    press(&mut app, KeyCode::Digit2);
    assert_eq!(picked(&app), Some((12, 40)));
    assert_eq!(shown(&app), "12|");
    // Escape closes it and takes nothing, and nothing else takes the press.
    press(&mut app, KeyCode::Escape);
    assert!(!counting(&app));
    assert!(app.world().resource::<Typing>().escape_taken());
    assert!(picked(&app).is_none());
    // Opened again, it has the keyboard and its number selected again:
    // Backspace empties it. A click on the box puts the caret at the end.
    pick(&mut app);
    assert!(counting(&app));
    press(&mut app, KeyCode::Backspace);
    assert_eq!(shown(&app), "|");
    pick(&mut app);
    *app.world_mut().get_mut::<Interaction>(number_box).unwrap() = Interaction::Pressed;
    app.update();
    assert!(counting(&app));
    assert_eq!(shown(&app), "40|");
    // Enter accepts the number: the coins go to the cursor.
    press(&mut app, KeyCode::Backspace);
    press(&mut app, KeyCode::Backspace);
    press(&mut app, KeyCode::Digit7);
    press(&mut app, KeyCode::Enter);
    assert!(!counting(&app));
    assert!(picked(&app).is_none());
    let taken = app
        .world_mut()
        .resource_mut::<InventoryState>()
        .take_coins()
        .unwrap();
    assert_eq!((taken.coin, taken.amount), (Coin::Gold, 7));
}

#[test]
fn the_filters_names_choose_their_groups_and_all_chooses_none() {
    assert_eq!(
        KeyGroup::named("Spell casting"),
        Some(KeyGroup::SpellCasting)
    );
    assert_eq!(KeyGroup::named("Hotbar 1"), Some(KeyGroup::Hotbar(1)));
    assert_eq!(KeyGroup::named("All"), None);
    // The key list keeps every act under one of the filter's groups.
    let keys = KeyMap::default();
    for (act, _) in keys.assignments() {
        let group = act.group();
        assert!(!act.command().is_empty(), "{act:?}");
        assert!(
            [
                "Movement",
                "Commands",
                "Spell casting",
                "Target",
                "Camera",
                "Chat",
                "UI",
                "Hotbar 1",
            ]
            .iter()
            .any(|name| KeyGroup::named(name) == Some(group)),
            "{act:?}"
        );
    }
}

/// Every list the client fills, by the window and the name the skin gives it.
const LISTS: [(WindowId, &str); 28] = [
    (WindowId::BazaarSearch, "BZR_ItemList"),
    (WindowId::Options, "OFP_FilterList"),
    (WindowId::Options, "OCP_ColorChooseList"),
    (WindowId::Options, KEY_LIST),
    (WindowId::LoadSkin, "SkinList"),
    (WindowId::Training, "SkillList"),
    (WindowId::AlternateAdvancement, "List1"),
    (WindowId::AlternateAdvancement, "List11"),
    (WindowId::Tracking, "TRW_TrackingList"),
    (WindowId::SkillSelect, "SKSW_SkillSelectorList"),
    (WindowId::Skills, "SkillList"),
    (WindowId::Merchant, "ItemList"),
    (WindowId::Raid, "RAID_PlayerList"),
    (WindowId::Raid, "RAID_NoteList"),
    (WindowId::Raid, "RAID_NotInGroupPlayerList"),
    (WindowId::RaidOptions, "RAIDOPTIONS_LooterList"),
    (WindowId::Guild, "MemberList"),
    (WindowId::Friends, "FriendsList"),
    (WindowId::Friends, "IgnoreList"),
    (WindowId::Story, "StoryList"),
    (WindowId::FileSelection, "FileList"),
    (WindowId::TaskOffer, "TaskList"),
    (WindowId::TaskJournal, "TASK_TaskList"),
    (WindowId::TaskJournal, "TASK_TaskElementList"),
    (WindowId::TaskJournal, "QUEST_TaskList"),
    (WindowId::TaskJournal, "QUEST_TaskElementList"),
    (WindowId::Options, "FilterList"),
    (WindowId::Options, "ColorChooseList"),
];

#[test]
fn the_wheel_scrolls_every_list_the_client_fills() {
    use crate::windows::pointer::{TakesWheel, Wheel, scroll};
    use bevy::ecs::system::RunSystemOnce;
    for (owner, id) in LISTS {
        assert!(owner.skin().list(id, owner).is_some(), "{owner:?} {id}");
        let mut app = crate::testing::app();
        app.init_resource::<Wheel>().add_systems(Update, scroll);
        app.world_mut()
            .run_system_once(move |mut commands: Commands, mut art: crate::sheets::Art| {
                let area = Area {
                    x: 0.0,
                    y: 0.0,
                    width: 100.0,
                    height: 100.0,
                };
                let list = Listbox {
                    id: Some(id.into()),
                    area: None,
                    anchors: None,
                    template: None,
                    columns: vec![eq_client_assets::sidl::Column {
                        heading: "Name".into(),
                        width: 100.0,
                        header: None,
                    }],
                    font: None,
                    scrollbar: None,
                    header: None,
                };
                commands.spawn(Node::default()).with_children(|window| {
                    listbox(window, &mut art, &list, &area, owner);
                });
            })
            .unwrap();
        // The rows as the skin's list draws them, 100 of their 300 pixels showing.
        let mut lists = app
            .world_mut()
            .query_filtered::<Entity, (With<TakesWheel>, With<ScrollPosition>)>();
        let rows = lists.single(app.world()).expect("one list takes the wheel");
        app.world_mut().entity_mut(rows).insert(ComputedNode {
            size: Vec2::splat(100.0),
            content_size: Vec2::new(100.0, 300.0),
            inverse_scale_factor: 1.0,
            ..default()
        });
        *app.world_mut().resource_mut::<Wheel>() = Wheel {
            pixels: -72.0,
            lines: -3.0,
            surface: Some(rows),
        };
        app.update();
        assert_eq!(
            app.world().get::<ScrollPosition>(rows).unwrap().y,
            72.0,
            "{owner:?} {id}"
        );
    }
}
