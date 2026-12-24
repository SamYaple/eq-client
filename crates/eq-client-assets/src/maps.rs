//! The zone maps the installed client keeps in its `maps` folder: a zone's
//! base map (`<zone>.txt`) and numbered layers (`<zone>_1.txt` and up).
//! Each is a list of lines (`L x1, y1, z1, x2, y2, z2, r,
//! g, b`) and labelled points (`P x, y, z, r, g, b, size, label`, the
//! label's spaces written as `_`). A map's x and y are the world's negated,
//! so they grow to the east and to the south.
mod packs;
mod player;
pub use packs::{MapSource, read_pack_layers, validate_map_packs};

use std::path::Path;

/// Identity of a line or label in its owning map.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MapLayer {
    /// Base or numbered local file. In pack mode only player files are local.
    Local(u32),
    /// Index in the ordered read-only source list, independent of layer number.
    Installed(usize),
}

/// One read-only layer in a pack selection.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstalledLayer {
    /// Exact pack ID, or None for a conventional file used as fallback.
    pub pack: Option<String>,
    /// Normalized positive decimal suffix, or None for a base file.
    pub number: Option<String>,
}

/// One line of a zone map.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MapLine {
    /// Where it starts: map x, map y and height.
    pub from: [f32; 3],
    /// Where it ends.
    pub to: [f32; 3],
    /// Its colour.
    pub color: [u8; 3],
    /// The file it came from.
    pub layer: MapLayer,
}

/// One labelled point of a zone map.
#[derive(Clone, Debug, PartialEq)]
pub struct MapLabel {
    /// Where it is: map x, map y and height.
    pub at: [f32; 3],
    /// Its colour.
    pub color: [u8; 3],
    /// How large its words are, 0 to 3.
    pub size: u8,
    /// Its words, spaces restored.
    pub text: String,
    /// The file it came from.
    pub layer: MapLayer,
}

/// A zone's map: its lines and labels from every file the installation has.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ZoneMap {
    /// Read-only origins in draw order. None retains conventional load and save.
    pub installed: Option<Vec<InstalledLayer>>,
    /// The lines, in file order.
    pub lines: Vec<MapLine>,
    /// The labelled points, in file order.
    pub labels: Vec<MapLabel>,
    /// Lines of a file that are neither a map line nor a label, with their
    /// layer, kept so a save writes them back rather than losing them.
    pub kept: Vec<(u32, String)>,
    /// Base and toolbar layers that could not be read. A save leaves
    /// those files as they are.
    pub unreadable: [bool; 4],
}

impl ZoneMap {
    /// The zone's map from the installation's `maps` folder, or None when it
    /// has no file for the zone. The server names the zone, so a name that
    /// could reach outside the folder has none.
    #[must_use]
    pub fn load(eq_directory: &Path, zone: &str) -> Option<Self> {
        Self::load_with_packs(eq_directory, zone, &[])
            .ok()
            .flatten()
    }

    /// Read conventional maps or an ordered pack selection. In pack mode
    /// even an empty zone retains its separate player save destination.
    ///
    /// # Errors
    /// Invalid zone or pack, ambiguous installed layer, or failed read in pack mode.
    pub fn load_with_packs(
        eq_directory: &Path,
        zone: &str,
        ids: &[String],
    ) -> std::io::Result<Option<Self>> {
        let zone = crate::zone_name(zone)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidInput, e))?;
        let sources = packs::sources(eq_directory, zone, ids)?;
        if ids.is_empty() && sources.files.is_empty() {
            return Ok(None);
        }
        let mut map = Self {
            installed: (!ids.is_empty()).then(Vec::new),
            unreadable: sources.unreadable,
            ..Self::default()
        };
        for file in sources.files {
            let layer = if let Some(installed) = &mut map.installed {
                let index = installed.len();
                installed.push(InstalledLayer {
                    pack: file.pack,
                    number: file.number,
                });
                MapLayer::Installed(index)
            } else {
                MapLayer::Local(
                    file.number
                        .as_deref()
                        .unwrap_or("0")
                        .parse()
                        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?,
                )
            };
            map.read_layer(&file.text, layer);
        }
        if map.installed.is_some() {
            player::load(&mut map, &eq_directory.join("maps"), zone)?;
        }
        Ok(Some(map))
    }

    /// The same numbered toolbar switch applies across all selected packs.
    /// Base files and extra layers are visible independently of the switches.
    #[must_use]
    pub fn layer_visible(&self, layer: MapLayer, switches: [bool; 3]) -> bool {
        let number = match layer {
            MapLayer::Local(number) => number,
            MapLayer::Installed(index) => {
                let Some(source) = self.installed.as_ref().and_then(|list| list.get(index)) else {
                    return false;
                };
                match source.number.as_deref() {
                    Some("1") => 1,
                    Some("2") => 2,
                    Some("3") => 3,
                    _ => return true,
                }
            }
        };
        match number {
            1 => switches[0],
            2 => switches[1],
            3 => switches[2],
            _ => true,
        }
    }

    /// Adds the lines and labels of one file's text; a line it cannot read
    /// is kept as it is ([`ZoneMap::kept`]).
    pub fn read(&mut self, text: &str, layer: u32) {
        self.read_layer(text, MapLayer::Local(layer));
    }

    fn read_layer(&mut self, text: &str, layer: MapLayer) {
        for line in text.lines() {
            if !self.read_line(line.trim(), layer)
                && !line.trim().is_empty()
                && let MapLayer::Local(layer) = layer
            {
                self.kept
                    .push((layer, line.trim_end_matches('\r').to_owned()));
            }
        }
    }

    /// Adds one line of a file: a map line or a label; false when it is
    /// neither.
    fn read_line(&mut self, line: &str, layer: MapLayer) -> bool {
        if let Some(rest) = line.strip_prefix('L') {
            let numbers: Vec<f32> = rest
                .split(',')
                .filter_map(|part| part.trim().parse().ok())
                .collect();
            if let [x1, y1, z1, x2, y2, z2, red, green, blue] = numbers[..] {
                self.lines.push(MapLine {
                    from: [x1, y1, z1],
                    to: [x2, y2, z2],
                    color: [channel(red), channel(green), channel(blue)],
                    layer,
                });
                return true;
            }
        } else if let Some(rest) = line.strip_prefix('P') {
            let mut parts: Vec<&str> = rest.splitn(8, ',').map(str::trim).collect();
            let (Some(text), 7) = (parts.pop(), parts.len()) else {
                return false;
            };
            let numbers: Option<Vec<f32>> = parts.iter().map(|part| part.parse().ok()).collect();
            let Some([x, y, z, red, green, blue, size]) =
                numbers.and_then(|numbers| <[f32; 7]>::try_from(numbers).ok())
            else {
                return false;
            };
            self.labels.push(MapLabel {
                at: [x, y, z],
                color: [channel(red), channel(green), channel(blue)],
                size: channel(size).min(3),
                text: text.replace('_', " "),
                layer,
            });
            return true;
        }
        false
    }

    /// The smallest and largest map x and y its lines and labels reach.
    #[must_use]
    pub fn bounds(&self) -> Option<([f32; 2], [f32; 2])> {
        let points = self
            .lines
            .iter()
            .flat_map(|line| [line.from, line.to])
            .chain(self.labels.iter().map(|label| label.at));
        points.fold(None, |bounds, [x, y, _]| {
            let ([min_x, min_y], [max_x, max_y]) = bounds.unwrap_or(([x, y], [x, y]));
            Some(([min_x.min(x), min_y.min(y)], [max_x.max(x), max_y.max(y)]))
        })
    }
}

impl ZoneMap {
    /// One layer's file as the original's Save Map writes it: that layer's
    /// lines, then its labels, each on its own line ending in CR LF (the
    /// file is written in text mode), after the file's other lines, which
    /// the original drops. Lines and labels keep the order this client
    /// holds them in; the original, which reads each to the head of its
    /// list, reverses a file's order at each load and save. A label's spaces are written as `_`
    /// and its words cut to 255 characters.
    #[must_use]
    pub fn layer_text(&self, layer: u32) -> String {
        use std::fmt::Write as _;
        let mut text = String::new();
        // The program drops these (0x532bcd writes only lines and labels);
        // this client keeps them, at the head of the file, where a map's
        // comments usually stand.
        for (_, line) in self.kept.iter().filter(|(kept, _)| *kept == layer) {
            let _ = write!(text, "{line}\r\n");
        }
        for line in self
            .lines
            .iter()
            .filter(|line| line.layer == MapLayer::Local(layer))
        {
            let ([x1, y1, z1], [x2, y2, z2], [red, green, blue]) = (line.from, line.to, line.color);
            let _ = write!(
                text,
                "L {x1:.4}, {y1:.4}, {z1:.4},  {x2:.4}, {y2:.4}, {z2:.4},  {red}, {green}, {blue}\r\n"
            );
        }
        for label in self
            .labels
            .iter()
            .filter(|label| label.layer == MapLayer::Local(layer))
        {
            let ([x, y, z], [red, green, blue], size) = (label.at, label.color, label.size);
            let words: String = label
                .text
                .chars()
                .take(255)
                .map(|letter| if letter == ' ' { '_' } else { letter })
                .collect();
            let _ = write!(
                text,
                "P {x:.4}, {y:.4}, {z:.4},  {red}, {green}, {blue},  {size},  {words}\r\n"
            );
        }
        text
    }

    /// In pack mode only the player files under maps/player/ are written.
    /// Otherwise writes layers 1 to 3 to `maps/<zone>_1.txt` to `maps/<zone>_3.txt`,
    /// replacing them, as the original's Save Map does; the base map
    /// (`<zone>.txt`) is never written, and neither is a layer whose file
    /// could not be read. The text is written a byte a character, as it was
    /// read, so the words of a label in another code page come back as they
    /// were. Every layer is tried even when one fails.
    ///
    /// # Errors
    ///
    /// The first layer that could not be written, or a zone name that could
    /// reach outside the folder.
    pub fn save(&self, eq_directory: &Path, zone: &str) -> std::io::Result<()> {
        let zone = crate::zone_name(zone)
            .map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidInput, error))?;
        let folder = eq_directory.join("maps");
        if self.installed.is_some() {
            return player::save(self, &folder, zone);
        }
        let mut first = Ok(());
        for layer in 1..=3u8 {
            if self.unreadable[usize::from(layer)] {
                continue;
            }
            let written = std::fs::create_dir_all(&folder).and_then(|()| {
                replace(
                    &folder.join(format!("{zone}_{layer}.txt")),
                    &self.layer_text(u32::from(layer)),
                )
            });
            if first.is_ok() {
                first = written;
            }
        }
        first
    }
}

/// Empty digits denote the base map. Normalize aliases before detecting
/// duplicates, without requiring a pack layer to fit a fixed-width integer.
fn layer_digits<'a>(path: &'a Path, zone: &str) -> Option<&'a str> {
    if !path.extension()?.to_str()?.eq_ignore_ascii_case("txt") {
        return None;
    }
    let stem = path.file_stem()?.to_str()?;
    if stem.eq_ignore_ascii_case(zone) {
        return Some("");
    }
    let (name, suffix) = stem.rsplit_once('_')?;
    let digits = suffix.trim_start_matches('0');
    (name.eq_ignore_ascii_case(zone)
        && !digits.is_empty()
        && digits.bytes().all(|byte| byte.is_ascii_digit()))
    .then_some(digits)
}

/// A file's bytes as text, a character each, as the program reads them
/// (Latin-1): every byte reads, and writes back as itself.
fn latin1(bytes: &[u8]) -> String {
    bytes.iter().copied().map(char::from).collect()
}

/// Text back to a byte a character; one past Latin-1, such as a label typed
/// in another script, is written as `?`.
fn latin1_bytes(text: &str) -> Vec<u8> {
    text.chars()
        .map(|letter| u8::try_from(u32::from(letter)).unwrap_or(b'?'))
        .collect()
}

/// Puts a new file in `file`'s place in one step. A crash or a full disk
/// leaves the old one as it was, and a hard link to that keeps its text.
fn replace(file: &Path, text: &str) -> std::io::Result<()> {
    use std::io::Write as _;
    let temp = file.with_extension(format!("{}.tmp", std::process::id()));
    let mut staged = std::fs::File::create_new(&temp)?;
    let result = staged
        .write_all(&latin1_bytes(text))
        .and_then(|()| staged.sync_all());
    drop(staged);
    let result = result.and_then(|()| std::fs::rename(&temp, file));
    if result.is_err() {
        let _ = std::fs::remove_file(&temp);
    }
    result
}

/// A colour channel or size written as a number.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // Clamped first.
fn channel(value: f32) -> u8 {
    value.clamp(0.0, 255.0).round() as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_and_labels_read_with_their_layers() {
        let mut map = ZoneMap::default();
        map.read(
            "L 1.5, -2.0, 0.0,  3.0, 4.0, 1.0,  64, 64, 64\n\
             P 10.0, 20.0, -1.0,  0, 0, 0,  3,  Example_(Spells)\n\
             L broken\n",
            0,
        );
        map.read("L 0, 0, 0, -5, 0, 0, 255, 0, 0\n", 2);
        assert_eq!(
            map.lines,
            [
                MapLine {
                    from: [1.5, -2.0, 0.0],
                    to: [3.0, 4.0, 1.0],
                    color: [64, 64, 64],
                    layer: MapLayer::Local(0),
                },
                MapLine {
                    from: [0.0, 0.0, 0.0],
                    to: [-5.0, 0.0, 0.0],
                    color: [255, 0, 0],
                    layer: MapLayer::Local(2),
                }
            ]
        );
        assert_eq!(map.labels.len(), 1);
        assert_eq!(map.labels[0].text, "Example (Spells)");
        assert_eq!(map.labels[0].size, 3);
        assert_eq!(map.bounds(), Some(([-5.0, -2.0], [10.0, 20.0])));
    }

    #[test]
    fn a_saved_layer_is_written_as_the_original_writes_it_and_reads_back() {
        let mut map = ZoneMap::default();
        map.read(
            "L 1.5, -2.0, 0.0,  3.0, 4.0, 1.0,  64, 64, 64\n\
             P 10.0, 20.0, -1.0,  0, 0, 0,  3,  Base_label\n",
            0,
        );
        map.read(
            "L 0, 0, 0, -5, 0, 0, 255, 0, 0\nP -1.25, 2, 3.33333, 240, 16, 8, 2, To the docks\n",
            1,
        );
        assert_eq!(
            map.layer_text(1),
            "L 0.0000, 0.0000, 0.0000,  -5.0000, 0.0000, 0.0000,  255, 0, 0\r\n\
             P -1.2500, 2.0000, 3.3333,  240, 16, 8,  2,  To_the_docks\r\n"
        );
        assert_eq!(map.layer_text(2), "");
        let mut again = ZoneMap::default();
        again.read(&map.layer_text(1), 1);
        assert_eq!(again.labels[0].text, "To the docks");
        assert_eq!(again.lines, map.lines[1..]);
        map.labels[1].text = "x".repeat(300);
        assert!(
            map.layer_text(1)
                .ends_with(&format!("  {}\r\n", "x".repeat(255)))
        );

        let folder =
            std::env::temp_dir().join(format!("eq-client-map-save-{}", std::process::id()));
        std::fs::create_dir_all(folder.join("maps")).unwrap();
        std::fs::write(folder.join("maps").join("inside.txt"), "base kept\n").unwrap();
        std::fs::write(folder.join("maps").join("inside_3.txt"), "replaced\n").unwrap();
        // A second name for that file, to see whether it is written over.
        std::fs::hard_link(folder.join("maps/inside_3.txt"), folder.join("old.txt")).unwrap();
        map.save(&folder, "inside").unwrap();
        assert_eq!(
            std::fs::read(folder.join("old.txt")).unwrap(),
            b"replaced\n"
        );
        assert_eq!(std::fs::read_dir(folder.join("maps")).unwrap().count(), 4);
        let read = |name: &str| std::fs::read_to_string(folder.join("maps").join(name)).unwrap();
        assert_eq!(read("inside.txt"), "base kept\n");
        assert_eq!(read("inside_1.txt"), map.layer_text(1));
        assert_eq!(read("inside_2.txt"), "");
        assert_eq!(read("inside_3.txt"), "");
        assert!(map.save(&folder, "../outside").is_err());
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn a_save_keeps_other_code_pages_unread_lines_and_unreadable_layers() {
        let folder =
            std::env::temp_dir().join(format!("eq-client-map-bytes-{}", std::process::id()));
        let maps = folder.join("maps");
        std::fs::create_dir_all(&maps).unwrap();
        // A Windows-1252 label, a line the reader can't take, and a layer
        // that is there but can't be read (here a folder).
        let mut first = b"; drawn by hand\r\n".to_vec();
        first.extend_from_slice(b"P 1.0000, 2.0000, 3.0000,  1, 2, 3,  2,  Caf\xe9\r\n");
        std::fs::write(maps.join("inside_1.txt"), &first).unwrap();
        std::fs::create_dir_all(maps.join("inside_2.txt")).unwrap();
        let mut map = ZoneMap::load(&folder, "inside").unwrap();
        assert_eq!(map.labels[0].text, "Caf\u{e9}");
        assert_eq!(map.kept, [(1, "; drawn by hand".to_owned())]);
        assert_eq!(map.unreadable, [false, false, true, false]);
        map.labels.push(MapLabel {
            at: [0.0; 3],
            color: [0; 3],
            size: 1,
            text: "\u{3042}".into(),
            layer: MapLayer::Local(3),
        });
        map.save(&folder, "inside").unwrap();
        assert_eq!(std::fs::read(maps.join("inside_1.txt")).unwrap(), first);
        assert!(maps.join("inside_2.txt").is_dir());
        assert!(
            std::fs::read(maps.join("inside_3.txt"))
                .unwrap()
                .ends_with(b",  1,  ?\r\n")
        );
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn a_comment_stays_at_the_head_when_a_label_is_added_first() {
        let mut map = ZoneMap::default();
        map.read(
            "# Made by hand\r\nL 1, 2, 3, 4, 5, 6, 7, 8, 9\r\nP 1, 2, 3, 4, 5, 6, 1, Old\r\n",
            1,
        );
        map.labels.insert(
            0,
            MapLabel {
                at: [0.0; 3],
                color: [0; 3],
                size: 1,
                text: "New one".into(),
                layer: MapLayer::Local(1),
            },
        );
        let text = map.layer_text(1);
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines[0], "# Made by hand");
        assert!(lines[1].starts_with("L "));
        assert!(lines[2].ends_with("New_one"));
        assert!(lines[3].ends_with("Old"));
    }

    #[test]
    fn sparse_layers_load_without_a_base_in_numeric_order_and_survive_a_save() {
        let root = std::env::temp_dir();
        let folder = (0..)
            .find_map(|number| {
                let path = root.join(format!("eq-sparse-map-{}-{number}", std::process::id()));
                match std::fs::create_dir(&path) {
                    Ok(()) => Some(path),
                    Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => None,
                    Err(error) => panic!("{error}"),
                }
            })
            .unwrap();
        let maps = folder.join("maps");
        std::fs::create_dir(&maps).unwrap();
        let extra = b"; preserve this comment\nP 1,2,3,4,5,6,2,Caf\xe9\nL 1,2,3,4,5,6,7,8,9\n";
        for name in [
            "lake_10.txt",
            "LAKE_4.TXT",
            "lake_256.txt",
            "lake_4294967295.txt",
        ] {
            std::fs::write(maps.join(name), extra).unwrap();
        }
        for name in [
            "lakes_6.txt",
            "lake_4.txt.bak",
            "lake_+9.txt",
            "lake_0.txt",
            "lake_4294967296.txt",
            "lake_2_4.txt",
            "lake_07.txt",
            "lake_7.txt",
        ] {
            std::fs::write(maps.join(name), "P 0,0,0,1,2,3,1,Decoy").unwrap();
        }
        std::fs::create_dir(maps.join("lake_5.txt")).unwrap();
        let mut map = ZoneMap::load(&folder, "lake").unwrap();
        let ids = |map: &ZoneMap| {
            map.labels
                .iter()
                .map(|label| match label.layer {
                    MapLayer::Local(n) => n,
                    MapLayer::Installed(_) => panic!("expected a conventional layer"),
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(ids(&map), [4, 10, 256, u32::MAX]);
        assert_eq!(map.lines.len(), 4);
        assert_eq!(map.labels[0].text, "Café");
        assert_eq!(map.kept.len(), 4);
        map.read("P 1,2,3,4,5,6,2,Mine", 2);
        map.save(&folder, "lake").unwrap();
        let again = ZoneMap::load(&folder, "lake").unwrap();
        assert_eq!(ids(&again), [2, 4, 10, 256, u32::MAX]);
        assert_eq!(again.labels[0].text, "Mine");
        for name in [
            "lake_10.txt",
            "LAKE_4.TXT",
            "lake_256.txt",
            "lake_4294967295.txt",
        ] {
            assert_eq!(std::fs::read(maps.join(name)).unwrap(), extra);
        }
        assert!(maps.join("lake_5.txt").is_dir());
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_zone_without_files_has_no_map_and_no_name_reaches_outside() {
        let folder = std::env::temp_dir().join(format!("eq-client-maps-{}", std::process::id()));
        std::fs::create_dir_all(folder.join("maps")).unwrap();
        // A decoy beside the maps folder, which only a name with a path in it
        // could reach.
        std::fs::write(
            folder.join("outside.txt"),
            "L 0, 0, 0, 1, 1, 1, 0, 0, 0
",
        )
        .unwrap();
        assert_eq!(ZoneMap::load(&folder, "nowhere"), None);
        assert_eq!(ZoneMap::load(&folder, "../outside"), None);
        std::fs::write(
            folder.join("maps").join("inside.txt"),
            "L 0, 0, 0, 1, 1, 1, 0, 0, 0
",
        )
        .unwrap();
        assert_eq!(
            ZoneMap::load(&folder, "inside").map(|map| map.lines.len()),
            Some(1)
        );
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
