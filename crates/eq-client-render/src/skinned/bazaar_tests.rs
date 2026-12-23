//! Real SIDL factories and the normal press/release path; no server or GPU.
use super::*;
use crate::{
    bazaar::{Action, Field, Form, Rows},
    clicks::testing::click,
    outbox::Outbox,
    windows::Shown,
};
use eq_client_core::{ClientCommand, bazaar::BazaarCommand};
use std::{
    fmt::Write as _,
    path::{Path, PathBuf},
    sync::mpsc,
    time::Instant,
};

mod drawing;
mod numeric_glyphs;

fn xml(reversed: bool, missing: bool) -> String {
    let mut pieces = vec![
        "Name",
        "Class",
        "Items",
        "Query",
        "Welcome",
        "Reset",
        "Unsupported",
    ];
    if reversed {
        pieces.reverse();
    }
    if missing {
        pieces.retain(|name| !matches!(*name, "Query" | "Name" | "Class"));
    }
    let mut authored = String::new();
    for name in pieces {
        write!(authored, "<Pieces>{name}</Pieces>").unwrap();
    }
    format!(
        r#"<XML>
<Editbox item="Name"><ScreenID>BZR_ItemNameInput</ScreenID><Location><X>17</X><Y>35</Y></Location><Size><CX>180</CX><CY>22</CY></Size></Editbox>
<Combobox item="Class"><ScreenID>BZR_ClassSlotCombobox</ScreenID><Location><X>200</X><Y>35</Y></Location><Size><CX>120</CX><CY>22</CY></Size><ListHeight>180</ListHeight></Combobox>
<Listbox item="Items"><ScreenID>BZR_ItemList</ScreenID><Location><X>10</X><Y>85</Y></Location><Size><CX>430</CX><CY>160</CY></Size><Columns><Width>121</Width><Heading>Item</Heading></Columns><Columns><Width>73</Width><Heading>Price</Heading></Columns><Columns><Width>91</Width><Heading>Seller</Heading></Columns><Columns><Width>53</Width><Heading>Stat</Heading></Columns></Listbox>
<Button item="Query"><ScreenID>BZR_QueryButton</ScreenID><Location><X>10</X><Y>60</Y></Location><Size><CX>80</CX><CY>20</CY></Size></Button>
<Button item="Welcome"><ScreenID>BZR_WelcomeButton</ScreenID><Location><X>100</X><Y>60</Y></Location><Size><CX>80</CX><CY>20</CY></Size></Button>
<Button item="Reset"><ScreenID>BZR_Default</ScreenID><Location><X>190</X><Y>60</Y></Location><Size><CX>80</CX><CY>20</CY></Size></Button>
<Button item="Unsupported"><ScreenID>BZR_RequestItemButton</ScreenID><Location><X>280</X><Y>60</Y></Location><Size><CX>80</CX><CY>20</CY></Size></Button>
<Screen item="BazaarSearchWnd"><Location><X>57</X><Y>43</Y></Location><Size><CX>460</CX><CY>280</CY></Size>{authored}</Screen>
</XML>"#
    )
}

fn fixture(
    directory: &Path,
    skin: &str,
    synthetic: Option<&str>,
) -> (App, mpsc::Receiver<ClientCommand>) {
    fixture_with_setup(directory, skin, synthetic, |_| {})
}

fn fixture_with_setup(
    directory: &Path,
    skin: &str,
    synthetic: Option<&str>,
    setup: impl FnOnce(&mut App),
) -> (App, mpsc::Receiver<ClientCommand>) {
    let mut app = crate::testing::app();
    let (sender, received) = mpsc::sync_channel(16);
    app.insert_resource(crate::bazaar::test_online(Instant::now()))
        .insert_resource(Outbox::new(Some(sender)))
        .insert_resource(crate::skin::UiSkin(skin.into()))
        .add_message::<bevy::input::keyboard::KeyboardInput>();
    app.world_mut()
        .resource_mut::<crate::ViewerSettings>()
        .0
        .eq_directory = Some(directory.to_owned());
    setup(&mut app);
    if let Some(xml) = synthetic {
        let library = Library::parse("<XML/>", "<XML/>").unwrap();
        let mut screens = Screens::default();
        let key = (directory.to_owned(), skin.to_owned());
        screens.libraries.insert(key.clone(), None);
        screens.screens.insert(
            (key, "BazaarSearchWnd"),
            Some(library.screen(xml, "BazaarSearchWnd").unwrap()),
        );
        app.insert_resource(screens)
            .insert_resource(crate::window_skins::all());
    }
    crate::systems::configure_stages(&mut app);
    crate::bazaar::install(&mut app);
    app.add_systems(
        Update,
        (
            apply,
            crate::readouts::show,
            drop_downs,
            open_lists,
            show_choices,
            stand,
            buttons,
        )
            .chain()
            .after(crate::bazaar::window)
            .in_set(crate::Stage::Present),
    );
    app.world_mut()
        .resource_mut::<Shown>()
        .open(WindowId::BazaarSearch);
    app.update();
    app.update();
    (app, received)
}

fn named(app: &mut App, id: &str) -> Option<Entity> {
    let world = app.world_mut();
    world
        .query::<(Entity, &SkinId)>()
        .iter(world)
        .find_map(|(entity, skin)| {
            (skin.window == WindowId::BazaarSearch && skin.id == id).then_some(entity)
        })
}

fn class_and_query(app: &mut App, received: &mpsc::Receiver<ClientCommand>) {
    assert!(received.try_recv().is_err());
    let query = named(app, "BZR_QueryButton").unwrap();
    assert_eq!(app.world().get::<Action>(query), Some(&Action::Query));
    assert!(app.world().get::<Greyed>(query).is_some());
    click(app, query);
    assert!(received.try_recv().is_err());
    let class = named(app, "BZR_ClassSlotCombobox").unwrap();
    click(app, class);
    let choice = {
        let world = app.world_mut();
        world
            .query::<(Entity, &DropDownChoice)>()
            .iter(world)
            .find_map(|(entity, choice)| (choice.index == 1).then_some(entity))
            .unwrap()
    };
    click(app, choice);
    app.update();
    // The native class list begins with Bard (8); its position is not its code.
    assert_eq!(
        app.world().resource::<Form>().criteria().unwrap().class,
        Some(8)
    );
    assert!(app.world().get::<Greyed>(query).is_none());
    click(app, query);
    assert!(
        matches!(received.try_recv().unwrap(),ClientCommand::Bazaar(request) if matches!(&request.command,BazaarCommand::Search {criteria} if criteria.class==Some(8)))
    );
    click(app, query);
    assert!(received.try_recv().is_err());
}

#[test]
fn bazaar_authored_controls_use_screen_ids_after_reordering_and_keep_read_only_scope() {
    for reversed in [false, true] {
        let (mut app, received) = fixture(
            Path::new("synthetic-bazaar"),
            "custom",
            Some(&xml(reversed, false)),
        );
        let field = named(&mut app, "BZR_ItemNameInput").unwrap();
        assert_eq!(app.world().get::<Field>(field), Some(&Field::Name));
        let node = app.world().get::<Node>(field).unwrap();
        assert_eq!((node.left, node.top), (px(17), px(35)));
        let columns = {
            let world = app.world_mut();
            world
                .query::<&Rows>()
                .single(world)
                .unwrap()
                .columns()
                .to_vec()
        };
        assert_eq!(columns, [121.0, 73.0, 91.0, 53.0]);
        let unsupported = named(&mut app, "BZR_RequestItemButton").unwrap();
        assert!(app.world().get::<Action>(unsupported).is_none());
        click(&mut app, unsupported);
        assert!(received.try_recv().is_err());
        class_and_query(&mut app, &received);
    }
}

#[test]
fn bazaar_custom_missing_controls_do_not_invent_queries_or_replace_skin_coordinates() {
    let (mut app, received) = fixture(
        Path::new("synthetic-bazaar-missing"),
        "custom",
        Some(&xml(false, true)),
    );
    assert_eq!(named(&mut app, "BZR_QueryButton"), None);
    assert_eq!(named(&mut app, "BZR_ItemNameInput"), None);
    assert_eq!(named(&mut app, "BZR_ClassSlotCombobox"), None);
    app.world_mut()
        .resource_mut::<Shown>()
        .close(WindowId::BazaarSearch);
    app.update();
    app.world_mut()
        .resource_mut::<Shown>()
        .open(WindowId::BazaarSearch);
    app.update();
    assert_eq!(named(&mut app, "BZR_QueryButton"), None);
    assert!(received.try_recv().is_err());
}

#[test]
#[ignore = "requires EQ_PROBE_INSTALL with genuine default and Velious Bazaar skins"]
fn bazaar_installed_default_and_velious_controls_preserve_columns_fields_and_one_send() {
    let directory = PathBuf::from(std::env::var_os("EQ_PROBE_INSTALL").unwrap());
    for skin in ["default", "velious"] {
        let (mut app, received) = fixture(&directory, skin, None);
        assert_eq!(
            app.world_mut().query::<&Field>().iter(app.world()).count(),
            5
        );
        let columns = {
            let world = app.world_mut();
            world
                .query::<&Rows>()
                .single(world)
                .unwrap()
                .columns()
                .to_vec()
        };
        assert_eq!(columns, [125.0, 75.0, 80.0, 80.0]);
        assert_eq!(
            app.world().resource::<Form>().criteria().unwrap().max_level,
            Some(70)
        );
        assert_eq!(
            app.world()
                .resource::<Form>()
                .criteria()
                .unwrap()
                .max_platinum,
            None
        );
        class_and_query(&mut app, &received);
    }
}
