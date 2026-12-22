//! Static one-frame EQG point lights, separate from packed EQGP samples.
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
    // The original's third-letter-B flag (`LIB_`) only widens which objects a
    // light reaches (EQGraphicsDX9.dll, light +0x64): every label is a light.
    descriptor
        .lights
        .iter()
        .map(|light| {
            let [x, y, z, red, green, blue, radius] = light.data.map(f32::from_bits);
            let values = [x, y, z, red, green, blue, radius];
            if !values.iter().all(|value| value.is_finite())
                || radius <= 0.0
                || !(radius * radius).is_finite()
                || [red, green, blue].iter().any(|channel| *channel < 0.0)
            {
                return Err(super::unreadable(name, &"invalid EQG point light values"));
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
