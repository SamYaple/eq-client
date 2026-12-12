//! Raw native centerline preparation, before the graphics-axis bridge.
use super::{GeometryError, PlayerSnapshot, Sample};
use bevy::math::Vec3;
use eq_client_assets::path_style::{Range, Style};
use eq_client_core::movement::CollisionWorld;
use std::time::Duration;

const LIMIT: usize = 10_000;

pub(super) struct Path {
    controls: Vec<Vec3>,
    anchor: Vec3,
    trim_position: Option<Vec3>,
    last_trim: u64,
    selected: usize,
    pub(super) last_update: u64,
    pub(super) born: u64,
    opaque_start: f32,
}

#[derive(Default)]
pub(super) struct Phases {
    pub(super) texture: f32,
    twist: f32,
    scale: f32,
    sine: Vec3,
    tick: u64,
}

impl Phases {
    pub(super) fn new(style: &Style, now: u64) -> Self {
        Self {
            sine: Vec3::from_array(style.motion.sine_offset),
            tick: now,
            ..Self::default()
        }
    }

    /// Native phase accumulation uses elapsed since the texture-frame tick,
    /// even on polls that do not advance the texture. It is not catch-up time.
    pub(super) fn advance(&mut self, style: &Style, now: u64) {
        let elapsed = now.saturating_sub(self.tick);
        if elapsed > u64::from(style.frame_millis) {
            self.tick = now;
        }
        let dt = millis(elapsed);
        self.texture += dt * style.texture_speed;
        self.twist += dt * style.motion.twist_speed;
        self.scale += dt * style.motion.scale_speed;
        self.sine += Vec3::from_array(style.motion.sine_speed) * dt;
    }

    pub(super) fn reset_sines(&mut self, style: &Style) {
        self.sine = Vec3::from_array(style.motion.sine_offset);
    }
}

pub(super) fn reference(player: &PlayerSnapshot) -> Option<Vec3> {
    let feet = Vec3::from_array(player.feet_raw?);
    let offset = player
        .scaled_roffset
        .filter(|v| v.is_finite() && *v >= 0.0)?;
    let reference = feet + Vec3::Z * offset;
    reference.is_finite().then_some(reference)
}

fn floor(point: Vec3, collision: Option<&CollisionWorld>) -> Option<f32> {
    collision?.find_path_floor(eq_client_core::axes::from_wld(point))
}

pub(super) fn arrived(destination: [f32; 3], reference: Vec3, style: &Style) -> bool {
    reference.distance(Vec3::from_array(destination)) < style.sampling.finish_range
}

impl Path {
    pub(super) fn receive(
        destination: [f32; 3],
        rows: &[[f32; 3]],
        style: &Style,
        player: &PlayerSnapshot,
        collision: Option<&CollisionWorld>,
        now: u64,
    ) -> Result<Self, GeometryError> {
        let destination = Vec3::from_array(destination);
        if rows.is_empty() || rows.len() > LIMIT || !destination.is_finite() {
            return Err(GeometryError::Incomplete);
        }
        let bypass = player.skip_floor.ok_or(GeometryError::Incomplete)?;
        let lift = style
            .floor_lift(player.scaled_roffset)
            .ok_or(GeometryError::Incomplete)?;
        let step = style.sampling.control_segment_length;
        if !step.is_finite() || step <= 0.0 {
            return Err(GeometryError::Invalid);
        }
        let mut controls: Vec<Vec3> = Vec::new();
        for row in rows.iter().rev() {
            let mut point = Vec3::from_array(*row);
            if !point.is_finite() {
                return Err(GeometryError::Invalid);
            }
            if !bypass && let Some(z) = floor(point, collision) {
                point.z = z + lift;
            }
            if let Some(previous) = controls.last().copied() {
                let length = point.distance(previous);
                if !length.is_finite() {
                    return Err(GeometryError::Invalid);
                }
                if length < style.sampling.merge_distance.abs() {
                    continue;
                }
                if length > step {
                    let fraction = step / length;
                    let mut t = fraction;
                    while t <= 1.0 - fraction {
                        let mut between = previous.lerp(point, t);
                        if !bypass {
                            let query =
                                Vec3::new(between.x, between.y, point.z.max(between.z) + 3.0);
                            let z = floor(query, collision).map_or(row[2], |z| z + lift);
                            if (z - between.z).abs() < 1000.0 {
                                between.z = z;
                            }
                        }
                        push(&mut controls, between)?;
                        t += fraction;
                    }
                }
            }
            push(&mut controls, point)?;
        }
        if controls.len() < 2 {
            return Err(GeometryError::Incomplete);
        }
        let anchor = *controls.last().ok_or(GeometryError::Incomplete)?;
        Ok(Self {
            controls,
            anchor,
            trim_position: None,
            last_trim: now,
            selected: 0,
            last_update: now,
            born: now,
            opaque_start: style.sampling.initial_length - style.opaque.max,
        })
    }

    fn update_tail(&mut self, reference: Vec3, style: &Style) -> Result<(), GeometryError> {
        let trim_due = self.trim_position.is_none() && self.last_update > self.born
            || self.last_update.saturating_sub(self.last_trim) > 500
                && self
                    .trim_position
                    .is_some_and(|old| old.distance_squared(reference) > 25.0);
        if trim_due {
            self.trim_position = Some(reference);
            self.last_trim = self.last_update;
            if self.selected == 0 {
                self.selected = self.controls.len() - 1;
            }
            for index in (1..self.controls.len()).rev() {
                if self.controls[index].distance_squared(reference) <= style.opaque.max.powi(2) {
                    self.selected = index;
                }
            }
            if self.selected + 1 < self.controls.len() - 1 {
                self.controls.truncate(self.selected + 1);
                self.anchor = self.controls[self.selected];
            }
        }
        let length = reference.distance(self.anchor);
        if !length.is_finite() {
            return Err(GeometryError::Invalid);
        }
        let step = style.sampling.control_segment_length;
        if length > step {
            let fraction = step / length;
            let mut t = fraction;
            while t <= 1.0 - fraction {
                push(&mut self.controls, self.anchor.lerp(reference, t))?;
                t += fraction;
            }
            push(&mut self.controls, reference)?;
            self.anchor = reference;
        } else if let Some(last) = self.controls.last_mut() {
            *last = reference;
        }
        Ok(())
    }

    pub(super) fn samples(
        &mut self,
        style: &Style,
        player: &PlayerSnapshot,
        collision: Option<&CollisionWorld>,
        phases: &Phases,
        now: u64,
    ) -> Result<Vec<Sample>, GeometryError> {
        let reference = reference(player).ok_or(GeometryError::Incomplete)?;
        let bypass = player.skip_floor.ok_or(GeometryError::Incomplete)?;
        let lift = style
            .floor_lift(player.scaled_roffset)
            .ok_or(GeometryError::Incomplete)?;
        let mut alpha_reference = reference;
        if !bypass
            && let Some(z) = floor(reference, collision).map(|z| z + lift)
            && (z - reference.z).abs() <= 6.0
        {
            alpha_reference.z = z;
        }
        self.opaque_start +=
            millis(now.saturating_sub(self.last_update)) * style.sampling.grow_speed;
        let opaque = if self.opaque_start > style.fade.min {
            style.fade
        } else {
            Range {
                min: self.opaque_start,
                max: self.opaque_start + style.opaque.max - style.opaque.min,
            }
        };
        self.update_tail(reference, style)?;
        let frame = SampleFrame {
            style,
            phases,
            reference,
            alpha_reference,
            opaque,
            now,
        };
        let samples = sample_controls(&self.controls, self.selected, &frame);
        self.last_update = now;
        samples
    }
}

struct SampleFrame<'a> {
    style: &'a Style,
    phases: &'a Phases,
    reference: Vec3,
    alpha_reference: Vec3,
    opaque: Range,
    now: u64,
}

impl SampleFrame<'_> {
    fn point(&self, raw: Vec3, distance: f32) -> Result<Sample, GeometryError> {
        point(
            raw,
            self.alpha_reference,
            distance,
            self.style,
            self.phases,
            self.opaque,
            self.now,
        )
    }
}

fn sample_controls(
    controls: &[Vec3],
    selected: usize,
    frame: &SampleFrame<'_>,
) -> Result<Vec<Sample>, GeometryError> {
    let style = frame.style;
    let reference = frame.reference;
    let mut out: Vec<Sample> = Vec::new();
    let mut distance = 0.0;
    let mut work = 0_usize;
    for index in 0..controls.len() - 1 {
        work += 1;
        if work > LIMIT * 2 {
            return Err(GeometryError::Budget);
        }
        let a = controls[index];
        let b = controls[index + 1];
        let length = a.distance(b);
        if !length.is_finite() {
            return Err(GeometryError::Invalid);
        }
        if length <= f32::EPSILON {
            continue;
        }
        if index + 1 > selected {
            distance += length;
            continue;
        }
        let step = if style.sampling.lod_factor == 0.0 {
            style.sampling.segment_length
        } else {
            reference.distance(a) * style.sampling.lod_factor * style.sampling.segment_length
        };
        if !step.is_finite() || step <= 0.0 {
            return Err(GeometryError::Invalid);
        }
        append(&mut out, frame.point(a, distance)?)?;
        if length < step {
            distance += length;
            continue;
        }
        let p0 = control(
            a,
            controls[index.saturating_sub(1)],
            step,
            style.sampling.curve_scale,
        );
        let p3 = control(
            b,
            controls[(index + 2).min(controls.len() - 1)],
            step,
            style.sampling.curve_scale,
        );
        let fraction = step / length;
        if !fraction.is_finite() || fraction <= 0.0 {
            return Err(GeometryError::Invalid);
        }
        let mut t = fraction;
        while t < 0.99 {
            work += 1;
            if work > LIMIT * 2 {
                return Err(GeometryError::Budget);
            }
            distance += step;
            let sample = catmull([p0, a, b, p3], t);
            append(&mut out, frame.point(sample, distance)?)?;
            t += fraction;
        }
        distance += step;
    }
    finish_samples(out)
}

fn finish_samples(mut out: Vec<Sample>) -> Result<Vec<Sample>, GeometryError> {
    if out.len() < 2 {
        return Err(GeometryError::Incomplete);
    }
    // Match point-list tangent selection without inventing a camera basis.
    for index in 0..out.len() {
        let tangent = if index + 1 < out.len() {
            Vec3::from_array(out[index + 1].position) - Vec3::from_array(out[index].position)
        } else {
            Vec3::from_array(out[index].position) - Vec3::from_array(out[index - 1].position)
        };
        out[index].tangent = tangent.to_array();
    }
    if let Some(first) = out.first_mut() {
        first.color = [0; 4];
    }
    if let Some(last) = out.last_mut() {
        last.color = [0; 4];
    }
    Ok(out)
}

fn control(endpoint: Vec3, neighbour: Vec3, step: f32, scale: f32) -> Vec3 {
    let direction = neighbour - endpoint;
    if direction.length_squared() < step * step {
        endpoint
    } else {
        endpoint + direction.normalize_or_zero() * scale
    }
}

fn catmull([previous, start, end, next]: [Vec3; 4], t: f32) -> Vec3 {
    let square = t * t;
    let cube = square * t;
    (previous * (-cube + 2.0 * square - t)
        + start * (3.0 * cube - 5.0 * square + 2.0)
        + end * (-3.0 * cube + 4.0 * square + t)
        + next * (cube - square))
        * 0.5
}

fn ramp(range: Range, value: f32) -> Result<f32, GeometryError> {
    if range.max <= range.min {
        return Err(GeometryError::Invalid);
    }
    Ok(((value - range.min) / (range.max - range.min)).clamp(0.0, 1.0))
}

fn point(
    raw: Vec3,
    eye: Vec3,
    distance: f32,
    style: &Style,
    phases: &Phases,
    opaque: Range,
    now: u64,
) -> Result<Sample, GeometryError> {
    let alpha = f32::from(style.alpha)
        * ramp(opaque, raw.distance(eye))?
        * (1.0 - ramp(style.fade, raw.distance(eye))?);
    let period = Vec3::from_array(style.motion.sine_period);
    let radius = Vec3::from_array(style.motion.sine_radius);
    let phase = period * distance + phases.sine;
    let displaced = raw + Vec3::new(phase.x.cos(), phase.y.cos(), phase.z.cos()) * radius;
    let scale_phase = ((distance + phases.scale) * style.motion.scale_speed) % std::f32::consts::PI;
    let scale = style.motion.scale.min
        + scale_phase.cos() * (style.motion.scale.max - style.motion.scale.min);
    let twist = millis(now) * style.motion.twist_speed * 0.001
        + (distance + phases.twist) * style.motion.twist_factor;
    if !displaced.is_finite() || !alpha.is_finite() || !twist.is_finite() || !scale.is_finite() {
        return Err(GeometryError::Invalid);
    }
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "bounded native alpha byte conversion"
    )]
    let alpha = alpha.clamp(0.0, 255.0) as u8;
    Ok(Sample {
        position: displaced.to_array(),
        tangent: [0.0; 3],
        scale,
        twist,
        texture_coordinate: (distance + phases.texture) * style.texture_scale,
        color: [255, 255, 255, alpha],
        draw_opacity: 255,
    })
}

fn push(points: &mut Vec<Vec3>, point: Vec3) -> Result<(), GeometryError> {
    if points.len() >= LIMIT {
        return Err(GeometryError::Budget);
    }
    if !point.is_finite() {
        return Err(GeometryError::Invalid);
    }
    points.push(point);
    Ok(())
}

fn append(points: &mut Vec<Sample>, point: Sample) -> Result<(), GeometryError> {
    if points.len() >= LIMIT {
        return Err(GeometryError::Budget);
    }
    if points.last().is_none_or(|old| {
        !Vec3::from_array(old.position)
            .cmpeq(Vec3::from_array(point.position))
            .all()
    }) {
        points.push(point);
    }
    Ok(())
}

fn millis(value: u64) -> f32 {
    Duration::from_millis(value).as_secs_f32() * 1000.0
}

#[cfg(test)]
mod tests;
