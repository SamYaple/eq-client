//! The Bandolier window and the text entry window on synthetic SIDL, with the
//! normal press path; no server or GPU.
use super::{
    task_offer_tests::{drawn_fixture, hear},
    *,
};
use crate::{
    bandolier::{BandolierPlugin, Control, Picture, Row},
    clicks::testing::click,
    online::OnlineState,
    options::OptionsState,
    text_entry::{self, TextEntry, TextEntryPlugin},
    tooltip::Tooltip,
    windows::Shown,
};
use bevy::input::{
    ButtonState,
    keyboard::{Key, KeyboardInput},
};
use eq_client_core::{
    Capability, ClientCommand, WorldEvent,
    bandolier::{BandolierCommand, BandolierSet, BeltItem},
    options::Toggle,
};
use eq_client_state::asks::Asks;
use std::sync::mpsc;

const XML: &str = r#"<XML>
<Button item="Add"><ScreenID>AddButton</ScreenID><Location><X>150</X><Y>0</Y></Location><Size><CX>40</CX><CY>30</CY></Size></Button>
<Button item="Delete"><ScreenID>DeleteButton</ScreenID><Location><X>150</X><Y>40</Y></Location><Size><CX>40</CX><CY>30</CY></Size></Button>
<Button item="Use"><ScreenID>UseButton</ScreenID><Location><X>150</X><Y>80</Y></Location><Size><CX>40</CX><CY>30</CY></Size></Button>
<Button item="Hot"><ScreenID>MkHotButton</ScreenID><Location><X>150</X><Y>120</Y></Location><Size><CX>40</CX><CY>30</CY></Size></Button>
<Button item="Auto"><ScreenID>AutoSwapButton</ScreenID><Style_Checkbox>true</Style_Checkbox><ButtonDrawTemplate><NormalDecal>Box</NormalDecal><PressedDecal>Tick</PressedDecal></ButtonDrawTemplate><DecalOffset><X>0</X><Y>2</Y></DecalOffset><DecalSize><CX>12</CX><CY>12</CY></DecalSize><Location><X>50</X><Y>160</Y></Location><Size><CX>90</CX><CY>15</CY></Size></Button>
<Button item="One"><ScreenID>DisplayButton0</ScreenID><ButtonDrawTemplate><Normal>Hand</Normal></ButtonDrawTemplate><Location><X>0</X><Y>0</Y></Location><Size><CX>40</CX><CY>40</CY></Size></Button>
<Button item="Two"><ScreenID>DisplayButton1</ScreenID><ButtonDrawTemplate><Normal>Hand</Normal></ButtonDrawTemplate><Location><X>0</X><Y>40</Y></Location><Size><CX>40</CX><CY>40</CY></Size></Button>
<Listbox item="Sets"><ScreenID>WeaponSetList</ScreenID><Location><X>50</X><Y>0</Y></Location><Size><CX>90</CX><CY>140</CY></Size><Columns><Width>150</Width></Columns></Listbox>
<Screen item="BandolierWnd"><Size><CX>200</CX><CY>200</CY></Size><Pieces>Add</Pieces><Pieces>Delete</Pieces><Pieces>Use</Pieces><Pieces>Hot</Pieces><Pieces>Auto</Pieces><Pieces>One</Pieces><Pieces>Two</Pieces><Pieces>Sets</Pieces></Screen>
</XML>"#;

const ARTWORK: &str = r#"<XML>
<Ui2DAnimation item="Box"><Frames><Texture>pieces.tga</Texture><Location><X>0</X><Y>0</Y></Location><Size><CX>11</CX><CY>11</CY></Size></Frames></Ui2DAnimation>
<Ui2DAnimation item="Tick"><Frames><Texture>pieces.tga</Texture><Location><X>12</X><Y>0</Y></Location><Size><CX>11</CX><CY>11</CY></Size></Frames></Ui2DAnimation>
<Ui2DAnimation item="Hand"><Frames><Texture>pieces.tga</Texture><Location><X>24</X><Y>0</Y></Location><Size><CX>40</CX><CY>40</CY></Size></Frames></Ui2DAnimation>
</XML>"#;

const ENTRY_XML: &str = r#"<XML>
<Label item="TEW_Prompt"><ScreenID>Prompt</ScreenID><Location><X>0</X><Y>0</Y></Location><Size><CX>190</CX><CY>40</CY></Size></Label>
<Editbox item="Line"><ScreenID>Entry</ScreenID><Location><X>0</X><Y>40</Y></Location><Size><CX>190</CX><CY>24</CY></Size></Editbox>
<Button item="Yes"><ScreenID>OK</ScreenID><Location><X>30</X><Y>70</Y></Location><Size><CX>60</CX><CY>24</CY></Size></Button>
<Button item="No"><ScreenID>Cancel</ScreenID><Location><X>110</X><Y>70</Y></Location><Size><CX>60</CX><CY>24</CY></Size></Button>
<Screen item="TextEntryWnd"><Size><CX>200</CX><CY>120</CY></Size><Pieces>TEW_Prompt</Pieces><Pieces>Line</Pieces><Pieces>Yes</Pieces><Pieces>No</Pieces></Screen>
</XML>"#;

fn item(item_id: u32, name: &str) -> BeltItem {
    BeltItem {
        item_id,
        icon: 500,
        name: name.into(),
    }
}

fn told(names: [&str; 4]) -> WorldEvent {
    WorldEvent::Bandoliers(Box::new(names.map(|name| {
        (!name.is_empty()).then(|| BandolierSet {
            name: name.into(),
            items: [Some(item(1, "A sword")), None, None, None],
        })
    })))
}

fn app(window: WindowId, xml: &str) -> (App, mpsc::Receiver<ClientCommand>) {
    let (mut app, received) = drawn_fixture(window.official().unwrap(), xml, ARTWORK, true);
    crate::sheets::testing::sheet(&mut app, "pieces.tga", image::RgbaImage::new(64, 40));
    crate::keys::order_keyboard(&mut app);
    app.add_message::<KeyboardInput>()
        .add_plugins((BandolierPlugin, TextEntryPlugin));
    hear(&mut app, told(["Melee", "", "Bow and arrow", ""]));
    app.world_mut().resource_mut::<Shown>().open(window);
    for _ in 0..3 {
        app.update();
    }
    (app, received)
}

fn press<C: Component + PartialEq>(app: &mut App, wanted: &C) {
    let world = app.world_mut();
    let button = world
        .query::<(Entity, &C)>()
        .iter(world)
        .find_map(|(entity, control)| (control == wanted).then_some(entity))
        .unwrap();
    click(app, button);
    app.update();
}

fn row(app: &mut App, place: usize) -> Entity {
    let world = app.world_mut();
    world
        .query_filtered::<(Entity, &SkinId), With<Row>>()
        .iter(world)
        .find_map(|(row, id)| (id.id == format!("WeaponSet_{}", place + 1)).then_some(row))
        .unwrap()
}

/// What each row says, and which is highlighted.
fn rows(app: &mut App) -> Vec<(String, bool)> {
    (0..4)
        .map(|place| {
            let row = row(app, place);
            let cell = app.world().get::<Children>(row).unwrap()[0];
            let lit = app.world().get::<BackgroundColor>(row).unwrap().0 != Color::NONE;
            (crate::list_cells::words(app.world_mut(), cell), lit)
        })
        .collect()
}

fn sent(received: &mpsc::Receiver<ClientCommand>) -> Vec<BandolierCommand> {
    received
        .try_iter()
        .filter_map(|command| match command {
            ClientCommand::Bandolier(command) => Some(command.command),
            _ => None,
        })
        .collect()
}

fn keys(app: &mut App, text: &str, last: Option<Key>) {
    let typed = text
        .chars()
        .map(|c| Key::Character(c.to_string().into()))
        .chain(last);
    for logical_key in typed {
        let text = match &logical_key {
            Key::Character(text) => Some(text.clone()),
            _ => None,
        };
        app.world_mut().write_message(KeyboardInput {
            key_code: KeyCode::F24,
            logical_key,
            text,
            repeat: false,
            state: ButtonState::Pressed,
            window: Entity::PLACEHOLDER,
        });
    }
    app.update();
    app.update();
}

#[test]
fn the_list_shows_four_sets_and_the_buttons_act_on_the_highlighted_one() {
    let (mut app, received) = app(WindowId::Bandolier, XML);
    let shown = |app: &mut App| rows(app);
    assert_eq!(
        shown(&mut app),
        [
            ("Melee".into(), true),
            ("(empty)".into(), false),
            ("Bow and arrow".into(), false),
            ("(empty)".into(), false)
        ]
    );
    press(&mut app, &Control::Use);
    assert_eq!(sent(&received), [BandolierCommand::Swap { set: 0 }]);

    let third = row(&mut app, 2);
    click(&mut app, third);
    app.update();
    assert!(sent(&received).is_empty(), "picking a row swaps nothing");
    assert!(shown(&mut app)[2].1 && !shown(&mut app)[0].1);
    press(&mut app, &Control::HotButton);
    let world = app.world_mut();
    assert!(
        world
            .resource::<Asks>()
            .waiting::<crate::socials::Queued>()
            .is_some()
    );
    press(&mut app, &Control::Delete);
    assert_eq!(sent(&received), [BandolierCommand::Clear { set: 2 }]);

    // The highlight stays on the row that is empty now, which does nothing.
    hear(&mut app, told(["Melee", "", "", ""]));
    assert_eq!(shown(&mut app)[2], ("(empty)".into(), true));
    press(&mut app, &Control::Use);
    press(&mut app, &Control::Delete);
    assert_eq!(sent(&received), []);
}

#[test]
fn auto_swap_swaps_as_a_row_is_picked() {
    let (mut app, received) = app(WindowId::Bandolier, XML);
    press(&mut app, &Control::AutoSwap);
    assert!(
        app.world()
            .resource::<OptionsState>()
            .on(Toggle::BandolierAutoSwap)
    );
    for place in [2, 1] {
        let row = row(&mut app, place);
        click(&mut app, row);
        app.update();
    }
    assert_eq!(sent(&received), [BandolierCommand::Swap { set: 2 }]);
}

#[test]
fn the_auto_swap_box_shows_its_tick_while_it_is_on() {
    let (mut app, _received) = app(WindowId::Bandolier, XML);
    let shown = |app: &mut App| {
        let world = app.world_mut();
        world
            .query_filtered::<&ImageNode, With<SkinDecal>>()
            .single(world)
            .map(|image| (image.rect.unwrap().min.x, image.color.alpha()))
            .unwrap()
    };
    assert_eq!(shown(&mut app), (0.0, 1.0), "the empty box");
    for (x, what) in [(12.0, "the tick"), (0.0, "the empty box")] {
        press(&mut app, &Control::AutoSwap);
        app.update();
        assert_eq!(shown(&mut app), (x, 1.0), "{what}");
    }
}

#[test]
fn the_pictures_name_the_highlighted_sets_items_and_show_what_is_missing() {
    let (mut app, _received) = app(WindowId::Bandolier, XML);
    let first = |app: &mut App| {
        let world = app.world_mut();
        let mut pictures: Vec<_> = world
            .query_filtered::<(&Node, &ChildOf), With<Picture>>()
            .iter(world)
            .map(|(node, button)| (node.display, button.parent()))
            .collect();
        assert_eq!(pictures.len(), 2);
        pictures.retain(|(display, ..)| *display == Display::Flex);
        assert!(pictures.len() <= 1, "an empty place shows no picture");
        pictures.pop().map(|(_, button)| {
            let name = world.get::<Tooltip>(button).unwrap().0.clone();
            (world.get::<ImageNode>(button).unwrap().color, name)
        })
    };
    let white = |app: &mut App| {
        let world = app.world_mut();
        world
            .query_filtered::<&ChildOf, With<Picture>>()
            .iter(world)
            .filter(|button| world.get::<ImageNode>(button.parent()).unwrap().color == Color::WHITE)
            .count()
    };
    assert_eq!(
        white(&mut app),
        1,
        "the empty place's art is as the skin has it"
    );
    let (missing, name) = first(&mut app).unwrap();
    assert_eq!(name, "A sword");
    assert_eq!(missing, Color::srgb(1.0, 0.0, 0.0));
    let mut sword = crate::preview::items().remove(0);
    sword.details.id = 1;
    crate::online::testing::inventory(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        eq_client_core::inventory::InventoryUpdate::Snapshot(vec![sword]),
    );
    app.update();
    assert_eq!(first(&mut app).unwrap().0, Color::srgb(0.0, 1.0, 0.0));
    let empty = row(&mut app, 1);
    click(&mut app, empty);
    app.update();
    assert_eq!(first(&mut app), None);
    assert_eq!(white(&mut app), 2);
}

#[test]
fn add_saves_the_typed_name_over_its_own_set_or_the_highlighted_row() {
    let (mut app, received) = app(WindowId::Bandolier, XML);
    let second = row(&mut app, 1);
    click(&mut app, second);
    for (name, set) in [("Shield", 1), ("Bow and arrow", 2), ("melee", 1)] {
        press(&mut app, &Control::Add);
        assert!(app.world().resource::<Shown>().is_open(WindowId::TextEntry));
        keys(&mut app, name, Some(Key::Enter));
        assert_eq!(
            sent(&received),
            [BandolierCommand::Save {
                set,
                name: name.into()
            }]
        );
        app.update();
        assert!(!app.world().resource::<Shown>().is_open(WindowId::TextEntry));
    }
}

#[test]
fn a_world_without_a_bandolier_closes_the_window() {
    let (mut app, _received) = app(WindowId::Bandolier, XML);
    let open = |app: &App| app.world().resource::<Shown>().is_open(WindowId::Bandolier);
    assert!(open(&app));
    hear(
        &mut app,
        WorldEvent::Entered {
            capabilities: vec![Capability::Tasks],
            choices: Vec::new(),
            session_id: 6,
            zone: "fixture".into(),
            player: Box::new(crate::online::testing::player(7)),
            far_clip: None,
            server: eq_client_core::server_rules::Server::EqEmu,
            zone_id: 0,
        },
    );
    assert!(!open(&app));
}

#[test]
fn the_text_entry_window_answers_its_asker_once_and_only_with_words() {
    let (mut app, _received) = app(WindowId::TextEntry, ENTRY_XML);
    let ask = |app: &mut App| {
        app.world_mut()
            .resource_mut::<TextEntry>()
            .ask(WindowId::Friends, "Name it:".into(), 5);
        app.update();
        app.update();
    };
    let answer = |app: &mut App, asker| {
        app.world_mut()
            .resource_mut::<TextEntry>()
            .take_answer(asker)
    };
    let greyed = |app: &mut App| {
        let world = app.world_mut();
        world
            .query::<(&text_entry::Control, &Standing)>()
            .iter(world)
            .find_map(|(control, stands)| {
                (*control == text_entry::Control::Ok).then_some(stands.greyed)
            })
            .unwrap()
    };
    let words = |app: &mut App| {
        let world = app.world_mut();
        let prompt = world
            .query_filtered::<&Text, With<text_entry::Prompt>>()
            .single(world)
            .unwrap()
            .0
            .clone();
        let typed = world
            .query_filtered::<&Text, With<text_entry::EntryWords>>()
            .single(world)
            .unwrap();
        (prompt, typed.0.clone())
    };
    ask(&mut app);
    assert_eq!(words(&mut app), ("Name it:".into(), "|".into()));
    assert!(greyed(&mut app));
    keys(&mut app, "", Some(Key::Enter));
    press(&mut app, &text_entry::Control::Ok);
    assert_eq!(answer(&mut app, WindowId::Friends), None);
    // The click on the button took the keyboard from the box.
    assert_eq!(words(&mut app).1, "");

    ask(&mut app);
    keys(&mut app, "abcdefg", None);
    assert_eq!(words(&mut app).1, "abcde|");
    assert!(!greyed(&mut app));
    press(&mut app, &text_entry::Control::Ok);
    assert_eq!(answer(&mut app, WindowId::Bandolier), None);
    assert_eq!(answer(&mut app, WindowId::Friends), Some("abcde".into()));
    assert_eq!(answer(&mut app, WindowId::Friends), None);

    // Cancel, Escape and the close box all answer nothing.
    for way in 0..3 {
        ask(&mut app);
        assert!(app.world().resource::<Shown>().is_open(WindowId::TextEntry));
        match way {
            0 => press(&mut app, &text_entry::Control::Cancel),
            1 => keys(&mut app, "ab", Some(Key::Escape)),
            _ => {
                app.world_mut()
                    .resource_mut::<Shown>()
                    .close(WindowId::TextEntry);
            }
        }
        app.update();
        app.update();
        assert!(
            !app.world().resource::<Shown>().is_open(WindowId::TextEntry),
            "{way}"
        );
        assert_eq!(answer(&mut app, WindowId::Friends), None);
    }
}
