//! Window layouts from the installed client's UI skin, read at runtime so none of
//! the skin's data is copied into this project and a custom skin carries over.
use std::{
    collections::{BTreeSet, HashMap},
    io::{self, Read as _},
    path::{Path, PathBuf},
};

use thiserror::Error;
mod socials;
pub use socials::CharacterSocial;
mod window_defaults;
pub use window_defaults::WindowDefaults;

/// The skin a character uses until it chooses another, and the one the official
/// client reads any window file from that a custom skin leaves out.
pub const DEFAULT_SKIN: &str = "default";

/// Titanium equipment slots, from charm to ammo.
const EQUIPMENT: std::ops::RangeInclusive<u16> = 0..=21;
const MAX_INSPECT_PROFILE_BYTES: usize = 256 * 1024;

/// Where a skin's inventory window puts the equipment and the character, in that
/// window's pixels, relative to the top-left of the two together.
#[derive(Clone, Debug, PartialEq)]
pub struct EquipmentLayout {
    /// The equipment slots the window shows, in the order it draws them; a skin
    /// may leave some out, as classic-era skins do with the charm slot.
    pub slots: Vec<SlotPlacement>,
    /// Where the window draws the character, when it draws one.
    pub character: Option<Area>,
}

/// Where an equipment slot sits in a skin's inventory window.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SlotPlacement {
    /// Titanium inventory slot, the skin's `EQType`.
    pub slot: u16,
    /// Left edge.
    pub x: f32,
    /// Top edge.
    pub y: f32,
    /// Slot width.
    pub width: f32,
    /// Slot height.
    pub height: f32,
}

/// A rectangle in a window's pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Area {
    /// Left edge.
    pub x: f32,
    /// Top edge.
    pub y: f32,
    /// Width.
    pub width: f32,
    /// Height.
    pub height: f32,
}

/// Why a skin's inventory layout could not be used.
#[derive(Debug, Error)]
pub enum UiLayoutError {
    /// The skin name could name a path outside the UI directory.
    #[error("invalid UI skin name: {0}")]
    InvalidSkin(String),
    /// The window file could not be read.
    #[error("could not read {path}: {source}")]
    Read {
        /// Window file path.
        path: PathBuf,
        /// Operating-system error.
        source: io::Error,
    },
    /// The window file is not well-formed XML.
    #[error("invalid UI XML: {0}")]
    Xml(#[from] roxmltree::Error),
    /// No window in the file shows an equipment slot.
    #[error("the inventory window shows no equipment slots")]
    NoEquipment,
    /// The window shows an equipment slot twice.
    #[error("the inventory window shows equipment slot {0} twice")]
    DuplicateSlot(u16),
    /// A slot's location or size is missing or not a number.
    #[error("equipment slot {0} has no usable location or size")]
    Geometry(u16),
    /// The file name could name a path outside the skin's directory.
    #[error("invalid UI file name: {0}")]
    InvalidFile(String),
    /// A texture sheet could not be decoded.
    #[error("could not decode {path}: {source}")]
    Image {
        /// Sheet path.
        path: PathBuf,
        /// Decoder error.
        source: image::ImageError,
    },
    /// The window file defines no window of that name.
    #[error("the skin defines no window {0}")]
    MissingWindow(String),
    /// The set of interface files has no file of that name.
    #[error("the skin's set of interface files has no {0}")]
    MissingFile(String),
    /// The file is not a cursor: an icon, or no Windows icon file at all.
    #[error("{0} is not a cursor")]
    NotCursor(PathBuf),
    /// A texture sheet is not the size its cells assume.
    #[error("{path} is {width}x{height}, not {SHEET_SIZE}x{SHEET_SIZE}")]
    SheetSize {
        /// Sheet path.
        path: PathBuf,
        /// Its width.
        width: u32,
        /// Its height.
        height: u32,
    },
}

/// Width and height of the texture sheets that hold icons, such as
/// `dragitem1.tga` and `spells01.tga`.
pub const SHEET_SIZE: u32 = 256;

/// The file a skin uses for `file`: its own, or the default skin's when it
/// has none, as the official client reads it.
///
/// # Errors
/// Rejects skin and file names that could leave the skin's directory.
pub fn skin_file(eq_directory: &Path, skin: &str, file: &str) -> Result<PathBuf, UiLayoutError> {
    if !valid_skin(skin) {
        return Err(UiLayoutError::InvalidSkin(skin.to_owned()));
    }
    if !plain_name(file) || file.chars().all(|c| c == '.') {
        return Err(UiLayoutError::InvalidFile(file.to_owned()));
    }
    let skins = eq_directory.join("uifiles");
    let own = skins.join(skin).join(file);
    Ok(if own.is_file() {
        own
    } else {
        skins.join(DEFAULT_SKIN).join(file)
    })
}

/// Reads one of a skin's textures, such as `window_pieces01.tga`, as RGBA
/// pixels, whatever its size.
///
/// # Errors
/// Rejects unsafe names and unreadable or undecodable files.
pub fn texture(
    eq_directory: &Path,
    skin: &str,
    file: &str,
) -> Result<image::RgbaImage, UiLayoutError> {
    let path = skin_file(eq_directory, skin, file)?;
    skin_pixels(path)
}

/// The colour key the official program loads every skin texture with:
/// opaque magenta, as the corners of `CS_Buttons.bmp`'s buff backgrounds
/// are painted. Read on the program's side (R30 (a): the UI texture draw
/// 0x60a4e0 loads through 0x60c3a0); that the call reaches the graphics
/// library's texture loader is inferred, and the exact match and the
/// transparent-black result are that loader's documented behaviour, not
/// read from its body (checklist 6.466).
pub const SKIN_KEY: [u8; 4] = [255, 0, 255, 255];

/// Decodes a skin's picture as RGBA pixels, keyed as the program keys it:
/// in any format, each pixel of exactly [`SKIN_KEY`] becomes transparent
/// black, while magenta with less than full alpha stays as it is. A pixel
/// without alpha, as in a BMP, reads as opaque (program read R30 (b), (c)).
/// Cursors are not keyed: the program loads them as cursor files (0x5acde0).
fn skin_pixels(path: PathBuf) -> Result<image::RgbaImage, UiLayoutError> {
    let mut pixels =
        crate::dds::open_image(&path).map_err(|source| UiLayoutError::Image { path, source })?;
    for pixel in pixels.pixels_mut() {
        if pixel.0 == SKIN_KEY {
            pixel.0 = [0; 4];
        }
    }
    Ok(pixels)
}

/// A skin's mouse cursor, such as `arrow.cur`: its picture and the pixel in
/// it that points.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SkinCursor {
    /// The picture, as RGBA pixels.
    pub pixels: image::RgbaImage,
    /// The pixel that points, across and down from the picture's top left.
    pub hotspot: (u16, u16),
}

/// Reads one of a skin's cursors, such as `arrow.cur`, from the picture the
/// image crate picks among the sizes the file holds, with that picture's
/// hotspot.
///
/// # Errors
/// Rejects unsafe names, unreadable files, files that are not cursors, icons
/// among them, and pictures that cannot be decoded.
pub fn cursor(eq_directory: &Path, skin: &str, file: &str) -> Result<SkinCursor, UiLayoutError> {
    let path = skin_file(eq_directory, skin, file)?;
    let bytes = crate::dds::read_file(&path).map_err(|source| UiLayoutError::Read {
        path: path.clone(),
        source,
    })?;
    let hotspot = cursor_hotspot(&bytes).ok_or_else(|| UiLayoutError::NotCursor(path.clone()))?;
    let pixels = crate::dds::decode_as(&bytes, image::ImageFormat::Ico)
        .map_err(|source| UiLayoutError::Image { path, source })?;
    Ok(SkinCursor { pixels, hotspot })
}

/// The hotspot of the picture the image crate decodes from a cursor file,
/// which it does not report: a cursor's header names it in each picture's
/// directory entry. The image crate reads a cursor as an icon and decodes the
/// entry it scores highest by the field an icon keeps its bits per pixel in,
/// then by its area, where a side of 0 is 256; the last entry is taken first
/// and an earlier one only when it scores strictly higher. In a cursor that
/// field is the hotspot's y, so the same rule finds the same entry here.
/// None when the file is no cursor or its directory is cut short.
fn cursor_hotspot(bytes: &[u8]) -> Option<(u16, u16)> {
    let word = |at: usize| Some(u16::from_le_bytes([*bytes.get(at)?, *bytes.get(at + 1)?]));
    // The reserved word, then the type: 1 for an icon, 2 for a cursor.
    if word(0)? != 0 || word(2)? != 2 {
        return None;
    }
    let entries = (0..usize::from(word(4)?))
        .map(|index| bytes.get(6 + 16 * index..22 + 16 * index))
        .collect::<Option<Vec<_>>>()?;
    let field = |entry: &[u8], at: usize| u16::from_le_bytes([entry[at], entry[at + 1]]);
    let side = |length: u8| if length == 0 { 256 } else { u32::from(length) };
    let score = |entry: &[u8]| (field(entry, 6), side(entry[0]) * side(entry[1]));
    let (last, earlier) = entries.split_last()?;
    let mut best = *last;
    for entry in earlier {
        if score(entry) > score(best) {
            best = entry;
        }
    }
    Some((field(best, 4), field(best, 6)))
}

/// Reads one of a skin's icon sheets, such as `dragitem1.tga`, as RGBA pixels.
///
/// # Errors
/// Rejects unsafe names, unreadable or undecodable files, and sheets that are
/// not [`SHEET_SIZE`] pixels square.
pub fn texture_sheet(
    eq_directory: &Path,
    skin: &str,
    file: &str,
) -> Result<image::RgbaImage, UiLayoutError> {
    let path = skin_file(eq_directory, skin, file)?;
    let pixels = skin_pixels(path.clone())?;
    if pixels.width() != SHEET_SIZE || pixels.height() != SHEET_SIZE {
        return Err(UiLayoutError::SheetSize {
            path,
            width: pixels.width(),
            height: pixels.height(),
        });
    }
    Ok(pixels)
}

/// How a client generation's `/target Name` picks a spawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TargetByName {
    /// The nearest drawn spawn whose name starts with the text (Titanium:
    /// unread, as today).
    Nearest,
    /// The TAKP program's rule (TAKP read of 10-30, T6): any known spawn,
    /// at any range, whose name (digits and '#' dropped, '_' read as a
    /// space) starts with the text, ignoring case; the shortest full name
    /// wins, and a tie goes to the first in its spawn list, which here is
    /// the lowest spawn ID (inferred, checklist 6.313).
    Shortest,
}

/// How a client generation picks the spawn a click in the 3D view lands on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpawnPick {
    /// Only the model's drawn triangles count.
    Triangles,
    /// The model's drawn triangles first; when the click hits none, the box
    /// the drawn model spans in its current pose, in the spawn's own frame.
    /// Among the boxes it enters, the one whose middle shows nearest the
    /// cursor wins, a tie going to the nearer (inferred, checklist 6.329
    /// for Titanium and 6.330 for the Mac-era client: neither program's
    /// pick is read).
    TrianglesThenPosedBox,
}

/// What a click in the 3D view that picks nothing does to the target.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClickMiss {
    /// The target is cleared.
    ClearTarget,
    /// The target is kept: nothing is sent.
    KeepTarget,
}

/// Where a give or trade window the player asked for puts the cursor's
/// item as it opens.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GiveAtOpen {
    /// The first free trade slot (Titanium: unread, as today).
    FirstFree,
    /// The TAKP program's rule (N4 section 2, read): onto a stack of the
    /// same item in the player's trade slots first, else the first free
    /// slot; with none free it says 12319 in colour 10.
    StackFirst,
}

/// Which official client an installation holds. Its own settings files
/// (`eqclient.ini`, `UI_<character>_<world>.ini` and `<character>_<world>.ini`)
/// are read only by the rules of the generation they were checked against.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum InstalledClient {
    /// Titanium, the client P99 and stock `EQEmu` servers expect.
    #[default]
    Titanium,
    /// The Mac-era client Project Quarm and TAKP servers expect.
    EqMac,
    /// The `RoF2` client, a placeholder. It has no marker files yet, so no
    /// folder is ever detected as it, and no server type a player can choose
    /// expects it; each of its rules without a read is absent or Titanium's,
    /// inferred (recording checklist 6.489).
    Rof2,
}

/// What an installation's own files say about which official client it
/// holds ([`InstalledClient::detect`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Detected {
    /// Only one generation's marker files are there.
    Clear(InstalledClient),
    /// Marker files of more than one generation are there.
    Ambiguous,
    /// No generation's marker files are there.
    Unclassified,
}

/// How a program draws a spell gem: the holder only while the gem is
/// empty; with a spell, the background tinted with the spell's gem colour
/// (untinted while pressed), the spell's icon, then the highlight. The
/// pieces' order is the skin parser's (holder, background, highlight). The
/// darker shades and the icon's fade while a gem refreshes are not drawn
/// yet.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct GemDraw {
    /// Added to the tint, as ARGB, while the pointer is over the gem, with
    /// no clamp, as read (no colour in the table carries).
    pub hover: u32,
}

impl InstalledClient {
    /// Every generation this client knows, in the order detection checks
    /// them.
    pub const ALL: [Self; 3] = [Self::Titanium, Self::EqMac, Self::Rof2];

    /// Whether ordinary ground frames have a read velocity recurrence here.
    #[must_use]
    pub const fn owns_ground_frames(self) -> bool {
        match self {
            Self::Titanium => true,
            Self::EqMac | Self::Rof2 => false,
        }
    }

    /// Whether this generation gives a player class a spellbook and gems.
    /// The class checks are Titanium 0x417daf and Mac-era 0x4b8ea1; neither
    /// reads mana, the book contents, memorized slots or the player's level.
    /// The two lists coincide: Titanium refuses classes 1, 7, 9 and 16, and
    /// the Mac-era client, which defines no class 16, refuses 1, 7 and 9, so
    /// one match serves both generations.
    #[must_use]
    pub const fn spellbook_class(self, class: u32) -> bool {
        match self {
            Self::Titanium | Self::EqMac => matches!(class, 2..=6 | 8 | 10..=15),
            // Titanium's, inferred for RoF2 (6.489).
            Self::Rof2 => Self::Titanium.spellbook_class(class),
        }
    }

    /// This generation's constructor-derived skill data and Skills-window
    /// rules; names and rank words still come from the installation.
    #[must_use]
    pub fn skill_rules(self) -> &'static crate::skills::SkillRules {
        crate::skills::for_client(self)
    }

    /// The top-level files only this client's installation has, by name in
    /// lower case, and the extension of files only it has: the Mac-era
    /// client's own program files; Titanium's spell file and its newer
    /// model archives. Inferred from a listing of one installation of each
    /// (recording checklist item 6.295): the two share `spells_en.txt`,
    /// `eqstr_en.txt` and `eqhost.txt`, which mark neither.
    const fn markers(self) -> (&'static [&'static str], Option<&'static str>) {
        match self {
            Self::Titanium => (&["spells_us.txt"], Some("eqg")),
            Self::EqMac => (&["eqmac.exe", "eqgame.dll"], None),
            // Needs a listing of a real installation; until then nothing
            // marks it.
            Self::Rof2 => (&[], None),
        }
    }

    /// Whether any file marks this generation's installation, so detection
    /// can find it.
    #[must_use]
    pub const fn detectable(self) -> bool {
        let (files, extension) = self.markers();
        !files.is_empty() || extension.is_some()
    }

    /// Which official client the installation in `eq_directory` holds, from
    /// its own top-level files: clear when only one generation's markers are
    /// there, ambiguous with more than one, unclassified with none or when
    /// the folder can't be listed.
    #[must_use]
    pub fn detect(eq_directory: &Path) -> Detected {
        let Ok(entries) = std::fs::read_dir(eq_directory) else {
            return Detected::Unclassified;
        };
        let names: Vec<String> = entries
            .filter_map(Result::ok)
            .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
            .map(|entry| entry.file_name().to_string_lossy().to_lowercase())
            .collect();
        let marked = |client: Self| {
            let (files, extension) = client.markers();
            names.iter().any(|name| {
                files.contains(&name.as_str())
                    || extension.is_some_and(|extension| {
                        Path::new(name)
                            .extension()
                            .is_some_and(|found| found == extension)
                    })
            })
        };
        let found: Vec<Self> = Self::ALL
            .into_iter()
            .filter(|&client| marked(client))
            .collect();
        match found.as_slice() {
            [only] => Detected::Clear(*only),
            [] => Detected::Unclassified,
            [..] => Detected::Ambiguous,
        }
    }

    /// How this client's program draws a spell gem's skin pieces, where
    /// that is read (the Titanium and TAKP gem window reads of 10-31; the
    /// Titanium draw is at 0x558a50). Both generations draw them alike; a
    /// gem's icon and tint come from each one's spell file
    /// ([`crate::spells::Layout`]).
    #[must_use]
    pub const fn gem_draw(self) -> Option<GemDraw> {
        match self {
            Self::Titanium | Self::EqMac => Some(GemDraw { hover: 0x0020_2020 }),
            // Not read for RoF2.
            Self::Rof2 => None,
        }
    }

    /// Whether a blocked gem uses the ten-step refresh fade.
    #[must_use]
    pub const fn fades_blocked_gems(self) -> bool {
        match self {
            Self::Titanium => true,
            Self::EqMac | Self::Rof2 => false,
        }
    }

    /// Where this client's spell file is and how its lines are laid out.
    #[must_use]
    pub const fn spell_file(self) -> crate::spells::Layout {
        match self {
            Self::Titanium => crate::spells::Layout::TITANIUM,
            Self::EqMac => crate::spells::Layout::EQMAC,
            // Titanium's, inferred for RoF2 (6.489).
            Self::Rof2 => Self::Titanium.spell_file(),
        }
    }

    /// Whether this client has the short effects window, for songs and
    /// other short buffs; unchecked for the Mac-era client.
    #[must_use]
    pub const fn short_effects(self) -> bool {
        match self {
            Self::Titanium => true,
            Self::EqMac => false,
            // Titanium's, inferred for RoF2 (6.489).
            Self::Rof2 => Self::Titanium.short_effects(),
        }
    }

    /// Whether this client shows casts in its own casting window;
    /// unchecked for the Mac-era client.
    #[must_use]
    pub const fn casting_window(self) -> bool {
        match self {
            Self::Titanium => true,
            Self::EqMac => false,
            // Titanium's, inferred for RoF2 (6.489).
            Self::Rof2 => Self::Titanium.casting_window(),
        }
    }

    /// The file in the installation that holds this client's database
    /// strings, which AA definitions name by number
    /// ([`crate::db_strings::DbStrings`]); None for the Mac-era client,
    /// whose AA names live elsewhere (read R49-41b).
    #[must_use]
    pub const fn db_string_file(self) -> Option<&'static str> {
        match self {
            Self::Titanium => Some("dbstr_us.txt"),
            Self::EqMac => None,
            // Titanium's, inferred for RoF2 (6.489).
            Self::Rof2 => Self::Titanium.db_string_file(),
        }
    }

    /// The file in the installation that holds this client's string table,
    /// the words servers refer to by number. The Mac-era client's is
    /// `eqstr_en.txt`, as the TAKP folder carries (inferred from the
    /// installation; which file the program opens is unread, checklist
    /// 6.315). A Mac-era folder that also carries `eqstr_us.txt` still reads
    /// its own.
    #[must_use]
    pub const fn string_file(self) -> &'static str {
        match self {
            Self::Titanium => "eqstr_us.txt",
            Self::EqMac => "eqstr_en.txt",
            // Titanium's, inferred for RoF2 (6.489).
            Self::Rof2 => Self::Titanium.string_file(),
        }
    }

    /// The face this client writes its windows in, by its file among
    /// Windows' fonts; None until it is checked for this client. The
    /// Mac-era client's face is unchecked, and its installation carries no
    /// font files, so it writes in the Titanium client's face rather than
    /// a monospace placeholder: inferred, recording checklist item 6.152.
    #[must_use]
    pub const fn font_file(self) -> Option<&'static str> {
        match self {
            Self::Titanium | Self::EqMac => Some("arial.ttf"),
            // Not read for RoF2.
            Self::Rof2 => None,
        }
    }

    /// What this client shows while it loads a zone, from its own files;
    /// None until that is checked for this client. The Mac-era client has no
    /// such picture among its files.
    #[must_use]
    pub const fn loading_screen(self) -> Option<LoadingScreen> {
        match self {
            Self::Titanium => Some(LoadingScreen {
                picture: &["Resources", "loadscreen.jpg"],
                status: 12387,
            }),
            // Not read for RoF2.
            Self::EqMac | Self::Rof2 => None,
        }
    }

    /// The spell particle effects this client draws, from its files in
    /// `eq_directory`; None until they are checked for this client.
    #[must_use]
    pub fn spell_effects(
        self,
        eq_directory: &Path,
    ) -> Option<Result<crate::spells::effects::SpellEffects, crate::spells::effects::EffectsError>>
    {
        match self {
            Self::Titanium => Some(crate::spells::effects::SpellEffects::read_titanium(
                eq_directory,
            )),
            // Not read for RoF2.
            Self::EqMac | Self::Rof2 => None,
        }
    }

    /// Where this client keeps its sound files; None until that is checked
    /// for this client.
    #[must_use]
    pub const fn sound_files(self) -> Option<crate::sounds::SoundFiles> {
        match self {
            Self::Titanium => Some(crate::sounds::SoundFiles {
                archive_stem: "snd",
                folders: &["sounds"],
                numbers: "SoundAssets.txt",
            }),
            // Not read for RoF2.
            Self::EqMac | Self::Rof2 => None,
        }
    }

    /// How this client tells the time, from the program (checklist items
    /// 1.2, 6.115 and 6.155).
    #[must_use]
    pub const fn clock(self) -> crate::clock::ClientClock {
        match self {
            Self::Titanium => crate::clock::TITANIUM,
            Self::EqMac => crate::clock::EQMAC,
            // Titanium's, inferred for RoF2 (6.489).
            Self::Rof2 => Self::Titanium.clock(),
        }
    }

    /// How this client's player falls and what a landing costs, from the
    /// program; None for a client whose rules are not read.
    #[must_use]
    pub const fn falls(self) -> Option<crate::falls::ClientFalls> {
        match self {
            Self::Titanium => Some(crate::falls::TITANIUM),
            Self::EqMac => Some(crate::falls::EQMAC),
            // Not read for RoF2.
            Self::Rof2 => None,
        }
    }

    /// Posture clearance read on Titanium and Mac. `RoF2` follows Titanium
    /// provisionally; its posture collision and clearance remain unread.
    #[must_use]
    pub const fn headroom(self) -> Option<crate::falls::Headroom> {
        match self {
            Self::EqMac => Some(crate::falls::Headroom::EQMAC),
            // RoF2's posture clearance is inferred from Titanium.
            Self::Titanium | Self::Rof2 => Some(crate::falls::Headroom::TITANIUM),
        }
    }

    /// How long after a take-off the program refuses the next jump: both
    /// programs take a jump request only when more than 1,500 ms have
    /// passed since the last take-off (Titanium key routine 0x4a1d74
    /// against the last-jump time its loop 0x4aba14 sets at take-off;
    /// `EQMac` request routine 0x53f337 and performer 0x53df6e; program reads
    /// 11-03, replacing the 500 ms recording checklist item 1.3 gave
    /// Titanium).
    #[must_use]
    pub const fn jump_spacing(self) -> Option<std::time::Duration> {
        match self {
            Self::Titanium | Self::EqMac => Some(std::time::Duration::from_millis(1500)),
            // Not read for RoF2.
            Self::Rof2 => None,
        }
    }

    /// How long a jump from standing still crouches first, from the program:
    /// with no forward input the client ducks, then after 500 ms stands and
    /// jumps if still on the ground; with forward input it jumps at once, and
    /// while backing up it drops the request (Titanium 0x4acb42-0x4acb50;
    /// `EQMac` TAKP sitting 2, read). None where a standing jump goes at once.
    #[must_use]
    pub const fn standing_jump_crouch(self) -> Option<std::time::Duration> {
        match self {
            Self::Titanium | Self::EqMac => Some(std::time::Duration::from_millis(500)),
            // Not read for RoF2.
            Self::Rof2 => None,
        }
    }

    /// Where an opening give or trade window puts the cursor's item.
    #[must_use]
    pub const fn give_at_open(self) -> GiveAtOpen {
        match self {
            Self::Titanium => GiveAtOpen::FirstFree,
            Self::EqMac => GiveAtOpen::StackFirst,
            // Titanium's, inferred for RoF2 (6.489).
            Self::Rof2 => Self::Titanium.give_at_open(),
        }
    }

    /// Whether a right-click on a player inspects them (checklist 6.644):
    /// the Titanium program's use routine 0x4a7356 ends, for a player or
    /// the player's own spawn, with an inspect when `InspectOthers` is on
    /// and nothing is on the cursor (reads R49-16 and R49-16e). The Mac-era
    /// and `RoF2` programs are unread, so they keep this client's rule:
    /// consider only.
    #[must_use]
    pub const fn right_click_inspects(self) -> bool {
        match self {
            Self::Titanium => true,
            // Not read for the Mac era or RoF2.
            Self::EqMac | Self::Rof2 => false,
        }
    }

    /// How a typed `/target Name` picks among the spawns it matches.
    #[must_use]
    pub const fn target_by_name(self) -> TargetByName {
        match self {
            Self::Titanium => TargetByName::Nearest,
            Self::EqMac => TargetByName::Shortest,
            // Titanium's, inferred for RoF2 (6.489).
            Self::Rof2 => Self::Titanium.target_by_name(),
        }
    }

    /// How a click in the 3D view picks a spawn: the same inferred rule on
    /// both generations until their programs' picks are read (checklist
    /// 6.329, 6.330).
    #[must_use]
    pub const fn spawn_pick(self) -> SpawnPick {
        match self {
            Self::Titanium | Self::EqMac => SpawnPick::TrianglesThenPosedBox,
            // Titanium's, inferred for RoF2 (6.489).
            Self::Rof2 => Self::Titanium.spawn_pick(),
        }
    }

    /// What a click in the 3D view that picks nothing does to the target.
    /// Titanium keeps it: its world click (0x4a91a4) reaches the targeting
    /// routine (0x4a6f0e) only with a spawn, and nothing on its way clears
    /// the target (Titanium program read D-pick-T, 11-01). The Mac-era
    /// client's is unread and taken to be the same (inferred, checklist
    /// 6.330).
    #[must_use]
    pub const fn click_miss(self) -> ClickMiss {
        match self {
            Self::Titanium | Self::EqMac => ClickMiss::KeepTarget,
            // Titanium's, inferred for RoF2 (6.489).
            Self::Rof2 => Self::Titanium.click_miss(),
        }
    }

    /// The spell effects whose buffs this client takes off the player
    /// before a cast, a song or an item's click, in the order it looks for
    /// them, from the program; None where it drops nothing or that is
    /// unread. The Mac-era client looks for effect 94, then invisibility
    /// (12), invisibility versus undead (28) and versus animals (29) (TAKP
    /// Batch 1 R1, recording checklist item 6.163); the Titanium client's
    /// cast sends nothing before it (sitting 8).
    #[must_use]
    pub const fn invisibility_drop(self) -> Option<&'static [u32]> {
        match self {
            // Not read for RoF2.
            Self::Titanium | Self::Rof2 => None,
            Self::EqMac => Some(&[94, 12, 28, 29]),
        }
    }

    /// How this client draws a character model at a spawn's size, from the
    /// program (program reads N1 and N1b of 11-01).
    #[must_use]
    pub const fn model_scale(self) -> crate::scale::ModelScale {
        match self {
            Self::Titanium => crate::scale::TITANIUM,
            Self::EqMac => crate::scale::EQMAC,
            // Titanium's, inferred for RoF2 (6.489).
            Self::Rof2 => Self::Titanium.model_scale(),
        }
    }

    /// The keys a fresh installation of this client binds its commands
    /// to, from the program where read (Titanium 0x4b26f0, Mac-era
    /// 0x55a83b). None denotes an unread generation; callers must label
    /// any fallback rather than treating it as that generation's table.
    #[must_use]
    pub const fn default_keys(self) -> Option<&'static [crate::keys::DefaultKey]> {
        match self {
            Self::Titanium => Some(crate::keys::TITANIUM),
            Self::EqMac => Some(crate::keys::EQMAC),
            // Not read for RoF2.
            Self::Rof2 => None,
        }
    }

    /// The colours this client draws names over heads in, from the program
    /// where read (Titanium, program read N4 of 11-01; Mac-era 0x4b114d,
    /// resolving checklist 6.355). The supported base categories match;
    /// no server-specific guildmate or pet override is evidenced.
    #[must_use]
    pub const fn name_colours(self) -> crate::names::NameColours {
        match self {
            Self::Titanium => crate::names::TITANIUM,
            Self::EqMac => crate::names::EQMAC,
            // Titanium's, inferred for RoF2 (6.489).
            Self::Rof2 => Self::Titanium.name_colours(),
        }
    }

    /// How far this client's camera may move, from the program where read
    /// (Titanium, program read N2 of 11-01). The Mac-era client's are not
    /// yet read and take Titanium's (recording checklist 6.349).
    #[must_use]
    pub const fn camera_limits(self) -> crate::camera::CameraLimits {
        match self {
            Self::Titanium => crate::camera::TITANIUM,
            Self::EqMac => crate::camera::EQMAC,
            // Titanium's, inferred for RoF2 (6.489).
            Self::Rof2 => Self::Titanium.camera_limits(),
        }
    }

    /// How this client's attack key turns auto attack on and off, from the
    /// program: Titanium's from program read N5 of 11-01, the Mac-era
    /// client's from TAKP Batch 1 R2 (recording checklist item 6.157), whose
    /// self-target refusal and lines while on are unread (6.358).
    #[must_use]
    pub const fn attack_toggle(self) -> AttackToggle {
        let shared = AttackToggle {
            frozen: 12368,
            not_standing: 12369,
            on: 12370,
            off: 12371,
            line_type: 13,
            self_target: None,
            idle: None,
        };
        match self {
            Self::Titanium => AttackToggle {
                self_target: Some(12696),
                idle: Some(IdleSwings {
                    no_target: 12697,
                    self_target: 12696,
                    line_type: 303,
                    bare_hand_tenths: 35,
                }),
                ..shared
            },
            Self::EqMac => shared,
            // Titanium's, inferred for RoF2 (6.489).
            Self::Rof2 => Self::Titanium.attack_toggle(),
        }
    }

    /// How this client prices what its merchant window shows, from the
    /// program; None until read for this client (Titanium: sitting 8's
    /// T18).
    #[must_use]
    pub const fn merchant_prices(self) -> Option<crate::merchants::MerchantPrices> {
        match self {
            Self::Titanium => Some(crate::merchants::TITANIUM),
            // RoF2 has not been read.
            Self::Rof2 => None,
            Self::EqMac => Some(crate::merchants::EQMAC),
        }
    }

    /// Whether this client's loot click asks before taking a NO DROP item,
    /// as `/lootnodrop` sets: Titanium's does (0x52b9d5, read R45b); the
    /// Mac-era client's is unread, so it takes at once as before.
    #[must_use]
    pub const fn asks_before_no_drop_loot(self) -> bool {
        match self {
            Self::Titanium => true,
            Self::EqMac => false,
            // Titanium's, inferred for RoF2 (6.489).
            Self::Rof2 => Self::Titanium.asks_before_no_drop_loot(),
        }
    }

    /// Whether `/autoinventory`, `/hidecorpses` and plain `/assist`'s
    /// lines run as Titanium's handlers do (read R46: 0x47477f and
    /// 0x4bcf0b, 0x469b01, 0x46abc4). The Mac-era handlers are unread, so
    /// that client keeps this client's earlier answers.
    #[must_use]
    pub const fn runs_r46_forms(self) -> bool {
        match self {
            Self::Titanium => true,
            Self::EqMac => false,
            // Titanium's, inferred for RoF2 (6.489).
            Self::Rof2 => Self::Titanium.runs_r46_forms(),
        }
    }

    /// Whether the social emote commands (`/smile`, `/bow` and the rest)
    /// run as Titanium's worker runs them (0x49e0c1, reads R47 to R47c).
    /// The Mac-era client's are unread, so they keep this client's earlier
    /// answer there.
    #[must_use]
    pub const fn runs_social_emotes(self) -> bool {
        match self {
            Self::Titanium => true,
            Self::EqMac => false,
            // Titanium's, inferred for RoF2 (6.489).
            Self::Rof2 => Self::Titanium.runs_social_emotes(),
        }
    }

    /// Whether disciplines are used as Titanium's 0x4bb39d uses them, by
    /// the spell records the installed spell file gives (reads R48 to
    /// R48c). The Mac-era spell file has no discipline fields, so it keeps
    /// this client's earlier answer there.
    #[must_use]
    pub const fn runs_disciplines(self) -> bool {
        match self {
            Self::Titanium => true,
            Self::EqMac => false,
            // Titanium's, inferred for RoF2 (6.489).
            Self::Rof2 => Self::Titanium.runs_disciplines(),
        }
    }

    /// How this client asks the player about a translocate cast on them,
    /// using the installed client's string IDs. The zone session decides
    /// whether the server offers translocate and owns the answer window.
    /// Titanium's `eqstr_us.txt` IDs 9063 and 9062 are selected at
    /// `eqgame.exe` 0x45618c and 0x4561a5, respectively.
    #[must_use]
    pub const fn translocate_offer(self) -> TranslocateQuestion {
        let (named, to_bind, declined, declines_when_busy) = match self {
            Self::Titanium => (9063, 9062, None, false),
            Self::EqMac => (10017, 10016, Some(10018), true),
            // Titanium's, inferred for RoF2 (6.489).
            Self::Rof2 => return Self::Titanium.translocate_offer(),
        };
        TranslocateQuestion {
            named,
            to_bind,
            bind_spells: &[1334, 1422, 3243],
            declined,
            declines_when_busy,
        }
    }

    /// Sacrifice's native confirmation strings, read for Titanium at
    /// `eqgame.exe` 0x453062 and callback 0x499a49 (question 0x65).
    /// Other generations remain unread rather than borrowing these IDs.
    #[must_use]
    pub const fn sacrifice_offer(self) -> Option<SacrificeQuestion> {
        match self {
            Self::Titanium => Some(SacrificeQuestion {
                named: 9054,
                accepted: 9055,
                declined: 9056,
            }),
            Self::EqMac | Self::Rof2 => None,
        }
    }

    /// The installed client's string for its question about another
    /// player's challenge to a duel (`%1` the challenger), where it is
    /// read; None asks in this client's words. Not read for any generation
    /// yet (checklist 6.492, pending R49-6a).
    #[must_use]
    pub const fn duel_offer(self) -> Option<u32> {
        match self {
            Self::Titanium | Self::EqMac => None,
            // Titanium's, inferred for RoF2 (6.489).
            Self::Rof2 => Self::Titanium.duel_offer(),
        }
    }

    /// The settings files of this client, installed in `eq_directory`.
    pub fn settings(self, eq_directory: &Path) -> Box<dyn OfficialSettings + '_> {
        match self {
            Self::Titanium => Box::new(Titanium(eq_directory)),
            // Not read for RoF2.
            Self::EqMac | Self::Rof2 => Box::new(Unchecked),
        }
    }
}

/// How a client's attack key works: it needs no target and never turns
/// the player, refuses to turn auto attack on for a player who is not
/// standing, without standing them up, turns it off instead when it is on,
/// and turns it off by itself when the player stops standing. Its lines
/// are by their ids in the client's string table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AttackToggle {
    /// The refusal for a player the server froze in place.
    pub frozen: u32,
    /// The refusal for any other player not standing, such as one sitting.
    pub not_standing: u32,
    /// The line when auto attack turns on.
    pub on: u32,
    /// The line when it turns off, by the key or by itself.
    pub off: u32,
    /// The chat line type the on and off lines take their colour from.
    pub line_type: u32,
    /// The refusal to turn it on with the player as their own target, where
    /// the client refuses; None where unread.
    pub self_target: Option<u32>,
    /// What the client says while it is on with no one to swing at; None
    /// where unread.
    pub idle: Option<IdleSwings>,
}

/// What a client says while auto attack is on with no one to swing at: a
/// line each time a weapon's swing comes due, on that weapon's delay, while
/// auto attack stays on (Titanium: 0x47ed9c, from the swing routine
/// 0x48297b; program read N5 of 11-01).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IdleSwings {
    /// The line with no target.
    pub no_target: u32,
    /// The line with the player as their own target.
    pub self_target: u32,
    /// The chat line type both take their colour from.
    pub line_type: u32,
    /// The primary hand's delay with no weapon in it, in tenths of a
    /// second: unread, so `EQEmu`'s hand-to-hand delay for most classes
    /// (recording checklist 6.356).
    pub bare_hand_tenths: u32,
}

/// Native strings for a Sacrifice question and the player's explicit choice.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SacrificeQuestion {
    /// The question, with the caster's name as its first argument.
    pub named: u32,
    /// The client's acknowledgement of Yes, not a server-confirmed death.
    pub accepted: u32,
    /// The client's acknowledgement of No (also the native expiry choice).
    pub declined: u32,
}

/// How an installed client asks the player about a translocate: in its
/// confirmation dialog, answered No by itself when the offer waits too long
/// or when that dialog already asks something else as the offer comes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TranslocateQuestion {
    /// The question for most spells, with the caster's name and the long
    /// name of the zone it takes the player to.
    pub named: u32,
    /// The question for the spells that send the player to their bind point.
    pub to_bind: u32,
    /// The spells, by id, asked about with [`TranslocateQuestion::to_bind`].
    pub bind_spells: &'static [u32],
    /// The line the client says after the player's No, if any.
    pub declined: Option<u32>,
    /// Whether the client says No by itself to an offer that comes while
    /// its dialog already asks something else (the Mac-era client does,
    /// recording checklist 6.253).
    pub declines_when_busy: bool,
}

/// The picture an installed client covers the screen with while it loads a
/// zone, and the line it writes over it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LoadingScreen {
    /// The picture's file, folder by folder under the installation.
    pub picture: &'static [&'static str],
    /// The line, by its id in the client's string table.
    pub status: u32,
}

impl LoadingScreen {
    /// Reads the picture from the installation as RGBA pixels.
    ///
    /// # Errors
    /// Fails if the file cannot be read or decoded.
    pub fn read_picture(&self, eq_directory: &Path) -> Result<image::RgbaImage, UiLayoutError> {
        let path = self
            .picture
            .iter()
            .fold(eq_directory.to_path_buf(), |path, part| path.join(part));
        read_picture_file(path)
    }
}

/// Reads one of the client's own picture files as RGBA pixels, held to the
/// size of a texture like every other image.
///
/// # Errors
/// Fails if the file cannot be read or decoded, or is too large.
pub fn read_picture_file(path: PathBuf) -> Result<image::RgbaImage, UiLayoutError> {
    crate::dds::open_image(&path).map_err(|source| UiLayoutError::Image { path, source })
}

/// What this client reads, read only, from the settings an installed official
/// client keeps for itself and its characters. Each reader reads nothing by
/// default, so a client generation's files stay unread until a reader for
/// them has been checked against that client.
pub trait OfficialSettings {
    /// The time the official program last told a world about the machine
    /// it was entered on, in whole seconds since the epoch: its
    /// `LastSysInfoDate` in `[Defaults]`, which it keeps so its weekly
    /// report waits out its week between runs. None when the installed
    /// client has never made one. This client never writes it there; see
    /// [`own_last_sysinfo_date`].
    fn last_sysinfo_date(&self) -> Option<u64> {
        None
    }

    /// Whether the program sends a bug report with the machine's details
    /// without asking first: `SendSystemInfo=1` in `[Defaults]`. The
    /// program keeps it at 0 until its own window sets it, and asks on
    /// every bug report until then (read R49-52b). This client never
    /// writes it.
    fn sends_system_info(&self) -> bool {
        false
    }

    /// The options in `eqclient.ini`.
    fn options(&self) -> OfficialOptions {
        OfficialOptions::default()
    }

    /// The friends and ignore lists the official client gives a character
    /// it has no settings file for yet, in that order, as typed in the
    /// file.
    fn default_contacts(&self) -> (Vec<String>, Vec<String>) {
        (Vec::new(), Vec::new())
    }

    /// A character's friends and ignore lists on a world, in that order, as
    /// the official client saved them; None when it has no settings file
    /// for the character, as before their first entry.
    fn character_contacts(
        &self,
        _character: &str,
        _world: &str,
    ) -> Option<(Vec<String>, Vec<String>)> {
        None
    }

    /// The named entries of the installed character's social table.
    fn character_socials(&self, _character: &str, _world: &str) -> Vec<CharacterSocial> {
        Vec::new()
    }

    /// The abilities a character chose for the Actions window's pages, as
    /// the official client saved them; None when it has no settings file
    /// for the character.
    fn ability_choices(&self, _character: &str, _world: &str) -> Option<AbilityChoices> {
        None
    }

    /// The skin a character last chose, by its name. None when the client
    /// says nothing usable.
    fn chosen_skin(&self, _character: &str, _world: &str) -> Option<String> {
        None
    }

    /// The first page of a character's hotbuttons on a world, as each
    /// button's number from 1 and its code (such as `H2`).
    fn hotbuttons(&self, _character: &str, _world: &str) -> Vec<(u8, String)> {
        Vec::new()
    }

    /// All ten pages of the first hotbar: (page, button, code), both numbers
    /// from 1. An empty code is an explicitly empty saved slot. Providers
    /// implementing the older first-page API retain that page unchanged.
    fn hotbutton_pages(&self, character: &str, world: &str) -> Vec<(u8, u8, String)> {
        self.hotbuttons(character, world)
            .into_iter()
            .map(|(button, code)| (1, button, code))
            .collect()
    }

    /// Whether the original character file is absent, present (even empty),
    /// or unavailable. Older providers with explicit entries retain them;
    /// an empty legacy result cannot establish that a file is absent.
    fn hotbutton_file(&self, character: &str, world: &str) -> HotbuttonFile {
        let entries = self.hotbutton_pages(character, world);
        if entries.is_empty() {
            HotbuttonFile::Unavailable
        } else {
            HotbuttonFile::Present(entries)
        }
    }

    /// Where the client last put a character's windows on a world, at every
    /// screen size it was played at.
    fn window_positions(&self, _character: &str, _world: &str) -> Vec<WindowPosition> {
        Vec::new()
    }

    /// First-run window positions from this generation's checked defaults reader.
    fn window_defaults(&self) -> Option<WindowDefaults> {
        None
    }

    /// Whether the client last left each of a character's windows showing
    /// on a world, by the window's name there, such as `GroupWindow`.
    fn window_shows(&self, _character: &str, _world: &str) -> Vec<(String, bool)> {
        Vec::new()
    }

    /// How the client last drew a character's windows' backgrounds on a
    /// world, and how they fade.
    fn window_looks(&self, _character: &str, _world: &str) -> Vec<WindowLook> {
        Vec::new()
    }

    /// Position locks from the checked defaults and character UI readers.
    fn window_locks(&self, _character: &str, _world: &str) -> Vec<(String, bool)> {
        Vec::new()
    }

    /// The colours the player chose for the chat's kinds of text on the
    /// Options window's Colors page, by the number of the kind: 256 for
    /// what is said, 257 for tells, and so on, as servers number them.
    fn text_colors(&self) -> Vec<(u16, [u8; 3])> {
        Vec::new()
    }

    /// The font size, by the client's font number, of a character's main
    /// chat window on a world.
    fn chat_font(&self, _character: &str, _world: &str) -> Option<u8> {
        None
    }

    /// Known inspection note for this character. An absent key is unknown.
    fn inspect_text(&self, _character: &str, _world: &str) -> Option<String> {
        None
    }

    /// The chat server channels the official client joins for a character
    /// at login: `ChannelAutoJoin` in `[ChatManager]` of the character's
    /// own ini (read R49-12 c), as written. Which of the character's files
    /// the program means is inferred: the one that keeps its inspect text.
    fn channel_autojoin(&self, _character: &str, _world: &str) -> Option<String> {
        None
    }

    /// The installed Titanium client's automatic help-channel rules, where present.
    fn auto_channels(&self) -> Option<String> {
        None
    }

    /// The account and world the official login screen last used.
    fn login(&self) -> LoginMemory {
        LoginMemory::default()
    }
}

/// Provenance of the original character's first hotbar settings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HotbuttonFile {
    /// The installation is accessible and this character file does not exist.
    Absent,
    /// The file was read successfully; zero entries still constitute a saved layout.
    Present(Vec<(u8, u8, String)>),
    /// No trustworthy read was available, including invalid names or read errors.
    Unavailable,
}

/// What the official login screen remembers between runs; each None when
/// the file or setting is missing or empty.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LoginMemory {
    /// The login server the official client logs in at, as `host:port` or
    /// a bare host: the one the account and world belong to.
    pub server: Option<String>,
    /// The account name last logged in with.
    pub account: Option<String>,
    /// The name of the world last played on.
    pub world: Option<String>,
}

/// An installed Titanium client's settings files, in its installation.
struct Titanium<'a>(&'a Path);

impl Titanium<'_> {
    fn window_ini(&self, character: &str, world: &str) -> String {
        if !plain_name(character) || !plain_name(world) {
            return String::new();
        }
        [
            "defaults.ini".to_owned(),
            format!("UI_{character}_{world}.ini"),
        ]
        .into_iter()
        .filter_map(|file| std::fs::read(self.0.join(file)).ok())
        .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
        .collect::<Vec<_>>()
        .join("\n")
    }
}

impl OfficialSettings for Titanium<'_> {
    /// `eqclient.ini`, the options the client keeps for every character.
    fn options(&self) -> OfficialOptions {
        std::fs::read(self.0.join("eqclient.ini"))
            .map(|bytes| options_from_ini(&String::from_utf8_lossy(&bytes)))
            .unwrap_or_default()
    }

    /// `Friend00` to `Friend19` and `Ignore00` to `Ignore19` in `[Options]`
    /// of `eqclient.ini`, up to 63 characters each, skipping empty ones
    /// (program read R8, 0x4af32c).
    fn default_contacts(&self) -> (Vec<String>, Vec<String>) {
        std::fs::read(self.0.join("eqclient.ini"))
            .map(|bytes| default_contacts_from_ini(&String::from_utf8_lossy(&bytes)))
            .unwrap_or_default()
    }

    /// `Friend0` to `Friend99` in `[Friends]` and `Ignored0` to
    /// `Ignored99` in `[Ignored]` of `<character>_<world>.ini` (program
    /// read R9, 0x4ab7f1).
    fn character_contacts(
        &self,
        character: &str,
        world: &str,
    ) -> Option<(Vec<String>, Vec<String>)> {
        if !plain_name(character) || !plain_name(world) {
            return None;
        }
        let bytes = std::fs::read(self.0.join(format!("{character}_{world}.ini"))).ok()?;
        Some(character_contacts_from_ini(&String::from_utf8_lossy(
            &bytes,
        )))
    }

    /// `SendSystemInfo` in `[Defaults]` of `eqclient.ini`, set to 1.
    fn sends_system_info(&self) -> bool {
        std::fs::read(self.0.join("eqclient.ini")).is_ok_and(|bytes| {
            ini_value(
                &String::from_utf8_lossy(&bytes),
                "Defaults",
                "SendSystemInfo",
            )
            .is_some_and(|value| value.trim() == "1")
        })
    }

    /// `LastSysInfoDate` in `[Defaults]` of `eqclient.ini`, else of
    /// `defaults.ini`: the second the official program last told a world
    /// about the machine it was entered on. None when the files, the
    /// section, the key or a sane number are missing.
    fn last_sysinfo_date(&self) -> Option<u64> {
        ["eqclient.ini", "defaults.ini"]
            .into_iter()
            .find_map(|file| sysinfo_date(&self.0.join(file)))
    }

    fn character_socials(&self, character: &str, world: &str) -> Vec<CharacterSocial> {
        socials::read(self.0, character, world)
    }

    /// `Ability1` to `Ability6` in `[Abilities]` and `CombatSkill1` to
    /// `CombatSkill4` in `[CombatSkills]` of `<character>_<world>.ini`
    /// (program read R17, 0x4b0812).
    fn ability_choices(&self, character: &str, world: &str) -> Option<AbilityChoices> {
        if !plain_name(character) || !plain_name(world) {
            return None;
        }
        let bytes = std::fs::read(self.0.join(format!("{character}_{world}.ini"))).ok()?;
        Some(ability_choices_from_ini(&String::from_utf8_lossy(&bytes)))
    }

    /// `UISkin` in the `[Main]` section of `UI_<character>_<world>.ini`, where
    /// `world` is the world's short name. None when the file or setting is
    /// missing or names no usable skin.
    fn chosen_skin(&self, character: &str, world: &str) -> Option<String> {
        if !plain_name(character) || !plain_name(world) {
            return None;
        }
        let bytes = std::fs::read(self.0.join(format!("UI_{character}_{world}.ini"))).ok()?;
        ini_value(&String::from_utf8_lossy(&bytes), "Main", "UISkin")
            .filter(|skin| valid_skin(skin))
    }

    /// `[HotButtons]` in `<character>_<world>.ini`. Empty when the file, the
    /// section or a sane name is missing.
    fn hotbuttons(&self, character: &str, world: &str) -> Vec<(u8, String)> {
        let plain =
            |text: &str| !text.is_empty() && text.chars().all(|c| c.is_ascii_alphanumeric());
        if !plain(character) || !plain(world) {
            return Vec::new();
        }
        std::fs::read(self.0.join(format!("{character}_{world}.ini")))
            .map(|bytes| hotbuttons_from_ini(&String::from_utf8_lossy(&bytes)))
            .unwrap_or_default()
    }

    fn hotbutton_pages(&self, character: &str, world: &str) -> Vec<(u8, u8, String)> {
        if !plain_name(character) || !plain_name(world) {
            return Vec::new();
        }
        std::fs::read(self.0.join(format!("{character}_{world}.ini")))
            .map(|bytes| hotbutton_pages_from_ini(&String::from_utf8_lossy(&bytes)))
            .unwrap_or_default()
    }

    fn hotbutton_file(&self, character: &str, world: &str) -> HotbuttonFile {
        if !plain_name(character) || !plain_name(world) {
            return HotbuttonFile::Unavailable;
        }
        let path = self.0.join(format!("{character}_{world}.ini"));
        match std::fs::read(&path) {
            Ok(bytes) => {
                HotbuttonFile::Present(hotbutton_pages_from_ini(&String::from_utf8_lossy(&bytes)))
            }
            Err(error)
                if error.kind() == std::io::ErrorKind::NotFound
                    && self.0.is_dir()
                    && path
                        .symlink_metadata()
                        .is_err_and(|error| error.kind() == std::io::ErrorKind::NotFound) =>
            {
                HotbuttonFile::Absent
            }
            Err(_) => HotbuttonFile::Unavailable,
        }
    }

    /// The sections of `UI_<character>_<world>.ini`; none when the file is
    /// missing.
    fn window_positions(&self, character: &str, world: &str) -> Vec<WindowPosition> {
        if !plain_name(character) || !plain_name(world) {
            return Vec::new();
        }
        std::fs::read(self.0.join(format!("UI_{character}_{world}.ini")))
            .map(|bytes| positions_from_ini(&String::from_utf8_lossy(&bytes)))
            .unwrap_or_default()
    }

    fn window_defaults(&self) -> Option<WindowDefaults> {
        std::fs::read(self.0.join("defaults.ini"))
            .ok()
            .map(|bytes| WindowDefaults::parse(&String::from_utf8_lossy(&bytes)))
    }

    /// `Show` in the same sections, which the client reads and writes for
    /// the windows that keep it (eqgame.exe 0x5a2660, 0x5a1cd0); none when
    /// the file is missing.
    fn window_shows(&self, character: &str, world: &str) -> Vec<(String, bool)> {
        if !plain_name(character) || !plain_name(world) {
            return Vec::new();
        }
        std::fs::read(self.0.join(format!("UI_{character}_{world}.ini")))
            .map(|bytes| shows_from_ini(&String::from_utf8_lossy(&bytes)))
            .unwrap_or_default()
    }

    /// Background defaults followed by the character's individual keys.
    fn window_looks(&self, character: &str, world: &str) -> Vec<WindowLook> {
        looks_from_ini(&self.window_ini(character, world))
    }

    fn window_locks(&self, character: &str, world: &str) -> Vec<(String, bool)> {
        window_defaults::locks_from_ini(&self.window_ini(character, world))
    }

    /// `[TextColors]` of `eqclient.ini`: `User_<n>_Red`, `_Green` and
    /// `_Blue` for the kind numbered 255 + n. That the numbers line up so
    /// is inferred from the 86 colours the file keeps and the kinds servers
    /// number from 256, not checked against the Colors page.
    fn text_colors(&self) -> Vec<(u16, [u8; 3])> {
        std::fs::read(self.0.join("eqclient.ini"))
            .map(|bytes| text_colors_from_ini(&String::from_utf8_lossy(&bytes)))
            .unwrap_or_default()
    }

    /// `ChatWindow0_FontStyle` in `[ChatManager]` of the character's UI
    /// file: window 0 is the main chat, as its name there says.
    fn chat_font(&self, character: &str, world: &str) -> Option<u8> {
        if !plain_name(character) || !plain_name(world) {
            return None;
        }
        let bytes = std::fs::read(self.0.join(format!("UI_{character}_{world}.ini"))).ok()?;
        ini_value(
            &String::from_utf8_lossy(&bytes),
            "ChatManager",
            "ChatWindow0_FontStyle",
        )?
        .parse()
        .ok()
    }

    fn auto_channels(&self) -> Option<String> {
        std::fs::read_to_string(self.0.join("AutoChannels.txt")).ok()
    }

    fn channel_autojoin(&self, character: &str, world: &str) -> Option<String> {
        if !plain_name(character) || !plain_name(world) {
            return None;
        }
        let bytes = std::fs::read(self.0.join(format!("{character}_{world}.ini"))).ok()?;
        ini_value(
            &String::from_utf8_lossy(&bytes),
            "ChatManager",
            "ChannelAutoJoin",
        )
        .map(|list| list.trim().to_owned())
    }

    fn inspect_text(&self, character: &str, world: &str) -> Option<String> {
        if !plain_name(character) || !plain_name(world) {
            return None;
        }
        let path = self.0.join(format!("{character}_{world}.ini"));
        if !path.metadata().ok()?.is_file() {
            return None;
        }
        let mut bytes = Vec::new();
        std::fs::File::open(path)
            .ok()?
            .take(MAX_INSPECT_PROFILE_BYTES as u64 + 1)
            .read_to_end(&mut bytes)
            .ok()?;
        if bytes.len() > MAX_INSPECT_PROFILE_BYTES {
            return None;
        }
        let text = std::str::from_utf8(&bytes).ok()?;
        ini_value(text, "InspectText", "Text")
            .filter(|note| note.len() < 256 && !note.as_bytes().contains(&0))
    }

    /// `Username` in `[PLAYER]` and `LastServerName` in `[MISC]` of
    /// `eqlsPlayerData.ini`, which the official login screen keeps, and the
    /// login server in `eqhost.txt`, which those belong to.
    fn login(&self) -> LoginMemory {
        let value = |file: &str, section, key| {
            let bytes = std::fs::read(self.0.join(file)).ok()?;
            ini_value(&String::from_utf8_lossy(&bytes), section, key)
                .filter(|value| !value.is_empty())
        };
        LoginMemory {
            server: value("eqhost.txt", "LoginServer", "Host"),
            account: value("eqlsPlayerData.ini", "PLAYER", "Username"),
            world: value("eqlsPlayerData.ini", "MISC", "LastServerName"),
        }
    }
}

/// A client whose settings files no reader has been checked against yet.
struct Unchecked;

impl OfficialSettings for Unchecked {}

/// Particle preferences supplied by an installed client for one family.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct ParticleOptions {
    /// Particle alpha as an integer percentage.
    pub opacity: Option<u16>,
    /// Off, low, medium or high density.
    pub density: Option<u16>,
    /// Near clip preset index.
    pub near_clip: Option<u16>,
    /// Caster group preset index.
    pub filter: Option<u16>,
}

fn particle_options(text: &str, family: &str) -> ParticleOptions {
    let number = |suffix: &str| {
        ini_value(text, "Defaults", &format!("{family}Particle{suffix}"))
            .and_then(|v| v.trim().parse::<f32>().ok())
            .filter(|v| v.is_finite())
    };
    let preset = |value: Option<f32>, entries: &[f32]| {
        let value = value?;
        entries
            .iter()
            .position(|e| (*e - value).abs() <= f32::EPSILON)
            .and_then(|index| u16::try_from(index).ok())
    };
    let opacity = number("Opacity")
        .filter(|v| (0.0..=1.0).contains(v))
        .map(|v| {
            #[allow(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "validated unit fraction, rounded to integer percent"
            )]
            {
                (v * 100.0).round() as u16
            }
        });
    ParticleOptions {
        opacity,
        density: preset(number("Density"), &[0.0, 0.25, 0.5, 1.0]),
        near_clip: preset(number("NearClipPlane"), &[2.0, 4.0, 6.0, 8.0]),
        filter: preset(
            number("CastFilter"),
            &[1.0, 2.0, 4.0, 8.0, 17.0, 18.0, 20.0, 24.0],
        ),
    }
}

/// What the official client's `eqclient.ini` says of the options this
/// client keeps per character; each None when the file or setting is missing
/// or says neither on nor off.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OfficialOptions {
    /// Whether the chat is logged from login: `Log` in `[Defaults]`, which
    /// the official `/log` saves.
    pub log: Option<bool>,
    /// Stand to move while sitting, from `[Defaults] AllowAutoStand`.
    pub allow_auto_stand: Option<bool>,
    /// Duck after a standing headroom refusal, from `[Defaults] AllowAutoDuck`.
    pub allow_auto_duck: Option<bool>,
    /// Whether sounds play: `Sound` in `[Defaults]`.
    pub sound: Option<bool>,
    /// The music volume: `Music` in `[Defaults]` (read R49-7 c); its scale
    /// is unread, so only 0 is taken, as silent \[I\].
    pub music: Option<u32>,
    /// Whether the zone's ambient sounds play: `EnvSounds` in `[Defaults]`,
    /// taken as TRUE or FALSE [I: its reader is unread].
    pub env_sounds: Option<bool>,
    /// Whether combat music plays: `CombatMusic` in `[Defaults]` (read
    /// R49-7 c), TRUE when missing.
    pub combat_music: Option<bool>,
    /// Reverb send: `Realism` in `[Options]`, on the native 0 to 20 scale.
    pub sound_realism: Option<u32>,
    /// Whether the player's right-click inspects other players:
    /// `InspectOthers` in `[Defaults]` (read R49-16), on when its first
    /// letter is t, T or 1 and off otherwise, TRUE when missing.
    pub inspect_others: Option<bool>,
    /// Whether the Alarm window shows at the first world entry:
    /// `ShowAlarmWindow` in `[Defaults]` (read eq-ka8), on when its first
    /// letter is t, T or 1 and off otherwise, TRUE when missing.
    pub show_alarm_window: Option<bool>,
    /// Whether the Tip of the Day window shows at the first zone entry:
    /// `ShowTOTD` in `[Tips]` (read eq-1dl follow-up 4), on when it reads as
    /// a non-zero whole number (inferred: as the program's number reads,
    /// digits after any sign up to the first other character).
    pub show_tip_of_the_day: Option<bool>,
    /// The newest storyline article read: `LastRead` in `[News]`, the
    /// article file's time as `%08X` (read eq-fdr).
    pub news_last_read: Option<u32>,
    /// Whether the Story window opens itself for an unread article:
    /// `Automatic` in `[News]`, as `%d`.
    pub news_automatic: Option<bool>,
    /// The screenshot key's file type: `ScreenshotType` in `[Defaults]`,
    /// the file name's extension (read g18-g16-leftovers, 0x438ed8; "bmp"
    /// when missing).
    pub screenshot_type: Option<String>,
    /// The number the screenshot key's next file starts looking from:
    /// `ScreenshotNumber` in `[Defaults]`.
    pub screenshot_number: Option<u32>,
    /// `/showgrass`: `ShowGrass` in `[Defaults]` (read eq-3b9, 0x469622).
    pub show_grass: Option<bool>,
    /// `/reversesound`: `ReverseSound` in `[Options]` (0x46a0a7).
    pub reverse_sound: Option<bool>,
    /// `/invwinlabels`: `InvWinLabels` in `[Defaults]` (0x46b105).
    pub inventory_labels: Option<bool>,
    /// `/mixahead`: `SoundMixAhead` in `[Defaults]` (0x471a4c), 1 to 100.
    pub sound_mix_ahead: Option<u8>,
    /// `/dopropertinting`: `DoProperTinting` in `[Defaults]` (0x46c857).
    pub proper_tinting: Option<bool>,
    /// Whether spell-effect particles play: `ShowSpellEffects` in
    /// `[Defaults]`, or a non-zero `SpellParticleDensity` where that is the
    /// key the installation carries.
    pub spell_effects: Option<bool>,
    /// Preferences for spell, environment and actor particle systems respectively.
    pub particles: [ParticleOptions; 3],
    /// The Display page's Show PC Names: `PCNames` in `[Options]`.
    pub pc_names: Option<bool>,
    /// The Display page's Show NPC Names: `NPCNames` in `[Options]`.
    pub npc_names: Option<bool>,
    /// How much of a player's name `/shownames` shows, 0 for none:
    /// `ShowNamesLevel` in `[Defaults]`.
    pub show_names_level: Option<u32>,
    /// The Display page's Far Clip Plane: `ClipPlane` in `[Options]`, from 0
    /// to 20 as far as is known.
    pub clip_plane: Option<u32>,
    /// The Display page's Max. Frames Per Second, 0 for no cap: `MaxFPS` in
    /// `[Options]`.
    pub max_fps: Option<u32>,
    /// The Mouse page's Mouselook Sensitivity: `MouseSensitivity` in
    /// `[Options]`, from 0 to 10 as far as is known.
    pub mouse_sensitivity: Option<u32>,
    /// Whether the first-person view springs back level: `LookSpring` in
    /// `[Options]` (Titanium 0x4af32c).
    pub look_spring: Option<bool>,
    /// Whether the mouse uses its ordinary primary and secondary roles.
    pub mouse_right_handed: Option<bool>,
    /// When a loot click on a NO DROP item asks first, as `/lootnodrop`
    /// sets it: `LootNoDrop`, read by the same options loader (Titanium
    /// 0x4af32c), unclamped here. The section it sits in is unread, so
    /// `[Defaults]` is tried before `[Options]` (checklist 6.487).
    pub loot_no_drop: Option<i64>,
    /// Each player race and gender's Luclin model key, in the order of
    /// [`LUCLIN_MODEL_KEYS`]: on when its value starts with T, t or 1, off
    /// otherwise, and none where the file lacks it (0x43ab98).
    pub luclin_models: [Option<bool>; LUCLIN_MODEL_KEYS.len()],
    /// `[Defaults] AllLuclinPcModelsOff` (0x4cd3c7, default false).
    pub all_luclin_models_off: Option<bool>,
    /// Whether an assist's answer starts auto attack: `AttackOnAssist` in
    /// `[Defaults]` (Titanium setup 0x4a3341, read R49-8 d).
    pub attack_on_assist: Option<bool>,
    /// `[Options] NoSafeDrop`, default zero in Titanium.
    pub no_safe_drop: Option<i8>,
    /// How a Ranger's track list is ordered: `TrackSortType` in
    /// `[Defaults]` (read R49-30 e), a word such as NORMAL.
    pub track_sort: Option<&'static str>,
    /// The colours a Ranger's track list hides at startup:
    /// `TrackFilterType` in `[Defaults]`, a number.
    pub track_filter: Option<u8>,
    /// Which players a track list shows: `TrackPlayers` in `[Defaults]`,
    /// TRUE, FALSE or GROUP; only its first letter is read.
    pub track_players: Option<char>,
    /// The chat server channels joined at login for a character that keeps
    /// none of its own: `ChannelAutoJoin` in `[Defaults]` (read R49-12 c),
    /// as written. The program's default is `NONE`.
    pub channel_autojoin: Option<String>,
    /// Titanium's `[Options] GuildInvites` switch.
    pub guild_invites: Option<bool>,
    /// Titanium's `[Options] Trade` setting (2 everyone, 1 party, 0 nobody).
    pub player_trade: Option<u8>,
    /// Titanium's `[Defaults] AutojoinHelp` switch.
    pub autojoin_help: Option<bool>,
    /// Titanium's `[Defaults] LeftClickTargetHelp` switch.
    pub target_click_help: Option<bool>,
}

/// The `[Defaults]` keys the official client takes its Luclin model choice
/// from, with the race and gender (0 male, 1 female) each sets: read R49-44
/// a, `UseLuclin<Race>Male` / `Female` with `<Race>` from 0x437915, for the
/// races its loader walks (0x43df32: 1-12, 128 and 130).
pub const LUCLIN_MODEL_KEYS: [(&str, u32, u32); 28] = [
    ("UseLuclinHumanMale", 1, 0),
    ("UseLuclinHumanFemale", 1, 1),
    ("UseLuclinBarbarianMale", 2, 0),
    ("UseLuclinBarbarianFemale", 2, 1),
    ("UseLuclinEruditeMale", 3, 0),
    ("UseLuclinEruditeFemale", 3, 1),
    ("UseLuclinWoodElfMale", 4, 0),
    ("UseLuclinWoodElfFemale", 4, 1),
    ("UseLuclinHighElfMale", 5, 0),
    ("UseLuclinHighElfFemale", 5, 1),
    ("UseLuclinDarkElfMale", 6, 0),
    ("UseLuclinDarkElfFemale", 6, 1),
    ("UseLuclinHalfElfMale", 7, 0),
    ("UseLuclinHalfElfFemale", 7, 1),
    ("UseLuclinDwarfMale", 8, 0),
    ("UseLuclinDwarfFemale", 8, 1),
    ("UseLuclinTrollMale", 9, 0),
    ("UseLuclinTrollFemale", 9, 1),
    ("UseLuclinOgreMale", 10, 0),
    ("UseLuclinOgreFemale", 10, 1),
    ("UseLuclinHalflingMale", 11, 0),
    ("UseLuclinHalflingFemale", 11, 1),
    ("UseLuclinGnomeMale", 12, 0),
    ("UseLuclinGnomeFemale", 12, 1),
    ("UseLuclinIksarMale", 128, 0),
    ("UseLuclinIksarFemale", 128, 1),
    ("UseLuclinVahShirMale", 130, 0),
    ("UseLuclinVahShirFemale", 130, 1),
];

fn options_from_ini(text: &str) -> OfficialOptions {
    let flag = |section, key| match ini_value(text, section, key)?.to_ascii_uppercase().as_str() {
        "TRUE" | "1" => Some(true),
        "FALSE" | "0" => Some(false),
        _ => None,
    };
    OfficialOptions {
        log: flag("Defaults", "Log"),
        allow_auto_stand: flag("Defaults", "AllowAutoStand"),
        allow_auto_duck: flag("Defaults", "AllowAutoDuck"),
        sound: flag("Defaults", "Sound"),
        music: ini_value(text, "Defaults", "Music").and_then(|v| v.trim().parse().ok()),
        env_sounds: flag("Defaults", "EnvSounds"),
        combat_music: flag("Defaults", "CombatMusic"),
        sound_realism: ini_value(text, "Options", "Realism")
            .and_then(|value| value.trim().parse().ok()),
        inspect_others: ini_value(text, "Defaults", "InspectOthers")
            .map(|value| matches!(value.trim().chars().next(), Some('t' | 'T' | '1'))),
        show_alarm_window: ini_value(text, "Defaults", "ShowAlarmWindow")
            .map(|value| matches!(value.trim().chars().next(), Some('t' | 'T' | '1'))),
        show_tip_of_the_day: ini_value(text, "Tips", "ShowTOTD").map(|value| {
            let value = value.trim();
            let digits = value.strip_prefix(['-', '+']).unwrap_or(value);
            digits
                .bytes()
                .take_while(u8::is_ascii_digit)
                .any(|digit| digit != b'0')
        }),
        news_last_read: ini_value(text, "News", "LastRead")
            .and_then(|value| u32::from_str_radix(value.trim(), 16).ok()),
        news_automatic: ini_value(text, "News", "Automatic")
            .and_then(|value| value.trim().parse::<i64>().ok())
            .map(|value| value != 0),
        screenshot_type: ini_value(text, "Defaults", "ScreenshotType")
            .map(|value| value.trim().to_owned())
            .filter(|value| !value.is_empty()),
        screenshot_number: ini_value(text, "Defaults", "ScreenshotNumber")
            .and_then(|value| value.trim().parse().ok()),
        show_grass: flag("Defaults", "ShowGrass"),
        reverse_sound: flag("Options", "ReverseSound"),
        inventory_labels: flag("Defaults", "InvWinLabels"),
        sound_mix_ahead: ini_value(text, "Defaults", "SoundMixAhead")
            .and_then(|value| value.trim().parse().ok())
            .filter(|ahead| (1..=100).contains(ahead)),
        proper_tinting: flag("Defaults", "DoProperTinting"),
        particles: ["Spell", "Environment", "Actor"].map(|family| particle_options(text, family)),
        spell_effects: flag("Defaults", "ShowSpellEffects").or_else(|| {
            // Some installations carry the choice as the particles page's
            // density instead; zero density means the same "off".
            ini_value(text, "Defaults", "SpellParticleDensity")
                .and_then(|value| value.trim().parse::<i64>().ok())
                .map(|density| density != 0)
        }),
        pc_names: flag("Options", "PCNames"),
        npc_names: flag("Options", "NPCNames"),
        show_names_level: ini_value(text, "Defaults", "ShowNamesLevel")
            .and_then(|level| level.trim().parse().ok()),
        clip_plane: ini_value(text, "Options", "ClipPlane").and_then(|v| v.trim().parse().ok()),
        max_fps: ini_value(text, "Options", "MaxFPS").and_then(|v| v.trim().parse().ok()),
        mouse_sensitivity: ini_value(text, "Options", "MouseSensitivity")
            .and_then(|v| v.trim().parse().ok()),
        look_spring: flag("Options", "LookSpring"),
        mouse_right_handed: flag("Options", "MouseRightHanded"),
        loot_no_drop: ini_value(text, "Defaults", "LootNoDrop")
            .or_else(|| ini_value(text, "Options", "LootNoDrop"))
            .and_then(|v| v.trim().parse().ok()),
        luclin_models: LUCLIN_MODEL_KEYS.map(|(key, _, _)| {
            ini_value(text, "Defaults", key).map(|value| value.starts_with(['T', 't', '1']))
        }),
        all_luclin_models_off: flag("Defaults", "AllLuclinPcModelsOff"),
        attack_on_assist: flag("Defaults", "AttackOnAssist"),
        no_safe_drop: ini_value(text, "Options", "NoSafeDrop")
            .and_then(|text| text.trim().parse().ok()),
        track_sort: ini_value(text, "Defaults", "TrackSortType").and_then(|word| {
            ["NORMAL", "DISTANCE", "CONSIDER", "RDISTANCE", "RCONSIDER"]
                .into_iter()
                .find(|sort| sort.eq_ignore_ascii_case(word.trim()))
        }),
        track_filter: ini_value(text, "Defaults", "TrackFilterType")
            .and_then(|mask| mask.trim().parse().ok()),
        track_players: ini_value(text, "Defaults", "TrackPlayers")
            .and_then(|word| word.trim().chars().next()),
        guild_invites: flag("Options", "GuildInvites"),
        player_trade: ini_value(text, "Options", "Trade")
            .and_then(|value| value.trim().parse().ok()),
        autojoin_help: flag("Defaults", "AutojoinHelp"),
        target_click_help: flag("Defaults", "LeftClickTargetHelp"),
        channel_autojoin: ini_value(text, "Defaults", "ChannelAutoJoin")
            .map(|list| list.trim().to_owned()),
    }
}

/// The longest name a default friends or ignore entry keeps.
const DEFAULT_CONTACT_LIMIT: usize = 63;
/// The longest name the official client reads from a character's lists:
/// its buffer holds 32 bytes with the ending.
const CHARACTER_CONTACT_LIMIT: usize = 31;

/// A listed name as the official client reads it, cut to `limit` bytes;
/// None for an empty slot.
fn contact_entry(name: &str, limit: usize) -> Option<String> {
    let name = name.trim();
    let mut end = name.len().min(limit);
    while !name.is_char_boundary(end) {
        end -= 1;
    }
    Some(name[..end].to_owned()).filter(|name| !name.is_empty())
}

fn default_contacts_from_ini(text: &str) -> (Vec<String>, Vec<String>) {
    let list = |prefix: &str| {
        (0..20)
            .filter_map(|slot| ini_value(text, "Options", &format!("{prefix}{slot:02}")))
            .filter_map(|name| contact_entry(&name, DEFAULT_CONTACT_LIMIT))
            .collect()
    };
    (list("Friend"), list("Ignore"))
}

/// A character file's lists: any value starting with `*`, as the client's
/// `*NULL*` for an empty slot, counts as empty.
fn character_contacts_from_ini(text: &str) -> (Vec<String>, Vec<String>) {
    let list = |section: &str, prefix: &str| {
        (0..100)
            .filter_map(|slot| ini_value(text, section, &format!("{prefix}{slot}")))
            .filter(|name| !name.trim_start().starts_with('*'))
            .filter_map(|name| contact_entry(&name, CHARACTER_CONTACT_LIMIT))
            .collect()
    };
    (list("Friends", "Friend"), list("Ignored", "Ignored"))
}

/// What a character's settings file says each of the Actions window's
/// chosen ability buttons holds: a skill number, -1 for an empty button, or
/// None where the file leaves the button as it was (no value, one that is
/// not a number, or one starting with `*`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AbilityChoices {
    /// The Abilities page's six buttons.
    pub abilities: [Option<i32>; 6],
    /// The Combat page's four buttons after its fixed ones.
    pub combat: [Option<i32>; 4],
}

fn ability_choices_from_ini(text: &str) -> AbilityChoices {
    let value = |section: &str, key: String| {
        ini_value(text, section, &key)
            .filter(|value| !value.trim_start().starts_with('*'))
            .and_then(|value| value.trim().parse::<i32>().ok())
    };
    AbilityChoices {
        abilities: std::array::from_fn(|slot| value("Abilities", format!("Ability{}", slot + 1))),
        combat: std::array::from_fn(|slot| {
            value("CombatSkills", format!("CombatSkill{}", slot + 1))
        }),
    }
}

fn hotbuttons_from_ini(text: &str) -> Vec<(u8, String)> {
    hotbutton_pages_from_ini(text)
        .into_iter()
        .filter_map(|(page, button, code)| {
            (page == 1 && !code.is_empty()).then_some((button, code))
        })
        .collect()
}

fn hotbutton_pages_from_ini(text: &str) -> Vec<(u8, u8, String)> {
    (1..=10u8)
        .flat_map(|page| {
            (1..=10u8).filter_map(move |button| {
                ini_value(text, "HotButtons", &format!("Page{page}Button{button}"))
                    .map(|code| (page, button, code))
            })
        })
        .collect()
}

/// Where the official client last put one of a character's windows, at one
/// screen size: a section of `UI_<character>_<world>.ini`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WindowPosition {
    /// The window, by the official client's name, such as `PlayerWindow`.
    pub window: String,
    /// The screen's width and height the position is for.
    pub screen: (u32, u32),
    /// Left edge, in that screen's pixels.
    pub x: i32,
    /// Top edge.
    pub y: i32,
}

/// `XPos<width>x<height>` and `YPos<width>x<height>` pairs, by section.
fn positions_from_ini(text: &str) -> Vec<WindowPosition> {
    let mut section = "";
    let mut lefts: Vec<(String, (u32, u32), i32)> = Vec::new();
    let mut tops: HashMap<(String, (u32, u32)), i32> = HashMap::new();
    for line in text.lines().map(str::trim) {
        if let Some(name) = line
            .strip_prefix('[')
            .and_then(|rest| rest.strip_suffix(']'))
        {
            section = name.trim();
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let Ok(value) = value.trim().parse::<i32>() else {
            continue;
        };
        let screen = |suffix: &str| {
            let (width, height) = suffix.split_once('x')?;
            Some((width.parse().ok()?, height.parse().ok()?))
        };
        if let Some(size) = key.trim().strip_prefix("XPos").and_then(screen) {
            lefts.push((section.to_owned(), size, value));
        } else if let Some(size) = key.trim().strip_prefix("YPos").and_then(screen) {
            tops.insert((section.to_owned(), size), value);
        }
    }
    lefts
        .into_iter()
        .filter_map(|(window, screen, x)| {
            let y = *tops.get(&(window.clone(), screen))?;
            Some(WindowPosition {
                window,
                screen,
                x,
                y,
            })
        })
        .collect()
}

/// Each section's `Show`, 1 for a window left showing and 0 for one left
/// closed; any other value is skipped. A section's last `Show` stands.
fn shows_from_ini(text: &str) -> Vec<(String, bool)> {
    let mut section = "";
    let mut shows: Vec<(String, bool)> = Vec::new();
    for line in text.lines().map(str::trim) {
        if let Some(name) = line
            .strip_prefix('[')
            .and_then(|rest| rest.strip_suffix(']'))
        {
            section = name.trim();
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        if !key.trim().eq_ignore_ascii_case("Show") {
            continue;
        }
        let showing = match value.trim() {
            "1" => true,
            "0" => false,
            _ => continue,
        };
        match shows.iter_mut().find(|(window, _)| window == section) {
            Some(known) => known.1 = showing,
            None => shows.push((section.to_owned(), showing)),
        }
    }
    shows
}

/// How the official client draws a window's background, and how the
/// background fades while the pointer is away: the keys of the window's
/// section in `UI_<character>_<world>.ini`. What each key means is inferred
/// from the client's window settings and the values it writes, not checked
/// against a recording.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WindowLook {
    /// The window, by its section's name, such as `MainChat`.
    pub window: String,
    /// The background's opacity while the window is in use, from 0 to 255
    /// (`Alpha`).
    pub alpha: u8,
    /// Whether the background fades while the pointer is away (`Fades`).
    pub fades: bool,
    /// The share of its own opacity it fades to, 255 the whole of it
    /// (`FadeToAlpha`).
    pub fade_to_alpha: u8,
    /// How long the pointer is away before it fades, in milliseconds
    /// (`Delay`).
    pub delay_ms: u32,
    /// How long the fade takes, in milliseconds (`Duration`).
    pub duration_ms: u32,
    /// Whether the background is a flat colour, its tint (`BGType` 2),
    /// rather than the skin's own (`BGType` 1).
    pub flat: bool,
    /// The background's tint (`BGTint.red`, `BGTint.green`, `BGTint.blue`).
    pub tint: [u8; 3],
}

impl WindowLook {
    /// A window as the client draws one it saved nothing for: the skin's
    /// background, opaque, faded to opaque after two seconds in half a
    /// second. The delay and duration are what it wrote for every window in
    /// the 284 UI files on the PC this was written on (counted); the rest
    /// is what it wrote for nearly all of them.
    #[must_use]
    pub fn new(window: &str) -> Self {
        Self {
            window: window.to_owned(),
            alpha: u8::MAX,
            fades: true,
            fade_to_alpha: u8::MAX,
            delay_ms: 2000,
            duration_ms: 500,
            flat: false,
            tint: [u8::MAX; 3],
        }
    }
}

/// Each section's background and fading keys; a section without any is no
/// window look.
fn looks_from_ini(text: &str) -> Vec<WindowLook> {
    let mut looks: Vec<WindowLook> = Vec::new();
    let mut section = "";
    for line in text.lines().map(str::trim) {
        if let Some(name) = line
            .strip_prefix('[')
            .and_then(|rest| rest.strip_suffix(']'))
        {
            section = name.trim();
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let (key, value) = (key.trim(), value.trim());
        let number = || value.parse::<u32>().ok();
        let byte = || value.parse::<u8>().ok();
        let known = matches!(
            key,
            "Alpha"
                | "Fades"
                | "FadeToAlpha"
                | "Delay"
                | "Duration"
                | "BGType"
                | "BGTint.red"
                | "BGTint.green"
                | "BGTint.blue"
        );
        if !known {
            continue;
        }
        let index = looks
            .iter()
            .position(|look| look.window.eq_ignore_ascii_case(section))
            .unwrap_or_else(|| {
                looks.push(WindowLook::new(section));
                looks.len() - 1
            });
        let look = &mut looks[index];
        match key {
            "Alpha" => look.alpha = byte().unwrap_or(look.alpha),
            "Fades" => {
                look.fades = match value.to_ascii_lowercase().as_str() {
                    "true" | "1" => true,
                    "false" | "0" => false,
                    _ => look.fades,
                };
            }
            "FadeToAlpha" => look.fade_to_alpha = byte().unwrap_or(look.fade_to_alpha),
            "Delay" => look.delay_ms = number().unwrap_or(look.delay_ms),
            "Duration" => look.duration_ms = number().unwrap_or(look.duration_ms),
            "BGType" => look.flat = number() == Some(2),
            "BGTint.red" => look.tint[0] = byte().unwrap_or(look.tint[0]),
            "BGTint.green" => look.tint[1] = byte().unwrap_or(look.tint[1]),
            _ => look.tint[2] = byte().unwrap_or(look.tint[2]),
        }
    }
    looks
}

/// The colours `[TextColors]` keeps whole, red, green and blue, by the kind
/// of text each is for (255 + n for `User_<n>`).
fn text_colors_from_ini(text: &str) -> Vec<(u16, [u8; 3])> {
    let mut colors: std::collections::BTreeMap<u16, [Option<u8>; 3]> =
        std::collections::BTreeMap::new();
    let mut section = "";
    for line in text.lines().map(str::trim) {
        if let Some(name) = line
            .strip_prefix('[')
            .and_then(|rest| rest.strip_suffix(']'))
        {
            section = name.trim();
            continue;
        }
        if !section.eq_ignore_ascii_case("TextColors") {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let Some((number, part)) = key
            .trim()
            .strip_prefix("User_")
            .and_then(|rest| rest.split_once('_'))
        else {
            continue;
        };
        let (Ok(number), Ok(value)) = (number.parse::<u16>(), value.trim().parse::<u8>()) else {
            continue;
        };
        let index = match part {
            "Red" => 0,
            "Green" => 1,
            "Blue" => 2,
            _ => continue,
        };
        if let Some(kind) = number.checked_add(255) {
            colors.entry(kind).or_default()[index] = Some(value);
        }
    }
    colors
        .into_iter()
        .filter_map(|(kind, [red, green, blue])| Some((kind, [red?, green?, blue?])))
        .collect()
}

/// Reads the equipment layout of a skin's inventory window, from the default
/// skin's file when the skin has none of its own, as the official client does.
///
/// # Errors
/// Rejects unsafe skin names, unreadable or malformed files, and windows that
/// show no equipment slot, show one twice, or place one without a positive size.
pub fn equipment_layout(eq_directory: &Path, skin: &str) -> Result<EquipmentLayout, UiLayoutError> {
    let path = skin_file(eq_directory, skin, "EQUI_Inventory.xml")?;
    let bytes = std::fs::read(&path).map_err(|source| UiLayoutError::Read { path, source })?;
    // Skins declare an ASCII encoding, but hand-edited ones may carry Latin-1 text.
    equipment_from_xml(&String::from_utf8_lossy(&bytes))
}

fn equipment_from_xml(text: &str) -> Result<EquipmentLayout, UiLayoutError> {
    let document = roxmltree::Document::parse(text)?;
    // Window files define each element once at the top level, then list elements
    // as the pieces of the screens and pages that show them.
    let defined: Vec<(&str, roxmltree::Node<'_, '_>)> = document
        .root_element()
        .children()
        .filter_map(|node| Some((node.attribute("item")?, node)))
        .collect();
    let elements: HashMap<&str, roxmltree::Node<'_, '_>> = defined.iter().copied().collect();
    let slot_of = |name: &str| {
        elements
            .get(name)
            .filter(|node| node.has_tag_name("InvSlot"))
            .and_then(|node| equipment_slot(*node))
    };
    // Coordinates are relative to the showing container, so use the one container
    // that shows the equipment; slots defined but shown nowhere are not drawn.
    let equipment_shown = |node: roxmltree::Node<'_, '_>| {
        pieces(node)
            .filter(|piece| slot_of(piece).is_some())
            .count()
    };
    let container = defined
        .iter()
        .map(|(_, node)| *node)
        .filter(|node| equipment_shown(*node) > 0)
        .max_by_key(|node| equipment_shown(*node))
        .ok_or(UiLayoutError::NoEquipment)?;
    let mut placed = BTreeSet::new();
    let mut slots = Vec::new();
    for piece in pieces(container) {
        let Some(slot) = slot_of(piece) else {
            continue;
        };
        if !placed.insert(slot) {
            return Err(UiLayoutError::DuplicateSlot(slot));
        }
        let bounds = area(elements[piece])
            .filter(|bounds| bounds.width > 0.0 && bounds.height > 0.0)
            .ok_or(UiLayoutError::Geometry(slot))?;
        slots.push(SlotPlacement {
            slot,
            x: bounds.x,
            y: bounds.y,
            width: bounds.width,
            height: bounds.height,
        });
    }
    let mut character = pieces(container)
        .filter_map(|piece| elements.get(piece))
        .find(|node| screen_id(**node) == Some("IW_CharacterView"))
        .and_then(|view| {
            let origin = area(*view)?;
            let art = pieces(*view)
                .filter_map(|piece| elements.get(piece))
                .find(|node| screen_id(**node) == Some("ClassAnim"))
                .and_then(|node| area(*node))?;
            Some(Area {
                x: origin.x + art.x,
                y: origin.y + art.y,
                ..art
            })
        })
        .filter(|area| area.width > 0.0 && area.height > 0.0);
    let left = slots
        .iter()
        .map(|p| p.x)
        .chain(character.map(|area| area.x))
        .fold(f32::INFINITY, f32::min);
    let top = slots
        .iter()
        .map(|p| p.y)
        .chain(character.map(|area| area.y))
        .fold(f32::INFINITY, f32::min);
    for placement in &mut slots {
        placement.x -= left;
        placement.y -= top;
    }
    if let Some(area) = &mut character {
        area.x -= left;
        area.y -= top;
    }
    Ok(EquipmentLayout { slots, character })
}

/// The equipment slot an `InvSlot` element shows, if any.
fn equipment_slot(node: roxmltree::Node<'_, '_>) -> Option<u16> {
    let value = number(node, &["EQType"])?;
    // Equipment types are small whole numbers.
    let whole = value.fract() == 0.0 && value >= 0.0 && value <= f32::from(u16::MAX);
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // Checked above.
    let slot = whole.then_some(value as u16)?;
    EQUIPMENT.contains(&slot).then_some(slot)
}

/// The elements a screen or page shows, by name; a piece may carry its element
/// type as a prefix, as in `Screen:IW_CharacterView`.
fn pieces<'a>(node: roxmltree::Node<'a, 'a>) -> impl Iterator<Item = &'a str> {
    node.children()
        .filter(|child| child.has_tag_name("Pieces"))
        .filter_map(|child| child.text())
        .map(|text| text.trim().rsplit(':').next().unwrap_or_default())
}

fn screen_id<'a>(node: roxmltree::Node<'a, 'a>) -> Option<&'a str> {
    node.children()
        .find(|child| child.has_tag_name("ScreenID"))?
        .text()
        .map(str::trim)
}

fn area(node: roxmltree::Node<'_, '_>) -> Option<Area> {
    Some(Area {
        x: number(node, &["Location", "X"])?,
        y: number(node, &["Location", "Y"])?,
        width: number(node, &["Size", "CX"])?,
        height: number(node, &["Size", "CY"])?,
    })
}

/// The finite number in the text of the element reached by `path` below `node`.
fn number(node: roxmltree::Node<'_, '_>, path: &[&str]) -> Option<f32> {
    let mut node = node;
    for name in path {
        node = node.children().find(|child| child.has_tag_name(*name))?;
    }
    node.text()?
        .trim()
        .parse::<f32>()
        .ok()
        .filter(|value| value.is_finite())
}

/// A skin name that stays inside the UI directory.
fn valid_skin(skin: &str) -> bool {
    skin.chars().any(|c| !matches!(c, '.' | ' '))
        && skin
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | ' ' | '.'))
}

/// A character or world name that keeps a file name inside the installation.
pub(crate) fn plain_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_ascii_graphic() && !matches!(c, '/' | '\\' | ':'))
}

/// The value of `key` in `section` of an INI text, compared without case.
fn ini_value(text: &str, section: &str, key: &str) -> Option<String> {
    let mut current = "";
    for line in text.lines().map(str::trim) {
        if let Some(name) = line
            .strip_prefix('[')
            .and_then(|rest| rest.strip_suffix(']'))
        {
            current = name.trim();
        } else if current.eq_ignore_ascii_case(section)
            && let Some((name, value)) = line.split_once('=')
            && name.trim().eq_ignore_ascii_case(key)
        {
            return Some(value.trim().to_owned());
        }
    }
    None
}

/// `LastSysInfoDate` in `[Defaults]` of the ini file at `path`.
fn sysinfo_date(path: &Path) -> Option<u64> {
    let bytes = std::fs::read(path).ok()?;
    ini_value(
        &String::from_utf8_lossy(&bytes),
        "Defaults",
        "LastSysInfoDate",
    )?
    .trim()
    .parse()
    .ok()
}

/// The time this client last told a world about the machine, kept in its
/// own settings directory as the official program keeps its own: in an
/// `eqclient.ini` there, `[Defaults] LastSysInfoDate`. The installed
/// client's files are never written; this copy wins over them on the next
/// read.
#[must_use]
pub fn own_last_sysinfo_date(settings_directory: &Path) -> Option<u64> {
    sysinfo_date(&settings_directory.join("eqclient.ini"))
}

/// Keeps `at` as the time this client last told a world about the machine,
/// in its own settings directory's `eqclient.ini`, changing no other line
/// there. A missing file is made.
///
/// # Errors
/// Returns the file's error when it exists but cannot be read, or cannot
/// be written.
pub fn keep_last_sysinfo_date(settings_directory: &Path, at: u64) -> std::io::Result<()> {
    let file = settings_directory.join("eqclient.ini");
    let text = match std::fs::read(&file) {
        Ok(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(error) => return Err(error),
    };
    std::fs::create_dir_all(settings_directory)?;
    std::fs::write(
        &file,
        set_ini_value(&text, "Defaults", "LastSysInfoDate", &at.to_string()),
    )
}

/// Returns `text` with `section`'s `key` set to `value`, changing nothing
/// else: a key already in the section keeps its place, a new one joins the
/// section's end, and a missing section is added at the file's end. Section
/// and key names are matched as [`ini_value`] matches them, by ignoring
/// case.
fn set_ini_value(text: &str, section: &str, key: &str, value: &str) -> String {
    fn name_of(line: &str) -> Option<&str> {
        line.trim()
            .strip_prefix('[')?
            .strip_suffix(']')
            .map(str::trim)
    }
    let is_key = |line: &&str| {
        line.trim()
            .split_once('=')
            .is_some_and(|(name, _)| name.trim().eq_ignore_ascii_case(key))
    };
    let mut lines: Vec<&str> = text.lines().collect();
    while lines.last().is_some_and(|line| line.trim().is_empty()) {
        lines.pop();
    }
    let mut body: Vec<String> = lines.iter().map(|line| (*line).to_owned()).collect();
    if let Some(header) = body
        .iter()
        .position(|line| name_of(line).is_some_and(|name| name.eq_ignore_ascii_case(section)))
    {
        let end = lines[header + 1..]
            .iter()
            .position(|line| name_of(line).is_some())
            .map_or(lines.len(), |at| header + 1 + at);
        if let Some(at) = lines[header + 1..end].iter().position(is_key) {
            body[header + 1 + at] = format!("{key}={value}");
        } else {
            body.insert(end, format!("{key}={value}"));
        }
    } else {
        body.push(format!("[{section}]"));
        body.push(format!("{key}={value}"));
    }
    let mut text = body.join("\n");
    if !text.is_empty() && !text.ends_with('\n') {
        text.push('\n');
    }
    text
}

#[cfg(test)]
mod tests;
