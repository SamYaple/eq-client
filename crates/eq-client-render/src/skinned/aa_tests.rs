//! Synthetic AA skin and ordinary row-selection, confirmation and training paths.
use super::*;
use crate::{
    clicks::testing::click,
    confirm::Asked,
    online::{OnlineState, testing},
    outbox::Outbox,
    purchases,
    windows::Shown,
};
use eq_client_core::{
    Capability, ClientCommand, GameDialect, WorldEvent,
    alternate_advancement::{
        AdvancementAnswer, AdvancementCommand, Points, Rank, Update as AaUpdate,
    },
    stamp::{Admitted, Stamped},
};
use std::sync::mpsc;

const AA: WindowId = WindowId::AlternateAdvancement;
const XML: &str = r#"<XML>
<Listbox item="CustomList"><ScreenID>List1</ScreenID><Columns><Width>88</Width><Heading>Title</Heading></Columns><Columns><Width>55</Width><Heading>Rank</Heading></Columns><Columns><Width>55</Width><Heading>Cost</Heading></Columns></Listbox>
<Page item="CustomPage"><TabText>Abilities</TabText><Pieces>CustomList</Pieces></Page>
<TabBox item="CustomTabs"><Size><CX>220</CX><CY>150</CY></Size><Pages>CustomPage</Pages></TabBox>
<Button item="Learn"><ScreenID>TrainButton</ScreenID><Location><X>223</X><Y>31</Y></Location><Size><CX>42</CX><CY>20</CY></Size><Text>Learn</Text></Button>
<Button item="Exit"><ScreenID>DoneButton</ScreenID><Size><CX>40</CX><CY>22</CY></Size></Button>
<Label item="Unspent"><ScreenID>CurrentCount</ScreenID><Size><CX>32</CX><CY>20</CY></Size><Text>999</Text></Label>
<STMLbox item="Detail"><ScreenID>Description</ScreenID><Size><CX>250</CX><CY>40</CY></Size></STMLbox>
<Screen item="AAWindow"><Location><X>33</X><Y>45</Y></Location><Size><CX>350</CX><CY>220</CY></Size>
<Pieces>Detail</Pieces><Pieces>Unspent</Pieces><Pieces>Learn</Pieces><Pieces>CustomTabs</Pieces><Pieces>Exit</Pieces></Screen></XML>"#;

fn screen(xml: &str) -> Screen {
    Library::parse("<XML/>", "<XML/>")
        .unwrap()
        .screen(xml, "AAWindow")
        .unwrap()
}

#[test]
fn aa_skin_requires_a_drawable_train_button_list_and_feedback_box() {
    use purchases::aa_skin::{list_kind, usable};
    assert!(usable(&screen(XML)));
    for (old, new) in [
        ("TrainButton", "Practice"),
        ("List1", "List12"),
        ("Description", "Other"),
        ("<CX>42", "<CX>0"),
    ] {
        assert!(!usable(&screen(&XML.replace(old, new))));
    }
    assert_eq!(list_kind("List1"), Some(1));
    assert_eq!(list_kind("List11"), Some(11));
    for malformed in ["List0", "List01", "List+1", "List12"] {
        assert_eq!(list_kind(malformed), None);
    }
}

fn receive(app: &mut App, updates: Vec<AaUpdate>) {
    testing::news(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        [WorldEvent::AdvancementAnswer(Admitted {
            session_id: 7,
            event: AdvancementAnswer::Updated { updates },
        })],
    );
}

fn fixture(
    generation: GameDialect,
    capabilities: Vec<Capability>,
) -> (App, mpsc::Receiver<ClientCommand>) {
    let mut app = crate::testing::app();
    let mut online = OnlineState::new(true);
    testing::generation(&mut online, generation);
    let mut own = testing::player(10);
    if crate::generations::dialect(generation).aa_profile_window {
        own.titanium_profile_expansions = Some(eq_client_core::rules::Expansions(4));
        own.titanium_aa_game_master = Some(false);
    }
    testing::news(
        &mut online,
        [WorldEvent::Entered {
            capabilities,
            choices: Vec::new(),
            session_id: 7,
            zone: "test".into(),
            player: Box::new(own),
            far_clip: None,
            server: eq_client_core::stand_in_server(generation),
            zone_id: 0,
        }],
    );
    testing::connect(&mut online, true);
    let directory = std::path::PathBuf::from("synthetic-aa-skins");
    let mut screens = Screens::default();
    for (name, screen) in [
        ("custom", Some(screen(XML))),
        (
            "incomplete",
            Some(screen(&XML.replace("TrainButton", "Other"))),
        ),
    ] {
        let key = (directory.clone(), name.to_owned());
        screens.libraries.insert(key.clone(), None);
        screens.screens.insert((key, "AAWindow"), screen);
    }
    let (sender, receiver) = mpsc::sync_channel(4);
    app.world_mut()
        .resource_mut::<crate::ViewerSettings>()
        .0
        .eq_directory = Some(directory);
    app.world_mut().resource_mut::<Shown>().open(AA);
    app.insert_resource(crate::skin::UiSkin("custom".into()))
        .insert_resource(screens)
        .insert_resource(crate::window_skins::all())
        .insert_resource(online)
        .insert_resource(Outbox::new(Some(sender)))
        .insert_resource(purchases::Titles::parse(
            "11^1^Ability title\n11^4^Ability detail",
        ))
        .add_systems(
            Update,
            (
                purchases::window,
                apply,
                tabs,
                purchases::input,
                purchases::aa_skin::fill,
            )
                .chain(),
        );
    (app, receiver)
}

fn one<T: Component>(app: &mut App) -> Entity {
    app.world_mut()
        .query_filtered::<Entity, With<T>>()
        .single(app.world())
        .unwrap()
}

fn words(app: &mut App, wanted: &str) -> bool {
    app.world_mut()
        .query::<&Text>()
        .iter(app.world())
        .any(|text| text.0 == wanted)
}

fn offered() -> AaUpdate {
    AaUpdate::Definition {
        id: 11,
        rank: Some(Rank {
            id: 11,
            kind: 1,
            rank: 1,
            max_level: 3,
            cost: 2,
            title_sid: 11,
            desc_sid: 11,
            required_level: 1,
            classes: 2,
            sequence: 1,
            hotkey_sid: 0,
            hotkey_sid2: 0,
            prereq_skill: 0,
            prereq_minpoints: 0,
            spellid: -1,
            spell_type: 0,
            spell_refresh: 0,
            last_id: -1,
            next_id: -1,
            cost2: 2,
            effects: Vec::new(),
        }),
    }
}

fn train_appearance(app: &mut App, disabled: bool) {
    let train = one::<purchases::BuyButton>(app);
    assert_eq!(app.world().get::<Greyed>(train).is_some(), disabled);
    let caption = one::<purchases::aa_skin::TrainCaption>(app);
    let authored = app
        .world()
        .get::<purchases::aa_skin::TrainCaption>(caption)
        .unwrap()
        .0;
    assert_eq!(
        app.world().get::<TextColor>(caption).unwrap().0,
        if disabled { theme::INK_DIM } else { authored }
    );
    // Genuine installed artwork must follow the same state, independently of its caption.
    if let Some(image) = app.world().get::<ImageNode>(train) {
        let look = &app.world().get::<SkinButton>(train).unwrap().0;
        let piece = if disabled {
            look.disabled.as_ref()
        } else if *app.world().get::<Interaction>(train).unwrap() == Interaction::Hovered {
            look.flyby.as_ref().or(look.normal.as_ref())
        } else {
            look.normal.as_ref()
        }
        .unwrap();
        assert_eq!(
            image.rect,
            Some(Rect::new(
                to_f32(piece.x),
                to_f32(piece.y),
                to_f32(piece.x + piece.width),
                to_f32(piece.y + piece.height)
            ))
        );
    }
}

fn exercise_train_appearance(mut app: App, receiver: &mpsc::Receiver<ClientCommand>) {
    app.add_systems(Update, buttons.after(purchases::aa_skin::fill));
    app.update();
    train_appearance(&mut app, true);
    receive(
        &mut app,
        vec![offered(), AaUpdate::Selections(Some(Vec::new()))],
    );
    app.update();
    let row = one::<purchases::Row>(&mut app);
    click(&mut app, row);
    train_appearance(&mut app, true); // Unknown points.
    for (points, disabled) in [(0, true), (1, true), (2, false), (1, true), (2, false)] {
        receive(
            &mut app,
            vec![AaUpdate::Points(Some(Points {
                aapoints: points,
                aapoints_spent: 0,
                exp_aa: 0,
            }))],
        );
        app.update();
        train_appearance(&mut app, disabled);
    }
    let train = one::<purchases::BuyButton>(&mut app);
    click(&mut app, train);
    train_appearance(&mut app, true); // Confirmation owns the action.
    app.world_mut().resource_mut::<Asked>().give(false);
    app.update();
    assert_eq!(
        *app.world().get::<Interaction>(train).unwrap(),
        Interaction::Hovered
    );
    train_appearance(&mut app, false);
    *app.world_mut().get_mut::<Interaction>(train).unwrap() = Interaction::None;
    app.update();
    train_appearance(&mut app, false); // Leaving the button restores Normal art.
    receive(
        &mut app,
        vec![AaUpdate::Selections(Some(vec![
            eq_client_core::alternate_advancement::Selection { id: 11, value: 1 },
        ]))],
    );
    app.update();
    train_appearance(&mut app, true);
    assert!(matches!(
        receiver.try_recv(),
        Err(mpsc::TryRecvError::Empty)
    ));
}

#[test]
fn aa_train_caption_tracks_eligibility_and_confirmation_without_artwork() {
    let (app, receiver) = fixture(
        GameDialect::Titanium,
        vec![Capability::AlternateAdvancement],
    );
    exercise_train_appearance(app, &receiver);
}

/// Whether the skin's button with this id is drawn.
fn drawn(app: &mut App, id: &str) -> bool {
    app.world_mut()
        .query::<&SkinId>()
        .iter(app.world())
        .any(|drawn| drawn.id == id)
}

fn no_monster_controls(app: &mut App) {
    for id in ["LessExpButton", "MoreExpButton", "TrainButton"] {
        assert!(drawn(app, id), "{id}");
    }
    assert!(words(app, "Exp to AA"));
    for id in ["AAW_LoadButton", "AAW_SaveButton"] {
        assert!(!drawn(app, id), "{id}");
    }
    // The stock Default skin also has a tab named "Monster Abilities", which stays.
    let mut labels = app.world_mut().query_filtered::<&Text, Without<TabWords>>();
    for text in ["Load", "Save", "Monster Abilities", "Monster Points:"] {
        assert!(
            !labels.iter(app.world()).any(|label| label.0 == text),
            "{text}"
        );
    }
}

#[test]
fn a_monster_s_controls_are_not_drawn_over_the_experience_ones() {
    let mut xml = XML.replace(
        "<TabText>Abilities</TabText>",
        "<TabText>Monster Abilities</TabText>",
    );
    let mut pieces = String::new();
    for (id, text) in [
        ("AAW_LoadButton", "Load"),
        ("AAW_SaveButton", "Save"),
        ("LessExpButton", "-"),
        ("MoreExpButton", "+"),
    ] {
        xml = xml.replace("<Screen item", &format!(
            r#"<Button item="{id}"><ScreenID>{id}</ScreenID><Size><CX>20</CX><CY>20</CY></Size><Text>{text}</Text></Button><Screen item"#
        ));
        pieces.extend(["<Pieces>", id, "</Pieces>"]);
    }
    for (id, text) in [
        ("AAW_LoadSaveLabel", "Monster Abilities"),
        ("MonsterLabel", "Monster Points:"),
        ("PercentLabel", "Exp to AA"),
    ] {
        xml = xml.replace("<Screen item", &format!(
            r#"<Label item="{id}"><ScreenID>{id}</ScreenID><Size><CX>90</CX><CY>20</CY></Size><Text>{text}</Text></Label><Screen item"#
        ));
        pieces.extend(["<Pieces>", id, "</Pieces>"]);
    }
    let xml = xml.replace("</Screen>", &(pieces + "</Screen>"));
    let (mut app, _receiver) = fixture(
        GameDialect::Titanium,
        vec![Capability::AlternateAdvancement],
    );
    for screen in app
        .world_mut()
        .resource_mut::<Screens>()
        .screens
        .values_mut()
    {
        *screen = Some(self::screen(&xml));
    }
    app.update();
    assert!(words(&mut app, "Monster Abilities"));
    no_monster_controls(&mut app);
}

#[test]
#[ignore = "requires EQ_PROBE_INSTALL with the default and Velious Titanium skins"]
fn aa_train_caption_and_disabled_art_follow_eligibility_in_both_installed_skins() {
    let directory = std::path::PathBuf::from(std::env::var_os("EQ_PROBE_INSTALL").unwrap());
    for skin in ["default", "velious"] {
        let (mut app, receiver) = fixture(
            GameDialect::Titanium,
            vec![Capability::AlternateAdvancement],
        );
        app.world_mut()
            .resource_mut::<crate::ViewerSettings>()
            .0
            .eq_directory = Some(directory.clone());
        app.world_mut().resource_mut::<crate::skin::UiSkin>().0 = skin.into();
        app.update();
        no_monster_controls(&mut app);
        exercise_train_appearance(app, &receiver);
    }
}

fn class_catalog() -> Vec<AaUpdate> {
    let AaUpdate::Definition {
        rank: Some(mut current),
        ..
    } = offered()
    else {
        unreachable!()
    };
    current.kind = 3;
    let mut next = current.clone();
    next.id = 12;
    next.rank = 2;
    next.last_id = 11;
    next.required_level = 2;
    let mut prerequisite = current.clone();
    prerequisite.id = 50;
    prerequisite.sequence = 50;
    prerequisite.kind = 2;
    prerequisite.title_sid = 50;
    prerequisite.cost2 = 12;
    vec![current, next, prerequisite]
        .into_iter()
        .map(|rank| AaUpdate::Definition {
            id: rank.id,
            rank: Some(rank),
        })
        .chain([AaUpdate::Selections(Some(vec![
            eq_client_core::alternate_advancement::Selection { id: 11, value: 1 },
            eq_client_core::alternate_advancement::Selection { id: 50, value: 1 },
        ]))])
        .collect()
}

fn class_row(app: &mut App) -> Entity {
    let mut entity = app
        .world_mut()
        .query::<(Entity, &Text)>()
        .iter(app.world())
        .find(|(_, text)| text.0 == "Ability title")
        .unwrap()
        .0;
    while app.world().get::<purchases::Row>(entity).is_none() {
        entity = app.world().get::<ChildOf>(entity).unwrap().parent();
    }
    entity
}

fn class_row_ink(app: &mut App, eligible: bool) {
    let row = class_row(app);
    let mut count = 0;
    for (entity, ink) in app
        .world_mut()
        .query::<(Entity, &TextColor)>()
        .iter(app.world())
    {
        let mut parent = entity;
        while let Some(relationship) = app.world().get::<ChildOf>(parent) {
            parent = relationship.parent();
            if parent == row {
                assert_eq!(
                    ink.0,
                    if eligible {
                        Color::WHITE
                    } else {
                        Color::srgb_u8(192, 192, 192)
                    }
                );
                count += 1;
                break;
            }
        }
    }
    assert_eq!(count, 3, "title, rank and price use the same eligibility");
}

fn exercise_class_row_eligibility(mut app: App) {
    app.add_systems(Update, buttons.after(purchases::aa_skin::fill));
    receive(&mut app, class_catalog());
    app.update();
    let class_tab = app
        .world_mut()
        .query_filtered::<(Entity, &SkinTab), With<Button>>()
        .iter(app.world())
        .find(|(_, tab)| tab.window == AA && tab.index == 2)
        .map(|(entity, _)| entity);
    if let Some(class_tab) = class_tab {
        click(&mut app, class_tab);
    }
    class_row_ink(&mut app, false);
    testing::news(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        [WorldEvent::Level {
            current: 2,
            previous: 1,
            experience: 0,
        }],
    );
    for (points, eligible) in [(1, false), (2, true), (0, false), (2, true)] {
        receive(
            &mut app,
            vec![AaUpdate::Points(Some(Points {
                aapoints: points,
                aapoints_spent: 12,
                exp_aa: 0,
            }))],
        );
        app.update();
        class_row_ink(&mut app, eligible);
    }
    let selected = class_row(&mut app);
    click(&mut app, selected);
    train_appearance(&mut app, false);
    testing::news(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        [WorldEvent::Level {
            current: 1,
            previous: 2,
            experience: 0,
        }],
    );
    app.update();
    class_row_ink(&mut app, false);
    train_appearance(&mut app, true);
    testing::news(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        [WorldEvent::Level {
            current: 2,
            previous: 1,
            experience: 0,
        }],
    );
    app.update();
    class_row_ink(&mut app, true);
    train_appearance(&mut app, false);
    receive(
        &mut app,
        vec![AaUpdate::Selections(Some(vec![
            eq_client_core::alternate_advancement::Selection { id: 12, value: 2 },
            eq_client_core::alternate_advancement::Selection { id: 50, value: 1 },
        ]))],
    );
    app.update();
    class_row_ink(&mut app, false); // Owned with no next offered rank.
    train_appearance(&mut app, true);
}

#[test]
fn aa_class_row_colors_refresh_with_points_level_and_ownership_in_authored_columns() {
    let (mut app, _) = fixture(
        GameDialect::Titanium,
        vec![Capability::AlternateAdvancement],
    );
    let key = (
        (
            std::path::PathBuf::from("synthetic-aa-skins"),
            "custom".to_owned(),
        ),
        "AAWindow",
    );
    app.world_mut()
        .resource_mut::<Screens>()
        .screens
        .insert(key, Some(screen(&XML.replace("List1", "List3"))));
    exercise_class_row_eligibility(app);
}

#[test]
#[ignore = "requires EQ_PROBE_INSTALL with the default and Velious Titanium skins"]
fn aa_class_row_colors_follow_eligibility_in_both_installed_skins() {
    let directory = std::path::PathBuf::from(std::env::var_os("EQ_PROBE_INSTALL").unwrap());
    for skin in ["default", "velious"] {
        let (mut app, _) = fixture(
            GameDialect::Titanium,
            vec![Capability::AlternateAdvancement],
        );
        app.world_mut()
            .resource_mut::<crate::ViewerSettings>()
            .0
            .eq_directory = Some(directory.clone());
        app.world_mut().resource_mut::<crate::skin::UiSkin>().0 = skin.into();
        exercise_class_row_eligibility(app);
    }
}

#[test]
fn aa_skin_uses_authored_geometry_received_values_and_the_existing_train_confirmation() {
    let (mut app, receiver) = fixture(
        GameDialect::Titanium,
        vec![Capability::AlternateAdvancement],
    );
    app.update();
    let frame = one::<purchases::Frame>(&mut app);
    assert_eq!(app.world().get::<Node>(frame).unwrap().width, px(350));
    assert!(words(&mut app, "—"));
    assert!(!words(&mut app, "999"));
    let train = one::<purchases::BuyButton>(&mut app);
    let node = app.world().get::<Node>(train).unwrap();
    assert_eq!((node.left, node.top, node.width), (px(223), px(31), px(42)));
    assert!(app.world().get::<Greyed>(train).is_some());
    receive(
        &mut app,
        vec![
            offered(),
            AaUpdate::Selections(Some(Vec::new())),
            AaUpdate::Points(Some(Points {
                aapoints: 7,
                aapoints_spent: 4,
                exp_aa: 123,
            })),
        ],
    );
    app.update();
    assert!(words(&mut app, "7"));
    assert!(words(&mut app, "Ability title"));
    let row = one::<purchases::Row>(&mut app);
    click(&mut app, row);
    assert!(words(&mut app, "Ability detail"));
    assert!(app.world().get::<Greyed>(train).is_none());
    click(&mut app, train);
    assert!(app.world().resource::<Asked>().question().is_some());
    assert!(matches!(
        receiver.try_recv(),
        Err(mpsc::TryRecvError::Empty)
    ));
    app.world_mut().resource_mut::<Asked>().give(true);
    app.update();
    assert!(matches!(
        receiver.try_recv(),
        Ok(ClientCommand::Advancement(Stamped {
            command: AdvancementCommand::Train { rank_id: 11 },
            ..
        }))
    ));
    assert!(app.world().get::<Greyed>(train).is_some());
}

#[test]
fn aa_train_is_grey_for_unknown_zero_under_cost_and_under_level_offers() {
    for (points, required, enabled) in [
        (None, 1, false),
        (Some(0), 1, false),
        (Some(1), 1, false),
        (Some(2), 51, false),
        (Some(2), 1, true),
    ] {
        let (mut app, receiver) = fixture(
            GameDialect::Titanium,
            vec![Capability::AlternateAdvancement],
        );
        let mut definition = offered();
        if let AaUpdate::Definition {
            rank: Some(rank), ..
        } = &mut definition
        {
            rank.required_level = required;
        }
        receive(
            &mut app,
            vec![
                definition,
                AaUpdate::Selections(Some(Vec::new())),
                AaUpdate::Points(points.map(|aapoints| Points {
                    aapoints,
                    aapoints_spent: 0,
                    exp_aa: 0,
                })),
            ],
        );
        app.update();
        let row = one::<purchases::Row>(&mut app);
        click(&mut app, row);
        let train = one::<purchases::BuyButton>(&mut app);
        assert_eq!(app.world().get::<Greyed>(train).is_none(), enabled);
        click(&mut app, train);
        assert_eq!(
            app.world().resource::<Asked>().question().is_some(),
            enabled
        );
        assert!(receiver.try_recv().is_err());
        // Level-one characters still have a window; purchase uses rank.required_level.
        let frame = one::<purchases::Frame>(&mut app);
        assert!(app.world().get::<Node>(frame).is_some());
    }
}

#[test]
fn aa_confirmation_rechecks_points_before_sending_and_updates_without_reselecting() {
    let (mut app, receiver) = fixture(
        GameDialect::Titanium,
        vec![Capability::AlternateAdvancement],
    );
    receive(
        &mut app,
        vec![
            offered(),
            AaUpdate::Selections(Some(Vec::new())),
            AaUpdate::Points(Some(Points {
                aapoints: 2,
                aapoints_spent: 0,
                exp_aa: 0,
            })),
        ],
    );
    app.update();
    let row = one::<purchases::Row>(&mut app);
    click(&mut app, row);
    let train = one::<purchases::BuyButton>(&mut app);
    click(&mut app, train);
    assert!(app.world().resource::<Asked>().question().is_some());
    receive(
        &mut app,
        vec![AaUpdate::Points(Some(Points {
            aapoints: 0,
            aapoints_spent: 0,
            exp_aa: 0,
        }))],
    );
    app.world_mut().resource_mut::<Asked>().give(true);
    app.update();
    assert!(receiver.try_recv().is_err());
    assert!(app.world().get::<Greyed>(train).is_some());
    receive(
        &mut app,
        vec![AaUpdate::Points(Some(Points {
            aapoints: 2,
            aapoints_spent: 0,
            exp_aa: 0,
        }))],
    );
    app.update();
    assert!(app.world().get::<Greyed>(train).is_none());
}

#[test]
fn aa_one_ability_row_trains_the_next_rank_and_retains_its_selection_after_update() {
    let (mut app, receiver) = fixture(
        GameDialect::Titanium,
        vec![Capability::AlternateAdvancement],
    );
    let rank = |id, previous, number| {
        let mut definition = offered();
        if let AaUpdate::Definition {
            id: key,
            rank: Some(rank),
        } = &mut definition
        {
            *key = id;
            rank.id = id;
            rank.last_id = previous;
            rank.rank = number;
            rank.max_level = 15;
            rank.cost = number;
        }
        definition
    };
    receive(
        &mut app,
        vec![
            rank(11, -1, 1),
            rank(12, 11, 2),
            rank(13, 12, 3),
            AaUpdate::Selections(Some(vec![
                eq_client_core::alternate_advancement::Selection { id: 12, value: 2 },
            ])),
            AaUpdate::Points(Some(Points {
                aapoints: 7,
                aapoints_spent: 3,
                exp_aa: 0,
            })),
        ],
    );
    app.update();
    let row = one::<purchases::Row>(&mut app);
    assert!(words(&mut app, "2/15"));
    click(&mut app, row);
    let train = one::<purchases::BuyButton>(&mut app);
    click(&mut app, train);
    app.world_mut().resource_mut::<Asked>().give(true);
    app.update();
    assert!(matches!(
        receiver.try_recv(),
        Ok(ClientCommand::Advancement(Stamped {
            command: AdvancementCommand::Train { rank_id: 13 },
            ..
        }))
    ));
    click(&mut app, train);
    assert!(receiver.try_recv().is_err());
    assert!(words(&mut app, "2/15")); // Local submission predicts no rank.
    receive(
        &mut app,
        vec![
            rank(14, 13, 4),
            AaUpdate::Selections(Some(vec![
                eq_client_core::alternate_advancement::Selection { id: 13, value: 3 },
            ])),
            AaUpdate::Points(Some(Points {
                aapoints: 4,
                aapoints_spent: 6,
                exp_aa: 0,
            })),
        ],
    );
    app.update();
    let _ = one::<purchases::Row>(&mut app);
    assert!(words(&mut app, "3/15"));
    assert!(app.world().get::<Greyed>(train).is_none());
    click(&mut app, train);
    assert!(app.world().resource::<Asked>().question().is_some());
    app.world_mut().resource_mut::<Asked>().give(false);
    app.update();
    assert!(receiver.try_recv().is_err());
}

#[test]
fn aa_skin_keeps_the_fallback_after_an_incomplete_skin_and_respects_admission_availability() {
    let (mut app, _) = fixture(
        GameDialect::Titanium,
        vec![Capability::AlternateAdvancement],
    );
    app.update();
    assert!(app.world().resource::<Skinned>().has(AA));
    crate::windows::reset_skin_placements(app.world_mut());
    app.world_mut().resource_mut::<crate::skin::UiSkin>().0 = "incomplete".into();
    app.update();
    app.update();
    let frame = one::<purchases::Frame>(&mut app);
    assert_eq!(app.world().get::<Node>(frame).unwrap().width, px(390));
    assert!(!app.world().resource::<Skinned>().has(AA));
    let button = one::<purchases::BuyButton>(&mut app);
    assert!(app.world().get::<SkinButton>(button).is_none());
    for (generation, capabilities) in [
        (GameDialect::EqMac, vec![Capability::AlternateAdvancement]),
        (GameDialect::Rof2, vec![Capability::AlternateAdvancement]),
    ] {
        let (mut unavailable, _) = fixture(generation, capabilities);
        unavailable.update();
        assert_eq!(
            unavailable
                .world_mut()
                .query::<&purchases::Frame>()
                .iter(unavailable.world())
                .count(),
            0
        );
    }
    for mask in [None, Some(0)] {
        let (mut unavailable, _) = fixture(
            GameDialect::Titanium,
            vec![Capability::AlternateAdvancement],
        );
        let mut player = testing::player(10);
        player.titanium_profile_expansions = mask.map(eq_client_core::rules::Expansions);
        player.titanium_aa_game_master = Some(false);
        testing::admit(
            &mut unavailable.world_mut().resource_mut::<OnlineState>(),
            8,
            player,
        );
        unavailable.update();
        assert!(!unavailable.world().resource::<Shown>().is_open(AA));
        assert_eq!(
            unavailable
                .world_mut()
                .query::<&purchases::Frame>()
                .iter(unavailable.world())
                .count(),
            0
        );
    }
}

#[test]
fn aa_profile_opening_without_transaction_offers_stays_read_only_in_skin_and_fallback() {
    let (mut app, receiver) = fixture(GameDialect::Titanium, Vec::new());
    app.update();
    assert!(app.world().resource::<Shown>().displayed(AA));
    assert!(app.world().resource::<Skinned>().has(AA));
    for skin in ["custom", "incomplete"] {
        crate::windows::reset_skin_placements(app.world_mut());
        app.world_mut().resource_mut::<crate::skin::UiSkin>().0 = skin.into();
        app.update();
        app.update();
        assert_eq!(app.world().resource::<Skinned>().has(AA), skin == "custom");
        let button = one::<purchases::BuyButton>(&mut app);
        click(&mut app, button);
        assert_eq!(app.world().resource::<Asked>().question(), None);
        assert!(receiver.try_recv().is_err());
        assert!(!purchases::aa_available(
            app.world().resource::<OnlineState>().world()
        ));
    }
}

#[test]
#[ignore = "requires EQ_PROBE_INSTALL with the default and Velious Titanium skins"]
fn aa_skin_draws_the_installed_default_and_velious_frames() {
    let directory = std::path::PathBuf::from(std::env::var_os("EQ_PROBE_INSTALL").unwrap());
    for skin in ["default", "velious"] {
        let (mut app, _) = fixture(
            GameDialect::Titanium,
            vec![Capability::AlternateAdvancement],
        );
        app.world_mut()
            .resource_mut::<crate::ViewerSettings>()
            .0
            .eq_directory = Some(directory.clone());
        app.world_mut().resource_mut::<crate::skin::UiSkin>().0 = skin.into();
        app.update();
        assert!(app.world().resource::<Skinned>().has(AA), "{skin}");
        let lists = app
            .world_mut()
            .query::<&purchases::aa_skin::Rows>()
            .iter(app.world())
            .count();
        assert_eq!(lists, 11, "{skin}");
        let train = one::<purchases::BuyButton>(&mut app);
        assert!(app.world().get::<SkinButton>(train).is_some(), "{skin}");
        assert!(words(&mut app, "—"), "{skin}");
    }
}
