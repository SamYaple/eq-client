//! Template backgrounds through the real text-box and UI layout paths.
use super::*;
use eq_client_assets::sidl::TextBox;

fn draw_box(app: &mut App, owner: WindowId, mut field: TextBox) -> Entity {
    // Isolate the real control from its page and place it inside the test camera.
    field.anchors = None;
    field.area.x = 0.0;
    field.area.y = 0.0;
    let inside = field.area;
    let root = app
        .world_mut()
        .run_system_once(move |mut commands: Commands, mut art: crate::sheets::Art| {
            commands
                .spawn(at(8.0, 8.0, inside.width, inside.height))
                .with_children(|parent| tree::text_box(parent, &mut art, &field, &inside, owner))
                .id()
        })
        .unwrap();
    app.update();
    app.update();
    app.world().get::<Children>(root).unwrap()[0]
}

fn fills(world: &World, field: Entity) -> Vec<Entity> {
    world
        .get::<Children>(field)
        .unwrap()
        .iter()
        .filter(|child| {
            world
                .get::<ImageNode>(*child)
                .is_some_and(|node| matches!(node.image_mode, NodeImageMode::Tiled { .. }))
        })
        .collect()
}

fn synthetic(kind: &str, style: &str, file: &str) -> TextBox {
    let library = Library::parse("<XML/>", &format!(
        r#"<XML><WindowDrawTemplate item="Inner"><Background>{file}</Background></WindowDrawTemplate></XML>"#
    )).unwrap();
    let mut screen = library.screen(&format!(
        r#"<XML><{kind} item="Field"><ScreenID>NameInput</ScreenID><Location><X>4</X><Y>4</Y></Location>
        <Size><CX>80</CX><CY>30</CY></Size><DrawTemplate>Inner</DrawTemplate>{style}</{kind}>
        <Screen item="Example"><Size><CX>180</CX><CY>90</CY></Size><Pieces>Field</Pieces></Screen></XML>"#
    ), "Example").unwrap();
    let Element::TextBox(field) = screen.pieces.remove(0).1 else {
        panic!("missing text box")
    };
    field
}

#[test]
fn text_background_uses_the_child_template_without_intercepting_input() {
    for kind in ["Editbox", "STMLbox"] {
        let (border, pixels) = fixture();
        let mut app = app(1.0, pixels);
        let handle = crate::sheets::testing::sheet(
            &mut app,
            "fill.tga",
            image::RgbaImage::from_pixel(2, 3, image::Rgba([7, 11, 13, 191])),
        );
        let mut field = synthetic(kind, "<Style_Border>true</Style_Border>", "fill.tga");
        field.template.as_mut().unwrap().border = border;
        let outer = draw_box(&mut app, WindowId::Friends, field);
        let world = app.world();
        let [fill] = <[Entity; 1]>::try_from(fills(world, outer)).unwrap();
        let image = world.get::<ImageNode>(fill).unwrap();
        assert_eq!(image.image, handle);
        assert_eq!(image.color, Color::WHITE);
        assert!(matches!(
            world.get::<bevy::ui::FocusPolicy>(fill),
            Some(bevy::ui::FocusPolicy::Pass)
        ));
        assert!(world.get::<looks::Backdrop>(fill).is_none());
        assert!(world.get::<Interaction>(fill).is_none());
        assert!(bounds(world, outer).contains(bounds(world, fill).center()));
        assert!(
            bounds(world, fill)
                .size()
                .cmplt(bounds(world, outer).size())
                .all()
        );
    }
}

#[test]
fn transparent_borderless_and_unavailable_text_backgrounds_stay_empty() {
    let mut app = app(1.0, fixture().1);
    for (style, file) in [
        ("<Style_Transparent>true</Style_Transparent>", SHEET),
        ("<Style_Border>false</Style_Border>", SHEET),
        ("<Style_Border>true</Style_Border>", "absent.tga"),
    ] {
        let field = draw_box(
            &mut app,
            WindowId::Friends,
            synthetic("Editbox", style, file),
        );
        assert_eq!(fills(app.world(), field), Vec::<Entity>::new());
    }
}

fn find(pieces: &[(String, Element)], id: &str) -> Option<TextBox> {
    pieces.iter().find_map(|(name, element)| match element {
        Element::TextBox(text) if name == id => Some(text.clone()),
        _ => None,
    })
}

#[test]
#[ignore = "requires the installed UI skins"]
fn installed_text_background_in_bazaar_and_quantity_uses_the_authored_client_area() {
    let directory = std::path::PathBuf::from(std::env::var("EQ_PROBE_INSTALL").unwrap());
    for (skin, inset, file) in [
        ("default", 2.0, "wnd_bg_dark_rock.tga"),
        ("velious", 4.0, "wnd_bg_light_rock.tga"),
    ] {
        let library = Library::read(&directory, skin).unwrap();
        let expected = eq_client_assets::ui::texture(&directory, skin, file)
            .unwrap()
            .into_raw();
        for (owner, xml, name, id) in [
            (
                WindowId::BazaarSearch,
                "EQUI_BazaarSearchWnd.xml",
                "BazaarSearchWnd",
                "BZR_MinLevelInput",
            ),
            (
                WindowId::Quantity,
                "EQUI_QuantityWnd.xml",
                "QuantityWnd",
                "QTYW_SliderInput",
            ),
        ] {
            let screen = library.window(&directory, skin, xml, name).unwrap();
            let text = find(&screen.pieces, id).unwrap();
            for scale in [1.0, 1.5] {
                let mut app = app(scale, fixture().1);
                app.world_mut()
                    .resource_mut::<crate::ViewerSettings>()
                    .0
                    .eq_directory = Some(directory.clone());
                app.world_mut().resource_mut::<crate::skin::UiSkin>().0 = skin.into();
                let outer = draw_box(&mut app, owner, text.clone());
                let world = app.world();
                let [fill] = <[Entity; 1]>::try_from(fills(world, outer)).unwrap();
                let handle = &world.get::<ImageNode>(fill).unwrap().image;
                let asset = world.resource::<Assets<Image>>().get(handle).unwrap();
                assert!(
                    asset.data.as_deref() == Some(expected.as_slice()),
                    "{skin} {id}"
                );
                let inner = bounds(world, fill);
                let frame = bounds(world, outer);
                assert!(inner.size().cmpgt(Vec2::ZERO).all());
                for margin in [inner.min - frame.min, frame.max - inner.max] {
                    assert!(
                        (margin - Vec2::splat(scale * inset)).abs().max_element() <= 1.0,
                        "{id} {skin} {scale} {margin:?}"
                    );
                }
            }
        }
    }
}
