//! Titanium light definitions, and zones that aren't `outdoors` drawn as the
//! graphics engine's base and light passes draw them: each vertex's baked
//! light, the zone ambient and the sun by its weight, the floor, and point lights,
//! worked out per vertex here (`zone_light`, `docs/zone-lighting.md`).
use crate::{
    camera::OrbitCamera,
    daylight::{Lighting, outdoors},
    entities::NearbyEntities,
    online::OnlineState,
    scene::Player,
    zone_light::{self, BaseInputs, Effect, PassLight, Sunlight},
};
use bevy::prelude::*;
use eq_client_assets::{
    SurfaceLight,
    lighting::{DayLight, Daytime, PlacedLight, SkyLight},
    spells::{BaseDuration, Mechanics},
};
use eq_client_core::{render_position, world::ClientWorld};
use eq_client_movement::PlayerBody;
use eq_client_state::{ViewerSettings, options::OptionsState, spell_names::SpellNames};
use std::collections::HashMap;

/// How many lights others carry are worked out at once, nearest the camera
/// first (a bound of this client's, not the original's).
const MOST_CARRIED: usize = 8;

/// A placed mesh's world positions and normals, one each per vertex.
pub type Placed = (Vec<[f32; 3]>, Vec<[f32; 3]>);

/// How a scene's meshes were last coloured.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Colouring {
    /// White: the plain textures.
    White,
    /// By the engine's sum at these inputs, or, with Rich Lighting, by the
    /// base alone, which the GPU's per-pixel lights add to (`rich_light`).
    /// The final flag records whether the native-style dynamic passes are on.
    Lit(BaseInputs, bool, bool),
}

impl Colouring {
    /// Whether meshes coloured this way and that can be drawn side by side
    /// without the difference showing.
    fn blends_with(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Lit(from, rich, dynamic), Self::Lit(to, now_rich, now_dynamic)) => {
                (rich, dynamic) == (now_rich, now_dynamic) && from.most_change(to) <= UNSEEN_STEP
            }
            _ => self == other,
        }
    }
}

/// One drawn zone mesh whose vertices the zone light colours.
pub struct LitMesh {
    /// The mesh.
    pub mesh: Handle<Mesh>,
    /// Where its vertices start in the mesh: a still terrain surface is
    /// drawn in a mesh merged with its neighbours, and lit as its own.
    pub offset: usize,
    /// One per vertex: its baked light, or no light of its own and the full
    /// ambient weight (inferred) where the file gives none.
    pub light: Vec<[u8; 4]>,
    /// World positions and normals, for a mesh drawn once in one place,
    /// which the sun and point lights reach. None for a mesh several
    /// placements or a door share: the base light alone (inferred).
    pub placed_at: Option<Placed>,
    /// Which of the engine's effects draws it.
    pub effect: Effect,
    /// Drawn with no light: additive geometry (the engine's alpha path is
    /// unread; inferred), and the lava of an EQG lit by its baked light.
    pub additive: bool,
}

/// What is worked out for a lit mesh: its box, the placed lights that
/// reach it most, its base light at the current inputs, and the lights
/// its colours were last written with.
#[derive(Default)]
struct Worked {
    bounds: Option<([f32; 3], [f32; 3])>,
    placed: Vec<PassLight>,
    /// Which of the scene's drawn meshes it is part of, by number.
    mesh: usize,
    base: Vec<[f32; 3]>,
    assigned: Vec<PassLight>,
}

/// The zone's lights and the meshes they colour, and how they were last
/// coloured.
#[derive(Resource)]
pub struct SceneLights {
    /// The zone they belong to.
    pub zone: String,
    /// The zone's placed lights.
    pub placed: Vec<PlacedLight>,
    /// The installed program's day light tables, when it holds them.
    day: Option<DayLight>,
    /// The colours of the zone's own sky, which the original prefers to the
    /// program's tables, where they are read.
    pub sky: Option<SkyLight>,
    /// Which of the original's effects light the zone.
    pub surface_light: SurfaceLight,
    /// The meshes the zone light colours by vertex.
    pub meshes: Vec<LitMesh>,
    /// The zone's other drawn meshes, which take no vertex light: only Rich
    /// Lighting's per-pixel lights reach them.
    pub plain: Vec<AssetId<Mesh>>,
    worked: Vec<Worked>,
    /// How the meshes were last coloured; None before the first time.
    applied: Option<Colouring>,
    /// The carried lights the meshes were last coloured with.
    carried: Vec<PassLight>,
    /// Which meshes may be written this time as a light moves, by turns.
    turn: usize,
    /// Whether a mesh still waits for its turn.
    waiting: bool,
    /// The small change of light on its way to every mesh.
    spread: Spread,
    /// For a look that reworks the colours after they are written (Better
    /// Water's even light on water): whether every mesh was coloured
    /// afresh, and each part written since, by mesh, start and length.
    /// That look takes them each frame.
    pub fresh: bool,
    /// Whether a change spread over many frames has reached every mesh.
    pub spread_out: bool,
    /// Each part written since, by mesh, start and length.
    pub written: Vec<(AssetId<Mesh>, usize, usize)>,
}

impl SceneLights {
    /// A zone's lights, with no mesh to colour yet.
    #[must_use]
    pub fn new(zone: String, placed: Vec<PlacedLight>, day: Option<&DayLight>) -> Self {
        Self {
            zone,
            placed,
            day: day.copied(),
            sky: None,
            surface_light: SurfaceLight::Classic,
            meshes: Vec::new(),
            plain: Vec::new(),
            worked: Vec::new(),
            applied: None,
            carried: Vec::new(),
            turn: 0,
            waiting: false,
            spread: Spread::default(),
            fresh: false,
            spread_out: false,
            written: Vec::new(),
        }
    }

    /// Works out the box and the placed lights of each mesh.
    fn prepare(&mut self) {
        let placed: Vec<_> = self
            .placed
            .iter()
            .map(|light| PassLight {
                position: light.position,
                radius: light.radius,
                // The light's level scales its colour (inferred).
                rgb: light.rgb.map(|channel| channel * light.level),
            })
            .collect();
        let mut numbers = HashMap::new();
        let mut vertices = Vec::new();
        self.worked = self
            .meshes
            .iter()
            .map(|lit| {
                let bounds = lit
                    .placed_at
                    .as_ref()
                    .and_then(|(positions, _)| bounds(positions));
                let next = numbers.len();
                let mesh = *numbers.entry(lit.mesh.id()).or_insert(next);
                if mesh == vertices.len() {
                    vertices.push(0);
                }
                vertices[mesh] += lit.light.len();
                Worked {
                    bounds,
                    mesh,
                    placed: bounds.map_or_else(Vec::new, |bounds| {
                        taken(lit.effect, bounds, placed.iter().copied())
                    }),
                    ..Worked::default()
                }
            })
            .collect();
        self.spread = Spread::over(&vertices);
        self.applied = None;
    }

    /// Colours the meshes, under the lights people carry. A mesh is written
    /// again when the lights its draw takes change. A change of the zone's own
    /// light too small to see reaches the meshes over [`SPREAD_SECONDS`], of
    /// which `seconds` have passed since the last call; any other reaches
    /// them all now.
    fn colour(
        &mut self,
        meshes: &mut Assets<Mesh>,
        colouring: Colouring,
        carried: Vec<PassLight>,
        tuning: &crate::rich_light::Tuning,
        seconds: f64,
    ) {
        if self.worked.len() != self.meshes.len() {
            self.prepare();
        }
        let (inputs, rich, dynamic) = match colouring {
            Colouring::White => (None, false, false),
            Colouring::Lit(inputs, rich, dynamic) => (Some(inputs), rich, dynamic),
        };
        let refresh = self
            .applied
            .is_none_or(|applied| !applied.blends_with(&colouring));
        if refresh {
            self.spread.stop();
        } else if self.applied != Some(colouring) {
            self.spread.start();
        }
        let spreading = self.spread.left > 0;
        let share = self.spread.share(seconds);
        self.spread_out |= spreading && self.spread.left == 0;
        let moved = self.waiting || carried != self.carried;
        // Nothing a draw takes can have changed: the placed lights stay put.
        if !refresh && !spreading && !moved {
            return;
        }
        self.turn = (self.turn + 1) % TURNS;
        self.waiting = false;
        for (lit, worked) in self.meshes.iter().zip(&mut self.worked) {
            let renew = refresh || share.contains(&worked.mesh);
            if !renew && !moved {
                continue;
            }
            if renew {
                worked.base = match inputs {
                    Some(inputs) if !lit.additive && rich => {
                        let near = match (&lit.placed_at, worked.bounds) {
                            (Some(_), Some(bounds)) => {
                                crate::rich_light::near(&self.placed, bounds, tuning)
                            }
                            _ => Vec::new(),
                        };
                        lit.light
                            .iter()
                            .enumerate()
                            .map(|(index, baked)| {
                                let at = lit
                                    .placed_at
                                    .as_ref()
                                    .map(|(positions, normals)| (positions[index], normals[index]));
                                crate::rich_light::base(
                                    (lit.effect, *baked),
                                    inputs,
                                    at,
                                    &near,
                                    tuning,
                                )
                            })
                            .collect()
                    }
                    Some(inputs) if !lit.additive => lit
                        .light
                        .iter()
                        .enumerate()
                        .map(|(index, baked)| {
                            lit.effect.base_light(*baked, inputs, normal(lit, index))
                        })
                        .collect(),
                    _ => Vec::new(),
                };
            }
            let assigned = match (worked.bounds, worked.base.is_empty()) {
                (Some(bounds), false) if !rich && dynamic => taken(
                    lit.effect,
                    bounds,
                    worked.placed.iter().chain(&carried).copied(),
                ),
                _ => Vec::new(),
            };
            if !renew
                && (assigned == worked.assigned
                    || worked.bounds.is_some_and(|bounds| {
                        most_change(lit.effect, bounds, &worked.assigned, &assigned) <= UNSEEN
                    }))
            {
                continue;
            }
            if !renew && worked.mesh % TURNS != self.turn {
                self.waiting = true;
                continue;
            }
            worked.assigned = assigned;
            if let Some(mut mesh) = meshes.get_mut(&lit.mesh) {
                let colours = colours(lit, worked);
                self.written
                    .push((lit.mesh.id(), lit.offset, colours.len()));
                write_colours(&mut mesh, lit.offset, colours);
            }
        }
        self.fresh |= refresh;
        self.applied = Some(colouring);
        self.carried = carried;
    }

    /// Writes every mesh's colours afresh on the next update, as when a
    /// look that reworked some of them is put away.
    pub fn recolour(&mut self) {
        self.applied = None;
    }
}

/// Whether the zone draws by the Titanium engine's own sum: the
/// installed client is Titanium (or `RoF2`, inferred), the player is in the
/// zone the scene was built for, and the zone isn't [`outdoors`]. The Mac-era
/// engine is unread, and See the World Clearly draws the plain textures.
pub fn interior(
    scene: Option<&SceneLights>,
    world: &ClientWorld,
    settings: &ViewerSettings,
    clearly: bool,
) -> bool {
    !clearly
        && eq_client_state::generations::installed(settings.0.installed_client).interior_light
        && in_scene(scene, world)
        && by_vertex(scene, world)
}

/// Whether the zone's light belongs in its vertices: it isn't [`outdoors`],
/// or it is an EQG whose ground has light baked into it. Such ground is drawn
/// by its baked colour under any sky, so the plain texture is never its look.
pub fn by_vertex(scene: Option<&SceneLights>, world: &ClientWorld) -> bool {
    let eqg = scene.is_some_and(|scene| scene.surface_light == SurfaceLight::Eqg);
    world.sky().is_some_and(|sky| eqg || !outdoors(&sky))
}

/// Whether the player is in the world, in the zone the scene was built for.
pub fn in_scene(scene: Option<&SceneLights>, world: &ClientWorld) -> bool {
    world.connected()
        && world.session_id().is_some()
        && world.pending_transfer().is_none()
        && scene.is_some_and(|scene| scene.zone == world.zone())
}

/// How well the player sees in the dark, worst first.
#[derive(Clone, Copy, Debug, Default, Eq, Ord, PartialEq, PartialOrd)]
pub enum Vision {
    /// No sight in the dark.
    #[default]
    Ordinary,
    /// Infravision.
    Infra,
    /// Ultravision.
    Ultra,
}

/// The playable races checked at eqgame.exe 0x41bf92. Unknown races stay
/// unresolved. Received vision effects can still establish a floor.
fn racial_vision(race: u32) -> Option<Vision> {
    Some(match race {
        1..=3 => Vision::Ordinary,
        4 | 5 | 7..=12 | 128 => Vision::Infra,
        6 | 130 | 330 => Vision::Ultra,
        _ => return None,
    })
}

/// A known active spell's low-light ability, from installed/effective SPAs
/// 65 and 66 (eqgame.exe 0x414913, 0x441295).
fn spell_vision(mechanics: &Mechanics, level: u16, landed: bool) -> Vision {
    if landed
        && matches!(
            mechanics.base_duration(level),
            None | Some(BaseDuration::Ticks(0))
        )
    {
        return Vision::Ordinary;
    }
    mechanics
        .effects
        .iter()
        .filter(|effect| {
            matches!(effect.id, 65 | 66)
                && effect.base_magnitude(level).is_some_and(|value| value != 0)
        })
        .map(|effect| match effect.id {
            65 => Vision::Infra,
            66 => Vision::Ultra,
            _ => Vision::Ordinary,
        })
        .max()
        .unwrap_or_default()
}

/// The player's sight in the dark: the best of their race's and their
/// buffs' (spell effects 65 and 66).
#[must_use]
pub fn observer(world: &ClientWorld, names: Option<&SpellNames>) -> Vision {
    let Some(player) = world
        .player()
        .filter(|_| world.in_world() && !world.is_dead())
    else {
        return Vision::Ordinary;
    };
    let race = world
        .spawn(player.spawn_id)
        .map_or(player.race, |spawn| spawn.state.race);
    let innate = racial_vision(race).unwrap_or_default();
    let Some(names) = names else {
        return innate;
    };
    let slotted = world
        .buffs()
        .slots()
        .into_iter()
        .flat_map(|slots| slots.values())
        .filter_map(|buff| {
            Some(spell_vision(
                names.mechanics(buff.spell_id)?,
                u16::from(buff.caster_level),
                false,
            ))
        });
    let landed = world.buffs().effects().values().filter_map(|effect| {
        Some(spell_vision(
            names.mechanics(u32::from(effect.spell_id))?,
            effect.caster_level,
            true,
        ))
    });
    slotted.chain(landed).fold(innate, Vision::max)
}

/// The zone ambient eqgame.exe 0x441295 picks by the zone header's time
/// type (header offset 424, [0x923b88]):
/// types 1, 2 and 5 follow the day ([`SceneLights::daytime`]; the hour the sky
/// follows is taken as its hour, inferred); type 4 is 0.5 grey and every
/// other type 0.1 grey. Without the day's colours, types 1, 2 and 5 take 0.1
/// grey too. The original takes the sky system's colour before the program's
/// table, and keeps the last sky's while a zone shows none; the table stands
/// in for it in every zone whose sky's colours aren't read
/// (`steady-sun-colour`, see [`sunlight`]).
fn zone_ambient(time_type: u8, now: Option<Daytime>) -> [f32; 3] {
    match (time_type, now) {
        (1 | 2 | 5, Some(now)) => now.ambient,
        (4, _) => [0.5; 3],
        _ => [0.1; 3],
    }
}

/// The minute after 12 AM the light follows: a time not yet given counts as
/// noon.
const fn lit_minute(minute: Option<u16>) -> u16 {
    match minute {
        Some(minute) => minute,
        None => 12 * 60,
    }
}

/// The sun, or the moon by night, as eqgame.exe 0x4437e5 sets it: only for
/// time types 1, 2 and 5, whatever the sky. Its colour is the zone's own
/// sky's where that is read, else the program's grey hourly table (0x78f618). The sun turns a quarter of the way round
/// every six hours, whatever the sky, with the moon opposite (0x4439c0,
/// 0x443c03). Inferred: it is overhead at noon, and the program gives its
/// direction in the frame the engine draws the zone file in, so it rises
/// in the east and sets in the west.
///
/// Labelled departure `steady-sun-colour`: while a zone shows no sky, the
/// original keeps the sun colour of the last zone that did, or black after
/// login. Here the table gives the same light however the player arrived.
fn sunlight(time_type: u8, minute: Option<u16>, now: Option<Daytime>) -> Option<Sunlight> {
    let now = now.filter(|_| matches!(time_type, 1 | 2 | 5))?;
    let turn = (f32::from(lit_minute(minute)) / (24.0 * 60.0) - 0.5) * std::f32::consts::TAU;
    let sun = Vec3::new(0.0, turn.sin(), turn.cos());
    let (up, rgb) = if sun.z < 0.0 {
        (-sun, now.moon)
    } else {
        (sun, now.sun)
    };
    // A sky can give a sun of one part in 255, which no colour shows; as it
    // turned, every vertex of the zone would be written again each minute.
    if rgb.iter().all(|channel| *channel < 0.005) {
        return None;
    }
    Some(Sunlight {
        rgb,
        toward: eq_client_axes::from_wld(up).to_array(),
    })
}

/// The ambient floor eqgame.exe 0x441295 raises the zone ambient to, from
/// the vision globals 0x4917dd sets: 0.08 grey, or the infravision and
/// ultravision colours.
fn floor(vision: Vision) -> [f32; 3] {
    match vision {
        Vision::Ordinary => [0.08; 3],
        Vision::Infra => [65.0 / 255.0, 50.0 / 255.0, 50.0 / 255.0],
        Vision::Ultra => [80.0 / 255.0, 80.0 / 255.0, 120.0 / 255.0],
    }
}

/// The ambient of a zone drawn this way: the zone ambient raised to the floor per
/// channel (0x441295).
pub fn interior_ambient(time_type: u8, vision: Vision, now: Option<Daytime>) -> [f32; 3] {
    let zone = zone_ambient(time_type, now);
    let floor = floor(vision);
    std::array::from_fn(|channel| zone[channel].max(floor[channel]))
}

/// What the program hands the engine for a zone drawn this way: the ambient, the
/// floor as the special ambient's base (0x441295), and the sun (0x4437e5).
///
/// Labelled departure `carried-light-floor`: 0x441295 scales the floor by (1 - fade),
/// where the fade follows the player's own carried light (\[0x698a08\]) by
/// 0.01 a call. The light value's scale isn't read, so the floor applies
/// unscaled. That is brighter than the original only while the player
/// carries a light, and only where the floor clears the base pass's 0.1
/// offset: with infravision or ultravision.
pub fn interior_inputs(
    time_type: u8,
    minute: Option<u16>,
    vision: Vision,
    now: Option<Daytime>,
) -> BaseInputs {
    BaseInputs::new(
        interior_ambient(time_type, vision, now),
        floor(vision),
        sunlight(time_type, minute, now),
    )
}

impl SceneLights {
    /// The sun, moon and ambient at a minute after the sky hour's 12 AM: the
    /// zone's own sky's, else the installed program's.
    pub fn daytime(&self, minute: Option<u16>) -> Option<Daytime> {
        let minute = lit_minute(minute);
        let sky = self.sky.as_ref().map(|sky| sky.at(minute));
        sky.or_else(|| self.day.as_ref().map(|day| day.at(minute)))
    }
}

/// Maps the native ambient onto this renderer's ambient/exposure controls,
/// for what is still lit by Bevy's lights in a zone that isn't outdoors
/// (boats; the zone's own geometry is coloured per vertex instead). Bevy's sun
/// goes out there, by day too: the vertex colours already hold the zone's
/// sun by each vertex's weight, and with Rich Lighting the surfaces would
/// take Bevy's on top of it, halls included.
pub fn adjust(lit: &mut Lighting, vision: Vision, interior: Option<[f32; 3]>, darkness: f32) {
    if let Some(rgb) = interior {
        let peak = rgb.into_iter().fold(0.0_f32, f32::max).max(f32::EPSILON);
        lit.sun.0 = 0.0;
        lit.ambient = (150.0 * peak, rgb.map(|channel| channel / peak));
        // An EQG under a sky holds the hour in its light, so the night isn't
        // graded on top.
        (lit.exposure, lit.temperature, lit.saturation) = (0.0, 0.0, 1.0);
    } else if vision != Vision::Ordinary {
        // Outdoor terrain uses the existing time-of-day grade. Preserve the
        // sky/fog interpolation and apply only a bounded dark-time lift.
        let peak = floor(vision).into_iter().fold(0.0_f32, f32::max);
        lit.exposure += darkness * peak;
        lit.temperature += darkness * if vision == Vision::Infra { 0.05 } else { -0.05 };
    }
}

/// A light a spawn carries, by its type.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lamp {
    /// How far it reaches.
    pub range: f32,
    /// Its colour.
    pub rgb: [f32; 3],
    level: f32,
}

/// Titanium eqgame.exe 0x43746b definitions and 0x439377 default
/// ranges. Unknown types have no projection, including high-bit variants.
pub fn carried(kind: u8) -> Option<Lamp> {
    let warm = [0.996, 0.9412, 0.6274];
    let magic = [0.4, 0.996, 0.996];
    let (range, rgb) = match kind {
        1 => (25.0, warm),
        2 => (100.0, warm),
        3 | 9 => (100.0, magic),
        4 => (150.0, warm),
        5 | 10 => (150.0, magic),
        6 => (200.0, warm),
        7 | 11 => (200.0, magic),
        8 => (400.0, warm),
        12 | 14 => (150.0, [0.5, 0.26, 0.0]),
        13 | 15 => (150.0, [0.16, 0.2, 0.5]),
        _ => return None,
    };
    Some(Lamp {
        range,
        rgb,
        level: 1.0,
    })
}

impl Lamp {
    fn pass(self, position: Vec3) -> PassLight {
        PassLight {
            position: position.to_array(),
            radius: self.range,
            rgb: self.rgb.map(|channel| channel * self.level),
        }
    }
}

/// A draw's light list: the lights within their radius of its box, nearest
/// first, of which the draw takes the first [`zone_light::SLOTS`]. The
/// engine builds these lists before drawing, by a rule not yet read; the
/// range, order and count here are inferred.
fn assign(bounds: ([f32; 3], [f32; 3]), lights: impl Iterator<Item = PassLight>) -> Vec<PassLight> {
    let mut reaching: Vec<_> = lights
        .map(|light| (light.distance_squared(bounds), light))
        .filter(|(squared, light)| *squared <= light.radius * light.radius)
        .collect();
    reaching.sort_by(|a, b| a.0.total_cmp(&b.0));
    reaching
        .into_iter()
        .take(zone_light::SLOTS)
        .map(|(_, light)| light)
        .collect()
}

/// The lights a placed model takes: the strongest where it stands, by radius
/// over squared distance, however far they are (0x1000bb70).
fn strongest(at: [f32; 3], lights: impl Iterator<Item = PassLight>) -> Vec<PassLight> {
    let score = |light: &PassLight| light.radius / light.distance_squared((at, at));
    let mut lights: Vec<_> = lights.collect();
    lights.sort_by(|a, b| score(b).total_cmp(&score(a)));
    lights.truncate(zone_light::SLOTS);
    lights
}

/// The lights a mesh's draw takes, of those offered. Lights too far to change
/// a colour are left out once they have taken their slots, so that one
/// carried far off doesn't have every model written again as it moves.
fn taken(
    effect: Effect,
    bounds: ([f32; 3], [f32; 3]),
    lights: impl Iterator<Item = PassLight>,
) -> Vec<PassLight> {
    match effect {
        Effect::Region | Effect::Ground => assign(bounds, lights),
        Effect::Model(at) => {
            let mut lights = strongest(at, lights);
            lights.retain(|light| {
                light.distance_squared(bounds) < 25.0 * light.radius * light.radius
            });
            lights
        }
    }
}

/// A mesh a carried light moves near is written once in this many frames, by
/// turns, so that one frame doesn't pay for them all. A runner covers less
/// than a unit in a frame, too little to see one mesh behind the next.
const TURNS: usize = 2;

/// The most a vertex's light may differ from what a fresh writing would give
/// it: two steps of 255.
const UNSEEN: f32 = 2.0 / 255.0;

/// The most a change of the zone's light may come to for some meshes to show
/// it before others: eight steps of 255. A minute of the game's day changes it
/// by a step or two.
const UNSEEN_STEP: f32 = 8.0 / 255.0;

/// How long a change of the zone's light takes to reach every mesh. The sun
/// turns with each minute of the game's day, which is three seconds long, and
/// a zone's colours are too many to write and send to the graphics card in
/// one frame.
const SPREAD_SECONDS: f64 = 2.0;

/// A change of light on its way to a scene's drawn meshes, a few each frame,
/// going round them by number.
#[derive(Default)]
struct Spread {
    /// How long each mesh takes, by its share of the scene's vertices.
    seconds: Vec<f64>,
    /// The mesh whose turn is next.
    next: usize,
    /// How many meshes the change has yet to reach.
    left: usize,
    /// The time not yet spent on a mesh, or below zero, spent ahead.
    time: f64,
}

impl Spread {
    /// Nothing on its way yet, over meshes of this many vertices.
    fn over(vertices: &[usize]) -> Self {
        let share = |count: usize| f64::from(u32::try_from(count).unwrap_or(u32::MAX));
        let all = share(vertices.iter().sum::<usize>().max(1));
        Self {
            seconds: vertices
                .iter()
                .map(|count| SPREAD_SECONDS * share(*count) / all)
                .collect(),
            ..Self::default()
        }
    }

    /// A change sets out. One still on its way gives way to it, and the
    /// meshes it had yet to reach come first.
    fn start(&mut self) {
        self.left = self.seconds.len();
    }

    /// No change is on its way any more.
    fn stop(&mut self) {
        (self.left, self.time) = (0, 0.0);
    }

    /// The meshes the change reaches as this much time passes.
    fn share(&mut self, seconds: f64) -> Vec<usize> {
        let mut share = Vec::new();
        self.time += seconds;
        while self.left > 0 && self.time > 0.0 {
            share.push(self.next);
            self.time -= self.seconds[self.next];
            self.next = (self.next + 1) % self.seconds.len();
            self.left -= 1;
        }
        if self.left == 0 {
            self.stop();
        }
        share
    }
}

/// The most the light on a vertex in a draw's box can have changed since its
/// colours were written. A carried light moves every frame, and each writing
/// sends the whole mesh to the graphics card again.
fn most_change(
    effect: Effect,
    bounds: ([f32; 3], [f32; 3]),
    written: &[PassLight],
    now: &[PassLight],
) -> f32 {
    (0..written.len().max(now.len()))
        .map(|slot| match (written.get(slot), now.get(slot)) {
            (Some(from), Some(to)) if (from.radius, from.rgb) == (to.radius, to.rgb) => {
                effect.most_moved(slot, from, to, bounds)
            }
            (from, to) => [from, to]
                .into_iter()
                .flatten()
                .map(|light| effect.most_light(slot, light, bounds))
                .sum(),
        })
        .sum()
}

fn bounds(positions: &[[f32; 3]]) -> Option<([f32; 3], [f32; 3])> {
    let (first, rest) = positions.split_first()?;
    Some(rest.iter().fold((*first, *first), |(low, high), point| {
        (
            std::array::from_fn(|axis| low[axis].min(point[axis])),
            std::array::from_fn(|axis| high[axis].max(point[axis])),
        )
    }))
}

/// The lights the player and others nearby carry, nearest the camera first
/// for others. `ShowDynamicLights` is on by default (eqgame.exe 0x4a3341).
pub fn carried_lights(
    world: &ClientWorld,
    nearby: &NearbyEntities,
    eye: Vec3,
    own: (Vec3, f32),
    transforms: &Query<&Transform, (Without<OrbitCamera>, Without<Player>)>,
) -> Vec<PassLight> {
    let mut lights = Vec::new();
    let Some(player) = world.player() else {
        return lights;
    };
    if world.is_dead() {
        return lights;
    }
    let inventory = world.inventory();
    let light = if inventory.received() {
        inventory.titanium_carried_light()
    } else {
        Some(player.appearance.light)
    };
    if let Some(lamp) = light.and_then(carried) {
        lights.push(lamp.pass(own.0 + Vec3::Y * own.1 * 0.65));
    }
    let mut others: Vec<_> = nearby
        .rendered
        .iter()
        .filter_map(|(id, entity)| {
            let spawn = &world.spawn(*id)?.state;
            if !world.can_see(spawn) {
                return None;
            }
            let lamp = carried(spawn.appearance.light)?;
            let base = transforms.get(*entity).ok().map_or_else(
                || Vec3::from_array(render_position(spawn.position)),
                |pose| pose.translation,
            );
            let point = base + Vec3::Y * spawn.size.max(2.0) * 0.65;
            Some((eye.distance(point), lamp.pass(point)))
        })
        .collect();
    others.sort_by(|a, b| a.0.total_cmp(&b.0));
    lights.extend(
        others
            .into_iter()
            .take(MOST_CARRIED)
            .map(|(_, light)| light),
    );
    lights
}

/// Writes a lit mesh's colours into its part of the drawn mesh, which
/// starts white where nothing has written it yet.
fn write_colours(mesh: &mut Mesh, offset: usize, colours: Vec<[f32; 4]>) {
    let count = mesh.count_vertices();
    // A mesh of its own takes its colours whole.
    if offset == 0 && colours.len() >= count {
        mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, colours);
        return;
    }
    if !matches!(
        mesh.attribute(Mesh::ATTRIBUTE_COLOR),
        Some(bevy::mesh::VertexAttributeValues::Float32x4(all)) if all.len() == count
    ) {
        mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, vec![[1.0; 4]; count]);
    }
    if let Some(bevy::mesh::VertexAttributeValues::Float32x4(all)) =
        mesh.attribute_mut(Mesh::ATTRIBUTE_COLOR)
        && let Some(part) = all.get_mut(offset..offset + colours.len())
    {
        part.copy_from_slice(&colours);
    }
}

/// A mesh's vertex colours: its base light and its draw's lights.
fn colours(lit: &LitMesh, worked: &Worked) -> Vec<[f32; 4]> {
    if worked.base.is_empty() {
        return vec![[1.0; 4]; lit.light.len()];
    }
    worked
        .base
        .iter()
        .enumerate()
        .map(|(index, base)| {
            let mut light = *base;
            if let Some((positions, normals)) = &lit.placed_at {
                for (slot, pass) in worked.assigned.iter().enumerate() {
                    let add = lit
                        .effect
                        .point_light(slot, pass, positions[index], normals[index]);
                    light = std::array::from_fn(|channel| light[channel] + add[channel]);
                }
            }
            lit.effect.vertex_colour(light, lit.light[index])
        })
        .collect()
}

type Positions<'w, 's> = (
    Query<'w, 's, &'static Transform, (With<OrbitCamera>, Without<Player>)>,
    Query<'w, 's, (&'static Transform, &'static PlayerBody), (With<Player>, Without<OrbitCamera>)>,
    Query<'w, 's, &'static Transform, (Without<OrbitCamera>, Without<Player>)>,
);

/// The way a mesh's vertex faces, where the mesh is drawn in one place.
fn normal(lit: &LitMesh, index: usize) -> Option<[f32; 3]> {
    lit.placed_at.as_ref().map(|(_, normals)| normals[index])
}

/// Colours the zone's meshes as the engine's single-pass effects light
/// them, or white when the zone isn't drawn so. The base light is worked
/// out once per zone and input; a mesh is rewritten when the lights its
/// draw takes change, as when a carried light moves near it.
#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
pub fn update(
    online: Res<OnlineState>,
    settings: Res<ViewerSettings>,
    options: Res<OptionsState>,
    names: Option<Res<SpellNames>>,
    scene: Option<ResMut<SceneLights>>,
    nearby: Res<NearbyEntities>,
    (eye, player, transforms): Positions,
    mut meshes: ResMut<Assets<Mesh>>,
    tuning: Option<Res<crate::rich_light::Tuning>>,
    (real, time): (eq_client_state::real_clock::RealClock, Res<Time>),
) {
    let tuning = tuning.map_or_else(crate::rich_light::Tuning::default, |tuning| *tuning);
    let world = online.world();
    let clearly = options.options.qol.on(eq_client_core::qol::Fix::ClearView);
    let Some(mut scene) = scene else {
        return;
    };
    // Rich Lighting is this client's own look, so it lights a zone that
    // isn't outdoors on any installed client, the Mac-era one too.
    let rich_on = !clearly
        && options
            .options
            .qol
            .on(eq_client_core::qol::Fix::RichLighting);
    let lit = interior(Some(&scene), world, &settings, clearly)
        || (rich_on && in_scene(Some(&scene), world) && by_vertex(Some(&scene), world));
    let rich = lit && rich_on;
    let dynamic = options.options.presentation.advanced_lighting;
    let inputs = world.sky().filter(|_| lit).map(|sky| {
        let minute = crate::daylight::sky_minute(
            settings.0.installed_client.clock(),
            eq_client_core::zones::number(world.zone()),
            world.game_time(real.now()),
        );
        interior_inputs(
            sky.time_type,
            minute,
            observer(world, names.as_deref()),
            scene.daytime(minute),
        )
    });
    // With Rich Lighting the GPU lights each pixel; the colours hold the
    // base alone and no carried light rewrites them.
    let carried = match (inputs.filter(|_| !rich && dynamic), player.single()) {
        (Some(_), Ok((own, body))) => {
            let eye = eye
                .single()
                .map_or(own.translation, |camera| camera.translation);
            carried_lights(
                world,
                &nearby,
                eye,
                (own.translation, body.height),
                &transforms,
            )
        }
        _ => Vec::new(),
    };
    let colouring = inputs.map_or(Colouring::White, |inputs| {
        Colouring::Lit(inputs, rich, dynamic)
    });
    scene.colour(
        &mut meshes,
        colouring,
        carried,
        &tuning,
        time.delta_secs_f64(),
    );
}

#[cfg(test)]
mod tests;
