use bevy::math::Vec3;
use eq_client_assets::path_style::Style;

/// Defensive per-mesh budgets, including closing section samples.
const MAX_VERTICES: usize = 65_535;
const MAX_INDICES: usize = 196_608;
const MAX_SAMPLES: usize = 10_000;

/// One prepared graphics point. Nothing here is a server position mutation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sample {
    /// Raw native `(world Y, world X, up)` position, before renderer conversion.
    pub position: [f32; 3],
    /// Prepared tangent in the same frame. Must be finite and nonzero.
    pub tangent: [f32; 3],
    /// Point scale, before multiplying by the section scale.
    pub scale: f32,
    /// Point twist in radians, before multiplying by the section twist.
    pub twist: f32,
    /// Longitudinal UV, including the caller's global scale/offset evaluation.
    pub texture_coordinate: f32,
    /// Prepared point RGBA, including the centerline's distance opacity.
    pub color: [u8; 4],
    /// Additional graphics draw-distance opacity, evaluated by the caller.
    pub draw_opacity: u8,
}

/// Triangle-list data ready for a later independent dynamic-mesh adapter.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MeshData {
    /// Positions converted exactly once into renderer axes.
    pub positions: Vec<[f32; 3]>,
    /// Longitudinal and circumferential UVs, with a duplicated seam.
    pub texture_coordinates: Vec<[f32; 2]>,
    /// Normalized, byte-quantized point/section RGBA and draw opacity.
    pub colors: Vec<[f32; 4]>,
    /// Triangle-list topology; sections never connect to one another.
    pub indices: Vec<u32>,
}

/// Why no mesh can be built. No substitute line, style or texture is generated.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GeometryError {
    /// Fewer than two prepared points or no usable closed section.
    Incomplete,
    /// A count exceeds the defensive CPU mesh budget.
    Budget,
    /// Nonfinite, degenerate or unsupported numeric input.
    Invalid,
}

/// Sweeps the authored sections using prepared graphics points.
///
/// The native graphics helper replaces its 3x3 matrix with axis-angle rotation
/// and then scales it. It does not align the authored XZ plane perpendicular
/// to the tangent. Its row-vector convention is applied before converting axes.
/// Section scale affects the authored circle and this transform independently.
///
/// This low-level operation deliberately does not resample network rows or
/// guess a floor, player height, phase, blend state or unavailable texture.
///
/// # Errors
/// Returns an error before publishing partial output when input is incomplete,
/// exceeds budgets, has invalid sections/samples or produces nonfinite output.
/// Zero tangents and repeated adjacent positions are conservatively rejected;
/// no arbitrary camera-facing/vertical basis is substituted.
pub fn sweep(style: &Style, samples: &[Sample]) -> Result<MeshData, GeometryError> {
    let (vertices, indices) = sizes(style, samples.len())?;
    validate(samples)?;
    let mut mesh = MeshData {
        positions: Vec::with_capacity(vertices),
        texture_coordinates: Vec::with_capacity(vertices),
        colors: Vec::with_capacity(vertices),
        indices: Vec::with_capacity(indices),
    };
    for shape in &style.shapes {
        let base = mesh.positions.len();
        let ring = shape.section.len();
        // Parser limits close this ring; recheck because the public type can
        // also be constructed by a caller without using the installed reader.
        if ring < 4 || shape.section.first() != shape.section.last() {
            return Err(GeometryError::Incomplete);
        }
        if ![shape.scale, shape.twist, shape.texture_scale]
            .iter()
            .all(|v| v.is_finite())
        {
            return Err(GeometryError::Invalid);
        }
        let sides = u16::try_from(ring - 1).map_err(|_| GeometryError::Budget)?;
        for sample in samples {
            let axis = Vec3::from_array(sample.tangent)
                .try_normalize()
                .ok_or(GeometryError::Invalid)?;
            let angle = sample.twist * shape.twist;
            if !angle.is_finite() {
                return Err(GeometryError::Invalid);
            }
            let (sin, cos) = angle.sin_cos();
            let scale = sample.scale * shape.scale;
            for (i, &[x, z]) in shape.section.iter().enumerate() {
                let local = Vec3::new(x, 0.0, z);
                // Rodrigues for native row-vector multiplication (inverse of
                // the usual column-vector rotation). No billboard basis.
                let rotated =
                    local * cos + axis * (axis.dot(local) * (1.0 - cos)) - axis.cross(local) * sin;
                let raw = Vec3::from_array(sample.position) + rotated * scale;
                let position = eq_client_core::axes::from_wld(raw);
                let around = f32::from(u16::try_from(i).map_err(|_| GeometryError::Budget)?)
                    / f32::from(sides);
                let uv = [sample.texture_coordinate * shape.texture_scale, around];
                if !position.is_finite() || !uv.iter().all(|v| v.is_finite()) {
                    return Err(GeometryError::Invalid);
                }
                mesh.positions.push(position.to_array());
                mesh.texture_coordinates.push(uv);
                mesh.colors.push(color(sample, shape.color)?);
            }
        }
        for segment in 0..samples.len() - 1 {
            for side in 0..ring - 1 {
                let a = u32::try_from(base + segment * ring + side)
                    .map_err(|_| GeometryError::Budget)?;
                let b = u32::try_from(base + (segment + 1) * ring + side)
                    .map_err(|_| GeometryError::Budget)?;
                // Native strip pairs alternate the two adjacent rings. Convert
                // explicitly to triangle lists. The raw-to-renderer bridge is
                // a rotation, not a reflection. These are graphics indices,
                // not WLD-file winding: do not apply wld_triangle a second time.
                // A later draw adapter must choose its verified culling state.
                mesh.indices.extend([a, b, a + 1, a + 1, b, b + 1]);
            }
        }
    }
    Ok(mesh)
}

fn color(sample: &Sample, section: [u8; 4]) -> Result<[f32; 4], GeometryError> {
    let mut color = [0.0; 4];
    for (c, out) in color.iter_mut().enumerate() {
        let product = u32::from(sample.color[c]) * u32::from(section[c]);
        let byte = if c == 3 {
            (product * u32::from(sample.draw_opacity)) >> 16
        } else {
            product >> 8
        };
        *out = f32::from(u8::try_from(byte).map_err(|_| GeometryError::Invalid)?) / 255.0;
    }
    Ok(color)
}

fn sizes(style: &Style, count: usize) -> Result<(usize, usize), GeometryError> {
    if count < 2 || style.shapes.is_empty() {
        return Err(GeometryError::Incomplete);
    }
    if count > MAX_SAMPLES || style.shapes.len() > 16 {
        return Err(GeometryError::Budget);
    }
    let mut vertices = 0_usize;
    let mut indices = 0_usize;
    for shape in &style.shapes {
        let ring = shape.section.len();
        if !(4..=257).contains(&ring) {
            return Err(GeometryError::Incomplete);
        }
        vertices = vertices
            .checked_add(count * ring)
            .ok_or(GeometryError::Budget)?;
        indices = indices
            .checked_add((count - 1) * (ring - 1) * 6)
            .ok_or(GeometryError::Budget)?;
    }
    if vertices > MAX_VERTICES || indices > MAX_INDICES {
        return Err(GeometryError::Budget);
    }
    Ok((vertices, indices))
}

fn validate(samples: &[Sample]) -> Result<(), GeometryError> {
    for sample in samples {
        if !sample
            .position
            .iter()
            .chain(&sample.tangent)
            .chain(&[sample.scale, sample.twist, sample.texture_coordinate])
            .all(|v| v.is_finite())
            || Vec3::from_array(sample.tangent).try_normalize().is_none()
        {
            return Err(GeometryError::Invalid);
        }
    }
    if samples
        .windows(2)
        // Exact vector equality is deliberate: no guessed proximity radius.
        .any(|pair| {
            Vec3::from_array(pair[0].position)
                .cmpeq(Vec3::from_array(pair[1].position))
                .all()
        })
    {
        return Err(GeometryError::Invalid);
    }
    Ok(())
}

#[cfg(test)]
mod tests;
