//! The graphics engine's single-pass lighting for zone geometry, worked out
//! per vertex as the engine's vertex shaders do it (EQGraphicsDX9.dll; see
//! `docs/zone-lighting.md`).
//!
//! By default (`MultiPassLighting` off, eqclient.ini `[Defaults]`, read at
//! 0x1007fb50) the engine draws region and placed-object geometry with
//! single-pass effects: each vertex sums the ambient by its weight, its own
//! baked light, the directional light and up to three point lights; the
//! sum saturates to 0-1 and multiplies the texture (stage 0 MODULATE).

use bevy::math::Vec3;

/// What the frame routine 0x10076f20 hands the effects, each already
/// halved there: the zone ambient and the special ambient (the floor plus
/// the scene's third colour, clamped to 1).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BaseInputs {
    /// The zone ambient, halved.
    pub ambient: [f32; 3],
    /// The special ambient, halved.
    pub special: [f32; 3],
    /// The scene's directional light, its colour halved; None where the
    /// program sets it to black.
    pub sun: Option<Sunlight>,
}

/// The scene's directional light: the sun, or the moon by night.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sunlight {
    /// Its colour.
    pub rgb: [f32; 3],
    /// The way toward it, a unit direction in the renderer's frame.
    pub toward: [f32; 3],
}

impl BaseInputs {
    /// The inputs for eqgame.exe's ambient, floor (0x441295) and sun, as the
    /// engine's setters at scene vtable +0xa4 and +0xa8 store them. The
    /// third colour (scene +0xd0) has no setter read yet and counts as none
    /// (inferred).
    pub fn new(ambient: [f32; 3], floor: [f32; 3], sun: Option<Sunlight>) -> Self {
        Self {
            ambient: ambient.map(|channel| channel.clamp(0.0, 1.0) * 0.5),
            special: floor.map(|channel| channel.clamp(0.0, 1.0) * 0.5),
            sun: sun.map(|sun| Sunlight {
                rgb: sun.rgb.map(|channel| channel * 0.5),
                ..sun
            }),
        }
    }

    /// The most a vertex's light differs between these inputs and `other`, by
    /// whichever effect: the ground counts the whole ambient twice, and the
    /// floor and the sun whole.
    #[must_use]
    pub fn most_change(&self, other: &Self) -> f32 {
        let sun = |inputs: &Self, channel: usize| {
            inputs
                .sun
                .map_or(Vec3::ZERO, |sun| Vec3::from(sun.toward) * sun.rgb[channel])
        };
        (0..3)
            .map(|channel| {
                4.0 * (self.ambient[channel] - other.ambient[channel]).abs()
                    + 2.0 * (self.special[channel] - other.special[channel]).abs()
                    + 2.0 * sun(self, channel).distance(sun(other, channel))
            })
            .fold(0.0, f32::max)
    }

    /// The same without the halving, as an EQG's own effects take them.
    fn whole(self) -> Self {
        let whole = |rgb: [f32; 3]| rgb.map(|channel| channel * 2.0);
        Self {
            ambient: whole(self.ambient),
            special: whole(self.special),
            sun: self.sun.map(|sun| Sunlight {
                rgb: whole(sun.rgb),
                ..sun
            }),
        }
    }
}

/// The light a vertex with baked light `baked` (RGB, and the alpha that
/// weights the ambient) sums before point lights: the ambient by its
/// weight plus the special ambient, past the 0.12 offset and scaled by
/// 1.111, plus the baked light at full weight, plus the sun past its 0.01
/// offset by how squarely it falls and by the same weight (the `RegionC1`
/// vertex shader). The weight keeps the sun out of a dungeon's halls. A
/// vertex whose facing isn't known takes no sun.
pub fn base_light(baked: [u8; 4], inputs: BaseInputs, normal: Option<[f32; 3]>) -> [f32; 3] {
    let weight = f32::from(baked[3]) / 255.0;
    let sun = inputs.sun.zip(normal).map_or([0.0; 3], |(sun, normal)| {
        let facing: f32 = sun.toward.iter().zip(normal).map(|(a, b)| a * b).sum();
        sun.rgb
            .map(|channel| ((channel - 0.01) * 1.087).max(0.0) * facing.max(0.0) * weight)
    });
    std::array::from_fn(|channel| {
        let sum = inputs.ambient[channel] * weight + inputs.special[channel];
        ((sum - 0.12) * 1.111).max(0.0) + f32::from(baked[channel]) / 255.0 + sun[channel]
    })
}

/// One point light in a draw's list: its position, colour and radius R
/// (the light's +0x5c; taken as the placed light's radius, or a carried
/// light's range: inferred).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PassLight {
    /// Where the light is.
    pub position: [f32; 3],
    /// How far it reaches.
    pub radius: f32,
    /// Its colour.
    pub rgb: [f32; 3],
}

impl PassLight {
    /// The squared distance from the light to a box's nearest point.
    pub fn distance_squared(&self, (low, high): ([f32; 3], [f32; 3])) -> f32 {
        (0..3)
            .map(|axis| {
                let at = self.position[axis].clamp(low[axis], high[axis]);
                (self.position[axis] - at).powi(2)
            })
            .sum()
    }
}

/// Which of the engine's effects draws a mesh, and so how its vertices are
/// lit. A classic zone draws by the first alone; an EQG with light baked into
/// its ground has the others too (`docs/zone-lighting.md`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Effect {
    /// `RegionC1`: the sums of [`base_light`] and [`point_light`].
    #[default]
    Region,
    /// `RegionTerrain`, the ground blended from two pictures: its baked
    /// colour multiplies the light besides adding a little to it.
    Ground,
    /// `SModelC1`, an EQG's placed models, and where the placement stands:
    /// that point decides which lights it takes (0x1000bb70).
    Model([f32; 3]),
}

impl Effect {
    /// The light a vertex sums before point lights.
    ///
    /// The ground and the models take the program's ambient, floor and sun
    /// whole: pictures of the original's Lavastorm fit that, by day and by
    /// night, and not the halves [`BaseInputs`] holds for `RegionC1`.
    #[must_use]
    pub fn base_light(
        self,
        baked: [u8; 4],
        inputs: BaseInputs,
        normal: Option<[f32; 3]>,
    ) -> [f32; 3] {
        // How much of the baked colour is light of its own, and how strongly
        // the ambient counts.
        let (own, ambient) = match self {
            Self::Region => return base_light(baked, inputs, normal),
            Self::Ground => (0.2, 2.0),
            Self::Model(_) => (1.0, 1.0),
        };
        let inputs = inputs.whole();
        let weight = f32::from(baked[3]) / 255.0;
        let sun = inputs.sun.zip(normal).map_or([0.0; 3], |(sun, normal)| {
            let facing: f32 = sun.toward.iter().zip(normal).map(|(a, b)| a * b).sum();
            sun.rgb.map(|channel| channel * facing.max(0.0))
        });
        std::array::from_fn(|channel| {
            f32::from(baked[channel]) / 255.0 * own
                + inputs.special[channel]
                + (inputs.ambient[channel] * ambient + sun[channel]) * weight
        })
    }

    /// What the light in `slot` adds at a vertex: outside `RegionC1` every
    /// slot falls off with distance.
    #[must_use]
    pub fn point_light(
        self,
        slot: usize,
        light: &PassLight,
        at: [f32; 3],
        normal: [f32; 3],
    ) -> [f32; 3] {
        let slot = if self == Self::Region { slot } else { 0 };
        point_light(slot, light, at, normal)
    }

    /// Whether the light in `slot` takes no part of its strength from its
    /// distance, as `RegionC1`'s third.
    fn everywhere(self, slot: usize) -> bool {
        self == Self::Region && slot >= 2
    }

    /// The most the light in `slot` can add to a channel of a vertex in a box.
    #[must_use]
    pub fn most_light(self, slot: usize, light: &PassLight, bounds: ([f32; 3], [f32; 3])) -> f32 {
        let peak = light.rgb.into_iter().fold(0.0, f32::max);
        if self.everywhere(slot) {
            return peak;
        }
        let strength = 0.05 * light.radius * light.radius;
        peak * (strength / light.distance_squared(bounds)).min(2.0)
    }

    /// The most a channel of a vertex in a box can change as the light in
    /// `slot` moves straight from one place to another. With the distance `d`
    /// its strength goes by `1 / d²`, whose slope is `2 / d³`, and the way
    /// toward it turns by at most the move over `d`.
    #[must_use]
    pub fn most_moved(
        self,
        slot: usize,
        from: &PassLight,
        to: &PassLight,
        bounds: ([f32; 3], [f32; 3]),
    ) -> f32 {
        let moved = from.distance_squared((to.position, to.position)).sqrt();
        if moved == 0.0 {
            return 0.0;
        }
        let far = from
            .distance_squared(bounds)
            .max(to.distance_squared(bounds))
            .sqrt();
        // The nearest it comes on the way.
        let near = far - moved;
        if near <= 0.0 {
            return f32::INFINITY;
        }
        let peak = to.rgb.into_iter().fold(0.0, f32::max);
        if self.everywhere(slot) {
            return peak * 2.0 * moved / near;
        }
        peak * 0.05 * to.radius * to.radius * 3.0 * moved / near.powi(3)
    }

    /// The colour the texture is multiplied by, as [`vertex_colour`]; the
    /// ground's is the light times its baked colour, beside the grey its
    /// shader gives ground without one (`rich_light.wesl`), so it can pass 1.
    #[must_use]
    pub fn vertex_colour(self, light: [f32; 3], baked: [u8; 4]) -> [f32; 4] {
        if self != Self::Ground {
            return vertex_colour(light);
        }
        let [red, green, blue] = std::array::from_fn(|channel| {
            linear(light[channel].clamp(0.0, 1.0) * f32::from(baked[channel]) / GROUND_GREY)
        });
        [red, green, blue, 1.0]
    }
}

/// The grey the ground's shader draws it by, of 255: 0x808080, the colour of
/// ground that has none baked in. It undoes the effect's doubling.
const GROUND_GREY: f32 = 128.0;

/// How many point lights a draw takes: the first three of its list
/// (0x100756e0).
pub const SLOTS: usize = 3;

/// What the light in `slot` adds at a vertex with a unit normal (the
/// `RegionC1` vertex shader, as 0x100756e0 feeds it): slots 0 and 1 the
/// colour times min(0.05 R² / d², 2) times N·L, with no cutoff; slot 2
/// the colour times (N·L)², with no distance term. The 0.05 R² strength
/// is the one for ordinary meshes; which mesh types take R itself isn't
/// matched to zone geometry, so every mesh takes 0.05 R² (inferred).
pub fn point_light(slot: usize, light: &PassLight, at: [f32; 3], normal: [f32; 3]) -> [f32; 3] {
    let toward: [f32; 3] = std::array::from_fn(|axis| light.position[axis] - at[axis]);
    let squared: f32 = toward.iter().map(|axis| axis * axis).sum();
    let facing = if squared > 0.0 {
        (toward.iter().zip(normal).map(|(a, b)| a * b).sum::<f32>() / squared.sqrt()).max(0.0)
    } else {
        1.0
    };
    let factor = if slot >= 2 {
        facing * facing
    } else {
        let strength = 0.05 * light.radius * light.radius;
        let falloff = if squared > 0.0 {
            (strength / squared).min(2.0)
        } else {
            2.0
        };
        falloff * facing
    };
    light.rgb.map(|channel| channel * factor)
}

/// The colour the texture is multiplied by: the vertex's sum, saturated to
/// 0-1 by the colour interpolator, as a linear vertex colour (alpha 1).
///
/// The engine multiplies in gamma space and interpolates the saturated
/// colour across a triangle in gamma space; this renderer multiplies and
/// interpolates linear values. Converting the vertex colour by the sRGB
/// curve keeps a vertex's own product within 0.06 (on the 0-1 display
/// scale) of the engine's; between vertices the blend differs slightly. A WGSL material
/// that multiplies in gamma space would close both.
pub fn vertex_colour(light: [f32; 3]) -> [f32; 4] {
    let [red, green, blue] = light.map(|channel| linear(channel.clamp(0.0, 1.0)));
    [red, green, blue, 1.0]
}

/// The largest difference, on the 0-1 display scale, between the engine's
/// gamma-space texture × colour and this renderer's linear product of the
/// two, over every pair of 8-bit values (checked by a test).
#[cfg(test)]
const GAMMA_ERROR: f32 = 0.06;

/// The sRGB curve from gamma to linear.
fn linear(channel: f32) -> f32 {
    if channel <= 0.040_45 {
        channel / 12.92
    } else {
        ((channel + 0.055) / 1.055).powf(2.4)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: [f32; 3], b: [f32; 3]) -> bool {
        a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-5)
    }

    #[test]
    fn a_palace_vertex_is_lit_by_its_own_light_alone() {
        // A 0.5 ambient at no weight and the 0.08 floor: 0.04 stays under
        // the 0.12 offset, so the vertex draws its texture times its colour.
        let inputs = BaseInputs::new([0.5; 3], [0.08; 3], None);
        assert!(close(
            base_light([200, 100, 0, 0], inputs, None),
            [200.0 / 255.0, 100.0 / 255.0, 0.0]
        ));
    }

    #[test]
    fn the_ambient_reaches_a_vertex_by_its_alpha_past_the_offset() {
        let inputs = BaseInputs::new([0.5; 3], [0.08; 3], None);
        // Full weight: (0.25 + 0.04 - 0.12) × 1.111.
        assert!(close(
            base_light([0, 0, 0, 255], inputs, None),
            [0.17 * 1.111; 3]
        ));
        // A 0.1 zone's ambient and floor stay under the offset: black.
        let dim = BaseInputs::new([0.1; 3], [0.08; 3], None);
        assert!(close(base_light([0, 0, 0, 255], dim, None), [0.0; 3]));
        // Ultravision's floor, 80/80/120 halved, clears it at no weight,
        // blue most.
        let ultra = BaseInputs::new([0.1; 3], [80.0 / 255.0, 80.0 / 255.0, 120.0 / 255.0], None);
        let light = base_light([0, 0, 0, 0], ultra, None);
        let past = |floor: f32| (floor / 255.0 * 0.5 - 0.12) * 1.111;
        assert!(close(light, [past(80.0), past(80.0), past(120.0)]));
    }

    #[test]
    fn the_sun_falls_on_a_vertex_by_its_facing_and_its_weight() {
        let up = [0.0, 1.0, 0.0];
        let sun = Sunlight {
            rgb: [1.0; 3],
            toward: up,
        };
        let inputs = BaseInputs::new([0.0; 3], [0.0; 3], Some(sun));
        let full = 0.49 * 1.087;
        // An open field takes it whole, a dungeon's hall (no weight), a
        // ceiling and a vertex of unknown facing none.
        assert!(close(
            base_light([0, 0, 0, 255], inputs, Some(up)),
            [full; 3]
        ));
        for (baked, facing) in [
            ([0, 0, 0, 0], Some(up)),
            ([0, 0, 0, 255], Some([0.0, -1.0, 0.0])),
            ([0, 0, 0, 255], None),
        ] {
            assert!(close(base_light(baked, inputs, facing), [0.0; 3]));
        }
        let slanted = Some([0.8, 0.6, 0.0]);
        assert!(close(
            base_light([0, 0, 0, 255], inputs, slanted),
            [full * 0.6; 3]
        ));
    }

    #[test]
    fn a_point_light_falls_off_by_the_inverse_square_capped_at_two() {
        // R = 20: strength 0.05 × 400 = 20.
        let light = PassLight {
            position: [0.0, 10.0, 0.0],
            radius: 20.0,
            rgb: [1.0, 0.5, 0.0],
        };
        let up = [0.0, 1.0, 0.0];
        // 10 below: 20 / 100.
        assert!(close(
            point_light(0, &light, [0.0, 0.0, 0.0], up),
            [0.2, 0.1, 0.0]
        ));
        // Close up the factor stops at 2.
        assert!(close(
            point_light(1, &light, [0.0, 9.0, 0.0], up),
            [2.0, 1.0, 0.0]
        ));
        // Past the radius it still adds a little: 20 / 900.
        let far = point_light(0, &light, [0.0, -20.0, 0.0], up);
        assert!((far[0] - 20.0 / 900.0).abs() < 1e-6);
        // Slot 2 has no distance term, only (N·L)².
        assert!(close(
            point_light(2, &light, [0.0, -500.0, 0.0], up),
            [1.0, 0.5, 0.0]
        ));
        // A face turned away gets nothing.
        assert_eq!(
            point_light(0, &light, [0.0, 0.0, 0.0], [0.0, -1.0, 0.0]),
            [0.0; 3]
        );
        assert_eq!(
            point_light(2, &light, [0.0, 0.0, 0.0], [0.0, -1.0, 0.0]),
            [0.0; 3]
        );
        // A box's nearest point.
        assert!((light.distance_squared(([-1.0, 0.0, -1.0], [1.0, 5.0, 1.0])) - 25.0).abs() < 1e-6);
    }

    #[test]
    fn the_sum_saturates_before_it_multiplies_the_texture() {
        let inputs = BaseInputs::new([1.0; 3], [1.0; 3], None);
        let light = base_light([255, 255, 255, 255], inputs, None);
        assert!(light[0] > 1.0);
        assert_eq!(vertex_colour(light), [1.0; 4]);
        assert_eq!(vertex_colour([0.0; 3]), [0.0, 0.0, 0.0, 1.0]);
        assert!((vertex_colour([0.5; 3])[0] - 0.214_041).abs() < 1e-5);
    }

    #[test]
    fn the_linear_product_stays_near_the_gamma_product() {
        let mut worst = 0.0_f32;
        for texture in 0..=255_u8 {
            for colour in 0..=255_u8 {
                let (texture, colour) = (f32::from(texture) / 255.0, f32::from(colour) / 255.0);
                let ours = linear(texture) * linear(colour);
                let engine = linear(texture * colour);
                // Compared on the display scale, where the engine works.
                let display = |value: f32| {
                    if value <= 0.003_130_8 {
                        value * 12.92
                    } else {
                        1.055 * value.powf(1.0 / 2.4) - 0.055
                    }
                };
                worst = worst.max((display(ours) - display(engine)).abs());
            }
        }
        assert!(worst <= GAMMA_ERROR, "worst {worst}");
    }

    /// On the display's 0-255 scale, as the engine writes it.
    fn shown(texture: [f32; 3], colour: [f32; 4]) -> [f32; 3] {
        let gamma = |linear: f32| {
            if linear <= 0.003_130_8 {
                linear * 12.92
            } else {
                1.055 * linear.powf(1.0 / 2.4) - 0.055
            }
        };
        std::array::from_fn(|channel| texture[channel] * gamma(colour[channel]))
    }

    #[test]
    fn the_ground_is_lit_as_the_original_s_pictures_of_lavastorm_show_it() {
        // The mean of the rock there, by its coverage, and about the baked
        // colour round the arrival.
        let rock = [104.0, 91.0, 86.0];
        let baked = [60, 60, 60, 113];
        let lit = |ambient| {
            let inputs = BaseInputs::new(ambient, [0.08; 3], None);
            let light = Effect::Ground.base_light(baked, inputs, None);
            shown(rock, Effect::Ground.vertex_colour(light, baked))
        };
        let near = |shown: [f32; 3], seen: [f32; 3]| {
            shown.iter().zip(seen).all(|(a, b)| (a - b).abs() < 5.0)
        };
        // Noon, (47, 42, 39), and midnight away from any carried light,
        // (7, 10, 15).
        assert!(
            near(lit([0.9; 3]), [47.0, 42.0, 39.0]),
            "{:?}",
            lit([0.9; 3])
        );
        let night = lit([0.08, 0.08, 76.0 / 255.0]);
        assert!(near(night, [7.0, 10.0, 15.0]), "{night:?}");
    }

    #[test]
    fn the_ground_s_baked_colour_tints_all_its_light() {
        let inputs = BaseInputs::new([0.5; 3], [0.08; 3], None);
        let baked = [255, 51, 0, 51];
        // Full weight on 0.2 of its own, the floor, and twice the ambient by
        // the alpha of 0.2.
        let light = Effect::Ground.base_light(baked, inputs, None);
        assert!(close(light, [0.48, 0.32, 0.28]), "{light:?}");
        let colour = Effect::Ground.vertex_colour(light, baked);
        assert!(close(
            [colour[0], colour[1], colour[2]],
            [
                linear(0.48 * 255.0 / 128.0),
                linear(0.32 * 51.0 / 128.0),
                0.0
            ]
        ));
        // Past full light only the baked colour is left, up to twice over.
        let colour = Effect::Ground.vertex_colour([3.0; 3], baked);
        assert!(close(
            [colour[0], colour[1], colour[2]],
            [linear(255.0 / 128.0), linear(51.0 / 128.0), 0.0]
        ));
    }

    #[test]
    fn a_placed_model_adds_every_light_by_distance_to_its_own() {
        let up = [0.0, 1.0, 0.0];
        let sun = Sunlight {
            rgb: [1.0; 3],
            toward: up,
        };
        let inputs = BaseInputs::new([0.5; 3], [0.08; 3], Some(sun));
        let model = Effect::Model([0.0; 3]);
        let light = model.base_light([51, 0, 0, 51], inputs, Some(up));
        assert!(close(light, [0.58, 0.38, 0.38]), "{light:?}");
        // Its third light fades as the others do; a region's never does.
        let lamp = PassLight {
            position: [0.0, 10.0, 0.0],
            radius: 20.0,
            rgb: [1.0, 0.5, 0.0],
        };
        for slot in 0..SLOTS {
            for effect in [model, Effect::Ground] {
                let add = effect.point_light(slot, &lamp, [0.0; 3], up);
                assert!(close(add, [0.2, 0.1, 0.0]));
            }
        }
        assert!(close(
            Effect::Region.point_light(2, &lamp, [0.0; 3], up),
            [1.0, 0.5, 0.0]
        ));
    }

    #[test]
    fn a_moving_light_changes_no_vertex_more_than_its_bound() {
        let bounds = ([-20.0, 0.0, -20.0], [20.0, 10.0, 20.0]);
        let light = |position| PassLight {
            position,
            radius: 100.0,
            rgb: [1.0, 0.5, 0.0],
        };
        for effect in [Effect::Region, Effect::Ground, Effect::Model([0.0; 3])] {
            for slot in 0..SLOTS {
                for away in [25.0, 40.0, 90.0, 400.0] {
                    for step in [[0.5, 0.0, 0.0], [0.0, 3.0, 0.0], [-4.0, 1.0, 6.0]] {
                        let from = light([away, 5.0, 3.0]);
                        let to =
                            light(std::array::from_fn(|axis| from.position[axis] + step[axis]));
                        let most = effect.most_moved(slot, &from, &to, bounds);
                        for at in [[20.0, 5.0, 3.0], [20.0, 0.0, 20.0], [-20.0, 10.0, -20.0]] {
                            for normal in [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.6, 0.0, 0.8]] {
                                let lit = |light| effect.point_light(slot, light, at, normal)[0];
                                assert!((lit(&from) - lit(&to)).abs() <= most + 1e-6);
                                assert!(lit(&from) <= effect.most_light(slot, &from, bounds));
                            }
                        }
                    }
                }
            }
        }
        // One that passes through the box can change it by anything.
        let through = [light([-30.0, 5.0, 0.0]), light([30.0, 5.0, 0.0])];
        let most = Effect::Ground.most_moved(0, &through[0], &through[1], bounds);
        assert!(most.is_infinite());
    }
}
