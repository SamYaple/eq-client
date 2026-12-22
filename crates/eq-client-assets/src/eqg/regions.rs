//! Explicit EQG region volumes: liquids and zone lines, by the tags the
//! original's one region callback takes for classic and newer zones alike.

use std::collections::BTreeSet;

use glam::{Mat4, Vec3};
use libeq_eqg::zone;

use crate::LoadError;
use crate::regions::{
    BoundaryVolume, RegionKind, ZoneLine, ZoneRegions, titanium_kind, zone_line_tag,
};

pub(super) fn from_descriptor(
    descriptor: &zone::Zone<'_>,
    name: &str,
) -> Result<ZoneRegions, LoadError> {
    if descriptor.regions.is_empty() {
        return Ok(ZoneRegions::default());
    }
    let volumes = descriptor
        .regions
        .iter()
        .map(|region| {
            let tag = descriptor
                .string(region.name_offset)
                .map_err(|error| super::unreadable(name, &error))?;
            let (kind, route) = tagged(tag)
                .ok_or_else(|| super::unreadable(name, &"unsupported EQG zone line number"))?;
            let data = region.data.map(f32::from_bits);
            if !data.iter().all(|value| value.is_finite()) {
                return Err(super::unreadable(name, &"non-finite EQG region transform"));
            }
            let position = Vec3::new(data[0], data[1], data[2]);
            let scale = Vec3::new(data[6], data[7], data[8]);
            if scale.to_array().contains(&0.0) {
                return Err(super::unreadable(name, &"singular EQG region transform"));
            }
            let rotation = native_rotation([data[3], data[4], data[5]])
                .ok_or_else(|| super::unreadable(name, &"unrepresentable EQG region angles"))?;
            let columns = rotation.map(|axis| Vec3::from_array(super::render(axis.to_array())));
            let centre = Vec3::from_array(super::render(position.to_array()));
            let matrix = Mat4::from_cols(
                (columns[0] * scale.x).extend(0.0),
                (columns[1] * scale.y).extend(0.0),
                (columns[2] * scale.z).extend(0.0),
                centre.extend(1.0),
            );
            let inverse = matrix.inverse();
            if !inverse.is_finite() {
                return Err(super::unreadable(
                    name,
                    &"unrepresentable EQG region inverse",
                ));
            }
            let planes = std::array::from_fn(|index| {
                let row = inverse.row(index / 2);
                let side = if index % 2 == 0 { 1.0 } else { -1.0 };
                [row.x * side, row.y * side, row.z * side, 1.0 + row.w * side]
            });
            // The volume is the unit cube's image: each axis reaches as far as
            // the columns' parts along it add up to.
            let reach = columns[0].abs() * scale.x.abs()
                + columns[1].abs() * scale.y.abs()
                + columns[2].abs() * scale.z.abs();
            Ok(BoundaryVolume {
                planes,
                bounds: [(centre - reach).to_array(), (centre + reach).to_array()],
                kind,
                route,
            })
        })
        .collect::<Result<Vec<_>, LoadError>>()?;
    ZoneRegions::from_boundary_volumes(&volumes)
}

/// The numbers of the descriptor's zone lines, each as a server lists it.
pub(super) fn zone_line_numbers(
    descriptor: &zone::Zone<'_>,
    name: &str,
) -> Result<BTreeSet<u32>, LoadError> {
    let mut numbers = BTreeSet::new();
    for region in &descriptor.regions {
        let tag = descriptor
            .string(region.name_offset)
            .map_err(|error| super::unreadable(name, &error))?;
        if let Some((_, Some(ZoneLine::Reference(number)))) = tagged(tag) {
            numbers.insert(number);
        }
    }
    Ok(numbers)
}

/// What a volume's tag gives it. A tag the original's callback does not know
/// leaves the space dry and without a route, as it does for a classic region.
/// None for a zone line whose number no reference holds.
fn tagged(tag: &[u8]) -> Option<(RegionKind, Option<ZoneLine>)> {
    // Every prefix and number is ASCII, so a damaged letter matches none.
    let tag = String::from_utf8_lossy(tag);
    if tag.len() < 4 {
        return Some((RegionKind::DRY, None));
    }
    let route = match tag.strip_prefix("ATP") {
        Some(rest) => Some(atp_route(rest)?),
        None => zone_line_tag(&tag),
    };
    Some((titanium_kind(&tag, ""), route))
}

fn atp_route(rest: &str) -> Option<ZoneLine> {
    // eqgame.exe 0x435e84 skips four bytes, `ATP` and whatever follows it,
    // and 0x435e8e reads a number as C's `atoi`: leading digits, or zero.
    let rest = rest.get(1..)?;
    if rest.starts_with(['-', '+', ' ']) {
        return None;
    }
    let end = rest
        .find(|letter: char| !letter.is_ascii_digit())
        .unwrap_or(rest.len());
    let number: u32 = match &rest[..end] {
        "" => 0,
        digits => digits.parse().ok()?,
    };
    if number > 99_999 {
        return None;
    }
    // eqgame.exe 0x435e81 formats %05d followed by zeroes. Its 0x489d74
    // parser reads six characters; the 255 branch at 0x489e71 uses that index.
    Some(ZoneLine::Reference(number * 10))
}

fn native_rotation(angles: [f32; 3]) -> Option<[Vec3; 3]> {
    // EQGraphicsDX9.dll 0x1018d090/0x1018b190: position, signed scale,
    // rotation. 0x1019eac0 negates the second angle, without actor conversion.
    let (sin_heading, cos_heading) = native_sin_cos(angles[0])?;
    let (sin_pitch, cos_pitch) = native_sin_cos(-angles[1])?;
    let (sin_roll, cos_roll) = native_sin_cos(angles[2])?;
    Some([
        Vec3::new(cos_pitch * cos_heading, cos_pitch * sin_heading, -sin_pitch),
        Vec3::new(
            sin_roll * sin_pitch * cos_heading - cos_roll * sin_heading,
            sin_roll * sin_pitch * sin_heading + cos_roll * cos_heading,
            sin_roll * cos_pitch,
        ),
        Vec3::new(
            cos_roll * sin_pitch * cos_heading + sin_roll * sin_heading,
            cos_roll * sin_pitch * sin_heading - sin_roll * cos_heading,
            cos_roll * cos_pitch,
        ),
    ])
}

#[allow(clippy::cast_possible_truncation)] // Checked integer range; table entries are stored f32.
fn native_sin_cos(angle: f32) -> Option<(f32, f32)> {
    // EQGraphicsDX9.dll 0x10184500/0x10184520 truncate then mask with 511.
    // 0x101848a0 builds cosine and phase-shifts it for sine, fixing cardinals.
    // The step is the original f64 at 0x101ec4b0, not ideal TAU/512. This
    // follows the table choices without claiming x87 bit identity.
    if !(-2_147_483_648.0..2_147_483_648.0).contains(&f64::from(angle)) {
        return None;
    }
    let index = (angle.trunc() as i32) & 511;
    let cosine = |at| match at {
        0 => 1.0,
        128 | 384 => 0.0,
        256 => -1.0,
        _ => (f64::from(at) * f64::from_bits(0x3f89_21fb_5441_1744)).cos() as f32,
    };
    Some((cosine((index + 384) & 511), cosine(index)))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_region_table_spacing_keeps_the_stored_cosine_entry() {
        let (sine, _) = native_sin_cos(4.0).unwrap();
        assert_eq!(sine.to_bits(), 0x3d48_fb2f);
        assert_eq!(native_sin_cos(-508.9).unwrap().0.to_bits(), sine.to_bits());
        assert!(native_sin_cos(f32::MAX).is_none());
    }
    use crate::Archive;
    use std::path::PathBuf;

    #[test]
    #[ignore = "requires EQ_PROBE_INSTALL, a user-owned Titanium Bazaar EQG"]
    fn installed_bazaar_descriptor_keeps_four_ordered_atp_routes() {
        let directory = PathBuf::from(std::env::var_os("EQ_PROBE_INSTALL").unwrap());
        let mut archive = Archive::open(&directory.join("bazaar.eqg")).unwrap();
        let bytes = archive.get("bazaar.zon").unwrap().unwrap();
        let descriptor = zone::parse(&bytes).unwrap();
        assert_eq!(descriptor.version, 1);
        assert_eq!(descriptor.regions.len(), 4);
        let regions = from_descriptor(&descriptor, "bazaar").unwrap();
        assert_eq!(regions.boundary_region_count(), 4);
        assert_eq!(regions.liquid_region_count(), 0);
        for (index, region) in descriptor.regions.iter().enumerate() {
            let number = u32::try_from(index + 1).unwrap();
            let tag = descriptor.string(region.name_offset).unwrap();
            assert!(tag.starts_with(format!("ATP_{number:02}_").as_bytes()));
            let data = region.data.map(f32::from_bits);
            let centre = super::super::render([data[0], data[1], data[2]]);
            assert_eq!(
                regions.zone_line_at(centre),
                Some(ZoneLine::Reference(number * 10))
            );
        }
    }
}
