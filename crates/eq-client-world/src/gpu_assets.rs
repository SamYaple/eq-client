//! Converts decoded asset data into Bevy images, meshes and materials.
mod texture_cache;
mod zone_textures;
use crate::staged::Store;
use bevy::asset::RenderAssetUsages;
use bevy::image::{
    CompressedImageFormatSupport, CompressedImageFormats, ImageAddressMode, ImageSampler,
    ImageSamplerDescriptor,
};
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, Face, TextureDimension, TextureFormat};
use eq_client_assets::{
    BlendOpacity, BlockFormat, MaterialMode, ObjectMaterial, TerrainMaterial, TextureAnimation,
    ZonePrimitive,
};
use image::{RgbaImage, imageops::FilterType};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
pub use texture_cache::{ZoneCache, prepared_texture_bytes};
pub(crate) use texture_cache::{load_keyed_zone, load_zone, publish_zone, zone_cache_key};
pub use zone_textures::{ZoneGraphics, ZoneTextures};
/// A zone texture's images, as drawn and as masked.
pub struct TextureImages {
    opaque: Handle<Image>,
    masked: Handle<Image>,
}

// Opaque and masked draws can share an image until a replacement texture
// introduces a colour key. Choose again from the authored draw mode.
fn uses_mask(mode: MaterialMode) -> bool {
    match mode {
        MaterialMode::Masked | MaterialMode::Additive => true,
        MaterialMode::Opaque | MaterialMode::Blended(_) => false,
    }
}

impl TextureImages {
    pub(crate) fn for_draw(&self, mode: MaterialMode) -> Handle<Image> {
        if uses_mask(mode) {
            self.masked.clone()
        } else {
            self.opaque.clone()
        }
    }
}

/// Texture swaps belong to the drawn terrain entity, so leaving a zone drops
/// its animation and image handles together with its material.
#[derive(Component)]
pub struct TerrainAnimation {
    frames: Vec<Handle<Image>>,
    /// A terrain surface's material for each frame, made with the zone: the
    /// surface swaps between them, and none of them changes. The renderer
    /// prepares a changed material again, and hundreds of surfaces animate
    /// in a zone like Qeynos. Empty for an object, whose shared material
    /// takes each frame's image instead.
    materials: Vec<Handle<StandardMaterial>>,
    frame_millis: std::num::NonZeroU32,
    elapsed: std::time::Duration,
    next_frame_millis: u128,
    skip_frames: bool,
    frame: usize,
}

impl TerrainAnimation {
    /// An animation through `frames`, a frame each second.
    ///
    /// # Panics
    ///
    /// Never: a second is a nonzero frame time.
    #[cfg(any(test, feature = "testing"))]
    #[must_use]
    pub fn testing(frames: Vec<Handle<Image>>) -> Self {
        Self {
            frames,
            materials: Vec::new(),
            frame_millis: std::num::NonZeroU32::new(1000).unwrap(),
            elapsed: std::time::Duration::ZERO,
            next_frame_millis: 1000,
            skip_frames: false,
            frame: 0,
        }
    }

    /// Steps the clock, giving the frame it moves to.
    fn advance(&mut self, delta: std::time::Duration) -> Option<usize> {
        self.elapsed = self.elapsed.saturating_add(delta);
        let now = self.elapsed.as_millis();
        if now <= self.next_frame_millis {
            return None;
        }
        let interval = u128::from(self.frame_millis.get());
        // The Titanium and EQMac graphics libraries' terrain material tick
        // advances once unless the texture permits skipping (program read).
        // The deadline comparison is strict.
        let steps = if self.skip_frames {
            let late = now - self.next_frame_millis;
            let steps = if late > interval * 16 {
                late / interval + 1
            } else {
                late.div_ceil(interval)
            };
            self.next_frame_millis = self.next_frame_millis.saturating_add(steps * interval);
            steps
        } else {
            self.next_frame_millis = now.saturating_add(interval);
            1
        };
        let frame = (self.frame as u128 + steps) % self.frames.len() as u128;
        let frame = usize::try_from(frame).ok()?;
        if frame == self.frame {
            return None;
        }
        self.frame = frame;
        Some(frame)
    }
}

/// A zone-owned timer drives the shared object material and its reflected copy.
/// Sharing their phase is an inferred presentation choice until native object
/// phase ownership is read.
#[derive(Component)]
pub struct ObjectAnimation {
    animation: TerrainAnimation,
    targets: Vec<Handle<StandardMaterial>>,
}

impl ObjectAnimation {
    pub(crate) fn targets(&self) -> impl Iterator<Item = AssetId<StandardMaterial>> + '_ {
        self.targets.iter().map(Handle::id)
    }

    #[cfg(test)]
    pub(crate) fn testing(frames: Vec<Handle<Image>>, target: Handle<StandardMaterial>) -> Self {
        Self {
            animation: TerrainAnimation::testing(frames),
            targets: vec![target],
        }
    }

    /// Reflection changes culling alone; both materials take each frame together.
    pub fn include_mirrored(
        &mut self,
        mirrored: &HashMap<AssetId<StandardMaterial>, Handle<StandardMaterial>>,
    ) {
        if let Some(material) = mirrored.get(&self.targets[0].id()) {
            self.targets.push(material.clone());
        }
    }
}

/// The shared meshes/materials and their timers for one zone object model.
pub struct ObjectDraws {
    /// The model's drawn parts.
    pub primitives: crate::doors::Primitives,
    /// Its texture animations.
    pub animations: Vec<ObjectAnimation>,
}

/// One terrain primitive's draw: the authored material and optional
/// animation, and the mesh it is drawn in, which surfaces merged with it
/// share.
pub struct TerrainDraw {
    /// The mesh it is drawn in.
    pub mesh: Handle<Mesh>,
    /// Its authored material.
    pub material: Handle<StandardMaterial>,
    /// Its texture animation, if any.
    pub animation: Option<TerrainAnimation>,
    /// Where its vertices start in the mesh: 0 for a mesh of its own.
    pub offset: usize,
    /// Whether it spawns the mesh's entity: the first of a merged mesh's
    /// surfaces does, the rest are drawn by it.
    pub spawn: bool,
}

/// The side of a square cell on the ground in which still terrain surfaces
/// of one material merge into one mesh, in world units. Each merged mesh is
/// one entity the renderer culls, prepares and draws, instead of one per
/// surface; a smaller cell keeps the mesh a carried light rewrites small.
pub const TERRAIN_CELL: f32 = 256.0;

/// The surfaces a merged mesh holds: one material, one kind (see
/// [`create_merged_terrain`]), one animation and one cell.
type Group = (AssetId<StandardMaterial>, u8, u64, i32, i32);

/// Terrain materials by what makes one: the blend, the texture and, when
/// authored, the sides. Surfaces alike share a material, as do the frames
/// of animated surfaces alike.
type TerrainMaterials =
    HashMap<(MaterialMode, Option<usize>, Option<bool>), Handle<StandardMaterial>>;

/// Builds terrain using the material's own sidedness. Opposite-wound faces
/// may occupy the same plane: each is visible only from its authored side.
/// Keep the existing behavior for callers without source material metadata.
#[cfg(test)]
pub fn create_terrain_primitives(
    primitives: Vec<ZonePrimitive>,
    authored: &[TerrainMaterial],
    texture_images: &[TextureImages],
    meshes: &mut impl Store<Mesh>,
    materials: &mut impl Store<StandardMaterial>,
) -> Vec<TerrainDraw> {
    create_merged_terrain(
        primitives,
        authored,
        (&[], None),
        texture_images,
        (meshes, materials),
    )
}

/// What a terrain primitive is drawn in: a mesh of its own, or a part of
/// its group's, from a vertex on.
enum Geometry {
    Own(ZonePrimitive),
    Part(Group, usize),
}

/// Builds terrain using the material's own sidedness, merging the opaque or
/// masked surfaces of one material and one animation in each `cell` into
/// one mesh: surfaces that flip through the same frames at the same pace
/// stay in step, so one of them can animate them all.
///
/// `kinds[i]` is 0 for ordinary terrain; any other value marks primitive
/// `i` as the top of a liquid (Better Water dresses each kind alike), which
/// merges only with surfaces of its own kind, in any blend. Other blended
/// and additive surfaces stay apart: they are sorted by distance, and a
/// merged mesh sorts as one. A liquid's sheets in a cell lie level side by
/// side, so sorting them as one changes nothing seen.
/// The draws come back one per drawn primitive, in order.
///
/// # Panics
///
/// When a zone's merged vertices overflow a `u32` index.
pub fn create_merged_terrain(
    primitives: Vec<ZonePrimitive>,
    authored: &[TerrainMaterial],
    (kinds, cell): (&[u8], Option<f32>),
    texture_images: &[TextureImages],
    (meshes, materials): (&mut impl Store<Mesh>, &mut impl Store<StandardMaterial>),
) -> Vec<TerrainDraw> {
    let mut shared = TerrainMaterials::new();
    let mut material = |mode, texture: Option<usize>, sides| {
        let texture = texture.filter(|index| texture_images.get(*index).is_some());
        shared
            .entry((mode, texture, sides))
            .or_insert_with(|| {
                let texture = texture.and_then(|index| texture_images.get(index));
                let material = create_material(mode, texture, materials, true);
                if let Some(double_sided) = sides {
                    let mut value = materials
                        .get_mut(material.id())
                        .expect("just added material");
                    value.double_sided = double_sided;
                    value.cull_mode = (!double_sided).then_some(Face::Back);
                }
                material
            })
            .clone()
    };
    let drawn: Vec<Unmerged> = primitives
        .into_iter()
        .enumerate()
        .filter(|(_, primitive)| drawn(primitive))
        .map(|(index, primitive)| {
            let (mode, texture) = (primitive.material_mode, primitive.texture);
            let source = authored.get(index);
            let sides = source.map(|source| source.double_sided);
            let animation = source
                .and_then(|source| source.animation.as_ref())
                .and_then(|source| {
                    let frames = frame_images(source, mode, texture_images)?;
                    Some(TerrainAnimation {
                        frames,
                        materials: source
                            .frames
                            .iter()
                            .map(|frame| material(mode, Some(*frame), sides))
                            .collect(),
                        ..TerrainAnimation::starting(source)
                    })
                });
            let material = animation.as_ref().map_or_else(
                || material(mode, texture, sides),
                |animation| animation.materials[0].clone(),
            );
            let kind = kinds.get(index).copied().unwrap_or(0);
            let group = cell
                .filter(|_| {
                    source.is_none_or(|source| source.blend.is_none())
                        && (kind != 0
                            || matches!(mode, MaterialMode::Opaque | MaterialMode::Masked))
                        && primitive.normals.len() == primitive.positions.len()
                        && primitive.texture_coordinates.len() == primitive.positions.len()
                })
                .map(|cell| {
                    let (x, z) = centre(&primitive.positions);
                    #[allow(clippy::cast_possible_truncation)] // Zone coordinates.
                    let at = ((x / cell).floor() as i32, (z / cell).floor() as i32);
                    let motion = animation.as_ref().map_or(0, TerrainAnimation::pace);
                    (material.id(), kind, motion, at.0, at.1)
                });
            (primitive, material, animation, group)
        })
        .collect();
    merge(drawn, meshes)
}

/// A drawn terrain primitive before it is merged: its geometry, material,
/// animation, and the group it may merge in.
type Unmerged = (
    ZonePrimitive,
    Handle<StandardMaterial>,
    Option<TerrainAnimation>,
    Option<Group>,
);

/// Merges each group of more than one surface into one mesh, and gives the
/// rest meshes of their own; one draw per surface, in order.
fn merge(drawn: Vec<Unmerged>, meshes: &mut impl Store<Mesh>) -> Vec<TerrainDraw> {
    let mut members: HashMap<Group, usize> = HashMap::new();
    for (_, _, _, group) in &drawn {
        if let Some(group) = group {
            *members.entry(*group).or_default() += 1;
        }
    }
    let mut merged: HashMap<Group, ZonePrimitive> = HashMap::new();
    let placed: Vec<_> = drawn
        .into_iter()
        .map(|(primitive, material, animation, group)| {
            let geometry = match group.filter(|group| members[group] > 1) {
                Some(group) => {
                    let whole = merged.entry(group).or_insert_with(|| ZonePrimitive {
                        positions: Vec::new(),
                        normals: Vec::new(),
                        texture_coordinates: Vec::new(),
                        indices: Vec::new(),
                        texture: primitive.texture,
                        material_mode: primitive.material_mode,
                        light: Vec::new(),
                    });
                    let offset = whole.positions.len();
                    let base = u32::try_from(offset).expect("a zone's vertices fit a u32 index");
                    whole
                        .indices
                        .extend(primitive.indices.iter().map(|index| index + base));
                    whole.positions.extend(primitive.positions);
                    whole.normals.extend(primitive.normals);
                    whole
                        .texture_coordinates
                        .extend(primitive.texture_coordinates);
                    Geometry::Part(group, offset)
                }
                None => Geometry::Own(primitive),
            };
            (geometry, material, animation)
        })
        .collect();
    // Kept in the main world too, where the zone light colours their
    // vertices.
    let merged: HashMap<Group, Handle<Mesh>> = merged
        .into_iter()
        .map(|(group, whole)| {
            (
                group,
                meshes.add(create_mesh(whole, RenderAssetUsages::default())),
            )
        })
        .collect();
    placed
        .into_iter()
        .map(|(geometry, material, animation)| {
            let (mesh, offset) = match geometry {
                Geometry::Own(primitive) => (
                    meshes.add(create_mesh(primitive, RenderAssetUsages::default())),
                    0,
                ),
                Geometry::Part(group, offset) => (merged[&group].clone(), offset),
            };
            TerrainDraw {
                mesh,
                material,
                animation,
                offset,
                spawn: offset == 0,
            }
        })
        .collect()
}

/// The middle of a surface's box on the ground.
fn centre(positions: &[[f32; 3]]) -> (f32, f32) {
    let (low, high) = positions.iter().fold(
        ([f32::INFINITY; 2], [f32::NEG_INFINITY; 2]),
        |(low, high), position| {
            (
                [low[0].min(position[0]), low[1].min(position[2])],
                [high[0].max(position[0]), high[1].max(position[2])],
            )
        },
    );
    (
        f32::midpoint(low[0], high[0]),
        f32::midpoint(low[1], high[1]),
    )
}

/// An animated surface's plain material: drawn, or parked while Rich
/// Lighting draws the surface.
type AnimatedSurface = AnyOf<(
    &'static mut MeshMaterial3d<StandardMaterial>,
    &'static mut crate::rich_light::Parked,
)>;

/// The sequence's images in the draw's blend mode, when it has more than
/// one frame and every image is there.
fn frame_images(
    source: &TextureAnimation,
    mode: MaterialMode,
    texture_images: &[TextureImages],
) -> Option<Vec<Handle<Image>>> {
    let frames: Option<Vec<_>> = source
        .frames
        .iter()
        .map(|index| {
            texture_images
                .get(*index)
                .map(|images| images.for_draw(mode))
        })
        .collect();
    frames.filter(|frames| frames.len() > 1)
}

impl TerrainAnimation {
    /// The sequence's clock at its first frame, with no frames yet.
    /// What keeps two animated surfaces in step: their frames' materials,
    /// how long each frame shows and whether frames are skipped; never 0,
    /// which is a still surface's.
    fn pace(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        for material in &self.materials {
            material.id().hash(&mut hasher);
        }
        self.frame_millis.hash(&mut hasher);
        self.skip_frames.hash(&mut hasher);
        hasher.finish().max(1)
    }

    fn starting(source: &TextureAnimation) -> Self {
        Self {
            frames: Vec::new(),
            materials: Vec::new(),
            frame_millis: source.frame_millis,
            elapsed: std::time::Duration::ZERO,
            next_frame_millis: u128::from(source.frame_millis.get()),
            skip_frames: source.skip_frames,
            frame: 0,
        }
    }
}

/// Realizes the complete sequence in the draw's blend mode and starts the
/// object's shared material at its first frame. Missing images keep the
/// existing still material.
fn material_animation(
    source: &TextureAnimation,
    mode: MaterialMode,
    texture_images: &[TextureImages],
    material: &Handle<StandardMaterial>,
    materials: &mut impl Store<StandardMaterial>,
) -> Option<TerrainAnimation> {
    let frames = frame_images(source, mode, texture_images)?;
    materials.get_mut(material.id())?.base_color_texture = Some(frames[0].clone());
    Some(TerrainAnimation {
        frames,
        ..TerrainAnimation::starting(source)
    })
}

/// A terrain primitive's full-colour texture frames, in animation order,
/// and how long each shows: the still texture alone, and no length, when
/// it doesn't animate. Better Water draws from these whatever the
/// primitive's own blend, so water cut out by a colour key shows whole.
pub fn opaque_frames(
    texture: Option<usize>,
    authored: Option<&TerrainMaterial>,
    texture_images: &[TextureImages],
) -> (Vec<Handle<Image>>, Option<std::num::NonZeroU32>) {
    let animated = authored
        .and_then(|source| source.animation.as_ref())
        .and_then(|animation| {
            frame_images(animation, MaterialMode::Opaque, texture_images)
                .map(|frames| (frames, Some(animation.frame_millis)))
        });
    animated.unwrap_or_else(|| {
        (
            texture
                .and_then(|index| texture_images.get(index))
                .map(|images| images.for_draw(MaterialMode::Opaque))
                .into_iter()
                .collect(),
            None,
        )
    })
}

/// Moves each animated terrain surface to its material for the frame its
/// WLD animation advanced to; the materials keep the alpha mode, color,
/// sidedness and depth behavior of the surface.
pub fn animate_terrain(
    time: Res<Time>,
    mut terrain: Query<(AnimatedSurface, &mut TerrainAnimation)>,
) {
    for ((drawn, parked), mut animation) in &mut terrain {
        let Some(material) = animation
            .advance(time.delta())
            .and_then(|frame| animation.materials.get(frame).cloned())
        else {
            continue;
        };
        // A surface Rich Lighting draws keeps its plain material parked,
        // which its rich one follows.
        let mut current = match (drawn, parked) {
            (Some(drawn), _) => drawn.map_unchanged(|drawn| &mut drawn.0),
            (None, Some(parked)) => parked.map_unchanged(|parked| &mut parked.0),
            (None, None) => continue,
        };
        current.set_if_neq(material);
    }
}

/// Advances each shared object material once, whatever its placement count.
pub fn animate_objects(
    time: Res<Time>,
    mut objects: Query<&mut ObjectAnimation>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    for mut object in &mut objects {
        if let Some(frame) = object.animation.advance(time.delta()) {
            let image = object.animation.frames[frame].clone();
            for handle in &object.targets {
                if let Some(mut material) = materials.get_mut(handle) {
                    material.base_color_texture = Some(image.clone());
                }
            }
        }
    }
}

/// Builds and stores a model's textures as images. `kind` names them in GPU
/// memory reports, such as the counters'.
#[must_use]
pub fn create_texture_images(
    textures: Vec<eq_client_assets::ZoneTexture>,
    kind: &'static str,
    images: &mut impl Store<Image>,
) -> Vec<TextureImages> {
    BuiltTextures::of(textures, kind).store(images)
}

/// Which textures a masked or additive draw shows, directly or as a frame
/// of its texture animation: the only ones whose masked image is ever drawn.
pub fn masked_texture_use<'a>(
    texture_count: usize,
    draws: impl IntoIterator<Item = (&'a ZonePrimitive, Option<&'a TextureAnimation>)>,
) -> Vec<bool> {
    let mut used = vec![false; texture_count];
    for (primitive, animation) in draws {
        if !uses_mask(primitive.material_mode) {
            continue;
        }
        let frames = animation.map(|animation| animation.frames.as_slice());
        for index in primitive.texture.iter().chain(frames.unwrap_or_default()) {
            if let Some(used) = used.get_mut(*index) {
                *used = true;
            }
        }
    }
    used
}

/// Textures as images with their mip chains, each with its masked copy where
/// that differs, not yet stored. Making them takes long enough to stall a
/// frame, so the job that reads the textures does it.
#[derive(Default)]
pub struct BuiltTextures(Vec<(Image, Option<Image>)>);

impl BuiltTextures {
    /// Any model's textures. `kind` names them in GPU memory reports, such as
    /// the counters'.
    #[must_use]
    pub fn of(textures: Vec<eq_client_assets::ZoneTexture>, kind: &'static str) -> Self {
        Self::masking(textures, kind, None)
    }

    /// As [`Self::of`], but a texture that `masked_use` marks as never drawn
    /// masked shares its drawn image as its masked one.
    #[must_use]
    pub fn masking(
        textures: Vec<eq_client_assets::ZoneTexture>,
        kind: &'static str,
        masked_use: Option<&[bool]>,
    ) -> Self {
        let named = |mut image: Image| {
            image.texture_descriptor.label = Some(kind);
            image
        };
        // Zone textures that came as DXT blocks go to the GPU as blocks, a
        // quarter to an eighth of their decoded size, when it takes BC.
        let use_blocks = masked_use.is_some() && BC_TEXTURES.load(Ordering::Relaxed);
        // Mip chains (and encoding them) are most of a zone's load time with an
        // HD pack, and each texture's is its own, so they're built in parallel.
        Self(map_in_parallel(textures, |index, texture| {
            // A texture without a key (every DDS, most BMPs) masks by its
            // own alpha alone, so its masked image is its drawn one.
            let keyed = |pixel: &[u8; 4]| {
                texture.color_key.is_some_and(|key| pixel[..3] == key) && pixel[3] != 0
            };
            // A zone draws only a few dozen of its hundreds of textures masked,
            // and many textures have no texel the key would clear. The rest
            // draw the same either way, so one image serves both and the
            // texture's memory isn't paid twice.
            let drawn_masked =
                masked_use.is_none_or(|used| used.get(index).copied().unwrap_or(true));
            let needs_mask = drawn_masked && texture.rgba8.as_chunks::<4>().0.iter().any(keyed);
            let masked_pixels = needs_mask.then(|| {
                let mut pixels = texture.rgba8.clone();
                for pixel in pixels.as_chunks_mut::<4>().0 {
                    if keyed(pixel) {
                        pixel[3] = 0;
                    }
                }
                pixels
            });
            let masked =
                masked_pixels.map(|pixels| create_image(texture.width, texture.height, pixels));
            let opaque = match texture.compressed.as_ref().filter(|_| use_blocks) {
                Some(compressed) => create_compressed_image(&texture, compressed),
                None => create_image(texture.width, texture.height, texture.rgba8),
            };
            (named(opaque), masked.map(named))
        }))
    }

    /// Stores the images, in the textures' order.
    pub fn store(self, images: &mut impl Store<Image>) -> Vec<TextureImages> {
        self.0
            .into_iter()
            .map(|(opaque, masked)| {
                let opaque = images.add(opaque);
                let masked = masked.map_or_else(|| opaque.clone(), |masked| images.add(masked));
                TextureImages { opaque, masked }
            })
            .collect()
    }
}

/// `work` over `items` with their indices, on as many threads as the machine
/// has, keeping the items' order.
fn map_in_parallel<T: Send, U: Send>(items: Vec<T>, work: impl Fn(usize, T) -> U + Sync) -> Vec<U> {
    let threads = std::thread::available_parallelism()
        .map_or(1, std::num::NonZeroUsize::get)
        .min(items.len());
    if threads <= 1 {
        return items
            .into_iter()
            .enumerate()
            .map(|(index, item)| work(index, item))
            .collect();
    }
    let per_thread = items.len().div_ceil(threads);
    let mut shares: Vec<Vec<(usize, T)>> = (0..threads).map(|_| Vec::new()).collect();
    for (index, item) in items.into_iter().enumerate() {
        shares[index / per_thread].push((index, item));
    }
    let work = &work;
    std::thread::scope(|scope| {
        let workers: Vec<_> = shares
            .into_iter()
            .map(|share| {
                scope.spawn(move || {
                    share
                        .into_iter()
                        .map(|(index, item)| work(index, item))
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        workers
            .into_iter()
            .flat_map(|worker| worker.join().expect("a texture worker panicked"))
            .collect()
    })
}

/// Whether the GPU takes BC (DXT) textures, from Bevy's
/// `CompressedImageFormatSupport` at startup. Off until then, so tests and
/// windowless runs keep the decoded path.
static BC_TEXTURES: AtomicBool = AtomicBool::new(false);

/// Notes whether the device takes BC textures (a startup system).
pub fn note_compressed_support(support: Option<Res<CompressedImageFormatSupport>>) {
    let bc = support.is_some_and(|support| support.0.contains(CompressedImageFormats::BC));
    BC_TEXTURES.store(bc, Ordering::Relaxed);
}

/// An image of a texture's own BC blocks. The file's top level is used as it
/// is; the smaller levels, which HD packs don't ship, are made from the
/// decoded pixels as [`create_image`] makes them and encoded to the same
/// format.
fn create_compressed_image(
    texture: &eq_client_assets::ZoneTexture,
    compressed: &eq_client_assets::CompressedTexture,
) -> Image {
    let (format, encoder) = match compressed.format {
        BlockFormat::Bc1 => (TextureFormat::Bc1RgbaUnormSrgb, texpresso::Format::Bc1),
        BlockFormat::Bc2 => (TextureFormat::Bc2RgbaUnormSrgb, texpresso::Format::Bc2),
        BlockFormat::Bc3 => (TextureFormat::Bc3RgbaUnormSrgb, texpresso::Format::Bc3),
    };
    let (chain, level_count) =
        generate_mip_chain(texture.width, texture.height, texture.rgba8.clone());
    let params = texpresso::Params {
        algorithm: texpresso::Algorithm::RangeFit,
        ..texpresso::Params::default()
    };
    let mut data = compressed.blocks.clone();
    let (mut width, mut height) = (texture.width as usize, texture.height as usize);
    let mut offset = width * height * 4;
    for _ in 1..level_count {
        width = (width / 2).max(1);
        height = (height / 2).max(1);
        let level = &chain[offset..offset + width * height * 4];
        offset += width * height * 4;
        let start = data.len();
        data.resize(start + encoder.compressed_size(width, height), 0);
        encoder.compress(level, width, height, params, &mut data[start..]);
    }
    let mut image = Image::new_uninit(
        Extent3d {
            width: texture.width,
            height: texture.height,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        format,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.data = Some(data);
    image.texture_descriptor.mip_level_count = level_count;
    image.sampler = repeat_sampler();
    image
}

fn repeat_sampler() -> ImageSampler {
    ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::Repeat,
        address_mode_v: ImageAddressMode::Repeat,
        ..ImageSamplerDescriptor::linear()
    })
}

/// An RGBA image of these pixels, with mipmaps and a repeating sampler.
///
/// # Panics
///
/// When `pixels` is not `width` by `height` RGBA.
#[must_use]
pub fn create_image(width: u32, height: u32, pixels: Vec<u8>) -> Image {
    let (pixels, mip_level_count) = generate_mip_chain(width, height, pixels);
    let base_level_len = width as usize * height as usize * 4;
    let mut image = Image::new(
        Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        pixels[..base_level_len].to_vec(),
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.data = Some(pixels);
    image.texture_descriptor.mip_level_count = mip_level_count;
    image.sampler = repeat_sampler();
    image
}

/// The pixels with their mip levels appended, and how many levels.
///
/// # Panics
///
/// When `pixels` is not `width` by `height` RGBA.
#[must_use]
pub fn generate_mip_chain(width: u32, height: u32, pixels: Vec<u8>) -> (Vec<u8>, u32) {
    let mut level = RgbaImage::from_raw(width, height, pixels)
        .expect("decoded RGBA texture dimensions match its pixel buffer");
    let mut chain = level.as_raw().clone();
    let mut level_count = 1;
    while level.width() > 1 || level.height() > 1 {
        let next_width = (level.width() / 2).max(1);
        let next_height = (level.height() / 2).max(1);
        level = image::imageops::resize(&level, next_width, next_height, FilterType::Triangle);
        chain.extend_from_slice(level.as_raw());
        level_count += 1;
    }
    (chain, level_count)
}

/// Builds a model's or zone's draw calls. `usage` says where the meshes' data
/// lives: zones draw only, while models hung under a spawn keep theirs in
/// the main world too, where clicks are picked against them.
/// `authored` follows the input primitives before empty geometry is filtered.
/// Callers without object material metadata keep the existing two-sided draw.
///
/// # Panics
///
/// Never: each material it reads back was just added.
pub fn create_render_primitives(
    primitives: Vec<ZonePrimitive>,
    authored: &[ObjectMaterial],
    texture_images: &[TextureImages],
    meshes: &mut impl Store<Mesh>,
    materials: &mut impl Store<StandardMaterial>,
    unlit: bool,
    usage: RenderAssetUsages,
) -> Vec<(Handle<Mesh>, Handle<StandardMaterial>)> {
    primitives
        .into_iter()
        .enumerate()
        .filter(|(_, primitive)| drawn(primitive))
        .map(|(index, primitive)| {
            let texture = primitive
                .texture
                .and_then(|index| texture_images.get(index));
            let material = create_material(primitive.material_mode, texture, materials, unlit);
            if let Some(source) = authored.get(index) {
                let mut value = materials
                    .get_mut(material.id())
                    .expect("just added material");
                value.double_sided = source.double_sided;
                value.cull_mode = (!source.double_sided).then_some(Face::Back);
            }
            (meshes.add(create_mesh(primitive, usage)), material)
        })
        .collect()
}

/// Builds static zone object draws and one timer per animated shared material.
/// Other actor renderers retain their existing still-image behavior.
pub fn create_zone_object_primitives(
    primitives: Vec<ZonePrimitive>,
    authored: &[ObjectMaterial],
    texture_images: &[TextureImages],
    meshes: &mut impl Store<Mesh>,
    materials: &mut impl Store<StandardMaterial>,
) -> ObjectDraws {
    let sources: Vec<_> = primitives
        .iter()
        .enumerate()
        .filter(|(_, primitive)| drawn(primitive))
        .map(|(index, primitive)| {
            (
                primitive.material_mode,
                authored
                    .get(index)
                    .and_then(|source| source.animation.as_ref()),
            )
        })
        .collect();
    let primitives = create_render_primitives(
        primitives,
        authored,
        texture_images,
        meshes,
        materials,
        true,
        RenderAssetUsages::default(),
    );
    let animations = primitives
        .iter()
        .zip(sources)
        .filter_map(|((_, material), (mode, source))| {
            Some(ObjectAnimation {
                animation: material_animation(source?, mode, texture_images, material, materials)?,
                targets: vec![material.clone()],
            })
        })
        .collect();
    ObjectDraws {
        primitives,
        animations,
    }
}

/// A reflected placement reverses raster winding. Unbatched objects keep their
/// transform for transparency sorting, so reverse their cull face in a shared
/// variant rather than changing the source material or duplicating geometry.
pub fn mirrored_material<S: std::hash::BuildHasher>(
    handle: &Handle<StandardMaterial>,
    materials: &mut impl Store<StandardMaterial>,
    cache: &mut HashMap<AssetId<StandardMaterial>, Handle<StandardMaterial>, S>,
) -> Handle<StandardMaterial> {
    let Some(source) = materials.get(handle.id()) else {
        return handle.clone();
    };
    let Some(face) = source.cull_mode else {
        return handle.clone();
    };
    if let Some(mirrored) = cache.get(&handle.id()) {
        return mirrored.clone();
    }
    let mut mirrored = source.clone();
    mirrored.cull_mode = Some(match face {
        Face::Back => Face::Front,
        Face::Front => Face::Back,
    });
    let mirrored = materials.add(mirrored);
    cache.insert(handle.id(), mirrored.clone());
    mirrored
}

/// A primitive's geometry as a Bevy mesh; its texture and material are the
/// caller's.
pub fn create_mesh(primitive: ZonePrimitive, usage: RenderAssetUsages) -> Mesh {
    let mut mesh = Mesh::new(PrimitiveTopology::TriangleList, usage);
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, primitive.positions);
    if !primitive.normals.is_empty() {
        mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, primitive.normals);
    }
    if !primitive.texture_coordinates.is_empty() {
        mesh.insert_attribute(
            Mesh::ATTRIBUTE_UV_0,
            bevy_texture_coordinates(primitive.texture_coordinates),
        );
    }
    mesh.insert_indices(Indices::U32(primitive.indices));
    mesh
}

/// Whether a primitive has any geometry to draw.
pub fn drawn(primitive: &ZonePrimitive) -> bool {
    !primitive.indices.is_empty() && !primitive.positions.is_empty()
}

/// Converts classic WLD's downward-growing V axis to Bevy's texture orientation.
/// Texture coordinates flipped to Bevy's vertical direction.
#[must_use]
pub fn bevy_texture_coordinates(coordinates: Vec<[f32; 2]>) -> Vec<[f32; 2]> {
    coordinates.into_iter().map(|[u, v]| [u, -v]).collect()
}

/// The material a primitive of this blend mode and texture is drawn with.
#[must_use]
pub fn create_material(
    mode: MaterialMode,
    texture: Option<&TextureImages>,
    materials: &mut impl Store<StandardMaterial>,
    unlit: bool,
) -> Handle<StandardMaterial> {
    let image = texture.map(|images| images.for_draw(mode));
    let (color, alpha_mode) = match mode {
        MaterialMode::Opaque => (Color::WHITE, AlphaMode::Opaque),
        MaterialMode::Masked => (Color::WHITE, AlphaMode::Mask(0.5)),
        MaterialMode::Blended(opacity) => {
            let alpha = match opacity {
                BlendOpacity::Quarter => 0.25,
                BlendOpacity::Half => 0.5,
                BlendOpacity::ThreeQuarters => 0.75,
                BlendOpacity::Texture => 1.0,
            };
            (Color::srgba(1.0, 1.0, 1.0, alpha), AlphaMode::Blend)
        }
        MaterialMode::Additive => (Color::WHITE, AlphaMode::Add),
    };
    let mut material = StandardMaterial {
        base_color: color,
        base_color_texture: image,
        alpha_mode,
        unlit,
        perceptual_roughness: 0.95,
        double_sided: true,
        cull_mode: None,
        ..default()
    };
    crate::actor_light::takes_vertex_light(&mut material);
    materials.add(material)
}

/// Registers the animated terrain and object textures' frames.
pub struct AnimationPlugin;

impl Plugin for AnimationPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            (animate_terrain, animate_objects)
                .chain()
                .in_set(eq_client_state::Slot::Ahead),
        );
    }
}

#[cfg(test)]
mod terrain_tests;
