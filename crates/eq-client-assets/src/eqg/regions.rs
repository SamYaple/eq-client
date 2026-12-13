//! Explicit EQGZ1 ATP boundary volumes. Other region effects remain unsupported.

use glam::{Mat4, Vec3};
use libeq_eqg::zone;

use crate::LoadError;
use crate::regions::{BoundaryVolume, ZoneLine, ZoneRegions};

pub(super) fn from_descriptor(
    descriptor: &zone::Zone<'_>,
    name: &str,
) -> Result<ZoneRegions, LoadError> {
    if descriptor.regions.is_empty() {
        return Ok(ZoneRegions::default());
    }
    if descriptor.version != 1 {
        return Err(super::unreadable(
            name,
            &"EQGZ2 region interpretation is unsupported",
        ));
    }
    let volumes = descriptor
        .regions
        .iter()
        .map(|region| {
            let tag = descriptor
                .string(region.name_offset)
                .map_err(|error| super::unreadable(name, &error))?;
            let route = atp_route(tag)
                .ok_or_else(|| super::unreadable(name, &"unsupported EQGZ1 region tag"))?;
            let data = region.data.map(f32::from_bits);
            if !data.iter().all(|value| value.is_finite()) {
                return Err(super::unreadable(
                    name,
                    &"non-finite EQGZ1 region transform",
                ));
            }
            let position = Vec3::new(data[0], data[1], data[2]);
            let scale = Vec3::new(data[6], data[7], data[8]);
            if scale.to_array().contains(&0.0) {
                return Err(super::unreadable(name, &"singular EQGZ1 region transform"));
            }
            let rotation = native_rotation([data[3], data[4], data[5]])
                .ok_or_else(|| super::unreadable(name, &"unrepresentable EQGZ1 region angles"))?;
            let columns = rotation.map(|axis| Vec3::from_array(super::render(axis.to_array())));
            let matrix = Mat4::from_cols(
                (columns[0] * scale.x).extend(0.0),
                (columns[1] * scale.y).extend(0.0),
                (columns[2] * scale.z).extend(0.0),
                Vec3::from_array(super::render(position.to_array())).extend(1.0),
            );
            let inverse = matrix.inverse();
            if !inverse.is_finite() {
                return Err(super::unreadable(
                    name,
                    &"unrepresentable EQGZ1 region inverse",
                ));
            }
            let planes = std::array::from_fn(|index| {
                let row = inverse.row(index / 2);
                let side = if index % 2 == 0 { 1.0 } else { -1.0 };
                [row.x * side, row.y * side, row.z * side, 1.0 + row.w * side]
            });
            Ok(BoundaryVolume { planes, route })
        })
        .collect::<Result<Vec<_>, LoadError>>()?;
    ZoneRegions::from_boundary_volumes(volumes)
}

fn atp_route(tag: &[u8]) -> Option<ZoneLine> {
    let rest = tag.strip_prefix(b"ATP_")?;
    let digits = rest.split(|byte| *byte == b'_').next()?;
    if digits.is_empty() || !digits.iter().all(u8::is_ascii_digit) {
        return None;
    }
    let number: u32 = std::str::from_utf8(digits).ok()?.parse().ok()?;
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
    use libeq::pfs::PfsReader;
    #[test]
    fn native_region_table_spacing_keeps_the_stored_cosine_entry() {
        let (sine, _) = native_sin_cos(4.0).unwrap();
        assert_eq!(sine.to_bits(), 0x3d48_fb2f);
        assert_eq!(native_sin_cos(-508.9).unwrap().0.to_bits(), sine.to_bits());
        assert!(native_sin_cos(f32::MAX).is_none());
    }
    use std::{fs::File, path::PathBuf};

    #[test]
    #[ignore = "requires EQ_PROBE_INSTALL, a user-owned Titanium Bazaar EQG"]
    fn installed_bazaar_descriptor_keeps_four_ordered_atp_routes() {
        let directory = PathBuf::from(std::env::var_os("EQ_PROBE_INSTALL").unwrap());
        let mut archive =
            PfsReader::open(File::open(directory.join("bazaar.eqg")).unwrap()).unwrap();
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
