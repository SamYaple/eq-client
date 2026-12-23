//! The installed client's interface definitions (SIDL): the windows a skin
//! defines, what each shows and where, and the texture pieces they are drawn
//! with. Read at runtime from the user's installation, so no skin data is
//! copied into this project and a custom skin carries over.
//!
//! A skin's files define elements once at the top level, by name: pieces of
//! textures (`Ui2DAnimation`), window chrome (`WindowDrawTemplate`), and the
//! gauges, labels and images a window lists as its `Pieces`.
use super::ui::{Area, UiLayoutError, skin_file};
use std::{collections::HashMap, path::Path};

/// A rectangle cut from one of the skin's textures: the first frame of a
/// `Ui2DAnimation`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Piece {
    /// The texture file, in the skin's directory.
    pub texture: String,
    /// Left edge in the texture.
    pub x: u32,
    /// Top edge in the texture.
    pub y: u32,
    /// Width.
    pub width: u32,
    /// Height.
    pub height: u32,
}

/// A skin animation laid out as a grid of cells over its frames' sheets
/// (`<Grid>true</Grid>`), as the gem icons (`A_SpellGems`) are: each frame
/// is one sheet, in order, cut into cells of one size.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IconGrid {
    /// The sheets, as their frames place them.
    pub sheets: Vec<Piece>,
    /// A cell's width.
    pub cell_width: u32,
    /// A cell's height.
    pub cell_height: u32,
    /// Whether cells count down each column first (`<Vertical>`); the stock
    /// skins' count across each row first.
    pub vertical: bool,
}

impl IconGrid {
    /// The cell numbered `index`, counting from 0 across the first sheet's
    /// whole cells, then the next sheet's; None past the last. The
    /// numbering is inferred from the skin files until the program's cell
    /// lookup is read (recording checklist item 6.287).
    #[must_use]
    pub fn cell(&self, index: u32) -> Option<Piece> {
        let mut index = index;
        for sheet in &self.sheets {
            let across = sheet.width.checked_div(self.cell_width)?;
            let down = sheet.height.checked_div(self.cell_height)?;
            if across == 0 || down == 0 {
                return None;
            }
            let cells = across.checked_mul(down)?;
            if index >= cells {
                index -= cells;
                continue;
            }
            let (column, row) = if self.vertical {
                (index / down, index % down)
            } else {
                (index % across, index / across)
            };
            return Some(Piece {
                texture: sheet.texture.clone(),
                x: sheet.x.checked_add(column.checked_mul(self.cell_width)?)?,
                y: sheet.y.checked_add(row.checked_mul(self.cell_height)?)?,
                width: self.cell_width,
                height: self.cell_height,
            });
        }
        None
    }
}

/// A window's frame: corners, edges and the end caps of its vertical sides.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Border {
    /// The top left corner.
    pub top_left: Option<Piece>,
    /// The top edge, stretched between the corners.
    pub top: Option<Piece>,
    /// The top right corner.
    pub top_right: Option<Piece>,
    /// The right side's top end, below the top right corner.
    pub right_top: Option<Piece>,
    /// The right edge.
    pub right: Option<Piece>,
    /// The right side's bottom end, above the bottom right corner.
    pub right_bottom: Option<Piece>,
    /// The bottom right corner.
    pub bottom_right: Option<Piece>,
    /// The bottom edge.
    pub bottom: Option<Piece>,
    /// The bottom left corner.
    pub bottom_left: Option<Piece>,
    /// The left side's top end, below the top left corner.
    pub left_top: Option<Piece>,
    /// The left edge.
    pub left: Option<Piece>,
    /// The left side's bottom end, above the bottom left corner.
    pub left_bottom: Option<Piece>,
}

/// A frame drawn around a box from pieces (`FrameTemplate`), as a tab's,
/// a page's or a list's column heading's: its corners and edges, and the
/// caps at the ends of its sides. A frame open at the bottom, as a tab's,
/// has no bottom pieces; a heading's is its left end, its middle,
/// stretched, and its right end.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FrameLook {
    /// The top left corner.
    pub top_left: Option<Piece>,
    /// The top edge, stretched between the corners.
    pub top: Option<Piece>,
    /// The top right corner.
    pub top_right: Option<Piece>,
    /// The left side's top end, below the top left corner.
    pub left_top: Option<Piece>,
    /// The left side, stretched between its ends; a heading's left end.
    pub left: Option<Piece>,
    /// The left side's bottom end.
    pub left_bottom: Option<Piece>,
    /// The right side's top end.
    pub right_top: Option<Piece>,
    /// The right side, stretched between its ends; a heading's right end.
    pub right: Option<Piece>,
    /// The right side's bottom end.
    pub right_bottom: Option<Piece>,
    /// The bottom left corner.
    pub bottom_left: Option<Piece>,
    /// The bottom edge, stretched between the corners.
    pub bottom: Option<Piece>,
    /// The bottom right corner.
    pub bottom_right: Option<Piece>,
    /// A heading's middle, stretched between its ends.
    pub middle: Option<Piece>,
}

/// How a window is drawn: its tiled background, its border and its title
/// bar's left, middle and right pieces.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WindowTemplate {
    /// The texture tiled behind the window.
    pub background: Option<String>,
    /// The frame around the window.
    pub border: Border,
    /// The title bar's left end, its middle, stretched, and its right end.
    pub title: [Option<Piece>; 3],
    /// The title bar's close box, in each of its states.
    pub close_box: Option<ButtonLook>,
    /// The title bar's minimize box, in each of its states.
    pub minimize_box: Option<ButtonLook>,
    /// The vertical scrollbar of a box drawn with it that scrolls.
    pub scrollbar: Option<ScrollbarLook>,
}

/// How a vertical scrollbar is drawn: its two arrows, its thumb and the
/// gutter the thumb runs in between them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ScrollbarLook {
    /// The arrow at the top, in each of its states.
    pub up: ButtonLook,
    /// The arrow at the bottom, in each of its states.
    pub down: ButtonLook,
    /// The thumb's top, its middle, stretched, and its bottom.
    pub thumb: [Option<Piece>; 3],
    /// The texture stretched along the gutter, in the skin's directory.
    pub gutter: Option<String>,
    /// The colour the gutter's texture is tinted with.
    pub gutter_tint: Option<[u8; 3]>,
}

/// How a gauge is drawn: its empty bar, its fill, the lines over it and its
/// end caps.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GaugeLook {
    /// The empty bar.
    pub background: Option<Piece>,
    /// The bar's filled part, tinted.
    pub fill: Option<Piece>,
    /// The tick lines over the bar.
    pub lines: Option<Piece>,
    /// The tinted line showing progress within one fifth of the gauge.
    pub lines_fill: Option<Piece>,
    /// The bar's left end.
    pub cap_left: Option<Piece>,
    /// The bar's right end.
    pub cap_right: Option<Piece>,
}

/// A bar that shows a fraction, such as the player's hit points, with a
/// line of text above it.
#[derive(Clone, Debug, PartialEq)]
pub struct Gauge {
    /// Where the gauge sits in its window.
    pub area: Area,
    /// What the gauge shows: the official client's numbering, such as 1 for
    /// the player's hit points and 6 for the target's.
    pub eq_type: Option<u32>,
    /// How it is drawn.
    pub look: GaugeLook,
    /// The fill's colour.
    pub fill_tint: Option<[u8; 3]>,
    /// Whether the skin enables the within-bubble line.
    pub draw_lines_fill: bool,
    /// Tint applied to the within-bubble line.
    pub lines_fill_tint: Option<[u8; 3]>,
    /// The text's colour.
    pub text_color: Option<[u8; 3]>,
    /// The text's offset from the gauge's top left.
    pub text_offset: (f32, f32),
    /// How far down the gauge the bar sits (`GaugeOffsetY`), 16 where the
    /// skin leaves it out. Below zero, the bar starts above the gauge, and a
    /// thin gauge shows only the rows of it inside, as the default skin's
    /// pet line does.
    pub bar_offset: f32,
    /// Where the bar starts from the gauge's left (`GaugeOffsetX`): its left
    /// end, then the bar its fill grows along, each piece at its own size.
    /// Skins set it below zero to show only part of a bar, or, with a fill
    /// wider than the gauge, to make one step of a bar coloured in steps, as
    /// the Velious skin's hit point bars are.
    pub bar_left: f32,
}

/// How a button is drawn in each of its states.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ButtonLook {
    /// At rest.
    pub normal: Option<Piece>,
    /// Held down, or on.
    pub pressed: Option<Piece>,
    /// Under the pointer.
    pub flyby: Option<Piece>,
    /// Unusable.
    pub disabled: Option<Piece>,
    /// On, and under the pointer.
    pub pressed_flyby: Option<Piece>,
}

/// A button.
#[derive(Clone, Debug, PartialEq)]
pub struct Button {
    /// What the window calls it (`ScreenID`), such as `CSPW_SpellBook`.
    pub id: Option<String>,
    /// Where it sits in its window.
    pub area: Area,
    /// Whether the skin gives its place (`Location`); some skins leave the
    /// effects windows' buttons for the client to place.
    pub placed: bool,
    /// Where it sits when it stretches with its window instead
    /// (`AutoStretch`), such as a Done button kept to the bottom corner.
    pub anchors: Option<Anchors>,
    /// How it is drawn.
    pub look: ButtonLook,
    /// Whether it stays on once pressed, as a window's toggle does.
    pub checkbox: bool,
    /// Its words, if it has any.
    pub text: Option<String>,
    /// Its words' colour.
    pub text_color: Option<[u8; 3]>,
    /// The official client's font number for its words, from 1 for the
    /// smallest, where the skin gives one.
    pub font: Option<u8>,
    /// The pictures on the button, over its look, in each state: a coin on a
    /// money button, or the box and the tick of some checkboxes. None where
    /// the skin names none, or a grid animation ([`Self::decal_grid`]).
    pub decal: Option<ButtonLook>,
    /// The grid animation the skin names as the button's picture, such as
    /// `A_DragItem` for a bag's icon or `BuffIcons` for a buff's: its sheets
    /// hold many pictures and the window picks one cell, so the sheet is
    /// never drawn whole. Where the window has picked none, nothing is
    /// drawn (program read R29 (a)).
    pub decal_grid: Option<String>,
    /// Where the picture sits, from the button's top left, and its size.
    pub decal_area: Option<Area>,
    /// The tooltip the skin gives it.
    pub tooltip: Option<String>,
}

impl Button {
    /// Where the button sits inside a container of this size: where its
    /// anchors put it, or else where the skin places it. A stretching
    /// button may have no `Size` at all, its anchors alone giving its
    /// rectangle (the Mac-era skin's item display icon button).
    #[must_use]
    pub fn area_in(&self, width: f32, height: f32) -> Area {
        self.anchors
            .map_or(self.area, |anchors| anchors.within(width, height))
    }
}

/// A slot that holds an item: one of the player's, or of a container.
#[derive(Clone, Debug, PartialEq)]
pub struct InvSlot {
    /// What the window calls it, such as `InvSlot1`.
    pub id: Option<String>,
    /// Where it sits in its window.
    pub area: Area,
    /// Where it sits when it stretches with its window instead
    /// (`AutoStretch`), as a skin may keep a bag's second column to the
    /// window's right edge.
    pub anchors: Option<Anchors>,
    /// The slot's number in the official client's numbering (`EQType`): the
    /// Titanium inventory slot for the player's own, the place in the
    /// container for a container's.
    pub slot: Option<u32>,
    /// What the empty slot shows, such as an ear for an ear slot.
    pub background: Option<Piece>,
}

impl InvSlot {
    /// Where the slot sits inside a container of this size: where its
    /// anchors put it, or else where the skin places it.
    #[must_use]
    pub fn area_in(&self, width: f32, height: f32) -> Area {
        self.anchors
            .map_or(self.area, |anchors| anchors.within(width, height))
    }
}

/// One page of a set of tabs.
#[derive(Clone, Debug, PartialEq)]
pub struct Page {
    /// What the window calls it.
    pub name: String,
    /// The words on its tab.
    pub title: Option<String>,
    /// Where it sits in its window, when the skin places it.
    pub area: Option<Area>,
    /// How its frame is drawn.
    pub template: Option<WindowTemplate>,
    /// What it shows.
    pub pieces: Vec<(String, Element)>,
    /// The picture on its tab, and while it is the page shown.
    pub icon: [Option<Piece>; 2],
    /// The colour of its tab's words, and while it is the page shown.
    pub title_colors: [Option<[u8; 3]>; 2],
    /// What its tab says under the pointer.
    pub tooltip: Option<String>,
}

/// Pages behind tabs, one shown at a time.
#[derive(Clone, Debug, PartialEq)]
pub struct TabBox {
    /// What the window calls it.
    pub name: String,
    /// Where it sits in its container; None where the skin stretches it
    /// over the container.
    pub area: Option<Area>,
    /// Its pages, the first shown until another is chosen.
    pub pages: Vec<Page>,
    /// The frame around each tab (`TabBorderTemplate`).
    pub tab_frame: Option<FrameLook>,
    /// The frame around the page shown (`PageBorderTemplate`).
    pub page_frame: Option<FrameLook>,
}

/// A window inside a window, such as the inventory's character view or the
/// pet window's buffs.
#[derive(Clone, Debug, PartialEq)]
pub struct View {
    /// What the window calls it, such as `IW_CharacterView`.
    pub name: String,
    /// Where it sits in its window.
    pub area: Area,
    /// Where it sits when it stretches with its window instead
    /// (`AutoStretch`).
    pub anchors: Option<Anchors>,
    /// How its frame is drawn.
    pub template: Option<WindowTemplate>,
    /// Whether it has a border.
    pub border: bool,
    /// The tooltip the skin gives it.
    pub tooltip: Option<String>,
    /// What it shows, in drawing order, by element name.
    pub pieces: Vec<(String, Element)>,
    /// Its vertical scrollbar, where the skin gives it one
    /// (`Style_VScroll`), as the loot window's slots scroll.
    pub scrollbar: Option<ScrollbarLook>,
}

/// Where an element that stretches with its container sits: each edge's
/// distance from the container's edge it keeps to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Anchors {
    /// The left edge.
    pub left: Anchor,
    /// The top edge.
    pub top: Anchor,
    /// The right edge.
    pub right: Anchor,
    /// The bottom edge.
    pub bottom: Anchor,
}

/// One edge of a stretching element.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Anchor {
    /// This far from the container's left or top.
    Start(f32),
    /// This far from the container's right or bottom.
    End(f32),
}

impl Anchor {
    /// Where the edge lies along a container of this length.
    #[must_use]
    pub const fn along(self, length: f32) -> f32 {
        match self {
            Self::Start(offset) => offset,
            Self::End(offset) => length - offset,
        }
    }
}

impl Anchors {
    /// The area these anchors give inside a container of this size.
    #[must_use]
    pub fn within(&self, width: f32, height: f32) -> Area {
        let (left, right) = (self.left.along(width), self.right.along(width));
        let (top, bottom) = (self.top.along(height), self.bottom.along(height));
        Area {
            x: left,
            y: top,
            width: (right - left).max(0.0),
            height: (bottom - top).max(0.0),
        }
    }
}

/// One of the gems that hold the player's memorized spells.
#[derive(Clone, Debug, PartialEq)]
pub struct SpellGem {
    /// What the window calls it, such as `CSPW_Spell0` for the first gem.
    pub id: Option<String>,
    /// Where it sits in its window.
    pub area: Area,
    /// The frame around the gem's icon.
    pub holder: Option<Piece>,
    /// Behind the icon.
    pub background: Option<Piece>,
    /// Over the gem while it is under the pointer.
    pub highlight: Option<Piece>,
    /// Where the spell's gem icon sits in the gem (`SpellIconOffset` or
    /// `SpellIconOffsetX`/`SpellIconOffsetY`), if the skin says.
    pub icon_offset: Option<(f32, f32)>,
    /// The skin's gem icons (`A_SpellGems`), if it has them.
    pub icons: Option<IconGrid>,
}

/// How a slider is drawn: its track between two end caps, and its thumb
/// in each state.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SliderLook {
    /// The track, stretched between the end caps.
    pub background: Option<Piece>,
    /// The track's left end.
    pub cap_left: Option<Piece>,
    /// The track's right end.
    pub cap_right: Option<Piece>,
    /// The thumb the player drags.
    pub thumb: ButtonLook,
}

/// A slider: a thumb the player drags along a track to set a value.
#[derive(Clone, Debug, PartialEq)]
pub struct Slider {
    /// What the window calls it, such as `ODP_ClipPlaneSlider`.
    pub id: Option<String>,
    /// Where it sits in its window.
    pub area: Area,
    /// How it is drawn.
    pub look: SliderLook,
}

/// A drop-down: the choice made, and a button that opens the list of
/// choices.
#[derive(Clone, Debug, PartialEq)]
pub struct Combobox {
    /// What the window calls it, such as `ODP_SkyCombobox`.
    pub id: Option<String>,
    /// Where it sits in its window.
    pub area: Area,
    /// How it stretches with its window, when the skin anchors it.
    pub anchors: Option<Anchors>,
    /// How its frame is drawn.
    pub template: Option<WindowTemplate>,
    /// The button that opens the list.
    pub button: ButtonLook,
    /// What may be chosen, in order.
    pub choices: Vec<String>,
    /// How tall the open list is.
    pub list_height: f32,
}

/// One column of a list: its heading and width.
#[derive(Clone, Debug, PartialEq)]
pub struct Column {
    /// The column's heading.
    pub heading: String,
    /// The column's width.
    pub width: f32,
    /// A picture that heads the column instead of words, from a frame
    /// template's middle, as each coin heads a price's columns.
    pub header: Option<FrameLook>,
}

/// A list of rows in columns under headings, such as the Options window's
/// key assignments.
#[derive(Clone, Debug, PartialEq)]
pub struct Listbox {
    /// What the window calls it, such as `OKP_KeyboardAssignmentList`.
    pub id: Option<String>,
    /// Where it sits in its window, when the skin places it.
    pub area: Option<Area>,
    /// Where it sits when it stretches with its window instead
    /// (`AutoStretch`).
    pub anchors: Option<Anchors>,
    /// How its frame is drawn.
    pub template: Option<WindowTemplate>,
    /// Its columns, from the left.
    pub columns: Vec<Column>,
    /// The official client's font number for its rows, where the skin gives
    /// one.
    pub font: Option<u8>,
    /// Its vertical scrollbar, where the skin gives it one
    /// (`Style_VScroll`).
    pub scrollbar: Option<ScrollbarLook>,
    /// How its columns' headings are drawn: the skin's `Header_Listbox`
    /// frame. No list names it; that every list's headings take it is
    /// inferred from the template's name, unchecked against the official
    /// client.
    pub header: Option<Box<FrameLook>>,
}

/// Where a label's text sits in its box.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Align {
    /// At the left.
    #[default]
    Left,
    /// In the middle.
    Center,
    /// At the right.
    Right,
}

/// A line of text.
#[derive(Clone, Debug, PartialEq)]
pub struct Label {
    /// Native control identifier, independent of the piece name.
    pub id: Option<String>,
    /// Where the label sits in its window.
    pub area: Area,
    /// Where it sits when it stretches with its window instead
    /// (`AutoStretch`), such as the casting window's spell name.
    pub anchors: Option<Anchors>,
    /// What the label shows, in the official client's numbering; None for
    /// fixed text, which skins also number 0.
    pub eq_type: Option<u32>,
    /// An optional namespaced client value, independent of native `EQType` ids.
    pub client_value: Option<LabelValue>,
    /// The text, or a sample of it when the label shows something.
    pub text: String,
    /// The text's colour.
    pub color: Option<[u8; 3]>,
    /// Where the text sits in the label's box.
    pub align: Align,
    /// The official client's font number, from 1 for the smallest.
    pub font: Option<u8>,
    /// Whether its words wrap onto more lines (`NoWrap` false); one that
    /// says nothing keeps to one line (unchecked).
    pub wraps: bool,
}

/// A label value in this client's XML extension namespace.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LabelValue {
    /// The reported progress through the current level, formatted as a percent.
    ExperiencePercent,
}

/// One thing a window shows.
#[derive(Clone, Debug, PartialEq)]
pub enum Element {
    /// A bar showing a fraction.
    Gauge(Gauge),
    /// A line of text.
    Label(Label),
    /// A still picture, from a `StaticAnimation`.
    Image {
        /// What the window calls it (`ScreenID`), such as
        /// `A_AttackIndicatorAnim`, which shows only while attacking.
        id: Option<String>,
        /// Where it sits in its window.
        area: Area,
        /// The picture. None where the skin names a grid animation, such as
        /// the cursor attachment's sample (`CA_Anim`, `BuffIcons`): a grid
        /// is many pictures, of which the window picks one, so its sheet is
        /// never drawn whole. The area is kept for the window to draw in.
        /// Read for the cursor attachment (program read R29 (d)), inferred
        /// for any other still picture (checklist 6.464).
        piece: Option<Piece>,
    },
    /// A button.
    Button(Button),
    /// A spell gem.
    SpellGem(SpellGem),
    /// An item slot.
    InvSlot(InvSlot),
    /// A slider.
    Slider(Slider),
    /// A drop-down.
    Combobox(Combobox),
    /// A list in columns.
    Listbox(Listbox),
    /// Pages behind tabs; the first is shown.
    Tabs(TabBox),
    /// A window inside the window.
    View(Box<View>),
    /// A box of text the client fills, such as a confirmation's question
    /// (`STMLbox`).
    TextBox(TextBox),
    /// An element this reader does not draw yet, by its kind.
    Other(String),
}

/// A box of text the client fills.
#[derive(Clone, Debug, PartialEq)]
pub struct TextBox {
    /// An authored single-line `Editbox`, rather than multiline or read-only
    /// text. Explicit scrollbars remain independent of this presentation.
    pub single_line: bool,
    /// What the window calls it (`ScreenID`), such as `TextOutput`.
    pub id: Option<String>,
    /// Where it sits in its window, when the skin places it.
    pub area: Area,
    /// Where it sits when it stretches with its window instead
    /// (`AutoStretch`).
    pub anchors: Option<Anchors>,
    /// How its frame is drawn; None for a box without one, such as a page
    /// of a book, drawn on the window's own art.
    pub template: Option<WindowTemplate>,
    /// The skin's text colour, or white for an STML box without one.
    pub color: Option<[u8; 3]>,
    /// The official client's font number for its text, where the skin gives
    /// one.
    pub font: Option<u8>,
    /// Its vertical scrollbar, where the skin gives it one
    /// (`Style_VScroll`).
    pub scrollbar: Option<ScrollbarLook>,
}

/// A window's title bar, and the boxes on it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TitleBar {
    /// Whether it has a close box.
    pub close_box: bool,
    /// Whether it has a minimize box.
    pub minimize_box: bool,
}

/// A window as the skin defines it.
#[derive(Clone, Debug, PartialEq)]
pub struct Screen {
    /// The window's name, such as `PlayerWindow`.
    pub name: String,
    /// The words on its title bar (`Text`), where the skin gives some.
    pub title: Option<String>,
    /// The colour of its title, where the skin sets one.
    pub title_color: Option<[u8; 3]>,
    /// The official client's font number for its title, from 1 for the
    /// smallest.
    pub font: Option<u8>,
    /// Its default place and size on an 800 by 600 screen, borders and
    /// title bar included.
    pub area: Area,
    /// How its frame is drawn.
    pub template: Option<WindowTemplate>,
    /// Its title bar, where it has one.
    pub title_bar: Option<TitleBar>,
    /// Whether it has a border.
    pub border: bool,
    /// The authored `Style_Sizable` value, preserving missing and malformed
    /// fields separately. Only an explicit true offers resizing.
    pub sizable: Sizable,
    /// Whether the skin draws no background for it (`Style_Transparent`),
    /// so what lies behind shows between its pieces: inferred from the
    /// setting's name, not checked against the official client.
    pub transparent: bool,
    /// The tooltip the skin gives it.
    pub tooltip: Option<String>,
    /// What it shows, in drawing order, by element name.
    pub pieces: Vec<(String, Element)>,
    /// The skin's frame for tabs the client draws in it that its file
    /// defines none of, as the chat's channel tabs: `FT_DefTabBorder`, the
    /// frame every tab box names in the six skins installed on the PC this
    /// was written on (counted); unchecked against the official client.
    pub tab_frame: Option<Box<FrameLook>>,
}

/// An authored sizing declaration. Decoration never implies this capability.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Sizable {
    /// No declaration was present; no sizing capability is inferred.
    #[default]
    Omitted,
    /// A declaration was present without a recognized boolean value.
    Invalid,
    /// The screen explicitly disallows sizing.
    Fixed,
    /// The screen explicitly offers sizing.
    Enabled,
}

impl Sizable {
    fn read(node: roxmltree::Node<'_, '_>) -> Self {
        let Some(field) = child(node, "Style_Sizable") else {
            return Self::Omitted;
        };
        match field.text().map(str::trim) {
            Some(value) if value.eq_ignore_ascii_case("true") => Self::Enabled,
            Some(value) if value.eq_ignore_ascii_case("false") => Self::Fixed,
            _ => Self::Invalid,
        }
    }
}

/// The pieces and window templates a skin's windows refer to by name.
#[derive(Clone, Debug, Default)]
pub struct Library {
    texture_sizes: HashMap<String, (u32, u32)>,
    pieces: HashMap<String, Piece>,
    grids: HashMap<String, IconGrid>,
    templates: HashMap<String, WindowTemplate>,
    sliders: HashMap<String, SliderLook>,
    buttons: HashMap<String, ButtonLook>,
    frames: HashMap<String, FrameLook>,
}

impl Library {
    /// Reads a skin's `EQUI_Animations.xml` and `EQUI_Templates.xml`, each from
    /// the default skin when the skin has none of its own, and the pictures the
    /// skin's window files define. The official client reads them all into one
    /// namespace, so a window may name a picture of another's: the Velious loot
    /// window's Done is drawn with one of its merchant window's.
    ///
    /// # Errors
    /// Rejects unsafe skin names, and either of the two files unreadable or
    /// malformed. A window file in that state gives no pictures.
    pub fn read(eq_directory: &Path, skin: &str) -> Result<Self, UiLayoutError> {
        const SHARED: [&str; 2] = ["EQUI_Animations.xml", "EQUI_Templates.xml"];
        let [animations, templates] = SHARED.map(|file| read_text(eq_directory, skin, file));
        let shared = Self::parse(&animations?, &templates?)?;
        let mut library = Self::default();
        for file in read_text(eq_directory, skin, GAME_SET)
            .and_then(|index| included(&index))
            .unwrap_or_default()
            .iter()
            .filter(|file| {
                !SHARED
                    .iter()
                    .any(|shared| file.eq_ignore_ascii_case(shared))
            })
        {
            // Most window files define no picture, and need no parsing.
            if let Ok(text) = read_text(eq_directory, skin, file)
                && text.contains("<Ui2DAnimation")
                && let Ok(document) = roxmltree::Document::parse(&text)
            {
                library.add_pieces(&document);
            }
        }
        library.replace_with(shared);
        Ok(library)
    }

    /// Takes everything another library defines, in place of what this one
    /// defines by the same names.
    fn replace_with(&mut self, other: Self) {
        for name in other.pieces.keys().chain(other.grids.keys()) {
            self.pieces.remove(name);
            self.grids.remove(name);
        }
        self.texture_sizes.extend(other.texture_sizes);
        self.pieces.extend(other.pieces);
        self.grids.extend(other.grids);
        self.templates.extend(other.templates);
        self.sliders.extend(other.sliders);
        self.buttons.extend(other.buttons);
        self.frames.extend(other.frames);
    }

    /// The library in these two files' texts.
    ///
    /// # Errors
    /// Rejects malformed XML.
    pub fn parse(animations: &str, templates: &str) -> Result<Self, UiLayoutError> {
        let documents = [
            roxmltree::Document::parse(animations)?,
            roxmltree::Document::parse(templates)?,
        ];
        Ok(Self::of(&documents))
    }

    /// The pieces and templates these documents define, the pieces first,
    /// since the templates name them.
    fn of(documents: &[roxmltree::Document<'_>]) -> Self {
        let mut library = Self::default();
        for document in documents {
            library.add_pieces(document);
        }
        for document in documents {
            library.add_templates(document);
        }
        library
    }

    /// Notes every template in a document by name.
    fn add_templates(&mut self, document: &roxmltree::Document<'_>) {
        let library = self;
        for node in document.root_element().children() {
            let Some(name) = node.attribute("item") else {
                continue;
            };
            match node.tag_name().name() {
                "WindowDrawTemplate" => {
                    let template = library.template(node);
                    library.templates.insert(name.to_owned(), template);
                }
                "SliderDrawTemplate" => {
                    let look = library.slider_look(node);
                    library.sliders.insert(name.to_owned(), look);
                }
                "ButtonDrawTemplate" => {
                    let look = library.button_look(Some(node));
                    library.buttons.insert(name.to_owned(), look);
                }
                "FrameTemplate" => {
                    let look = library.frame_look(node);
                    library.frames.insert(name.to_owned(), look);
                }
                _ => (),
            }
        }
    }

    /// Reads a window from one of the skin's window files, such as
    /// `PlayerWindow` from `EQUI_PlayerWindow.xml`.
    ///
    /// # Errors
    /// Rejects unsafe names, unreadable or malformed files, and files that
    /// define no such window.
    pub fn window(
        &self,
        eq_directory: &Path,
        skin: &str,
        file: &str,
        name: &str,
    ) -> Result<Screen, UiLayoutError> {
        self.screen(&read_text(eq_directory, skin, file)?, name)
    }

    /// The window of this name in a window file's text. The file's own
    /// pieces come first, then the library's.
    ///
    /// # Errors
    /// Rejects malformed XML and files that define no such window.
    pub fn screen(&self, text: &str, name: &str) -> Result<Screen, UiLayoutError> {
        self.screen_among(&[roxmltree::Document::parse(text)?], name)
    }

    /// The screen of this name in the first of these documents. Its pieces
    /// are found in that document first, then in the others, in order: the
    /// files of one set, which the official client reads into one namespace.
    fn screen_among(
        &self,
        documents: &[roxmltree::Document<'_>],
        name: &str,
    ) -> Result<Screen, UiLayoutError> {
        // The screen's own file's pictures win over the library's and the
        // other files', so it comes last.
        let mut local = self.clone();
        for document in documents.iter().rev() {
            local.add_pieces(document);
        }
        let named: Vec<HashMap<&str, roxmltree::Node<'_, '_>>> = documents
            .iter()
            .map(|document| {
                document
                    .root_element()
                    .children()
                    .filter_map(|node| Some((node.attribute("item")?, node)))
                    .collect()
            })
            .collect();
        let screen = named
            .first()
            .and_then(|own| own.get(name))
            .filter(|node| node.has_tag_name("Screen"))
            .copied()
            .ok_or_else(|| UiLayoutError::MissingWindow(name.to_owned()))?;
        let mut elements = HashMap::new();
        for file in &named {
            for (item, node) in file {
                elements.entry(*item).or_insert(*node);
            }
        }
        let pieces = local.pieces(screen, &elements, 0);
        Ok(Screen {
            name: name.to_owned(),
            title: text_of(screen, "Text").map(str::to_owned),
            title_color: color(screen, "TextColor"),
            font: number(screen, "Font"),
            area: area(screen).unwrap_or(Area {
                x: 0.0,
                y: 0.0,
                width: 0.0,
                height: 0.0,
            }),
            template: text_of(screen, "DrawTemplate")
                .and_then(|template| local.templates.get(template).cloned()),
            title_bar: flag(screen, "Style_Titlebar").then(|| TitleBar {
                close_box: flag(screen, "Style_Closebox"),
                minimize_box: flag(screen, "Style_Minimizebox"),
            }),
            border: flag(screen, "Style_Border"),
            sizable: Sizable::read(screen),
            transparent: flag(screen, "Style_Transparent"),
            tooltip: text_of(screen, "TooltipReference").map(str::to_owned),
            pieces,
            tab_frame: local.frames.get("FT_DefTabBorder").cloned().map(Box::new),
        })
    }

    /// Notes every `Ui2DAnimation` in a document by name, as its first frame.
    fn add_pieces(&mut self, document: &roxmltree::Document<'_>) {
        for node in document
            .root_element()
            .children()
            .filter(|node| node.has_tag_name("TextureInfo"))
        {
            if let (Some(name), Some(size)) = (node.attribute("item"), child(node, "Size"))
                && let (Some(width), Some(height)) = (number(size, "CX"), number(size, "CY"))
            {
                self.texture_sizes.insert(name.to_owned(), (width, height));
            }
        }
        for node in document.root_element().children() {
            if node.has_tag_name("Ui2DAnimation")
                && let Some(name) = node.attribute("item")
            {
                self.pieces.remove(name);
                self.grids.remove(name);
                if let Some(piece) = child(node, "Frames").and_then(frame) {
                    self.pieces.insert(name.to_owned(), piece);
                }
                if let Some(grid) = self.grid(node) {
                    self.grids.insert(name.to_owned(), grid);
                }
            }
        }
    }

    fn grid(&self, node: roxmltree::Node<'_, '_>) -> Option<IconGrid> {
        if !flag(node, "Grid") {
            return None;
        }
        let cell_width = number(node, "CellWidth").filter(|width| *width > 0)?;
        let cell_height = number(node, "CellHeight").filter(|height| *height > 0)?;
        // Dropping a malformed frame would renumber every later icon.
        let sheets = node
            .children()
            .filter(|node| node.has_tag_name("Frames"))
            .map(frame)
            .collect::<Option<Vec<_>>>()?;
        if sheets.is_empty()
            || !sheets.iter().all(|sheet| {
                sheet.width >= cell_width
                    && sheet.height >= cell_height
                    && sheet.x.checked_add(sheet.width).is_some_and(|right| {
                        self.texture_sizes
                            .get(&sheet.texture)
                            .is_none_or(|(width, _)| right <= *width)
                    })
                    && sheet.y.checked_add(sheet.height).is_some_and(|bottom| {
                        self.texture_sizes
                            .get(&sheet.texture)
                            .is_none_or(|(_, height)| bottom <= *height)
                    })
            })
        {
            return None;
        }
        Some(IconGrid {
            sheets,
            cell_width,
            cell_height,
            vertical: flag(node, "Vertical"),
        })
    }

    fn piece(&self, name: Option<&str>) -> Option<Piece> {
        self.pieces.get(name?).cloned()
    }

    /// One of the skin's pictures by its animation's name, as its first
    /// frame, such as `A_PlatinumCoin`.
    #[must_use]
    pub fn named_piece(&self, name: &str) -> Option<Piece> {
        self.piece(Some(name))
    }

    /// A grid animation by its SIDL name, including its declared sheet
    /// order, cell dimensions and numbering direction.
    #[must_use]
    pub fn named_grid(&self, name: &str) -> Option<IconGrid> {
        self.grids.get(name).cloned()
    }

    fn template(&self, node: roxmltree::Node<'_, '_>) -> WindowTemplate {
        let border = child(node, "Border");
        let side = |name: &str| self.piece(border.and_then(|border| text_of(border, name)));
        let title = child(node, "Titlebar");
        let title_piece = |name: &str| self.piece(title.and_then(|title| text_of(title, name)));
        WindowTemplate {
            background: text_of(node, "Background").map(str::to_owned),
            border: Border {
                top_left: side("TopLeft"),
                top: side("Top"),
                top_right: side("TopRight"),
                right_top: side("RightTop"),
                right: side("Right"),
                right_bottom: side("RightBottom"),
                bottom_right: side("BottomRight"),
                bottom: side("Bottom"),
                bottom_left: side("BottomLeft"),
                left_top: side("LeftTop"),
                left: side("Left"),
                left_bottom: side("LeftBottom"),
            },
            title: [
                title_piece("Left"),
                title_piece("Middle"),
                title_piece("Right"),
            ],
            close_box: child(node, "CloseBox").map(|look| self.button_look(Some(look))),
            minimize_box: child(node, "MinimizeBox").map(|look| self.button_look(Some(look))),
            scrollbar: child(node, "VSBTemplate").map(|look| self.scrollbar_look(look)),
        }
    }

    /// A frame's pictures, from a `FrameTemplate`.
    fn frame_look(&self, node: roxmltree::Node<'_, '_>) -> FrameLook {
        let part = |name: &str| self.piece(text_of(node, name));
        FrameLook {
            top_left: part("TopLeft"),
            top: part("Top"),
            top_right: part("TopRight"),
            left_top: part("LeftTop"),
            left: part("Left"),
            left_bottom: part("LeftBottom"),
            right_top: part("RightTop"),
            right: part("Right"),
            right_bottom: part("RightBottom"),
            bottom_left: part("BottomLeft"),
            bottom: part("Bottom"),
            bottom_right: part("BottomRight"),
            middle: part("Middle"),
        }
    }

    /// The frame a tab box names for its tabs or pages.
    fn named_frame(&self, node: roxmltree::Node<'_, '_>, name: &str) -> Option<FrameLook> {
        self.frames.get(text_of(node, name)?).cloned()
    }

    /// A vertical scrollbar's pictures, from a template's `VSBTemplate`.
    fn scrollbar_look(&self, node: roxmltree::Node<'_, '_>) -> ScrollbarLook {
        let thumb = child(node, "Thumb");
        let part = |name: &str| self.piece(thumb.and_then(|thumb| text_of(thumb, name)));
        ScrollbarLook {
            up: self.button_look(child(node, "UpButton")),
            down: self.button_look(child(node, "DownButton")),
            thumb: [part("Top"), part("Middle"), part("Bottom")],
            gutter: text_of(node, "MiddleTextureInfo").map(str::to_owned),
            gutter_tint: color(node, "MiddleTint"),
        }
    }

    /// The scrollbar a box asks for (`Style_VScroll`), as its template draws
    /// it, though the box may draw none of its frame.
    fn scrollbar(&self, node: roxmltree::Node<'_, '_>) -> Option<ScrollbarLook> {
        if !flag(node, "Style_VScroll") {
            return None;
        }
        self.templates
            .get(text_of(node, "DrawTemplate")?)?
            .scrollbar
            .clone()
    }

    /// What a screen or page lists as its pieces, in drawing order. A piece
    /// may name its kind first, as `Page:IW_InvPage` does.
    /// A spell gem, with the skin's gem icons (`A_SpellGems`).
    fn spell_gem(&self, node: roxmltree::Node<'_, '_>, area: Area) -> SpellGem {
        let look = child(node, "SpellGemDrawTemplate");
        let part = |name: &str| self.piece(look.and_then(|look| text_of(look, name)));
        SpellGem {
            id: text_of(node, "ScreenID").map(str::to_owned),
            area,
            holder: part("Holder"),
            background: part("Background"),
            highlight: part("Highlight"),
            icon_offset: child(node, "SpellIconOffset")
                .and_then(|at| Some((number(at, "X")?, number(at, "Y")?)))
                .or_else(|| {
                    Some((
                        number(node, "SpellIconOffsetX")?,
                        number(node, "SpellIconOffsetY")?,
                    ))
                }),
            icons: self.grids.get("A_SpellGems").cloned(),
        }
    }

    fn pieces(
        &self,
        node: roxmltree::Node<'_, '_>,
        elements: &HashMap<&str, roxmltree::Node<'_, '_>>,
        depth: u8,
    ) -> Vec<(String, Element)> {
        node.children()
            .filter(|child| child.has_tag_name("Pieces"))
            .filter_map(|child| child.text())
            .map(str::trim)
            .filter_map(|piece| {
                let name = piece.split_once(':').map_or(piece, |(_, name)| name.trim());
                let element = elements.get(name)?;
                Some((name.to_owned(), self.element(*element, elements, depth)))
            })
            .collect()
    }

    /// A button's pictures in each state, from a `ButtonDrawTemplate` or a
    /// slider's `Thumb`.
    fn button_look(&self, look: Option<roxmltree::Node<'_, '_>>) -> ButtonLook {
        Self::states(|state| self.piece(look.and_then(|look| text_of(look, state))))
    }

    /// The still pictures over a button in each state (`NormalDecal` and the
    /// rest), if it has any. A grid is no picture of its own.
    fn decal_look(&self, look: roxmltree::Node<'_, '_>) -> Option<ButtonLook> {
        let decals = Self::states(|state| {
            let name = text_of(look, &format!("{state}Decal"))?;
            (!self.grids.contains_key(name))
                .then(|| self.piece(Some(name)))
                .flatten()
        });
        (decals != ButtonLook::default()).then_some(decals)
    }

    fn states(state: impl Fn(&str) -> Option<Piece>) -> ButtonLook {
        ButtonLook {
            normal: state("Normal"),
            pressed: state("Pressed"),
            flyby: state("Flyby"),
            disabled: state("Disabled"),
            pressed_flyby: state("PressedFlyby"),
        }
    }

    /// A slider's pictures, from a `SliderDrawTemplate`.
    fn slider_look(&self, node: roxmltree::Node<'_, '_>) -> SliderLook {
        SliderLook {
            background: self.piece(text_of(node, "Background")),
            cap_left: self.piece(text_of(node, "EndCapLeft")),
            cap_right: self.piece(text_of(node, "EndCapRight")),
            thumb: self.button_look(child(node, "Thumb")),
        }
    }

    fn button(&self, node: roxmltree::Node<'_, '_>) -> Element {
        let at = || {
            area(node).unwrap_or(Area {
                x: 0.0,
                y: 0.0,
                width: 0.0,
                height: 0.0,
            })
        };
        let look = child(node, "ButtonDrawTemplate");
        Element::Button(Button {
            id: text_of(node, "ScreenID").map(str::to_owned),
            area: at(),
            placed: child(node, "Location").is_some(),
            anchors: flag(node, "AutoStretch").then(|| anchors(node)),
            look: self.button_look(look),
            checkbox: flag(node, "Style_Checkbox"),
            text: text_of(node, "Text").map(str::to_owned),
            text_color: color(node, "TextColor"),
            font: number(node, "Font"),
            decal: look.and_then(|look| self.decal_look(look)),
            decal_grid: look
                .and_then(|look| text_of(look, "NormalDecal"))
                .filter(|name| self.grids.contains_key(*name))
                .map(str::to_owned),
            decal_area: child(node, "DecalSize").and_then(|size| {
                let offset = child(node, "DecalOffset");
                Some(Area {
                    x: offset.and_then(|at| number(at, "X")).unwrap_or(0.0),
                    y: offset.and_then(|at| number(at, "Y")).unwrap_or(0.0),
                    width: number(size, "CX")?,
                    height: number(size, "CY")?,
                })
            }),
            tooltip: text_of(node, "TooltipReference").map(str::to_owned),
        })
    }

    fn pages(
        &self,
        node: roxmltree::Node<'_, '_>,
        elements: &HashMap<&str, roxmltree::Node<'_, '_>>,
        depth: u8,
    ) -> Vec<Page> {
        node.children()
            .filter(|child| child.has_tag_name("Pages"))
            .filter_map(|child| child.text())
            .map(str::trim)
            .filter_map(|page| {
                let name = page.split_once(':').map_or(page, |(_, name)| name.trim());
                let page = elements.get(name)?;
                Some(Page {
                    name: name.to_owned(),
                    title: text_of(*page, "TabText").map(str::to_owned),
                    area: area(*page),
                    template: text_of(*page, "DrawTemplate")
                        .and_then(|template| self.templates.get(template).cloned()),
                    pieces: self.pieces(*page, elements, depth + 1),
                    icon: [
                        self.piece(text_of(*page, "TabIcon")),
                        self.piece(text_of(*page, "TabIconActive")),
                    ],
                    title_colors: [
                        color(*page, "TabTextColor"),
                        color(*page, "TabTextActiveColor"),
                    ],
                    tooltip: text_of(*page, "TooltipReference").map(str::to_owned),
                })
            })
            .collect()
    }

    /// A gauge: a bar showing a fraction, with its text.
    fn gauge(&self, node: roxmltree::Node<'_, '_>) -> Element {
        let at = || {
            area(node).unwrap_or(Area {
                x: 0.0,
                y: 0.0,
                width: 0.0,
                height: 0.0,
            })
        };
        let look = child(node, "GaugeDrawTemplate");
        let part = |name: &str| self.piece(look.and_then(|look| text_of(look, name)));
        Element::Gauge(Gauge {
            area: at(),
            eq_type: number(node, "EQType"),
            look: GaugeLook {
                background: part("Background"),
                fill: part("Fill"),
                lines: part("Lines"),
                lines_fill: part("LinesFill"),
                cap_left: part("EndCapLeft"),
                cap_right: part("EndCapRight"),
            },
            fill_tint: color(node, "FillTint"),
            draw_lines_fill: flag(node, "DrawLinesFill"),
            lines_fill_tint: color(node, "LinesFillTint"),
            text_color: color(node, "TextColor"),
            text_offset: (
                number(node, "TextOffsetX").unwrap_or(0.0),
                number(node, "TextOffsetY").unwrap_or(0.0),
            ),
            // The skin schema's default (SIDL.xml), which the default skin's
            // group window gauges leave to it.
            bar_offset: number(node, "GaugeOffsetY").unwrap_or(16.0),
            bar_left: number(node, "GaugeOffsetX").unwrap_or(0.0),
        })
    }

    /// A slider, a drop-down or a list.
    fn control(&self, node: roxmltree::Node<'_, '_>) -> Element {
        let at = || {
            area(node).unwrap_or(Area {
                x: 0.0,
                y: 0.0,
                width: 0.0,
                height: 0.0,
            })
        };
        let id = || text_of(node, "ScreenID").map(str::to_owned);
        let template = || {
            text_of(node, "DrawTemplate").and_then(|template| self.templates.get(template).cloned())
        };
        match node.tag_name().name() {
            "Slider" => Element::Slider(Slider {
                id: id(),
                area: at(),
                look: text_of(node, "SliderArt")
                    .and_then(|art| self.sliders.get(art).cloned())
                    .unwrap_or_default(),
            }),
            "Combobox" => Element::Combobox(Combobox {
                id: id(),
                area: at(),
                anchors: flag(node, "AutoStretch").then(|| anchors(node)),
                template: template(),
                button: text_of(node, "Button")
                    .and_then(|button| self.buttons.get(button).cloned())
                    .unwrap_or_default(),
                choices: node
                    .children()
                    .filter(|child| child.has_tag_name("Choices"))
                    .filter_map(|child| child.text())
                    .map(|choice| choice.trim().to_owned())
                    .collect(),
                list_height: number(node, "ListHeight").unwrap_or(100.0),
            }),
            "Listbox" => Element::Listbox(Listbox {
                id: id(),
                area: area(node),
                anchors: flag(node, "AutoStretch").then(|| anchors(node)),
                template: template(),
                columns: node
                    .children()
                    .filter(|child| child.has_tag_name("Columns"))
                    .map(|column| Column {
                        heading: text_of(column, "Heading").unwrap_or_default().to_owned(),
                        width: number(column, "Width").unwrap_or(80.0),
                        header: self.named_frame(column, "Header"),
                    })
                    .collect(),
                font: number(node, "Font"),
                scrollbar: self.scrollbar(node),
                header: self.frames.get("Header_Listbox").cloned().map(Box::new),
            }),
            other => Element::Other(other.to_owned()),
        }
    }

    /// Reads native label properties and the optional namespaced client value.
    fn label(node: roxmltree::Node<'_, '_>, area: Area) -> Label {
        Label {
            id: text_of(node, "ScreenID").map(str::to_owned),
            client_value: node
                .attribute(("https://eq-p99-tools.github.io/eq-client/skin", "value"))
                .filter(|value| *value == "experience-percent")
                .map(|_| LabelValue::ExperiencePercent),
            area,
            anchors: flag(node, "AutoStretch").then(|| anchors(node)),
            eq_type: number(node, "EQType").filter(|kind| *kind != 0),
            text: text_of(node, "Text").unwrap_or_default().to_owned(),
            color: color(node, "TextColor"),
            align: if flag(node, "AlignCenter") {
                Align::Center
            } else if flag(node, "AlignRight") {
                Align::Right
            } else {
                Align::Left
            },
            font: number(node, "Font"),
            wraps: text_of(node, "NoWrap").is_some_and(|text| text.eq_ignore_ascii_case("false")),
        }
    }

    fn element(
        &self,
        node: roxmltree::Node<'_, '_>,
        elements: &HashMap<&str, roxmltree::Node<'_, '_>>,
        depth: u8,
    ) -> Element {
        let at = || {
            area(node).unwrap_or(Area {
                x: 0.0,
                y: 0.0,
                width: 0.0,
                height: 0.0,
            })
        };
        match node.tag_name().name() {
            "Gauge" => self.gauge(node),
            // Words the skin writes, or the client fills: StaticText is how
            // the skin writes a book's page numbers.
            "Label" | "StaticText" => Element::Label(Self::label(node, at())),
            "Button" => self.button(node),
            "InvSlot" => Element::InvSlot(InvSlot {
                id: text_of(node, "ScreenID").map(str::to_owned),
                area: at(),
                anchors: flag(node, "AutoStretch").then(|| anchors(node)),
                slot: number(node, "EQType"),
                background: self.piece(text_of(node, "Background")),
            }),
            "Slider" | "Combobox" | "Listbox" => self.control(node),
            // A box of text, or a field the client fills with text, as a
            // book's pages are.
            "STMLbox" | "Editbox" => Element::TextBox(TextBox {
                single_line: node.has_tag_name("Editbox") && !flag(node, "Style_Multiline"),
                id: text_of(node, "ScreenID").map(str::to_owned),
                area: at(),
                anchors: flag(node, "AutoStretch").then(|| anchors(node)),
                template: text_of(node, "DrawTemplate")
                    .filter(|_| {
                        !flag(node, "Style_Transparent")
                            && text_of(node, "Style_Border") != Some("false")
                    })
                    .and_then(|template| self.templates.get(template).cloned()),
                // The STML constructor starts with white; other widget
                // classes keep their existing renderer fallback.
                color: color(node, "TextColor")
                    .or_else(|| node.has_tag_name("STMLbox").then_some([255; 3])),
                font: number(node, "Font"),
                scrollbar: self.scrollbar(node),
            }),
            // Pages and windows within windows nest; skins go a few deep.
            "TabBox" if depth < 4 => Element::Tabs(TabBox {
                name: node.attribute("item").unwrap_or_default().to_owned(),
                area: area(node).filter(|_| !flag(node, "AutoStretch")),
                pages: self.pages(node, elements, depth),
                tab_frame: self.named_frame(node, "TabBorderTemplate"),
                page_frame: self.named_frame(node, "PageBorderTemplate"),
            }),
            "Screen" => Element::View(Box::new(View {
                name: node.attribute("item").unwrap_or_default().to_owned(),
                area: at(),
                anchors: flag(node, "AutoStretch").then(|| anchors(node)),
                template: text_of(node, "DrawTemplate")
                    .and_then(|template| self.templates.get(template).cloned()),
                border: flag(node, "Style_Border"),
                tooltip: text_of(node, "TooltipReference").map(str::to_owned),
                pieces: if depth < 4 {
                    self.pieces(node, elements, depth + 1)
                } else {
                    Vec::new()
                },
                scrollbar: self.scrollbar(node),
            })),
            "VerticalLayoutBox" if depth < 4 => Element::View(Box::new(View {
                name: node.attribute("item").unwrap_or_default().to_owned(),
                area: at(),
                anchors: flag(node, "AutoStretch").then(|| anchors(node)),
                template: text_of(node, "DrawTemplate")
                    .and_then(|template| self.templates.get(template).cloned()),
                border: flag(node, "Style_Border"),
                tooltip: text_of(node, "TooltipReference").map(str::to_owned),
                pieces: stacked(
                    self.pieces(node, elements, depth + 1),
                    number(node, "Spacing").unwrap_or(0.0),
                ),
                scrollbar: self.scrollbar(node),
            })),
            "SpellGem" => Element::SpellGem(self.spell_gem(node, at())),
            "StaticAnimation" => {
                let name = text_of(node, "Animation");
                let grid = name.and_then(|name| self.grids.get(name));
                // A picture without a size of its own is its piece's size,
                // or a cell's for a grid.
                let size = match grid {
                    Some(grid) => Some((grid.cell_width, grid.cell_height)),
                    None => self.piece(name).map(|piece| (piece.width, piece.height)),
                };
                match size {
                    Some((width, height)) => {
                        let mut area = at();
                        if area.width <= 0.0 || area.height <= 0.0 {
                            area.width = to_f32(width);
                            area.height = to_f32(height);
                        }
                        Element::Image {
                            id: text_of(node, "ScreenID").map(str::to_owned),
                            area,
                            piece: grid.is_none().then(|| self.piece(name)).flatten(),
                        }
                    }
                    None => Element::Other("StaticAnimation".into()),
                }
            }
            other => Element::Other(other.to_owned()),
        }
    }
}

/// A `VerticalLayoutBox`'s pieces as the Titanium program places them
/// (0x5d86e0): one under the next in the skin's order with this much between
/// neighbors, each as wide as the box and as tall as the skin makes it, and
/// the last as tall as what is left. A piece that says no height is left
/// where the skin puts it. The program also lets the player drag the gaps
/// between them, which this client doesn't yet.
fn stacked(mut pieces: Vec<(String, Element)>, spacing: f32) -> Vec<(String, Element)> {
    let last = pieces.len().saturating_sub(1);
    let mut top = 0.0;
    for (index, (_, piece)) in pieces.iter_mut().enumerate() {
        let (height, anchors) = match piece {
            Element::View(view) => (view.area.height, &mut view.anchors),
            Element::TextBox(text) => (text.area.height, &mut text.anchors),
            Element::Listbox(rows) => {
                (rows.area.map_or(0.0, |area| area.height), &mut rows.anchors)
            }
            _ => continue,
        };
        if height <= 0.0 {
            continue;
        }
        let bottom = top + height;
        *anchors = Some(Anchors {
            left: Anchor::Start(0.0),
            top: Anchor::Start(top),
            right: Anchor::End(0.0),
            bottom: if index == last {
                Anchor::End(0.0)
            } else {
                Anchor::Start(bottom)
            },
        });
        top = bottom + spacing;
    }
    pieces
}

/// The index of the login front end's set of interface files, which names
/// the others.
pub const LOGIN_SET: &str = "EQLSUI.xml";

/// The index of the files a skin draws the game's windows from.
const GAME_SET: &str = "EQUI.xml";

/// The files an index file names, in order.
fn included(index: &str) -> Result<Vec<String>, UiLayoutError> {
    Ok(roxmltree::Document::parse(index)?
        .descendants()
        .filter(|node| node.has_tag_name("Include"))
        .filter_map(|node| node.text())
        .map(|file| file.trim().to_owned())
        .collect())
}

/// One of the installed client's sets of interface files, read whole, as
/// the official client reads every file a set's index names into one
/// namespace: a screen may list a piece another of the set's files defines,
/// as the login screens list their backgrounds.
#[derive(Clone, Debug, Default)]
pub struct InterfaceSet {
    /// The pictures and templates the set's files define.
    library: Library,
    /// Each file's name and text, in the order the index names them.
    files: Vec<(String, String)>,
}

impl InterfaceSet {
    /// Reads the set an index file names, such as [`LOGIN_SET`], each file
    /// from the skin or else the default skin. A file named that neither
    /// has, or that is not well-formed, is left out, as it defines nothing
    /// this client can use.
    ///
    /// # Errors
    /// Rejects unsafe names, and an unreadable or malformed index.
    pub fn read(eq_directory: &Path, skin: &str, index: &str) -> Result<Self, UiLayoutError> {
        let files = included(&read_text(eq_directory, skin, index)?)?
            .into_iter()
            .filter_map(|file| {
                let text = read_text(eq_directory, skin, &file).ok()?;
                Some((file, text))
            })
            .collect();
        Ok(Self::parse(files))
    }

    /// The set of these files, by name, in the index's order. A file that
    /// is not well-formed is left out.
    #[must_use]
    pub fn parse(files: Vec<(String, String)>) -> Self {
        let files: Vec<(String, String)> = files
            .into_iter()
            .filter(|(_, text)| roxmltree::Document::parse(text).is_ok())
            .collect();
        let documents: Vec<_> = files
            .iter()
            .filter_map(|(_, text)| roxmltree::Document::parse(text).ok())
            .collect();
        Self {
            library: Library::of(&documents),
            files,
        }
    }

    /// The screen of this name in one of the set's files. Its pieces are
    /// found in that file first, then in the set's other files, in the
    /// index's order.
    ///
    /// # Errors
    /// Rejects a file the set lacks, and one that defines no such screen.
    pub fn screen(&self, file: &str, name: &str) -> Result<Screen, UiLayoutError> {
        let own = self
            .files
            .iter()
            .position(|(named, _)| named.eq_ignore_ascii_case(file))
            .ok_or_else(|| UiLayoutError::MissingFile(file.to_owned()))?;
        let documents: Vec<_> = std::iter::once(&self.files[own])
            .chain(
                self.files
                    .iter()
                    .enumerate()
                    .filter(|(index, _)| *index != own)
                    .map(|(_, file)| file),
            )
            .map(|(_, text)| roxmltree::Document::parse(text))
            .collect::<Result<_, _>>()?;
        self.library.screen_among(&documents, name)
    }
}

/// A window file's text, from the skin or the default skin, decoded leniently:
/// skins declare ASCII, but hand-edited ones may carry Latin-1 text.
fn read_text(eq_directory: &Path, skin: &str, file: &str) -> Result<String, UiLayoutError> {
    let path = skin_file(eq_directory, skin, file)?;
    let bytes = std::fs::read(&path).map_err(|source| UiLayoutError::Read { path, source })?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

/// An element's setting of this name. A setting an element gives twice
/// counts as the first time: skins do that (the default skin's loot window
/// says it has a title bar, then that it has none; Velious's Actions window
/// right-aligns its stat numbers, then not; four elements in the default skin
/// and thirteen in Velious on the PC this was written on, counted), and which
/// of the two the official client uses is not checked yet.
fn child<'a, 'input>(
    node: roxmltree::Node<'a, 'input>,
    name: &str,
) -> Option<roxmltree::Node<'a, 'input>> {
    node.children().find(|child| child.has_tag_name(name))
}

fn text_of<'a>(node: roxmltree::Node<'a, '_>, name: &str) -> Option<&'a str> {
    child(node, name)?
        .text()
        .map(str::trim)
        .filter(|text| !text.is_empty())
}

fn number<T: std::str::FromStr>(node: roxmltree::Node<'_, '_>, name: &str) -> Option<T> {
    text_of(node, name)?.parse().ok()
}

fn flag(node: roxmltree::Node<'_, '_>, name: &str) -> bool {
    text_of(node, name).is_some_and(|text| text.eq_ignore_ascii_case("true"))
}

fn color(node: roxmltree::Node<'_, '_>, name: &str) -> Option<[u8; 3]> {
    let color = child(node, name)?;
    Some([
        number(color, "R")?,
        number(color, "G")?,
        number(color, "B")?,
    ])
}

/// A stretching element's anchors; an edge keeps to the container's top or
/// left unless the skin says otherwise.
fn anchors(node: roxmltree::Node<'_, '_>) -> Anchors {
    let edge = |offset: &str, to_start: &str| {
        let offset = number(node, offset).unwrap_or(0.0);
        if text_of(node, to_start).is_none_or(|text| text.eq_ignore_ascii_case("true")) {
            Anchor::Start(offset)
        } else {
            Anchor::End(offset)
        }
    };
    Anchors {
        left: edge("LeftAnchorOffset", "LeftAnchorToLeft"),
        top: edge("TopAnchorOffset", "TopAnchorToTop"),
        right: edge("RightAnchorOffset", "RightAnchorToLeft"),
        bottom: edge("BottomAnchorOffset", "BottomAnchorToTop"),
    }
}

/// An element's place and size, in its container's pixels.
fn area(node: roxmltree::Node<'_, '_>) -> Option<Area> {
    let location = child(node, "Location");
    let size = child(node, "Size")?;
    Some(Area {
        x: location.and_then(|at| number(at, "X")).unwrap_or(0.0),
        y: location.and_then(|at| number(at, "Y")).unwrap_or(0.0),
        width: number(size, "CX")?,
        height: number(size, "CY")?,
    })
}

/// A `Frames` element: a texture and the rectangle cut from it.
fn frame(node: roxmltree::Node<'_, '_>) -> Option<Piece> {
    let location = child(node, "Location");
    let size = child(node, "Size")?;
    Some(Piece {
        texture: text_of(node, "Texture")?.to_owned(),
        x: location.and_then(|at| number(at, "X")).unwrap_or(0),
        y: location.and_then(|at| number(at, "Y")).unwrap_or(0),
        width: number(size, "CX")?,
        height: number(size, "CY")?,
    })
}

#[allow(clippy::cast_precision_loss, reason = "texture sizes are small")]
const fn to_f32(value: u32) -> f32 {
    value as f32
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod extension_label_tests {
    use super::*;

    #[test]
    fn client_values_require_the_explicit_namespace_and_supported_name() {
        let library = Library::parse("<XML/>", "<XML/>").unwrap();
        let xml = r#"<XML xmlns:eqc="https://eq-p99-tools.github.io/eq-client/skin">
            <Label item="Progress" eqc:value="experience-percent"><Text>Sample</Text></Label>
            <Screen item="Example"><Size><CX>100</CX><CY>50</CY></Size><Pieces>Progress</Pieces></Screen></XML>"#;
        for (source, expected) in [
            (xml.to_owned(), Some(LabelValue::ExperiencePercent)),
            (xml.replace("eqc:value", "value"), None),
            (xml.replace("experience-percent", "unknown"), None),
            (
                xml.replace("https://eq-p99-tools.github.io/eq-client/skin", "urn:other"),
                None,
            ),
        ] {
            let screen = library.screen(&source, "Example").unwrap();
            let Element::Label(label) = &screen.pieces[0].1 else {
                panic!("label")
            };
            assert_eq!(label.client_value, expected);
            assert_eq!(label.text, "Sample");
        }
    }
}

#[cfg(test)]
mod lines_fill_tests {
    use super::*;

    #[test]
    fn gauge_lines_fill_retains_opt_in_tint_and_art() {
        let library = Library::parse("<XML/>", "<XML/>").unwrap();
        let xml = r#"<XML><Ui2DAnimation item="Inner"><Frames><Texture>fake.tga</Texture>
            <Size><CX>80</CX><CY>3</CY></Size></Frames></Ui2DAnimation>
            <Gauge item="Exp"><EQType>4</EQType><DrawLinesFill>true</DrawLinesFill>
            <LinesFillTint><R>0</R><G>80</G><B>220</B></LinesFillTint>
            <GaugeDrawTemplate><LinesFill>Inner</LinesFill></GaugeDrawTemplate></Gauge>
            <Screen item="Example"><Size><CX>100</CX><CY>50</CY></Size><Pieces>Exp</Pieces></Screen></XML>"#;
        let screen = library.screen(xml, "Example").unwrap();
        let Element::Gauge(gauge) = &screen.pieces[0].1 else {
            panic!("gauge")
        };
        assert!(gauge.draw_lines_fill);
        assert_eq!(gauge.lines_fill_tint, Some([0, 80, 220]));
        assert_eq!(gauge.look.lines_fill.as_ref().unwrap().height, 3);
        let screen = library
            .screen(
                &xml.replace("<DrawLinesFill>true</DrawLinesFill>", ""),
                "Example",
            )
            .unwrap();
        let Element::Gauge(gauge) = &screen.pieces[0].1 else {
            panic!("gauge")
        };
        assert!(!gauge.draw_lines_fill);
    }
}
