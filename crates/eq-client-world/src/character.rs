//! Skinning for the small classic models: the GPU places each vertex by its
//! bone's joint, so animating moves only the joints and never a mesh; asset
//! and pose math stay renderer independent.

use bevy::{
    asset::RenderAssetUsages,
    camera::{primitives::Aabb, visibility::NoAutoAabb},
    mesh::{
        VertexAttributeValues,
        skinning::{SkinnedMesh, SkinnedMeshInverseBindposes},
    },
    prelude::*,
};
use eq_client_assets::characters::{CharacterAsset, STANDING_CLIP};
use eq_client_core::world::Motion;

pub mod graphics;
mod remote;
mod stance;
use std::sync::Arc;

use crate::gpu_assets::{create_render_primitives, create_texture_images};
use crate::staged::{Staged, Store};

/// A drawn, skinned model and its animation state.
#[derive(Component)]
pub struct AnimatedCharacter {
    /// The model it was drawn from.
    pub asset: Arc<CharacterAsset>,
    /// The entities its bones' joints are, in bone order: what the GPU
    /// places its vertices by.
    joints: Vec<Entity>,
    /// The entities drawing the primitives.
    pub parts: Vec<Part>,
    /// The gear last drawn and whether its helm showed, if dressed yet.
    pub dressed: Option<(eq_client_core::outfit::Appearance, bool)>,
    /// Which wardrobe read generation supplied the last complete look.
    pub dressed_generation: u64,
    /// The entity the parts hang from; held items hang from it too.
    pub model: Entity,
    /// The render layers the model draws on.
    pub layers: bevy::camera::visibility::RenderLayers,
    /// Items in the primary and secondary hands.
    pub held: [Option<Held>; 2],
    /// Where held items attach in the latest pose, in `Attachment` order.
    pub attachments: [Option<Mat4>; 3],
    /// Per asset primitive, whether its piece is drawn; hidden ones are not
    /// posed.
    pub shown: Vec<bool>,
    elapsed: f32,
    since_pose: f32,
    moving_for: f32,
    /// Where it stood when last posed, and the boat or lift it stood on then; none
    /// before its first pose, so a character newly drawn at its place is not
    /// taken for moving there.
    previous_position: Option<Footing>,
    /// Which way it faced in the frame before.
    previous_facing: Option<Quat>,
    clip: (&'static str, bool),
    /// How the pose last drawn was timed; none before its first pose, which
    /// has no pose to blend from.
    last_pose: Option<Timing>,
    /// The clip its last change of clip left, while that still shows
    /// through the new one ([`Fade`]).
    fade: Option<Fade>,
    /// While it stands up from sitting: the time in the sitting clip it is
    /// drawn at, running back towards the clip's start. See [`rising`].
    rise: Option<f32>,
    /// When it may next make an idle move.
    calm: stance::Calm,
    /// The swings the server sent for the spawn drawn.
    swings: Swings,
    /// Whether the latest of them moves the upper body alone, over legs that
    /// walk or run on.
    over_legs: bool,
    /// What its upper body plays over its legs.
    arms: Arms,
    /// Whether the last sampled pose showed a one-shot gesture.
    showing_gesture: bool,
    /// How far the model hangs above its root, in the root's units: what
    /// lifts a pose's top to the root's [`crate::names::Overhead`].
    lift: f32,
    /// How many times its authored size the model is drawn under its root:
    /// 1 where the root itself carries the drawn scale (spawns drawn by
    /// [`spawn_prepared`]), the drawn scale for the player's own model,
    /// whose root is its movement body.
    scale: f32,
    /// Where its soles are in the model's own frame: the lowest point it
    /// reaches standing.
    pub soles: f32,
    /// Upward adjustment in model units when the death pose reaches below the standing soles.
    rest_lift: f32,
    /// How far under its root its soles hang, in the root's units.
    feet: f32,
    /// How fast its clip plays, times its own speed: the swim clip's goes
    /// with the swimmer's speed ([`swim_rate`]).
    rate: f32,
    /// How much longer it counts as moving across for the swim, as
    /// `moving_for` holds the walk ([`held_swim`]).
    swimming_for: f32,
    /// When its soles were last logged while it stood still.
    measured: Option<std::time::Instant>,
}

/// A corpse: drawn with its race's model, falling from when it died if the
/// player saw it die, else lying as it fell; where the setting is on, along
/// the floor under it ([`lie`]).
#[derive(Component, Clone, Copy, Debug, Default)]
pub struct Corpse {
    /// When it died, for a death the player saw.
    pub fell: Option<std::time::Instant>,
    /// How far its body lies from its soles along the way it faces, in
    /// world units, negative where it lies behind them
    /// ([`PreparedCharacter::lying`] scaled as drawn); None for a model
    /// without a death clip, which never leans.
    pub length: Option<f32>,
    /// How it leans to lie along the floor under it, found when it is first
    /// drawn and again when a report moves it; None until then, or without
    /// a floor to find it on.
    pub tilt: Option<eq_client_core::Tilt>,
}

impl Corpse {
    /// Seconds since it fell: for one that arrived dead, a time long past,
    /// so it lies rather than falling each time it is drawn.
    fn lying(self, now: std::time::Instant) -> f32 {
        self.fell.map_or(1.0e6, |fell| {
            now.saturating_duration_since(fell).as_secs_f32()
        })
    }
}

impl Corpse {
    /// How much of its lean it shows: it leans into the floor as it falls,
    /// over the death clip's `seconds`, and one that arrived dead leans all
    /// the way from its first frame.
    fn leaning(self, now: std::time::Instant, seconds: Option<f32>) -> f32 {
        let lying = self.lying(now);
        seconds
            .filter(|seconds| *seconds > 0.0)
            .map_or(1.0, |seconds| (lying / seconds).clamp(0.0, 1.0))
    }
}

/// An actor of a scene this client sets itself, such as the login screens'
/// live one: no spawn record speaks for it, so what it plays is said here.
/// It runs as it is moved, and with a [`Corpse`] it falls. On the player's
/// own entity it takes the place of what the world and the controls say.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq)]
pub struct Acting {
    /// The swing or blow it last played or is to play, by its count.
    pub motion: Option<Motion>,
}

/// The death clip, whose last frame is the body lying on the ground.
const DEATH: (&str, bool) = ("D05", true);

/// How high over a corpse's position its name shows.
pub const CORPSE_NAME_HEIGHT: f32 = 1.5;

/// One drawn primitive of a character instance.
pub struct Part {
    /// Index into the asset's primitives and base material names.
    pub index: usize,
    /// The entity drawing it.
    pub entity: Entity,
    /// Its material in the base look.
    pub base: Handle<StandardMaterial>,
}

/// An item drawn in a hand.
pub struct Held {
    /// The item's model number, such as 10 for `IT10`.
    pub number: u32,
    /// The entity drawing it.
    pub entity: Entity,
    /// Where it attaches.
    pub point: eq_client_assets::characters::Attachment,
}

/// Marks a held item's entity, which follows its attachment point.
#[derive(Component)]
pub struct HeldItem;

/// Marks a bone's joint, which animation moves.
#[derive(Component)]
pub struct Joint;

/// Joints, moved by their character's animation.
type Joints<'w, 's> = Query<
    'w,
    's,
    &'static mut Transform,
    (With<Joint>, Without<AnimatedCharacter>, Without<HeldItem>),
>;

/// Held items, placed and shown by their character's animation.
type HeldItems<'w, 's> = Query<
    'w,
    's,
    (&'static mut Transform, &'static mut Visibility),
    (With<HeldItem>, Without<AnimatedCharacter>),
>;

/// Where the models were last placed, and the zone's floors: what a look's
/// debug lines measure the drawn soles by.
type Placed<'w, 's> = (
    Query<'w, 's, &'static GlobalTransform>,
    Option<Res<'w, crate::scene_collision::Collision>>,
);

/// The model a movement root wears, for views that draw it again elsewhere.
#[derive(Component)]
pub struct Model(pub PreparedCharacter);

/// Attaches the model to the movement root while keeping feet at terrain
/// height: `feet_offset` under the root in the root's units, the model drawn
/// at `scale` times its authored size. The root is the player's movement
/// body, so it stays unscaled and the model alone carries the scale.
pub fn spawn(
    commands: &mut Commands,
    parent: Entity,
    prepared: PreparedCharacter,
    feet_offset: f32,
    scale: f32,
) {
    hang(
        commands,
        parent,
        &prepared,
        (feet_offset, scale),
        &bevy::camera::visibility::RenderLayers::default(),
    );
    commands.entity(parent).insert(Model(prepared));
}

/// Shared immutable model, mesh, texture, and material data for nearby
/// instances: every instance draws the same meshes, each placed by its own
/// joints.
#[derive(Clone)]
pub struct PreparedCharacter {
    asset: Arc<CharacterAsset>,
    /// Drawable primitives, each with the index of its asset primitive, which
    /// also indexes its skin and base material name.
    primitives: Vec<(usize, Handle<Mesh>, Handle<StandardMaterial>)>,
    /// The model's inverse bind poses: identities, as its vertices are
    /// already bone-local.
    bindposes: Handle<SkinnedMeshInverseBindposes>,
    /// The lowest point its base pieces reach standing, which its soles
    /// hang by.
    soles: f32,
    /// Base geometry at the end of the death clip, shared by all instances.
    resting: Option<RestingPose>,
    /// A box every pose stays inside ([`posed_bounds`]).
    bounds: Aabb,
}

impl PreparedCharacter {
    /// The model's collision definition radius, where it has one.
    #[must_use]
    pub fn collision_definition(&self) -> Option<eq_client_assets::body::DefinitionRadius> {
        self.asset.collision_definition()
    }
    /// The model's authored height.
    #[must_use]
    pub fn height(&self) -> f32 {
        self.asset.height()
    }

    /// How far its body lies from its soles along the way it faces, in
    /// model units, negative where it lies behind them, read once from the
    /// death clip's last frame; None for a model without that clip.
    pub fn lying(&self) -> Option<f32> {
        self.resting.map(|pose| pose.length)
    }
}

#[derive(Clone, Copy)]
struct RestingPose {
    length: f32,
    lift: f32,
}

/// How far a model's body lies from its soles along the way it faces, in
/// model units, in the death clip's last frame: of the base pieces' reach
/// behind and ahead along the heading axis in the model's frame, from its
/// soles' vertical, the farther, negative where that is behind. The pose
/// says which way the body falls, not an assumption. None for a model
/// without the death clip, or with no reach either way.
fn resting_pose(asset: &CharacterAsset, soles: f32) -> Option<RestingPose> {
    let (clip, _) = DEATH;
    let seconds = asset.clip_seconds(clip)?;
    // The model is turned by `model_yaw` to face its root's +Z.
    let axis = Quat::from_rotation_y(-eq_client_core::model_yaw()) * Vec3::Z;
    let joints = asset.joints(clip, seconds, false);
    let (behind, ahead) = asset.extent(&joints, axis)?;
    let length = if ahead >= -behind { ahead } else { behind };
    // A flying model can lower its whole body below its standing base.
    // Preserve any authored clearance, correcting only the penetration.
    let lift = asset
        .bottom(&joints)
        .map(|bottom| soles - bottom.y)
        .filter(|height| height.is_finite() && *height > 0.0)
        .unwrap_or_default();
    (length.is_finite() && length != 0.0).then_some(RestingPose { length, lift })
}

/// Where the meshes of models hung under a spawn, its body and the items it
/// holds, keep their data: in the main world as well as for drawing, since
/// clicks are picked against them there.
pub const ON_A_SPAWN: RenderAssetUsages =
    RenderAssetUsages::MAIN_WORLD.union(RenderAssetUsages::RENDER_WORLD);

/// Builds a model's textures and meshes once, each mesh holding its
/// vertices bone-local with the bone that places them; the job that read
/// the model does this. None, with a warning, for a model the GPU cannot
/// skin: more bones than a skin may have joints, or a skin that does not
/// match its mesh.
pub fn prepare(asset: CharacterAsset, staged: &mut Staged) -> Option<PreparedCharacter> {
    let Staged {
        images,
        meshes,
        materials,
        bindposes,
    } = staged;
    let bones = asset.bone_count();
    if bones > bevy::pbr::MAX_JOINTS {
        warn!(
            model = asset.name,
            bones, "Model not drawn: more bones than a skin may have joints"
        );
        return None;
    }
    let textures = create_texture_images(asset.textures.clone(), "character texture", images);
    // Empty primitives draw nothing; the rest keep their asset index.
    let drawn: Vec<usize> = (0..asset.primitives.len())
        .filter(|index| {
            let primitive = &asset.primitives[*index];
            !primitive.indices.is_empty() && !primitive.positions.is_empty()
        })
        .collect();
    let rendered = create_render_primitives(
        drawn
            .iter()
            .map(|index| asset.primitives[*index].clone())
            .collect(),
        &[],
        &textures,
        meshes,
        materials,
        true,
        ON_A_SPAWN,
    );
    crate::actor_light::take_light(&rendered, materials);
    for (index, (handle, _)) in drawn.iter().zip(&rendered) {
        let skinned = meshes
            .get_mut(handle.id())
            .and_then(|mut mesh| asset.skin(*index).and_then(|skin| bind(&mut mesh, skin)));
        if skinned.is_none() {
            warn!(
                model = asset.name,
                primitive = index,
                "Model not drawn: a skin does not match its mesh"
            );
            return None;
        }
    }
    let soles = asset.standing_bottom().unwrap_or_default();
    let resting = resting_pose(&asset, soles);
    let bounds = posed_bounds(&asset);
    let inverse = asset
        .inverse_bind()
        .map_or_else(|| vec![Mat4::IDENTITY; bones], <[Mat4]>::to_vec);
    Some(PreparedCharacter {
        soles,
        resting,
        bounds,
        asset: Arc::new(asset),
        primitives: drawn
            .into_iter()
            .zip(rendered)
            .map(|(index, (mesh, material))| (index, mesh, material))
            .collect(),
        bindposes: bindposes.add(SkinnedMeshInverseBindposes::from(inverse)),
    })
}

/// Gives a mesh its skin: its vertices bone-local, each with its one bone
/// at full weight, and the bounds the joints carry it within. None when the
/// skin and the mesh differ in their vertices.
pub fn bind(mesh: &mut Mesh, skin: eq_client_assets::characters::SkinBind) -> Option<()> {
    let vertices = mesh.count_vertices();
    let normals = mesh.contains_attribute(Mesh::ATTRIBUTE_NORMAL);
    if skin.positions.len() != vertices
        || skin.bones.len() < vertices
        || (normals && skin.normals.len() != vertices)
    {
        return None;
    }
    let (joints, weights) = if let Some(influences) = skin.influences {
        if influences.len() != vertices {
            return None;
        }
        influences
            .iter()
            .map(|vertex| (vertex.joints, vertex.weights))
            .unzip()
    } else {
        let joints = skin.bones[..vertices]
            .iter()
            .map(|bone| Some([u16::try_from(*bone).ok()?, 0, 0, 0]))
            .collect::<Option<Vec<_>>>()?;
        (joints, vec![[1.0_f32, 0.0, 0.0, 0.0]; vertices])
    };
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, skin.positions.to_vec());
    if normals {
        mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, skin.normals.to_vec());
    }
    mesh.insert_attribute(
        Mesh::ATTRIBUTE_JOINT_INDEX,
        VertexAttributeValues::Uint16x4(joints),
    );
    mesh.insert_attribute(Mesh::ATTRIBUTE_JOINT_WEIGHT, weights);
    mesh.generate_skinned_mesh_bounds().ok()
}

/// Creates an independently animated instance sharing its model's meshes,
/// textures and materials.
pub fn spawn_prepared(
    commands: &mut Commands,
    parent: Entity,
    prepared: &PreparedCharacter,
    feet_offset: f32,
) {
    spawn_on_layers(
        commands,
        parent,
        prepared,
        feet_offset,
        &bevy::camera::visibility::RenderLayers::default(),
    );
}

/// As [`spawn_prepared`], drawn only by cameras that see one of `layers`.
pub fn spawn_on_layers(
    commands: &mut Commands,
    parent: Entity,
    prepared: &PreparedCharacter,
    feet_offset: f32,
    layers: &bevy::camera::visibility::RenderLayers,
) {
    hang(commands, parent, prepared, (feet_offset, 1.0), layers);
}

/// A box every pose of the model stays inside, about its origin: the
/// farthest any joint reaches in any clip, sampled fifteen times a second,
/// plus the farthest any vertex sits from its bone, with a tenth to spare
/// between samples. Working each part's box from its joints every frame,
/// as Bevy can, cost more than half a millisecond in a busy zone.
fn posed_bounds(asset: &CharacterAsset) -> Aabb {
    const STEP: f32 = 1.0 / 15.0;
    let body = (0..asset.primitives.len())
        .filter_map(|index| asset.skin(index))
        .flat_map(|skin| skin.positions)
        .map(|position| Vec3::from(*position).length())
        .fold(0.0, f32::max);
    let reach = |mut joints: Vec<Mat4>| {
        if let Some(inverse) = asset.inverse_bind() {
            for (joint, bind) in joints.iter_mut().zip(inverse) {
                *joint *= *bind;
            }
        }
        joints
            .iter()
            .map(|joint| {
                let scale = joint
                    .x_axis
                    .truncate()
                    .length()
                    .max(joint.y_axis.truncate().length())
                    .max(joint.z_axis.truncate().length());
                joint.w_axis.truncate().length() + body * scale
            })
            .fold(0.0, f32::max)
    };
    let mut farthest = reach(asset.joints("", 0.0, true));
    for code in asset.animation_codes() {
        let length = asset.clip_seconds(code).unwrap_or_default();
        let mut seconds: f32 = 0.0;
        loop {
            farthest = farthest.max(reach(asset.joints(code, seconds.min(length), false)));
            if seconds >= length {
                break;
            }
            seconds += STEP;
        }
    }
    let farthest = farthest * 1.1;
    Aabb::from_min_max(Vec3::splat(-farthest), Vec3::splat(farthest))
}

/// Hangs the model under `parent` with its soles `feet_offset` under it, in
/// the parent's units, drawn at `scale` times its authored size.
fn hang(
    commands: &mut Commands,
    parent: Entity,
    prepared: &PreparedCharacter,
    (feet_offset, scale): (f32, f32),
    layers: &bevy::camera::visibility::RenderLayers,
) {
    let asset = prepared.asset.clone();
    let (_, top) = asset.span().unwrap_or_default();
    let bounds = prepared.bounds;
    // The soles hang by the lowest point the model reaches standing, as it
    // is drawn, not by its base pose's (inferred, item 6.277).
    let lift = -feet_offset - prepared.soles * scale;
    // Until gear says otherwise, only the base body and bare head show.
    let shown: Vec<bool> = asset.pieces.iter().map(|piece| piece.base()).collect();
    let mut parts = Vec::with_capacity(prepared.primitives.len());
    let mut joints = Vec::with_capacity(asset.bone_count());
    let child = commands
        .spawn((
            // Classic character meshes face heading 0 as stored, like all WLD
            // geometry (installed HUM/ERM/ELM/DWM toes extend along it), not
            // the movement root's +Z. Keep protocol heading on the root and
            // turn the model once here.
            Transform::from_xyz(0.0, lift, 0.0)
                .with_rotation(Quat::from_rotation_y(eq_client_core::model_yaw()))
                .with_scale(Vec3::splat(scale)),
            Visibility::Inherited,
        ))
        .with_children(|parent| {
            // The joints hang from the model beside its parts, in the base
            // pose until the first pose moves them.
            for joint in asset.joints("", 0.0, true) {
                joints.push(parent.spawn((Joint, Transform::from_matrix(joint))).id());
            }
            for (index, mesh, material) in &prepared.primitives {
                let visibility = if shown.get(*index).copied().unwrap_or(true) {
                    Visibility::Inherited
                } else {
                    Visibility::Hidden
                };
                let part = parent
                    .spawn((
                        Mesh3d(mesh.clone()),
                        MeshMaterial3d(material.clone()),
                        SkinnedMesh {
                            inverse_bindposes: prepared.bindposes.clone(),
                            joints: joints.clone(),
                        },
                        // NoAutoAabb keeps the box: Bevy would put the mesh's own back.
                        (bounds, NoAutoAabb),
                        visibility,
                        layers.clone(),
                    ))
                    .id();
                parts.push(Part {
                    index: *index,
                    entity: part,
                    base: material.clone(),
                });
            }
        })
        .id();
    commands
        .entity(parent)
        .add_child(child)
        // The model hangs with its soles at the feet, so its top is this far
        // above the root until the first pose places it.
        .insert(crate::names::Overhead(top * scale + lift))
        .insert(AnimatedCharacter {
            asset,
            joints,
            parts,
            dressed: None,
            dressed_generation: 0,
            model: child,
            layers: layers.clone(),
            held: [None, None],
            attachments: [None; 3],
            shown,
            elapsed: 0.0,
            since_pose: 0.0,
            moving_for: 0.0,
            feet: feet_offset,
            rate: 1.0,
            swimming_for: 0.0,
            previous_position: None,
            previous_facing: None,
            clip: (STANDING_CLIP, false),
            last_pose: None,
            fade: None,
            rise: None,
            calm: stance::Calm::default(),
            swings: Swings::default(),
            over_legs: false,
            arms: Arms::default(),
            showing_gesture: false,
            lift,
            scale,
            soles: prepared.soles,
            rest_lift: prepared.resting.map_or(0.0, |pose| pose.lift),
            measured: None,
        });
}

/// How long a clip takes to show fully over the one before it, in seconds.
/// The program's older controller always takes 100 ms (0x450c2f, its constant
/// at 0x640e20). The newer one fades the new clip in and the old one out over
/// the mean of the new clip's blend-in and the old one's blend-out (eqgame.exe
/// 0x485eb7, from its table at 0x692530, in milliseconds). Every clip's
/// are 100 and 100 but the two standing ones', "STND" and "IDLE", which
/// blend in over 250: so 100 ms between clips and 175 ms into standing.
/// Inferred: that those two are the models' `P01` and `O01`, which a
/// model's own data decides.
fn blend_seconds(into: &str, newer: bool) -> f32 {
    if newer && matches!(into, STANDING_CLIP | "O01") {
        0.175
    } else {
        0.1
    }
}

/// How a pose was timed: by its clip's own running time, or at a time
/// pinned from outside it, as a corpse's fall, a swing and a rise from
/// sitting are.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Timing {
    Running,
    Pinned(f32),
}

/// A clip a character has left, still showing through the clip it changed
/// to. The program starts the new clip on its skeleton's other track at
/// weight 0 and keys the new track's weight to 1 and the old one's to 0
/// over the blend time, in a straight line; the old clip keeps playing
/// while it fades (EQGraphicsDX9.dll 0x1003ac60). A clip chosen while one
/// is already current starts nothing, so a fade begins only on a change.
///
/// A change during a fade takes the track still fading out, which drops
/// at once; the clip that was fading in fades out from the weight it had
/// reached, and the newest fades in from 0 (same read).
///
/// Inferred: that the two tracks' weights are shared out between them, so
/// the pose is whole whatever they add up to; and that a pinned clip (see
/// [`Timing`]) stays as it was last drawn while it fades, the program
/// having no such clips. Not done: the program's first clip after a model
/// is drawn fades in from nothing over the blend, and it plays walking and
/// running on a second pair of tracks of their own.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Fade {
    /// The clip left, and whether it holds its last frame.
    clip: (&'static str, bool),
    /// The seconds into it now.
    at: f32,
    /// How fast it still plays: 0 for a pinned one.
    rate: f32,
    /// Its track's weight when it was left: 1 unless it was itself still
    /// fading in.
    weight: f32,
    /// The seconds since it was left.
    since: f32,
    /// The seconds the fade takes.
    over: f32,
}

impl Fade {
    /// The fade of `over` seconds ([`blend_seconds`]) that leaving a clip
    /// starts: `shown` is the clip left, the seconds into it and its rate,
    /// `timing` how its last pose was timed, and `running` the fade it was
    /// still in, if any.
    fn leaving(
        (clip, elapsed, rate): ((&'static str, bool), f32, f32),
        timing: Timing,
        running: Option<Self>,
        over: f32,
    ) -> Self {
        let (at, rate) = match timing {
            Timing::Running => (elapsed, rate),
            Timing::Pinned(at) => (at, 0.0),
        };
        Self {
            clip,
            at,
            rate,
            weight: running.map_or(1.0, Self::risen),
            since: 0.0,
            over,
        }
    }

    /// The fade `dt` seconds on; none once the clip left has faded out.
    fn after(self, dt: f32) -> Option<Self> {
        let since = self.since + dt;
        (since < self.over).then_some(Self {
            at: self.at + dt * self.rate,
            since,
            ..self
        })
    }

    /// The weight the new clip's track has reached, from 0 to 1.
    fn risen(self) -> f32 {
        (self.since / self.over).clamp(0.0, 1.0)
    }

    /// The new clip's share of the pose: its track's weight out of both.
    fn share(self) -> f32 {
        let risen = self.risen();
        let left = self.weight * (1.0 - risen);
        if risen + left > 0.0 {
            risen / (risen + left)
        } else {
            1.0
        }
    }

    /// The pose of the clip left, where it has played on to.
    fn pose(self, asset: &CharacterAsset) -> eq_client_assets::characters::BonePose {
        animation_pose(asset, self.clip, self.at)
    }
}

/// What the newer controller's upper body plays over the legs, and what it
/// played before that while the one fades into the other, as [`Fade`] does
/// for the whole body: a swing's clip and the seconds into it, or none where
/// it goes with the legs.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Arms {
    now: Option<Gesture>,
    was: Option<Gesture>,
    /// The seconds since it changed.
    since: f32,
}

impl Arms {
    /// Plays this from here on; `body` is the clip the whole body showed,
    /// which the arms go on in where the legs alone leave it.
    fn play(&mut self, gesture: Option<Gesture>, body: &str) {
        if gesture.map(|gesture| gesture.clip) != self.now.map(|gesture| gesture.clip) {
            let goes_on = gesture.is_some_and(|gesture| gesture.clip == body);
            self.was = self.now;
            self.since = if goes_on { f32::INFINITY } else { 0.0 };
        }
        self.now = gesture;
    }

    /// The whole pose over these legs.
    fn over(
        self,
        asset: &CharacterAsset,
        legs: eq_client_assets::characters::BonePose,
    ) -> eq_client_assets::characters::BonePose {
        let pose = |gesture: Option<Gesture>| {
            gesture.map(|Gesture { clip, at }| {
                asset.over_legs(&legs, &animation_pose(asset, (clip, true), at), 1.0)
            })
        };
        // Neither clip is one of the two standing ones.
        let share = self.since / blend_seconds("", true);
        match (pose(self.was).filter(|_| share < 1.0), pose(self.now)) {
            (None, None) => legs,
            (was, now) => was
                .unwrap_or_else(|| legs.clone())
                .toward(&now.unwrap_or(legs), share),
        }
    }
}

/// The body type of a humanoid.
const HUMANOID: u32 = 1;

/// How the program plays one spawn's swings, by its two controllers: the
/// newer's (0x48960d) and the older's (0x450c2f).
#[derive(Clone, Copy, Debug)]
struct Controller {
    newer: bool,
    humanoid: bool,
    /// Whether the spawn moves.
    moving: bool,
}

impl Controller {
    /// Whether a swing's or a blow's clip goes on the arms alone, over legs
    /// that show `legs`. The newer controller settles it as the clip
    /// starts, by whether the legs walk or run then, and counts the two hits
    /// in. The older one lets a humanoid's legs go at any time under a
    /// swing, but a hit always takes the whole body.
    fn over_legs(self, clip: &str, legs: &str, starts: bool) -> bool {
        let swings = matches!(
            clip,
            "C02"
                | "C03"
                | "C04"
                | "C05"
                | "C06"
                | "C07"
                | "C08"
                | "C09"
                | "T01"
                | "T02"
                | "T03"
                | "T04"
                | "T05"
                | "T06"
        );
        if self.newer {
            starts && goes(legs) && (swings || matches!(clip, "D01" | "D02"))
        } else {
            swings && self.humanoid && self.moving
        }
    }

    /// Whether the legs take this clip under a swing: another walk or run,
    /// and with the older controller the stance too. A jump waits, and with
    /// the newer one a stop does (0x488377, 0x488676; table 0x900428).
    fn legs_take(self, clip: &str) -> bool {
        goes(clip) || (!self.newer && clip == STANDING_CLIP)
    }

    /// Whether nothing cuts this motion before its clip ends: the swings,
    /// the hits, the instruments, the casting gestures and the monk
    /// attacks. An emote gives way.
    fn holds(action: u16) -> bool {
        matches!(action, 1..=16 | 39..=47)
    }

    /// Whether the older controller keeps this motion, refused while another
    /// holds, for when the spawn next stands idle.
    fn keeps(self, action: u16) -> bool {
        !self.newer && is_swing(action)
    }
}

/// Whether this is the animation number of a swing: a weapon's, a kick's or
/// another monk attack's.
fn is_swing(action: u16) -> bool {
    matches!(action, 1..=11 | 45..=47)
}

/// Whether the clip walks or runs: its category 2.
fn goes(clip: &str) -> bool {
    matches!(clip, "L01" | "L02" | "BWLK")
}

/// Reverse locomotion wraps a looping track backwards; held clips retain
/// their ordinary nonnegative timing.
fn animation_pose(
    asset: &CharacterAsset,
    (clip, held): (&str, bool),
    elapsed: f32,
) -> eq_client_assets::characters::BonePose {
    asset.bone_pose(clip, animation_time(asset, (clip, held), elapsed), !held)
}

fn animation_time(asset: &CharacterAsset, (clip, held): (&str, bool), elapsed: f32) -> f32 {
    if !held && elapsed < 0.0 {
        asset
            .clip_seconds(clip)
            .filter(|seconds| *seconds > 0.0)
            .map_or(elapsed, |seconds| elapsed.rem_euclid(seconds))
    } else {
        elapsed
    }
}

/// The characters the animation poses, with what decides their clip: the
/// spawn they draw, whether they are the player, whether a corpse and when it
/// fell, and what an actor of our own plays; and where their name goes.
type Animated<'w, 's> = Query<
    'w,
    's,
    (
        &'static Transform,
        &'static mut AnimatedCharacter,
        Option<&'static mut crate::names::Overhead>,
        Option<&'static crate::entities::RemoteEntity>,
        Has<crate::scene::Player>,
        Option<&'static Corpse>,
        Option<&'static Acting>,
    ),
>;

type PoseContext<'w, 's> = (
    Option<Res<'w, crate::scene_collision::Collision>>,
    Option<Res<'w, eq_client_state::options::OptionsState>>,
    Query<
        'w,
        's,
        &'static Transform,
        (
            With<crate::camera::OrbitCamera>,
            Without<Joint>,
            Without<HeldItem>,
        ),
    >,
);

/// Updates local animation only; it cannot send movement or gameplay commands.
#[allow(
    clippy::too_many_lines,
    reason = "keep one animation frame's death, equipment and pose ordering together"
)]
pub fn animate(
    time: Res<Time>,
    (online, spells, controls): (
        Res<crate::online::OnlineState>,
        Res<eq_client_state::spell_names::SpellNames>,
        Option<Res<eq_client_movement::Controls>>,
    ),
    (collision, options, camera): PoseContext,
    mut characters: Animated,
    mut held_items: HeldItems,
    (mut joints, placed): (Joints, Placed),
    real: eq_client_state::real_clock::RealClock,
) {
    let now = real.now();
    let world = online.world();
    let measuring = bevy::log::tracing::enabled!(bevy::log::Level::DEBUG);
    let lod = options
        .as_deref()
        .map(|options| &options.options.presentation);
    let eye = camera.single().ok().map(|camera| camera.translation);
    for (transform, mut character, overhead, remote, player, corpse, acting) in &mut characters {
        let own = player && acting.is_none();
        let id = remote.map(|entity| entity.id).or_else(|| {
            own.then(|| world.player().map(|player| player.spawn_id))
                .flatten()
        });
        let posture = id.and_then(|id| world.posture(id));
        let footing = Footing {
            at: transform.translation,
            carrier: own
                .then(|| {
                    controls
                        .as_deref()
                        .and_then(eq_client_movement::Controls::drawn_carrier)
                })
                .flatten(),
            lift: own
                .then(|| {
                    controls
                        .as_deref()
                        .and_then(eq_client_movement::Controls::drawn_lift)
                })
                .flatten(),
        };
        let drawn_moving = character
            .previous_position
            .is_some_and(|previous| moved(previous, footing) > 0.0001);
        let dt = time.delta_secs().min(0.1);
        let drawn_horizontal = character.previous_position.map_or(0.0, |previous| {
            let step = footing.at - previous.at;
            step.x.hypot(step.z) / dt.max(f32::EPSILON)
        });
        character.previous_position = Some(footing);
        let turning = character
            .previous_facing
            .replace(transform.rotation)
            .is_some_and(|previous| !previous.abs_diff_eq(transform.rotation, 1e-4));
        // Another spawn moves or stands by its latest report, as the program
        // picks from the spawn's own velocity (read R38); its vertical speed
        // is the one carried since that report, as the program's motion step
        // takes gravity off the same field its picker reads each frame
        // (0x4bfe0f, 0x4868ee; read 12-01 remote-jump-anim). One the world
        // has no record of goes by its drawn motion.
        let remote_motion = remote
            .filter(|_| !own)
            .and_then(|remote| remote::Motion::of(world, remote, now));
        let reported = remote.filter(|_| !own).and_then(|remote| {
            let spawn = world.spawn(remote.id)?;
            Some(remote_motion.as_ref().map_or_else(
                || reported(&spawn.state, remote.carried_vertical()),
                remote::Motion::reported,
            ))
        });
        let moving = reported.map_or(drawn_moving, |reported| reported != Reported::Still);
        // How fast it moves across, for the swim: another spawn's report;
        // the player's own wet velocity where the water step runs, as the
        // program reads the actor's own velocity (read R43), else its drawn
        // step.
        let swimming_speed = match remote.and_then(|remote| world.spawn(remote.id)) {
            Some(spawn) if !own => {
                let [x, y, _] = spawn.state.velocity;
                let speed = x.hypot(y);
                if spawn.state.forward == 0.0 {
                    speed
                } else {
                    speed.max(REPORTED_MOVING)
                }
            }
            _ => controls
                .as_deref()
                .and_then(eq_client_movement::Controls::wet_speed)
                .unwrap_or(drawn_horizontal),
        };
        // The spawn's latest swings and blows, and its completed cast, which
        // plays its spell's casting gesture.
        let cast = id.filter(|_| acting.is_none()).and_then(|id| {
            let done = world.completed_cast_of(id)?;
            Some(Motion {
                count: done.count,
                action: spells.casting_animation(u32::from(done.spell_id))?,
                speed: 1.0,
            })
        });
        let motions = match (acting, id) {
            (Some(acting), _) => acting.motion.as_slice(),
            (None, Some(id)) => world.motions_of(id),
            (None, None) => &[],
        };
        let news = motions.iter().copied().chain(cast);
        // The player's own body is a humanoid's, as an actor's is.
        let humanoid = remote.filter(|_| !own).is_none_or(|remote| {
            world
                .spawn(remote.id)
                .is_some_and(|spawn| spawn.state.body_type == Some(HUMANOID))
        });
        let character = &mut *character;
        let controller = Controller {
            newer: character.asset.has_root_bone(),
            humanoid,
            moving,
        };
        let mut new_gesture = character.swings.follow(news, dt, controller, |clip| {
            character.asset.clip_seconds(clip)
        });
        if moving || turning || posed(posture) {
            character.swings.leaves_idle_move();
        }
        let ducking = posture == Some(eq_client_core::PostureState::Ducking);
        let swung = new_gesture && character.swings.swinging();
        // The offline previews hold still, so that their pictures repeat.
        if character.calm.follow(dt, moving, ducking || turning, swung)
            && !new_gesture
            && !character.over_legs
            && !controller.newer
            && acting.is_none()
            && world.session_id().is_some()
            && !world.attack().on()
        {
            let spawn = id.and_then(|id| world.spawn(id)).map(|spawn| &spawn.state);
            let pet = spawn.is_some_and(|spawn| spawn.pet_owner.is_some_and(|owner| owner != 0));
            let stance = character.clip.0;
            let length = |clip: &str| character.asset.clip_seconds(clip);
            // The stance shows its whole clip before anything so slight
            // follows it (0x451205).
            let whole = length(stance).is_some_and(|length| character.elapsed >= length);
            let has = |clip: &str| length(clip).is_some();
            if let Some(action) =
                stance::idle_move(stance, pet, stance::roll(), has).filter(|_| whole)
            {
                character.swings.plays(action, stance::idle_speed(spawn));
                new_gesture = true;
            }
        }
        if new_gesture {
            character.over_legs = false;
        }
        character.arms.since += dt;
        if posture == Some(eq_client_core::PostureState::Frozen)
            && corpse.is_none()
            && !(own && world.is_dead())
        {
            continue;
        }
        character.elapsed += dt * character.rate;
        character.fade = character.fade.and_then(|fade| fade.after(dt));
        character.since_pose += dt;
        character.moving_for = if moving {
            0.15
        } else if remote_motion.is_some() {
            0.0
        } else {
            (character.moving_for - dt).max(0.0)
        };
        let (swimming_for, swim_choice) = held_swim(character.swimming_for, swimming_speed, dt);
        character.swimming_for = swimming_for;
        // A corpse seen dying falls from its death; one that arrived dead
        // lies in the death clip's last frame.
        let lying = corpse.map(|corpse| corpse.lying(now)).or_else(|| {
            if own {
                world
                    .death_since()
                    .map(|since| now.saturating_duration_since(since).as_secs_f32())
            } else {
                None
            }
        });
        let own_pose = own
            .then(|| {
                controls
                    .as_deref()
                    .and_then(eq_client_movement::Controls::drawn_pose)
            })
            .flatten();
        let stopped = (own_pose
            .is_some_and(|pose| pose.horizontal == Vec2::ZERO && pose.vertical == 0.0)
            || (remote_motion.is_some() && reported == Some(Reported::Still)))
            && matches!(character.clip.0, "L01" | "L02" | "BWLK");
        let distance = remote
            .and(eye)
            .map(|eye| eye.distance(transform.translation));
        let pose_due = character.since_pose >= crate::display_options::pose_interval(lod, distance);
        let gesture = if (pose_due || new_gesture || character.showing_gesture)
            && lying.is_none()
            && !posed(posture)
        {
            character
                .swings
                .gesture(|clip| character.asset.clip_seconds(clip))
        } else {
            None
        };
        // Pose at a gesture's start and end even between the regular samples.
        // A short swing can otherwise expire without ever reaching the joints.
        let showing_gesture = gesture.is_some();
        let gesture_changed =
            showing_gesture != character.showing_gesture || (showing_gesture && new_gesture);
        // The program picks every spawn's clip each frame, so a jump clip
        // starts on the frame its rise is fast enough, and a rise reported
        // just over the threshold is fast enough for only a frame or two
        // (0x4868ee, held by 0x4891e9). Pose then even between the regular
        // samples, or the rise can pass unseen.
        let rising = matches!(
            reported,
            Some(Reported::Airborne(clip)) if matches!(clip, "L03" | "L04") && character.clip.0 != clip
        );
        if !pose_due && !gesture_changed && !stopped && !rising {
            continue;
        }
        character.showing_gesture = showing_gesture;
        let step = std::mem::take(&mut character.since_pose);
        // A swing the arms can play over the legs, if these go or stand.
        let over = gesture.filter(|gesture| {
            character.asset.has_upper_body()
                && (character.over_legs
                    || controller.over_legs(gesture.clip, character.clip.0, new_gesture))
        });
        let whole = gesture.filter(|_| over.is_none());
        let (selected, pinned) = character.next_clip(lying, posture, whole, step);
        // In water the program swims or treads (0x44fa8f; read R43).
        let race = if own {
            world.player().map(|player| player.race)
        } else {
            remote
                .and_then(|remote| world.spawn(remote.id))
                .map(|spawn| spawn.state.race)
        };
        let water = collision
            .as_deref()
            .and_then(|collision| collision.0.as_ref())
            .map_or(Water::Dry, |collision| {
                water_at(
                    collision,
                    transform.translation,
                    character.feet * transform.scale.y,
                )
            });
        let selected = if pinned.is_none() {
            wet_clip(
                selected,
                (water, swim_choice, race),
                character.clip,
                |clip| character.asset.clip_seconds(clip).is_some(),
            )
        } else {
            selected
        };
        let selected = if own && pinned.is_none() && water == Water::Dry {
            own_pose.map_or(selected, |pose| {
                own_air_clip(selected, pose, |clip| {
                    character.asset.clip_seconds(clip).is_some()
                })
            })
        } else {
            selected
        };
        // A jump out of the standing crouch stands the player as it leaves
        // the ground, and the program draws the jump clip that frame. Ours
        // draws the sample's rise a frame or two after the stand, so the
        // crouch holds until the rise shows rather than the stance flashing
        // between the two (live look, 12-08).
        let selected = if own
            && character.clip.0 == "L08"
            && selected.0 == STANDING_CLIP
            && controls.as_deref().is_some_and(|controls| {
                controls
                    .vertical
                    .airborne
                    .as_ref()
                    .is_some_and(|airborne| airborne.velocity() > 0.0)
            }) {
            character.clip
        } else {
            selected
        };
        let selected = if acting.is_some() {
            // An actor always runs where it goes.
            paced_clip(selected, true, |clip| character.asset.clip_moves_body(clip))
        } else {
            paced(
                selected,
                character.clip,
                &character.asset,
                (world, id, own, controls.as_deref()),
                water,
            )
        };
        let selected = match reported {
            Some(Reported::Airborne(clip)) => in_the_air(selected, clip, |clip| {
                character.asset.clip_seconds(clip).is_some()
            }),
            _ => selected,
        };
        let selected = held_jump(character.clip, character.elapsed, selected, |clip| {
            character.asset.clip_seconds(clip)
        });
        let ground_motion = remote_motion.or_else(|| {
            let controls = controls.as_deref().filter(|_| own)?;
            remote::Motion::own(world, controls, || pace(world, id, own, Some(controls)).0)
        });
        let selected = ground_motion
            .as_ref()
            .map_or(selected, |motion| motion.clip(selected, &character.asset));
        let free = over.is_none() || controller.legs_take(selected.0);
        let kept = !free && character.over_legs;
        let (selected, pinned, arms) = match over {
            // What the legs do not take waits for the swing's end.
            Some(_) if kept => (character.clip, None, over),
            // Nor does it start over legs that swim or fall.
            Some(Gesture { clip, at }) if !free => ((clip, true), Some(at), None),
            _ => (selected, pinned, over),
        };
        // The older controller stands by the clip it showed last.
        let selected = if selected.0 == STANDING_CLIP
            && pinned.is_none()
            && arms.is_none()
            && !controller.newer
        {
            character.calm.stance_after(character.clip.0, |clip| {
                character.asset.clip_seconds(clip).is_some()
            })
        } else {
            selected
        };
        character.arms.play(arms, character.clip.0);
        character.over_legs = arms.is_some();
        let changed = selected != character.clip;
        if changed {
            character.fade = character.last_pose.map(|timing| {
                Fade::leaving(
                    (character.clip, character.elapsed, character.rate),
                    timing,
                    character.fade,
                    blend_seconds(selected.0, controller.newer),
                )
            });
            character.clip = selected;
            character.elapsed = 0.0;
        }
        character.rate = if kept {
            character.rate
        } else if let Some(rate) = ground_motion.as_ref().and_then(|motion| {
            motion.rate(
                selected.0,
                &character.asset,
                character.scale * transform.scale.y,
            )
        }) {
            rate
        } else if selected.0 == SWIM_CLIP {
            swim_rate(swimming_speed)
        } else {
            1.0
        };
        if let Some(seconds) = pinned {
            character.elapsed = seconds;
        }
        let (clip, held) = selected;
        character.last_pose = Some(pinned.map_or(Timing::Running, Timing::Pinned));
        let pose = animation_pose(&character.asset, (clip, held), character.elapsed);
        let pose = match character.fade {
            Some(fade) => fade.pose(&character.asset).toward(&pose, fade.share()),
            None => pose,
        };
        let pose = character.arms.over(&character.asset, pose);
        let posed = character.asset.joints_of(&pose);
        if measuring {
            log_soles(
                character,
                (id, id.and_then(|id| world.spawn(id)), remote),
                (&posed, &placed),
                (transform.translation, changed, now),
            );
        }
        let attachments = character.asset.attachments(&posed);
        // The name rides just over the head as the pose moves it (inferred,
        // a recording item); a corpse's stays where its lying body puts it.
        if let (Some(mut overhead), Some(top), None) = (
            overhead,
            character.asset.top(&posed, &character.shown),
            lying,
        ) {
            overhead.set_if_neq(character.overhead(top));
        }
        // Held items follow their hand or shield point, and stay hidden on a
        // skeleton without one rather than sitting at the model's origin.
        character.attachments = attachments;
        for item in character.held.iter().flatten() {
            let Ok((mut placed, mut shown)) = held_items.get_mut(item.entity) else {
                continue;
            };
            let point = attachments[item.point.index()];
            if let Some(point) = point {
                *placed = Transform::from_matrix(point);
            }
            let visibility = if point.is_some() {
                Visibility::Inherited
            } else {
                Visibility::Hidden
            };
            shown.set_if_neq(visibility);
        }
        // The GPU places the vertices by the joints; no mesh changes.
        for (entity, joint) in character.joints.iter().zip(&posed) {
            if let Ok(mut transform) = joints.get_mut(*entity) {
                transform.set_if_neq(Transform::from_matrix(*joint));
            }
        }
    }
}

impl AnimatedCharacter {
    /// Scale applied to this character under its root. The local player's
    /// movement root itself is unscaled.
    pub const fn draw_scale(&self) -> f32 {
        self.scale
    }

    /// The clip playing, its time, and its loop length where it loops, for
    /// effects that follow the pose.
    #[must_use]
    pub fn effect_pose(&self) -> (&'static str, f32, Option<f32>) {
        let (clip, held) = self.clip;
        let loop_length = (!held).then(|| self.asset.clip_seconds(clip)).flatten();
        (
            clip,
            animation_time(&self.asset, self.clip, self.elapsed),
            loop_length,
        )
    }

    /// The joint entity of bone `index`.
    #[must_use]
    pub fn bone_entity(&self, index: usize) -> Option<Entity> {
        self.joints.get(index).copied()
    }

    /// The clip it shows next and the time in it when that is pinned, as
    /// [`chosen_clip`] picks it, carrying a rise from sitting on by the
    /// `step` seconds since its last pose.
    fn next_clip(
        &mut self,
        lying: Option<f32>,
        posture: Option<eq_client_core::PostureState>,
        gesture: Option<Gesture>,
        step: f32,
    ) -> ((&'static str, bool), Option<f32>) {
        let moving = self.moving_for > 0.0;
        self.rise = rising(
            self.rise,
            (self.clip, self.elapsed, step),
            self.asset.clip_seconds(SITTING_CLIP.0),
            lying.is_some() || moving || gesture.is_some() || posed(posture),
        );
        chosen_clip(lying, posture, moving, gesture, self.rise)
    }

    /// The casting gesture it is playing, if any: the seconds since it began
    /// and the seconds left of its clip.
    pub fn casting_gesture(&self) -> Option<(f32, f32)> {
        let (motion, since) = self.swings.latest?;
        if !(42..=44).contains(&motion.action) {
            return None;
        }
        let length = |clip: &str| self.asset.clip_seconds(clip);
        let gesture = self.swings.gesture(length)?;
        Some((since, (length(gesture.clip)? - gesture.at) / motion.speed))
    }
}

impl AnimatedCharacter {
    /// Where its name rides over its root when its pose's top is `top`, in
    /// the model's own units.
    fn overhead(&self, top: f32) -> crate::names::Overhead {
        crate::names::Overhead(top * self.scale + self.lift)
    }

    /// Where its model hangs from its root, leaning by `tilt` about its
    /// soles' point under the root, which stays where the root puts it.
    /// Apply the resting adjustment along the model's up axis before tilting.
    fn hung(&self, tilt: eq_client_core::Tilt, progress: f32) -> Transform {
        let lift = self.lift + self.rest_lift * self.scale * progress;
        let upright = Transform::from_xyz(0.0, lift, 0.0)
            .with_rotation(Quat::from_rotation_y(eq_client_core::model_yaw()))
            .with_scale(Vec3::splat(self.scale));
        if tilt.upright() {
            return upright;
        }
        let turn = tilt.rotation();
        let soles = Vec3::Y * (self.lift + self.soles * self.scale);
        Transform {
            translation: soles + turn * (upright.translation - soles),
            rotation: turn * upright.rotation,
            ..upright
        }
    }
}

/// Keeps the resting pose above the sampled floor in either setting.
/// Where the quality-of-life setting is on ([`Fix::CorpsesAlongGround`]): its model
/// leans about its soles by the tilt found for it, heading × pitch × roll
/// with its root's heading, a share of it while it falls. Off, or with no
/// tilt found, it lies level as before. Adam's choice (10-20); what the
/// official client does is inferred, checklist item 6.282.
///
/// [`Fix::CorpsesAlongGround`]: eq_client_core::qol::Fix::CorpsesAlongGround
pub fn lie(
    options: Res<eq_client_state::options::OptionsState>,
    corpses: Query<(&AnimatedCharacter, &Corpse)>,
    mut models: Query<&mut Transform>,
    real: eq_client_state::real_clock::RealClock,
) {
    let on = options
        .options
        .qol
        .on(eq_client_core::qol::Fix::CorpsesAlongGround);
    let now = real.now();
    for (character, corpse) in &corpses {
        let progress = if corpse.tilt.is_some() {
            corpse.leaning(now, character.asset.clip_seconds(DEATH.0))
        } else {
            0.0
        };
        let tilt = corpse
            .tilt
            .filter(|_| on)
            .map(|tilt| tilt.share(progress))
            .unwrap_or_default();
        if let Ok(mut model) = models.get_mut(character.model) {
            model.set_if_neq(character.hung(tilt, progress));
        }
    }
}

/// Logs at debug level where a posed character's soles are drawn: on its
/// "Clip" line when its clip changed, and once a second while a remote
/// spawn stands where its latest report left it, with how far its root is
/// drawn across the ground from that report, for reading a shot taken then
/// against. It changes nothing drawn.
fn log_soles(
    character: &mut AnimatedCharacter,
    (id, spawn, remote): (
        Option<u16>,
        Option<&eq_client_core::world::Spawn>,
        Option<&crate::entities::RemoteEntity>,
    ),
    (posed, (placed, collision)): (&[Mat4], &Placed),
    (root, changed, now): (Vec3, bool, std::time::Instant),
) {
    let feet = remote.and_then(crate::entities::RemoteEntity::feet);
    let (clip, held) = character.clip;
    let model = placed.get(character.model).ok();
    let floors = collision
        .as_ref()
        .and_then(|collision| collision.0.as_ref());
    let soles = || {
        let reach = spawn.and(feet).unwrap_or(0.0);
        DrawnSoles::of(&character.asset, model?, posed, floors, reach)
    };
    if changed {
        // Which clip a drawn spawn plays and where its soles are drawn in
        // it, for reading a look against.
        let soles = soles();
        debug!(
            spawn = id,
            clip,
            held,
            soles = soles.as_ref().map(bevy::log::tracing::field::display),
            "Clip"
        );
    }
    let (Some(id), Some(spawn), true) = (id, spawn, feet.is_some()) else {
        return;
    };
    let since = now.saturating_duration_since(spawn.reported);
    let still = spawn.state.velocity.iter().all(|speed| *speed == 0.0);
    let due = character
        .measured
        .is_none_or(|last| now.saturating_duration_since(last) >= STILL_EVERY);
    if !(still && since <= STILL_FOR && due) {
        return;
    }
    let reported = Vec3::from_array(eq_client_core::render_position(spawn.state.position));
    let across = Vec2::new(root.x, root.z).distance(Vec2::new(reported.x, reported.z));
    let soles = soles().map_or_else(|| "none".to_owned(), |soles| soles.to_string());
    character.measured = Some(now);
    debug!(
        "spawn {id} still {:.1} s after its report in {clip}: root {across:.2} across \
         from the report, soles {soles}",
        since.as_secs_f32(),
    );
}

/// How often a still spawn's soles are logged, and for how long after its
/// latest report.
const STILL_EVERY: std::time::Duration = std::time::Duration::from_secs(1);
const STILL_FOR: std::time::Duration = std::time::Duration::from_secs(30);

/// Where a posed character's soles are drawn and the floor under them, in
/// the renderer's frame, for a debug line a look reads; it changes nothing
/// drawn.
#[derive(Clone, Copy, Debug, PartialEq)]
struct DrawnSoles {
    /// The height of the lowest point of its base pieces.
    height: f32,
    /// The collision floor nearest that point, straight under or over it,
    /// within the reach it was looked for in.
    floor: Option<f32>,
}

impl DrawnSoles {
    /// The soles of `posed` hung from the model where it was last placed
    /// (its `GlobalTransform`, as the GPU places the vertices by, one frame
    /// old), and the floor of `floors` nearest them within `reach` either
    /// way. None for a model without base pieces.
    fn of(
        asset: &CharacterAsset,
        model: &GlobalTransform,
        posed: &[Mat4],
        floors: Option<&eq_client_core::movement::CollisionWorld>,
        reach: f32,
    ) -> Option<Self> {
        let model = model.to_matrix();
        let hung: Vec<Mat4> = posed.iter().map(|joint| model * *joint).collect();
        let lowest = asset.bottom(&hung)?;
        let floor = floors.and_then(|floors| floors.nearest_ground(lowest, reach, reach));
        Some(Self {
            height: lowest.y,
            floor,
        })
    }
}

impl std::fmt::Display for DrawnSoles {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.floor {
            Some(floor) => write!(
                f,
                "{:.2}, {:+.2} from the floor at {floor:.2}",
                self.height,
                self.height - floor
            ),
            None => write!(f, "{:.2} with no floor in reach", self.height),
        }
    }
}

/// What a character plays once over its stance and walk: a swing the
/// server sent, or the casting gesture of a cast it completed.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Gesture {
    /// The clip, such as `C05`.
    clip: &'static str,
    /// Time in the clip after applying the playback speed.
    at: f32,
}

/// The swings the server sent for one character and the casts it completed,
/// as its animation follows them.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Swings {
    /// The count of the latest cue followed; None before the character has
    /// followed the world's motions at all.
    seen: Option<u64>,
    /// The cue playing, or played last, and the wall-clock seconds since it
    /// started.
    latest: Option<(Motion, f32)>,
    /// The last swing refused while another played, which the older
    /// controller plays when the character next stands idle.
    kept: Option<Motion>,
}

impl Swings {
    /// Follows the world's swings, blows and completed casts for the
    /// character over a frame of `dt` seconds. Returns true where one
    /// starts. Those already there when the character is first drawn are
    /// treated as over.
    ///
    /// Nothing cuts a swing or a blow before its clip ends. The newer
    /// controller drops what comes meanwhile, but starts the same clip
    /// again; the older one keeps the last swing for when the character
    /// next stands idle, unless it moves first, and drops the rest
    /// (0x4891e9; 0x450a17, 0x450c2f).
    fn follow(
        &mut self,
        news: impl Iterator<Item = Motion>,
        dt: f32,
        controller: Controller,
        length: impl Fn(&str) -> Option<f32>,
    ) -> bool {
        if let Some((_, since)) = &mut self.latest {
            *since += dt;
        }
        let seen = self.seen;
        let mut news: Vec<_> = news
            .filter(|motion| seen.is_none_or(|seen| motion.count > seen))
            .collect();
        news.sort_unstable_by_key(|motion| motion.count);
        self.seen = news.last().map(|motion| motion.count).or(seen).or(Some(0));
        if seen.is_none() {
            return false;
        }
        if controller.moving {
            self.kept = None;
        }
        let mut started = false;
        if self.gesture(&length).is_none()
            && let Some(kept) = self.kept.take()
        {
            self.latest = Some((kept, 0.0));
            started = true;
        }
        for mut motion in news {
            // Use authored timing when the cue has no usable rate.
            if !motion.speed.is_finite() || motion.speed <= 0.0 {
                motion.speed = 1.0;
            }
            let Some(clip) = played_clip(motion.action, |clip| length(clip).is_some()) else {
                continue;
            };
            let held = self.gesture(&length).filter(|_| {
                self.latest
                    .is_some_and(|(held, _)| Controller::holds(held.action))
            });
            match held {
                Some(held) if !(controller.newer && held.clip == clip) => {
                    if controller.keeps(motion.action) {
                        self.kept = Some(motion);
                    }
                }
                _ => {
                    self.latest = Some((motion, 0.0));
                    started = true;
                }
            }
        }
        started
    }

    /// Starts a motion of the character's own, such as an idle move.
    fn plays(&mut self, action: u16, speed: f32) {
        let motion = Motion {
            count: self.seen.unwrap_or_default(),
            action,
            speed,
        };
        self.latest = Some((motion, 0.0));
    }

    /// Whether the motion that started last is a swing.
    fn swinging(&self) -> bool {
        self.latest
            .is_some_and(|(motion, _)| is_swing(motion.action))
    }

    /// Ends an idle move at once, as moving, turning, sitting and ducking do.
    fn leaves_idle_move(&mut self) {
        self.latest
            .take_if(|(motion, _)| stance::is_idle_move(motion.action));
    }

    /// What the character plays over its stance: the latest swing or
    /// casting gesture until its clip ends, in the clip the model has for it
    /// (`length` gives none for a clip the model lacks). Nothing plays
    /// during a cast, only once it completes, as the official client does
    /// (checked against it, 10-14).
    fn gesture(&self, length: impl Fn(&str) -> Option<f32>) -> Option<Gesture> {
        let (motion, since) = self.latest?;
        let clip = played_clip(motion.action, |clip| length(clip).is_some())?;
        let at = since * motion.speed;
        (at < length(clip)?).then_some(Gesture { clip, at })
    }
}

/// The sitting clip: sitting down, held on its last frame once seated.
const SITTING_CLIP: (&str, bool) = ("P02", true);

/// Whether the posture is one a character holds a clip for, which a
/// gesture does not play over.
fn posed(posture: Option<eq_client_core::PostureState>) -> bool {
    use eq_client_core::PostureState;
    matches!(
        posture,
        Some(
            PostureState::Sitting
                | PostureState::Lying
                | PostureState::Looting
                | PostureState::Bandaging
                | PostureState::Ducking
        )
    )
}

/// Where a character standing up from sitting is drawn in the sitting
/// clip, if it is: the sitting clip played backwards at its own frame
/// timing, once, from the frame the sit left it on, so it rises rather than
/// popping to its stance. `previous` is the rise so far; `shown` the clip
/// last drawn, the time in it and the seconds since that pose; `length` the
/// sitting clip's, if the model has one. `held` is a posture, a gesture,
/// movement or death taking over, which ends the rise at once; sitting again
/// mid-rise resumes the sit from where the rise left it, since the clip
/// drawn is the same and runs on from there.
///
/// Adam's choice (10-20): the official client's stand is inferred to be its
/// sit reversed, at the sit's speed (recording checklist 6.281).
fn rising(
    previous: Option<f32>,
    (shown, elapsed, step): ((&'static str, bool), f32, f32),
    length: Option<f32>,
    held: bool,
) -> Option<f32> {
    if held {
        return None;
    }
    match previous {
        Some(at) => Some(at - step).filter(|at| *at > 0.0),
        None if shown == SITTING_CLIP => length
            .map(|length| elapsed.min(length))
            .filter(|at| *at > 0.0),
        None => None,
    }
}

/// The clip a character shows, and the time in it when that is pinned
/// rather than run on from when the clip was chosen. A corpse plays the
/// death clip from `corpse` seconds since it fell, staying on its last
/// frame, the body lying on the ground (a held clip stays there); one that
/// arrived dead is given a time long past, so it lies rather than falling
/// each time it is drawn (the fall is inferred). Sitting, lying, looting and
/// ducking show their posture; otherwise a swing or a completed cast's
/// gesture plays once over the stance and the walk alike, its clips being
/// the whole body's (inferred). Standing up from sitting comes after the
/// gesture: the sitting clip at the time [`rising`] gives.
fn chosen_clip(
    corpse: Option<f32>,
    posture: Option<eq_client_core::PostureState>,
    moving: bool,
    gesture: Option<Gesture>,
    rise: Option<f32>,
) -> ((&'static str, bool), Option<f32>) {
    if let Some(since) = corpse {
        return (DEATH, Some(since));
    }
    match (gesture, rise) {
        (Some(Gesture { clip, at }), _) if !posed(posture) => ((clip, true), Some(at)),
        (_, Some(at)) if !posed(posture) && !moving => (SITTING_CLIP, Some(at)),
        _ => (posture_clip(posture, moving), None),
    }
}

/// The clip each of the servers' animation numbers plays, from 1, as
/// `EQEmu` documents them (eqemu-docs-v2, docs/server/npc/animations.md);
/// TAKP numbers its animations the same. The codes are the models' own clip
/// names. Inferred: which clip the official client plays for a number is a
/// recording item.
#[rustfmt::skip]
const ACTION_CLIPS: [&str; 73] = [
    // 1 to 11: the weapon swings, kicks and the bow.
    "C01", "C02", "C03", "C04", "C05", "C06", "C07", "C08", "C09", "C10", "C11",
    // 12 to 16: struck, drowning and dying.
    "D01", "D02", "D03", "D04", "D05",
    // 17 to 26: moving about, and standing.
    "L01", "L02", "L03", "L04", "L05", "L06", "L07", "L08", "L09", "O01",
    // 27 to 31: socials.
    "S01", "S02", "S03", "S04", "S05",
    // 32 to 38: stances.
    "P01", "P02", "P03", "P04", "P05", "P06", "P07",
    // 39 to 47: the instruments, the three casting gestures and the monk
    // attacks.
    "T01", "T02", "T03", "T04", "T05", "T06", "T07", "T08", "T09",
    // 48 to 70: socials.
    "S06", "S07", "S08", "S09", "S10", "S11", "S12", "S13", "S14", "S15", "S16", "S17",
    "S18", "S19", "S20", "S21", "S22", "S23", "S24", "S25", "S26", "S27", "S28",
    // 71 to 73: stances.
    "P08", "O02", "O03",
];

/// The clip a server animation number plays; None for a number without one.
fn action_clip(action: u16) -> Option<&'static str> {
    ACTION_CLIPS
        .get(usize::from(action).checked_sub(1)?)
        .copied()
}

/// The clip a model plays for a server animation number: the table's, or
/// where the model lacks it, the lowest-numbered clip of its kind the model
/// has. An attack (1 to 11) stands in with another attack, and a casting
/// gesture (42 to 44) with another casting gesture; anything else the model
/// lacks plays nothing. Inferred, a recording item: `EQEmu`'s documentation
/// notes that a number plays differently from one race's model to
/// another's, and the gnoll's model has no clip for its own hand-to-hand
/// swing, kick or bash.
fn played_clip(action: u16, has: impl Fn(&str) -> bool) -> Option<&'static str> {
    let clip = action_clip(action)?;
    if has(clip) {
        return Some(clip);
    }
    let kin = match action {
        1..=11 => 1..=11,
        42..=44 => 42..=44,
        _ => return None,
    };
    kin.filter_map(action_clip).find(|clip| has(clip))
}

/// Where a drawn character stands: its root, and for the player the boat
/// it is drawn on with that boat's drawn pose, or its supporting lift.
#[derive(Clone, Copy, Debug)]
struct Footing {
    at: Vec3,
    carrier: Option<(
        eq_client_core::movement::CarrierSample,
        eq_client_core::WorldPosition,
    )>,
    lift: Option<u8>,
}

/// How far, squared, a character moved itself between two footings: across
/// the boat it stood on both times (the same spawn incarnation, whichever
/// report drew it), so a boat carrying a still rider is not
/// the rider walking; else across the world. A still rider stands while the
/// boat moves: the program picks moving or idle from the spawn's own
/// velocity, which for a rider leaves out the boat's (0x44fa8f, 0x4bf9b2,
/// read R38). On a supporting lift only horizontal deck travel walks the
/// player, including the step onto it; a fall without that support still
/// goes by world travel.
fn moved(previous: Footing, now: Footing) -> f32 {
    let local = |at: Vec3, pose| {
        let world = eq_client_core::world_position(at.to_array(), 0.0);
        Vec3::from_array(eq_client_core::render_position(
            eq_client_core::movement::carrier_local(pose, world),
        ))
    };
    match (previous.carrier, now.carrier) {
        (Some((was, then)), Some((is, pose)))
            if was.spawn_id == is.spawn_id && was.incarnation == is.incarnation =>
        {
            local(previous.at, then).distance_squared(local(now.at, pose))
        }
        (None, None)
            if now.lift.is_some() && (previous.lift.is_none() || previous.lift == now.lift) =>
        {
            let step = now.at - previous.at;
            step.x * step.x + step.z * step.z
        }
        _ => previous.at.distance_squared(now.at),
    }
}

/// The program's speed unit is units a 50 ms tick, 20 of them a second.
const TICKS_PER_SECOND: f32 = 20.0;

/// The least speed, in units a second, at which a spawn's report says it
/// moves: the program's moving test is a squared speed of 0.01 in units a
/// tick (0x44fa8f, 0x435b36, read R38), so 0.1 a tick.
const REPORTED_MOVING: f32 = 0.1 * TICKS_PER_SECOND;

/// What another spawn's latest report says it does, as the program's
/// picker reads the spawn's own velocity (0x44fa8f, reads R38 and R49-27
/// (b)), in units a tick: a squared speed under 0.01 is idle; at or over
/// it, it moves across, or only up or down where x and y are both under
/// 0.001; a jump or a fall plays its own clip. A rider's report leaves out
/// the boat it stands on, so one standing on a moving ferry stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Reported {
    Still,
    Moving,
    /// Rising or falling fast enough for the picker's jump or fall clip,
    /// which it plays in place of the walk, the run or the stance.
    Airborne(&'static str),
}

/// [`Reported`] for another spawn's latest report. Forward input counts
/// as moving too: the movement step turns a spawn's input speed into its
/// velocity (0x4bfe0f, read R39 C), and servers that send no deltas move
/// their spawns on the input alone (inferred, recording checklist 6.481).
///
/// Its vertical speed is `carried`, in units a tick, where this client
/// carries the spawn from a floor, else the report's. Both of the program's
/// pickers read the spawn's live velocity each frame against the actor's
/// jump strength, 1.35 a tick (0x4868ee, 0x44fa8f; read 12-01
/// remote-jump-anim): moving across, the running jump at or over the
/// strength and the fall under -3.2; still across, the standing jump at or
/// over half the strength and the fall under -2.25; in between, the walk,
/// the run or the stance. The standing rise is the models' L04, L03 for
/// race 0x31 (inferred, 6.611).
fn reported(state: &eq_client_core::SpawnState, carried: Option<f32>) -> Reported {
    reported_motion(state.velocity, state.forward, state.race, carried)
}

fn reported_motion(velocity: [f32; 3], forward: f32, race: u32, carried: Option<f32>) -> Reported {
    let [x, y, z] = velocity.map(|speed| speed / TICKS_PER_SECOND);
    let z = carried.filter(|speed| speed.is_finite()).unwrap_or(z);
    let strength = eq_client_assets::falls::JUMP_STRENGTH / TICKS_PER_SECOND;
    if forward == 0.0 && x * x + y * y + z * z < 0.01 {
        Reported::Still
    } else if forward != 0.0 || x.abs() >= 0.001 || y.abs() >= 0.001 {
        if z >= strength {
            Reported::Airborne("L03")
        } else if z < -3.2 {
            Reported::Airborne("L05")
        } else {
            Reported::Moving
        }
    } else if z >= 0.5 * strength {
        Reported::Airborne(if race == 0x31 { "L03" } else { "L04" })
    } else if z < -2.25 {
        Reported::Airborne("L05")
    } else {
        Reported::Still
    }
}

/// The clip a rising or falling spawn plays: `clip` in place of the
/// walk or run it would otherwise play, or the stance where the model
/// lacks it. A posture, a gesture or death keeps its clip. The rise plays
/// once and holds its last frame; the fall repeats (inferred, 6.611).
fn in_the_air(
    selected: (&'static str, bool),
    clip: &'static str,
    has: impl Fn(&str) -> bool,
) -> (&'static str, bool) {
    match selected.0 {
        "L01" | "L02" if has(clip) => (clip, clip != "L05"),
        "L01" | "L02" => (STANDING_CLIP, false),
        _ => selected,
    }
}

/// Titanium's own-player picker (0x4868ee, read 157). Its strength is the
/// unscaled actor field, not launch speed divided by its factor. `EqMac` and
/// `RoF2` follow it provisionally; their own selectors remain unread. Other
/// spawns use the same thresholds ([`reported`]).
/// Postures, gestures, water and carriers retain their existing precedence.
fn own_air_clip(
    selected: (&'static str, bool),
    pose: eq_client_movement::pose::Snapshot,
    has: impl Fn(&str) -> bool,
) -> (&'static str, bool) {
    if !matches!(selected.0, STANDING_CLIP | "L01" | "L02")
        || !pose.horizontal.is_finite()
        || !pose.vertical.is_finite()
    {
        return selected;
    }
    // As another spawn's: this slow in all, it stands (0x488ecd), so the end
    // of a slide after a release does.
    let slow = pose.horizontal.length_squared() + pose.vertical * pose.vertical
        < 0.01 * TICKS_PER_SECOND * TICKS_PER_SECOND;
    let moving = !slow && pose.horizontal.abs().max_element() >= 0.001 * TICKS_PER_SECOND;
    let strength = eq_client_assets::falls::JUMP_STRENGTH;
    let clip = if moving {
        if pose.vertical >= strength {
            "L03"
        } else if pose.vertical < -3.2 * TICKS_PER_SECOND {
            "L05"
        } else {
            return if selected.0 == STANDING_CLIP {
                ("L01", false)
            } else {
                selected
            };
        }
    } else if pose.vertical >= 0.5 * strength {
        "L04"
    } else if pose.vertical < -2.25 * TICKS_PER_SECOND {
        "L05"
    } else {
        return (STANDING_CLIP, false);
    };
    if has(clip) {
        (clip, clip != "L05")
    } else {
        // As for a missing remote airborne clip, retain a valid stance.
        (STANDING_CLIP, false)
    }
}

/// A jump clip that has started plays to its end. The program's pickers ask
/// for a clip every frame, and its set-animation rule (0x4891e9, called
/// from 0x48960d; read 12-01) keeps a playing jump clip, 0x7b or 0x7c,
/// whose track has not finished: what the picker asks for in its place,
/// the run, the stance, the fall or the other jump, waits as the pending
/// clip and starts when the jump clip ends, in the air or after landing,
/// which plays nothing itself (0x48b6c5). Asked for the jump clip it is
/// already playing, it only updates it, so a second jump inside the first
/// one's clip does not start it again. So `current`, `elapsed` seconds in,
/// stays in place of `selected` while it is such a clip with time left:
/// the track ends its clip's period after it started, at the pickers'
/// speed of 1 for both jumps, and the period of a clip played once runs to
/// its last frame (EQGraphicsDX9.dll 0x10037cc0), which is the length the
/// model gives here.
/// A posture, a gesture, a swim or a death takes over at once, as before;
/// whether the program makes those wait too is unread. The fall clip is
/// swapped at once as before: the program holds it too, but when a looping
/// track counts as finished is unread. Read for the controller the jump
/// thresholds belong to (0x6481f0); the older one (0x6446b0) is unread and
/// taken to do the same.
fn held_jump(
    current: (&'static str, bool),
    elapsed: f32,
    selected: (&'static str, bool),
    seconds: impl Fn(&str) -> Option<f32>,
) -> (&'static str, bool) {
    let waits = matches!(
        selected.0,
        STANDING_CLIP | "L01" | "L02" | "L03" | "L04" | "L05"
    );
    if matches!(current.0, "L03" | "L04")
        && waits
        && selected.0 != current.0
        && seconds(current.0).is_some_and(|length| elapsed < length)
    {
        current
    } else {
        selected
    }
}

/// The clip a character plays at its pace ([`paced_clip`]); a change into
/// the walk or the run logs the pace it was chosen by.
fn paced(
    selected: (&'static str, bool),
    current: (&'static str, bool),
    asset: &CharacterAsset,
    (world, id, own, controls): (
        &eq_client_core::world::ClientWorld,
        Option<u16>,
        bool,
        Option<&eq_client_movement::Controls>,
    ),
    water: Water,
) -> (&'static str, bool) {
    use eq_client_core::{
        SpawnKind,
        movement::{record_speed, runs},
    };
    let (speed, walk_speed, run_speed) = pace(world, id, own, controls);
    // The player runs where the drawn step was a run held ahead, and strafing
    // alone, backing up and sliding on after a release walk (0x4868ee). Where
    // no step says, it moves at the pace it chose.
    let runs = if own {
        let titanium = eq_client_state::generations::dialect(world.generation()).remote_motion_read;
        controls
            .and_then(eq_client_movement::Controls::drawn_stride)
            .filter(|_| titanium)
            .map_or_else(
                || !controls.is_some_and(|controls| controls.choices.walking),
                |drawn| drawn.forward == eq_client_movement::pose::Forward::Run,
            )
    } else if eq_client_state::generations::dialect(world.generation()).remote_motion_read
        && let Some(spawn) = id.and_then(|id| world.spawn(id))
        && matches!(spawn.state.kind, SpawnKind::Player | SpawnKind::Npc)
    {
        remote::runs(&spawn.state, asset.has_root_bone(), water)
    } else {
        runs(speed, walk_speed)
    };
    let selected = paced_clip(selected, runs, |clip| asset.clip_moves_body(clip));
    if selected != current && matches!(selected.0, "L01" | "L02") {
        debug!(
            spawn = id,
            own,
            clip = selected.0,
            speed,
            forward = id
                .and_then(|id| world.spawn(id))
                .map(|spawn| spawn.state.forward),
            walk = record_speed(walk_speed),
            run = record_speed(run_speed),
            "Moving pace"
        );
    }
    selected
}

/// The pace a drawn character moves at, in units per second, with its
/// record's walk and run speeds: another spawn's by the speed of its latest
/// report, even when its input decides the clip separately in [`paced`]; the
/// player's by the speed its movement asks for (its run, or its walk while
/// walking), logged beside its choice.
fn pace(
    world: &eq_client_core::world::ClientWorld,
    id: Option<u16>,
    own: bool,
    controls: Option<&eq_client_movement::Controls>,
) -> (f32, f32, f32) {
    use eq_client_core::movement::record_speed;
    if own {
        let walking = controls.is_some_and(|controls| controls.choices.walking);
        let (walk, run) = world
            .player()
            .map_or((0.0, 0.0), |player| (player.walk_speed, player.run_speed));
        // The record's own speeds where it has them; else what the session
        // lets the player move at.
        let asked = if walk > 0.0 && run > walk {
            record_speed(if walking { walk } else { run })
        } else {
            controls
                .and_then(|controls| {
                    if walking {
                        controls.granted.walk_speed
                    } else {
                        controls.granted.speed
                    }
                })
                .unwrap_or(0.0)
        };
        return (asked, walk, run);
    }
    id.and_then(|id| world.spawn(id))
        .map_or((0.0, 0.0, 0.0), |spawn| {
            let [x, y, _] = spawn.state.velocity;
            (x.hypot(y), spawn.state.walk_speed, spawn.state.run_speed)
        })
}

/// The moving clip a character plays at its pace: the run (`L02`) when it
/// `runs`, else the walk (`L01`); either one the model has only for its root
/// gives way to the other, and a ducking walk (`L06`) the model has only for
/// its root gives way to the ducked stance (`L08`). `moves` says whether the
/// model's clip moves the body. A model lacking both moving clips shows what
/// it chose. Other clips pass unchanged. Inferred, recording checklist item
/// 6.232.
fn paced_clip(
    (clip, held): (&'static str, bool),
    runs: bool,
    moves: impl Fn(&str) -> bool,
) -> (&'static str, bool) {
    match clip {
        "L01" => {
            let (chosen, other) = if runs { ("L02", "L01") } else { ("L01", "L02") };
            let clip = if !moves(chosen) && moves(other) {
                other
            } else {
                chosen
            };
            (clip, held)
        }
        "L06" if !moves("L06") => ("L08", true),
        _ => (clip, held),
    }
}

/// The program's swim (its animation 0x25), the clip `EQEmu` numbers 37
/// (inferred, recording checklist 6.485: R43 reads the program's ids, and
/// its 0x11-0x19 run as `EQEmu`'s 17-25, L01-L09).
const SWIM_CLIP: &str = "P06";

/// Treading water (the program's 0x19, `L09`): in water, still, sinking or
/// resting on the bottom (read R43).
const TREAD_CLIP: &str = "L09";

/// Races that stand rather than tread when still in water (0x44fa8f:
/// 0x18, 0x3d and 0x4a; read R43).
const STILL_IN_WATER: [u32; 3] = [0x18, 0x3d, 0x4a];

/// How near the soles, above or below, a floor makes a body with its origin
/// out of the water a walker rather than a swimmer (inferred).
const WADING_FLOOR: f32 = 1.0;

/// How far under the soles the floor probe looks for liquid, in world
/// units (0x48b52c's probe just below the soles, read R43; the distance is
/// inferred).
const SOLE_PROBE: f32 = 0.1;

/// Where a drawn character is in liquid, for its pose (read R43).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Water {
    /// Neither its origin nor the floor under its soles is in liquid.
    Dry,
    /// Its origin is dry and its soles hang in liquid over no floor near
    /// them, as a swimmer bobbing at the surface does.
    Wading,
    /// Its origin is in liquid (the program's level 5 or more at +0xad).
    Swimming,
}

/// Where a character whose root (its origin) is at `origin`, with its soles
/// `feet` under it, is in the zone's liquid. Water and lava both count,
/// as every wet level does in the program (read R43).
fn water_at(
    collision: &eq_client_core::movement::CollisionWorld,
    origin: Vec3,
    feet: f32,
) -> Water {
    let soles = origin - Vec3::Y * feet;
    if collision.liquid_at(origin).is_some() {
        Water::Swimming
    } else if collision.liquid_at(soles - Vec3::Y * SOLE_PROBE).is_some()
        // Walking out on the bottom walks. The program lets a playing swim
        // or tread go on while any liquid is under the soles (read R43 c),
        // so the swim lasted to the waterline; Adam treats that as a bug
        // (6.673). Only soles hanging free keep it.
        && collision.ground(soles, WADING_FLOOR, WADING_FLOOR).is_none()
    {
        Water::Wading
    } else {
        Water::Dry
    }
}

/// How long a swimmer counts as moving across after its speed last
/// reached [`REPORTED_MOVING`], as the walk's `moving_for` holds, so one
/// frame whose drawn step is zero doesn't restart the swim.
const SWIM_HOLD: f32 = 0.15;

/// The swim hold left after `dt` seconds at `speed` units a second across,
/// and the speed the swim choice goes by: at least [`REPORTED_MOVING`]
/// while the hold lasts.
fn held_swim(left: f32, speed: f32, dt: f32) -> (f32, f32) {
    let left = if speed >= REPORTED_MOVING {
        SWIM_HOLD
    } else {
        (left - dt).max(0.0)
    };
    let choice = if left > 0.0 {
        speed.max(REPORTED_MOVING)
    } else {
        speed
    };
    (left, choice)
}

/// The swim clip's play rate at `speed` horizontal units a second: the
/// program's `sqrt(vx² + vy²) x 0.5 + 1` in units a tick (0x44fa8f, read
/// R43).
fn swim_rate(speed: f32) -> f32 {
    speed / 20.0 * 0.5 + 1.0
}

/// The clip a character shows in water, over the one its posture and motion
/// chose (`chosen`), as the program's picker does (0x44fa8f, read R43):
/// - origin in water and moving across: the swim, played faster the faster
///   it goes;
/// - origin in water otherwise (still, sinking or rising straight, or on
///   the bottom): treading water, except that three races stand and a
///   ducked body ducks (the program ducks on the bottom and treads ducked
///   mid-water; here a ducked body still in water ducks anywhere,
///   inferred, 6.485);
/// - origin dry with the soles hanging free in liquid (bobbing at the
///   surface): a swim or tread already playing goes on, else the dry
///   choice. Walking out on the bottom is dry ([`water_at`]);
/// - dry: the dry choice.
///
/// Only the stance and moving clips give way; sitting, lying, looting,
/// gestures and the dead keep theirs. A model without the clip keeps the
/// dry choice (the engine's own fallback is unread). Inferred (6.485): the
/// three races stand while sinking too, where the program treads on
/// motion straight up or down; and the Mac-era clients are assumed to pick
/// the same, unread.
fn wet_clip(
    chosen: (&'static str, bool),
    (water, speed, race): (Water, f32, Option<u32>),
    current: (&'static str, bool),
    has: impl Fn(&str) -> bool,
) -> (&'static str, bool) {
    if !matches!(chosen.0, "L01" | "L02" | "L06" | "L08") && chosen.0 != STANDING_CLIP {
        return chosen;
    }
    let moving = speed >= REPORTED_MOVING;
    let still = chosen == ("L08", true) || race.is_some_and(|race| STILL_IN_WATER.contains(&race));
    match water {
        Water::Wading if matches!(current.0, SWIM_CLIP | TREAD_CLIP) => current,
        Water::Swimming if moving && has(SWIM_CLIP) => (SWIM_CLIP, false),
        Water::Swimming if (moving || !still) && has(TREAD_CLIP) => (TREAD_CLIP, false),
        _ => chosen,
    }
}

/// WLD clip names documented by `EQEmu`; presentation never changes network position.
/// A moving character's walk (`L01`) is paced into its run by [`paced_clip`].
fn posture_clip(
    posture: Option<eq_client_core::PostureState>,
    moving: bool,
) -> (&'static str, bool) {
    use eq_client_core::PostureState;
    match posture {
        Some(PostureState::Sitting) => SITTING_CLIP,
        Some(PostureState::Ducking) if moving => ("L06", false),
        Some(PostureState::Ducking) => ("L08", true),
        Some(PostureState::Looting | PostureState::Bandaging) => ("P05", true),
        Some(PostureState::Lying) => ("D05", true),
        _ if moving => ("L01", false),
        _ => (STANDING_CLIP, false),
    }
}

/// Test helpers that prepare and draw a model.
#[cfg(any(test, feature = "testing"))]
pub mod testing {
    use super::{AnimatedCharacter, PreparedCharacter, prepare, spawn_prepared};
    use crate::staged::Stages;
    use bevy::ecs::system::RunSystemOnce;
    use bevy::mesh::skinning::SkinnedMeshInverseBindposes;
    use bevy::prelude::*;
    use eq_client_assets::characters::CharacterAsset;

    /// The clip selected by the real animation system for a test model.
    ///
    /// # Panics
    ///
    /// When `root` is no drawn model.
    #[must_use]
    pub fn clip(world: &World, root: Entity) -> &'static str {
        world.get::<AnimatedCharacter>(root).unwrap().clip.0
    }

    /// Unwrapped animation time, so a test can detect a restarted clip.
    ///
    /// # Panics
    ///
    /// When `root` is no drawn model.
    #[must_use]
    pub fn elapsed(world: &World, root: Entity) -> f32 {
        world.get::<AnimatedCharacter>(root).unwrap().elapsed
    }

    /// The stores a model goes in, empty, on an app or world.
    pub fn stores(world: &mut World) {
        world.init_resource::<Assets<Image>>();
        world.init_resource::<Assets<Mesh>>();
        world.init_resource::<Assets<StandardMaterial>>();
        world.init_resource::<Assets<SkinnedMeshInverseBindposes>>();
    }

    /// The test model, prepared in the world's stores.
    pub fn prepared(world: &mut World) -> PreparedCharacter {
        prepared_from(world, CharacterAsset::testing())
    }

    /// A model, prepared in the world's stores.
    ///
    /// # Panics
    ///
    /// When the stores are missing or the model prepares nothing.
    pub fn prepared_from(world: &mut World, asset: CharacterAsset) -> PreparedCharacter {
        world
            .run_system_once(
                move |mut images: ResMut<Assets<Image>>,
                      mut meshes: ResMut<Assets<Mesh>>,
                      mut materials: ResMut<Assets<StandardMaterial>>,
                      mut bindposes: ResMut<Assets<SkinnedMeshInverseBindposes>>| {
                    let mut staged = Stages::of(&images, &meshes, &materials, &bindposes).stage();
                    let prepared = prepare(asset.clone(), &mut staged);
                    staged.install((&mut images, &mut meshes, &mut materials, &mut bindposes));
                    prepared
                },
            )
            .unwrap()
            .unwrap()
    }

    /// Draws the prepared model under a new root; the root.
    ///
    /// # Panics
    ///
    /// Never: the system it runs takes only commands.
    pub fn drawn(world: &mut World, prepared: &PreparedCharacter) -> Entity {
        let prepared = prepared.clone();
        world
            .run_system_once(move |mut commands: Commands| {
                let root = commands.spawn(Transform::IDENTITY).id();
                spawn_prepared(&mut commands, root, &prepared, 0.0);
                root
            })
            .unwrap()
    }
}

#[cfg(test)]
mod blend_tests;
#[cfg(test)]
mod layer_tests;
#[cfg(test)]
mod own_jump_tests;
#[cfg(test)]
mod remote_tests;
#[cfg(test)]
mod stance_tests;
#[cfg(test)]
mod tests;
