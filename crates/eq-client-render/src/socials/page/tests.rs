use super::*;
use crate::{
    chat::ChatState,
    hud::hotbar::{self, carry},
    socials::Catalog,
};
use eq_client_assets::ui::CharacterSocial;

fn records() -> State {
    let records =
        [(0, "First", 2), (108, "Last", 9), (119, "End", 3)].map(|(slot, name, color)| {
            CharacterSocial {
                slot,
                name: name.into(),
                color: Some(color),
                lines: [
                    "/sit".into(),
                    String::new(),
                    String::new(),
                    String::new(),
                    String::new(),
                ],
            }
        });
    State {
        catalog: Catalog::from_native(Vec::from(records)),
        ..State::default()
    }
}

#[test]
fn social_pages_wrap_in_both_directions_and_keep_empty_slots_and_colors() {
    let mut state = records();
    assert_eq!(state.cell(0), Some((1, "First", 2)));
    assert_eq!(state.cell(11), None);
    state.turn(false);
    assert_eq!(state.cell(0), Some((109, "Last", 9)));
    assert_eq!(state.cell(11), Some((120, "End", 3)));
    for index in 0..10 {
        state.turn(true);
        assert_eq!(state.page, index);
    }
    let Request::Set(extra) = Request::parse("/social set Test | /sit").unwrap().unwrap() else {
        panic!("expected new social")
    };
    state.catalog.set(extra).unwrap();
    assert_eq!(state.catalog.at(1), Some((121, "Test", 0)));
    let restored = Catalog::read(&state.catalog.text()).unwrap();
    assert_eq!(restored.at(1), state.catalog.at(1));
    assert_eq!(restored.at(119), state.catalog.at(119));
}

#[test]
fn social_button_taps_play_and_holds_bind_the_visible_page_without_running() {
    let mut fixture = carry::pointer_tests::ordinary();
    let world = fixture.app.world_mut();
    let entity = world
        .query::<(Entity, &hotbar::Slot)>()
        .iter(world)
        .find(|(_, slot)| slot.0 == 0)
        .unwrap()
        .0;
    world
        .entity_mut(entity)
        .remove::<hotbar::Slot>()
        .insert(Control::Slot(0));
    fixture
        .app
        .insert_resource(records())
        .init_resource::<ChatState>()
        .init_resource::<eq_client_state::asks::Asks>()
        .add_systems(
            Update,
            (pickables.before(carry::route), press.after(carry::route)),
        );
    fixture.app.update();
    fixture.press(0);
    fixture.release(0);
    let queued = fixture
        .app
        .world_mut()
        .resource_mut::<eq_client_state::asks::Asks>()
        .take::<crate::socials::Queued>();
    assert!(matches!(queued.unwrap().request, Request::PlayId(1)));
    fixture.app.world_mut().resource_mut::<State>().turn(false);
    fixture.app.update();
    fixture.press(0);
    fixture.hold();
    assert_eq!(fixture.carry(), Some(Action::Social(109)));
    fixture.release(1);
    assert_eq!(fixture.binding(1), Some(Action::Social(109)));
    assert!(
        crate::chat::commands::testing::waiting::<crate::socials::Queued>(&fixture.app).is_none()
    );
}

#[test]
fn social_palette_reads_the_referenced_editor_buttons_from_the_active_skin() {
    let lib = eq_client_assets::sidl::Library::parse("<XML/>", "<XML/>").unwrap();
    let screen = lib.screen(r#"<XML>
        <Button item="CustomColor"><ScreenID>SEW_TC2Button</ScreenID><TextColor><R>25</R><G>51</G><B>75</B></TextColor></Button>
        <Button item="Unused"><ScreenID>SEW_TC4Button</ScreenID><TextColor><R>91</R><G>18</G><B>37</B></TextColor></Button>
        <Screen item="SocialEditWnd"><Size><CX>200</CX><CY>100</CY></Size><Pieces>CustomColor</Pieces></Screen>
        </XML>"#, "SocialEditWnd").unwrap();
    assert_eq!(palette(Some(&screen))[2], Some([25, 51, 75]));
    assert_eq!(palette(Some(&screen))[4], None);
    assert_eq!(palette(None), [None; 20]);
}

#[test]
fn actions_social_captions_keep_dark_color_choices_and_leave_other_surfaces_alone() {
    use crate::skinned::actions_main::Caption as ActionsCaption;
    let mut app = crate::testing::app();
    app.insert_resource(records()).add_systems(Update, present);
    let marked = app
        .world_mut()
        .spawn((
            Caption(0),
            ActionsCaption(Color::BLACK),
            Text::default(),
            TextColor(Color::WHITE),
        ))
        .id();
    let ordinary = app
        .world_mut()
        .spawn((Caption(0), Text::default(), TextColor(Color::WHITE)))
        .id();
    let empty = app
        .world_mut()
        .spawn((
            Caption(11),
            ActionsCaption(Color::BLACK),
            Text::default(),
            TextColor(Color::WHITE),
        ))
        .id();
    for (page, expected) in [(0, "First"), (9, "Last"), (0, "First")] {
        app.world_mut().resource_mut::<State>().page = page;
        app.update();
        assert_eq!(app.world().get::<Text>(marked).unwrap().0, expected);
        assert_eq!(app.world().get::<Text>(ordinary).unwrap().0, expected);
        assert_eq!(
            app.world().get::<TextColor>(marked).unwrap().0,
            Color::srgb_u8(32, 32, 32)
        );
        assert_eq!(
            app.world().get::<TextColor>(ordinary).unwrap().0,
            Color::srgb_u8(96, 96, 96)
        );
        assert_eq!(
            app.world().get::<Text>(empty).unwrap().0,
            if page == 9 { "End" } else { "" }
        );
    }
    for (input, expected) in [
        ([255, 0, 0], [85, 0, 0]),
        ([0, 255, 0], [0, 85, 0]),
        ([0, 0, 255], [0, 0, 85]),
        ([255; 3], [85; 3]),
        ([25, 51, 75], [8, 17, 25]),
    ] {
        assert_eq!(
            ActionsCaption(Color::BLACK).social_ink(input),
            crate::skinned::rgb(expected)
        );
        assert_eq!(
            ActionsCaption(Color::WHITE).social_ink(input),
            crate::skinned::rgb(expected.map(|channel| 170 + channel))
        );
    }
}
