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
                .with_children(|parent| {
                    tree::text_box(
                        parent,
                        &mut art,
                        &field,
                        &inside,
                        crate::window_skins::owner(owner),
                    );
                })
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
        .clip_rect();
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
        field.id = Some("QTYW_SliderInput".into());
        field.single_line = single_line;
        let outer = draw_box(&mut app, WindowId::Quantity, field);
        assert!(
            app.world()
                .get::<crate::inventory::quantity::AmountBox>(outer)
                .is_some()
        );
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

fn draw_frame(app: &mut App, owner: WindowId, screen: Screen) -> (Entity, Option<Entity>) {
    let size = Vec2::new(screen.area.width, screen.area.height);
    let root = app
        .world_mut()
        .run_system_once(move |mut commands: Commands, mut art: crate::sheets::Art| {
            commands
                .spawn((
                    at(20.0, 20.0, size.x, size.y),
                    owner,
                    crate::windows::Frame::default(),
                    Interaction::None,
                ))
                .with_children(|parent| {
                    tree::draw(
                        parent,
                        &screen,
                        &mut art,
                        &Context {
                            owner: crate::window_skins::owner(owner),
                            depth: 0,
                            tab_frame: None,
                        },
                    );
                })
                .id()
        })
        .unwrap();
    let fill = app
        .world_mut()
        .query::<(Entity, &looks::Backdrop)>()
        .iter(app.world())
        .find(|(_, backdrop)| backdrop.0 == owner)
        .map(|(id, _)| id);
    // A first reflow must not have to correct the original backdrop.
    let rectangle = |id, world: &World| {
        let node = world.get::<Node>(id).unwrap();
        (node.left, node.top, node.width, node.height)
    };
    let initial = fill.map(|id| rectangle(id, app.world()));
    app.update();
    assert_eq!(initial, fill.map(|id| rectangle(id, app.world())));
    (root, fill)
}

fn check_frame_fill(app: &App, root: Entity, fill: Entity, inset: [f32; 4]) {
    let world = app.world();
    let outer = bounds(world, root);
    let scale = world.resource::<UiScale>().0;
    let [left, top, right, bottom] = inset;
    // Independently round physical edges, as Bevy's normal UI layout does.
    let min = (outer.min + Vec2::new(left, top) * scale).round();
    let max = (outer.max - Vec2::new(right, bottom) * scale)
        .round()
        .max(min);
    let actual = bounds(world, fill);
    assert!((actual.min - min).abs().max_element() < 0.01);
    assert!((actual.max - max).abs().max_element() < 0.01);
    assert_eq!(world.get::<Interaction>(root), Some(&Interaction::None));
    assert!(world.get::<Interaction>(fill).is_none());
    assert!(world.get::<Button>(fill).is_none());
    assert!(world.get::<crate::windows::Frame>(fill).is_none());
}

fn framed_screen(border: eq_client_assets::sidl::Border) -> Screen {
    let library = Library::parse("<XML/>", "<XML/>").unwrap();
    let mut screen = library
        .screen(
            r#"<XML><Screen item="Example"><Size><CX>80</CX><CY>64</CY></Size>
        <Style_Border>true</Style_Border></Screen></XML>"#,
            "Example",
        )
        .unwrap();
    screen.template = Some(eq_client_assets::sidl::WindowTemplate {
        background: Some("fill.tga".into()),
        border,
        ..default()
    });
    screen
}

#[test]
fn window_backdrops_leave_frame_alpha_unfilled_without_keying_opaque_black() {
    for scale in [1.0, 1.5] {
        for owner in [
            WindowId::Group,
            WindowId::Player,
            WindowId::Inventory,
            WindowId::Loot,
        ] {
            let (border, pixels) = fixture();
            let mut app = app(scale, pixels);
            let fill_pixels = image::RgbaImage::from_pixel(2, 3, image::Rgba([7, 11, 13, 191]));
            let fill_image = crate::sheets::testing::sheet(&mut app, "fill.tga", fill_pixels);
            let (root, fill) = draw_frame(&mut app, owner, framed_screen(border));
            let fill = fill.unwrap();
            // The asymmetric fixture independently defines left/top/right/bottom.
            check_frame_fill(&app, root, fill, [5.0, 4.0, 4.0, 5.0]);
            let corner = app
                .world_mut()
                .query::<(Entity, &ImageNode)>()
                .iter(app.world())
                .find(|(_, image)| image.rect == Some(Rect::new(2.0, 1.0, 9.0, 4.0)))
                .unwrap()
                .0;
            let world = app.world();
            let node = world.get::<ImageNode>(corner).unwrap();
            let image = world.resource::<Assets<Image>>().get(&node.image).unwrap();
            assert_eq!(super::pixel(image, UVec2::new(2, 2)), [0, 0, 0, 0]);
            assert_eq!(super::pixel(image, UVec2::new(3, 2)), [0, 0, 0, 255]);
            let clear_pixel = bounds(world, corner).min + Vec2::new(0.5, 1.5) * scale;
            assert!(
                !bounds(world, fill).contains(clear_pixel),
                "transparent frame texel covered by backdrop"
            );
            assert_eq!(world.get::<ImageNode>(fill).unwrap().image, fill_image);
            // Existing option opacity still affects only the backdrop.
            app.init_resource::<Time<Real>>()
                .init_resource::<looks::Looks>()
                .init_resource::<crate::options::OptionsState>()
                .add_systems(Update, looks::dress);
            app.world_mut()
                .resource_mut::<crate::options::OptionsState>()
                .options
                .window_alpha = Some(96);
            for size in [Vec2::new(120.0, 90.0), Vec2::new(80.0, 64.0)] {
                let mut node = app.world_mut().get_mut::<Node>(root).unwrap();
                node.width = px(size.x);
                node.height = px(size.y);
                app.update();
                check_frame_fill(&app, root, fill, [5.0, 4.0, 4.0, 5.0]);
                assert_eq!(
                    app.world().get::<ImageNode>(fill).unwrap().color,
                    Color::srgba_u8(255, 255, 255, 96)
                );
                assert_eq!(
                    app.world().get::<ImageNode>(corner).unwrap().color,
                    Color::WHITE
                );
                assert_eq!(app.world().get::<Node>(root).unwrap().width, px(size.x));
            }
        }
    }
}

#[test]
fn borderless_missing_and_transparent_frames_keep_their_background_rules() {
    for mode in [
        "borderless",
        "missing-template",
        "empty-border",
        "transparent",
        "tiny",
    ] {
        let (border, pixels) = fixture();
        let mut screen = framed_screen(border);
        let mut app = app(1.0, pixels);
        match mode {
            "borderless" => screen.border = false,
            "missing-template" => screen.template = None,
            "empty-border" => screen.template.as_mut().unwrap().border = default(),
            "transparent" => screen.transparent = true,
            "tiny" => {
                screen.area.width = 3.0;
                screen.area.height = 2.0;
            }
            _ => unreachable!(),
        }
        let (root, fill) = draw_frame(&mut app, WindowId::Friends, screen);
        if mode == "transparent" {
            assert!(fill.is_none());
        } else {
            check_frame_fill(
                &app,
                root,
                fill.unwrap(),
                if mode == "tiny" {
                    [5.0, 4.0, 4.0, 5.0]
                } else {
                    [0.0; 4]
                },
            );
        }
    }
}

fn titled_frame() -> (Screen, image::RgbaImage) {
    let (border, mut pixels) = fixture();
    let mut screen = framed_screen(border);
    screen.title_bar = Some(eq_client_assets::sidl::TitleBar {
        close_box: false,
        minimize_box: false,
    });
    // Leave a clear top strip on the stretched middle and the two caps.
    // Below it, retain both partial alpha and deliberately opaque black.
    for x in 0..10 {
        pixels.put_pixel(x, 96, image::Rgba([0, 0, 0, 0]));
        pixels.put_pixel(x, 97, image::Rgba([7, 9, 11, 128]));
        pixels.put_pixel(x, 98, image::Rgba([0, 0, 0, 255]));
    }
    screen.template.as_mut().unwrap().title = [(0, 4), (4, 2), (6, 4)].map(|(x, width)| {
        Some(Piece {
            texture: SHEET.into(),
            x,
            y: 96,
            width,
            height: 6,
        })
    });
    (screen, pixels)
}

// Inspect the actual title children, not the separate border's end caps.
fn check_title_cut<'a>(world: &'a World, root: Entity, fill: Entity, piece: &Piece) -> &'a Image {
    let start = UVec2::new(piece.x, piece.y);
    let size = UVec2::new(piece.width, piece.height);
    let source = Rect::from_corners(start.as_vec2(), (start + size).as_vec2());
    let (child, node) = world
        .get::<Children>(root)
        .unwrap()
        .iter()
        .find_map(|id| {
            let node = world.get::<ImageNode>(id)?;
            (node.rect == Some(source)).then_some((id, node))
        })
        .unwrap_or_else(|| panic!("missing title cut {piece:?}"));
    let dest = bounds(world, child);
    assert!(dest.size().cmpgt(Vec2::ZERO).all());
    assert_eq!(node.color, Color::WHITE);
    let image = world.resource::<Assets<Image>>().get(&node.image).unwrap();
    let body = bounds(world, fill);
    let mut clear = 0_usize;
    let mut solid = 0_usize;
    for y in 0..size.y {
        for x in 0..size.x {
            let offset = UVec2::new(x, y);
            let alpha = super::pixel(image, start + offset)[3];
            if alpha < 255 {
                let point =
                    dest.min + (offset.as_vec2() + Vec2::splat(0.5)) / source.size() * dest.size();
                assert!(
                    !body.contains(point),
                    "title alpha {alpha} at {point:?} over {body:?}"
                );
            }
            clear += usize::from(alpha == 0);
            solid += usize::from(alpha == 255);
        }
    }
    assert!(
        clear > 0 && solid > 0,
        "expected clear and opaque title art"
    );
    assert!(
        (dest.max.y - body.min.y).abs() < 0.01,
        "{dest:?} vs {body:?}"
    );
    image
}

#[test]
fn title_caps_and_stretched_strip_leave_the_scene_clear_through_resize() {
    for scale in [1.0, 1.5] {
        let (screen, pixels) = titled_frame();
        let title = screen.template.as_ref().unwrap().title.clone();
        let mut app = app(scale, pixels);
        let rock = image::RgbaImage::from_pixel(2, 2, image::Rgba([19, 22, 31, 255]));
        let texture = crate::sheets::testing::sheet(&mut app, "fill.tga", rock);
        let (root, fill) = draw_frame(&mut app, WindowId::Group, screen);
        let fill = fill.unwrap();
        check_frame_fill(&app, root, fill, [5.0, 10.0, 4.0, 5.0]);
        for (origin, width, height) in [(21.0, 120.0, 90.0), (20.0, 80.0, 64.0)] {
            // A half-physical-pixel origin at 150%, then restore the original.
            let mut node = app.world_mut().get_mut::<Node>(root).unwrap();
            node.top = px(origin);
            node.left = px(origin);
            node.width = px(width);
            node.height = px(height);
            app.update();
            let world = app.world();
            for piece in title.iter().flatten() {
                let image = check_title_cut(world, root, fill, piece);
                assert_eq!(
                    super::pixel(image, UVec2::new(piece.x, 97)),
                    [7, 9, 11, 128]
                );
                assert_eq!(super::pixel(image, UVec2::new(piece.x, 98)), [0, 0, 0, 255]);
            }
            let children = world.get::<Children>(root).unwrap();
            let client = *children.last().unwrap();
            assert_eq!(
                world.get::<Node>(client).unwrap().overflow,
                Overflow::clip()
            );
            assert_eq!(bounds(world, fill), bounds(world, client));
            assert_eq!(world.get::<ImageNode>(fill).unwrap().image, texture);
            assert_eq!(world.get::<Node>(fill).unwrap().height, px(height - 15.0));
        }
    }
}

#[test]
fn only_an_authored_title_reserves_a_band_in_the_backdrop() {
    for mode in [
        "no-style",
        "missing-middle",
        "borderless",
        "transparent",
        "tiny",
    ] {
        let (mut screen, pixels) = titled_frame();
        let mut app = app(1.0, pixels);
        match mode {
            "no-style" => screen.title_bar = None,
            "missing-middle" => screen.template.as_mut().unwrap().title[1] = None,
            "borderless" => screen.border = false,
            "transparent" => screen.transparent = true,
            "tiny" => screen.area.height = 9.0,
            _ => unreachable!(),
        }
        let (root, fill) = draw_frame(&mut app, WindowId::Friends, screen);
        if mode == "transparent" {
            assert!(fill.is_none());
            continue;
        }
        let inset = match mode {
            "borderless" => [0.0, 6.0, 0.0, 0.0],
            "tiny" => [5.0, 10.0, 4.0, 5.0],
            _ => [5.0, 4.0, 4.0, 5.0],
        };
        check_frame_fill(&app, root, fill.unwrap(), inset);
    }
}

fn authored_frame_insets(screen: &Screen) -> [f32; 4] {
    let border = &screen.template.as_ref().unwrap().border;
    let width =
        |p: &Option<eq_client_assets::sidl::Piece>| p.as_ref().map_or(0.0, |p| to_f32(p.width));
    let height =
        |p: &Option<eq_client_assets::sidl::Piece>| p.as_ref().map_or(0.0, |p| to_f32(p.height));
    [
        width(&border.left_top)
            .max(width(&border.left))
            .max(width(&border.left_bottom)),
        height(&border.top_left)
            .max(height(&border.top))
            .max(height(&border.top_right)),
        width(&border.right_top)
            .max(width(&border.right))
            .max(width(&border.right_bottom)),
        height(&border.bottom_left)
            .max(height(&border.bottom))
            .max(height(&border.bottom_right)),
    ]
}

pub(super) fn check_installed_frame_backdrops(directory: &std::path::Path, skin: &str) {
    let library = Library::read(directory, skin).unwrap();
    for (owner, xml, name) in [
        (WindowId::Group, "EQUI_GroupWindow.xml", "GroupWindow"),
        (WindowId::Target, "EQUI_TargetWindow.xml", "TargetWindow"),
        (
            WindowId::CharacterSelect,
            "EQUI_CharacterSelect.xml",
            "CharacterSelectWindow",
        ),
        (WindowId::Player, "EQUI_PlayerWindow.xml", "PlayerWindow"),
        (WindowId::Inventory, "EQUI_Inventory.xml", "InventoryWindow"),
        (WindowId::Loot, "EQUI_LootWnd.xml", "LootWnd"),
        (WindowId::Compass, "EQUI_CompassWnd.xml", "CompassWindow"),
    ] {
        let mut screen = library.window(directory, skin, xml, name).unwrap();
        assert!(!screen.transparent, "{skin} {name}");
        // Default Compass uses a template but turns its frame off.
        let borderless = owner == WindowId::Compass && skin.eq_ignore_ascii_case("default");
        assert_eq!(screen.border, !borderless, "{skin} {name} border");
        let mut inset = if borderless {
            [0.0; 4]
        } else {
            authored_frame_insets(&screen)
        };
        let template = screen.template.as_ref().unwrap();
        if screen.title_bar.is_some() {
            inset[1] += template.title[1]
                .as_ref()
                .map_or(0.0, |piece| to_f32(piece.height));
        }
        let texture_name = template.background.as_ref().unwrap();
        let expected = eq_client_assets::ui::texture(directory, skin, texture_name)
            .unwrap()
            .into_raw();
        // Isolate real frame/texture rules from unrelated window contents; the
        // authored size, title, border and background remain unchanged.
        screen.pieces.clear();
        for scale in [1.0, 1.5] {
            let mut app = app(scale, fixture().1);
            app.world_mut()
                .resource_mut::<crate::ViewerSettings>()
                .0
                .eq_directory = Some(directory.to_owned());
            app.world_mut().resource_mut::<crate::skin::UiSkin>().0 = skin.into();
            let (root, fill) = draw_frame(&mut app, owner, screen.clone());
            let fill = fill.unwrap();
            check_frame_fill(&app, root, fill, inset);
            let world = app.world();
            if skin == "default"
                && matches!(
                    owner,
                    WindowId::Group
                        | WindowId::Target
                        | WindowId::CharacterSelect
                        | WindowId::Player
                )
            {
                assert!(screen.title_bar.is_some());
                // Group has clear end caps. Target also has six clear rows
                // across its stretched middle.
                for index in [0, 2] {
                    check_title_cut(world, root, fill, template.title[index].as_ref().unwrap());
                }
                if owner != WindowId::Group {
                    check_title_cut(world, root, fill, template.title[1].as_ref().unwrap());
                }
            }
            let handle = &world.get::<ImageNode>(fill).unwrap().image;
            assert!(
                world
                    .resource::<Assets<Image>>()
                    .get(handle)
                    .unwrap()
                    .data
                    .as_deref()
                    == Some(expected.as_slice()),
                "{skin} {name} background bytes"
            );
            if borderless {
                assert!(
                    world
                        .get::<Children>(root)
                        .unwrap()
                        .iter()
                        .all(|id| world.get::<pixel_edges::Frame>(id).is_none())
                );
            } else {
                check_installed_frame_pixels(&mut app, root, fill, &screen, directory, skin);
            }
        }
    }
}

fn check_installed_frame_pixels(
    app: &mut App,
    root: Entity,
    fill: Entity,
    screen: &Screen,
    directory: &std::path::Path,
    skin: &str,
) {
    let template = screen.template.as_ref().unwrap();
    let corner = template.border.left_top.as_ref().unwrap();
    let wanted = corner.clone();
    let cut = app
        .world_mut()
        .run_system_once(move |mut art: crate::sheets::Art| art.cut(&wanted))
        .unwrap()
        .unwrap();
    let world = app.world();
    let images = world.resource::<Assets<Image>>();
    let expected = eq_client_assets::ui::texture(directory, skin, &corner.texture).unwrap();
    assert!(
        images.get(&cut.image).unwrap().data.as_deref() == Some(expected.as_raw().as_slice()),
        "{skin} {} corner alpha bytes",
        screen.name
    );
    // perimeter::draw clips the piece images inside a separate frame node.
    let frame = world
        .get::<Children>(root)
        .unwrap()
        .iter()
        .find(|id| world.get::<pixel_edges::Frame>(*id).is_some())
        .unwrap_or_else(|| panic!("{skin} {} missing perimeter", screen.name));
    let entity = world
        .get::<Children>(frame)
        .unwrap()
        .iter()
        .find(|entity| {
            world
                .get::<ImageNode>(*entity)
                .is_some_and(|image| image.image == cut.image && image.rect == cut.rect)
        })
        .unwrap_or_else(|| panic!("{skin} {} missing left top image", screen.name));
    let source = cut.rect.unwrap();
    let dest = bounds(world, entity);
    let mut transparent_outside = 0;
    for y in 0..corner.height {
        for x in 0..corner.width {
            if expected.get_pixel(corner.x + x, corner.y + y)[3] != 0 {
                continue;
            }
            let point = dest.min
                + (UVec2::new(x, y).as_vec2() + Vec2::splat(0.5)) / source.size() * dest.size();
            if !bounds(world, fill).contains(point) {
                transparent_outside += 1;
            }
        }
    }
    assert!(
        transparent_outside > 0,
        "authored clear frame margin must show through"
    );
}

/// Real skin layout and input owners, without a native window or settings files.
fn scripted_edit_scene() -> App {
    use crate::{
        clicks,
        online::{OnlineState, testing},
        script,
        windows::{Moves, Shown},
    };
    let mut app = edit_text_app(1.0, false);
    app.insert_resource(crate::ViewerSettings(crate::ViewerConfig::default()));
    crate::init_presentation(&mut app);
    crate::systems::configure_stages(&mut app);
    crate::alarm::install(&mut app);
    crate::player_notes::install(&mut app);
    let mut online = OnlineState::new(true);
    testing::admit(&mut online, 1, testing::player(7));
    app.insert_resource(online)
        .insert_resource(crate::outbox::Outbox::new(None))
        .init_resource::<crate::spellbook::SpellNames>()
        .init_resource::<crate::hud::messages::Messages>()
        .init_resource::<Moves>()
        .init_resource::<script::RunStatus>()
        .init_resource::<ButtonInput<KeyCode>>()
        .init_resource::<ButtonInput<bevy::input::keyboard::Key>>()
        .init_resource::<ButtonInput<MouseButton>>()
        .init_resource::<Time>()
        .init_resource::<Time<Real>>()
        .add_message::<bevy::input::keyboard::KeyboardInput>()
        .add_message::<bevy::window::WindowFocused>()
        .add_message::<AppExit>()
        .add_systems(PreUpdate, (script::drive, clicks::track).chain())
        .add_systems(Update, script::observe.in_set(crate::Stage::Receive))
        .add_systems(
            Update,
            crate::chat::input.in_set(crate::keys::Keyboard::Line),
        )
        .add_systems(PostUpdate, crate::windows::block_clicks);
    let window = app
        .world_mut()
        .spawn((
            Window {
                focused: true,
                ..default()
            },
            bevy::window::PrimaryWindow,
        ))
        .id();
    app.world_mut().write_message(bevy::window::WindowFocused {
        window,
        focused: true,
    });
    let mut shown = app.world_mut().resource_mut::<Shown>();
    shown.open(WindowId::Alarm);
    shown.open(WindowId::PlayerNotes);
    app
}

fn script_edit(app: &mut App, owner: WindowId, id: &str, left: f32) -> (Entity, Entity) {
    let style = if owner == WindowId::PlayerNotes {
        "<Style_Multiline>true</Style_Multiline>"
    } else {
        ""
    };
    let mut field = synthetic("Editbox", style, SHEET);
    field.id = Some(id.into());
    let outer = draw_box(app, owner, field);
    let root = app.world().get::<ChildOf>(outer).unwrap().parent();
    app.world_mut().get_mut::<Node>(root).unwrap().left = px(left);
    app.update();
    let (words, _) = edit_words(app, outer);
    assert!(app.world().get::<Interaction>(outer).is_some());
    assert!(app.world().get::<InheritedVisibility>(outer).unwrap().get());
    assert!(bounds(app.world(), outer).size().cmpgt(Vec2::ZERO).all());
    (outer, words)
}

/// Record which real controls took a down edge and owned the keyboard then.
fn type_in_edits(app: &mut App, source: &str, fields: &[(Entity, crate::keys::Holder)]) {
    use crate::{
        keys::{Holder, Typing},
        script::{Phase, Program, RunStatus, Script},
    };
    app.insert_resource(Script::from_program(
        Program::parse(source, std::path::Path::new(".")).unwrap(),
    ));
    let mut presses = Vec::new();
    let mut releases = Vec::new();
    for ms in (0..=1600).step_by(16) {
        let mut time = app.world_mut().resource_mut::<Time<Real>>();
        let start = time.startup();
        time.update_with_instant(start + std::time::Duration::from_millis(ms));
        app.update();
        let world = app.world();
        for &(field, owner) in fields {
            if world
                .resource::<ButtonInput<MouseButton>>()
                .just_pressed(MouseButton::Left)
                && world.get::<Interaction>(field) == Some(&Interaction::Pressed)
            {
                let typing = world.resource::<Typing>();
                assert_eq!(typing.has(Holder::Alarm), owner == Holder::Alarm);
                assert_eq!(typing.has(Holder::Notes), owner == Holder::Notes);
                presses.push(field);
            }
            if world.resource::<crate::clicks::LeftButton>().clicked(field) {
                releases.push(field);
            }
        }
        app.world_mut()
            .resource_mut::<ButtonInput<MouseButton>>()
            .clear();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .clear();
    }
    let status = app.world().resource::<RunStatus>();
    assert_eq!(status.phase(), Phase::Completed, "{status:?}");
    let expected: Vec<_> = fields.iter().map(|(field, _)| *field).collect();
    assert_eq!(presses, expected);
    assert_eq!(releases, expected);
}

#[test]
fn scripted_alarm_clicks_type_in_hours_then_minutes_and_escape_blurs() {
    use crate::keys::{Holder, Typing};
    let mut app = scripted_edit_scene();
    let (hours, hour_text) = script_edit(&mut app, WindowId::Alarm, "ALRW_HoursEditbox", 8.0);
    let (minutes, minute_text) =
        script_edit(&mut app, WindowId::Alarm, "ALRW_MinutesEditbox", 108.0);
    type_in_edits(
        &mut app,
        r#"click("button", "alarm", "ALRW_HoursEditbox")
press("backspace")
press("2")
click("button", "alarm", "ALRW_MinutesEditbox")
press("backspace")
press("5")
press("escape")
press("7")"#,
        &[(hours, Holder::Alarm), (minutes, Holder::Alarm)],
    );
    let world = app.world();
    assert_eq!(world.get::<Text>(hour_text).unwrap().0, "2");
    assert_eq!(world.get::<Text>(minute_text).unwrap().0, "5");
    assert!(!world.resource::<Typing>().has(Holder::Alarm));
}

#[test]
fn scripted_notes_click_takes_typing_then_yields_to_another_field() {
    use crate::keys::{Holder, Typing};
    let mut app = scripted_edit_scene();
    let (notes, words) = script_edit(&mut app, WindowId::PlayerNotes, "PlayerNotesInput", 8.0);
    let (hours, hour_text) = script_edit(&mut app, WindowId::Alarm, "ALRW_HoursEditbox", 108.0);
    type_in_edits(
        &mut app,
        r#"click("button", "player-notes", "PlayerNotesInput")
press("A")
press("enter")
press("B")
click("button", "alarm", "ALRW_HoursEditbox")
press("backspace")
press("3")"#,
        &[(notes, Holder::Notes), (hours, Holder::Alarm)],
    );
    let world = app.world();
    assert_eq!(
        world.resource::<crate::player_notes::Notes>().text(),
        "a\nb"
    );
    assert_eq!(world.get::<Text>(words).unwrap().0, "a\nb");
    assert_eq!(world.get::<Text>(hour_text).unwrap().0, "3|");
    assert!(world.resource::<Typing>().has(Holder::Alarm));
    assert!(!world.resource::<Typing>().has(Holder::Notes));
}

#[test]
fn script_field_identity_stays_on_interactive_owners_only() {
    let mut app = edit_text_app(1.0, false);
    let passive = draw_box(&mut app, WindowId::Item, synthetic("STMLbox", "", SHEET));
    assert!(app.world().get::<Interaction>(passive).is_none());
    assert!(app.world().get::<SkinId>(passive).is_none());
    let mut field = synthetic("Editbox", "", SHEET);
    field.id = Some("SEW_NameInput".into());
    let bound = draw_box(&mut app, WindowId::SocialEdit, field);
    let id = app.world().get::<SkinId>(bound).unwrap();
    assert_eq!(id.window, WindowId::SocialEdit);
    assert_eq!(id.id, "SEW_NameInput");
    let (words, viewport) = edit_words(&mut app, bound);
    for entity in [words, viewport] {
        assert!(app.world().get::<SkinId>(entity).is_none());
    }
}
