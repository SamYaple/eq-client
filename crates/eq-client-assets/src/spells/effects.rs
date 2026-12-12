//! The particles an installed Titanium client draws for spells, from its
//! `spellsnew.eff` (each spell effect's stages and their emitters) and
//! `spellsnew.edd` (each emitter's image and motion), with the images in its
//! `SpellEffects` folder. A spell names its effect in field 145 of
//! `spells_us.txt`.
//!
//! Origin and point selectors use Titanium's native dispatch rules. Model
//! coordinates come from the selected installed skeleton, never body-height
//! fractions. \[I\] Emitter simulation fields below still include approximations;
//! decoding an image or point does not establish all particle motion semantics.
use std::{io, path::Path, path::PathBuf};
use thiserror::Error;

/// One effect record: a 64-byte name, then three stages.
const EFFECT_RECORD: usize = 268;
/// A stage: its sound's number, then four slots.
const STAGE_WORDS: usize = 17;
/// Where an emitter file's records start, after "EDD\0" and its version.
const EMITTER_HEADER: usize = 8;
/// One emitter record: a 64-byte name, a 64-byte image name, then numbers.
const EMITTER_RECORD: usize = 416;
/// The most particles an emitter starts in a second that is taken as sane.
const MAX_RATE: f32 = 1_000.0;
/// The longest particle life, in seconds, that is taken as sane.
const MAX_LIFE: f32 = 30.0;

/// Why the effect files could not be read.
#[derive(Debug, Error)]
pub enum EffectsError {
    /// A file could not be read.
    #[error("could not read {path}: {source}")]
    Io {
        /// The file.
        path: PathBuf,
        /// Why.
        source: io::Error,
    },
    /// The emitter file does not start the way the checked one does.
    #[error("the emitter file does not start with an EDD header")]
    Header,
    /// An image name would leave the effects folder.
    #[error("invalid effect image name: {0}")]
    InvalidImage(String),
    /// An image could not be decoded.
    #[error("could not decode {path}: {source}")]
    Image {
        /// The file.
        path: PathBuf,
        /// Why.
        source: image::ImageError,
    },
}

mod placement;
pub use placement::{Origin, Placement};

/// One emitter an effect stage runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Slot {
    /// The emitter, by its number in the emitter file.
    pub emitter: u32,
    /// Signed minimum level from the authored row, without narrowing.
    pub from_level: i32,
    /// Where it sits.
    pub placement: Placement,
    /// Origin selector used by the installed spell-effect controller.
    pub origin: u32,
    /// Installed attachment or positional selector, before display conveniences.
    pub point: u32,
}

/// An ordinary three-stage effect definition. The separate special caller's
/// stage index is not interpreted as an extra file stage.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Effect {
    /// The record's name.
    pub name: String,
    /// On the caster during the cast.
    pub caster: Vec<Slot>,
    /// Middle stage of a received spell effect, after its initial duration.
    pub middle: Vec<Slot>,
    /// On the target as the spell lands.
    pub target: Vec<Slot>,
    /// The caster stage's sound, by its number in the installation's sound
    /// numbers file ([`crate::sounds::SoundNumbers`]); None for 0. Every
    /// non-zero stage number on the installation checked is one (10-19).
    pub caster_sound: Option<u32>,
    /// The target stage's sound, by its number as `caster_sound`'s.
    pub target_sound: Option<u32>,
}

impl Effect {
    /// The caster stage's slots a caster of `level` runs.
    pub fn caster_slots(&self, level: u16) -> impl Iterator<Item = &Slot> {
        self.caster
            .iter()
            .filter(move |slot| slot.from_level <= i32::from(level))
    }

    /// The target stage's slots a caster of `level` runs.
    pub fn target_slots(&self, level: u16) -> impl Iterator<Item = &Slot> {
        self.target
            .iter()
            .filter(move |slot| slot.from_level <= i32::from(level))
    }

    /// Every eligible row of an ordinary stage, preserving authored order.
    /// `level` is the caller's effective first-actor level, not a target level.
    /// An unsupported stage has no rows.
    pub fn stage_slots(&self, stage: usize, level: u8) -> impl Iterator<Item = &Slot> {
        // eqgame.exe 0x49b290..0x49b29e, 0x495d09..0x495d3c,
        // 0x495e6d..0x495e79.
        [&self.caster, &self.middle, &self.target]
            .get(stage)
            .copied()
            .into_iter()
            .flatten()
            .filter(move |slot| slot.from_level <= i32::from(level))
    }
}

/// How one emitter starts and moves its particles. Every number's meaning
/// is inferred; positions and motions are in world axes, with up third.
#[derive(Clone, Debug, PartialEq)]
pub struct Emitter {
    /// The record's name.
    pub name: String,
    /// Its image in the `SpellEffects` folder.
    pub image: String,
    /// Particles started a second.
    pub rate: f32,
    /// How long each particle lives, in seconds.
    pub life: f32,
    /// How far from the emitter a particle may start.
    pub spread: f32,
    /// A particle's start velocity.
    pub velocity: [f32; 3],
    /// What pulls on it as it lives.
    pub acceleration: [f32; 3],
    /// Its size.
    pub size: f32,
    /// Its colour at birth and at the end of its life.
    pub colors: [[u8; 3]; 2],
    /// The cells of the image when it is a square sheet, played over the
    /// particle's life; 1 for a single picture.
    pub cells: u32,
}

/// The installed client's spell effects and emitters, by number.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SpellEffects {
    effects: Vec<Effect>,
    emitters: Vec<Option<Emitter>>,
}

impl SpellEffects {
    /// Reads a Titanium installation's effect files.
    ///
    /// # Errors
    ///
    /// Fails if either file cannot be read or the emitter file's header is
    /// not the checked one's.
    pub fn read_titanium(eq_directory: &Path) -> Result<Self, EffectsError> {
        let read = |name: &str| {
            let path = eq_directory.join(name);
            std::fs::read(&path).map_err(|source| EffectsError::Io { path, source })
        };
        Self::parse(&read("spellsnew.eff")?, &read("spellsnew.edd")?)
    }

    /// Parses the two files' bytes. A short tail is ignored, and a record
    /// whose numbers are not sane is left out rather than guessed at.
    ///
    /// # Errors
    ///
    /// Fails if the emitter file's header is not the checked one's.
    pub fn parse(effects: &[u8], emitters: &[u8]) -> Result<Self, EffectsError> {
        if !emitters.starts_with(b"EDD\0") || emitters.len() < EMITTER_HEADER {
            return Err(EffectsError::Header);
        }
        Ok(Self {
            effects: effects
                .as_chunks::<EFFECT_RECORD>()
                .0
                .iter()
                .map(|record| parse_effect(record))
                .collect(),
            emitters: emitters[EMITTER_HEADER..]
                .as_chunks::<EMITTER_RECORD>()
                .0
                .iter()
                .map(|record| parse_emitter(record))
                .collect(),
        })
    }

    /// The effect a spell names; none for 0, which is the empty record.
    #[must_use]
    pub fn effect(&self, number: u32) -> Option<&Effect> {
        if number == 0 {
            return None;
        }
        self.effects.get(usize::try_from(number).ok()?)
    }

    /// Looks up the emitter referenced by an authored environment placement.
    /// Returns the emitter and its raw zone-mesh position (world Y, X, Z)
    /// for each well-formed row, without converting it to server-world axes.
    /// Invalid rows and missing definitions do not affect the other placements.
    #[must_use]
    pub fn environment_placements(&self, text: &str) -> Vec<(&Emitter, [f32; 3], f32)> {
        text.lines()
            .filter_map(|line| {
                let mut fields = line.trim().split('^');
                let _name = fields.next()?;
                let id: u32 = fields.next()?.parse().ok()?;
                let mut number = || fields.next()?.parse::<f32>().ok();
                let position = [number()?, number()?, number()?];
                let lifespan = number()?;
                if !position.iter().all(|v| v.is_finite())
                    || !lifespan.is_finite()
                    || lifespan <= 0.0
                {
                    return None;
                }
                Some((self.emitter(id)?, position, lifespan))
            })
            .collect()
    }

    /// An emitter by its number; none for 0, which is the empty record.
    #[must_use]
    pub fn emitter(&self, number: u32) -> Option<&Emitter> {
        if number == 0 {
            return None;
        }
        self.emitters.get(usize::try_from(number).ok()?)?.as_ref()
    }
}

/// Reads an effect image from the installation's `SpellEffects` folder.
///
/// # Errors
///
/// Rejects names that would leave the folder and unreadable or undecodable
/// images.
pub fn effect_image(eq_directory: &Path, name: &str) -> Result<image::RgbaImage, EffectsError> {
    ImageFamily::Spell.read(eq_directory, name)
}

/// The particle family requested by an emitter.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ImageFamily {
    /// Spell effects on their casters and targets.
    Spell,
    /// Emitters placed by the zone environment file.
    Environment,
    /// Emitters attached to actor or equipment models.
    Actor,
}

impl ImageFamily {
    /// Reads an image for this family. Environment emitters use the installed
    /// particle search order: spell, environment, then actor textures.
    ///
    /// # Errors
    ///
    /// Returns an error for unsafe names, missing files or undecodable textures.
    pub fn read(self, eq_directory: &Path, name: &str) -> Result<image::RgbaImage, EffectsError> {
        if !crate::ui::plain_name(name) || name.chars().all(|c| c == '.') {
            return Err(EffectsError::InvalidImage(name.to_owned()));
        }
        if self == Self::Environment {
            return particle_image(eq_directory, "SpellEffects", name)
                .or_else(|_| particle_image(eq_directory, "EnvEmitterEffects", name))
                .or_else(|_| particle_image(eq_directory, "ActorEffects", name));
        }
        let folder = match self {
            Self::Spell => "SpellEffects",
            Self::Environment => unreachable!("environment search handled above"),
            Self::Actor => "ActorEffects",
        };
        let path = eq_directory.join(folder).join(name);
        crate::dds::open_image(&path).map_err(|source| EffectsError::Image { path, source })
    }
}

/// The installed particle loader tries each directory until an image loads.
/// Match Windows filename case even when reading an installation elsewhere.
fn particle_image(
    eq_directory: &Path,
    folder: &str,
    name: &str,
) -> Result<image::RgbaImage, EffectsError> {
    let directory = eq_directory.join(folder);
    let path = directory.join(name);
    match crate::dds::open_image(&path) {
        Ok(image) => Ok(image),
        Err(source) => {
            if matches!(&source, image::ImageError::IoError(error) if error.kind() == io::ErrorKind::NotFound)
                && let Some(path) = std::fs::read_dir(&directory).ok().and_then(|entries| {
                    entries
                        .filter_map(Result::ok)
                        .filter(|entry| {
                            entry
                                .file_name()
                                .to_str()
                                .is_some_and(|file| file.eq_ignore_ascii_case(name))
                        })
                        .map(|entry| entry.path())
                        .min()
                })
            {
                return crate::dds::open_image(&path)
                    .map_err(|source| EffectsError::Image { path, source });
            }
            Err(EffectsError::Image { path, source })
        }
    }
}

/// A NUL-ended name in a fixed field; text past the NUL is an editor's
/// leftover.
fn name(field: &[u8]) -> String {
    let end = field.iter().position(|&b| b == 0).unwrap_or(field.len());
    String::from_utf8_lossy(&field[..end]).trim().to_owned()
}

fn word(record: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes([
        record[offset],
        record[offset + 1],
        record[offset + 2],
        record[offset + 3],
    ])
}

fn float(record: &[u8], offset: usize) -> f32 {
    f32::from_bits(word(record, offset))
}

fn parse_effect(record: &[u8]) -> Effect {
    let stage = |index: usize| -> Vec<Slot> {
        let start = 64 + index * STAGE_WORDS * 4;
        (0..4)
            .filter_map(|slot| {
                let at = start + 4 + slot * 16;
                let emitter = word(record, at);
                (i32::from_le_bytes(emitter.to_le_bytes()) > 0).then(|| Slot {
                    emitter,
                    from_level: i32::from_le_bytes(word(record, at + 4).to_le_bytes()),
                    placement: Placement::from_number(word(record, at + 12)),
                    origin: word(record, at + 8),
                    point: word(record, at + 12),
                })
            })
            .collect()
    };
    let sound = |index: usize| Some(word(record, 64 + index * STAGE_WORDS * 4)).filter(|n| *n != 0);
    Effect {
        name: name(&record[..64]),
        caster: stage(0),
        middle: stage(1),
        target: stage(2),
        caster_sound: sound(0),
        target_sound: sound(2),
    }
}

fn parse_emitter(record: &[u8]) -> Option<Emitter> {
    let image = name(&record[64..128]);
    let vector = |offset| {
        [
            float(record, offset),
            float(record, offset + 4),
            float(record, offset + 8),
        ]
    };
    let channel = |offset| u8::try_from(word(record, offset).min(255)).unwrap_or(u8::MAX);
    let color = |offset| [channel(offset), channel(offset + 4), channel(offset + 8)];
    let cells = word(record, 0x130);
    let emitter = Emitter {
        name: name(&record[..64]),
        image,
        rate: float(record, 0x88),
        life: float(record, 0x94),
        spread: float(record, 0xac),
        acceleration: vector(0xb8),
        size: float(record, 0xcc),
        colors: [color(0xd4), color(0xe0)],
        velocity: vector(0xec),
        cells: if matches!(cells, 4 | 16) { cells } else { 1 },
    };
    let sane = [emitter.rate, emitter.life, emitter.spread, emitter.size]
        .into_iter()
        .chain(emitter.velocity)
        .chain(emitter.acceleration)
        .all(f32::is_finite)
        && (0.0..=MAX_RATE).contains(&emitter.rate)
        && (0.0..=MAX_LIFE).contains(&emitter.life)
        && emitter.size >= 0.0
        && emitter.spread >= 0.0;
    (sane && !emitter.image.is_empty()).then_some(emitter)
}

/// An actor effect's emission settings from the installed EDD row.
#[derive(Clone, Copy, Debug, Default)]
pub struct ActorEmission {
    /// Particle count on the first active tick.
    pub initial: u16,
    /// Births in each successive batch.
    pub batch: u16,
    /// Ticks per second.
    pub ticks: f32,
    /// Additional start delay in seconds.
    pub delay: f32,
    /// Signed duration. Negative overrides the requested lifetime.
    pub duration: f32,
}

/// Actor effect definitions indexed by EQG particle rows.
pub struct ActorEffects(Vec<Option<(Emitter, ActorEmission)>>);

impl ActorEffects {
    /// Loads the installed actor emitter table used by item and actor appearance effects.
    ///
    /// # Errors
    /// Returns an error when the file cannot be read or its header is invalid.
    pub fn read(directory: &Path) -> Result<Self, EffectsError> {
        let path = directory.join("ActorEmittersNew.edd");
        let bytes = std::fs::read(&path).map_err(|source| EffectsError::Io { path, source })?;
        Self::parse(&bytes)
    }

    /// Reads actor emitter rows, retaining the original numeric indices.
    ///
    /// # Errors
    /// Returns an error when the EDD header is missing or incomplete.
    pub fn parse(bytes: &[u8]) -> Result<Self, EffectsError> {
        if !bytes.starts_with(b"EDD\0") || bytes.len() < EMITTER_HEADER {
            return Err(EffectsError::Header);
        }
        Ok(Self(
            bytes[EMITTER_HEADER..]
                .as_chunks::<EMITTER_RECORD>()
                .0
                .iter()
                .map(|row| {
                    let mut emitter = parse_emitter(row)?;
                    let life = float(row, 0x7c);
                    let delay = float(row, 0x8c);
                    let duration = float(row, 0x78);
                    if !life.is_finite() || !delay.is_finite() || !duration.is_finite() {
                        return None;
                    }
                    // The actor catalog supplies a separate particle lifetime, birth
                    // count and tick rate. Spell effect decoders keep their policy.
                    emitter.life = life.max(0.0);
                    let count = |field| u16::try_from(word(row, field)).unwrap_or(u16::MAX);
                    let emission = ActorEmission {
                        initial: count(0x80),
                        batch: count(0x84),
                        ticks: emitter.rate,
                        delay: delay.max(0.0),
                        duration,
                    };
                    Some((emitter, emission))
                })
                .collect(),
        ))
    }

    /// Returns the emitter and its birth schedule for a positive authored row.
    pub fn get(&self, index: u32) -> Option<&(Emitter, ActorEmission)> {
        if index == 0 {
            return None;
        }
        self.0.get(usize::try_from(index).ok()?)?.as_ref()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn put(record: &mut [u8], offset: usize, value: u32) {
        record[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }

    fn put_float(record: &mut [u8], offset: usize, value: f32) {
        put(record, offset, value.to_bits());
    }

    fn put_name(record: &mut [u8], offset: usize, text: &str) {
        record[offset..offset + text.len()].copy_from_slice(text.as_bytes());
    }

    /// A synthetic effect file: the empty record, then one whose caster
    /// stage has a level-0 slot on the left hand and a level-24 slot on the
    /// right, and whose target stage has one slot on the chest.
    fn effect_file() -> Vec<u8> {
        let mut bytes = vec![0; EFFECT_RECORD * 2 + 30];
        let record = &mut bytes[EFFECT_RECORD..EFFECT_RECORD * 2];
        put_name(record, 0, "Test effect\0leftover");
        let stage = |index: usize, slot: usize| 64 + index * STAGE_WORDS * 4 + 4 + slot * 16;
        put(record, stage(0, 0), 1);
        put(record, stage(0, 0) + 8, 1);
        put(record, stage(0, 0) + 12, 4);
        put(record, stage(0, 1), 1);
        put(record, stage(0, 1) + 4, 24);
        put(record, stage(0, 1) + 12, 5);
        put(record, stage(1, 0), 2);
        put(record, stage(2, 0), 2);
        put(record, stage(2, 0) + 12, 2);
        // The stages' sounds: the caster's and the target's, none between.
        put(record, stage(0, 0) - 4, 104);
        put(record, stage(2, 0) - 4, 137);
        bytes
    }

    #[test]
    fn environmental_placements_select_the_authored_definition_and_finite_point() {
        let definitions = SpellEffects::parse(&[], &emitter_file()).unwrap();
        let rows = definitions.environment_placements(
            "Name^EmitterDefIdx^X^Y^Z^Lifespan\nsmoke^1^-3^4^12^1500\nvoid^0^1^2^3^1\nbad^1^NaN^2^3^1"
        );
        assert_eq!(
            rows,
            [(definitions.emitter(1).unwrap(), [-3., 4., 12.], 1500.)]
        );
    }

    fn emitter_file() -> Vec<u8> {
        let mut bytes = b"EDD\x00110\x00".to_vec();
        bytes.resize(EMITTER_HEADER + EMITTER_RECORD * 3, 0);
        let mut emitter = |index: usize, image: &str, rate: f32| {
            let start = EMITTER_HEADER + index * EMITTER_RECORD;
            let record = &mut bytes[start..start + EMITTER_RECORD];
            put_name(record, 0, "Test emitter");
            put_name(record, 64, image);
            put_float(record, 0x88, rate);
            put_float(record, 0x94, 0.5);
            put_float(record, 0xc0, -3.0);
            put_float(record, 0xcc, 1.5);
            for (offset, value) in [(0xd4, 255), (0xd8, 300), (0xdc, 63), (0xe0, 1)] {
                put(record, offset, value);
            }
            put_float(record, 0xf4, 6.5);
            put(record, 0x130, 16);
        };
        emitter(1, "sparkle.tga", 40.0);
        emitter(2, "broken.tga", f32::NAN);
        bytes
    }

    #[test]
    fn an_effect_keeps_its_caster_and_target_stages_and_skips_empty_slots() {
        let effects = SpellEffects::parse(&effect_file(), &emitter_file()).expect("parsed");
        assert_eq!(effects.effect(0), None);
        assert_eq!(effects.effect(2), None);
        let effect = effects.effect(1).expect("effect 1");
        assert_eq!(effect.name, "Test effect");
        assert_eq!(effect.middle.first().unwrap().emitter, 2);
        assert_eq!(
            effect.caster,
            [
                Slot {
                    emitter: 1,
                    from_level: 0,
                    placement: Placement::LeftHand,
                    origin: 1,
                    point: 4,
                },
                Slot {
                    emitter: 1,
                    from_level: 24,
                    placement: Placement::RightHand,
                    origin: 0,
                    point: 5,
                },
            ]
        );
        assert_eq!(effect.target.len(), 1);
        assert_eq!(effect.target[0].placement, Placement::Chest);
        assert_eq!(effect.caster_sound, Some(104));
        assert_eq!(effect.target_sound, Some(137));
    }

    #[test]
    fn a_slot_runs_from_its_level() {
        let effects = SpellEffects::parse(&effect_file(), &emitter_file()).expect("parsed");
        let effect = effects.effect(1).expect("effect 1");
        assert_eq!(effect.caster_slots(23).count(), 1);
        assert_eq!(effect.caster_slots(24).count(), 2);
        assert_eq!(effect.target_slots(1).count(), 1);
    }

    #[test]
    fn every_eligible_signed_level_row_runs_in_authored_order_at_equality() {
        let mut bytes = vec![0; EFFECT_RECORD * 2];
        let record = &mut bytes[EFFECT_RECORD..];
        for stage in 0..3 {
            for (row, gate) in [24_i32, -1, 24, 25].into_iter().enumerate() {
                let at = 68 + stage * 68 + row * 16;
                put(record, at, u32::try_from(row + 1).unwrap());
                put(record, at + 4, u32::from_le_bytes(gate.to_le_bytes()));
            }
        }
        let effects = SpellEffects::parse(&bytes, &emitter_file()).unwrap();
        let effect = effects.effect(1).unwrap();
        for stage in 0..3 {
            let ids = |level| {
                effect
                    .stage_slots(stage, level)
                    .map(|slot| slot.emitter)
                    .collect::<Vec<_>>()
            };
            assert_eq!(ids(23), [2]);
            assert_eq!(ids(24), [1, 2, 3]);
            assert_eq!(ids(25), [1, 2, 3, 4]);
        }
        assert_eq!(effect.stage_slots(3, 255).count(), 0);
        assert_eq!(effect.stage_slots(usize::MAX, 255).count(), 0);
    }

    #[test]
    fn row_words_preserve_signed_width_and_only_positive_emitter_ids() {
        let mut bytes = vec![0; EFFECT_RECORD * 2];
        let record = &mut bytes[EFFECT_RECORD..];
        for (row, emitter, gate) in [
            (0, 1, i32::MIN),
            (1, 2, 65536),
            (2, u32::MAX, -1),
            (3, 0x8000_0000, 0),
        ] {
            let at = 68 + row * 16;
            put(record, at, emitter);
            put(record, at + 4, u32::from_le_bytes(gate.to_le_bytes()));
        }
        let effects = SpellEffects::parse(&bytes, &emitter_file()).unwrap();
        let effect = effects.effect(1).unwrap();
        assert_eq!(effect.caster.len(), 2);
        assert_eq!(effect.caster[0].from_level, i32::MIN);
        assert_eq!(effect.caster[1].from_level, 65536);
        assert_eq!(
            effect
                .stage_slots(0, 255)
                .map(|slot| slot.emitter)
                .collect::<Vec<_>>(),
            [1]
        );
    }

    #[test]
    fn an_emitter_reads_its_numbers_and_an_insane_one_is_left_out() {
        let effects = SpellEffects::parse(&effect_file(), &emitter_file()).expect("parsed");
        let emitter = effects.emitter(1).expect("emitter 1");
        assert_eq!(emitter.image, "sparkle.tga");
        assert!((emitter.rate - 40.0).abs() < f32::EPSILON);
        assert_eq!(emitter.acceleration, [0.0, 0.0, -3.0]);
        assert_eq!(emitter.velocity, [0.0, 0.0, 6.5]);
        assert_eq!(emitter.colors, [[255, 255, 63], [1, 0, 0]]);
        assert_eq!(emitter.cells, 16);
        assert_eq!(effects.emitter(2), None);
        assert_eq!(effects.emitter(0), None);
        assert_eq!(effects.emitter(9), None);
    }

    #[test]
    fn an_emitter_file_without_its_header_is_refused() {
        assert!(matches!(
            SpellEffects::parse(&effect_file(), b"XYZ\0"),
            Err(EffectsError::Header)
        ));
    }

    #[test]
    fn an_image_name_cannot_leave_the_effects_folder() {
        for bad in ["../x.tga", "a\\b.tga", "..", ""] {
            assert!(matches!(
                effect_image(Path::new("."), bad),
                Err(EffectsError::InvalidImage(_))
            ));
        }
    }

    #[test]
    fn a_tga_image_reads_by_its_extension() {
        let install = std::env::temp_dir().join(format!("eq-spell-effects-{}", std::process::id()));
        std::fs::create_dir_all(install.join("SpellEffects")).unwrap();
        image::RgbaImage::from_pixel(8, 4, image::Rgba([9, 8, 7, 255]))
            .save(install.join("SpellEffects/spark.tga"))
            .unwrap();
        let read = effect_image(&install, "spark.tga");
        std::fs::remove_dir_all(&install).unwrap();
        let pixels = read.expect("the tga reads");
        assert_eq!(pixels.dimensions(), (8, 4));
        assert_eq!(pixels.get_pixel(0, 0).0, [9, 8, 7, 255]);
    }
}

#[cfg(test)]
mod image_tests;
