//! What the zone picker lists and says, and that its controls work together.
use super::*;
use crate::{controls_base::Interaction, map::walk, online::testing};
use eq_client_core::{Capability, WorldEvent, qol::Fix, server_rules::Server};

fn number(zone: &str) -> u16 {
    zones::number(zone).unwrap()
}

/// South Qeynos leads to North Qeynos, that to the Qeynos Hills. Erudin and
/// both West Freeports are installed, and no way to them is known.
fn atlas() -> Atlas {
    let mut atlas = Atlas::default();
    atlas.tell(number("qeynos"), [number("qeynos2")]);
    atlas.tell(number("qeynos2"), [number("qeytoqrg"), number("qeynos")]);
    atlas.tell(number("qeytoqrg"), []);
    atlas
}

fn ways() -> Ways {
    atlas().ways(number("qeynos"), &BTreeSet::new())
}

#[test]
fn the_list_has_the_zones_with_a_way_and_the_others_only_when_searched_for() {
    let installed = [
        "qeynos",
        "qeynos2",
        "qeytoqrg",
        "erudnext",
        "freportw",
        "freeportwest",
        "qey2hh1",
    ]
    .map(number)
    .into();
    let listed = |query: &str| -> Vec<(String, bool)> {
        rows(query, number("qeynos"), &ways(), &installed)
            .into_iter()
            .map(|row| (row.label, row.known))
            .collect()
    };
    let known = [
        ("North Qeynos".to_owned(), true),
        ("The Qeynos Hills".to_owned(), true),
    ];
    assert_eq!(listed(""), known);
    assert_eq!(listed("qeynos"), known);
    assert_eq!(listed("erud"), [("Erudin".to_owned(), false)]);
    assert_eq!(
        listed("west freeport"),
        [
            ("West Freeport (freeportwest)".to_owned(), false),
            ("West Freeport (freportw)".to_owned(), false),
        ]
    );
    let western = listed("western");
    assert_eq!(western[0].0, "The Western Plains of Karana");
    assert_eq!(western.len(), 3, "{western:?}");
    assert_eq!(listed("nowhere"), []);
}

#[test]
fn the_picker_says_the_way_or_that_none_is_known() {
    for (zone, said) in [
        (None, "Pick a zone. You stop just inside it."),
        (Some("qeynos"), "You are in South Qeynos."),
        (Some("qeynos2"), "North Qeynos is the next zone."),
        (
            Some("qeytoqrg"),
            "To The Qeynos Hills, through North Qeynos.",
        ),
        (
            Some("erudnext"),
            "No way to walk to Erudin is known from here. \
             Boats and other players' teleports are not taken.",
        ),
    ] {
        assert_eq!(status(zone.map(number), &ways()), said);
    }
}

/// The picker over a map in South Qeynos, with the systems that run it.
fn app(option: bool) -> App {
    // An app: the panel's own controls, clicked, filled and hidden.
    let mut app = crate::testing::app();
    let mut online = OnlineState::new(true);
    let entered = WorldEvent::Entered {
        capabilities: Capability::ALL.to_vec(),
        choices: Vec::new(),
        session_id: 1,
        zone: "qeynos".into(),
        player: Box::new(testing::player(7)),
        far_clip: None,
        server: Server::EqEmu,
        zone_id: number("qeynos"),
    };
    testing::news(&mut online, [entered]);
    testing::connect(&mut online, true);
    app.insert_resource(online)
        .init_resource::<Travel>()
        .init_resource::<OpenPanel>()
        .init_resource::<MapWalk>()
        .init_resource::<MapView>()
        .insert_resource(ZoneWays::holding(atlas()))
        .add_systems(Update, (actions, present, walk::present).chain());
    app.world_mut()
        .resource_mut::<OptionsState>()
        .options
        .qol
        .set(Fix::WalkFromMap, option);
    app.world_mut()
        .commands()
        .spawn(Node::default())
        .with_children(|parent| {
            parent.spawn(opener());
            chrome(parent);
        });
    app.world_mut().flush();
    app.update();
    app
}

fn find(app: &mut App, wanted: Action) -> Option<Entity> {
    let world = app.world_mut();
    let mut buttons = world.query::<(Entity, &Action)>();
    buttons
        .iter(world)
        .find(|(_, action)| **action == wanted)
        .map(|(entity, _)| entity)
}

fn click(app: &mut App, action: Action) {
    let button = find(app, action).unwrap();
    app.world_mut().entity_mut(button).insert(Interaction::None);
    crate::clicks::testing::click(app, button);
    app.update();
}

fn open(app: &mut App) -> bool {
    let world = app.world_mut();
    let mut frames = world.query_filtered::<&Node, With<Frame>>();
    frames.single(world).unwrap().display == Display::Flex
}

/// What the picker says below its list.
fn says(app: &mut App) -> String {
    let world = app.world_mut();
    let mut labels = world.query::<(&Label, &Text)>();
    let mut said = labels
        .iter(world)
        .filter(|(label, _)| matches!(label, Label::Status));
    said.next().unwrap().1.0.clone()
}

#[test]
fn a_picked_zone_is_asked_for_as_a_walk() {
    let mut app = app(true);
    assert!(!open(&mut app));
    click(&mut app, Action::Toggle);
    assert!(open(&mut app));
    click(&mut app, Action::Start);
    assert_eq!(app.world_mut().resource_mut::<MapWalk>().asked(), None);
    click(&mut app, Action::Zone(number("qeytoqrg")));
    click(&mut app, Action::Start);
    assert_eq!(
        app.world_mut().resource_mut::<MapWalk>().asked(),
        Some(Goal::Zone(number("qeytoqrg")))
    );
    // Words that still fit the zone keep it, and others let go of it.
    for (typed, kept) in [("hills", true), ("erudin", false)] {
        app.world_mut().resource_mut::<Travel>().query = typed.into();
        app.update();
        app.update();
        let said = if kept {
            "To The Qeynos Hills, through North Qeynos."
        } else {
            "Pick a zone. You stop just inside it."
        };
        assert_eq!(says(&mut app), said, "{typed}");
        click(&mut app, Action::Start);
        let asked = app.world_mut().resource_mut::<MapWalk>().asked();
        assert_eq!(asked.is_some(), kept, "{typed}");
    }
    assert_eq!(find(&mut app, Action::Zone(number("qeytoqrg"))), None);
    assert!(find(&mut app, Action::Zone(number("erudnext"))).is_some());
}

#[test]
fn the_picker_and_its_button_are_hidden_while_the_option_is_off() {
    let mut app = app(false);
    let toggle = find(&mut app, Action::Toggle).unwrap();
    assert_eq!(
        app.world().get::<Node>(toggle).unwrap().display,
        Display::None
    );
    click(&mut app, Action::Toggle);
    assert!(!open(&mut app));
}
