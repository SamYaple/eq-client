//! Static one-frame EQGZ1 point lights, separate from packed EQGP samples.
use crate::{LoadError, lighting::PlacedLight};
use glam::Vec3;
use libeq_eqg::zone;

pub(super) fn from_descriptor(
    descriptor: &zone::Zone<'_>,
    name: &str,
) -> Result<Vec<PlacedLight>, LoadError> {
    if descriptor.lights.is_empty() {
        return Ok(Vec::new());
    }
    if descriptor.version != 1 {
        return Err(super::unreadable(
            name,
            &"EQGZ2 point lights are unsupported",
        ));
    }
    descriptor
        .lights
        .iter()
        .map(|light| {
            let label = descriptor
                .string(light.name_offset)
                .map_err(|error| super::unreadable(name, &error))?;
            if label.len() < 3 || matches!(label[2], b'B' | b'b') {
                return Err(super::unreadable(
                    name,
                    &"unsupported EQGZ1 point light name form",
                ));
            }
            let [x, y, z, red, green, blue, radius] = light.data.map(f32::from_bits);
            let values = [x, y, z, red, green, blue, radius];
            if !values.iter().all(|value| value.is_finite())
                || radius <= 0.0
                || !(radius * radius).is_finite()
                || [red, green, blue].iter().any(|channel| *channel < 0.0)
            {
                return Err(super::unreadable(name, &"invalid EQGZ1 point light values"));
            }
            // Descriptor lights use a different basis from the raw terrain.
            // Keep the native-created point in the existing placed-light frame.
            let position = eq_client_axes::from_wld(Vec3::new(y, -x, z)).to_array();
            Ok(PlacedLight {
                position,
                radius,
                rgb: [red, green, blue],
                // This descriptor path has one RGB frame and no brightness array.
                level: 1.0,
            })
        })
        .collect()
}
