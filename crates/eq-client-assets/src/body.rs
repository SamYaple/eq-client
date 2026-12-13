//! Verified body-query inputs. Missing model or opaque state data stays unknown.
use glam::Vec3;
use libeq::wld::parser::HierarchicalSpriteDef;

/// The radius from the selected animated WLD hierarchy, before instance factors.
/// It is neither a race constant nor a bound estimated from the visible mesh.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DefinitionRadius(f32);
impl DefinitionRadius {
    /// Read the hierarchy already selected for the actor. An unresolved collision
    /// volume stays unavailable rather than borrowing the visible mesh's bounds.
    #[must_use]
    pub fn of(hierarchy: &HierarchicalSpriteDef) -> Option<Self> {
        // EQGraphicsDX9.dll 0x1001eabc-0x1001ed43, 0x10188079.
        if hierarchy.collision_volume_reference != 0 && u32::from(hierarchy.flags) & 0x2_0000 == 0 {
            // [I] The referenced-volume branch is not supplied by this reader.
            return None;
        }
        let radius = if hierarchy.flags.has_bounding_radius() {
            hierarchy.bounding_radius?
        } else {
            1.0
        };
        valid(radius).then_some(Self(radius))
    }
    /// Synthetic radius for engine-free consumers' fixtures, never an installed
    /// actor or a production fallback.
    #[cfg(feature = "testing")]
    #[must_use]
    pub fn for_testing(radius: f32) -> Option<Self> {
        valid(radius).then_some(Self(radius))
    }
    /// The selected hierarchy's unscaled value.
    #[must_use]
    pub const fn unscaled(self) -> f32 {
        self.0
    }
    /// A definition-mode radius with explicitly known collision factor and
    /// actor scale. This is not the own-player bound-mode2 override; use
    /// [`ModelParameters::titanium_player`] for its independently supported path.
    #[must_use]
    pub fn scaled(self, collision_factor: f32, actor_scale: f32) -> Option<f32> {
        // EQGraphicsDX9.dll 0x1003f510-0x1003f568. No half/unit conversion.
        if !valid(collision_factor) || !valid(actor_scale) {
            return None;
        }
        let radius = self.0 * collision_factor * actor_scale;
        valid(radius).then_some(radius)
    }
}
/// Read the collision factor for an explicitly identified native model key.
/// Missing keys use the program's 1.0 fallback. Unknown identity, malformed
/// selected values or unsupported numbers stay unavailable; no other section
/// or visible mesh supplies a substitute.
#[must_use]
pub fn collision_factor(text: &str, model_key: &str) -> Option<f32> {
    // eqgame.exe 0x461874-0x461884, 0x4b6d5f-0x4b6d75, 0x575140.
    if model_key.trim().is_empty() {
        return None;
    }
    let mut selected = false;
    for line in text.trim_start_matches('\u{feff}').lines() {
        let line = line.split(';').next()?.trim();
        if line.is_empty() || line.starts_with(';') || line.starts_with('#') {
            continue;
        }
        if let Some(section) = line.strip_prefix('[') {
            let section = section.strip_suffix(']')?;
            selected = section.trim().eq_ignore_ascii_case(model_key);
        } else if selected
            && let Some((key, value)) = line.split_once('=')
            && key.trim().eq_ignore_ascii_case("COFactor")
        {
            let factor = value.trim().trim_matches('"').parse::<f32>().ok()?;
            return valid(factor).then_some(factor);
        }
    }
    Some(1.0)
}

/// Selected WLD definition paired with explicit native model metadata.
/// Identity/source selection remains the producer's responsibility.
#[derive(Clone, Copy, Debug)]
pub struct ModelParameters {
    collision_factor: f32,
    origin_offset: f32,
}

/// Complete world-unit inputs for an independently supported instance.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScaledBody {
    /// Radius from the independently selected native mode and its factors.
    pub radius: f32,
    /// Native origin-to-floor reference times the instance scale.
    pub origin_height: f32,
}

impl ModelParameters {
    /// A successful metadata read and explicitly identified model key are
    /// required. The missing-key defaults do not turn an unread file into data.
    #[must_use]
    pub fn read(definition: Option<DefinitionRadius>, text: &str, model_key: &str) -> Option<Self> {
        definition?;
        let collision_factor = collision_factor(text, model_key)?;
        // eqgame.exe 0x47fb44-0x47fb9f, 0x4b6d42-0x4b6d5c.
        let mut selected = false;
        let mut offset = None;
        for line in text.trim_start_matches('\u{feff}').lines() {
            let line = line.split(';').next()?.trim();
            if let Some(section) = line.strip_prefix('[') {
                selected = section
                    .strip_suffix(']')?
                    .trim()
                    .eq_ignore_ascii_case(model_key);
            } else if selected
                && let Some((key, value)) = line.split_once('=')
                && key.trim().eq_ignore_ascii_case("ROffset")
            {
                if offset.is_some() {
                    return None;
                }
                let value = value.trim().parse::<f32>().ok()?;
                if !value.is_finite() || value <= 0.0 {
                    return None;
                }
                offset = Some(value);
            }
        }
        Some(Self {
            collision_factor,
            origin_offset: offset.unwrap_or(3.125),
        })
    }

    /// The ordinary classic own-player bound-mode2 path. Its radius override
    /// uses the scaled model reference; the hierarchy radius is not multiplied
    /// into it. Other classes, modes, races and unknown inputs remain `[I]`.
    #[must_use]
    pub fn titanium_player(
        self,
        race: u32,
        gender: u32,
        class: u32,
        size: f32,
        zone: Option<crate::scale::ZoneScale>,
    ) -> Option<ScaledBody> {
        // eqgame.exe 0x47a0e9, 0x47a239-0x47a261, 0x47fb79-0x47fc41;
        // EQGraphicsDX9.dll 0x101901f0, 0x1003f510-0x1003f568.
        if !matches!(race, 1..=12) || gender > 1 || !matches!(class, 1..=16) || !size.is_finite() {
            return None;
        }
        let zone = zone?;
        let mut scale = crate::scale::TITANIUM.size(race, gender, size) * 0.2;
        if zone.classic_reduced {
            scale *= 0.769_230_8;
        }
        // [I] Host f32 arithmetic does not emulate the native x87 rounding
        // mode or its process lifetime. Native factor bits/order are retained.
        let origin_height = self.origin_offset * scale;
        // eqgame.exe 0x43ce36-0x43ce71 ->0x43d051, 0x489906-0x489954;
        // EQGraphicsDX9.dll 0x1005738a-0x10057399, 0x1003f510-0x1003f536.
        // Mode2 bypasses both the raw definition radius and a second actor scale.
        let radius = (origin_height * 0.5 * 0.95) * self.collision_factor;
        (radius.is_finite() && radius > 0.0 && origin_height.is_finite() && origin_height > 0.0)
            .then_some(ScaledBody {
                radius,
                origin_height,
            })
    }
}

fn valid(value: f32) -> bool {
    value.is_finite() && value >= 0.0
}

/// Explicit state observations used by the ordinary Titanium lift branch.
/// `[I]` The two opaque state-byte meanings are not inferred from other host flags.
#[derive(Clone, Copy, Debug)]
pub struct LiftState {
    /// Native posture value; 0x6f and 0x78 bypass lift.
    pub posture: u8,
    /// Observed actor state byte, if independently available.
    pub actor: Option<u8>,
    /// Observed spawn state byte, if independently available.
    pub spawn: Option<u8>,
}
impl LiftState {
    /// Whether this observation establishes lift eligibility. None retains an
    /// unresolved state; it is not permission to treat a host actor as ordinary.
    #[must_use]
    pub fn lifted(self) -> Option<bool> {
        // eqgame.exe 0x489a32-0x489ac1.
        if matches!(self.posture, 0x6f | 0x78)
            || self.actor.is_some_and(|value| value >= 5)
            || self.spawn.is_some_and(|value| value != 0)
        {
            return Some(false);
        }
        self.actor.zip(self.spawn).map(|_| true)
    }
}

/// The same lifted sphere used for a supported walking, falling or jumping body.
/// No grounded flag changes its shape, and no fixed step-up limit belongs here.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SweepSphere {
    /// Radius in the same world units as both query endpoints.
    pub radius: f32,
    /// Height over the actor origin, not its soles.
    pub lift: f32,
}
impl SweepSphere {
    /// Construct only when radius, positive origin-to-floor height and the
    /// native lift-state eligibility are known. Other actor classes remain `[I]`.
    #[must_use]
    pub fn titanium(race: u32, origin_height: f32, radius: f32, state: LiftState) -> Option<Self> {
        if !origin_height.is_finite() || origin_height <= 0.0 || !valid(radius) {
            return None;
        }
        let lifted = state.lifted()?;
        let body = crate::falls::EdgeBody {
            race,
            stand_height: origin_height,
            size: 0.0,
            lifted,
        };
        let rule = crate::falls::TITANIUM.edge_lift?;
        Some(Self {
            radius,
            lift: rule.lift_for_radius(body, radius)?,
        })
    }
    /// Raise both actor-origin endpoints; the renderer frame has Y up.
    #[must_use]
    pub fn endpoints(self, start: Vec3, end: Vec3) -> (Vec3, Vec3) {
        // eqgame.exe 0x48ade8-0x48ae13.
        let offset = Vec3::Y * self.lift;
        (start + offset, end + offset)
    }
    /// Convert an accepted sphere center back to the actor origin.
    #[must_use]
    pub fn origin(self, accepted: Vec3) -> Vec3 {
        // eqgame.exe 0x48b390-0x48b3b8.
        accepted - Vec3::Y * self.lift
    }
    /// Sphere bottom above the soles at a level approach. This is geometry,
    /// not a guarantee of climbing an edge of that height.
    #[must_use]
    pub fn bottom(self, origin_height: f32) -> f32 {
        origin_height + self.lift - self.radius
    }
}
#[cfg(test)]
mod tests;
