//! The light baked into an EQG zone: one colour for each vertex of its ground
//! and, for each placed model, one for each of the model's.
//!
//! A descriptor in the archive names a list for each placement and the ground
//! has one of its own name (`.lit`); a descriptor beside the archive holds
//! each list in the placement's own record, the ground's in the first
//! (`EQGraphicsDX9.dll` 0x10052720, 0x10052ba0, 0x10053620). A list of another
//! length than its mesh is dropped, as the original drops it.
use super::{Archive, LoadError};
use libeq_eqg::zone::{Placement, Zone};

/// Reads the lists of one zone.
pub(super) struct Baked<'a, 'b> {
    descriptor: &'a Zone<'b>,
}

/// A mesh's colours, each red, green, blue and alpha, as
/// [`crate::ZonePrimitive::light`] holds them.
pub(super) type Colours = Vec<[u8; 4]>;

impl<'a, 'b> Baked<'a, 'b> {
    pub(super) const fn new(descriptor: &'a Zone<'b>) -> Self {
        Self { descriptor }
    }

    /// The ground's list, by its mesh's name with or without `.ter`.
    pub(super) fn ground(
        &self,
        archive: &mut Archive,
        name: &str,
        vertices: usize,
    ) -> Result<Option<Colours>, LoadError> {
        if self.descriptor.version == 2 {
            let ground = self.descriptor.placements.first();
            return Ok(ground.and_then(|ground| own(ground, vertices)));
        }
        listed(archive, name.strip_suffix(".ter").unwrap_or(name), vertices)
    }

    /// A placement's list.
    pub(super) fn placed(
        &self,
        archive: &mut Archive,
        placement: &Placement<'_>,
        vertices: usize,
    ) -> Result<Option<Colours>, LoadError> {
        if self.descriptor.version == 2 {
            return Ok(own(placement, vertices));
        }
        let Ok(name) = self.descriptor.string(placement.name_offset) else {
            return Ok(None);
        };
        listed(archive, &String::from_utf8_lossy(name), vertices)
    }
}

/// The list in a placement's own record.
fn own(placement: &Placement<'_>, vertices: usize) -> Option<Colours> {
    let words = placement.extension_data.as_chunks::<4>().0;
    (words.len() == vertices && vertices > 0).then(|| words.iter().copied().map(colour).collect())
}

/// The list of this name in the archive.
fn listed(
    archive: &mut Archive,
    name: &str,
    vertices: usize,
) -> Result<Option<Colours>, LoadError> {
    let bytes = archive.get(&format!("{}.lit", name.to_ascii_lowercase()))?;
    Ok(bytes.and_then(|bytes| {
        let (count, words) = bytes.strip_prefix(b"EQGP")?.split_first_chunk::<4>()?;
        let words = words.as_chunks::<4>().0;
        let fits = usize::try_from(u32::from_le_bytes(*count)) == Ok(vertices);
        (fits && vertices > 0 && words.len() >= vertices)
            .then(|| words[..vertices].iter().copied().map(colour).collect())
    }))
}

/// A stored colour word's bytes in the order red, green, blue, alpha.
const fn colour([blue, green, red, alpha]: [u8; 4]) -> [u8; 4] {
    [red, green, blue, alpha]
}
