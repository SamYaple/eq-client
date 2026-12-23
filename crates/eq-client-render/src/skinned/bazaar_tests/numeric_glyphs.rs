//! Test-only ink witnesses: portable and installed faces remain distinct.
use super::*;
use crate::controls_base::ClipRect as _;
use bevy::{
    app::{HierarchyPropagatePlugin, PropagateSet, TaskPoolPlugin},
    asset::{AssetId, AssetPlugin},
    camera::{ComputedCameraValues, RenderTargetInfo},
    image::ImagePlugin,
    math::Affine2,
    render::render_resource::TextureFormat,
    text::{FontAtlasSet, FontSource, TextLayoutInfo, TextPlugin},
    ui::{
        CalculatedClip, ui_layout_system,
        ui_surface::UiSurface,
        update::{propagate_ui_target_cameras, update_clipping_system},
        widget::{measure_text_system, text_system},
    },
};

#[path = "numeric_edits.rs"]
mod edits;

fn shaping(app: &mut App, scale: f32) {
    // UiPlugin requires this of every text box; a field already spawned
    // needs it put on.
    let fields: Vec<_> = app
        .world_mut()
        .query_filtered::<Entity, With<bevy::text::EditableText>>()
        .iter(app.world())
        .collect();
    // Fields made later get it as UiPlugin gives it.
    let _ = app.try_register_required_components::<
        bevy::text::EditableText,
        bevy::ui::widget::EditableTextContentSizeState,
    >();
    for field in fields {
        app.world_mut()
            .entity_mut(field)
            .insert(bevy::ui::widget::EditableTextContentSizeState::default());
    }
    app.add_plugins((
        TaskPoolPlugin::default(),
        AssetPlugin::default(),
        ImagePlugin::default(),
        TextPlugin,
        bevy::camera::visibility::VisibilityPlugin,
    ))
    .init_resource::<Assets<Mesh>>()
    .init_resource::<Assets<bevy::mesh::skinning::SkinnedMeshInverseBindposes>>()
    .add_plugins(HierarchyPropagatePlugin::<ComputedUiTargetCamera>::new(
        PostUpdate,
    ))
    .add_plugins(HierarchyPropagatePlugin::<ComputedUiRenderTargetInfo>::new(
        PostUpdate,
    ))
    .init_resource::<UiSurface>()
    .init_resource::<bevy::text::RemSize>()
    .insert_resource(UiScale(scale))
    .add_systems(
        PostUpdate,
        (
            propagate_ui_target_cameras,
            reflow::update,
            bevy::ui::widget::update_editable_text_content_size,
            bevy::ui::widget::update_editable_text_styles,
            measure_text_system.in_set(bevy::ui::UiSystems::Content),
            ui_layout_system,
            bevy::ui::widget::sync_editable_text_viewports,
            bevy::ecs::schedule::ApplyDeferred,
            text_system,
            bevy::ui::widget::update_editable_text_layout,
            pixel_edges::snap,
            update_clipping_system,
        )
            .chain()
            .after(bevy::text::load_font_assets_into_font_collection)
            .after(bevy::text::detect_text_needs_rerender),
    )
    .configure_sets(
        PostUpdate,
        PropagateSet::<ComputedUiTargetCamera>::default()
            .after(propagate_ui_target_cameras)
            .before(measure_text_system),
    )
    .configure_sets(
        PostUpdate,
        PropagateSet::<ComputedUiRenderTargetInfo>::default()
            .after(propagate_ui_target_cameras)
            .before(measure_text_system),
    );
    app.world_mut().spawn((
        Camera2d,
        Camera {
            computed: ComputedCameraValues {
                target_info: Some(RenderTargetInfo {
                    physical_size: UVec2::new(1024, 768),
                    scale_factor: 1.0,
                }),
                ..default()
            },
            ..default()
        },
    ));
}

// Keep font data in memory only: no Debug, serialization, path or hash output.
#[derive(Resource)]
struct InstalledFace(Vec<u8>);

fn install_titanium_face(app: &mut App) {
    use eq_client_assets::ui::InstalledClient;
    let root = std::env::var_os("SystemRoot")
        .or_else(|| std::env::var_os("windir"))
        .expect("Installed ink controls require the Windows font directory");
    let directory = PathBuf::from(root).join("Fonts");
    let expected = std::fs::read(directory.join("arial.ttf"))
        .expect("Installed ink controls require local Arial");
    let expected_bold =
        std::fs::read(directory.join("arialbd.ttf")).unwrap_or_else(|_| expected.clone());
    // Match production: TextPlugin has already created Assets<Font>, then the
    // Titanium installer replaces the default face before any UI update.
    crate::theme::install_font(app, InstalledClient::Titanium);
    crate::theme::install_font_options(app);
    let fonts = app.world().resource::<Assets<Font>>();
    let regular = fonts.get(bevy::asset::AssetId::default()).unwrap();
    assert!(
        regular.data.as_ref() == expected.as_slice(),
        "Installed regular face mismatch"
    );
    let FontSource::Handle(bold) = crate::theme::bold_font(crate::theme::Size::Body).font else {
        panic!("Production bold face must have an asset handle");
    };
    assert!(
        fonts.get(bold.id()).unwrap().data.as_ref() == expected_bold.as_slice(),
        "Installed companion bold or fallback mismatch"
    );
    app.insert_resource(InstalledFace(expected));
}

fn words(app: &mut App) -> Vec<(Entity, Field)> {
    app.world_mut()
        .query::<(Entity, &crate::bazaar::Words)>()
        .iter(app.world())
        .filter_map(|(entity, words)| {
            matches!(words.0, Field::MinPrice | Field::MaxLevel).then_some((entity, words.0))
        })
        .collect()
}

fn settle(app: &mut App) {
    // Bounded font/asset setup, not a retry of a failed visibility assertion.
    for _ in 0..8 {
        app.update();
        let fields = words(app);
        if fields.len() == 2
            && fields.iter().all(|(entity, _)| {
                app.world()
                    .get::<TextLayoutInfo>(*entity)
                    .is_some_and(|layout| !layout.glyphs.is_empty())
            })
        {
            return;
        }
    }
    panic!("The production theme font did not produce numeric glyphs");
}

/// Read nonzero atlas alpha, excluding padding, rather than equating a glyph's
/// texture quad or the Text node's size with its actual visible ink.
fn ink(image: &Image, rect: Rect) -> Rect {
    assert_eq!(
        image.texture_descriptor.format,
        TextureFormat::Rgba8UnormSrgb
    );
    let width = image.texture_descriptor.size.width;
    let data = image.data.as_ref().expect("CPU glyph atlas pixels");
    let start = rect.min.as_uvec2();
    let end = rect.max.as_uvec2();
    assert!(
        end.cmple(UVec2::new(width, image.texture_descriptor.size.height))
            .all()
    );
    let mut min = UVec2::splat(u32::MAX);
    let mut max = UVec2::ZERO;
    for y in start.y..end.y {
        for x in start.x..end.x {
            let pixel = (u64::from(y) * u64::from(width) + u64::from(x)) * 4 + 3;
            if data[usize::try_from(pixel).unwrap()] != 0 {
                min = min.min(UVec2::new(x, y));
                max = max.max(UVec2::new(x + 1, y + 1));
            }
        }
    }
    assert_ne!(min, UVec2::splat(u32::MAX), "Numeric glyph has no ink");
    Rect::from_corners(min.as_vec2() - rect.min, max.as_vec2() - rect.min)
}

fn glyph_rect(transform: Affine2, local: Rect) -> Rect {
    let corners = [
        local.min,
        Vec2::new(local.max.x, local.min.y),
        local.max,
        Vec2::new(local.min.x, local.max.y),
    ]
    .map(|p| transform.transform_point2(p));
    Rect::from_corners(
        corners
            .into_iter()
            .fold(Vec2::splat(f32::INFINITY), Vec2::min),
        corners
            .into_iter()
            .fold(Vec2::splat(f32::NEG_INFINITY), Vec2::max),
    )
}

fn verified_face(world: &World, font: &TextFont) -> (u32, &'static str) {
    let theme = crate::theme::font(crate::theme::Size::Body);
    assert_eq!(font.font, theme.font);
    assert_eq!(font.font_size, theme.font_size);
    let fonts = world.resource::<Assets<Font>>();
    let regular = fonts.get(bevy::asset::AssetId::default()).unwrap();
    let installed = world.get_resource::<InstalledFace>();
    let expected_bytes = installed.map_or(bevy::text::DEFAULT_FONT_DATA, |face| face.0.as_slice());
    assert!(
        regular.data.as_ref() == expected_bytes,
        "Default face changed before measurement"
    );
    let regular_id = u32::try_from(regular.data.id()).expect("Runtime font identifier overflow");
    if installed.is_some() {
        assert!(
            world
                .resource::<crate::options::OptionsState>()
                .options
                .presentation
                .ui_font
                .name()
                .is_empty(),
            "Installed ink control requires the client default font option"
        );
    }
    let label = if installed.is_some() {
        "installed Arial, verified in memory"
    } else {
        "portable bundled face, verified in memory"
    };
    (regular_id, label)
}

fn verify_glyph_face(atlases: &FontAtlasSet, texture: AssetId<Image>, regular_id: u32) {
    let faces: Vec<_> = atlases
        .iter()
        .filter_map(|(key, list)| {
            list.iter()
                .any(|atlas| atlas.texture.id() == texture)
                .then_some(key)
        })
        .collect();
    assert_eq!(
        faces.len(),
        1,
        "Glyph atlas must identify one resolved face"
    );
    assert!(
        faces[0].id == regular_id && faces[0].index == 0,
        "Numeric glyph resolved to a different font face"
    );
}

fn assert_ink_visible(app: &mut App, scale: f32) {
    settle(app);
    assert_values_visible(
        app,
        scale,
        &[(Field::MinPrice, "0"), (Field::MaxLevel, "70")],
        false,
    );
}

fn assert_values_visible(
    app: &mut App,
    scale: f32,
    values: &[(Field, &str)],
    horizontal_clip: bool,
) {
    let fields: Vec<_> = app
        .world_mut()
        .query::<(Entity, &crate::bazaar::Words)>()
        .iter(app.world())
        .filter_map(|(entity, words)| {
            values
                .iter()
                .find_map(|(field, value)| (*field == words.0).then_some((entity, *field, *value)))
        })
        .collect();
    assert_eq!(fields.len(), values.len());
    let mut failures = Vec::new();
    for (entity, field, expected) in fields {
        let world = app.world();
        let text = world.get::<bevy::text::EditableText>(entity).unwrap();
        assert_eq!(text.value().to_string(), expected);
        let font = world.get::<TextFont>(entity).unwrap();
        let (regular_id, face) = verified_face(world, font);
        let layout = world.get::<TextLayoutInfo>(entity).unwrap();
        assert_eq!(layout.glyphs.len(), expected.chars().count());
        if expected.is_empty() {
            continue;
        }
        assert_eq!(layout.scale_factor.to_bits(), scale.to_bits());
        let node = world.get::<ComputedNode>(entity).unwrap();
        // Match Bevy's UI text extraction: glyph positions are already physical
        // pixels; the content-box translation must not apply UI scale twice.
        let global = Affine2::from(*world.get::<UiGlobalTransform>(entity).unwrap());
        let scroll = world.get::<bevy::text::EditableText>(entity);
        let transform = global
            * Affine2::from_translation(
                node.content_box().min - scroll.map_or(Vec2::ZERO, |s| s.viewport.offset),
            );
        let mut clip = world
            .get::<CalculatedClip>(entity)
            .expect("Final scroller clip")
            .clip_rect();
        if scroll.is_some() {
            clip = clip.intersect(Rect::from_center_size(
                global.translation + node.content_box().center(),
                node.content_box().size(),
            ));
        }
        let images = world.resource::<Assets<Image>>();
        let atlases = world.resource::<FontAtlasSet>();
        for glyph in &layout.glyphs {
            verify_glyph_face(atlases, glyph.atlas_info.texture, regular_id);
            let local = ink(
                images.get(glyph.atlas_info.texture).unwrap(),
                glyph.atlas_info.rect,
            );
            let top_left = glyph.position - glyph.atlas_info.rect.size() / 2.0;
            let bounds = glyph_rect(
                transform,
                Rect::from_corners(local.min + top_left, local.max + top_left),
            );
            eprintln!(
                "field={field:?} value={expected} face={face} size={:?} scale={scale} ink={bounds:?} clip={clip:?}",
                font.font_size
            );
            let vertical = bounds.min.y >= clip.min.y && bounds.max.y <= clip.max.y;
            let horizontal = bounds.min.x >= clip.min.x && bounds.max.x <= clip.max.x;
            if !vertical || (!horizontal_clip && !horizontal) {
                failures.push((field, bounds, clip));
            }
        }
    }
    assert!(
        failures.is_empty(),
        "Shaped numeric ink is clipped: {failures:?}"
    );
}

fn custom(height: f32, scale: f32, installed: bool) -> (App, mpsc::Receiver<ClientCommand>) {
    custom_width(height, scale, installed, 62.0)
}

fn custom_width(
    height: f32,
    scale: f32,
    installed: bool,
    width: f32,
) -> (App, mpsc::Receiver<ClientCommand>) {
    use eq_client_assets::sidl::{Border, Piece, WindowTemplate};
    let xml = format!(
        r#"<XML>
<Editbox item="Min"><ScreenID>BZR_MinPriceInput</ScreenID><Location><X>10</X><Y>20</Y></Location><Size><CX>{width}</CX><CY>{height}</CY></Size></Editbox>
<Editbox item="Max"><ScreenID>BZR_MaxLevelInput</ScreenID><Location><X>90</X><Y>20</Y></Location><Size><CX>{width}</CX><CY>{height}</CY></Size></Editbox>
<Editbox item="MaxPrice"><ScreenID>BZR_MaxPriceInput</ScreenID><Location><X>10</X><Y>70</Y></Location><Size><CX>{width}</CX><CY>{height}</CY></Size></Editbox>
<Editbox item="MinLevel"><ScreenID>BZR_MinLevelInput</ScreenID><Location><X>90</X><Y>70</Y></Location><Size><CX>{width}</CX><CY>{height}</CY></Size></Editbox>
<Editbox item="Name"><ScreenID>BZR_ItemNameInput</ScreenID><Location><X>10</X><Y>120</Y></Location><Size><CX>180</CX><CY>20</CY></Size></Editbox>
<Screen item="BazaarSearchWnd"><Size><CX>200</CX><CY>150</CY></Size><Pieces>Min</Pieces><Pieces>Max</Pieces><Pieces>MaxPrice</Pieces><Pieces>MinLevel</Pieces><Pieces>Name</Pieces></Screen></XML>"#
    );
    let mut screen = Library::parse("<XML/>", "<XML/>")
        .unwrap()
        .screen(&xml, "BazaarSearchWnd")
        .unwrap();
    let edge = Piece {
        texture: "synthetic-numeric-border.tga".into(),
        x: 0,
        y: 0,
        width: 2,
        height: 2,
    };
    for (_, element) in &mut screen.pieces {
        if let Element::TextBox(text) = element {
            text.template = Some(WindowTemplate {
                border: Border {
                    top: Some(edge.clone()),
                    bottom: Some(edge.clone()),
                    ..default()
                },
                ..default()
            });
        }
    }
    let directory = Path::new("synthetic-bazaar-numeric-ink");
    let (app, received) = fixture_with_setup(directory, "custom", None, move |app| {
        shaping(app, scale);
        if installed {
            install_titanium_face(app);
        }
        let mut screens = Screens::default();
        let key = (directory.to_owned(), "custom".to_owned());
        screens.libraries.insert(key.clone(), None);
        screens
            .screens
            .insert((key, "BazaarSearchWnd"), Some(screen));
        app.insert_resource(screens)
            .insert_resource(crate::window_skins::all());
    });
    assert!(received.try_recv().is_err());
    (app, received)
}

#[test]
fn bazaar_numeric_portable_ink_fits_healthy_custom_edits_at_both_scales() {
    for scale in [1.0, 1.5] {
        let (mut app, received) = custom(44.0, scale, false);
        assert_ink_visible(&mut app, scale);
        assert!(received.try_recv().is_err());
    }
}

#[test]
fn bazaar_numeric_portable_twenty_pixel_edits_keep_all_ink_at_scale_one() {
    let (mut app, _received) = custom(20.0, 1.0, false);
    assert_ink_visible(&mut app, 1.0);
}

#[test]
fn bazaar_numeric_portable_twenty_pixel_edits_keep_all_ink_at_scale_one_and_a_half() {
    let (mut app, _received) = custom(20.0, 1.5, false);
    assert_ink_visible(&mut app, 1.5);
}

fn installed(skin: &str, scale: f32) {
    let (mut healthy, received) = custom(44.0, scale, true);
    assert_ink_visible(&mut healthy, scale);
    assert!(received.try_recv().is_err());
    eprintln!("Installed Arial healthy custom control passed");
    let directory = PathBuf::from(std::env::var_os("EQ_PROBE_INSTALL").unwrap());
    let (mut app, received) = fixture_with_setup(&directory, skin, None, |app| {
        shaping(app, scale);
        install_titanium_face(app);
    });
    assert_ink_visible(&mut app, scale);
    assert!(received.try_recv().is_err());
    edits::exercise(&mut app, &received, scale);
}

#[test]
#[ignore = "requires EQ_PROBE_INSTALL, Windows Arial and genuine default Bazaar skin"]
fn bazaar_numeric_installed_default_ink_at_scale_one() {
    installed("default", 1.0);
}

#[test]
#[ignore = "requires EQ_PROBE_INSTALL, Windows Arial and genuine default Bazaar skin"]
fn bazaar_numeric_installed_default_ink_at_scale_one_and_a_half() {
    installed("default", 1.5);
}

#[test]
#[ignore = "requires EQ_PROBE_INSTALL, Windows Arial and genuine Velious Bazaar skin"]
fn bazaar_numeric_installed_velious_ink_at_scale_one() {
    installed("velious", 1.0);
}

#[test]
#[ignore = "requires EQ_PROBE_INSTALL, Windows Arial and genuine Velious Bazaar skin"]
fn bazaar_numeric_installed_velious_ink_at_scale_one_and_a_half() {
    installed("velious", 1.5);
}
