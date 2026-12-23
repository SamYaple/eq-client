//! The skin's real factories reach the same pointer and page controllers.
use super::*;
use crate::hud::hotbar::{carry::pointer_tests, page};
use eq_client_assets::sidl::{Button, ButtonLook, Element, Label};

#[test]
fn skinned_script_hotbuttons_control_the_actual_runner() {
    crate::hud::hotbar::scripts::tests::run_controls(fixture());
}

fn button(id: String, area: Area) -> Element {
    Element::Button(Button {
        id: Some(id),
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
}

fn fixture() -> pointer_tests::Fixture {
    let mut pieces: Vec<_> = (0_u16..10)
        .map(|index| {
            (
                format!("slot{index}"),
                button(
                    format!("HB_Button{}", index + 1),
                    Area {
                        x: 10.0 + f32::from(index) * 50.0,
                        y: 40.0,
                        width: 40.0,
                        height: 40.0,
                    },
                ),
            )
        })
        .collect();
    for (id, x) in [("HB_PageLeftButton", 18.0), ("HB_PageRightButton", 68.0)] {
        pieces.push((
            id.into(),
            button(
                id.into(),
                Area {
                    x,
                    y: 108.0,
                    width: 24.0,
                    height: 24.0,
                },
            ),
        ));
    }
    pieces.push((
        "HB_CurrentPageLabel".into(),
        Element::Label(Label {
            id: None,
            client_value: None,
            area: Area {
                x: 110.0,
                y: 108.0,
                width: 20.0,
                height: 24.0,
            },
            anchors: None,
            eq_type: None,
            text: "1".into(),
            color: None,
            align: Align::Center,
            font: None,
            wraps: false,
        }),
    ));
    let screen = Screen {
        sizable: eq_client_assets::sidl::Sizable::Omitted,
        name: "HotButtonWnd".into(),
        title: None,
        title_color: None,
        font: None,
        area: Area {
            x: 0.0,
            y: 0.0,
            width: 540.0,
            height: 160.0,
        },
        template: None,
        title_bar: None,
        border: false,
        tooltip: None,
        pieces,
        tab_frame: None,
        transparent: false,
    };
    let mut app = pointer_tests::app();
    app.add_systems(
        Startup,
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
    pointer_tests::finish(app)
}

#[test]
fn skinned_hotbuttons_pick_up_show_swap_and_remove_shortcuts() {
    pointer_tests::pickup_move_remove(fixture());
}

#[test]
fn skinned_occupied_slot_swaps_a_carried_script_without_activation() {
    pointer_tests::place_script_on_occupied_slot(fixture());
}

#[test]
fn skinned_controls_select_wrap_activate_bind_and_clear_the_current_page() {
    page::tests::controls(fixture());
}

#[test]
fn skinned_holds_cannot_cross_identical_pages_or_an_away_and_back_replacement() {
    for picked in [false, true] {
        for round_trip in [false, true] {
            page::tests::hold_context(fixture(), picked, round_trip);
        }
    }
}

#[test]
fn empty_hotbutton_uses_the_paired_skin_background_until_bound() {
    let mut app = crate::testing::app();
    app.world_mut()
        .resource_mut::<crate::ViewerSettings>()
        .0
        .eq_directory = Some(".".into());
    let sheet = |app: &mut App, file: &str| {
        crate::sheets::testing::sheet(app, file, image::RgbaImage::new(8, 8))
    };
    let filled = sheet(&mut app, "button.png");
    let blank = sheet(&mut app, "slot.png");
    let area = Area {
        x: 0.,
        y: 0.,
        width: 8.,
        height: 8.,
    };
    let piece = |texture: &str| Piece {
        texture: texture.into(),
        x: 0,
        y: 0,
        width: 8,
        height: 8,
    };
    let mut entries = Vec::new();
    for n in 1..=2 {
        let id = format!("HB_Button{n}");
        let mut element = button(id.clone(), area);
        if let Element::Button(b) = &mut element {
            b.look.normal = Some(piece("button.png"));
        }
        entries.push((id, element));
    }
    entries.push((
        "alternate".into(),
        Element::InvSlot(eq_client_assets::sidl::InvSlot {
            id: Some("HB_InvSlot1".into()),
            area,
            anchors: None,
            slot: None,
            background: Some(piece("slot.png")),
        }),
    ));
    app.add_systems(
        Startup,
        move |mut commands: Commands, mut art: crate::sheets::Art| {
            let context = Context {
                owner: crate::window_skins::owner(WindowId::Actions),
                depth: 0,
                tab_frame: None,
            };
            commands.spawn(Node::default()).with_children(|ui| {
                tree::pieces(ui, &mut art, &entries, &area, &context);
            });
        },
    )
    .add_systems(Update, (stand, buttons).chain());
    for (binding, expected) in [
        (None, &blank),
        (Some(crate::hud::hotbar::Action::Sit), &filled),
        (None, &blank),
    ] {
        app.world_mut()
            .resource_mut::<crate::hud::hotbar::Bindings>()
            .0[0] = binding;
        app.update();
        let world = app.world_mut();
        let mut slots = world.query::<(&crate::hud::hotbar::Slot, &ImageNode)>();
        let mut drawn: Vec<_> = slots
            .iter(world)
            .map(|(slot, image)| (slot.0, image.image.id()))
            .collect();
        drawn.sort_by_key(|(slot, _)| *slot);
        assert_eq!(drawn, [(0, expected.id()), (1, filled.id())]);
    }
}
