//! The client's look: one palette and one type scale. Windows, the HUD and
//! their helpers name these instead of writing colours and sizes, so the
//! chrome stays consistent and changes in one place.
//!
//! The world's own colours (lights, markers, placeholder models) stay with
//! the scene, and colours that come from the game's data (chat channels,
//! dyes) stay data.
//!
//! Every text is in the face the official client writes in (Arial, for
//! Titanium), read from Windows' own fonts at run time and never bundled;
//! without it, Bevy's built-in face stays.
use crate::controls_base::{Button, Interaction};
use bevy::{
    asset::{AssetId, uuid_handle},
    ecs::system::EntityCommands,
    prelude::*,
};
use eq_client_core::{combat::ConColor, options::UiFont};
use std::path::{Path, PathBuf};

// Surfaces, from the back.

/// A window's body.
pub(crate) const PANEL: Color = Color::srgba(0.025, 0.032, 0.04, 0.73);
/// What covers the world entirely, such as character selection.
pub(crate) const COVER: Color = Color::srgb(0.025, 0.032, 0.04);
/// A window's title bar, or a panel standing on a cover.
pub(crate) const TITLE_BAR: Color = Color::srgb(0.055, 0.067, 0.078);
/// A group or a slot's ground inside a window.
pub(crate) const INSET: Color = Color::srgb(0.08, 0.10, 0.13);
/// An empty slot, a bar's track or a text field: the deepest surface.
pub(crate) const WELL: Color = Color::srgb(0.04, 0.05, 0.06);
/// Small surfaces over the world or other windows: tooltips, the item on
/// the cursor, notices, counts on icons.
pub(crate) const SCRIM: Color = Color::srgba(0.02, 0.03, 0.04, 0.65);
/// What lies over a control the server cannot do.
pub(crate) const VEIL: Color = Color::srgba(0.03, 0.035, 0.04, 0.54);

/// A window's or panel's surface and edge; its node gives the edge a width.
pub(crate) fn surface() -> (BackgroundColor, BorderColor) {
    (BackgroundColor(PANEL), BorderColor::all(EDGE))
}

// Edges.

/// A window's or slot's edge.
pub(crate) const EDGE: Color = Color::srgb(0.23, 0.25, 0.26);
/// The edge of a swatch or other coloured surface, light enough to show
/// against it.
pub(crate) const EDGE_LIGHT: Color = Color::srgb(0.5, 0.55, 0.6);
/// A slot that holds something.
pub(crate) const EDGE_HELD: Color = Color::srgb(0.48, 0.43, 0.31);
/// A slot under the pointer, or the tab being shown.
pub(crate) const EDGE_HOVER: Color = Color::srgb(0.88, 0.77, 0.45);
/// Whatever has the input: the item on the cursor, the chat being typed in.
pub(crate) const FOCUS: Color = Color::srgb(0.45, 0.82, 1.0);

// Controls.

/// A button at rest.
pub(crate) const BUTTON: Color = Color::srgb(0.10, 0.13, 0.17);
/// A button under the pointer.
pub(crate) const BUTTON_HOVER: Color = Color::srgb(0.16, 0.21, 0.28);
/// A button that is on: the selected row or tab, an open window's selector.
pub(crate) const BUTTON_ON: Color = Color::srgb(0.20, 0.29, 0.40);
/// A button that cannot be used now.
pub(crate) const BUTTON_OFF: Color = Color::srgb(0.055, 0.065, 0.08);
/// A button that destroys something.
pub(crate) const BUTTON_DANGER: Color = Color::srgb(0.22, 0.10, 0.10);

// Text.

/// Running text: chat, statuses, the HUD's figures.
pub(crate) const INK: Color = Color::srgb(0.72, 0.75, 0.77);
/// A window's own words: labels, buttons, names of slots and bags.
pub(crate) const INK_BRIGHT: Color = Color::srgb(0.88, 0.89, 0.91);
/// What can wait: placeholders, the names of empty slots, unusable buttons.
pub(crate) const INK_DIM: Color = Color::srgb(0.50, 0.54, 0.58);
/// Names of things and headings: items, the target, tooltips.
pub(crate) const INK_WARM: Color = Color::srgb(0.88, 0.85, 0.73);
/// A side of a trade that has clicked Trade.
pub(crate) const AGREED: Color = Color::srgb(0.45, 0.86, 0.47);
/// An item link in chat, as the official client colours it.
pub(crate) const LINK: Color = Color::srgb_u8(190, 80, 255);

// Gems and action slots.

/// Ready to use.
pub(crate) const READY: Color = Color::srgb(0.09, 0.16, 0.22);
/// Recovering, or waiting on a cast.
pub(crate) const WAITING: Color = Color::srgb(0.20, 0.14, 0.08);

// Bars.

pub(crate) const HP: Color = Color::srgb(0.60, 0.20, 0.20);
pub(crate) const MANA: Color = Color::srgb(0.20, 0.36, 0.70);
pub(crate) const STAMINA: Color = Color::srgb(0.65, 0.49, 0.18);
pub(crate) const EXPERIENCE: Color = Color::srgb(0.30, 0.52, 0.36);
pub(crate) const CAST: Color = Color::srgb(0.30, 0.50, 0.78);

/// A cast the server has not taken yet, at its pulse's brightness (0 to 1).
pub(crate) fn awaiting(pulse: f32) -> Color {
    Color::srgb(pulse * 0.6, pulse * 0.8, pulse)
}

/// How every button, tab, row and selector lights: unusable, on, under the
/// pointer, or at rest, in that order.
pub(crate) fn button(usable: bool, on: bool, interaction: Interaction) -> Color {
    if !usable {
        BUTTON_OFF
    } else if on {
        BUTTON_ON
    } else if interaction == Interaction::None {
        BUTTON
    } else {
        BUTTON_HOVER
    }
}

/// How a gem or action slot lights: under the pointer, empty, waiting, or
/// ready, in that order.
pub(crate) fn readiness(hovered: bool, empty: bool, waiting: bool) -> Color {
    if hovered {
        BUTTON_HOVER
    } else if empty {
        WELL
    } else if waiting {
        WAITING
    } else {
        READY
    }
}

/// A considered spawn's colour, as the official client shows a level
/// difference; names not yet considered are [`INK_WARM`].
pub(crate) fn con(color: Option<ConColor>) -> Color {
    match color {
        None => INK_WARM,
        Some(ConColor::Gray) => Color::srgb(0.6, 0.6, 0.6),
        Some(ConColor::Green) => Color::srgb(0.3, 0.85, 0.3),
        Some(ConColor::LightBlue) => Color::srgb(0.45, 0.85, 1.0),
        Some(ConColor::Blue) => Color::srgb(0.35, 0.5, 1.0),
        Some(ConColor::White | ConColor::Other(_)) => Color::srgb(0.95, 0.95, 0.95),
        Some(ConColor::Yellow) => Color::srgb(1.0, 0.9, 0.2),
        Some(ConColor::Red) => Color::srgb(1.0, 0.3, 0.25),
    }
}

/// The type scale: every text in the client is one of these sizes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Size {
    /// Numbers and keys on icons and slots.
    Caption,
    /// Window titles, section headings, the HUD's figures.
    Small,
    /// Running text: chat, statuses, lists.
    Body,
    /// Labels and buttons.
    Label,
    /// A window's subject: the target's name, the spellbook's page.
    Heading,
    /// Buttons and statuses on a cover.
    Large,
    /// A cover's title.
    Display,
}

impl Size {
    /// The size in logical pixels.
    pub(crate) const fn px(self) -> f32 {
        match self {
            Self::Caption => 8.0,
            Self::Small => 10.0,
            Self::Body => 11.0,
            Self::Label => 12.0,
            Self::Heading => 13.0,
            Self::Large => 15.0,
            Self::Display => 20.0,
        }
    }

    /// The next size down the scale, if any.
    pub(crate) const fn smaller(self) -> Option<Self> {
        match self {
            Self::Caption => None,
            Self::Small => Some(Self::Caption),
            Self::Body => Some(Self::Small),
            Self::Label => Some(Self::Body),
            Self::Heading => Some(Self::Label),
            Self::Large => Some(Self::Heading),
            Self::Display => Some(Self::Large),
        }
    }
}

/// Where Windows keeps a font, under the system root the environment names
/// (`SystemRoot`, else `windir`).
fn font_path(system_root: Option<&Path>, file: &str) -> Option<PathBuf> {
    Some(system_root?.join("Fonts").join(file))
}

/// The separate bold face, with the default face as its fallback.
const BOLD_FONT: Handle<Font> = uuid_handle!("722a41d9-d60d-43e6-9e9a-da586c398213");

fn windows_font(root: Option<&Path>, face: &str) -> Option<Font> {
    let file = font_path(root, face)?;
    match std::fs::read(&file) {
        Ok(bytes) => Some(Font::from_bytes(bytes)),
        Err(error) => {
            info!("No {face} at {}: {error}", file.display());
            None
        }
    }
}

/// Makes the face the installed official client writes in the face of
/// every text that names none of its own, where Windows has it. Load the
/// companion bold face separately so a static regular font stays regular.
pub(crate) fn install_font(app: &mut App, client: eq_client_assets::ui::InstalledClient) {
    let root = std::env::var_os("SystemRoot").or_else(|| std::env::var_os("windir"));
    let root = root.as_deref().map(Path::new);
    let face = client.font_file();
    let mut fonts = app.world_mut().resource_mut::<Assets<Font>>();
    if let Some(font) = face.and_then(|face| windows_font(root, face))
        && let Err(error) = fonts.insert(AssetId::default(), font)
    {
        warn!("Could not install the default font: {error}");
    }
    let bold = face
        .filter(|face| *face == "arial.ttf")
        .and_then(|_| windows_font(root, "arialbd.ttf"))
        .or_else(|| fonts.get(AssetId::default()).cloned());
    if let Some(font) = bold
        && let Err(error) = fonts.insert(BOLD_FONT.id(), font)
    {
        warn!("Could not install the bold font: {error}");
    }
}

const DEFAULT_FONT_CAPTION: &str = "Client default";

/// System families accepted by the font selector, and its unapplied choice.
#[derive(Resource)]
pub(crate) struct FontChoice {
    pub(crate) families: Vec<String>,
    pub(crate) pending: Option<UiFont>,
}

#[derive(Component)]
pub(crate) struct ApplyFont;

#[derive(Component, Clone, Debug)]
pub(crate) struct CurrentFont;

#[derive(Component)]
struct OriginalFont(bevy::text::FontSource);

pub(crate) fn font_caption(font: &UiFont) -> &str {
    if font.name().is_empty() {
        DEFAULT_FONT_CAPTION
    } else {
        font.name()
    }
}

pub(crate) fn install_font_options(app: &mut App) {
    let mut fonts = app.world_mut().resource_mut::<bevy::text::FontCx>();
    let system = std::env::var_os("SystemRoot")
        .or_else(|| std::env::var_os("windir"))
        .map(|directory| PathBuf::from(directory).join("Fonts"));
    let user = std::env::var_os("LOCALAPPDATA")
        .map(|directory| PathBuf::from(directory).join("Microsoft/Windows/Fonts"));
    fonts
        .collection
        .load_fonts_from_paths(system.into_iter().chain(user));
    let mut families: Vec<_> = fonts
        .collection
        .family_names()
        .filter(|name| !name.is_empty() && UiFont::named(name).is_some())
        .map(str::to_owned)
        .collect();
    families.sort_unstable();
    families.dedup();
    families.insert(0, DEFAULT_FONT_CAPTION.to_owned());
    app.insert_resource(FontChoice {
        families,
        pending: None,
    })
    .add_systems(
        Update,
        accept_font
            .in_set(crate::Stage::Present)
            .after(crate::skinned::drop_downs)
            .before(crate::Slot::Fill),
    )
    .add_systems(PostUpdate, draw_fonts.before(bevy::ui::UiSystems::Content));
}

fn accept_font(
    mut options: ResMut<crate::options::OptionsState>,
    mut fonts: ResMut<FontChoice>,
    session: Res<crate::online::OnlineState>,
    mut last_admission: Local<Option<u64>>,
    buttons: Query<&Interaction, (With<ApplyFont>, Changed<Interaction>)>,
) {
    let admission = session.world().session_id();
    if *last_admission != admission {
        *last_admission = admission;
        fonts.pending = None;
    }
    if buttons.iter().any(|state| *state == Interaction::Pressed)
        && let Some(font) = fonts.pending.take()
    {
        options.options.presentation.ui_font = font;
    }
}

fn draw_fonts(
    mut commands: Commands,
    options: Res<crate::options::OptionsState>,
    selection: Res<FontChoice>,
    mut fonts: Query<(Entity, &mut TextFont, Option<&OriginalFont>)>,
    mut current: Query<&mut Text, With<CurrentFont>>,
) {
    let selected = options.options.presentation.ui_font;
    let name = selected.name();
    let active = !name.is_empty() && selection.families.iter().any(|family| family == name);
    let shown = if active { selected } else { UiFont::default() };
    for mut text in &mut current {
        let caption = font_caption(&shown);
        if text.0 != caption {
            caption.clone_into(&mut text.0);
        }
    }
    let default = bevy::text::FontSource::default();
    for (entity, mut font, original) in &mut fonts {
        if !active {
            if let Some(original) = original {
                font.font = original.0.clone();
                commands.entity(entity).remove::<OriginalFont>();
            }
            continue;
        }
        if original.is_none() {
            if font.font != default && font.font != bevy::text::FontSource::Handle(BOLD_FONT) {
                continue;
            }
            commands
                .entity(entity)
                .insert(OriginalFont(font.font.clone()));
        }
        if !matches!(&font.font, bevy::text::FontSource::Family(current) if current == name) {
            font.font = name.into();
        }
    }
}

/// The client's font at this size.
pub(crate) fn font(size: Size) -> TextFont {
    TextFont {
        font_size: FontSize::Px(size.px()),
        ..default()
    }
}

/// The client's bold face at this size.
pub(crate) fn bold_font(size: Size) -> TextFont {
    font(size)
        .with_font(BOLD_FONT)
        .with_font_weight(FontWeight::BOLD)
}

/// A text in this size and colour.
pub(crate) fn text(
    value: impl Into<String>,
    size: Size,
    ink: Color,
) -> (Text, TextFont, TextColor) {
    (Text::new(value), font(size), TextColor(ink))
}

/// A window's own words, in [`INK_BRIGHT`].
pub(crate) fn label(parent: &mut ChildSpawnerCommands, value: &str, size: Size) {
    parent.spawn(text(value, size, INK_BRIGHT));
}

/// A button carrying its marker, with its words; it lights by [`button`]
/// once a system does so, and starts at rest.
pub(crate) fn button_with<'a>(
    parent: &'a mut ChildSpawnerCommands,
    marker: impl Bundle,
    value: &str,
    size: Size,
) -> EntityCommands<'a> {
    let mut button = parent.spawn((
        Button,
        marker,
        Node {
            padding: UiRect::axes(px(8), px(3)),
            ..default()
        },
        BackgroundColor(BUTTON),
    ));
    button.with_child(text(value, size, INK_BRIGHT));
    button
}

/// Centers a line in its box. Auto margins absorb spare room and leave an
/// oversized name at the left edge so clipping keeps the start readable.
pub(crate) fn centered_line(parent: &mut ChildSpawnerCommands, bounds: Node, text: impl Bundle) {
    parent
        .spawn(Node {
            align_items: AlignItems::Center,
            overflow: Overflow::clip(),
            ..bounds
        })
        .with_child((
            text,
            Node {
                flex_shrink: 0.0,
                margin: UiRect::axes(Val::Auto, px(0)),
                ..default()
            },
            TextLayout::new(Justify::Left, LineBreak::NoWrap),
        ));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn buttons_light_unusable_then_on_then_hovered() {
        assert_eq!(button(false, true, Interaction::Hovered), BUTTON_OFF);
        assert_eq!(button(true, true, Interaction::Hovered), BUTTON_ON);
        assert_eq!(button(true, false, Interaction::Pressed), BUTTON_HOVER);
        assert_eq!(button(true, false, Interaction::None), BUTTON);
    }

    #[test]
    fn the_face_is_read_from_the_windows_fonts_for_either_client() {
        use eq_client_assets::ui::InstalledClient;
        let face = InstalledClient::Titanium.font_file().unwrap();
        assert_eq!(
            font_path(Some(Path::new("C:/Windows")), face),
            Some(Path::new("C:/Windows").join("Fonts").join("arial.ttf"))
        );
        assert_eq!(font_path(None, face), None);
        // The Mac-era client's face is unchecked (item 6.152): it writes in
        // the same face, never the built-in monospace one.
        assert_eq!(InstalledClient::EqMac.font_file(), Some(face));
    }

    #[test]
    fn the_type_scale_grows() {
        let sizes = [
            Size::Caption,
            Size::Small,
            Size::Body,
            Size::Label,
            Size::Heading,
            Size::Large,
            Size::Display,
        ];
        assert!(sizes.windows(2).all(|pair| pair[0].px() < pair[1].px()));
        // Stepping down walks the same scale.
        assert!(
            sizes
                .windows(2)
                .all(|pair| pair[1].smaller() == Some(pair[0]))
        );
        assert_eq!(Size::Caption.smaller(), None);
    }
}

#[cfg(test)]
mod font_options_tests {
    use super::*;

    #[test]
    fn staged_ui_font_reflows_default_and_bold_only_after_accept_and_restores_on_reset() {
        let mut app = App::new();
        let face = UiFont::named("Segoe UI").unwrap();
        app.init_resource::<crate::options::OptionsState>()
            .insert_resource(crate::online::OnlineState::new(false))
            .insert_resource(FontChoice {
                families: vec![DEFAULT_FONT_CAPTION.to_owned(), face.name().to_owned()],
                pending: Some(face),
            })
            .add_systems(Update, (accept_font, draw_fonts).chain());
        let regular = app.world_mut().spawn(font(Size::Small)).id();
        let bold = app.world_mut().spawn(bold_font(Size::Small)).id();
        let custom_source = bevy::text::FontSource::monospace();
        let custom = app
            .world_mut()
            .spawn(TextFont {
                font: custom_source.clone(),
                ..default()
            })
            .id();
        let accept = app.world_mut().spawn((ApplyFont, Interaction::None)).id();
        let font_source =
            |app: &App, entity| app.world().get::<TextFont>(entity).unwrap().font.clone();
        app.update();
        assert_eq!(
            font_source(&app, regular),
            bevy::text::FontSource::default()
        );
        app.world_mut()
            .entity_mut(accept)
            .insert(Interaction::Pressed);
        app.update();
        assert_eq!(font_source(&app, regular), face.name().into());
        assert_eq!(font_source(&app, bold), face.name().into());
        assert_eq!(font_source(&app, custom), custom_source);

        app.world_mut()
            .resource_mut::<crate::options::OptionsState>()
            .options
            .presentation
            .ui_font = UiFont::default();
        app.update();
        assert_eq!(
            font_source(&app, regular),
            bevy::text::FontSource::default()
        );
        assert_eq!(
            font_source(&app, bold),
            bevy::text::FontSource::Handle(BOLD_FONT)
        );
    }
}
