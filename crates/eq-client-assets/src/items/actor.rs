//! Authored effects for EQG model attachments.
use std::{
    fs::File,
    io,
    path::{Path, PathBuf},
};

use glam::Vec3;
use libeq::pfs::PfsReader;

use crate::{
    LoadError,
    spells::effects::{ActorEffects, ActorEmission, Emitter},
};

use super::{ItemModel, model_key};

const ARCHIVES: [&str; 3] = ["omensequip.eqg", "donequip.eqg", "dodequip.eqg"];
const HEADER: usize = 12;
const POINT: usize = 164;
const MAX_ROWS: usize = 256;

/// A particle definition and the attachment point in the item's render frame.
#[derive(Clone, Debug)]
pub struct ItemEmitter {
    /// Emission origin in the same axes and units as the item's geometry.
    pub offset: [f32; 3],
    /// Model bone carrying the point, or the origin of a rigid model.
    pub bone: Option<usize>,
    /// Authored definition from `ActorEmittersNew.edd`.
    pub emitter: Emitter,
    /// Authored burst counts, tick rate and delay.
    pub emission: ActorEmission,
    /// Whether emission runs continuously or starts from a drawn animation.
    pub timing: ActorTiming,
    /// Whether the emission point is projected to terrain.
    pub floor: bool,
}

/// An installed actor effect's PTCL activation.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum ActorTiming {
    /// Starts with the model and persists while its owner is drawn.
    #[default]
    Continuous,
    /// Starts once when a corresponding clip starts or loops.
    Animation {
        /// Classic display clip with the same semantic animation.
        clip: &'static str,
        /// Delay after the issued pose begins, in seconds.
        delay: f32,
        /// Requested time for new births, in seconds.
        duration: f32,
    },
}

/// The installed global EQG equipment archives with optional actor effects.
/// The classic item loader retains precedence when both formats name a model.
pub struct ActorItems {
    archives: Vec<(PathBuf, PfsReader<File>)>,
    effects: Option<ActorEffects>,
}

impl ActorItems {
    /// Opens installed EQG equipment and its optional actor effect catalog.
    /// Without the catalog, items still draw without particle effects.
    ///
    /// # Errors
    /// Returns an error if a present catalog or archive cannot be read.
    pub fn open(directory: &Path) -> Result<Option<Self>, LoadError> {
        let catalog = directory.join("ActorEmittersNew.edd");
        let effects = match std::fs::read(&catalog) {
            Ok(bytes) => {
                Some(
                    ActorEffects::parse(&bytes).map_err(|error| LoadError::Unreadable {
                        zone: "actor equipment emitters".into(),
                        message: error.to_string(),
                    })?,
                )
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => None,
            Err(source) => {
                return Err(LoadError::OpenArchive {
                    path: catalog,
                    source,
                });
            }
        };
        let mut archives = Vec::new();
        for name in ARCHIVES {
            let path = directory.join(name);
            match File::open(&path) {
                Ok(file) => archives.push((path, PfsReader::open(file)?)),
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(source) => return Err(LoadError::OpenArchive { path, source }),
            }
        }
        Ok((!archives.is_empty()).then_some(Self { archives, effects }))
    }

    /// Loads an EQG equipment model. Only matching point and particle data
    /// from that same archive can add emitters to its geometry.
    ///
    /// # Errors
    /// Returns an error on archive, model geometry or texture decoding failure.
    pub fn model(&mut self, name: &str) -> Result<Option<ItemModel>, LoadError> {
        let key = model_key(name);
        let Some(number) = key.strip_prefix("IT") else {
            return Ok(None);
        };
        if number.is_empty() || !number.bytes().all(|b| b.is_ascii_digit()) {
            return Ok(None);
        }
        let stem = key.to_ascii_lowercase();
        for (path, archive) in &mut self.archives {
            let (primitives, textures, rig) =
                if let Some((primitives, textures)) = crate::eqg::rigid_item(archive, &stem)? {
                    (primitives, textures, None)
                } else if let Some(asset) =
                    crate::characters::load_eqg_item(archive, path.clone(), &stem)?
                {
                    (
                        asset.primitives.clone(),
                        asset.textures.clone(),
                        Some(Box::new(asset)),
                    )
                } else {
                    continue;
                };
            let bones = rig
                .as_deref()
                .map_or(&[][..], crate::characters::CharacterAsset::eqg_bones);
            let actor_emitters = if let Some(effects) = &self.effects
                && let Some(particles) = archive.get(&format!("{stem}.prt"))?
                && let Some(points) = archive.get(&format!("{stem}.pts"))?
            {
                attachments(&particles, &points, effects, bones)
            } else {
                Vec::new()
            };
            return Ok(Some(ItemModel {
                name: key,
                flat: super::flat(&primitives),
                primitives,
                textures,
                actor_emitters,
                rig,
            }));
        }
        Ok(None)
    }
}

fn word(bytes: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes(std::array::from_fn(|i| bytes[offset + i]))
}

fn records(bytes: &[u8], magic: [u8; 4], stride: usize) -> Option<impl Iterator<Item = &[u8]>> {
    if bytes.len() < HEADER || !bytes.starts_with(&magic) {
        return None;
    }
    let count = usize::try_from(word(bytes, 4)).ok()?;
    if count > MAX_ROWS || HEADER + count * stride != bytes.len() {
        return None;
    }
    Some(bytes[HEADER..].chunks_exact(stride))
}

fn c_string(bytes: &[u8]) -> Option<&str> {
    let end = bytes.iter().position(|byte| *byte == 0)?;
    std::str::from_utf8(&bytes[..end]).ok()
}

fn point<'a>(record: &'a [u8], bones: &[String]) -> Option<(&'a str, Option<usize>, [f32; 3])> {
    let name = c_string(&record[..64])?;
    let target = c_string(&record[64..128])?;
    let bone = if target.eq_ignore_ascii_case("ATTACH_TO_ORIGIN") {
        None
    } else {
        Some(
            bones
                .iter()
                .position(|bone| bone.eq_ignore_ascii_case(target))?,
        )
    };
    let xyz = std::array::from_fn(|axis| f32::from_bits(word(record, 128 + axis * 4)));
    xyz.iter().all(|axis| axis.is_finite()).then(|| {
        let position = eq_client_axes::from_wld(Vec3::from_array(xyz));
        (name, bone, position.to_array())
    })
}

fn attachments(
    particles: &[u8],
    points: &[u8],
    effects: &ActorEffects,
    bones: &[String],
) -> Vec<ItemEmitter> {
    if particles.len() < HEADER || points.len() < HEADER || word(points, 8) != 1 {
        return Vec::new();
    }
    let layout = match word(particles, 8) {
        3 => 100,
        4 => 104,
        5 => 108,
        _ => return Vec::new(),
    };
    let (Some(particles), Some(points)) = (
        records(particles, *b"PTCL", layout),
        records(points, *b"EQPT", POINT),
    ) else {
        return Vec::new();
    };
    let points: Vec<_> = points.filter_map(|record| point(record, bones)).collect();
    particles
        .filter_map(|row| {
            // Fields +4c/+50 and non-default variants need an authoritative
            // owner-side selection rule. Do not run them as generic effects.
            if row[76..84] != [0; 8] || word(row, 96) != u32::MAX {
                return None;
            }
            let point = c_string(&row[4..68])?;
            let mut candidates = points
                .iter()
                .filter(|(name, _, _)| name.eq_ignore_ascii_case(point));
            let &(_, bone, offset) = candidates.next()?;
            if candidates.next().is_some() {
                return None;
            }
            let (emitter, emission) = effects.get(word(row, 0))?;
            Some(ItemEmitter {
                offset,
                bone,
                emitter: emitter.clone(),
                emission: *emission,
                timing: timing(row)?,
                floor: word(row, 92) != 0,
            })
        })
        .collect()
}

fn timing(row: &[u8]) -> Option<ActorTiming> {
    match word(row, 68) {
        0 => Some(ActorTiming::Continuous),
        1 => Some(ActorTiming::Animation {
            clip: classic_clip(word(row, 72))?,
            delay: milliseconds(word(row, 84))?,
            duration: milliseconds(word(row, 88))?,
        }),
        _ => None,
    }
}

// Short EQG names appear in the installed Titanium animation table. PTCL
// indexes its reverse 8-byte order, independently of the wire action table.
pub(crate) fn classic_clip(index: u32) -> Option<&'static str> {
    Some(match index {
        1 => "C05",      // SLPR
        2 => "C06",      // BLPR
        3 | 13 => "C02", // STPR, PATK
        7 => "C03",      // SL2H
        8 | 9 => "C04",  // BL2H, ST2H
        12 => "C07",     // BASH
        16 => "C01",     // KICK
        17 => "C11",     // RKCK
        23 => "C08",     // MHA1
        25 => "L01",     // WALK
        27 => "L02",     // NRUN
        31 => "P01",     // STND
        32 => "O01",     // IDLE
        44 => "L03",     // JMPA
        45 => "L04",     // JMPU
        46 => "L06",     // CWLK
        47 => "L07",     // CLMB
        48 => "L09",     // TWTR
        49 => "P06",     // SWIM
        54 => "T04",     // GCST
        55 => "T05",     // DCST
        56 => "T06",     // MCST
        64 => "D01",     // FLCH
        65 => "D02",     // MSHT
        67 => "D05",     // CRMP
        72 => "L05",     // FALL
        73 => "C09",     // NBOW
        _ => return None,
    })
}

#[allow(clippy::cast_precision_loss, reason = "bounded to ten minutes")]
fn milliseconds(value: u32) -> Option<f32> {
    (value <= 600_000).then(|| value as f32 / 1000.0)
}

pub(crate) fn model_emitters(
    directory: &Path,
    archive: &mut PfsReader<File>,
    stem: &str,
    bones: &[String],
) -> Result<Vec<ItemEmitter>, LoadError> {
    let (Some(rows), Some(points)) = (
        archive.get(&format!("{stem}.prt"))?,
        archive.get(&format!("{stem}.pts"))?,
    ) else {
        return Ok(Vec::new());
    };
    let path = directory.join("ActorEmittersNew.edd");
    let bytes = std::fs::read(&path).map_err(|source| LoadError::OpenArchive { path, source })?;
    let effects = ActorEffects::parse(&bytes).map_err(|error| LoadError::Unreadable {
        zone: "actor model emitters".into(),
        message: error.to_string(),
    })?;
    Ok(attachments(&rows, &points, &effects, bones))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::spells::effects::ImageFamily;

    fn put(row: &mut [u8], offset: usize, value: u32) {
        row[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }

    fn file(header: [u8; 4], layout: u32, stride: usize) -> Vec<u8> {
        let mut bytes = vec![0; HEADER + stride];
        bytes[..4].copy_from_slice(&header);
        put(&mut bytes, 4, 1);
        put(&mut bytes, 8, layout);
        bytes
    }

    fn catalog() -> ActorEffects {
        let mut edd = b"EDD\x00110\0".to_vec();
        edd.resize(8 + 2 * 416, 0);
        edd[8 + 416 + 64..8 + 416 + 72].copy_from_slice(b"test.tga");
        ActorEffects::parse(&edd).unwrap()
    }

    #[test]
    fn a_rigid_actor_attachment_resolves_the_authored_point_and_index() {
        let mut prt = file(*b"PTCL", 4, 104);
        let mut pts = file(*b"EQPT", 1, POINT);
        let row = &mut prt[HEADER..];
        put(row, 0, 1);
        row[4..7].copy_from_slice(b"GEM");
        put(row, 96, u32::MAX);
        let point = &mut pts[HEADER..];
        point[..3].copy_from_slice(b"gem");
        point[64..80].copy_from_slice(b"ATTACH_TO_ORIGIN");
        let position = [1.0_f32, 2.0, 3.0];
        for (axis, value) in position.into_iter().enumerate() {
            put(point, 128 + axis * 4, value.to_bits());
        }
        let effects = catalog();
        let emitters = attachments(&prt, &pts, &effects, &[]);
        assert_eq!(emitters.len(), 1);
        assert_eq!(emitters[0].emitter.image, "test.tga");
        assert_eq!(
            emitters[0].offset.map(f32::to_bits),
            eq_client_axes::from_wld(Vec3::from_array(position))
                .to_array()
                .map(f32::to_bits)
        );

        let mut triggered = prt.clone();
        put(&mut triggered, HEADER + 68, 1);
        put(&mut triggered, HEADER + 72, 54);
        put(&mut triggered, HEADER + 84, 500);
        put(&mut triggered, HEADER + 88, 1000);
        assert_eq!(
            attachments(&triggered, &pts, &effects, &[])[0].timing,
            ActorTiming::Animation {
                clip: "T04",
                delay: 0.5,
                duration: 1.0,
            }
        );
        let mut variant = prt.clone();
        put(&mut variant, HEADER + 96, 3);
        assert_eq!(attachments(&variant, &pts, &effects, &[]).len(), 0);
        let mut skeletal = pts.clone();
        skeletal[HEADER + 64..HEADER + 80].fill(0);
        skeletal[HEADER + 64..HEADER + 68].copy_from_slice(b"BONE");
        assert_eq!(attachments(&prt, &skeletal, &effects, &[]).len(), 0);
        assert_eq!(
            attachments(&prt, &skeletal, &effects, &["BONE".into()])[0].bone,
            Some(0)
        );
        assert_eq!(
            attachments(&prt[..prt.len() - 1], &pts, &effects, &[]).len(),
            0
        );
    }

    #[test]
    #[ignore = "requires EQ_PROBE_INSTALL, a user-owned Titanium client installation"]
    fn installed_rigid_held_gear_has_geometry_emitters_and_actor_textures() {
        let directory = std::path::PathBuf::from(std::env::var_os("EQ_PROBE_INSTALL").unwrap());
        let mut items = ActorItems::open(&directory).unwrap().unwrap();
        for key in ["IT10735", "IT10749", "IT10806"] {
            let item = items.model(key).unwrap().unwrap();
            assert!(!item.primitives.iter().all(|part| part.positions.is_empty()));
            assert!(
                item.actor_emitters
                    .iter()
                    .any(|emitter| emitter.emitter.rate > 0.0)
            );
            for emitter in &item.actor_emitters {
                assert!(
                    ImageFamily::Actor
                        .read(&directory, &emitter.emitter.image)
                        .is_ok()
                );
            }
        }
        let skeletal = items.model("IT10750").unwrap().unwrap();
        let rig = skeletal.rig.unwrap();
        assert_eq!(rig.bone_count(), 9);
        assert!(rig.clip_seconds("T04").unwrap() > 0.0);
        assert!(skeletal.actor_emitters.iter().any(|row| row.bone.is_some()));
        assert!(
            skeletal
                .actor_emitters
                .iter()
                .any(|row| { matches!(row.timing, ActorTiming::Animation { clip: "T04", .. }) })
        );
    }
}
