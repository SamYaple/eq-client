use super::*;
use crate::options_windows::{
    OptionChoice,
    key_rows::{self, KEY_FILTER, KEY_LIST},
};
use crate::windows::WindowId;
use eq_client_core::options::DisplayChoice;

#[test]
fn the_run_speed_slider_updates_the_setting_and_value_label() {
    let mut app = App::new();
    app.init_resource::<OptionsState>()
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
fn a_scripted_press_lands_where_the_setting_is() {
    let slider = SkinSlider {
        width: 100.0,
        thumb: 10.0,
        ..SkinSlider::test_level(Level::MaxFps)
    };
    for fraction in [0.0, 0.25, 1.0] {
        assert!((slider.fraction(slider.across(fraction)) - fraction).abs() < 1e-6);
    }
}

#[test]
fn the_thumbs_middle_follows_the_pointer() {
    let slider = SkinSlider {
        width: 100.0,
        thumb: 10.0,
        ..SkinSlider::test_level(Level::ClipPlane)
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
        slider_level(Some("ODP_MaxFPSSlider"), WindowId::Options),
        Some(Level::MaxFps)
    );
    assert_eq!(
        slider_level(Some("OGP_SoundVolumeSlider"), WindowId::Options),
        Some(Level::SoundVolume)
    );
    assert_eq!(
        slider_level(Some("OGP_SoundRealismSlider"), WindowId::Options),
        Some(Level::SoundRealism)
    );
    assert_eq!(
        slider_level(Some("OGP_MusicVolumeSlider"), WindowId::Options),
        Some(Level::MusicVolume)
    );
    assert_eq!(
        slider_level(Some("ODP_GammaSlider"), WindowId::Options),
        Some(Level::Gamma)
    );
    assert_eq!(
        slider_level(Some("ODP_MaxFPSSlider"), WindowId::Inventory),
        None
    );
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
        Some(OptionChoice::KeyFilter)
    );
    assert_eq!(
        choosing(Some("ODP_SkyCombobox"), WindowId::Options),
        Some(OptionChoice::Display(DisplayChoice::Sky))
    );
    assert_eq!(
        choosing(
            Some("ADOW_SkyReflectionSizeCombobox"),
            WindowId::AdvancedDisplay
        ),
        Some(OptionChoice::Display(DisplayChoice::SkyReflectionSize))
    );
    assert_eq!(
        slider_level(Some("ADOW_ActorClipPlaneSlider"), WindowId::AdvancedDisplay),
        Some(Level::ActorClipPlane)
    );
    assert_eq!(
        choosing(Some("OGP_FontSelector"), WindowId::Options),
        Some(OptionChoice::Font)
    );
    assert!(drops_down("BugTypes", WindowId::BugReport));
    assert!(!drops_down("BugTypes", WindowId::Options));
    assert!(listed(Some(KEY_LIST), WindowId::Options));
    assert!(listed(Some("OFP_FilterList"), WindowId::Options));
    assert!(!listed(Some("FilterList"), WindowId::Inventory));
    assert!(listed(Some("MemberList"), WindowId::Guild));
    assert!(!listed(Some("NoteList"), WindowId::Guild));
    assert!(!listed(Some("TributeList"), WindowId::Guild));
}

/// Every list the client fills, by the window and the name the skin gives it.
const LISTS: [(WindowId, &str); 30] = [
    (WindowId::BazaarSearch, "BZR_ItemList"),
    (WindowId::Options, "OFP_FilterList"),
    (WindowId::Options, "OCP_ColorChooseList"),
    (WindowId::Options, KEY_LIST),
    (WindowId::AdvancedDisplay, "ADOW_CardFeaturesListbox"),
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
    (WindowId::Bandolier, "WeaponSetList"),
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
        assert!(
            crate::window_skins::owner(owner)
                .skin
                .list(id, owner)
                .is_some(),
            "{owner:?} {id}"
        );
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
                    listbox(
                        window,
                        &mut art,
                        &list,
                        &area,
                        crate::window_skins::owner(owner),
                    );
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

#[test]
fn camera_key_rows_offer_editable_bindings_and_show_the_captured_key() {
    use crate::keys::{Act, bindings};
    let mut app = crate::testing::app();
    app.world_mut()
        .resource_mut::<crate::windows::Shown>()
        .open(WindowId::Options);
    app.world_mut()
        .resource_mut::<crate::options_windows::KeyFilter>()
        .0 = Some("Camera".to_owned());
    let list = app
        .world_mut()
        .spawn((
            Node::default(),
            key_rows::KeyRows::new(vec![180.0, 90.0, 90.0]),
        ))
        .id();
    app.add_systems(Update, (bindings::capture, key_rows::fill).chain());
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
