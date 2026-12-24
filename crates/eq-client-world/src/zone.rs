//! A zone's entry, prepared off the frame thread: its assets, the player's
//! model and body, the scene drawn from them, and their collision, terrain
//! and cover.
mod warmup;
use crate::character::PreparedCharacter;
use crate::scene_collision::{
    BareTerrain, Collision, TerrainSurface, attach_zone, collision_triangles,
};
use crate::staged::Staged;
use crate::static_scene::StaticScene;
use bevy::prelude::*;
use eq_client_assets::{ZoneAsset, characters::CharacterAsset, regions::ZoneRegions};
use eq_client_core::render_position;
use eq_client_movement::PlayerBody;
pub use warmup::{ReadAhead, Warmup};

/// The zone to show and the player to stand in it.
pub struct Entry {
    /// The zone's assets.
    pub zone: ZoneAsset,
    /// The player's model, or None for a placeholder.
    pub character: Option<CharacterAsset>,
    /// Where the player stands, in render coordinates, and which way they face.
    pub placed: Transform,
    /// The body the player moves and collides by.
    pub body: PlayerBody,
    /// The checked Titanium head basis, when the admitted model supplies it.
    pub native_head: Option<crate::breath::head::Basis>,
    /// Selected actual native body inputs; absent for unsupported/unknown sources.
    pub native_body: Option<crate::body_model::Selected>,
    /// How many times its authored size the player's model is drawn.
    pub scale: f32,
    /// What the zone's header says about drawing models, which the mesh's
    /// headroom follows ([`crate::zone_navmesh::settings`]).
    pub zone_scale: eq_client_assets::scale::ZoneScale,
}

/// What an entry builds besides its scene.
#[derive(Clone, Copy, Default)]
pub struct Preparing {
    /// The triangles of the zone's navigation mesh.
    pub navmesh: bool,
    /// Water as the Titanium program swims in it.
    pub titanium_swimming: bool,
    /// The bare terrain, without the zone's objects and doors.
    pub terrain_only: bool,
}

/// CPU-heavy scene data prepared before returning to the render thread.
pub struct PreparedEntry {
    /// The zone's short name.
    pub zone_name: String,
    /// Which of the zone's versions was read.
    pub layout: eq_client_assets::ZoneLayout,
    /// The zone's regions.
    pub regions: ZoneRegions,
    /// The corners of the box around the zone's terrain.
    pub bounds: Option<([f32; 3], [f32; 3])>,
    /// The zone's drawn scene.
    pub scene: StaticScene,
    /// The player's model, or None for a placeholder.
    pub character: Option<PreparedCharacter>,
    /// The assets the scene and the player's model are drawn with.
    pub staged: Staged,
    /// Where the player stands, as [`Entry::placed`].
    pub placed: Transform,
    /// The body the player moves and collides by.
    pub body: PlayerBody,
    /// As [`Entry::native_head`].
    pub native_head: Option<crate::breath::head::Basis>,
    /// As [`Entry::native_body`].
    pub native_body: Option<crate::body_model::Selected>,
    /// How many times its authored size the player's model is drawn.
    pub scale: f32,
    /// As [`Entry::zone_scale`].
    pub zone_scale: eq_client_assets::scale::ZoneScale,
    /// The zone's collision.
    pub collision: Collision,
    /// The terrain alone, where the solid mesh also holds object faces.
    pub bare: Option<BareTerrain>,
    /// The upward faces walkers stand on.
    pub terrain: TerrainSurface,
    /// What rain and snow stop on.
    pub cover: crate::weather::Cover,
    /// The triangles to build the zone's navigation mesh over, when it is
    /// built.
    pub navmesh: Option<Vec<[[f32; 3]; 3]>>,
}

impl PreparedEntry {
    /// Uses the latest placement, including corrections received while loading.
    pub fn place(&mut self, position: eq_client_core::WorldPosition) {
        self.placed = placement(position);
    }

    /// Remembered feet must still fit the installed zone after
    /// an installation update. Keep its actual height, including water/air;
    /// never snap it to a different floor of a multi-level zone.
    pub fn preview_place(&mut self, feet: eq_client_core::WorldPosition) -> bool {
        let Some(placed) = selection_placement(feet, self.bounds, self.body.feet_offset) else {
            return false;
        };
        self.placed = placed;
        true
    }

    /// The renderer yaw the placed character faces.
    #[must_use]
    pub fn facing(&self) -> f32 {
        self.placed.rotation.to_euler(EulerRot::YXZ).0
    }

    /// Stands the character on the floor at a character select spot: the
    /// first floor at or below the spot's height and a little above it (at
    /// the spot's own height for a spot afloat in open water), or
    /// without a spot (or a floor under it) the highest surface at the
    /// centre of the zone's bounds, as the offline viewer starts.
    pub fn stand(&mut self, spot: Option<&eq_client_core::select_spots::Spot>) {
        let (min, max) = self
            .bounds
            .map_or((Vec3::splat(-100.0), Vec3::splat(100.0)), |(min, max)| {
                (Vec3::from_array(min), Vec3::from_array(max))
            });
        let centre = (min + max) * 0.5;
        let on_spot =
            spot.and_then(|spot| Some((self.terrain.spot_feet(spot)?, spot.position().heading)));
        let (feet, heading) = on_spot.unwrap_or_else(|| {
            let floor = self
                .terrain
                .height_at(centre.x, centre.z)
                .unwrap_or(centre.y);
            (Vec3::new(centre.x, floor, centre.z), 0.0)
        });
        self.placed = Transform::from_translation(feet + Vec3::Y * self.body.feet_offset)
            .with_rotation(Quat::from_rotation_y(eq_client_core::render_heading(
                heading,
            )));
    }
}

pub(crate) fn read_textures<T>(
    packs: &[String],
    load: impl FnMut(&[String]) -> Result<T, eq_client_assets::LoadError>,
) -> Result<T, eq_client_assets::LoadError> {
    eq_client_assets::graphics_packs::read_textures(packs, load, |error| {
        warn!("Could not read graphics pack, using installed textures: {error}");
    })
}

/// The layout a player's choices ask of the zones they enter.
#[must_use]
pub fn layout(choices: &eq_client_core::qol::Settings) -> eq_client_assets::ZoneLayout {
    if choices.on(eq_client_core::qol::Fix::RevampedZones) {
        eq_client_assets::ZoneLayout::Revamped
    } else {
        eq_client_assets::ZoneLayout::Classic
    }
}

/// The installation and ordered texture packs used by one background read.
#[derive(Clone, Copy)]
pub struct SceneSource<'a> {
    /// Optional local storage authorized by the login screen.
    pub texture_cache: Option<&'a crate::gpu_assets::ZoneCache>,
    /// The current preview or destination hint, never a player or scene.
    pub read_ahead: Option<&'a ReadAhead>,
    /// Original zone, character and collision files.
    pub directory: &'a std::path::Path,
    /// Read-only overrides in increasing priority.
    pub packs: &'a [String],
    /// Which archive the zone itself is read from.
    pub layout: eq_client_assets::ZoneLayout,
    /// The character archives models are read through, shared with the other
    /// models read for the same zone.
    pub archives: &'a eq_client_assets::characters::CharacterArchives,
}

impl SceneSource<'_> {
    fn zone(self, name: &str, usage: warmup::Use) -> Result<ZoneAsset, String> {
        let admission = usage == warmup::Use::Admission;
        if let Some(asset) = self
            .read_ahead
            .and_then(|read| read.read(self, name, usage))
        {
            return Ok(asset);
        }
        read_textures(self.packs, |ids| {
            if admission && self.texture_cache.is_some() {
                crate::gpu_assets::load_zone(
                    self.directory,
                    name,
                    self.layout,
                    ids,
                    self.texture_cache,
                )
            } else {
                eq_client_assets::load_zone_with_graphics(self.directory, name, self.layout, ids)
            }
        })
        .map_err(|error| format!("Zone {name} could not be loaded: {error}"))
    }

    /// Read the selected Luclin model using the same archive ordering as classic.
    ///
    /// # Errors
    /// The character and its appearance archives could not be loaded.
    pub fn luclin(
        self,
        model: &str,
        identity: (u32, u32),
    ) -> Result<CharacterAsset, eq_client_assets::LoadError> {
        read_textures(self.packs, |ids| {
            eq_client_assets::characters::load_luclin_with_graphics(
                self.directory,
                model,
                identity,
                self.archives,
                ids,
            )
        })
    }

    /// Read the classic character for admission, selection or a nearby spawn.
    ///
    /// # Errors
    /// The original model or its materials could not be loaded.
    pub fn character(
        self,
        zone: &str,
        model: &str,
    ) -> Result<CharacterAsset, eq_client_assets::LoadError> {
        read_textures(self.packs, |ids| {
            eq_client_assets::characters::load_installed_character_with_graphics(
                self.directory,
                Some(zone),
                model,
                self.archives,
                ids,
            )
        })
    }
}

impl Entry {
    /// The zone the world admitted the player to, with the player where the
    /// server put them, or why it cannot be shown.
    /// The player's own model is drawn by the installed client's rule, with
    /// the zone header's classic model scale flag, as every other spawn is
    /// ([`crate::drawn::Drawn`]).
    /// The installed WLD model supplies native body metadata where the
    /// complete ordinary-player path is supported. Other sources keep their
    /// existing provisional dimensions `[I]`.
    ///
    /// # Errors
    ///
    /// Says why the zone could not be loaded.
    pub fn admission(
        zone_name: &str,
        player: &eq_client_core::PlayerState,
        (client, flag): (eq_client_assets::ui::InstalledClient, Option<u32>),
        source: SceneSource<'_>,
        generation: eq_client_core::player_models::Generation,
        session: u64,
    ) -> Result<Self, String> {
        let zone = source.zone(zone_name, warmup::Use::Admission)?;
        let directory = source.directory;
        let model = eq_client_core::races::model(player.race, player.gender);
        let character = model.and_then(|model| match source.character(zone_name, model) {
            Ok(asset) => Some(asset),
            Err(error) => {
                warn!("Character model: {error}");
                None
            }
        });
        let native_head = if eq_client_movement::water_read(client) && character.is_some() {
            crate::breath::head::Basis::load(directory, player, model)
        } else {
            None
        };
        let luclin = match generation {
            eq_client_core::player_models::Generation::Classic => None,
            eq_client_core::player_models::Generation::Luclin => model.and_then(|model| {
                source
                    .luclin(model, (player.race, player.gender))
                    .inspect_err(|error| {
                        if first_miss(model) {
                            warn!(
                                "Luclin model {model} unavailable, drawing the classic one: {error}"
                            );
                        }
                    })
                    .ok()
            }),
        };
        let (character, height) = own_model(character, luclin);
        let native_body = character.as_ref().and_then(|asset| {
            crate::body_model::load(
                directory,
                asset.collision_definition(),
                model,
                eq_client_movement::body_model::Identity {
                    session,
                    class: player.class?,
                    form: (player.race, player.gender, player.size),
                },
                client,
            )
        });
        // Only the complete dry movement query consumes these new model
        // dimensions. Keep the shared visual/swimming/carrier body unchanged.
        let feet_offset = eq_client_core::z_offset(player.race, player.size);
        // Lets a logged session be replayed offline with the same feet height.
        debug!(
            "Admission feet offset {feet_offset} for size {} and model height {height}",
            player.size
        );
        Ok(Self {
            zone,
            character,
            placed: placement(player.position),
            body: PlayerBody {
                feet_offset,
                height,
                size: eq_client_core::size_or_default(player.race, player.size),
            },
            native_head,
            native_body,
            scale: crate::drawn::Drawn::by(client, flag, (player.race, player.gender, player.size))
                .scale,
            zone_scale: eq_client_assets::scale::ZoneScale {
                classic_reduced: flag.is_some_and(|flag| flag != 0),
            },
        })
    }

    /// A listed character's zone at character select, with the character's
    /// model standing in it once [`PreparedEntry::stand`] places it, or why
    /// it cannot be shown.
    ///
    /// # Errors
    ///
    /// Says why the zone or the model could not be loaded.
    pub fn preview(
        zone_name: &str,
        (race, gender): (u32, u8),
        source: SceneSource<'_>,
    ) -> Result<Self, String> {
        let zone = source.zone(zone_name, warmup::Use::Preview)?;
        let character = eq_client_core::races::model(race, u32::from(gender))
            .ok_or_else(|| format!("No model for race {race}"))
            .and_then(|model| {
                source
                    .character(zone_name, model)
                    .map_err(|error| format!("Character model: {error}"))
            })?;
        let height = character.installed_height();
        Ok(Self {
            zone,
            character: Some(character),
            placed: Transform::IDENTITY,
            body: PlayerBody {
                // The racial default size, as no list gives one.
                feet_offset: eq_client_core::z_offset(race, 0.0),
                height,
                size: eq_client_core::size_or_default(race, 0.0),
            },
            native_head: None,
            native_body: None,
            // The preview stands the model at its mesh's own size.
            scale: 1.0,
            zone_scale: eq_client_assets::scale::ZoneScale::default(),
        })
    }

    /// Builds the drawn scene and the collision and terrain indices alongside
    /// archive decoding. The scene's assets go into `staged`, which the frame
    /// thread installs as it shows the entry.
    #[must_use]
    pub fn prepare(self, preparing: Preparing, mut staged: Staged) -> PreparedEntry {
        // Only the background entry loader retains indices between visits.
        // Match final faces, including placements, after layout selection.
        static INDICES: std::sync::LazyLock<eq_client_core::movement::TerrainCache> =
            std::sync::LazyLock::new(eq_client_core::movement::TerrainCache::default);
        let Preparing {
            navmesh,
            titanium_swimming,
            terrain_only,
        } = preparing;
        let triangles = collision_triangles(&self.zone);
        let bare = if triangles.len() > self.zone.collision.len() {
            INDICES
                .bare(&self.zone.collision)
                .map(BareTerrain)
                .inspect_err(|error| warn!("Could not index zone terrain: {error}"))
                .ok()
        } else {
            None
        };
        let index = INDICES.world(&triangles);
        let navmesh = navmesh.then_some(triangles);
        let swim_origin = titanium_swimming.then_some(self.body.feet_offset);
        let collision = Collision(attach_zone(&self.zone, index, swim_origin));
        let terrain = TerrainSurface::from_primitives(&self.zone.primitives);
        let cover = crate::weather::Cover(
            INDICES
                .world(&crate::weather::Cover::triangles(&self.zone))
                .ok(),
        );
        let bounds = self.zone.bounds();
        log_left_out(&self.zone);
        let zone_name = self.zone.short_name.clone();
        let layout = self.zone.layout;
        let regions = self.zone.regions.clone();
        let scene = StaticScene::build(
            self.zone,
            terrain_only,
            &mut staged.images,
            &mut staged.meshes,
            &mut staged.materials,
        );
        let character = self
            .character
            .and_then(|asset| crate::character::prepare(asset, &mut staged));
        PreparedEntry {
            zone_name,
            layout,
            regions,
            bounds,
            scene,
            character,
            staged,
            placed: self.placed,
            body: self.body,
            native_head: self.native_head,
            native_body: self.native_body,
            scale: self.scale,
            zone_scale: self.zone_scale,
            collision,
            bare,
            terrain,
            cover,
            navmesh,
        }
    }
}

/// Logs what a zone's files hold that its scene leaves out or draws plain,
/// and the zone lines that lead nowhere.
fn log_left_out(zone: &eq_client_assets::ZoneAsset) {
    if zone.objects_unplaced > 0 || zone.object_skins_skipped > 0 {
        info!(
            "Zone {}: {} object placements name no model its object archive draws; {} object skins left out",
            zone.short_name, zone.objects_unplaced, zone.object_skins_skipped
        );
    }
    if zone.object_lights_skipped > 0 {
        info!(
            "Zone {}: {} object placement colour tracks left out: not one colour per vertex of a one-mesh model",
            zone.short_name, zone.object_lights_skipped
        );
    }
    for tag in zone.regions.dead_zone_lines() {
        warn!(
            "Zone {}: the zone line {tag:?} names no zone, so crossing it does nothing",
            zone.short_name
        );
    }
    for material in &zone.pictureless {
        warn!(
            "Zone {}: no picture for material {material}",
            zone.short_name
        );
    }
}

/// Whether this is the first time this run the player's Luclin model `model`
/// could not be read, so it is said once however many zones it is missed in.
/// Other spawns' misses are kept by the renderer's `NearbyEntities`.
fn first_miss(model: &'static str) -> bool {
    static MISSED: std::sync::Mutex<std::collections::BTreeSet<&str>> =
        std::sync::Mutex::new(std::collections::BTreeSet::new());
    eq_client_core::locks::lock(&MISSED).insert(model)
}

/// The model the player is drawn with, and the height their body collides
/// by: the Luclin model where one was read, else the classic one; the height
/// is always the classic model's, so the look changes nothing the player
/// moves, swims or reaches by (6.554).
fn own_model(
    classic: Option<CharacterAsset>,
    luclin: Option<CharacterAsset>,
) -> (Option<CharacterAsset>, f32) {
    let height = classic
        .as_ref()
        .map_or(6.0, CharacterAsset::installed_height);
    (luclin.or(classic), height)
}

/// Where a server position puts the player's root, facing its heading.
#[must_use]
pub fn placement(position: eq_client_core::WorldPosition) -> Transform {
    Transform::from_translation(Vec3::from_array(render_position(position))).with_rotation(
        Quat::from_rotation_y(eq_client_core::render_heading(position.heading)),
    )
}

fn selection_placement(
    position: eq_client_core::WorldPosition,
    bounds: Option<([f32; 3], [f32; 3])>,
    feet_offset: f32,
) -> Option<Transform> {
    let (min, max) = bounds?;
    let origin = Vec3::from_array(render_position(position));
    let margin = Vec3::splat(32.0);
    (origin.cmpge(Vec3::from_array(min) - margin).all()
        && origin.cmple(Vec3::from_array(max) + margin).all()
        && position.heading.is_finite())
    .then(|| {
        let mut placed = placement(position);
        placed.translation.y += feet_offset;
        placed
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_failed_pack_read_retries_the_same_asset_from_the_installation() {
        use eq_client_assets::LoadError;
        let packs = ["one".to_owned(), "two".to_owned()];
        let mut attempts = Vec::new();
        let result = read_textures(&packs, |ids| {
            attempts.push(ids.to_vec());
            if ids.is_empty() {
                Ok(42)
            } else {
                Err(LoadError::GraphicsPack(std::io::Error::other(
                    "broken image",
                )))
            }
        });
        assert_eq!(attempts, [packs.to_vec(), vec![]]);
        assert_eq!(result.unwrap(), 42);
        for selected in [&packs[..], &[]] {
            let mut calls = 0;
            let result = read_textures(selected, |ids| {
                calls += 1;
                assert_eq!(ids, selected);
                Err::<(), _>(LoadError::MissingWorld("absent".into()))
            });
            assert!(matches!(result, Err(LoadError::MissingWorld(_))));
            assert_eq!(calls, 1);
        }
    }

    #[test]
    fn select_preview_keeps_the_actual_height_and_checks_updated_zone_bounds() {
        let position = eq_client_core::WorldPosition {
            x: 10.0,
            y: -20.0,
            z: 18.0,
            heading: 192.0,
        };
        let bounds = Some(([-128.0; 3], [128.0; 3]));
        let placed = selection_placement(position, bounds, 3.0).unwrap();
        assert_eq!(placed.rotation, placement(position).rotation);
        assert_eq!(
            placed.translation.y, 21.0,
            "keep a point between floors or afloat"
        );
        assert!(selection_placement(position, None, 3.0).is_none());
        // This installation no longer has geometry near the recorded point.
        assert!(selection_placement(position, Some(([500.0; 3], [600.0; 3])), 3.0).is_none());
        for bad in [f32::NAN, f32::INFINITY, 10_000.0] {
            assert!(
                selection_placement(
                    eq_client_core::WorldPosition { x: bad, ..position },
                    bounds,
                    3.0
                )
                .is_none()
            );
        }
    }

    #[test]
    fn a_missing_luclin_model_of_the_players_is_said_once_a_run() {
        assert!(first_miss("TSTLUCLINA"));
        assert!(!first_miss("TSTLUCLINA"));
        assert!(first_miss("TSTLUCLINB"));
    }

    #[test]
    fn the_players_luclin_model_is_drawn_but_the_body_keeps_the_classic_height() {
        let classic = CharacterAsset::testing();
        let mut luclin = CharacterAsset::testing();
        for point in &mut luclin.primitives[0].positions {
            point[1] *= 3.0;
        }
        luclin.set_luclin(true);
        assert_ne!(luclin.height().to_bits(), classic.height().to_bits());
        let height = classic.height();
        let (drawn, collides) = own_model(Some(classic.clone()), Some(luclin));
        assert!(drawn.unwrap().luclin());
        assert_eq!(collides.to_bits(), height.to_bits());
        // Without a Luclin model, the classic one, as before.
        let (drawn, collides) = own_model(Some(classic), None);
        assert!(!drawn.unwrap().luclin());
        assert_eq!(collides.to_bits(), height.to_bits());
        // Without a classic one, the default height whatever is drawn.
        let (drawn, collides) = own_model(None, Some(CharacterAsset::testing()));
        assert!(drawn.is_some());
        assert_eq!(collides.to_bits(), 6.0_f32.to_bits());
    }
}
