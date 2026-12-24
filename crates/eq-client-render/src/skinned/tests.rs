use crate::readouts::{fraction, gauge_text, raid_text, show, shown_now};
use eq_client_core::SpellbookCommand;
use eq_client_core::{CastAnswer, stamp::Admitted};

fn label_text(
    world: &eq_client_core::world::ClientWorld,
    estimate: Option<(u32, u32)>,
    load: Option<(u16, Option<u32>)>,
    kind: u32,
) -> String {
    crate::readouts::read_label(
        world,
        estimate,
        load.map(|(weight, capacity)| crate::speed::DisplayLoad {
            weight,
            capacity,
            forecasted: false,
        }),
        kind,
        &crate::spellbook::SpellNames::default(),
    )
}

#[test]
fn titanium_memorization_gauge_shows_shared_remaining_points_until_submission() {
    use crate::{
        hud::action_bar::{ActionRequests, BookChange, BookRequest},
        online::{OnlineState, testing},
        outbox::Outbox,
    };
    use eq_client_core::{
        BookActionStatus, ClientCommand, GameDialect, MemorizationProgress, WorldEvent,
    };
    for (dialect, expected) in [(GameDialect::Titanium, 0.75), (GameDialect::EqMac, 0.25)] {
        let mut online = OnlineState::new(true);
        testing::generation(&mut online, dialect);
        testing::admit(&mut online, 1, testing::player(7));
        let (sender, _sent) = std::sync::mpsc::sync_channel(4);
        let outbox = Outbox::new(Some(sender));
        let receipt = outbox
            .post_book_edit(online.world(), |stamp| {
                ClientCommand::Spellbook(stamp.on(SpellbookCommand::Memorize {
                    gem: 1,
                    spell_id: 202,
                    preparation: Some(eq_client_core::MemorizationInputs::default()),
                }))
            })
            .unwrap();
        testing::book_news(
            &mut online,
            &outbox,
            WorldEvent::BookAction(BookActionStatus::Preparing),
        );
        testing::news(
            &mut online,
            [WorldEvent::CastAnswer(Admitted {
                session_id: 1,
                event: CastAnswer::Memorization {
                    progress: Some(MemorizationProgress {
                        gem: 1,
                        spell_id: 202,
                        remaining: 69,
                        approximate: false,
                    }),
                },
            })],
        );
        let requests = ActionRequests {
            book: Some(BookRequest {
                since: std::time::Instant::now()
                    .checked_sub(std::time::Duration::from_secs(30))
                    .unwrap(),
                label: "Memorizing Courage into gem 2".into(),
                change: BookChange::Memorize,
                spell: 202,
                receipt,
                began: false,
            }),
        };
        assert!(
            (crate::readouts::filled(
                online.world(),
                (None, &requests),
                9,
                std::time::Instant::now()
            ) - expected)
                .abs()
                < f32::EPSILON
        );
        testing::book_news(
            &mut online,
            &outbox,
            WorldEvent::BookAction(BookActionStatus::AwaitingReply),
        );
        let submitted = if dialect == GameDialect::Titanium {
            0.0
        } else {
            1.0
        };
        assert!(
            (crate::readouts::filled(
                online.world(),
                (None, &requests),
                9,
                std::time::Instant::now()
            ) - submitted)
                .abs()
                < f32::EPSILON
        );
        assert_eq!(online.world().player().unwrap().memorized_spells[1], None);
    }
}
use super::*;

/// Whether a window leaves this piece of its skin out.
fn augment_section(owner: WindowId, name: &str, element: &Element) -> bool {
    crate::window_skins::owner(owner)
        .skin
        .leaves_out_piece(name, element)
}

/// What the skin's button is in this window, in the words its window gave
/// it; a button the window leaves out is `LeftOut`.
fn does(id: &str, owner: WindowId) -> String {
    bound(id, crate::window_skins::owner(owner))
        .map_or_else(|| said("LeftOut"), |bound| bound.what().to_owned())
}

/// What the skin's label is in this window, in the words its window gave
/// it; None for one the window does not name.
fn window_label(owner: WindowId, name: &str) -> Option<String> {
    crate::window_skins::owner(owner)
        .skin
        .label(name, owner)
        .map(|label| format!("{label:?}"))
}

/// The words of a button that is this.
fn said(what: impl std::fmt::Debug) -> String {
    format!("{what:?}")
}

#[test]
fn skinned_hp_fill_uses_the_signed_purple_scale_and_restores_the_skin_tint() {
    let assert_width = |app: &App, entity: Entity, expected: f32| {
        let width = app.world().get::<Node>(entity).unwrap().width;
        let Val::Percent(actual) = width else {
            panic!("expected a percentage width, got {width:?}");
        };
        // Ratio -> f32 -> percentage can round by an ULP (0.6 ->
        // 60.000004). Stay far below the gauge's 0.1 percentage-point step.
        assert!((actual - expected).abs() < 0.0001, "{actual} != {expected}");
    };
    let mut app = crate::testing::app();
    let mut online = OnlineState::new(true);
    testing::admit(&mut online, 1, testing::player(7));
    testing::news(
        &mut online,
        [
            WorldEvent::Inventory(eq_client_core::inventory::InventoryUpdate::Snapshot(
                Vec::new(),
            )),
            WorldEvent::HitPoints {
                spawn_id: 7,
                current: -5,
                maximum: 100,
                items: eq_client_core::ItemHitPoints::LeftOut,
            },
        ],
    );
    app.insert_resource(online).add_systems(Update, show);
    let normal = Color::srgb_u8(20, 40, 60);
    let image = app
        .world_mut()
        .spawn((HpFillTint(1, normal), ImageNode::default()))
        .id();
    let fill = app
        .world_mut()
        .spawn((Shows::Fill(1), Node::default()))
        .id();
    let lines_tint = Color::srgb_u8(80, 60, 40);
    let lines_image = app
        .world_mut()
        .spawn((LinesFillTint(1, lines_tint), ImageNode::default()))
        .id();
    let lines = app
        .world_mut()
        .spawn((Shows::LinesFill(1), Node::default()))
        .id();
    app.update();
    assert_width(&app, fill, 60.0);
    assert_eq!(
        app.world().get::<ImageNode>(image).unwrap().color,
        Color::srgb_u8(128, 0, 128)
    );
    assert_width(&app, lines, 99.5);
    assert_eq!(
        app.world().get::<ImageNode>(lines_image).unwrap().color,
        Color::srgb_u8(192, 192, 192)
    );
    testing::news(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        [WorldEvent::HitPoints {
            spawn_id: 7,
            current: 25,
            maximum: 100,
            items: eq_client_core::ItemHitPoints::LeftOut,
        }],
    );
    app.update();
    assert_width(&app, fill, 25.0);
    assert_eq!(app.world().get::<ImageNode>(image).unwrap().color, normal);
    assert_width(&app, lines, 24.5);
    assert_eq!(
        app.world().get::<ImageNode>(lines_image).unwrap().color,
        lines_tint
    );
}

/// A group member in another zone has a full bar in dark red, and an empty
/// place in the group draws nothing of its gauge.
#[test]
fn a_group_gauge_shows_a_member_in_another_zone_and_hides_an_empty_place() {
    use eq_client_assets::sidl::GaugeLook;
    use eq_client_core::group::GroupUpdate;
    let mut app = crate::testing::app();
    let mut online = OnlineState::new(true);
    testing::admit(&mut online, 1, testing::player(7));
    testing::news(
        &mut online,
        [WorldEvent::Group(GroupUpdate::Members {
            leader: "Other".into(),
            members: vec!["Other".into()],
        })],
    );
    app.insert_resource(online).add_systems(Update, show);
    let look = GaugeLook {
        fill: Some(gauge_piece(60, 8)),
        ..GaugeLook::default()
    };
    let gauges = [11, 12].map(|kind| Gauge {
        eq_type: Some(kind),
        ..test_gauge(look.clone(), 0.0, 0.0)
    });
    draw_gauges(&mut app, WindowId::Group, gauges.into());
    let tinted = app
        .world_mut()
        .spawn((HpFillTint(11, Color::WHITE), ImageNode::default()))
        .id();
    app.update();
    let world = app.world_mut();
    let shown: Vec<_> = world
        .query::<(&Shows, &Visibility)>()
        .iter(world)
        .filter(|(shows, _)| matches!(shows, Shows::Gauge(_)))
        .map(|(_, visibility)| *visibility)
        .collect();
    assert_eq!(shown, [Visibility::Inherited, Visibility::Hidden]);
    let widths: Vec<_> = world
        .query::<(&Shows, &Node)>()
        .iter(world)
        .filter(|(shows, _)| **shows == Shows::Fill(11))
        .map(|(_, node)| node.width)
        .collect();
    assert_eq!(widths, [percent(100)]);
    assert_eq!(
        world.get::<ImageNode>(tinted).unwrap().color,
        Color::srgb_u8(128, 0, 0)
    );
}

/// The player window and the group window each hide their own pets' bars, by
/// their own option or without a pet; the pet's own window shows its gauge
/// whatever they do.
#[test]
fn a_window_hides_its_own_pet_bars_and_no_others() {
    use eq_client_core::{group::GroupUpdate, options::Toggle};
    let mut app = crate::testing::app();
    let mut online = OnlineState::new(true);
    testing::admit(&mut online, 1, testing::player(7));
    let mut friend = testing::pet(9, 7);
    friend.name = "Friend".into();
    friend.kind = eq_client_core::SpawnKind::Player;
    friend.pet_owner = None;
    testing::spawn_entry(&mut online, 9, friend);
    testing::news(
        &mut online,
        [WorldEvent::Group(GroupUpdate::Members {
            leader: "Friend".into(),
            members: vec!["Friend".into()],
        })],
    );
    app.insert_resource(online).add_systems(Update, show);
    let mut drawn = Vec::new();
    for (window, kind) in [
        (WindowId::Player, 16),
        (WindowId::Group, 17),
        (WindowId::PetInfo, 16),
    ] {
        let bar = Gauge {
            eq_type: Some(kind),
            ..test_gauge(eq_client_assets::sidl::GaugeLook::default(), 0.0, 0.0)
        };
        draw_gauges(&mut app, window, vec![bar]);
        let world = app.world_mut();
        let root = world
            .query::<(Entity, &Shows)>()
            .iter(world)
            .find(|(entity, shows)| {
                matches!(shows, Shows::Gauge(_) | Shows::PetBar(..)) && !drawn.contains(entity)
            })
            .unwrap()
            .0;
        drawn.push(root);
    }
    let shown = |app: &mut App| {
        app.update();
        drawn
            .iter()
            .map(|root| *app.world().get::<Visibility>(*root).unwrap() == Visibility::Inherited)
            .collect::<Vec<_>>()
    };
    assert_eq!(shown(&mut app), [false, false, true]);
    let mut online = app.world_mut().resource_mut::<OnlineState>();
    testing::spawn_entry(&mut online, 8, testing::pet(8, 7));
    testing::spawn_entry(&mut online, 10, testing::pet(10, 9));
    for (own, members) in [(true, true), (false, true), (true, false), (false, false)] {
        let mut options = app
            .world_mut()
            .resource_mut::<crate::options::OptionsState>();
        options.options.set(Toggle::PlayerPetBars, own);
        options.options.set(Toggle::GroupPetBars, members);
        assert_eq!(shown(&mut app), [own, members, true]);
    }
}

#[test]
fn skinned_titanium_hp_labels_are_independent_of_the_negative_reserve_fill() {
    let mut app = crate::testing::app();
    let mut online = OnlineState::new(true);
    testing::admit(&mut online, 1, testing::player(7));
    testing::news(
        &mut online,
        [WorldEvent::Inventory(
            eq_client_core::inventory::InventoryUpdate::Snapshot(Vec::new()),
        )],
    );
    app.insert_resource(online).add_systems(Update, show);
    let current_text = app
        .world_mut()
        .spawn((Shows::Label(17), Text::default()))
        .id();
    let percent_text = app
        .world_mut()
        .spawn((Shows::Label(19), Text::default()))
        .id();
    let fill = app
        .world_mut()
        .spawn((Shows::Fill(1), Node::default()))
        .id();
    let normal = Color::srgb_u8(20, 40, 60);
    let image = app
        .world_mut()
        .spawn((HpFillTint(1, normal), ImageNode::default()))
        .id();
    for (current, width, percentage) in [
        (-1, 67.0, "0"),
        (-2, 24.0, "0"),
        (0, 0.0, "0"),
        (12, 52.1, "52"),
    ] {
        testing::news(
            &mut app.world_mut().resource_mut::<OnlineState>(),
            [WorldEvent::HitPoints {
                spawn_id: 7,
                current,
                maximum: 23,
                items: eq_client_core::ItemHitPoints::LeftOut,
            }],
        );
        app.update();
        assert_eq!(
            app.world().get::<Text>(current_text).unwrap().0,
            current.to_string()
        );
        assert_eq!(app.world().get::<Text>(percent_text).unwrap().0, percentage);
        let Val::Percent(actual) = app.world().get::<Node>(fill).unwrap().width else {
            panic!("expected a percentage width");
        };
        assert!((actual - width).abs() < 0.0001, "{current}: {actual}");
        let wanted = if current < 0 {
            Color::srgb_u8(128, 0, 128)
        } else {
            normal
        };
        assert_eq!(app.world().get::<ImageNode>(image).unwrap().color, wanted);
    }
}

#[test]
fn a_title_bar_shows_the_title_the_skin_gives_its_window() {
    let middle = Piece {
        texture: "title.tga".into(),
        x: 0,
        y: 0,
        width: 8,
        height: 14,
    };
    let screen = |titlebar: bool, title: Option<&str>| Screen {
        sizable: eq_client_assets::sidl::Sizable::Omitted,
        name: "Window".into(),
        title: title.map(str::to_owned),
        title_color: None,
        font: Some(3),
        area: Area {
            x: 0.0,
            y: 0.0,
            width: 120.0,
            height: 60.0,
        },
        template: Some(eq_client_assets::sidl::WindowTemplate {
            title: [None, Some(middle.clone()), None],
            ..default()
        }),
        title_bar: titlebar.then_some(eq_client_assets::sidl::TitleBar::default()),
        border: false,
        tooltip: None,
        pieces: Vec::new(),
        tab_frame: None,
        transparent: false,
    };
    // The words drawn in a window from this screen.
    let words = |screen: Screen| {
        let mut app = App::new();
        app.init_resource::<crate::sheets::Sheets>()
            .init_resource::<Assets<Image>>()
            .init_resource::<super::super::skin::UiSkin>()
            .insert_resource(crate::ViewerSettings(crate::ViewerConfig::default()))
            .add_systems(
                Update,
                move |mut commands: Commands, mut art: crate::sheets::Art| {
                    let context = Context {
                        owner: crate::window_skins::owner(WindowId::ActionsWindow),
                        depth: 0,
                        tab_frame: None,
                    };
                    commands.spawn(Node::default()).with_children(|window| {
                        draw(window, &screen, &mut art, &context);
                    });
                },
            );
        app.update();
        let mut texts = app.world_mut().query::<&Text>();
        texts
            .iter(app.world())
            .map(|text| text.0.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(words(screen(true, Some("Sample"))), ["Sample"]);
    // Without a title bar, or words for it, there is no title.
    assert_eq!(words(screen(false, Some("Sample"))), Vec::<String>::new());
    assert_eq!(words(screen(true, None)), Vec::<String>::new());
    // A window the skin sizes to nothing shows nothing.
    let hidden = Screen {
        area: Area {
            x: 0.0,
            y: 0.0,
            width: 0.0,
            height: 0.0,
        },
        ..screen(true, Some("Sample"))
    };
    assert_eq!(words(hidden), Vec::<String>::new());
}

#[test]
fn an_unplaced_window_opens_where_the_skin_puts_it_unless_it_says_otherwise() {
    let screen = Screen {
        sizable: eq_client_assets::sidl::Sizable::Omitted,
        name: "Window".into(),
        title: None,
        title_color: None,
        font: None,
        area: Area {
            x: 120.0,
            y: 80.0,
            width: 200.0,
            height: 150.0,
        },
        template: None,
        title_bar: None,
        border: false,
        tooltip: None,
        pieces: Vec::new(),
        tab_frame: None,
        transparent: false,
    };
    let skin = (px(120.0), px(80.0));
    let at = |id, placed| {
        let mut node = super::super::windows::placed(id, Node::default());
        reshape(
            &mut node,
            &screen,
            placed,
            (crate::window_skins::owner(id), None),
        );
        (node.left, node.top)
    };
    // Pop-ups open at the skin's place as the HUD does.
    for id in [
        WindowId::Give,
        WindowId::Loot,
        WindowId::Merchant,
        WindowId::Inventory,
        WindowId::Player,
    ] {
        assert_eq!(at(id, false), skin, "{id:?}");
    }
    // A window the player or the UI file placed stays there.
    assert_ne!(at(WindowId::Give, true), skin);
    // A bag keeps its own place until the official client's is known.
    assert_ne!(at(WindowId::Bag(22), false), skin);
    // The client's arrangement, for a panel it places, comes before the
    // skin's place, and a placed window stays where it was put.
    let arranged = |placed| {
        let mut node = Node::default();
        let place = super::super::windows::Placement::TopRight(0.0, 0.0);
        reshape(
            &mut node,
            &screen,
            placed,
            (crate::window_skins::owner(WindowId::Effects), Some(place)),
        );
        (node.left, node.right, node.top)
    };
    assert_eq!(arranged(false), (Val::Auto, px(0.0), px(0.0)));
    assert_eq!(arranged(true), (Val::Auto, Val::Auto, Val::Auto));
}

#[test]
fn the_status_panel_moves_clear_of_the_skins_hud() {
    let mut app = App::new();
    app.init_resource::<Skinned>()
        .init_resource::<crate::options::OptionsState>()
        .add_systems(Update, place_own);
    let opens = super::super::windows::placed(WindowId::Status, Node::default());
    let status = app
        .world_mut()
        .spawn((
            WindowId::Status,
            opens.clone(),
            crate::windows::Frame::default(),
        ))
        .id();
    app.update();
    // The client's own HUD keeps it where the registry opens it.
    assert_eq!(app.world().get::<Node>(status), Some(&opens));
    app.insert_resource(Skinned::of(&[WindowId::Player]));
    app.update();
    let node = app.world().get::<Node>(status).unwrap();
    assert_eq!(
        (node.left, node.top, node.right, node.bottom),
        (Val::Auto, Val::Auto, px(64.0), px(0.0))
    );
}

#[test]
fn the_hot_button_windows_buttons_hold_the_action_bars_slots() {
    assert_eq!(
        does("HB_Button1", WindowId::Actions),
        said(("HotButton", 0))
    );
    assert_eq!(
        does("HB_Button10", WindowId::Actions),
        said(("HotButton", 9))
    );
    assert_eq!(
        does("HB_PageLeftButton", WindowId::Actions),
        said(("HotbarPage", false))
    );
    assert_eq!(
        does("HB_PageRightButton", WindowId::Actions),
        said(("HotbarPage", true))
    );
    for id in ["HB_Button11", "HB_Button0"] {
        assert_eq!(does(id, WindowId::Actions), said("Nothing"), "{id}");
    }
}

#[test]
fn the_actions_windows_buttons_run_what_their_hotbuttons_run_and_a_hold_picks_them_up() {
    use eq_client_assets::sidl::{Button, ButtonLook, Element};
    let kinds = [
        ("ACP_MeleeAttackButton", Binding::Attack),
        ("ACP_RangeAttackButton", Binding::RangedAttack),
        ("AMP_SitButton", Binding::Sit),
        ("AMP_StandButton", Binding::Stand),
        ("AMP_CampButton", Binding::Camp),
    ];
    let button = |id: &str| {
        let area = Area {
            x: 0.0,
            y: 0.0,
            width: 20.0,
            height: 20.0,
        };
        Element::Button(Button {
            id: Some(id.into()),
            area,
            placed: true,
            anchors: None,
            look: ButtonLook::default(),
            checkbox: false,
            text: None,
            text_color: None,
            font: None,
            decal: None,
            decal_area: None,
            decal_grid: None,
            tooltip: None,
        })
    };
    let screen = Screen {
        sizable: eq_client_assets::sidl::Sizable::Omitted,
        name: "ActionsWindow".into(),
        title: None,
        title_color: None,
        font: None,
        area: Area {
            x: 0.0,
            y: 0.0,
            width: 140.0,
            height: 30.0,
        },
        template: None,
        title_bar: None,
        border: false,
        tooltip: None,
        pieces: kinds
            .iter()
            .map(|(id, _)| ((*id).to_owned(), button(id)))
            .collect(),
        tab_frame: None,
        transparent: false,
    };
    let mut app = App::new();
    app.init_resource::<crate::sheets::Sheets>()
        .init_resource::<Assets<Image>>()
        .init_resource::<super::super::skin::UiSkin>()
        .insert_resource(crate::ViewerSettings(crate::ViewerConfig::default()))
        .add_systems(
            Update,
            move |mut commands: Commands, mut art: crate::sheets::Art| {
                let context = Context {
                    owner: crate::window_skins::owner(WindowId::ActionsWindow),
                    depth: 0,
                    tab_frame: None,
                };
                commands.spawn(Node::default()).with_children(|window| {
                    draw(window, &screen, &mut art, &context);
                });
            },
        );
    app.update();
    let mut controls = app.world_mut().query::<(
        &crate::hud::hotbar::Pickable,
        &crate::outbox::Needs,
        Option<&SlashButton>,
        Has<AttackButton>,
    )>();
    let mut drawn = Vec::new();
    for (pickable, needs, slash, attack) in controls.iter(app.world()) {
        let crate::hud::hotbar::Source::Fixed(binding) = pickable.0 else {
            panic!("{pickable:?}");
        };
        // Each runs what its hotbutton runs, and is veiled as it is.
        assert_eq!(
            *needs,
            crate::hud::hotbar::need(Some(binding)),
            "{binding:?}"
        );
        assert_eq!(
            slash.map(|slash| slash.0),
            crate::hud::hotbar::command(binding)
        );
        assert_eq!(attack, binding == Binding::Attack, "{binding:?}");
        drawn.push(format!("{binding:?}"));
    }
    let mut wanted: Vec<_> = kinds.iter().map(|(_, b)| format!("{b:?}")).collect();
    drawn.sort();
    wanted.sort();
    assert_eq!(drawn, wanted);
}

#[test]
fn a_hot_buttons_pictures_fill_where_the_skin_puts_its_decal() {
    use eq_client_assets::sidl::{Button, ButtonLook, Element};
    // As the stock skins' HB_Button1: 40 by 40, its decal the same.
    let whole = Area {
        x: 0.0,
        y: 0.0,
        width: 40.0,
        height: 40.0,
    };
    let screen = Screen {
        sizable: eq_client_assets::sidl::Sizable::Omitted,
        name: "HotButtonWnd".into(),
        title: None,
        title_color: None,
        font: None,
        area: whole,
        template: None,
        title_bar: None,
        border: false,
        tooltip: None,
        pieces: vec![(
            "slot".into(),
            Element::Button(Button {
                id: Some("HB_Button1".into()),
                area: whole,
                placed: true,
                anchors: None,
                look: ButtonLook::default(),
                checkbox: false,
                text: None,
                text_color: None,
                font: None,
                decal: None,
                decal_area: Some(whole),
                decal_grid: None,
                tooltip: None,
            }),
        )],
        tab_frame: None,
        transparent: false,
    };
    let mut app = App::new();
    app.init_resource::<crate::sheets::Sheets>()
        .init_resource::<Assets<Image>>()
        .init_resource::<super::super::skin::UiSkin>()
        .insert_resource(crate::ViewerSettings(crate::ViewerConfig::default()))
        .add_systems(
            Update,
            move |mut commands: Commands, mut art: crate::sheets::Art| {
                let context = Context {
                    owner: crate::window_skins::owner(WindowId::Actions),
                    depth: 0,
                    tab_frame: None,
                };
                commands.spawn(Node::default()).with_children(|window| {
                    draw(window, &screen, &mut art, &context);
                });
            },
        );
    app.update();
    // The spell's icon and the item's picture, each the decal's size at
    // its place.
    let mut pictures = app
        .world_mut()
        .query_filtered::<&Node, (With<ImageNode>, With<bevy::ui::FocusPolicy>)>();
    let placed: Vec<_> = pictures
        .iter(app.world())
        .filter(|node| node.position_type == PositionType::Absolute)
        .map(|node| (node.left, node.top, node.width, node.height))
        .collect();
    assert_eq!(placed, [(px(0), px(0), px(40), px(40)); 2]);
}

#[test]
fn a_bags_icon_sits_where_the_skin_puts_its_decal_over_its_normal_piece() {
    use eq_client_assets::sidl::{Button, ButtonLook, Element, Piece};
    // As the stock skins' Container_Icon: a recessed box with the item
    // icons' grid as its decal, which the skin reader leaves unset.
    let area = Area {
        x: 26.0,
        y: 38.0,
        width: 40.0,
        height: 40.0,
    };
    let decal = Area {
        x: 2.0,
        y: 3.0,
        width: 36.0,
        height: 34.0,
    };
    let screen = Screen {
        sizable: eq_client_assets::sidl::Sizable::Omitted,
        name: "ContainerWindow".into(),
        title: None,
        title_color: None,
        font: None,
        area,
        template: None,
        title_bar: None,
        border: false,
        tooltip: None,
        pieces: vec![(
            "icon".into(),
            Element::Button(Button {
                id: Some("Container_Icon".into()),
                area,
                placed: true,
                anchors: None,
                look: ButtonLook {
                    normal: Some(Piece {
                        texture: "box.tga".into(),
                        x: 0,
                        y: 0,
                        width: 40,
                        height: 40,
                    }),
                    ..ButtonLook::default()
                },
                checkbox: false,
                text: None,
                text_color: None,
                font: None,
                decal: None,
                decal_area: Some(decal),
                decal_grid: None,
                tooltip: None,
            }),
        )],
        tab_frame: None,
        transparent: false,
    };
    let mut app = App::new();
    app.init_resource::<crate::sheets::Sheets>()
        .init_resource::<Assets<Image>>()
        .init_resource::<super::super::skin::UiSkin>()
        .insert_resource(crate::ViewerSettings(crate::ViewerConfig::default()))
        .add_systems(
            Update,
            move |mut commands: Commands, mut art: crate::sheets::Art| {
                let context = Context {
                    owner: crate::window_skins::owner(WindowId::Bag(23)),
                    depth: 0,
                    tab_frame: None,
                };
                commands.spawn(Node::default()).with_children(|window| {
                    draw(window, &screen, &mut art, &context);
                });
            },
        );
    app.update();
    // One picture for the bag, at the decal's place and size; nothing
    // else is drawn over the button's Normal piece (unread here, as the
    // test has no installation).
    let mut pictures = app
        .world_mut()
        .query::<(&Node, &ImageNode, Option<&items::BagPart>)>();
    let inner: Vec<_> = pictures
        .iter(app.world())
        .map(|(node, _, part)| {
            (
                matches!(
                    part,
                    Some(items::BagPart::Icon(
                        eq_client_core::inventory::InventorySlot(23)
                    ))
                ),
                (node.left, node.top, node.width, node.height),
            )
        })
        .collect();
    assert_eq!(inner, [(true, (px(2), px(3), px(36), px(34)))]);
}

#[test]
fn no_window_draws_a_grid_decals_sheet_or_a_do_nothing_buttons_sample_text() {
    use eq_client_assets::sidl::{Element, Library};
    // Hand-written: one grid of icons, named as each button's decal, as
    // the installed client's skins name theirs (checklist 6.464).
    let animations = r#"<XML>
            <Ui2DAnimation item="Icons"><Grid>true</Grid><Vertical>true</Vertical>
                <CellHeight>40</CellHeight><CellWidth>40</CellWidth>
                <Frames><Texture>icons.tga</Texture><Location><X>0</X><Y>0</Y></Location>
                    <Size><CX>256</CX><CY>256</CY></Size></Frames>
            </Ui2DAnimation></XML>"#;
    let library = Library::parse(animations, "<XML/>").unwrap();
    let cases = [
        (WindowId::Effects, "Buff0"),
        (WindowId::PetInfo, "PetBuff0"),
        (WindowId::Item, "IconButton"),
        (WindowId::Merchant, "MW_SelectedItem"),
        (WindowId::Spellbook, "SBW_Spell0"),
        (WindowId::Bag(23), "Container_Icon"),
        // A button that does nothing yet keeps its sample words hidden.
        (WindowId::Bag(23), "Container_Sample"),
    ];
    assert_eq!(does("Container_Sample", WindowId::Bag(23)), said("Nothing"));
    for (id, screen_id) in cases {
        let window = format!(
            r#"<XML><Button item="B"><ScreenID>{screen_id}</ScreenID>
                    <Location><X>0</X><Y>0</Y></Location><Size><CX>40</CX><CY>40</CY></Size>
                    <Text>Sample</Text>
                    <ButtonDrawTemplate><NormalDecal>Icons</NormalDecal></ButtonDrawTemplate>
                    <DecalOffset><X>0</X><Y>0</Y></DecalOffset>
                    <DecalSize><CX>40</CX><CY>40</CY></DecalSize></Button>
                    <Screen item="W"><Pieces>B</Pieces></Screen></XML>"#
        );
        let screen = library.screen(&window, "W").unwrap();
        let Element::Button(button) = &screen.pieces[0].1 else {
            panic!("a button")
        };
        assert_eq!(button.decal_grid.as_deref(), Some("Icons"), "{screen_id}");
        let mut app = App::new();
        app.init_resource::<crate::sheets::Sheets>()
            .init_resource::<Assets<Image>>()
            .init_resource::<super::super::skin::UiSkin>()
            .insert_resource(crate::ViewerSettings(crate::ViewerConfig {
                eq_directory: Some("synthetic-no-files".into()),
                ..crate::ViewerConfig::default()
            }));
        let sheet = crate::sheets::testing::sheet(
            &mut app,
            "icons.tga",
            image::RgbaImage::from_pixel(256, 256, image::Rgba([9, 9, 9, 255])),
        );
        app.add_systems(
            Update,
            move |mut commands: Commands, mut art: crate::sheets::Art| {
                let context = Context {
                    owner: crate::window_skins::owner(id),
                    depth: 0,
                    tab_frame: None,
                };
                commands.spawn(Node::default()).with_children(|window| {
                    draw(window, &screen, &mut art, &context);
                });
            },
        );
        app.update();
        let mut images = app.world_mut().query::<&ImageNode>();
        assert!(
            images.iter(app.world()).all(|image| image.image != sheet),
            "{screen_id} drew the grid's sheet"
        );
        let mut texts = app.world_mut().query::<&Text>();
        assert!(
            screen_id != "Container_Sample"
                || texts.iter(app.world()).all(|text| text.0 != "Sample"),
            "{screen_id} showed its sample words"
        );
    }
}

#[test]
fn a_button_the_client_does_not_have_yet_says_so_on_hover() {
    use crate::outbox::Needs;
    use eq_client_assets::sidl::{Button, ButtonLook, Element};
    let button = |id: &str, x| {
        Element::Button(Button {
            id: Some(id.into()),
            area: Area {
                x,
                y: 0.0,
                width: 20.0,
                height: 20.0,
            },
            placed: true,
            anchors: None,
            look: ButtonLook::default(),
            checkbox: false,
            text: None,
            text_color: None,
            font: None,
            decal: None,
            decal_area: None,
            decal_grid: None,
            tooltip: Some("Sample".into()),
        })
    };
    let screen = Screen {
        sizable: eq_client_assets::sidl::Sizable::Omitted,
        name: "HotButtonWnd".into(),
        title: None,
        title_color: None,
        font: None,
        area: Area {
            x: 0.0,
            y: 0.0,
            width: 60.0,
            height: 30.0,
        },
        template: None,
        title_bar: None,
        border: false,
        tooltip: None,
        pieces: vec![
            ("page".into(), button("HB_FileButton", 0.0)),
            ("slot".into(), button("HB_Button1", 20.0)),
        ],
        tab_frame: None,
        transparent: false,
    };
    let mut app = App::new();
    app.init_resource::<crate::sheets::Sheets>()
        .init_resource::<Assets<Image>>()
        .init_resource::<super::super::skin::UiSkin>()
        .insert_resource(crate::ViewerSettings(crate::ViewerConfig::default()))
        .add_systems(
            Update,
            move |mut commands: Commands, mut art: crate::sheets::Art| {
                let context = Context {
                    owner: crate::window_skins::owner(WindowId::Actions),
                    depth: 0,
                    tab_frame: None,
                };
                commands.spawn(Node::default()).with_children(|window| {
                    draw(window, &screen, &mut art, &context);
                });
            },
        );
    app.update();
    let mut controls = app.world_mut().query::<(
        &Needs,
        Has<Interaction>,
        Has<crate::tooltip::Tooltip>,
        Has<crate::controls_base::Button>,
    )>();
    let drawn: Vec<_> = controls
        .iter(app.world())
        .map(|(needs, hovers, tooltip, button)| (*needs, hovers, tooltip, button))
        .collect();
    // The file button the client lacks gives its reason on hover in
    // place of the skin's tooltip, and is a button, which keeps a press
    // from dragging its window; the slot beside it works and keeps its
    // own tooltip.
    assert_eq!(drawn.len(), 2);
    assert!(drawn.contains(&(Needs::Missing, true, false, true)));
    assert!(drawn.contains(&(Needs::Nothing, true, true, true)));
    // Each keeps what the skin's file calls it, as a script names it.
    let mut skins = app.world_mut().query::<&SkinId>();
    let mut names: Vec<_> = skins
        .iter(app.world())
        .map(|skin| (skin.window, skin.id.clone()))
        .collect();
    names.sort();
    assert_eq!(
        names,
        [
            (WindowId::Actions, "HB_Button1".to_owned()),
            (WindowId::Actions, "HB_FileButton".to_owned()),
        ]
    );
}

#[test]
fn a_containers_augment_section_is_not_drawn() {
    use eq_client_assets::sidl::{Button, ButtonLook, Element};
    let button = |id: &str, x| {
        Element::Button(Button {
            id: Some(id.into()),
            area: Area {
                x,
                y: 0.0,
                width: 20.0,
                height: 20.0,
            },
            placed: true,
            anchors: None,
            look: ButtonLook::default(),
            checkbox: false,
            text: None,
            text_color: None,
            font: None,
            decal: None,
            decal_area: None,
            decal_grid: None,
            tooltip: None,
        })
    };
    let screen = Screen {
        sizable: eq_client_assets::sidl::Sizable::Omitted,
        name: "Container".into(),
        title: None,
        title_color: None,
        font: None,
        area: Area {
            x: 0.0,
            y: 0.0,
            width: 60.0,
            height: 30.0,
        },
        template: None,
        title_bar: None,
        border: false,
        tooltip: None,
        pieces: vec![
            ("combine".into(), button("Container_Combine", 0.0)),
            ("insert".into(), button("InsertButton", 20.0)),
            ("delete".into(), button("DeleteButton", 40.0)),
        ],
        tab_frame: None,
        transparent: false,
    };
    let mut app = App::new();
    app.init_resource::<crate::sheets::Sheets>()
        .init_resource::<Assets<Image>>()
        .init_resource::<super::super::skin::UiSkin>()
        .insert_resource(crate::ViewerSettings(crate::ViewerConfig::default()))
        .add_systems(
            Update,
            move |mut commands: Commands, mut art: crate::sheets::Art| {
                for id in [
                    WindowId::Bag(23),
                    WindowId::WorldContainer,
                    WindowId::Actions,
                ] {
                    let context = Context {
                        owner: crate::window_skins::owner(id),
                        depth: 0,
                        tab_frame: None,
                    };
                    commands.spawn(Node::default()).with_children(|window| {
                        draw(window, &screen, &mut art, &context);
                    });
                }
            },
        );
    app.update();
    let mut skins = app.world_mut().query::<&SkinId>();
    let mut names: Vec<_> = skins
        .iter(app.world())
        .map(|skin| (skin.window, skin.id.clone()))
        .collect();
    names.sort();
    // A bag and a world container keep Combine and draw no augment
    // button; another window with buttons of those names draws them.
    assert_eq!(
        names,
        [
            (WindowId::Actions, "Container_Combine".to_owned()),
            (WindowId::Actions, "DeleteButton".to_owned()),
            (WindowId::Actions, "InsertButton".to_owned()),
            (WindowId::Bag(23), "Container_Combine".to_owned()),
            (WindowId::WorldContainer, "Container_Combine".to_owned()),
        ]
    );
}

#[test]
fn a_containers_augment_labels_go_with_its_buttons() {
    let label = Element::Label(eq_client_assets::sidl::Label {
        id: None,
        client_value: None,
        area: Area {
            x: 0.0,
            y: 0.0,
            width: 1.0,
            height: 1.0,
        },
        anchors: None,
        eq_type: None,
        text: String::new(),
        color: None,
        align: eq_client_assets::sidl::Align::Left,
        font: None,
        wraps: false,
    });
    assert!(augment_section(
        WindowId::Bag(23),
        "AugmentInfoLabel",
        &label
    ));
    assert!(augment_section(
        WindowId::WorldContainer,
        "Augment_Label",
        &label
    ));
    assert!(!augment_section(
        WindowId::Bag(23),
        "Container_Label",
        &label
    ));
    assert!(!augment_section(
        WindowId::Merchant,
        "Augment_Label",
        &label
    ));
}

/// An Options window with a checkbox the client keeps nothing for, one it
/// keeps, and the key list with its scrollbar.
fn options_fixture() -> Screen {
    use eq_client_assets::sidl::{Button, ButtonLook, Column, Element, Listbox, ScrollbarLook};
    let checkbox = |id: &str, x| {
        Element::Button(Button {
            id: Some(id.into()),
            area: Area {
                x,
                y: 0.0,
                width: 20.0,
                height: 20.0,
            },
            placed: true,
            anchors: None,
            look: ButtonLook::default(),
            checkbox: true,
            text: None,
            text_color: None,
            font: None,
            decal: None,
            decal_area: None,
            decal_grid: None,
            tooltip: None,
        })
    };
    let keys = Element::Listbox(Listbox {
        id: Some("OKP_KeyboardAssignmentList".into()),
        area: Some(Area {
            x: 0.0,
            y: 30.0,
            width: 200.0,
            height: 100.0,
        }),
        anchors: None,
        template: None,
        columns: vec![Column {
            heading: "Command".into(),
            width: 120.0,
            header: None,
        }],
        scrollbar: Some(ScrollbarLook::default()),
        font: None,
        header: None,
    });
    Screen {
        sizable: eq_client_assets::sidl::Sizable::Omitted,
        name: "OptionsWindow".into(),
        title: None,
        title_color: None,
        font: None,
        area: Area {
            x: 0.0,
            y: 0.0,
            width: 220.0,
            height: 140.0,
        },
        template: None,
        title_bar: None,
        border: false,
        tooltip: None,
        pieces: vec![
            ("missing".into(), checkbox("ODP_LevelOfDetailCheckbox", 0.0)),
            ("ring".into(), checkbox("ODP_ShowTargetRingCheckbox", 30.0)),
            ("keys".into(), keys),
        ],
        tab_frame: None,
        transparent: false,
    }
}

#[test]
fn title_controls_anchor_to_opposite_edges_inside_the_trim() {
    use bevy::ecs::system::RunSystemOnce;
    use eq_client_assets::sidl::{TitleBar, WindowTemplate};

    let mut app = crate::testing::app();
    app.world_mut()
        .resource_mut::<crate::ViewerSettings>()
        .0
        .eq_directory = Some("synthetic-options".into());
    crate::sheets::testing::sheet(&mut app, "boxes.tga", image::RgbaImage::new(16, 16));
    let world = app.world_mut();
    world
        .run_system_once(|mut commands: Commands, mut art: crate::sheets::Art| {
            let look = ButtonLook {
                normal: Some(Piece {
                    texture: "boxes.tga".into(),
                    x: 0,
                    y: 0,
                    width: 16,
                    height: 16,
                }),
                ..default()
            };
            let template = WindowTemplate {
                close_box: Some(look.clone()),
                minimize_box: Some(look),
                ..default()
            };
            for owner in [WindowId::Options, WindowId::AdvancedDisplay] {
                let bar = TitleBar {
                    close_box: true,
                    minimize_box: true,
                };
                let inside = Area {
                    x: 10.0,
                    y: 4.0,
                    width: 196.0,
                    height: 132.0,
                };
                commands.spawn(Node::default()).with_children(|window| {
                    title_boxes(
                        window,
                        &mut art,
                        (&template, bar),
                        (&inside, 20.0, Vec2::new(220.0, 140.0)),
                        crate::window_skins::owner(owner),
                    );
                });
            }
        })
        .unwrap();
    let mut controls = world.query::<(
        &TitleBox,
        &Node,
        &reflow::Geometry,
        Option<&Closes>,
        Has<crate::windows::Minimize>,
    )>();
    let mut options = 0;
    let mut other = 0;
    for (control, node, geometry, closes, minimizes) in controls.iter(world) {
        let wider = geometry.0.within(300.0, 160.0);
        if control.close {
            assert_eq!((node.left, node.top), (px(183), px(5)));
            assert_eq!(geometry.0.right, Anchor::End(21.0));
            assert_eq!((wider.x, wider.y), (263.0, 5.0));
        } else {
            assert_eq!((node.left, node.top), (px(18), px(6)));
            assert_eq!(geometry.0.left, Anchor::Start(18.0));
            assert_eq!((wider.x, wider.y), (18.0, 6.0));
        }
        assert_eq!((node.width, node.height), (px(16), px(16)));
        assert_eq!((wider.width, wider.height), (16.0, 16.0));
        if control.window == WindowId::Options {
            options += 1;
            assert!(control.close && !minimizes);
            assert_eq!(closes.unwrap().0, WindowId::Options);
        } else {
            other += 1;
            assert_eq!(control.window, WindowId::AdvancedDisplay);
            assert_ne!(minimizes, control.close);
        }
    }
    assert_eq!((options, other), (1, 2));
    assert!(!WindowId::Options.can_minimize());
}

#[test]
fn only_the_scripts_close_button_mentions_a_running_script() {
    use bevy::ecs::system::RunSystemOnce;
    let mut world = World::new();
    world
        .run_system_once(|mut commands: Commands| {
            for id in [
                WindowId::Options,
                WindowId::Tracking,
                WindowId::SkillSelect,
                WindowId::Scripts,
                WindowId::AdvancedDisplay,
            ] {
                commands.spawn(Node::default()).with_children(|window| {
                    let frame = window.target_entity();
                    crate::windows::title_bar(window, frame, id);
                });
            }
        })
        .unwrap();
    let mut labels = world.query::<(&TitleBox, Option<&crate::tooltip::Tooltip>)>();
    let mut seen = 0;
    for (control, label) in labels.iter(&world) {
        seen += 1;
        let expected = match control.window {
            WindowId::Scripts => Some("Close; a running script continues."),
            WindowId::AdvancedDisplay => None,
            _ => Some("Close"),
        };
        assert_eq!(control.close, expected.is_some());
        assert_eq!(
            label.map(|tip| tip.0.as_str()),
            expected,
            "{:?}",
            control.window
        );
    }
    assert_eq!(seen, 5);
}

#[test]
fn a_resized_title_stays_centered_and_clear_of_both_buttons() {
    use bevy::ecs::system::RunSystemOnce;
    use eq_client_assets::sidl::{TitleBar, WindowTemplate};
    let mut app = crate::testing::app();
    app.world_mut()
        .resource_mut::<crate::ViewerSettings>()
        .0
        .eq_directory = Some("synthetic-title".into());
    crate::sheets::testing::sheet(&mut app, "title.tga", image::RgbaImage::new(16, 16));
    let world = app.world_mut();
    world
        .run_system_once(|mut commands: Commands, mut art: crate::sheets::Art| {
            let face = Piece {
                texture: "title.tga".into(),
                x: 0,
                y: 0,
                width: 16,
                height: 16,
            };
            let template = WindowTemplate {
                title: [None, Some(face.clone()), None],
                close_box: Some(ButtonLook {
                    normal: Some(face.clone()),
                    ..default()
                }),
                minimize_box: Some(ButtonLook {
                    normal: Some(face),
                    ..default()
                }),
                ..default()
            };
            let bar = TitleBar {
                close_box: true,
                minimize_box: true,
            };
            let mut screen = options_fixture();
            screen.title = Some("A long title between the controls".into());
            let mut inside = screen.area;
            commands.spawn(Node::default()).with_children(|window| {
                title(
                    window,
                    &mut art,
                    (&screen, &template, bar),
                    &mut inside,
                    crate::window_skins::owner(WindowId::AdvancedDisplay),
                );
            });
        })
        .unwrap();
    let parent = world
        .query_filtered::<&ChildOf, With<Text>>()
        .single(world)
        .unwrap()
        .parent();
    let label = world.get::<Node>(parent).unwrap();
    assert_eq!(label.justify_content, JustifyContent::Center);
    assert_eq!(label.overflow, Overflow::clip());
    assert_eq!((label.left, label.width), (px(24), px(172)));
    let wider = world
        .get::<reflow::Geometry>(parent)
        .unwrap()
        .0
        .within(320.0, 140.0);
    assert_eq!((wider.x, wider.width), (24.0, 272.0));
}

/// A quantity window with its slider and number box.
fn quantity_fixture() -> Screen {
    use eq_client_assets::sidl::{Element, Slider, SliderLook, TextBox};
    let piece = |x| Area {
        x,
        y: 0.0,
        width: 60.0,
        height: 20.0,
    };
    Screen {
        name: "QuantityWnd".into(),
        pieces: vec![
            (
                "QTYW_Slider".into(),
                Element::Slider(Slider {
                    id: Some("QTYW_Slider".into()),
                    area: piece(0.0),
                    look: SliderLook::default(),
                }),
            ),
            (
                "QTYW_SliderInput".into(),
                Element::TextBox(TextBox {
                    single_line: true,
                    id: Some("QTYW_SliderInput".into()),
                    area: piece(70.0),
                    anchors: None,
                    template: None,
                    color: None,
                    font: None,
                    scrollbar: None,
                }),
            ),
        ],
        ..options_fixture()
    }
}

#[test]
fn a_window_the_skin_makes_transparent_draws_no_background() {
    let mut app = App::new();
    app.init_resource::<crate::sheets::Sheets>()
        .init_resource::<Assets<Image>>()
        .init_resource::<super::super::skin::UiSkin>()
        .insert_resource(crate::ViewerSettings(crate::ViewerConfig::default()))
        .add_systems(
            Startup,
            |mut commands: Commands, mut art: crate::sheets::Art| {
                for transparent in [false, true] {
                    let screen = Screen {
                        transparent,
                        ..options_fixture()
                    };
                    let context = Context {
                        owner: crate::window_skins::owner(WindowId::Options),
                        depth: 0,
                        tab_frame: None,
                    };
                    commands.spawn(Node::default()).with_children(|window| {
                        draw(window, &screen, &mut art, &context);
                    });
                }
            },
        );
    app.update();
    // Only the window the skin leaves opaque has a background for the
    // character's saved look to tint and fade.
    let mut backdrops = app.world_mut().query::<&looks::Backdrop>();
    assert_eq!(backdrops.iter(app.world()).count(), 1);
}

#[test]
fn every_part_of_a_skinned_window_a_press_lands_on_keeps_it_from_the_frame() {
    use bevy::ui::FocusPolicy;
    let (screen, quantity) = (options_fixture(), quantity_fixture());
    let mut app = App::new();
    app.init_resource::<crate::sheets::Sheets>()
        .init_resource::<Assets<Image>>()
        .init_resource::<super::super::skin::UiSkin>()
        .insert_resource(crate::ViewerSettings(crate::ViewerConfig::default()))
        .add_systems(
            Update,
            move |mut commands: Commands, mut art: crate::sheets::Art| {
                let context = Context {
                    owner: crate::window_skins::owner(WindowId::Options),
                    depth: 0,
                    tab_frame: None,
                };
                commands.spawn(Node::default()).with_children(|window| {
                    draw(window, &screen, &mut art, &context);
                    // A node that only reacts to the pointer, as the
                    // chat's lines do.
                    window.spawn((Node::default(), Interaction::default()));
                });
                let context = Context {
                    owner: crate::window_skins::owner(WindowId::Quantity),
                    ..context
                };
                commands.spawn(Node::default()).with_children(|window| {
                    draw(window, &quantity, &mut art, &context);
                });
            },
        )
        .add_systems(PostUpdate, crate::windows::block_clicks);
    app.update();
    // A skinned window's frame drags under a press that reaches it: every
    // part that reacts to the pointer, and the list with its rows and
    // headings, keeps the press. Here: the two checkboxes, the list, its
    // scrollbar's arrows, gutter and thumb, the node that reacts to the
    // pointer, and the quantity window's slider and number box.
    let mut parts = app
        .world_mut()
        .query_filtered::<&FocusPolicy, Or<(With<Interaction>, With<crate::windows::KeepsPress>)>>(
        );
    let policies: Vec<_> = parts.iter(app.world()).copied().collect();
    assert_eq!(policies, [FocusPolicy::Block; 10]);
    let mut wired = app.world_mut().query_filtered::<(), Or<(
        With<SkinSlider>,
        With<crate::inventory::quantity::AmountBox>,
    )>>();
    assert_eq!(wired.iter(app.world()).count(), 2);
}

#[test]
fn give_and_trade_skin_ids_bind_accept_and_cancel_to_the_normal_actions() {
    for (window, accept, cancel) in [
        (WindowId::Give, "GVW_Give_Button", "GVW_Cancel_Button"),
        (WindowId::Trade, "TRDW_Trade_Button", "TRDW_Cancel_Button"),
    ] {
        assert_eq!(does(accept, window), said("Gives"));
        assert_eq!(does(cancel, window), said("Closes"));
    }
}

#[test]
fn the_loot_windows_done_ends_the_loot_and_its_places_are_the_corpses_slots() {
    use crate::trade::Action;
    assert_eq!(does("DoneButton", WindowId::Loot), said(Action::EndLoot));
    assert_eq!(
        does("IW_AltAdvBtn", WindowId::Inventory),
        said(("Toggles", WindowId::AlternateAdvancement))
    );
    // Link All edits chat.
    assert_eq!(does("BroadcastButton", WindowId::Loot), said("LinkLoot"));
    for id in ["LootAllButton", "EQC_LootAllButton"] {
        assert_eq!(does(id, WindowId::Loot), said(Action::TakeAll));
    }
    // Elsewhere a Done button closes its window.
    assert_eq!(does("DoneButton", WindowId::Training), said("Closes"));
    // The track window's Cancel also stops tracking, as the program's
    // window binds it (read R15d).
    assert_eq!(
        does("DoneButton", WindowId::Tracking),
        said("StopsTracking")
    );
    assert_eq!(does("TRW_TrackButton", WindowId::Tracking), said("Tracks"));
    assert_eq!(
        does("TRW_FilterRedButton", WindowId::Tracking),
        said("/trackfilter R")
    );
}

#[test]
fn the_merchant_windows_buttons_and_labels_act_on_what_it_has_chosen() {
    use crate::trade::Action;
    for (id, action) in [
        ("MW_Buy_Button", Action::BuyChosen),
        ("MW_Sell_Button", Action::SellChosen),
        ("MW_Done_Button", Action::EndShop),
    ] {
        assert_eq!(does(id, WindowId::Merchant), said(action), "{id}");
    }
    assert_eq!(does("MW_SelectedItem", WindowId::Merchant), said("Chosen"));
    assert_eq!(
        window_label(WindowId::Merchant, "MW_SelectedPriceLabel"),
        Some(said(Shows::ChosenPrice))
    );
    assert_eq!(
        window_label(WindowId::Loot, "LW_CorpseName"),
        Some(said(Shows::Corpse))
    );
    assert_eq!(window_label(WindowId::Merchant, "MW_Other"), None);
}

#[test]
fn the_character_lists_buttons_are_its_slots_and_its_way_in_and_out() {
    let list = WindowId::CharacterSelect;
    assert_eq!(does("Char1_Button", list), said(("CharacterSlot", 0)));
    assert_eq!(does("Char8_Button", list), said(("CharacterSlot", 7)));
    assert_eq!(does("Char9_Button", list), said("Nothing"));
    assert_eq!(does("Enter_World_Button", list), said("EntersWorld"));
    assert_eq!(does("Quit_Button", list), said("Quits"));
    assert_eq!(does("Delete_Button", list), said("DeletesCharacter"));
    // What this client lacks yet is greyed.
    for lacking in ["Rotate_Button", "Explore_Button", "Go_Home_Button"] {
        assert_eq!(does(lacking, list), said("Nothing"), "{lacking}");
    }
}

#[test]
fn the_spellbooks_places_arrows_and_labels_are_its_open_pages() {
    let book = WindowId::Spellbook;
    assert_eq!(
        does("SBW_Spell0", book),
        said(crate::spellbook::BookPlace(0))
    );
    assert_eq!(
        does("SBW_Spell15", book),
        said(crate::spellbook::BookPlace(15))
    );
    assert_eq!(does("SBW_Spell16", book), said("Nothing"));
    assert_eq!(
        does("SBW_PageUp_Button", book),
        said(crate::spellbook::TurnsPages(true))
    );
    assert_eq!(
        does("SBW_PageDown_Button", book),
        said(crate::spellbook::TurnsPages(false))
    );
    assert_eq!(does("DoneButton", book), said("Closes"));
    // The skin parks these at a pixel's size.
    assert_eq!(does("SBW_MemPage0_Button", book), said("LeftOut"));
    assert_eq!(does("MeditateButton", book), said("LeftOut"));
    assert_eq!(
        window_label(book, "SBW_SpellName7"),
        Some(said(Shows::BookName(7)))
    );
    assert_eq!(
        window_label(book, "SBW_LeftPageNum"),
        Some(said(Shows::BookPage(false)))
    );
    assert_eq!(
        window_label(book, "SBW_RightPageNum"),
        Some(said(Shows::BookPage(true)))
    );
    assert_eq!(window_label(book, "SBW_SpellName16"), None);
}

const BOOK_NAME_AREA: Area = Area {
    x: 0.0,
    y: 0.0,
    width: 370.0,
    height: 221.0,
};

#[test]
fn unwrapped_book_names_keep_their_row_top_without_changing_other_label_boxes() {
    let mut app = App::new();
    app.add_systems(Update, |mut commands: Commands| {
        commands.spawn(Node::default()).with_children(|window| {
            // Velious and rustle2 give only the third left row 32px.
            for (place, x, y, height, wraps) in [
                (1, 34.0, 38.0, 16.0, false),
                (2, 34.0, 59.0, 32.0, false),
                (3, 34.0, 80.0, 16.0, false),
                (10, 214.0, 59.0, 16.0, false),
                // Wrapped default/default_old names retain their policy.
                (11, 214.0, 80.0, 32.0, true),
            ] {
                let name = format!("SBW_SpellName{place}");
                label(
                    window,
                    &name,
                    &Label {
                        id: None,
                        client_value: None,
                        area: Area {
                            x,
                            y,
                            width: 148.0,
                            height,
                        },
                        anchors: None,
                        eq_type: None,
                        text: String::new(),
                        color: None,
                        align: Align::Left,
                        font: Some(2),
                        wraps,
                    },
                    &BOOK_NAME_AREA,
                    crate::window_skins::owner(WindowId::Spellbook),
                );
            }
            label(
                window,
                "CSPW_Spell0_Name",
                &Label {
                    id: None,
                    client_value: None,
                    area: Area {
                        x: 25.0,
                        y: 15.0,
                        width: 95.0,
                        height: 23.0,
                    },
                    anchors: None,
                    eq_type: Some(60),
                    text: String::new(),
                    color: None,
                    align: Align::Center,
                    font: Some(1),
                    wraps: true,
                },
                &BOOK_NAME_AREA,
                crate::window_skins::owner(WindowId::Spells),
            );
        });
    });
    app.update();
    let mut query = app.world_mut().query::<(&Shows, &ChildOf)>();
    let mut count = 0;
    for (shows, parent) in query.iter(app.world()) {
        let node = app.world().get::<Node>(parent.parent()).unwrap();
        match shows {
            Shows::BookName(place) => {
                let (x, y, height, vertical) = match place {
                    1 => (34.0, 38.0, 16.0, AlignItems::FlexStart),
                    2 => (34.0, 59.0, 32.0, AlignItems::FlexStart),
                    3 => (34.0, 80.0, 16.0, AlignItems::FlexStart),
                    10 => (214.0, 59.0, 16.0, AlignItems::FlexStart),
                    11 => (214.0, 80.0, 32.0, AlignItems::Center),
                    _ => unreachable!(),
                };
                assert_eq!(
                    (node.left, node.top, node.width, node.height),
                    (px(x), px(y), px(148), px(height))
                );
                assert_eq!(node.align_items, vertical);
                assert_eq!(node.justify_content, JustifyContent::FlexStart);
            }
            Shows::GemName(0) => {
                assert_eq!(
                    (node.left, node.top, node.width, node.height),
                    (px(25), px(15), px(95), px(23))
                );
                assert_eq!(node.align_items, AlignItems::Center);
                assert_eq!(node.justify_content, JustifyContent::Center);
            }
            _ => unreachable!(),
        }
        count += 1;
    }
    assert_eq!(count, 6);
}

/// The item display's icon boxes drawn for an icon button at `area`
/// with these `anchors`, in a window of `whole`'s size: each box's
/// place and size, and whether a template piece was drawn under it.
fn item_icon_boxes(
    whole: Area,
    area: Area,
    anchors: Option<eq_client_assets::sidl::Anchors>,
) -> Vec<(f32, f32, f32, bool)> {
    use eq_client_assets::sidl::{Button, ButtonLook, Element, Piece};
    let screen = Screen {
        sizable: eq_client_assets::sidl::Sizable::Omitted,
        name: "ItemDisplayWindow".into(),
        title: None,
        title_color: None,
        font: None,
        area: whole,
        template: None,
        title_bar: None,
        border: false,
        tooltip: None,
        pieces: vec![(
            "icon".into(),
            Element::Button(Button {
                id: Some("IconButton".into()),
                area,
                placed: anchors.is_none(),
                anchors,
                look: ButtonLook {
                    normal: Some(Piece {
                        texture: "sample.tga".into(),
                        x: 0,
                        y: 0,
                        width: 40,
                        height: 40,
                    }),
                    ..ButtonLook::default()
                },
                checkbox: false,
                text: None,
                text_color: None,
                font: None,
                decal: None,
                decal_area: Some(Area {
                    x: 4.0,
                    y: 4.0,
                    width: 32.0,
                    height: 32.0,
                }),
                decal_grid: None,
                tooltip: None,
            }),
        )],
        tab_frame: None,
        transparent: false,
    };
    let mut app = App::new();
    app.init_resource::<crate::sheets::Sheets>()
        .init_resource::<Assets<Image>>()
        .init_resource::<super::super::skin::UiSkin>()
        .insert_resource(crate::ViewerSettings(crate::ViewerConfig::default()))
        .add_systems(
            Update,
            move |mut commands: Commands, mut art: crate::sheets::Art| {
                let context = Context {
                    owner: crate::window_skins::owner(WindowId::Item),
                    depth: 0,
                    tab_frame: None,
                };
                commands.spawn(Node::default()).with_children(|window| {
                    draw(window, &screen, &mut art, &context);
                });
            },
        );
    app.update();
    let mut boxes = app
        .world_mut()
        .query::<(&crate::items::ItemIcon, Has<ImageNode>)>();
    boxes
        .iter(app.world())
        .map(|(place, image)| (place.x, place.y, place.size, image))
        .collect()
}

#[test]
fn the_item_displays_icon_button_draws_no_template_under_the_icon() {
    let whole = Area {
        x: 0.0,
        y: 0.0,
        width: 40.0,
        height: 40.0,
    };
    assert_eq!(
        item_icon_boxes(whole, whole, None),
        [(0.0, 0.0, 40.0, false)]
    );
}

#[test]
fn an_icon_button_sized_only_by_its_anchors_holds_the_whole_icon() {
    use eq_client_assets::sidl::{Anchor, Anchors};
    // The Mac-era skin's button: no size of its own, 44 by 44 between
    // anchors kept to the window's right edge and top.
    let window = Area {
        x: 0.0,
        y: 0.0,
        width: 300.0,
        height: 200.0,
    };
    let none = Area {
        x: 0.0,
        y: 0.0,
        width: 0.0,
        height: 0.0,
    };
    let anchors = Anchors {
        left: Anchor::End(70.0),
        top: Anchor::Start(12.0),
        right: Anchor::End(26.0),
        bottom: Anchor::Start(56.0),
    };
    assert_eq!(
        item_icon_boxes(window, none, Some(anchors)),
        [(0.0, 0.0, 44.0, false)]
    );
}

#[test]
fn the_item_displays_icon_box_shows_the_items_picture() {
    assert_eq!(does("IconButton", WindowId::Item), said("ItemIcon"));
    assert_eq!(does("Other", WindowId::Item), said("Nothing"));
}

#[test]
fn a_text_box_scrolls_its_words_and_shows_new_words_from_the_top() {
    use eq_client_assets::sidl::{ScrollbarLook, TextBox};
    let description = TextBox {
        single_line: false,
        id: Some("ItemDescription".into()),
        area: Area {
            x: 0.0,
            y: 0.0,
            width: 200.0,
            height: 60.0,
        },
        anchors: None,
        template: None,
        color: None,
        font: None,
        scrollbar: Some(ScrollbarLook::default()),
    };
    let mut app = App::new();
    app.init_resource::<crate::sheets::Sheets>()
        .init_resource::<Assets<Image>>()
        .init_resource::<super::super::skin::UiSkin>()
        .insert_resource(crate::ViewerSettings(crate::ViewerConfig::default()))
        .add_systems(
            Startup,
            move |mut commands: Commands, mut art: crate::sheets::Art| {
                let inside = Area {
                    x: 0.0,
                    y: 0.0,
                    width: 200.0,
                    height: 60.0,
                };
                commands.spawn(Node::default()).with_children(|window| {
                    text_box(
                        window,
                        &mut art,
                        &description,
                        &inside,
                        crate::window_skins::owner(WindowId::Item),
                    );
                });
            },
        )
        .add_systems(Update, rewind);
    app.update();
    // The item's words sit in a box the wheel and the skin's scrollbar
    // scroll.
    let (words, parent) = app
        .world_mut()
        .query_filtered::<(Entity, &ChildOf), With<crate::items::ItemText>>()
        .single(app.world())
        .map(|(words, parent)| (words, parent.parent()))
        .unwrap();
    let world = app.world();
    assert!(world.get::<ScrolledText>(parent).is_some());
    assert!(
        world
            .get::<crate::windows::pointer::TakesWheel>(parent)
            .is_some()
    );
    let mut bars = app.world_mut().query::<&scrollbar::Scrollbar>();
    assert_eq!(bars.iter(app.world()).count(), 1);
    // Scrolled down, it shows the top of the next item's words.
    app.world_mut().get_mut::<ScrollPosition>(parent).unwrap().y = 40.0;
    app.update();
    assert_eq!(app.world().get::<ScrollPosition>(parent).unwrap().y, 40.0);
    app.world_mut().get_mut::<Text>(words).unwrap().0 = "Another item".into();
    app.update();
    assert_eq!(app.world().get::<ScrollPosition>(parent).unwrap().y, 0.0);
}

fn qol_page_checkboxes(page: &eq_client_assets::sidl::Page) -> Vec<eq_client_assets::sidl::Button> {
    use eq_client_assets::sidl::Element;
    page.pieces
        .iter()
        .filter_map(|(_, piece)| match piece {
            Element::Button(checkbox) => Some(checkbox),
            _ => None,
        })
        .cloned()
        .collect()
}

fn options_general_page() -> eq_client_assets::sidl::Page {
    use eq_client_assets::sidl::{Button, ButtonLook, Element, Page};
    let checkbox = Button {
        id: Some("OGP_PetWindowPopupCheckbox".into()),
        area: Area {
            x: 10.0,
            y: 175.0,
            width: 150.0,
            height: 20.0,
        },
        placed: true,
        anchors: None,
        look: ButtonLook::default(),
        checkbox: true,
        text: Some("Pet Window Popup".into()),
        text_color: None,
        font: None,
        decal: None,
        decal_area: None,
        decal_grid: None,
        tooltip: None,
    };
    Page {
        name: "OptionsGeneralPage".into(),
        title: Some("General".into()),
        area: None,
        template: None,
        pieces: vec![("checkbox".into(), Element::Button(checkbox))],
        icon: [None, None],
        title_colors: [None, None],
        tooltip: None,
    }
}

#[test]
fn look_spring_takes_the_skins_checkbox_or_one_of_this_clients() {
    use eq_client_core::{options::Toggle, qol::Fix};
    let general = options_general_page();
    let settings = Fix::settings().count();
    let inside = 26.0 * (to_f32(u32::try_from(settings).unwrap_or_default()) + 3.0) + 100.0;
    // A skin with its own Look Spring checkbox keeps it on its page.
    let mut mouse = general.clone();
    mouse.pieces[0].0 = "OMP_LookSpringCheckbox".into();
    let skin = [general.clone(), mouse];
    let own = with_qol_page(&skin, WindowId::Options, Vec2::new(5000.0, inside), None);
    assert_eq!(qol_page_checkboxes(&own[2]).len(), settings + 1);
    assert_eq!(
        does("OMP_LookSpringCheckbox", WindowId::Options),
        said(crate::options::OptionCheckbox(Toggle::LookSpring))
    );
    // A skin with Invert Y Axis but no Look Spring gets one under it.
    let mut mouse = general.clone();
    mouse.pieces[0].0 = "OMP_InvertYAxisCheckbox".into();
    let skin = [general.clone(), mouse];
    let added = with_qol_page(&skin, WindowId::Options, Vec2::new(5000.0, inside), None);
    assert_eq!(qol_page_checkboxes(&added[2]).len(), settings + 1);
    let mouse = qol_page_checkboxes(&added[1]);
    assert_eq!(mouse.len(), 2);
    assert_eq!(mouse[1].text.as_deref(), Some("Look Spring"));
    assert!(mouse[1].area.y >= mouse[0].area.y + mouse[0].area.height);
    assert_eq!(
        does(mouse[1].id.as_deref().unwrap(), WindowId::Options),
        said(crate::options::OptionCheckbox(Toggle::LookSpring))
    );
}

fn qol_setting_section(fix: eq_client_core::qol::Fix) -> usize {
    usize::from(fix.is_unsafe())
}

fn qol_page_headings(page: &eq_client_assets::sidl::Page) -> [&eq_client_assets::sidl::Label; 3] {
    use eq_client_assets::sidl::Element;
    let mut previous = None;
    let headings = [
        ("EQC_QoL_SettingsCaption", "Quality of Life"),
        ("EQC_QoL_UnsafeCaption", "Dangerous"),
        ("EQC_QoL_MapCaption", "Map"),
    ]
    .map(|(id, expected)| {
        let (index, (_, element)) = page
            .pieces
            .iter()
            .enumerate()
            .find(|(_, (name, _))| name == id)
            .unwrap();
        let Element::Label(label) = element else {
            panic!("{id} must be a heading")
        };
        assert_eq!(label.text, expected);
        assert!(previous.is_none_or(|before| before < index));
        previous = Some(index);
        label
    });
    for pair in headings.windows(2) {
        assert!(pair[0].area.y + pair[0].area.height < pair[1].area.y);
        assert!((pair[0].area.width - pair[1].area.width).abs() < f32::EPSILON);
    }
    headings
}

fn check_qol_page_buttons(
    page: &eq_client_assets::sidl::Page,
    settings: &[eq_client_core::qol::Fix],
    tall: bool,
) {
    use eq_client_core::{options::Toggle, qol::Fix};
    let headings = qol_page_headings(page);
    let buttons = qol_page_checkboxes(page);
    assert_eq!(buttons.len(), settings.len() + 2);
    assert!(buttons[0].checkbox);
    assert_eq!(buttons[0].text.as_deref(), Some("Look Spring"));
    assert_eq!(
        does(buttons[0].id.as_deref().unwrap(), WindowId::Options),
        said(crate::options::OptionCheckbox(Toggle::LookSpring))
    );
    let mut above = buttons[0].area;
    for (checkbox, fix) in buttons[1..=settings.len()]
        .iter()
        .zip(settings.iter().copied())
    {
        let id = bindings::qol_checkbox_id(fix);
        assert!(checkbox.checkbox);
        assert_eq!(checkbox.id.as_deref(), Some(id.as_str()));
        assert_eq!(checkbox.text.as_deref(), Some(fix.label()));
        assert_eq!(checkbox.tooltip.as_deref(), Some(fix.tooltip()));
        assert_eq!(
            does(checkbox.id.as_deref().unwrap(), WindowId::Options),
            said(crate::options::OptionCheckbox(Toggle::Qol(fix)))
        );
        let section = qol_setting_section(fix);
        assert!(checkbox.area.y >= headings[section].area.y + headings[section].area.height);
        if let Some(next) = headings.get(section + 1) {
            assert!(checkbox.area.y + checkbox.area.height < next.area.y);
        }
        if tall {
            assert!((checkbox.area.x - above.x).abs() < f32::EPSILON);
            assert!(checkbox.area.y >= above.y + above.height);
        }
        above = checkbox.area;
    }
    // The ordinary compass setting precedes Dangerous; the map's outline stays in Map.
    let compass = buttons
        .iter()
        .find(|button| {
            button.id.as_deref() == Some(bindings::qol_checkbox_id(Fix::TrackedCompass).as_str())
        })
        .unwrap();
    assert_eq!(qol_setting_section(Fix::TrackedCompass), 0);
    assert!(compass.area.y + compass.area.height < headings[1].area.y);
    let outline = buttons.last().unwrap();
    assert!(outline.checkbox);
    assert_eq!(outline.id.as_deref(), Some(qol::OUTLINE_TRACKED));
    assert_eq!(outline.text.as_deref(), Some("Outline tracked names"));
    assert_eq!(
        outline.tooltip.as_deref(),
        Some(crate::map::OUTLINES_TOOLTIP)
    );
    assert_eq!(
        does(qol::OUTLINE_TRACKED, WindowId::Options),
        said("OutlineTracked")
    );
    assert!(outline.area.y >= headings[2].area.y + headings[2].area.height);
    assert!(
        outline.area.x >= compass.area.x + compass.area.width
            || outline.area.y >= compass.area.y + compass.area.height
    );
    if tall {
        assert!((outline.area.x - compass.area.x).abs() < f32::EPSILON);
        assert!(outline.area.y >= compass.area.y + compass.area.height);
    }
}

#[test]
fn the_options_window_checkboxes_turn_its_options_on_and_off() {
    use eq_client_core::{options::Toggle, qol::Fix};
    assert_eq!(
        does("OGP_LootAutosplitCheckbox", WindowId::Options),
        said("/autosplit")
    );
    assert_eq!(
        does("ODP_ShowTargetRingCheckbox", WindowId::Options),
        said(crate::options::OptionCheckbox(Toggle::TargetRing))
    );
    assert_eq!(
        does("ODP_ShowHelmCheckbox", WindowId::Options),
        said(crate::options::OptionCheckbox(Toggle::ShowHelm))
    );
    assert_eq!(
        does("ODP_LevelOfDetailCheckbox", WindowId::Options),
        said(crate::options::OptionCheckbox(Toggle::LevelOfDetail))
    );
    assert_eq!(
        does("ODP_AdvancedButton", WindowId::Options),
        said(("Toggles", WindowId::AdvancedDisplay))
    );
    assert_eq!(
        does("ADOW_ShadowsCheckbox", WindowId::AdvancedDisplay),
        said(crate::options::OptionCheckbox(Toggle::SceneShadows))
    );
    assert_eq!(
        does("ADOW_WaterSwapCheckbox", WindowId::AdvancedDisplay),
        said("Nothing")
    );
    assert_eq!(
        does("ODP_SetWindowedButton", WindowId::Options),
        said("Windowed")
    );
    // The generated page orders ordinary, Dangerous and Map sections.
    let mut general = options_general_page();
    general.name = "Custom".into();
    general.title = Some("Custom".into());
    let mut settings: Vec<_> = Fix::settings().collect();
    settings.sort_by_key(|fix| qol_setting_section(*fix));
    // A tall page holds all controls in one column, with room for all three headings.
    let inside = 26.0 * (to_f32(u32::try_from(settings.len()).unwrap_or_default()) + 3.0) + 100.0;
    let pages = with_qol_page(
        std::slice::from_ref(&general),
        WindowId::Options,
        Vec2::new(5000.0, inside),
        None,
    );
    assert_eq!(pages.len(), 2);
    assert_eq!(pages[1].title.as_deref(), Some("QoL"));
    check_qol_page_buttons(&pages[1], &settings, true);
    // A page too short for another row goes on in the next column, in each section.
    let short = with_qol_page(
        std::slice::from_ref(&general),
        WindowId::Options,
        Vec2::new(5000.0, 70.0),
        None,
    );
    check_qol_page_buttons(&short[1], &settings, false);
    let buttons = qol_page_checkboxes(&short[1]);
    assert!(buttons[1].area.x >= buttons[0].area.x + buttons[0].area.width);
    assert!((buttons[1].area.y - buttons[0].area.y).abs() < f32::EPSILON);
    // Other windows keep the skin's pages as they are.
    assert_eq!(
        with_qol_page(
            std::slice::from_ref(&general),
            WindowId::ActionsWindow,
            Vec2::new(400.0, 400.0),
            None
        )
        .len(),
        1
    );
}

#[test]
fn a_window_the_skin_hides_is_drawn_from_the_default_skin_when_asked() {
    let install = std::env::temp_dir().join(format!("eq-hidden-windows-{}", std::process::id()));
    let raid = |width: u32| {
        format!(
            "<XML><Screen item=\"RaidWindow\"><Location><X>100</X><Y>78</Y></Location>                 <Size><CX>{width}</CX><CY>{width}</CY></Size></Screen></XML>"
        )
    };
    for (skin, width) in [(eq_client_assets::ui::DEFAULT_SKIN, 333), ("hiding", 0)] {
        let folder = install.join("uifiles").join(skin);
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("EQUI_RaidWindow.xml"), raid(width)).unwrap();
    }
    let folder = install
        .join("uifiles")
        .join(eq_client_assets::ui::DEFAULT_SKIN);
    std::fs::write(folder.join("EQUI_Animations.xml"), "<XML></XML>").unwrap();
    std::fs::write(folder.join("EQUI_Templates.xml"), "<XML></XML>").unwrap();
    let mut screens = Screens::default();
    let from = |screens: &mut Screens, skin, hidden_too| {
        drawn_from(screens, &install, (skin, WindowId::Raid), hidden_too)
    };
    let hidden_off = from(&mut screens, "hiding", false);
    let hidden_on = from(&mut screens, "hiding", true);
    let default_on = from(&mut screens, eq_client_assets::ui::DEFAULT_SKIN, true);
    std::fs::remove_dir_all(&install).unwrap();
    // The skin's own nothing, unless the player asks for such windows.
    assert_eq!(hidden_off, "hiding");
    assert_eq!(hidden_on, eq_client_assets::ui::DEFAULT_SKIN);
    assert_eq!(default_on, eq_client_assets::ui::DEFAULT_SKIN);
}

#[test]
fn one_skin_name_in_two_installations_reads_two_libraries() {
    let root = std::env::temp_dir().join(format!("skin-roots-{}", std::process::id()));
    let install = |name: &str, cell: u32| {
        let folder = root
            .join(name)
            .join("uifiles")
            .join(eq_client_assets::ui::DEFAULT_SKIN);
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(
            folder.join("EQUI_Animations.xml"),
            format!(
                "<XML><Ui2DAnimation item=\"A_SpellGems\"><Grid>true</Grid>\
                     <CellWidth>{cell}</CellWidth><CellHeight>{cell}</CellHeight>\
                     <Frames><Texture>gemicons01.tga</Texture>\
                     <Location><X>0</X><Y>0</Y></Location>\
                     <Size><CX>{cell}</CX><CY>{cell}</CY></Size></Frames>\
                     </Ui2DAnimation></XML>"
            ),
        )
        .unwrap();
        std::fs::write(folder.join("EQUI_Templates.xml"), "<XML></XML>").unwrap();
        root.join(name)
    };
    let (titanium, mac) = (install("titanium", 36), install("mac", 24));
    let mut screens = Screens::default();
    let cell = |screens: &mut Screens, directory: &std::path::Path| {
        Screens::library(
            &mut screens.libraries,
            directory,
            eq_client_assets::ui::DEFAULT_SKIN,
        )
        .and_then(|library| library.named_piece("A_SpellGems"))
        .map(|sheet| sheet.width)
    };
    let first = cell(&mut screens, &titanium);
    let second = cell(&mut screens, &mac);
    std::fs::remove_dir_all(&root).unwrap();
    assert_eq!((first, second), (Some(36), Some(24)));
}

#[test]
fn unplaced_buff_slots_stack_down_the_windows_right_edge() {
    let button = Area {
        x: 0.0,
        y: 0.0,
        width: 24.0,
        height: 24.0,
    };
    let window = Area {
        x: 0.0,
        y: 0.0,
        width: 200.0,
        height: 375.0,
    };
    let place = |slot| {
        let area = stacked(button, slot, &window);
        (area.x, area.y)
    };
    // A pixel in from the right and the top, a pixel apart.
    assert_eq!(place(0), (175.0, 1.0));
    assert_eq!(place(1), (175.0, 26.0));
    assert_eq!(place(14), (175.0, 351.0));
    // One column: the sixteenth waits below the window's bottom.
    assert_eq!(place(15), (175.0, 376.0));
    assert_eq!(place(24), (175.0, 601.0));
}

/// A buff button as the effects windows' skins lay them out: no place
/// of its own, no anchors and no picture.
fn buff_button(width: f32) -> eq_client_assets::sidl::Button {
    eq_client_assets::sidl::Button {
        id: Some("Buff1".into()),
        area: Area {
            x: 0.0,
            y: 0.0,
            width,
            height: 24.0,
        },
        placed: false,
        anchors: None,
        look: ButtonLook::default(),
        checkbox: false,
        text: None,
        text_color: None,
        font: None,
        decal: None,
        decal_area: None,
        decal_grid: None,
        tooltip: None,
    }
}

#[test]
fn an_effects_button_the_skin_anchors_goes_where_its_anchors_put_it() {
    use eq_client_assets::sidl::{Anchor, Anchors};
    let window = Area {
        x: 0.0,
        y: 0.0,
        width: 200.0,
        height: 375.0,
    };
    let stacked = |id, owner| bound(id, owner).unwrap().stacked;
    let place = |button: &eq_client_assets::sidl::Button| {
        let area = button_area(
            button,
            stacked("Buff1", crate::window_skins::owner(WindowId::Effects)),
            &window,
        );
        (area.x, area.y, area.width, area.height)
    };
    let mut button = buff_button(24.0);
    // Neither placed nor anchored: stacked down the right edge, as the
    // pet window's buff slots are; other buttons keep the window's top
    // left.
    assert_eq!(place(&button), (175.0, 26.0, 24.0, 24.0));
    let pet = button_area(
        &button,
        stacked("PetBuff2", crate::window_skins::owner(WindowId::PetInfo)),
        &window,
    );
    assert_eq!((pet.x, pet.y), (175.0, 51.0));
    let other = button_area(
        &button,
        stacked("DoneButton", crate::window_skins::owner(WindowId::Status)),
        &window,
    );
    assert_eq!((other.x, other.y), (0.0, 0.0));
    // Anchored to the window's right edge, where its anchors put it.
    button.anchors = Some(Anchors {
        left: Anchor::End(24.0),
        top: Anchor::Start(25.0),
        right: Anchor::End(0.0),
        bottom: Anchor::Start(49.0),
    });
    assert_eq!(place(&button), (176.0, 25.0, 24.0, 24.0));
    // A placed button stays where the skin placed it.
    button.anchors = None;
    button.placed = true;
    button.area.x = 30.0;
    assert_eq!(place(&button), (30.0, 0.0, 24.0, 24.0));
}

#[test]
fn fixed_buff_rows_and_columns_fit_the_effects_window_client_area() {
    use eq_client_assets::sidl::{Anchor, Anchors, Sizable, TitleBar, WindowTemplate};

    let size = |id, screen: &Screen| effects_size(crate::window_skins::owner(id), screen);
    let resizes = |id, screen: &Screen| {
        reflow::eligible_scope("synthetic", crate::window_skins::owner(id), screen).is_some()
    };
    let mut third = buff_button(34.0);
    third.id = Some("Buff2".into());
    third.area.x = 93.0;
    third.area.y = 380.0;
    third.area.height = 34.0;
    third.placed = true;
    let mut parked = buff_button(34.0);
    parked.id = Some("Buff3".into());
    parked.area.x = 200.0;
    parked.area.y = 900.0;
    let mut anchored = parked.clone();
    anchored.id = Some("Buff4".into());
    anchored.placed = true;
    anchored.anchors = Some(Anchors {
        left: Anchor::End(34.0),
        top: Anchor::Start(0.0),
        right: Anchor::End(0.0),
        bottom: Anchor::Start(24.0),
    });
    let mut screen = Screen {
        sizable: eq_client_assets::sidl::Sizable::Omitted,
        name: "BuffWindow".into(),
        title: None,
        title_color: None,
        font: None,
        area: Area {
            x: 0.0,
            y: 0.0,
            width: 104.0,
            height: 395.0,
        },
        template: None,
        title_bar: None,
        border: false,
        tooltip: None,
        pieces: vec![
            ("Third".into(), Element::Button(third)),
            ("Unplaced".into(), Element::Button(parked)),
            ("Anchored".into(), Element::Button(anchored)),
        ],
        tab_frame: None,
        transparent: false,
    };
    assert_eq!(size(WindowId::Effects, &screen), Vec2::new(127.0, 414.0));
    assert_eq!(size(WindowId::PetInfo, &screen), Vec2::new(104.0, 395.0));
    let edge = |width, height| Piece {
        texture: "synthetic".into(),
        x: 0,
        y: 0,
        width,
        height,
    };
    let mut template = WindowTemplate::default();
    template.border.left = Some(edge(2, 1));
    template.border.right = Some(edge(3, 1));
    template.border.top = Some(edge(1, 4));
    template.border.bottom = Some(edge(1, 5));
    template.title[1] = Some(edge(1, 14));
    screen.template = Some(template);
    screen.border = true;
    assert_eq!(size(WindowId::Effects, &screen), Vec2::new(132.0, 423.0));
    screen.title_bar = Some(TitleBar::default());
    assert_eq!(size(WindowId::Effects, &screen), Vec2::new(132.0, 437.0));
    for declaration in [Sizable::Omitted, Sizable::Fixed, Sizable::Invalid] {
        screen.sizable = declaration;
        assert!(!resizes(WindowId::Effects, &screen));
    }
    screen.sizable = Sizable::Enabled;
    assert!(resizes(WindowId::Effects, &screen));
    assert!(!resizes(WindowId::ShortEffects, &screen));
    screen.area.width = 0.0;
    assert!(!resizes(WindowId::Effects, &screen));
    assert_eq!(size(WindowId::Effects, &screen), Vec2::new(0.0, 395.0));
    screen.area.width = 104.0;
    screen.area.height = 0.0;
    assert_eq!(size(WindowId::Effects, &screen), Vec2::new(104.0, 0.0));
}

#[test]
fn a_buff_slots_icon_sits_where_the_skin_puts_the_buttons_picture() {
    let mut button = buff_button(200.0);
    // No picture: just inside the button, at its height, as before.
    assert_eq!(
        buff_icon_place(&button, button.area),
        (crate::spell_icons::INSET, 20.0)
    );
    // A picture on the right: the icon fills it.
    button.decal_area = Some(Area {
        x: 176.0,
        y: 2.0,
        width: 20.0,
        height: 20.0,
    });
    assert_eq!(buff_icon_place(&button, button.area), ((176.0, 2.0), 20.0));
}

#[test]
fn the_skins_selector_toggles_the_windows_the_player_opens_and_closes() {
    use crate::windows::Toggle;
    assert_eq!(
        does("SELW_InventoryToggleButton", WindowId::Selector),
        said(("Toggles", WindowId::Inventory))
    );
    assert_eq!(
        does("SELW_MapToggleButton", WindowId::Selector),
        said(("Toggles", WindowId::Map))
    );
    assert_eq!(
        does("SELW_FriendsToggleButton", WindowId::Selector),
        said(("Toggles", WindowId::Friends))
    );
    assert_eq!(
        does("SELW_UnknownToggleButton", WindowId::Selector),
        said("Nothing")
    );
    // Each button it maps opens a window the player toggles, or hides
    // and shows one something else opens.
    for (button, toggle) in [
        ("SELW_ActionsToggleButton", Toggle::Opens),
        ("SELW_InventoryToggleButton", Toggle::Opens),
        ("SELW_OptionsToggleButton", Toggle::Opens),
        ("SELW_FriendsToggleButton", Toggle::Opens),
        ("SELW_BuffToggleButton", Toggle::Opens),
        ("SELW_MapToggleButton", Toggle::Opens),
        ("SELW_GuildToggleButton", Toggle::Opens),
        ("SELW_CombatSkillsToggleButton", Toggle::Opens),
        ("SELW_HotboxToggleButton", Toggle::Hides),
        ("SELW_CastSpellToggleButton", Toggle::Hides),
        ("SELW_PetInfoToggleButton", Toggle::Opens),
        ("SELW_SDBuffToggleButton", Toggle::Hides),
    ] {
        assert_eq!(
            crate::windows::selector::button(button)
                .unwrap()
                .describe()
                .toggle,
            toggle,
            "{button}"
        );
    }
}

#[test]
fn the_effects_windows_buttons_and_labels_are_their_slots_in_order() {
    assert_eq!(
        does("Buff3", WindowId::Effects),
        said(("Buff", EffectWindow::Long, 3))
    );
    assert_eq!(
        does("Buff11", WindowId::ShortEffects),
        said(("Buff", EffectWindow::Short, 11))
    );
    assert_eq!(does("Buff3", WindowId::Player), said("Nothing"));
    assert_eq!(
        crate::buffs::effect_label(524),
        Some((EffectWindow::Long, 24))
    );
    assert_eq!(
        crate::buffs::effect_label(600),
        Some((EffectWindow::Short, 0))
    );
    assert_eq!(crate::buffs::effect_label(17), None);
    // Only the effects windows' labels name buffs.
    assert_eq!(
        numbered_label(crate::window_skins::owner(WindowId::Effects), 503),
        Shows::BuffName(EffectWindow::Long, 3)
    );
    assert_eq!(
        numbered_label(crate::window_skins::owner(WindowId::Inventory), 503),
        Shows::Label(503)
    );
}

#[test]
fn the_pet_window_buttons_command_the_pet_and_show_its_buffs() {
    assert_eq!(does("AttackButton", WindowId::PetInfo), said("/pet attack"));
    assert_eq!(does("LostButton", WindowId::PetInfo), said("/pet get lost"));
    assert_eq!(does("PetBuff29", WindowId::PetInfo), said(("PetBuff", 29)));
    // Elsewhere the same names do nothing of the pet's.
    assert_eq!(does("AttackButton", WindowId::Player), said("Nothing"));
    // Stand lies under Sit: each shows only while it does something.
    let twin = |id| {
        bound(id, crate::window_skins::owner(WindowId::PetInfo))
            .unwrap()
            .twin
    };
    assert_eq!(twin("SitButton"), Some(Shows::WhilePetSits(false)));
    assert_eq!(twin("StandButton"), Some(Shows::WhilePetSits(true)));
    assert_eq!(twin("AttackButton"), None);
}
use crate::online::{OnlineState, testing};
use eq_client_core::WorldEvent;

#[test]
fn gauges_and_labels_show_what_their_numbers_say() {
    let mut state = OnlineState::new(true);
    let mut player = testing::player(7);
    player.name = "Example".into();
    player.hp_percent = Some(40);
    testing::admit(&mut state, 1, player);
    testing::resources(&mut state, 50, 25);
    testing::news(
        &mut state,
        [WorldEvent::HealthPercent {
            spawn_id: 7,
            percent: 40,
        }],
    );
    let world = state.world();
    assert_eq!(gauge_text(world, 1).0, "Example");
    assert_eq!(fraction(world, None, 1), Some(0.4));
    assert_eq!(label_text(world, None, None, 19), "40");
    // Mana and stamina need their maxima, here estimated.
    assert_eq!(label_text(world, Some((100, 100)), None, 20), "50");
    assert_eq!(label_text(world, Some((100, 100)), None, 21), "25");
    assert_eq!(label_text(world, None, None, 20), "0");
    // Mana over its maximum in one label, and alone while that is unknown.
    assert_eq!(label_text(world, Some((100, 100)), None, 128), "50/100");
    assert_eq!(label_text(world, None, None, 128), "50");
    assert_eq!(label_text(world, Some((100, 100)), None, 129), "25/100");
    // What the player carries. What they can carry is their strength.
    assert_eq!(label_text(world, None, Some((123, Some(150))), 24), "123");
    assert_eq!(
        label_text(world, None, None, 25),
        label_text(world, None, None, 5)
    );
    // Numbers the client does not know yet show nothing.
    assert_eq!(label_text(world, None, None, 99), "");
    assert_eq!(fraction(world, None, 16), None);
    // With no target, the target's gauge is empty, and so is the
    // label for its name.
    assert_eq!(gauge_text(world, 6).0, "");
    assert_eq!(label_text(world, None, None, 28), "");
    assert_eq!(fraction(world, None, 6), None);
    // A creature targeted: its name as players see it, in the label and
    // the gauge alike.
    let mut creature = testing::pet(9, 7);
    creature.name = "a_gnoll001".into();
    creature.pet_owner = None;
    testing::spawn_entry(&mut state, 9, creature);
    state.select_target(Some(9));
    assert_eq!(label_text(state.world(), None, None, 28), "a gnoll");
    assert_eq!(gauge_text(state.world(), 6).0, "a gnoll");
    // The player targeting themselves.
    state.select_target(Some(7));
    assert_eq!(label_text(state.world(), None, None, 28), "Example");
    assert_eq!(gauge_text(state.world(), 6).0, "Example");
}

/// Draws labels with these numbers into one window, as a skin lays them
/// out, and gives each label's text with what it shows.
fn draw_labels(app: &mut App, owner: WindowId, kinds: &[u32]) -> Vec<(Shows, Entity)> {
    use bevy::ecs::system::RunSystemOnce;
    let inside = Area {
        x: 0.0,
        y: 0.0,
        width: 130.0,
        height: 215.0,
    };
    let kinds = kinds.to_vec();
    app.world_mut()
        .run_system_once(move |mut commands: Commands| {
            commands.spawn(Node::default()).with_children(|window| {
                for kind in &kinds {
                    let words = Label {
                        id: None,
                        client_value: None,
                        area: Area {
                            x: 25.0,
                            y: 15.0,
                            width: 95.0,
                            height: 23.0,
                        },
                        anchors: None,
                        eq_type: Some(*kind),
                        text: String::new(),
                        color: None,
                        align: Align::Center,
                        font: None,
                        wraps: false,
                    };
                    label(
                        window,
                        "Name",
                        &words,
                        &inside,
                        crate::window_skins::owner(owner),
                    );
                }
            });
        })
        .unwrap();
    let world = app.world_mut();
    world
        .query_filtered::<(Entity, &Shows), With<Text>>()
        .iter(world)
        .map(|(entity, shows)| (*shows, entity))
        .collect()
}

#[test]
fn a_line_of_text_sits_in_the_middle_of_a_taller_box() {
    use bevy::ecs::system::RunSystemOnce;
    for (align, justify) in [
        (Align::Left, JustifyContent::FlexStart),
        (Align::Center, JustifyContent::Center),
        (Align::Right, JustifyContent::FlexEnd),
    ] {
        let mut app = App::new();
        app.world_mut()
            .run_system_once(move |mut commands: Commands| {
                commands.spawn(Node::default()).with_children(|window| {
                    // A gem's name row in the Velious skin: 23 tall.
                    aligned(
                        window,
                        at(25.0, 15.0, 95.0, 23.0),
                        align,
                        Text::new("Courage"),
                    );
                });
            })
            .unwrap();
        let mut texts = app.world_mut().query::<(Entity, &Text, &ChildOf)>();
        let (line, row) = texts
            .iter(app.world())
            .find(|(_, text, _)| text.0 == "Courage")
            .map(|(line, _, parent)| (line, parent.parent()))
            .unwrap();
        let node = app.world().get::<Node>(row).unwrap();
        assert_eq!(node.align_items, AlignItems::Center);
        // Across, the line keeps the skin's alignment, and the box keeps
        // the skin's size.
        assert_eq!(node.justify_content, justify);
        assert_eq!(node.width, Val::Px(95.0));
        assert_eq!(node.height, Val::Px(23.0));
        let layout = app.world().get::<TextLayout>(line).unwrap();
        assert_eq!(layout.linebreak, LineBreak::NoWrap);
    }
}

#[test]
fn wrapping_words_in_a_box_stretching_down_the_window_start_at_its_top() {
    use bevy::ecs::system::RunSystemOnce;
    let stretched = |top, bottom| Anchors {
        left: Anchor::Start(4.0),
        top,
        right: Anchor::End(4.0),
        bottom,
    };
    // The merchant window's name: from 4 below the top to 24 above the
    // foot, its words wrapping.
    let name = stretched(Anchor::Start(4.0), Anchor::End(24.0));
    assert!(line_at_top(Some(name), true));
    // One-line rows filling their container, and fixed boxes, centre.
    assert!(!line_at_top(Some(name), false));
    assert!(!line_at_top(
        Some(stretched(Anchor::Start(0.0), Anchor::End(0.0))),
        false
    ));
    assert!(!line_at_top(
        Some(stretched(Anchor::Start(4.0), Anchor::Start(20.0))),
        true
    ));
    assert!(!line_at_top(None, true));
    // Drawn in a merchant window 480 high, the name keeps to the top
    // instead of the middle, where the list drawn after it covers it.
    let mut app = App::new();
    app.world_mut()
        .run_system_once(move |mut commands: Commands| {
            commands.spawn(Node::default()).with_children(|window| {
                let words = Label {
                    id: None,
                    client_value: None,
                    area: Area {
                        x: 0.0,
                        y: 0.0,
                        width: 0.0,
                        height: 0.0,
                    },
                    anchors: Some(name),
                    eq_type: None,
                    text: "Sample".into(),
                    color: None,
                    align: Align::Center,
                    font: None,
                    wraps: true,
                };
                let inside = Area {
                    x: 0.0,
                    y: 0.0,
                    width: 382.0,
                    height: 456.0,
                };
                label(
                    window,
                    "MW_MerchantName",
                    &words,
                    &inside,
                    crate::window_skins::owner(WindowId::Merchant),
                );
            });
        })
        .unwrap();
    let mut boxes = app.world_mut().query::<(&Shows, &ChildOf)>();
    let row = boxes
        .iter(app.world())
        .find(|(shows, _)| **shows == Shows::Merchant)
        .map(|(_, parent)| parent.parent())
        .unwrap();
    let node = app.world().get::<Node>(row).unwrap();
    assert_eq!((node.top, node.height), (Val::Px(4.0), Val::Auto));
    assert_eq!(node.width, Val::Px(374.0));
}

#[test]
fn the_gem_bars_labels_name_the_spell_in_each_gem() {
    // By number, in the gems' order.
    assert_eq!(gem_label(59), None);
    assert_eq!(gem_label(60), Some(0));
    assert_eq!(gem_label(67), Some(7));
    assert_eq!(gem_label(68), None);
    let mut app = crate::testing::app();
    let mut online = OnlineState::new(true);
    let mut player = testing::player(7);
    player.memorized_spells = [None; 8];
    player.memorized_spells[0] = Some(42);
    player.memorized_spells[7] = Some(43);
    testing::admit(&mut online, 1, player);
    app.insert_resource(online)
        .insert_resource(super::super::spellbook::SpellNames::parse(
            "42^First synthetic spell\n43^Second synthetic spell",
        ))
        .add_systems(Update, show);
    let labels = draw_labels(&mut app, WindowId::Spells, &[60, 61, 67, 28]);
    let text = |app: &App, shows| {
        let (_, label) = labels
            .iter()
            .find(|(each, _)| *each == shows)
            .expect("a label showing this");
        app.world().get::<Text>(*label).unwrap().0.clone()
    };
    app.update();
    assert_eq!(text(&app, Shows::GemName(0)), "First synthetic spell");
    // An empty gem's label is blank.
    assert_eq!(text(&app, Shows::GemName(1)), "");
    assert_eq!(text(&app, Shows::GemName(7)), "Second synthetic spell");
    // Other numbers keep their own meaning.
    assert_eq!(text(&app, Shows::Label(28)), "");
    // Forgotten, the first gem's name goes.
    testing::spell(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        eq_client_core::SpellUpdate::Slot {
            slot: 0,
            spell_id: 42,
            mode: 2,
        },
    );
    app.update();
    assert_eq!(text(&app, Shows::GemName(0)), "");
    assert_eq!(text(&app, Shows::GemName(7)), "Second synthetic spell");
}

#[test]
fn target_of_target_gauge_and_label_follow_received_health_until_the_selection_ends() {
    let mut online = OnlineState::new(true);
    testing::admit(&mut online, 1, testing::player(7));
    testing::spawn_entry(&mut online, 9, testing::pet(9, 7));
    testing::spawn_entry(&mut online, 8, testing::pet(8, 7));
    online.select_target(Some(8));
    testing::news(&mut online, [WorldEvent::TargetOfTarget(Some(9))]);
    let id = WindowId::TargetOfTarget;
    let mut app = crate::testing::app();
    app.insert_resource(online).add_systems(Update, show);
    let labels = draw_labels(&mut app, id, &[120]);
    let number = labels
        .iter()
        .find(|(kind, _)| *kind == Shows::Label(120))
        .unwrap()
        .1;
    let look = eq_client_assets::sidl::GaugeLook {
        fill: Some(gauge_piece(90, 8)),
        ..default()
    };
    draw_gauges(
        &mut app,
        id,
        vec![Gauge {
            eq_type: Some(27),
            ..test_gauge(look, 0.0, 0.0)
        }],
    );
    let fill = gauge_fills(app.world_mut())[0].0;
    for hp in [Some(62), Some(0), Some(100), None] {
        let event = hp.map_or(WorldEvent::TargetOfTarget(None), |percent| {
            WorldEvent::HealthPercent {
                spawn_id: 9,
                percent,
            }
        });
        testing::news(&mut app.world_mut().resource_mut::<OnlineState>(), [event]);
        app.update();
        let world = app.world().resource::<OnlineState>().world();
        assert_eq!(world.target().selected, Some(8));
        let ratio = hp.map(|value| f32::from(value) / 100.0);
        assert_eq!(fraction(world, None, 27), ratio);
        assert_eq!(
            app.world().get::<Node>(fill).unwrap().width,
            percent(ratio.unwrap_or_default() * 100.0)
        );
        let expected = hp.map_or_else(String::new, |value| value.to_string());
        assert_eq!(label_text(world, None, None, 120), expected);
        assert_eq!(app.world().get::<Text>(number).unwrap().0, expected);
    }
    testing::news(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        [WorldEvent::TargetOfTarget(Some(9))],
    );
    app.update();
    assert_eq!(app.world().get::<Text>(number).unwrap().0, "100");
    testing::news(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        [WorldEvent::Despawn(8)],
    );
    app.update();
    assert_eq!(
        app.world()
            .resource::<OnlineState>()
            .world()
            .target()
            .selected,
        None
    );
    assert_eq!(app.world().get::<Node>(fill).unwrap().width, percent(0.0));
    assert_eq!(app.world().get::<Text>(number).unwrap().0, "");
}

#[test]
fn the_group_window_shows_each_other_member_in_their_place() {
    use eq_client_core::group::GroupUpdate;
    let mut state = OnlineState::new(true);
    testing::admit(&mut state, 1, testing::player(7));
    // A member in view at 60%, with a pet; another member elsewhere.
    let mut friend = testing::pet(9, 7);
    friend.name = "Friend".into();
    friend.kind = eq_client_core::SpawnKind::Player;
    friend.pet_owner = None;
    testing::spawn_entry(&mut state, 9, friend);
    testing::spawn_entry(&mut state, 10, testing::pet(10, 9));
    testing::news(
        &mut state,
        [
            WorldEvent::HealthPercent {
                spawn_id: 9,
                percent: 60,
            },
            WorldEvent::Group(GroupUpdate::Members {
                leader: "Friend".into(),
                members: vec!["Friend".into(), "Other".into()],
            }),
        ],
    );
    let world = state.world();
    assert_eq!(gauge_text(world, 11).0, "Friend");
    assert_eq!(gauge_text(world, 12).0, "Other");
    assert_eq!(gauge_text(world, 13).0, "");
    assert_eq!(fraction(world, None, 11), Some(0.6));
    assert_eq!(fraction(world, None, 12), None);
    assert_eq!(label_text(world, None, None, 30), "Friend");
    assert_eq!(label_text(world, None, None, 35), "60");
    assert_eq!(label_text(world, None, None, 36), "");
    // The first member's pet shows under them.
    assert_eq!(fraction(world, None, 17), Some(1.0));
    assert_eq!(fraction(world, None, 18), None);
    // Invite and Disband show while no invitation waits.
    let shown = |shows| shown_now(shows, world, &crate::trade::TradeState::default());
    assert_eq!(shown(Shows::WhileInvited(false)), Some(true));
    assert_eq!(shown(Shows::WhileInvited(true)), Some(false));
    assert_eq!(
        window_label(WindowId::Group, "GW_HPPercLabel3"),
        Some(said(Shows::MemberPercent(2)))
    );
    assert_eq!(window_label(WindowId::Group, "GW_HPPercLabel6"), None);
}

#[test]
fn the_player_windows_signs_keep_their_skin_text() {
    // The sign after a percent is the skin's own text, which the program
    // never hides (read R49-37b), so no name is taken over for it.
    for name in [
        "PW_HPPercLabel",
        "PW_ManaPercLabel",
        "PW_FatiguePercLabel",
        "PW_EndurancePercLabel",
        "PW_StaminaPercLabel",
    ] {
        assert_eq!(window_label(WindowId::Player, name), None, "{name}");
    }
}

#[test]
fn mana_and_endurance_percents_are_whole_and_zero_without_a_maximum() {
    // Before the player is known, both read 0.
    let state = OnlineState::new(true);
    for kind in [20, 21] {
        assert_eq!(label_text(state.world(), Some((100, 100)), None, kind), "0");
    }
    let mut state = OnlineState::new(true);
    testing::admit(&mut state, 1, testing::player(7));
    testing::resources(&mut state, 2, 150);
    let world = state.world();
    // Whole numbers, cut toward zero: 2 of 3 is 66, not 67.
    assert_eq!(label_text(world, Some((3, 100)), None, 20), "66");
    // At most 100, though the estimate is below what the server said.
    assert_eq!(label_text(world, Some((3, 100)), None, 21), "100");
    // No maximum, or a maximum of 0: "0", never an empty label.
    for estimate in [None, Some((0, 0))] {
        for kind in [20, 21] {
            assert_eq!(label_text(world, estimate, None, kind), "0", "{estimate:?}");
        }
    }
}

#[test]
fn the_players_pet_gauge_names_only_their_own_pet() {
    let mut state = OnlineState::new(true);
    testing::admit(&mut state, 1, testing::player(7));
    assert_eq!(gauge_text(state.world(), 16).0, "");
    // Another player's pet is not theirs.
    testing::spawn_entry(&mut state, 8, testing::pet(8, 9));
    assert_eq!(gauge_text(state.world(), 16).0, "");
    testing::spawn_entry(&mut state, 10, testing::pet(10, 7));
    assert_eq!(gauge_text(state.world(), 16).0, "Gabober");
    assert_eq!(fraction(state.world(), None, 16), Some(1.0));
}

/// A piece of a gauge, of this size.
fn gauge_piece(width: u32, height: u32) -> Piece {
    Piece {
        texture: "gauge.tga".into(),
        x: 0,
        y: 0,
        width,
        height,
    }
}

/// A gauge 90 by 30 at the window's corner, its bar started here.
fn test_gauge(look: eq_client_assets::sidl::GaugeLook, bar_left: f32, bar_offset: f32) -> Gauge {
    Gauge {
        area: Area {
            x: 0.0,
            y: 0.0,
            width: 90.0,
            height: 30.0,
        },
        eq_type: Some(1),
        look,
        fill_tint: None,
        draw_lines_fill: false,
        lines_fill_tint: None,
        text_color: None,
        text_offset: (0.0, 0.0),
        bar_offset,
        bar_left,
    }
}

// Local client coordinates from the two skins. Use the same strict edge
// test as pointer focus, including the integer row where the controls meet.
fn health_hit(app: &mut App, y: f32) -> Option<Entity> {
    use bevy::{math::Affine2, ui::UiGlobalTransform};
    let world = app.world_mut();
    world
        .query_filtered::<(Entity, &Node, &Visibility), With<crate::target::health::Health>>()
        .iter(world)
        .find_map(|(entity, node, visibility)| {
            let [Val::Px(x), Val::Px(top), Val::Px(w), Val::Px(h)] =
                [node.left, node.top, node.width, node.height]
            else {
                panic!("fixed gauge")
            };
            let size = Vec2::new(w, h);
            let transform =
                UiGlobalTransform::from(Affine2::from_translation(Vec2::new(x, top) + size * 0.5));
            (*visibility != Visibility::Hidden
                && ComputedNode { size, ..default() }.contains_point(transform, Vec2::new(55., y)))
            .then_some(entity)
        })
}

fn health_art(kind: u32, area: [f32; 4], offset: (f32, f32), art: (u32, u32)) -> (String, Element) {
    let [x, y, width, h] = area;
    let look = eq_client_assets::sidl::GaugeLook {
        background: Some(gauge_piece(art.0, art.1)),
        ..default()
    };
    (
        String::new(),
        Element::Gauge(Gauge {
            area: Area {
                x,
                y,
                width,
                height: h,
            },
            eq_type: Some(kind),
            text_offset: (0., -50.),
            ..test_gauge(look, offset.0, offset.1)
        }),
    )
}

fn edge_window(
    window: WindowId,
    class: u32,
    pieces: Vec<(String, Element)>,
) -> (
    App,
    std::sync::mpsc::Receiver<eq_client_core::ClientCommand>,
) {
    use bevy::ecs::system::RunSystemOnce;
    let mut app = crate::testing::app();
    let mut online = OnlineState::new(true);
    let mut player = testing::player(7);
    player.class = Some(class);
    testing::admit(&mut online, 1, player);
    let mut friend = testing::pet(9, 7);
    friend.name = "Friend".into();
    friend.kind = eq_client_core::SpawnKind::Player;
    friend.pet_owner = None;
    testing::spawn_entry(&mut online, 9, friend);
    testing::news(
        &mut online,
        [WorldEvent::Group(
            eq_client_core::group::GroupUpdate::Joined {
                member: "Friend".into(),
            },
        )],
    );
    let (sender, commands) = std::sync::mpsc::sync_channel(2);
    app.insert_resource(online)
        .insert_resource(crate::outbox::Outbox::new(Some(sender)))
        .add_systems(Update, (show, crate::target::input).chain());
    app.world_mut()
        .run_system_once(move |mut commands: Commands| {
            commands.spawn(Node::default()).with_children(|parent| {
                crate::window_skins::owner(window).skin.client_controls(
                    parent.target_entity(),
                    parent,
                    &pieces,
                );
            });
        })
        .unwrap();
    app.update();
    (app, commands)
}

fn select_at_edge(
    app: &mut App,
    control: Entity,
    commands: &std::sync::mpsc::Receiver<eq_client_core::ClientCommand>,
    spawn: u16,
) {
    use eq_client_core::{ClientCommand, targets::TargetCommand};
    crate::clicks::testing::click(app, control);
    let ClientCommand::Target(target) = commands.try_recv().unwrap() else {
        panic!("expected selection")
    };
    assert!(
        matches!(target.command, TargetCommand::Select { spawn_id: Some(id), .. } if id == spawn)
    );
    assert!(commands.try_recv().is_err());
}

#[test]
fn health_clicks_reach_the_last_row_until_the_pet_bar_is_shown() {
    use eq_client_core::options::Toggle;
    for (window, health, pet, bottom, limit) in [
        (
            WindowId::Group,
            health_art(11, [4., 8., 108., 26.], (0., 16.), (100, 10)),
            health_art(17, [8., 30., 108., 2.], (0., -2.), (100, 10)),
            34.,
            30.,
        ),
        (
            WindowId::Player,
            health_art(1, [4., 3., 108., 41.], (0., 31.), (100, 10)),
            health_art(16, [8., 41., 108., 2.], (0., -2.), (100, 10)),
            44.,
            41.,
        ),
        (
            WindowId::Group,
            health_art(11, [-2., 1., 124., 30.], (20., 10.), (104, 20)),
            health_art(17, [18., 28., 104., 10.], (0., 0.), (104, 10)),
            31.,
            28.,
        ),
    ] {
        let (mut app, commands) = edge_window(window, 1, vec![health, pet]);
        let (spawn, option) = if window == WindowId::Group {
            (9, Toggle::GroupPetBars)
        } else {
            (7, Toggle::PlayerPetBars)
        };
        assert_eq!(health_hit(&mut app, bottom), None);
        let control = health_hit(&mut app, bottom - 1.).expect("last health row without a pet");
        select_at_edge(&mut app, control, &commands, spawn);
        testing::spawn_entry(
            &mut app.world_mut().resource_mut::<OnlineState>(),
            10,
            testing::pet(10, spawn),
        );
        for enabled in [true, false, true] {
            app.world_mut()
                .resource_mut::<crate::options::OptionsState>()
                .options
                .set(option, enabled);
            app.update();
            let edge = if enabled { limit } else { bottom };
            assert_eq!(health_hit(&mut app, edge - 1.), Some(control));
            assert_eq!(health_hit(&mut app, edge), None);
            assert_eq!(health_hit(&mut app, edge + 0.5), None);
        }
    }
}

#[test]
fn health_clicks_stop_at_visible_mana_or_the_end_of_the_artwork() {
    for (class, bottom) in [(1, 41.), (2, 38.)] {
        let (mut app, commands) = edge_window(
            WindowId::Player,
            class,
            vec![
                health_art(1, [0., 0., 280., 57.], (20., 21.), (240, 20)),
                health_art(2, [20., 38., 240., 11.], (0., 0.), (240, 11)),
            ],
        );
        let control = health_hit(&mut app, bottom - 1.).expect("last health row");
        select_at_edge(&mut app, control, &commands, 7);
        assert_eq!(health_hit(&mut app, bottom), None);
        assert_eq!(health_hit(&mut app, bottom + 0.5), None);
    }
}

#[test]
fn health_clicks_have_no_gap_at_the_group_name_and_stop_at_the_next_painted_row() {
    let (mut app, _) = edge_window(
        WindowId::Group,
        2,
        vec![
            health_art(11, [-2., 1., 124., 30.], (20., 10.), (104, 20)),
            health_art(2, [18., 22., 104., 12.], (0., 6.), (104, 6)),
        ],
    );
    for row in 10_u8..28 {
        assert!(health_hit(&mut app, f32::from(row)).is_some(), "row {row}");
    }
    assert_eq!(health_hit(&mut app, 28.), None);
}

#[test]
fn health_clicks_respect_an_earlier_name_and_buttons_below_the_bar() {
    let mut next = health_art(1, [18., 22., 104., 18.], (0., 9.), (104, 6));
    let Element::Gauge(ref mut gauge) = next.1 else {
        unreachable!()
    };
    gauge.text_offset = (0., 3.);
    let mut button = buff_button(40.);
    button.area.x = 30.;
    button.area.y = 24.;
    for (piece, end) in [(next, 25.), ((String::new(), Element::Button(button)), 24.)] {
        let (mut app, _) = edge_window(
            WindowId::Group,
            2,
            vec![
                health_art(11, [-2., 1., 124., 30.], (20., 10.), (104, 20)),
                piece,
            ],
        );
        assert!(health_hit(&mut app, end - 1.).is_some());
        assert_eq!(health_hit(&mut app, end), None);
    }
}

#[test]
fn health_clicks_reach_the_authored_name_and_bar_without_covering_the_next_gauge() {
    use crate::windows::WindowId::{Group, Player};
    use bevy::ecs::system::RunSystemOnce;
    use eq_client_assets::sidl::GaugeLook;
    for (window, kind, x, y, width, height, offset, next) in [
        (Group, 11, 4., 8., 108., 26., 16., 30.),
        (Player, 1, 4., 3., 108., 41., 31., 41.),
        (Group, 11, -2., 1., 124., 30., 10., 28.),
        (Player, 1, 0., 0., 280., 57., 21., 38.),
    ] {
        let mut app = crate::testing::app();
        let member = (window == Group).then_some(0);
        let piece = |id, top, span, size, bar_left| {
            let gauge = Gauge {
                eq_type: Some(id),
                area: Area {
                    x,
                    y: top,
                    width: span,
                    height: size,
                },
                ..test_gauge(GaugeLook::default(), bar_left, offset)
            };
            (String::new(), Element::Gauge(gauge))
        };
        let pieces = [
            piece(kind, y, width, height, 0.),
            piece(kind, 0., 8000., 20., -2000.),
            piece(if window == Group { 17 } else { 2 }, next, width, 2., 0.),
        ];
        let owner = crate::window_skins::owner(window);
        app.world_mut()
            .run_system_once(move |mut commands: Commands| {
                commands.spawn(Node::default()).with_children(|parent| {
                    owner
                        .skin
                        .client_controls(parent.target_entity(), parent, &pieces);
                });
            })
            .unwrap();
        let world = app.world_mut();
        let mut controls =
            world.query::<(&crate::script::Named, &Node, &Visibility, &Interaction)>();
        assert_eq!(controls.iter(world).count(), 2);
        for (name, top, bottom) in [(true, y, y + offset), (false, y + offset - 1., next)] {
            let target = crate::script::ClickTarget::Health { member, name };
            let (_, node, visible, state) = controls
                .iter(world)
                .find(|(label, ..)| label.0 == target)
                .unwrap();
            assert_eq!((node.left, node.top), (Val::Px(x), Val::Px(top)));
            assert_eq!(
                (node.width, node.height),
                (Val::Px(width), Val::Px(bottom - top))
            );
            assert_eq!(
                *visible,
                if member.is_some() {
                    Visibility::Hidden
                } else {
                    Visibility::Inherited
                }
            );
            assert_eq!(*state, Interaction::None);
        }
    }
}

#[test]
fn a_gauges_pieces_keep_their_own_sizes_from_where_the_skin_starts_the_bar() {
    use eq_client_assets::sidl::GaugeLook;
    let area = |x, y, width, height| Area {
        x,
        y,
        width,
        height,
    };
    // Its ends either side of the bar, and the bar as long as its
    // background, though the gauge is longer.
    let ended = GaugeLook {
        background: Some(gauge_piece(60, 8)),
        fill: Some(gauge_piece(60, 8)),
        lines: Some(gauge_piece(60, 8)),
        lines_fill: None,
        cap_left: Some(gauge_piece(3, 8)),
        cap_right: Some(gauge_piece(3, 8)),
    };
    assert_eq!(
        bar_parts(&test_gauge(ended, 2.0, 20.0)),
        BarParts {
            left: Some(area(2.0, 20.0, 3.0, 8.0)),
            bar: area(5.0, 20.0, 60.0, 8.0),
            right: Some(area(65.0, 20.0, 3.0, 8.0)),
        }
    );
    // A fill alone, started before the gauge: the gauge shows the part
    // of it past its own left edge.
    let fill = GaugeLook {
        fill: Some(gauge_piece(60, 6)),
        ..GaugeLook::default()
    };
    assert_eq!(
        bar_parts(&test_gauge(fill, -20.0, 0.0)),
        BarParts {
            left: None,
            bar: area(-20.0, 0.0, 60.0, 6.0),
            right: None,
        }
    );
    // Nothing to draw.
    assert_eq!(
        bar_parts(&test_gauge(GaugeLook::default(), 0.0, 16.0)).bar,
        area(0.0, 16.0, 0.0, 0.0)
    );
}

#[test]
fn a_gauge_cuts_off_what_lies_outside_it() {
    use bevy::ecs::system::RunSystemOnce;
    use eq_client_assets::sidl::GaugeLook;
    // A thin pet line whose bar starts above it and whose text the skin
    // puts far above it.
    let line = Gauge {
        area: Area {
            x: 4.0,
            y: 30.0,
            width: 70.0,
            height: 2.0,
        },
        eq_type: Some(16),
        text_offset: (0.0, -40.0),
        ..test_gauge(
            GaugeLook {
                background: Some(gauge_piece(60, 8)),
                fill: Some(gauge_piece(60, 8)),
                ..GaugeLook::default()
            },
            0.0,
            -3.0,
        )
    };
    let inside = Area {
        x: 0.0,
        y: 0.0,
        width: 100.0,
        height: 50.0,
    };
    let mut app = App::new();
    app.init_resource::<crate::sheets::Sheets>()
        .init_resource::<Assets<Image>>()
        .init_resource::<crate::skin::UiSkin>()
        .insert_resource(crate::ViewerSettings(crate::ViewerConfig::default()));
    app.world_mut()
        .run_system_once(move |mut commands: Commands, mut art: crate::sheets::Art| {
            commands.spawn(Node::default()).with_children(|window| {
                let player = crate::window_skins::owner(WindowId::Player);
                gauge(window, &mut art, &line, &inside, player);
            });
        })
        .unwrap();
    let world = app.world_mut();
    let pieces: Vec<(Entity, Shows, Node)> = world
        .query::<(Entity, &Shows, &Node)>()
        .iter(world)
        .map(|(entity, shows, node)| (entity, *shows, node.clone()))
        .collect();
    let find = |wanted: Shows| {
        pieces
            .iter()
            .find(|(_, shows, _)| *shows == wanted)
            .cloned()
            .unwrap()
    };
    // The gauge cuts off what lies outside its box, its text included;
    // it hides while the player has no pet.
    let (root, _, root_node) = find(Shows::PetBar(
        16,
        eq_client_core::options::Toggle::PlayerPetBars,
    ));
    assert_eq!(root_node.overflow, Overflow::clip());
    assert_eq!(world.get::<Visibility>(root), Some(&Visibility::Hidden));
    // The text is drawn last, over the bar.
    let (text, ..) = find(Shows::GaugeText(16));
    assert_eq!(world.get::<Children>(root).unwrap().last(), Some(&text));
    // The bar keeps its pieces' size from where the skin starts it, so
    // only its rows inside the line show.
    let (fill, _, fill_node) = find(Shows::Fill(16));
    assert_eq!(fill_node.height, px(8));
    let bar = world.get::<ChildOf>(fill).unwrap().parent();
    let bar_node = world.get::<Node>(bar).unwrap();
    assert_eq!(world.get::<ChildOf>(bar).unwrap().parent(), root);
    assert_eq!(
        (bar_node.left, bar_node.top, bar_node.width, bar_node.height),
        (px(0), px(-3), px(60), px(8))
    );
}

/// Draws these gauges into this window, in their order.
fn draw_gauges(app: &mut App, window: WindowId, gauges: Vec<Gauge>) {
    use bevy::ecs::system::RunSystemOnce;
    let inside = Area {
        x: 0.0,
        y: 0.0,
        width: 200.0,
        height: 50.0,
    };
    let owner = crate::window_skins::owner(window);
    app.world_mut()
        .run_system_once(move |mut commands: Commands, mut art: crate::sheets::Art| {
            commands.spawn(Node::default()).with_children(|window| {
                for each in &gauges {
                    gauge(window, &mut art, each, &inside, owner);
                }
            });
        })
        .unwrap();
}

#[test]
fn the_lines_fill_layer_is_created_only_when_the_skin_enables_it() {
    let mut app = crate::testing::app();
    let mut enabled = test_gauge(
        eq_client_assets::sidl::GaugeLook {
            fill: Some(gauge_piece(90, 8)),
            lines_fill: Some(gauge_piece(90, 3)),
            ..default()
        },
        0.0,
        0.0,
    );
    enabled.eq_type = Some(4);
    enabled.draw_lines_fill = true;
    let mut disabled = enabled.clone();
    disabled.draw_lines_fill = false;
    draw_gauges(&mut app, WindowId::Group, vec![enabled, disabled]);
    let world = app.world_mut();
    assert_eq!(
        world
            .query::<&Shows>()
            .iter(world)
            .filter(|shows| **shows == Shows::LinesFill(4))
            .count(),
        1
    );
    assert_eq!(gauge_fills(world).len(), 2);
}

#[test]
fn a_target_gauge_name_parked_outside_its_box_stays_hidden() {
    let mut app = crate::testing::app();
    draw_gauges(
        &mut app,
        WindowId::Player,
        [8.0, -100.0, 200.0]
            .into_iter()
            .map(|x| Gauge {
                eq_type: Some(6),
                text_offset: (x, 0.0),
                ..test_gauge(default(), 0.0, 16.0)
            })
            .collect(),
    );
    let world = app.world_mut();
    assert_eq!(
        world
            .query::<&Shows>()
            .iter(world)
            .filter(|shows| **shows == Shows::GaugeText(6))
            .count(),
        1,
    );
}

/// Each gauge's fill, with the bar it lies in and the gauge's root.
fn gauge_fills(world: &mut World) -> Vec<(Entity, Entity, Entity)> {
    let fills: Vec<Entity> = world
        .query::<(Entity, &Shows)>()
        .iter(world)
        .filter(|(_, shows)| matches!(shows, Shows::Fill(_)))
        .map(|(entity, _)| entity)
        .collect();
    fills
        .into_iter()
        .map(|fill| {
            let bar = world.get::<ChildOf>(fill).unwrap().parent();
            let root = world.get::<ChildOf>(bar).unwrap().parent();
            (fill, bar, root)
        })
        .collect()
}

#[test]
fn embedded_target_cast_gauge_uses_native_remaining_time_without_changing_other_dialects() {
    use crate::online::{OnlineState, testing};
    use bevy::ecs::system::RunSystemOnce;
    use eq_client_core::{GameDialect, SpellUpdate, WorldEvent};
    use std::time::{Duration, Instant};
    let mut gauge = test_gauge(
        eq_client_assets::sidl::GaugeLook {
            fill: Some(gauge_piece(240, 11)),
            ..default()
        },
        0.0,
        0.0,
    );
    gauge.area = Area {
        x: 20.0,
        y: 43.0,
        width: 240.0,
        height: 11.0,
    };
    gauge.eq_type = Some(7);
    for dialect in [GameDialect::Titanium, GameDialect::EqMac, GameDialect::Rof2] {
        let mut app = crate::testing::app();
        draw_gauges(&mut app, WindowId::Group, vec![gauge.clone()]);
        let mut online = OnlineState::new(true);
        let mut world = eq_client_core::world::ClientWorld::default();
        world.carry_as(dialect);
        testing::set_world(&mut online, world);
        testing::admit(&mut online, 1, testing::player(7));
        let start = Instant::now();
        testing::news_at(
            &mut online,
            [WorldEvent::Spell(SpellUpdate::Began {
                caster_id: 7,
                spell_id: 14,
                duration_ms: 1500,
            })],
            start,
        );
        let [(fill, _, root)] = gauge_fills(app.world_mut())[..] else {
            panic!("one embedded fill")
        };
        assert_eq!(app.world().get::<Node>(root).unwrap().left, px(20));
        for ms in [0, 750, 1500, 1501] {
            let ratio = crate::readouts::fraction_at(
                online.world(),
                None,
                7,
                start + Duration::from_millis(ms),
            )
            .unwrap();
            app.world_mut()
                .run_system_once(move |mut fills: Query<&mut Node>| {
                    crate::readouts::fill_to(&mut fills.get_mut(fill).unwrap(), None, ratio);
                })
                .unwrap();
            let expected = if dialect == GameDialect::Titanium {
                if ms == 0 {
                    100.0
                } else if ms == 750 {
                    50.0
                } else {
                    0.0
                }
            } else if ms == 0 {
                0.0
            } else if ms == 750 {
                50.0
            } else {
                100.0
            };
            assert_eq!(
                app.world().get::<Node>(fill).unwrap().width,
                percent(expected)
            );
            assert!(online.world().casting().holds_actions());
        }
    }
}

/// A length in pixels.
fn pixels(value: Val) -> f32 {
    let Val::Px(pixels) = value else {
        panic!("{value:?} is not in pixels");
    };
    pixels
}

#[test]
fn a_gauge_started_left_of_its_box_stays_cut_unless_its_fill_is_wider() {
    use eq_client_assets::sidl::GaugeLook;
    // Started a pixel left of its box, its fill as wide as the box.
    let lone = test_gauge(
        GaugeLook {
            background: Some(gauge_piece(90, 8)),
            fill: Some(gauge_piece(90, 8)),
            ..GaugeLook::default()
        },
        -1.0,
        0.0,
    );
    assert_eq!(Step::of(&lone, &bar_parts(&lone)), None);
    let mut app = crate::testing::app();
    draw_gauges(&mut app, WindowId::Group, vec![lone]);
    let world = app.world_mut();
    let fills = gauge_fills(world);
    let [(fill, _, root)] = fills[..] else {
        panic!("one fill: {fills:?}");
    };
    assert_eq!(world.get::<Node>(root).unwrap().overflow, Overflow::clip());
    assert_eq!(world.get::<Step>(fill), None);
}

#[test]
fn a_steps_fill_alone_crosses_its_box_from_the_bars_start() {
    use eq_client_assets::sidl::GaugeLook;
    // A box 90 wide whose bar starts 30 to its left, after a 3 wide end,
    // with a fill 120 long, wider than the box, and text, a background,
    // lines and ends.
    let step = Gauge {
        text_offset: (-30.0, 0.0),
        ..test_gauge(
            GaugeLook {
                background: Some(gauge_piece(120, 8)),
                fill: Some(gauge_piece(120, 8)),
                lines: Some(gauge_piece(120, 8)),
                lines_fill: None,
                cap_left: Some(gauge_piece(3, 8)),
                cap_right: Some(gauge_piece(3, 8)),
            },
            -33.0,
            0.0,
        )
    };
    assert_eq!(
        Step::of(&step, &bar_parts(&step)),
        Some(Step { from: 0.25 })
    );
    let mut app = crate::testing::app();
    draw_gauges(&mut app, WindowId::Group, vec![step]);
    let world = app.world_mut();
    let fills = gauge_fills(world);
    let [(fill, bar, root)] = fills[..] else {
        panic!("one fill: {fills:?}");
    };
    // The fill lies in the gauge, cut only above and below, in a bar
    // started where the skin starts it.
    assert_eq!(world.get::<Step>(fill), Some(&Step { from: 0.25 }));
    assert_eq!(
        world.get::<Node>(root).unwrap().overflow,
        Overflow::clip_y()
    );
    let bar_node = world.get::<Node>(bar).unwrap();
    assert_eq!((bar_node.left, bar_node.width), (px(-30), px(120)));
    // Everything else lies in a node cut at the box: the background and the
    // ends under the fill, the lines and the text over it.
    let layers = world.get::<Children>(root).unwrap().to_vec();
    let [under, middle, over] = layers[..] else {
        panic!("three layers: {layers:?}");
    };
    assert_eq!(middle, bar);
    for cut in [under, over] {
        let node = world.get::<Node>(cut).unwrap();
        assert_eq!(node.overflow, Overflow::clip());
        assert_eq!(
            (node.left, node.top, node.width, node.height),
            (px(0), px(0), px(90), px(30))
        );
    }
    let text = world
        .query::<(Entity, &Shows)>()
        .iter(world)
        .find(|(_, shows)| **shows == Shows::GaugeText(1))
        .map(|(entity, _)| entity)
        .unwrap();
    assert_eq!(world.get::<Children>(over).unwrap().last(), Some(&text));
}

#[test]
fn a_bar_coloured_in_steps_takes_the_colour_of_the_highest_step_reached() {
    use eq_client_assets::sidl::GaugeLook;
    // A bar 50 long at the window's x 10, coloured in five steps as the
    // Velious skin builds its hit point bars (made-up numbers): a gauge
    // over the whole bar, then one per further fifth, its box from there
    // to the bar's end and its fill, 50 long, started at the bar's start.
    let steps: Vec<Gauge> = (0..5u8)
        .map(|step| {
            let start = 10.0 * f32::from(step);
            Gauge {
                area: Area {
                    x: 10.0 + start,
                    y: 4.0,
                    width: 50.0 - start,
                    height: 6.0,
                },
                ..test_gauge(
                    GaugeLook {
                        fill: Some(gauge_piece(50, 6)),
                        ..GaugeLook::default()
                    },
                    -start,
                    0.0,
                )
            }
        })
        .collect();
    // The steps whose fills draw at this hit point percent. Each one
    // draws from the bar's start to the level, and later gauges draw
    // over earlier ones, so the highest step drawn colours it all.
    let drawn = |level: u8| {
        let mut app = crate::testing::app();
        let mut online = OnlineState::new(true);
        let mut player = testing::player(7);
        player.hp_percent = Some(level);
        testing::admit(&mut online, 1, player);
        app.insert_resource(online).add_systems(Update, show);
        draw_gauges(&mut app, WindowId::Group, steps.clone());
        app.update();
        let world = app.world_mut();
        let mut drawn = Vec::new();
        for (fill, bar, root) in gauge_fills(world) {
            let fill = world.get::<Node>(fill).unwrap();
            let place = pixels(world.get::<Node>(root).unwrap().left);
            let start = place + pixels(world.get::<Node>(bar).unwrap().left);
            let Val::Percent(width) = fill.width else {
                panic!("{:?}", fill.width);
            };
            assert!((start - 10.0).abs() < 0.001, "{start}");
            assert!((width - f32::from(level)).abs() < 0.001, "{width}");
            if fill.display != Display::None {
                let step = [10.0, 20.0, 30.0, 40.0, 50.0]
                    .iter()
                    .position(|at: &f32| (place - at).abs() < 0.001)
                    .unwrap();
                drawn.push(step);
            }
        }
        drawn.sort_unstable();
        drawn
    };
    // 70%: three steps draw, the third on top.
    assert_eq!(drawn(70), [0, 1, 2, 3]);
    // At an exact step, the lower colour shows.
    assert_eq!(drawn(60), [0, 1, 2]);
    assert_eq!(drawn(100), [0, 1, 2, 3, 4]);
    assert_eq!(drawn(21), [0, 1]);
    assert_eq!(drawn(10), [0]);
    assert_eq!(drawn(0), [0]);
}

#[test]
fn group_buttons_run_the_group_commands_and_answer_in_their_places() {
    // Each runs what the Actions window's button runs; Decline disbands,
    // which declines the invitation waiting.
    assert_eq!(does("InviteButton", WindowId::Group), said("/invite"));
    assert_eq!(does("FollowButton", WindowId::Group), said("Follow"));
    assert_eq!(does("DisbandButton", WindowId::Group), said("/disband"));
    assert_eq!(does("DeclineButton", WindowId::Group), said("/disband"));
    // Looking For Group is left out.
    assert_eq!(does("LFGButton", WindowId::Group), said("LeftOut"));
    // In the group window, Follow and Decline take Invite's and
    // Disband's places while an invitation waits.
    let twin = |id, owner| bound(id, owner).unwrap().twin;
    assert_eq!(
        twin("FollowButton", crate::window_skins::owner(WindowId::Group)),
        Some(Shows::WhileInvited(true))
    );
    assert_eq!(
        twin("DisbandButton", crate::window_skins::owner(WindowId::Group)),
        Some(Shows::WhileInvited(false))
    );
    assert_eq!(
        twin(
            "FollowButton",
            crate::window_skins::owner(WindowId::ActionsWindow)
        ),
        None
    );
}

#[test]
fn raid_find_pc_uses_the_member_button() {
    assert_eq!(does("RAID_FindPCButton", WindowId::Raid), said("RaidFind"));
}

#[test]
fn raid_delegation_buttons_bind_their_own_roles() {
    use crate::raid::RaidAction;
    use eq_client_core::raid::delegation::Role;
    for (id, role) in [
        ("RAID_MainAssistButton", Role::MainAssist),
        ("RAID_MarkNPCButton", Role::MarkNpc),
    ] {
        assert_eq!(does(id, WindowId::Raid), said(RaidAction::Delegate(role)));
    }
}

#[test]
fn raid_buttons_run_the_raid_commands_and_the_labels_count_the_raid() {
    use crate::raid::RaidAction;
    use eq_client_core::raid::{RaidMember, RaidUpdate};
    let raid = |id| does(id, WindowId::Raid);
    assert_eq!(raid("RAID_InviteButton"), said("/raidinvite"));
    assert_eq!(raid("RAID_AcceptButton"), said("/raidaccept"));
    assert_eq!(raid("RAID_DeclineButton"), said("/raiddecline"));
    let action = |id| does(id, WindowId::Raid);
    assert_eq!(action("RAID_DisbandButton"), said(RaidAction::Disband));
    assert_eq!(action("RAID_UnlockButton"), said(RaidAction::Lock(false)));
    assert_eq!(action("RAID_Group1Button"), said(RaidAction::Move(Some(0))));
    assert_eq!(
        action("RAID_Group12Button"),
        said(RaidAction::Move(Some(11)))
    );
    assert_eq!(action("RAID_Group13Button"), said("Nothing"));
    assert_eq!(action("RAID_NoGroupButton"), said(RaidAction::Move(None)));
    assert_eq!(
        action("RAID_MakeLeaderButton"),
        said(RaidAction::MakeLeader)
    );
    // No server type takes a group leader's mark.
    assert_eq!(
        does("RAID_RemoveLeaderButton", WindowId::Raid),
        said(("Unoffered", eq_client_core::Capability::RaidGroupLeaders))
    );
    assert_eq!(
        does("RAID_AddLooterButton", WindowId::Raid),
        said(RaidAction::Looter(true))
    );
    // Accept and Decline take Invite's and Disband's places while an
    // invitation waits, and Unlock takes Lock's while the raid is locked.
    let twin = |id| {
        bound(id, crate::window_skins::owner(WindowId::Raid))
            .unwrap()
            .twin
    };
    assert_eq!(
        twin("RAID_AcceptButton"),
        Some(Shows::WhileRaidInvited(true))
    );
    assert_eq!(
        twin("RAID_DisbandButton"),
        Some(Shows::WhileRaidInvited(false))
    );
    assert_eq!(
        twin("RAID_UnlockButton"),
        Some(Shows::WhileRaidLocked(true))
    );
    assert_eq!(
        window_label(WindowId::Raid, "RAID_PlayerCountLabel"),
        Some(said(Shows::RaidCount))
    );
    assert_eq!(
        window_label(WindowId::Raid, "RAID_LevelAverageLabel"),
        Some(said(Shows::RaidLevel))
    );
    assert_eq!(window_label(WindowId::Raid, "RAID_PlayerListLabel"), None);
    // Nought outside a raid; then the members and their average level.
    let mut state = OnlineState::new(true);
    testing::admit(&mut state, 1, testing::player(7));
    assert_eq!(raid_text(Shows::RaidCount, state.world()), "0");
    assert_eq!(raid_text(Shows::RaidLevel, state.world()), "0");
    let member = |name: &str, level| {
        WorldEvent::Raid(RaidUpdate::Added(RaidMember {
            name: name.into(),
            group: None,
            class: 1,
            level,
            group_leader: false,
        }))
    };
    testing::news(
        &mut state,
        [
            WorldEvent::Raid(RaidUpdate::Invited {
                inviter: "Leader".into(),
            }),
            WorldEvent::Raid(RaidUpdate::Created {
                leader: "Leader".into(),
            }),
            member("Leader", 30),
            member("Example", 5),
        ],
    );
    assert_eq!(raid_text(Shows::RaidCount, state.world()), "2");
    assert_eq!(raid_text(Shows::RaidLevel, state.world()), "17");
    // In the raid, no invitation waits: Invite and Disband show.
    let shown = |shows| shown_now(shows, state.world(), &crate::trade::TradeState::default());
    assert_eq!(shown(Shows::WhileRaidInvited(false)), Some(true));
    assert_eq!(shown(Shows::WhileRaidInvited(true)), Some(false));
    assert_eq!(shown(Shows::WhileRaidLocked(false)), Some(true));
}

#[test]
fn the_cursor_attachment_is_its_box_and_its_first_pictures_place() {
    let piece = Piece {
        texture: "sample.tga".into(),
        x: 0,
        y: 0,
        width: 40,
        height: 40,
    };
    let image = |name: &str, x: f32| {
        (
            name.to_owned(),
            Element::Image {
                id: Some(name.to_owned()),
                area: Area {
                    x,
                    y: 5.0,
                    width: 40.0,
                    height: 40.0,
                },
                piece: Some(piece.clone()),
            },
        )
    };
    let mut screen = Screen {
        sizable: eq_client_assets::sidl::Sizable::Omitted,
        name: "CursorAttachment".into(),
        title: None,
        title_color: None,
        font: None,
        area: Area {
            x: 0.0,
            y: 0.0,
            width: 50.0,
            height: 50.0,
        },
        template: None,
        title_bar: None,
        border: false,
        tooltip: None,
        pieces: vec![image("CA_Anim2", 9.0), image("CA_Anim", 5.0)],
        tab_frame: None,
        transparent: false,
    };
    let gold = Some(piece.clone());
    let place = cursor_place(&screen, [None, gold.clone(), None, None]).unwrap();
    assert_eq!(place.size, Vec2::splat(50.0));
    assert_eq!(
        place.icon,
        Area {
            x: 5.0,
            y: 5.0,
            width: 40.0,
            height: 40.0,
        }
    );
    assert_eq!(place.coin(Coin::Gold), gold.as_ref());
    assert_eq!(place.coin(Coin::Copper), None);
    // A screen without the picture's place draws no attachment.
    screen.pieces.truncate(1);
    assert_eq!(cursor_place(&screen, Default::default()), None);
}

#[test]
fn authored_raid_dump_button_uses_the_existing_local_file_request() {
    assert_eq!(does("RAID_DumpButton", WindowId::Raid), said("RaidDump"));
    let mut app = crate::testing::app();
    let button = app
        .world_mut()
        .spawn((Button, Interaction::None, crate::raid::DumpButton))
        .id();
    app.add_systems(Update, crate::raid::dump);
    crate::clicks::testing::click(&mut app, button);
    assert_eq!(
        crate::chat::commands::testing::waiting(&app),
        Some(&crate::output_file::Asked::Write(
            crate::output_file::Dump::Raid,
            None
        ))
    );
}

#[test]
fn authored_raid_class_buttons_use_the_real_color_picker_and_remain_window_scoped() {
    assert_eq!(
        does("RAIDOPTIONS_ClassColor13", WindowId::RaidOptions),
        said(("RaidClass", 13))
    );
    assert_eq!(
        does("RAIDOPTIONS_ClassColor13", WindowId::Raid),
        said("Nothing")
    );
    assert_eq!(
        does("RAIDOPTIONS_ClassColor16", WindowId::RaidOptions),
        said("Nothing")
    );
}

struct TargetHpGauge {
    app: App,
    fill: Entity,
    image: Entity,
    label: Entity,
    lines: Entity,
    line_image: Entity,
    sent: std::sync::mpsc::Receiver<eq_client_core::ClientCommand>,
}

fn target_hp_gauge() -> TargetHpGauge {
    use bevy::ecs::system::RunSystemOnce;
    let mut app = crate::testing::app();
    app.world_mut()
        .resource_mut::<crate::ViewerSettings>()
        .0
        .eq_directory = Some("synthetic-gauge".into());
    let mut online = OnlineState::new(true);
    testing::admit(&mut online, 1, testing::player(7));
    let (tx, sent) = std::sync::mpsc::sync_channel(2);
    app.insert_resource(online)
        .insert_resource(crate::outbox::Outbox::new(Some(tx)))
        .add_systems(Update, show);
    crate::sheets::testing::sheet(
        &mut app,
        "gauge.tga",
        image::RgbaImage::from_pixel(90, 8, image::Rgba([255; 4])),
    );
    app.world_mut()
        .run_system_once(|mut commands: Commands, mut art: crate::sheets::Art| {
            let mut target = test_gauge(
                eq_client_assets::sidl::GaugeLook {
                    fill: Some(gauge_piece(90, 8)),
                    lines_fill: Some(gauge_piece(90, 8)),
                    ..default()
                },
                0.0,
                0.0,
            );
            target.eq_type = Some(6);
            target.fill_tint = Some([20, 40, 60]);
            target.draw_lines_fill = true;
            target.lines_fill_tint = Some([80, 60, 40]);
            commands.spawn(Node::default()).with_children(|ui| {
                gauge(
                    ui,
                    &mut art,
                    &target,
                    &Area {
                        x: 0.0,
                        y: 0.0,
                        width: 90.0,
                        height: 30.0,
                    },
                    crate::window_skins::owner(WindowId::Target),
                );
            });
        })
        .unwrap();
    let world = app.world_mut();
    let fill = world
        .query::<(Entity, &Shows)>()
        .iter(world)
        .find(|(_, shows)| **shows == Shows::Fill(6))
        .unwrap()
        .0;
    let lines = world
        .query::<(Entity, &Shows)>()
        .iter(world)
        .find(|(_, shows)| **shows == Shows::LinesFill(6))
        .unwrap()
        .0;
    let image = world.get::<Children>(fill).unwrap()[0];
    let line_image = world.get::<Children>(lines).unwrap()[0];
    let label = world.spawn((Shows::Label(29), Text::default())).id();
    TargetHpGauge {
        app,
        fill,
        image,
        label,
        lines,
        line_image,
        sent,
    }
}

fn skin_target(gauge: &mut TargetHpGauge, revision: u64, spawn_id: Option<u16>, available: bool) {
    testing::news(
        &mut gauge.app.world_mut().resource_mut::<OnlineState>(),
        [WorldEvent::TargetAnswer(Admitted {
            session_id: 1,
            event: eq_client_core::targets::TargetAnswer::Changed {
                request_id: 0,
                state: eq_client_core::targets::TargetState {
                    revision,
                    spawn_id,
                    available,
                },
            },
        })],
    );
}

fn skin_hp(gauge: &mut TargetHpGauge, current: i32, maximum: i32) {
    testing::news(
        &mut gauge.app.world_mut().resource_mut::<OnlineState>(),
        [WorldEvent::HitPoints {
            spawn_id: 7,
            current,
            maximum,
            items: eq_client_core::ItemHitPoints::LeftOut,
        }],
    );
}

fn check_skin_hp(gauge: &TargetHpGauge, width: f32, color: Color, label: &str) {
    let world = gauge.app.world();
    let Val::Percent(actual) = world.get::<Node>(gauge.fill).unwrap().width else {
        panic!("percentage fill");
    };
    assert!((actual - width).abs() < 0.0001, "{actual} != {width}");
    assert_eq!(world.get::<ImageNode>(gauge.image).unwrap().color, color);
    assert_eq!(world.get::<Text>(gauge.label).unwrap().0, label);
    assert!(gauge.sent.try_recv().is_err());
}

#[test]
fn self_target_skin_gauge_reuses_the_own_reserve_and_line_fill_with_true_percent_text() {
    let mut view = target_hp_gauge();
    testing::news(
        &mut view.app.world_mut().resource_mut::<OnlineState>(),
        [WorldEvent::Inventory(
            eq_client_core::inventory::InventoryUpdate::Snapshot(Vec::new()),
        )],
    );
    skin_target(&mut view, 1, Some(7), true);
    assert!(
        view.app
            .world()
            .resource::<OnlineState>()
            .world()
            .spawn(7)
            .is_none()
    );
    let normal = Color::srgb_u8(20, 40, 60);
    for (current, maximum, width, color, label) in [
        (-3, 75, 70.0, Color::srgb_u8(128, 0, 128), "0"),
        (-3, 100, 80.0, Color::srgb_u8(128, 0, 128), "0"),
        (-1, 23, 67.0, Color::srgb_u8(128, 0, 128), "0"),
        (-2, 23, 24.0, Color::srgb_u8(128, 0, 128), "0"),
        (-3, 23, 0.0, Color::srgb_u8(128, 0, 128), "0"),
        (-3, 1000, 0.0, normal, "0"),
        (-2, 1000, 100.0, Color::srgb_u8(128, 0, 0), "0"),
        (0, 100, 0.0, normal, "0"),
        (25, 100, 25.0, normal, "25"),
    ] {
        skin_hp(&mut view, current, maximum);
        view.app.update();
        check_skin_hp(&view, width, color, label);
        let world = view.app.world().resource::<OnlineState>().world();
        assert_eq!(fraction(world, None, 6), fraction(world, None, 1));
        let expected_lines = fraction(world, None, 1).map_or(0.0, |_| {
            let v = i32::from(world.hit_point_gauge().unwrap().value());
            let v = if v <= -10 { 1100 + 10 * v } else { v };
            f32::from(i16::try_from((v - 1).max(0) % 200).unwrap()) / 200.0
        }) * 100.0;
        let Val::Percent(lines) = view.app.world().get::<Node>(view.lines).unwrap().width else {
            panic!("line percentage");
        };
        assert!((lines - expected_lines).abs() < 0.0001);
        let expected_tint = if world.hit_point_gauge().unwrap().value() <= -10 {
            Color::srgb_u8(192, 192, 192)
        } else {
            Color::srgb_u8(80, 60, 40)
        };
        assert_eq!(
            view.app
                .world()
                .get::<ImageNode>(view.line_image)
                .unwrap()
                .color,
            expected_tint
        );
        assert!(!world.is_dead());
    }
}

#[test]
fn self_target_skin_reserve_clears_on_other_unknown_unavailable_and_real_death() {
    let mut view = target_hp_gauge();
    let normal = Color::srgb_u8(20, 40, 60);
    skin_target(&mut view, 1, Some(7), true);
    testing::news(
        &mut view.app.world_mut().resource_mut::<OnlineState>(),
        [WorldEvent::HealthPercent {
            spawn_id: 7,
            percent: 31,
        }],
    );
    view.app.update();
    check_skin_hp(&view, 31.0, normal, "31");
    skin_hp(&mut view, -3, 0);
    view.app.update();
    check_skin_hp(&view, 31.0, normal, "31");
    skin_hp(&mut view, -3, 100);
    view.app.update();
    check_skin_hp(&view, 80.0, Color::srgb_u8(128, 0, 128), "0");
    testing::spawn_entry(
        &mut view.app.world_mut().resource_mut::<OnlineState>(),
        9,
        testing::pet(9, 0),
    );
    testing::news(
        &mut view.app.world_mut().resource_mut::<OnlineState>(),
        [WorldEvent::HealthPercent {
            spawn_id: 9,
            percent: 42,
        }],
    );
    skin_target(&mut view, 2, Some(9), true);
    view.app.update();
    check_skin_hp(&view, 42.0, normal, "42");
    skin_target(&mut view, 3, Some(7), true);
    view.app.update();
    check_skin_hp(&view, 80.0, Color::srgb_u8(128, 0, 128), "0");
    skin_target(&mut view, 4, Some(7), false);
    view.app.update();
    check_skin_hp(&view, 0.0, normal, "0");
    skin_target(&mut view, 5, None, true);
    view.app.update();
    check_skin_hp(&view, 0.0, normal, "");
    skin_target(&mut view, 6, Some(7), true);
    testing::news(
        &mut view.app.world_mut().resource_mut::<OnlineState>(),
        [WorldEvent::ZoningAnswer(Admitted {
            session_id: 1,
            event: eq_client_core::ZoningAnswer::DeathBind,
        })],
    );
    skin_hp(&mut view, 25, 100);
    view.app.update();
    assert!(view.app.world().resource::<OnlineState>().world().is_dead());
    assert!(
        view.app
            .world()
            .resource::<OnlineState>()
            .world()
            .target()
            .selected
            .is_none()
    );
    check_skin_hp(&view, 0.0, normal, "");
    testing::admit(
        &mut view.app.world_mut().resource_mut::<OnlineState>(),
        2,
        testing::player(8),
    );
    skin_target(&mut view, 7, Some(7), true); // helper's old session is intentionally stale
    view.app.update();
    check_skin_hp(&view, 0.0, normal, "");
}

/// A drop-down of two choices that keeps none.
#[derive(Debug)]
struct Pick;

impl Chooses for Pick {
    fn listed(&self, _: &[String]) -> Vec<String> {
        vec!["One".into(), "Two".into()]
    }

    fn choose(&self, _: &mut World, _: usize, _: &str) {}

    fn chosen(&self, _: &World, _: &DropDown) -> Option<String> {
        None
    }
}

/// Another page chosen over a drop-down, or its window hidden, closes its
/// open list, so it isn't still open when the page or window comes back.
#[test]
fn an_open_list_closes_when_its_page_or_window_is_hidden() {
    let mut app = crate::testing::app();
    app.add_systems(Update, (drop_downs, open_lists).chain());
    let window = app.world_mut().spawn(Node::default()).id();
    let page = app
        .world_mut()
        .spawn((Node::default(), ChildOf(window)))
        .id();
    app.world_mut()
        .commands()
        .entity(page)
        .with_children(|page| {
            let id = SkinId {
                window: WindowId::Options,
                id: "Pick".into(),
            };
            plain_drop_down(page, id, Pick, Node::default());
        });
    app.world_mut().flush();
    let drop_down = app.world().get::<Children>(page).unwrap()[0];
    let open = |app: &mut App| {
        let world = app.world_mut();
        world.query::<&DropDownChoice>().iter(world).count() > 0
    };
    let show = |app: &mut App, holder, display| {
        app.world_mut().get_mut::<Node>(holder).unwrap().display = display;
        app.update();
    };
    for holder in [page, window] {
        crate::clicks::testing::click(&mut app, drop_down);
        app.update();
        assert!(open(&mut app));
        app.update();
        assert!(open(&mut app), "it stays open while its page shows");

        show(&mut app, holder, Display::None);
        assert!(!open(&mut app));
        show(&mut app, holder, Display::Flex);
        assert!(!open(&mut app));
    }
}

/// A Target window whose sign, target box and attack box the skin lists in
/// that order.
struct Boxes {
    app: App,
    start: std::time::Instant,
    target: Entity,
    attack: Entity,
    sign: Entity,
}

impl Boxes {
    /// The colour a box is drawn in; none while it hides.
    fn drawn(&self, picture: Entity) -> Option<Color> {
        let world = self.app.world();
        (world.get::<Visibility>(picture) == Some(&Visibility::Inherited))
            .then(|| world.get::<ImageNode>(picture).unwrap().color)
    }

    /// The target box's colour and the sign's words with this target.
    fn choose(&mut self, id: Option<u16>) -> (Option<Color>, String) {
        self.app
            .world_mut()
            .resource_mut::<OnlineState>()
            .select_target(id);
        self.app.update();
        let words = self.app.world().get::<Text>(self.sign).unwrap().0.clone();
        (self.drawn(self.target), words)
    }
}

fn boxes() -> Boxes {
    use bevy::ecs::system::RunSystemOnce;
    let mut app = crate::testing::app();
    app.world_mut()
        .resource_mut::<crate::ViewerSettings>()
        .0
        .eq_directory = Some("synthetic-boxes".into());
    let mut online = OnlineState::new(true);
    testing::admit(&mut online, 1, testing::player(7));
    let mut creature = testing::pet(8, 0);
    creature.level = 3;
    testing::spawn_entry(&mut online, 8, creature);
    let mut corpse = testing::pet(9, 0);
    corpse.kind = eq_client_core::SpawnKind::NpcCorpse;
    testing::spawn_entry(&mut online, 9, corpse);
    let start = std::time::Instant::now();
    app.insert_resource(online)
        .insert_resource(crate::real_clock::TestNow(start))
        .add_systems(Update, (show, crate::readouts::tint_boxes));
    crate::sheets::testing::sheet(
        &mut app,
        "box.tga",
        image::RgbaImage::from_pixel(32, 32, image::Rgba([255, 255, 255, 128])),
    );
    let picture = |name: &str| {
        format!(
            "<StaticAnimation item=\"{name}\"><ScreenID>{name}</ScreenID>\
             <Location><X>-1</X><Y>-1</Y></Location><Size><CX>1</CX><CY>1</CY></Size>\
             <Animation>A_Box</Animation></StaticAnimation>"
        )
    };
    let xml = format!(
        "<XML><TextureInfo item=\"box.tga\"><Size><CX>32</CX><CY>32</CY></Size></TextureInfo>\
         <Ui2DAnimation item=\"A_Box\"><Frames><Texture>box.tga</Texture>\
         <Size><CX>32</CX><CY>32</CY></Size></Frames></Ui2DAnimation>{}{}\
         <Label item=\"Target_HPPercLabel\"><Size><CX>10</CX><CY>10</CY></Size>\
         <Text>%</Text></Label>\
         <Screen item=\"Example\"><Size><CX>32</CX><CY>32</CY></Size>\
         <Pieces>Target_HPPercLabel</Pieces><Pieces>A_TargetBoxStaticAnim</Pieces>\
         <Pieces>A_AttackIndicatorAnim</Pieces></Screen></XML>",
        picture("A_TargetBoxStaticAnim"),
        picture("A_AttackIndicatorAnim"),
    );
    let screen = eq_client_assets::sidl::Library::parse(&xml, "<XML/>")
        .unwrap()
        .screen(&xml, "Example")
        .unwrap();
    app.world_mut()
        .run_system_once(move |mut commands: Commands, mut art: crate::sheets::Art| {
            commands.spawn(Node::default()).with_children(|parent| {
                tree::draw(
                    parent,
                    &screen,
                    &mut art,
                    &Context {
                        owner: crate::window_skins::owner(WindowId::Target),
                        depth: 0,
                        tab_frame: None,
                    },
                );
            });
        })
        .unwrap();
    let world = app.world_mut();
    let mut find = |wanted: fn(&Shows) -> bool| {
        let mut query = world.query::<(Entity, &Shows)>();
        let mut found = query.iter(world).filter(|(_, shows)| wanted(shows));
        let (Some((entity, _)), None) = (found.next(), found.next()) else {
            panic!("not one");
        };
        entity
    };
    let target = find(|shows| matches!(shows, Shows::Targeting));
    let attack = find(|shows| matches!(shows, Shows::Attacking));
    let sign = find(|shows| matches!(shows, Shows::TargetPercent));
    Boxes {
        app,
        start,
        target,
        attack,
        sign,
    }
}

#[test]
fn a_windows_pictures_lie_under_its_controls_wherever_the_skin_lists_them() {
    let Boxes {
        app,
        target,
        attack,
        sign,
        ..
    } = boxes();
    let world = app.world();
    let line = world.get::<ChildOf>(sign).unwrap().parent();
    let window = world.get::<ChildOf>(target).unwrap().parent();
    let pieces: Vec<_> = world.get::<Children>(window).unwrap().to_vec();
    assert_eq!(pieces, [target, attack, line]);
    // Each at the corner at its picture's own size, whatever the skin says.
    for picture in [target, attack] {
        let node = world.get::<Node>(picture).unwrap();
        assert_eq!(
            [node.left, node.top, node.width, node.height],
            [px(0), px(0), px(32), px(32)]
        );
    }
}

#[test]
fn the_target_box_shows_a_targets_consider_colour_and_nothing_without_one() {
    let mut boxes = boxes();
    assert_eq!(boxes.choose(None), (None, String::new()));
    let yellow = Color::srgb_u8(240, 240, 0);
    assert_eq!(boxes.choose(Some(8)), (Some(yellow), "%".into()));
    // The player is at their own level. A corpse has no consider colour.
    let white = Color::srgb_u8(224, 224, 224);
    assert_eq!(boxes.choose(Some(7)), (Some(white), "%".into()));
    assert_eq!(boxes.choose(Some(9)), (None, "%".into()));
}

#[test]
fn the_attack_box_goes_from_red_to_white_each_quarter_second_of_an_attack() {
    let mut boxes = boxes();
    boxes.app.update();
    assert_eq!(boxes.drawn(boxes.attack), None);
    boxes
        .app
        .world_mut()
        .resource_mut::<OnlineState>()
        .world
        .attack_sent(true);
    for (milliseconds, pulse) in [(0, 0.0), (125, 0.5), (250, 0.0), (1200, 0.8)] {
        let now = boxes.start + std::time::Duration::from_millis(milliseconds);
        boxes.app.insert_resource(crate::real_clock::TestNow(now));
        boxes.app.update();
        let color = boxes.drawn(boxes.attack).unwrap().to_srgba();
        for (value, wanted) in [(color.red, 1.0), (color.green, pulse), (color.blue, pulse)] {
            assert!((value - wanted).abs() < 0.01, "{color:?}");
        }
    }
}

#[test]
fn the_leader_mark_follows_the_roster_even_for_a_member_in_another_zone() {
    use eq_client_core::group::GroupUpdate;
    let mut app = crate::testing::app();
    let mut online = OnlineState::new(true);
    testing::admit(&mut online, 1, testing::player(7));
    app.insert_resource(online).add_systems(Update, show);
    let gauges = [11, 12].map(|kind| Gauge {
        eq_type: Some(kind),
        ..test_gauge(eq_client_assets::sidl::GaugeLook::default(), 0.0, 0.0)
    });
    draw_gauges(&mut app, WindowId::Group, gauges.into());
    let labels = draw_labels(&mut app, WindowId::Group, &[30, 31, 35]);
    let members = |leader: &str| GroupUpdate::Members {
        leader: leader.into(),
        members: vec!["Ann".into(), "Anna".into()],
    };
    for (update, first, second) in [
        (members(""), "Ann", "Anna"),
        (
            GroupUpdate::Leader {
                name: "aNnA".into(),
            },
            "Ann",
            "* Anna",
        ),
        (GroupUpdate::Leader { name: "Ann".into() }, "* Ann", "Anna"),
        (
            GroupUpdate::Left {
                member: "Ann".into(),
            },
            "Anna",
            "",
        ),
        (members("Anna"), "Ann", "* Anna"),
        (members(""), "Ann", "Anna"),
        (GroupUpdate::Disbanded, "", ""),
    ] {
        testing::news(
            &mut app.world_mut().resource_mut::<OnlineState>(),
            [WorldEvent::Group(update)],
        );
        app.update();
        for (shows, entity) in &labels {
            let expected = match shows {
                Shows::Label(30) | Shows::GaugeText(11) => first,
                Shows::Label(31) | Shows::GaugeText(12) => second,
                Shows::Label(35) => "",
                _ => continue,
            };
            assert_eq!(app.world().get::<Text>(*entity).unwrap().0, expected);
        }
        let world = app.world().resource::<OnlineState>().world();
        assert_eq!(
            world.group_place(0).unwrap_or_default(),
            first.trim_start_matches("* ")
        );
    }
    for field in [
        Shows::GaugeText(11),
        Shows::GaugeText(12),
        Shows::Label(30),
        Shows::Label(31),
    ] {
        assert!(labels.iter().any(|(shown, _)| *shown == field));
    }
}

#[test]
fn the_player_window_marks_self_as_leader_without_renaming_inventory() {
    use eq_client_core::group::GroupUpdate;
    let mut app = crate::testing::app();
    let mut online = OnlineState::new(true);
    testing::admit(&mut online, 1, testing::player(7));
    app.insert_resource(online).add_systems(Update, show);
    let player = draw_labels(&mut app, WindowId::Player, &[1])[0].1;
    let inventory = draw_labels(&mut app, WindowId::Inventory, &[1])
        .into_iter()
        .find(|(_, id)| *id != player)
        .unwrap()
        .1;
    let gauge = app
        .world_mut()
        .spawn((Shows::GaugeText(1), Text::default()))
        .id();
    for (leader, expected) in [
        ("example", "* Example"),
        ("Other", "Example"),
        ("", "Example"),
    ] {
        testing::news(
            &mut app.world_mut().resource_mut::<OnlineState>(),
            [WorldEvent::Group(GroupUpdate::Members {
                leader: leader.into(),
                members: vec!["Other".into()],
            })],
        );
        app.update();
        for entity in [player, gauge] {
            assert_eq!(app.world().get::<Text>(entity).unwrap().0, expected);
        }
        assert_eq!(app.world().get::<Text>(inventory).unwrap().0, "Example");
        let world = app.world().resource::<OnlineState>().world();
        assert_eq!(world.group_place(0), Some("Other"));
        assert_eq!(world.player().unwrap().name, "Example");
    }
}

#[test]
fn wide_leader_names_keep_the_default_gauge_space_and_avoid_velious_key_labels() {
    use eq_client_core::group::GroupUpdate;
    const WIDE: &str = "Wmmmmmmmmmmmmmm";
    // Default Player and Group, then the visible name on Velious Group.
    for (window, kind, left, width, height, x, y, inset) in [
        (WindowId::Player, 1, 0.0, 108.0, 41.0, 8.0, 0.0, true),
        (WindowId::Group, 11, 0.0, 108.0, 26.0, 16.0, 0.0, true),
        (WindowId::Group, 11, 0.0, 124.0, 30.0, 25.0, -3.0, false),
        // Velious parks this gauge caption and shows a separate Player label.
        (WindowId::Player, 1, 0.0, 280.0, 57.0, 8000.0, 0.0, false),
        // A gauge that starts left of the window: its name begins 7 pixels
        // inside, one too few for the mark, then 8.
        (WindowId::Player, 1, -13.0, 128.0, 41.0, 20.0, 0.0, false),
        (WindowId::Group, 11, -13.0, 128.0, 26.0, 20.0, 0.0, false),
        (WindowId::Player, 1, -12.0, 128.0, 41.0, 20.0, 0.0, true),
        (WindowId::Group, 11, -12.0, 128.0, 26.0, 20.0, 0.0, true),
    ] {
        let mut app = crate::testing::app();
        let mut online = OnlineState::new(true);
        let mut player = testing::player(7);
        if kind == 1 {
            player.name = WIDE.into();
        }
        testing::admit(&mut online, 1, player);
        app.insert_resource(online).add_systems(Update, show);
        let mut gauge = test_gauge(eq_client_assets::sidl::GaugeLook::default(), 0.0, 0.0);
        gauge.eq_type = Some(kind);
        gauge.area = Area {
            x: left,
            y: 0.0,
            width,
            height,
        };
        gauge.text_offset = (x, y);
        draw_gauges(&mut app, window, vec![gauge]);
        let member = if kind == 1 { "Other" } else { WIDE };
        for leader in ["", WIDE, ""] {
            testing::news(
                &mut app.world_mut().resource_mut::<OnlineState>(),
                [WorldEvent::Group(GroupUpdate::Members {
                    leader: leader.into(),
                    members: vec![member.into()],
                })],
            );
            app.update();
            let world = app.world_mut();
            let mut texts = world.query::<(&Text, &Node, &ChildOf)>();
            let visible: Vec<_> = texts
                .iter(world)
                .filter(|(text, ..)| !text.0.is_empty())
                .collect();
            let inline = !inset && !leader.is_empty();
            let expected = if inline {
                format!("* {WIDE}")
            } else {
                WIDE.to_owned()
            };
            let (_, name, parent) = visible
                .iter()
                .copied()
                .find(|(text, ..)| text.0 == expected)
                .expect("the full name still starts at its authored offset");
            assert_eq!((name.left, name.top, name.width), (px(x), px(y), px(width)));
            let clip = world.get::<Node>(parent.parent()).unwrap();
            assert_eq!(clip.width, px(width));
            assert_eq!(clip.overflow, Overflow::clip());
            if leader.is_empty() || inline {
                assert_eq!(visible.len(), 1);
            } else {
                let (_, mark, same) = visible
                    .iter()
                    .copied()
                    .find(|(text, ..)| text.0 == "*")
                    .unwrap();
                assert_eq!(parent.parent(), same.parent());
                assert_eq!(mark.top, name.top);
                let (Val::Px(start), Val::Px(size)) = (mark.left, mark.width) else {
                    panic!("expected a mark in the gauge inset");
                };
                assert!(start >= 0.0 && size > 0.0 && start + size <= x);
                assert!(left + start >= 0.0, "the mark lies inside the window");
            }
        }
    }
}
