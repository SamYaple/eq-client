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

fn edit_text_app(scale: f32, installed: bool) -> App {
    use bevy::{
        asset::AssetPlugin,
        image::ImagePlugin,
        text::TextPlugin,
        ui::widget::{measure_text_system, text_system},
    };
    let mut app = app(scale, fixture().1);
    app.add_plugins((AssetPlugin::default(), ImagePlugin::default(), TextPlugin))
        .init_resource::<Assets<Mesh>>()
        .init_resource::<Assets<bevy::mesh::skinning::SkinnedMeshInverseBindposes>>()
        .add_plugins(bevy::camera::visibility::VisibilityPlugin)
        .add_systems(
            PostUpdate,
            measure_text_system
                .before(ui_layout_system)
                .after(bevy::text::load_font_assets_into_font_collection)
                .after(bevy::text::detect_text_needs_rerender),
        )
        .add_systems(
            PostUpdate,
            text_system
                .after(ui_layout_system)
                .before(pixel_edges::snap),
        )
        .configure_sets(
            PostUpdate,
            PropagateSet::<ComputedUiTargetCamera>::default().before(measure_text_system),
        )
        .configure_sets(
            PostUpdate,
            PropagateSet::<ComputedUiRenderTargetInfo>::default().before(measure_text_system),
        );
    // Asset plugins establish their stores before any test sheet is used.
    crate::sheets::testing::sheet(&mut app, SHEET, fixture().1);
    if installed {
        // Production installs its selected face after TextPlugin, before drawing.
        crate::theme::install_font(&mut app, eq_client_assets::ui::InstalledClient::Titanium);
        let directory =
            std::path::PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join("Fonts");
        let expected = std::fs::read(directory.join("arial.ttf")).unwrap();
        assert!(
            app.world()
                .resource::<Assets<Font>>()
                .get(bevy::asset::AssetId::default())
                .unwrap()
                .data
                .as_ref()
                == expected.as_slice(),
            "Installed face mismatch"
        );
    }
    app
}

fn edit_words(app: &mut App, outer: Entity) -> (Entity, Entity) {
    let world = app.world_mut();
    world
        .query::<(Entity, &Text, &ChildOf)>()
        .iter(world)
        .find_map(|(entity, _, parent)| {
            let scroller = parent.parent();
            (world
                .get::<ChildOf>(scroller)
                .is_some_and(|p| p.parent() == outer))
            .then_some((entity, scroller))
        })
        .expect("text-box words and scroll owner")
}

/// Nonzero glyph alpha, excluding transparent atlas padding.
fn edit_ink(image: &Image, rect: Rect) -> Rect {
    let width = image.texture_descriptor.size.width;
    let data = image.data.as_ref().unwrap();
    let mut min = UVec2::splat(u32::MAX);
    let mut max = UVec2::ZERO;
    let start = rect.min.as_uvec2();
    let end = rect.max.as_uvec2();
    for y in start.y..end.y {
        for x in start.x..end.x {
            let offset = (u64::from(y) * u64::from(width) + u64::from(x)) * 4 + 3;
            if data[usize::try_from(offset).unwrap()] != 0 {
                min = min.min(UVec2::new(x, y));
                max = max.max(UVec2::new(x + 1, y + 1));
            }
        }
    }
    assert_ne!(min, UVec2::splat(u32::MAX));
    Rect::from_corners(min.as_vec2() - rect.min, max.as_vec2() - rect.min)
}

fn assert_edit_ink(app: &mut App, words: Entity, text: &str, scale: f32) {
    use bevy::{
        text::{FontAtlasSet, TextLayoutInfo},
        ui::CalculatedClip,
    };
    app.world_mut().get_mut::<Text>(words).unwrap().0 = text.into();
    for _ in 0..8 {
        app.update();
        if app
            .world()
            .get::<TextLayoutInfo>(words)
            .is_some_and(|l| l.glyphs.len() == text.chars().count())
        {
            break;
        }
    }
    let world = app.world();
    let layout = world.get::<TextLayoutInfo>(words).unwrap();
    assert_eq!(layout.glyphs.len(), text.chars().count());
    if text.is_empty() {
        return;
    }
    assert_eq!(layout.scale_factor.to_bits(), scale.to_bits());
    let node = world.get::<ComputedNode>(words).unwrap();
    let transform = Affine2::from(*world.get::<UiGlobalTransform>(words).unwrap())
        * Affine2::from_translation(node.content_box().min);
    let clip = world
        .get::<CalculatedClip>(words)
        .expect("final inherited clip")
        .clip;
    let images = world.resource::<Assets<Image>>();
    let regular = world
        .resource::<Assets<Font>>()
        .get(bevy::asset::AssetId::default())
        .unwrap();
    let regular_id = u32::try_from(regular.data.id()).unwrap();
    let atlases = world.resource::<FontAtlasSet>();
    let mut failures = Vec::new();
    for glyph in &layout.glyphs {
        let faces: Vec<_> = atlases
            .iter()
            .filter_map(|(key, list)| {
                list.iter()
                    .any(|a| a.texture.id() == glyph.atlas_info.texture)
                    .then_some(key)
            })
            .collect();
        assert_eq!(faces.len(), 1);
        assert!(
            faces[0].id == regular_id && faces[0].index == 0,
            "Resolved glyph face mismatch"
        );
        let ink = edit_ink(
            images.get(glyph.atlas_info.texture).unwrap(),
            glyph.atlas_info.rect,
        );
        let at = glyph.position - glyph.atlas_info.rect.size() / 2.0;
        let min = transform.transform_point2(at + ink.min);
        let max = transform.transform_point2(at + ink.max);
        if min.y < clip.min.y - 0.001 || max.y > clip.max.y + 0.001 {
            failures.push((min, max, clip));
        }
    }
    assert!(
        failures.is_empty(),
        "Skinned edit ink is vertically clipped: {failures:?}"
    );
    if let Some(last) = layout.glyphs.last() {
        let ink = edit_ink(
            images.get(last.atlas_info.texture).unwrap(),
            last.atlas_info.rect,
        );
        let at = last.position - last.atlas_info.rect.size() / 2.0;
        let min = transform.transform_point2(at + ink.min);
        let max = transform.transform_point2(at + ink.max);
        assert!(
            min.x >= clip.min.x - 0.001 && max.x <= clip.max.x + 0.001,
            "The current end/caret is horizontally inaccessible: {min:?}..{max:?}, {clip:?}"
        );
    }
}

fn single_line_edit(app: &mut App, owner: WindowId, field: TextBox, scale: f32, text: &str) {
    let area = field.area;
    let inset = field
        .template
        .as_ref()
        .map_or(frame::Insets::default(), |t| border_insets(&t.border));
    let bar_width = field.scrollbar.as_ref().map_or(0.0, scrollbar::width);
    let has_bar = field.scrollbar.is_some();
    let outer = draw_box(app, owner, field);
    assert_eq!(
        app.world().get::<Node>(outer).unwrap().height,
        px(area.height)
    );
    let (words, scroller) = edit_words(app, outer);
    let node = app.world().get::<Node>(scroller).unwrap();
    assert_eq!(node.top, px(inset.top));
    assert_eq!(node.height, px(area.height - inset.top - inset.bottom));
    assert_eq!(
        node.width,
        px(area.width - inset.left - inset.right - 8.0 - bar_width)
    );
    assert_eq!(
        app.world().get::<TextLayout>(words).unwrap().linebreak,
        LineBreak::NoWrap
    );
    assert!(app.world().get::<ScrollPosition>(scroller).is_some());
    assert!(app.world().get::<ScrolledText>(scroller).is_some());
    let world = app.world_mut();
    assert_eq!(
        world.query::<&scrollbar::Scrollbar>().iter(world).count(),
        usize::from(has_bar)
    );
    if owner == WindowId::SocialEdit {
        assert!(world.get::<crate::socials::editor::Field>(outer).is_some());
        assert!(world.get::<crate::socials::editor::Words>(words).is_some());
        assert!(world.get::<Interaction>(outer).is_some());
    }
    assert_edit_ink(app, words, text, scale);
}

#[test]
fn short_skinned_social_and_related_edits_use_the_border_height_for_shaped_text() {
    use eq_client_assets::sidl::{Border, Piece};
    for scale in [1.0, 1.5] {
        for inset in [2, 4] {
            for (owner, id, value) in [
                (WindowId::SocialEdit, "SEW_NameInput", "test|"),
                (WindowId::SocialEdit, "SEW_Line0Input", "/inc|"),
                (WindowId::SocialEdit, "SEW_Line1Input", "/sit|"),
                (WindowId::Friends, "NameInput", "Agjp|"),
            ] {
                let mut app = edit_text_app(scale, false);
                let mut field = synthetic("Editbox", "<Style_Border>true</Style_Border>", SHEET);
                field.id = Some(id.into());
                field.area.height = 20.0;
                let piece = Some(Piece {
                    texture: SHEET.into(),
                    x: 0,
                    y: 0,
                    width: inset,
                    height: inset,
                });
                field.template.as_mut().unwrap().border = Border {
                    top: piece.clone(),
                    bottom: piece.clone(),
                    left: piece.clone(),
                    right: piece,
                    ..default()
                };
                single_line_edit(&mut app, owner, field, scale, value);
            }
        }
    }
}

fn resolved_edit(pieces: &[(String, Element)], id: &str, inside: Area) -> Option<TextBox> {
    pieces.iter().find_map(|(name, element)| match element {
        Element::TextBox(field) if name == id => {
            let mut field = field.clone();
            if let Some(anchors) = field.anchors.take() {
                field.area = anchors.within(inside.width, inside.height);
            }
            Some(field)
        }
        Element::View(view) => resolved_edit(
            &view.pieces,
            id,
            view.anchors
                .map_or(view.area, |a| a.within(inside.width, inside.height)),
        ),
        _ => None,
    })
}

pub(super) fn installed_edit_text(directory: &std::path::Path) {
    for skin in ["default", "velious"] {
        let library = Library::read(directory, skin).unwrap();
        for (owner, file, name, ids) in [
            (
                WindowId::SocialEdit,
                "EQUI_SocialEditWnd.xml",
                "SocialEditWnd",
                &[
                    "SEW_NameInput",
                    "SEW_Line0Input",
                    "SEW_Line1Input",
                    "SEW_Line2Input",
                    "SEW_Line3Input",
                    "SEW_Line4Input",
                ][..],
            ),
            (
                WindowId::Alarm,
                "EQUI_AlarmWnd.xml",
                "AlarmWnd",
                &["ALRW_HoursEditbox"][..],
            ),
            // The top-level Mail screen contains layout boxes, which the
            // parser does not expand. Load the two actual child screens
            // directly so each edit resolves against its authored parent.
            (
                WindowId::Item,
                "EQUI_MailAddressBookWindow.xml",
                "MAIL_AB_TopInfos",
                &["MAIL_AB_FieldOfAddresses"][..],
            ),
            (
                WindowId::Item,
                "EQUI_MailAddressBookWindow.xml",
                "MAIL_AB_BottomInfos",
                &["MAIL_AB_NoteField"][..],
            ),
        ] {
            let screen = library
                .window(directory, skin, file, name)
                .unwrap_or_else(|error| panic!("{skin} {file} {name}: {error:?}"));
            for id in ids {
                let field = resolved_edit(&screen.pieces, id, screen.area)
                    .unwrap_or_else(|| panic!("{skin} {name} missing edit {id}"));
                assert!(field.single_line, "{skin} {name} {id}");
                if id.starts_with("MAIL_AB_") {
                    assert!(field.scrollbar.is_some());
                }
                for scale in [1.0, 1.5] {
                    let mut app = edit_text_app(scale, true);
                    app.world_mut()
                        .resource_mut::<crate::ViewerSettings>()
                        .0
                        .eq_directory = Some(directory.to_owned());
                    app.world_mut().resource_mut::<crate::skin::UiSkin>().0 = skin.into();
                    single_line_edit(&mut app, owner, field.clone(), scale, "Agjp/sit|");
                }
            }
        }
    }
}

#[test]
fn single_line_scrollbars_long_values_and_taller_custom_edits_keep_their_owners() {
    for scale in [1.0, 1.5] {
        for height in [20.0, 40.0] {
            let mut app = edit_text_app(scale, false);
            let mut field = synthetic("Editbox", "", SHEET);
            field.area.height = height;
            field.id = Some("SEW_Line0Input".into());
            field.scrollbar = Some(eq_client_assets::sidl::ScrollbarLook::default());
            single_line_edit(&mut app, WindowId::SocialEdit, field, scale, "/sit|");
            let world = app.world_mut();
            let words = world
                .query_filtered::<Entity, With<crate::socials::editor::Words>>()
                .single(world)
                .unwrap();
            let value = format!("{}|", "a".repeat(200));
            assert_edit_ink(&mut app, words, &value, scale);
            assert_eq!(app.world().get::<Text>(words).unwrap().0, value);
            assert_edit_ink(&mut app, words, "", scale);
        }
    }
}

#[test]
fn read_only_multiline_and_custom_text_fields_keep_the_existing_layout_path() {
    for (kind, style, owner, id) in [
        ("STMLbox", "", WindowId::Item, "ItemDescription"),
        (
            "Editbox",
            "<Style_Multiline>true</Style_Multiline>",
            WindowId::PlayerNotes,
            "PlayerNotesInput",
        ),
        (
            "Editbox",
            "<Style_Multiline>true</Style_Multiline>",
            WindowId::Feedback,
            "FBKW_FeedbackInput",
        ),
    ] {
        let mut app = edit_text_app(1.0, false);
        let mut field = synthetic(kind, style, SHEET);
        field.id = Some(id.into());
        field.area.height = 60.0;
        let outer = draw_box(&mut app, owner, field);
        let (words, scroller) = edit_words(&mut app, outer);
        let node = app.world().get::<Node>(scroller).unwrap();
        assert_eq!((node.top, node.height), (px(4), px(52)));
        assert_eq!(node.flex_direction, FlexDirection::Column);
        assert_eq!(
            app.world().get::<TextLayout>(words).unwrap().linebreak,
            LineBreak::WordBoundary
        );
        app.world_mut().get_mut::<Text>(words).unwrap().0 = "line\n".repeat(30);
        for _ in 0..3 {
            app.update();
        }
        app.world_mut()
            .get_mut::<ScrollPosition>(scroller)
            .unwrap()
            .y = 17.0;
        app.update();
        assert_eq!(app.world().get::<ScrollPosition>(scroller).unwrap().y, 17.0);
    }
    // The independent Quantity single-line adapter wins over either metadata value.
    for single_line in [false, true] {
        let mut app = edit_text_app(1.0, false);
        let mut field = synthetic("Editbox", "", SHEET);
        field.id = Some(AMOUNT_BOX.into());
        field.single_line = single_line;
        let outer = draw_box(&mut app, WindowId::Quantity, field);
        assert!(app.world().get::<controls::AmountBox>(outer).is_some());
        let world = app.world_mut();
        assert_eq!(
            world
                .query_filtered::<Entity, With<ScrolledText>>()
                .iter(world)
                .count(),
            0
        );
    }
}
