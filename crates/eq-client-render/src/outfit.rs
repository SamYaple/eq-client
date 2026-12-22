//! Dresses characters in their worn gear: each body part draws with the
//! material `eq_client_core::outfit` names for the gear, tinted, loaded from the
//! model's archive once and kept in the base look where the model lacks it,
//! and only the body and head the gear calls for are drawn.
use crate::asset_loads::{Asset, Loads};
use bevy::prelude::*;
use eq_client_assets::characters::{CharacterAsset, Piece};
use eq_client_core::outfit::{self, Appearance, Shape};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

#[cfg(test)]
#[path = "outfit/wear_tests.rs"]
mod wear_tests;

/// A dye belongs to the resolved material. Reloading the same archive
/// can supply a different image for the same material name.
type Look = (AssetId<StandardMaterial>, [u8; 3]);

/// Texture identity excludes tint so all colors share one decoded image.
type Texture = (PathBuf, String);

/// Admission-owned dressed materials and their asynchronous texture requests.
#[derive(Resource, Default)]
pub(super) struct Wardrobe {
    materials: HashMap<Look, Handle<StandardMaterial>>,
    textures: HashMap<Texture, Option<Handle<StandardMaterial>>>,
    loads: Loads<
        Texture,
        (
            super::gpu_assets::BuiltTextures,
            eq_client_assets::MaterialMode,
        ),
    >,
}

impl Wardrobe {
    /// Releases cached ownership and obsolete reads; active entities retain handles.
    pub(super) fn clear(&mut self) {
        self.materials.clear();
        self.textures.clear();
        self.loads.clear();
    }

    /// Requests a worn texture without reading an archive on the frame thread.
    fn material(
        &mut self,
        asset: &Arc<CharacterAsset>,
        (base_name, helm): (&str, bool),
        base: &Handle<StandardMaterial>,
        look: &Appearance,
        materials: &mut Assets<StandardMaterial>,
    ) -> Asset<Handle<StandardMaterial>> {
        let base_name = base_name.to_ascii_uppercase();
        let selected = outfit::material(&base_name, helm, look, |name| asset.has_material(name));
        let (name, original) = if selected == base_name {
            (base_name, base.clone())
        } else {
            let texture_key = (asset.source().to_owned(), selected.clone());
            match self.textures.get(&texture_key) {
                Some(Some(material)) => (selected, material.clone()),
                Some(None) => (base_name, base.clone()),
                None => {
                    let asset = Arc::clone(asset);
                    self.loads.request(texture_key, move || {
                        asset
                            .outfit_texture(&selected, |error| {
                                warn!("Using installed armor texture {selected}: {error}");
                            })
                            .inspect_err(|error| {
                                warn!("Armor texture {selected} unavailable: {error}");
                            })
                            .ok()
                            .flatten()
                            .map(|(texture, mode)| {
                                (
                                    super::gpu_assets::BuiltTextures::of(
                                        vec![texture],
                                        "outfit texture",
                                    ),
                                    mode,
                                )
                            })
                    });
                    return Asset::Pending;
                }
            }
        };
        // A helmet texture may replace a face surface. If the read failed,
        // tint the fallback according to its own material name.
        // The classic material palette treats zero RGB as white even when
        // the wear record marks the tint as used. Keep the received value.
        let Some(tint) = outfit::tint(&name, helm, look).filter(|rgb| *rgb != [0; 3]) else {
            return Asset::Ready(original);
        };
        let key = (original.id(), tint);
        if let Some(handle) = self.materials.get(&key) {
            return Asset::Ready(handle.clone());
        }
        let handle = tinted(&original, tint, materials);
        self.materials.insert(key, handle.clone());
        Asset::Ready(handle)
    }
}

/// A tint changes the material only; its image handles remain shared.
fn tinted(
    base: &Handle<StandardMaterial>,
    [red, green, blue]: [u8; 3],
    materials: &mut Assets<StandardMaterial>,
) -> Handle<StandardMaterial> {
    let Some(mut material) = materials.get(base).cloned() else {
        return base.clone();
    };
    material.base_color = Color::srgb_u8(red, green, blue).with_alpha(material.base_color.alpha());
    materials.add(material)
}

/// Installs at most one decoded armor texture per frame; each tint reuses it.
pub(super) fn poll_materials(
    mut wardrobe: ResMut<Wardrobe>,
    mut images: ResMut<Assets<Image>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    if let Some((key, texture)) = wardrobe.loads.poll() {
        let material = texture.map(|(textures, mode)| {
            let images = textures.store(&mut *images);
            super::create_material(mode, images.first(), &mut *materials, true)
        });
        wardrobe.textures.insert(key, material);
    }
}

/// Whether a piece of a model is drawn in this shape.
pub(super) fn shows(piece: Piece, shape: Shape) -> bool {
    match piece {
        Piece::Body(body) => body == shape.body,
        Piece::Head(head) => head == shape.head,
        Piece::Fixed => true,
    }
}

/// The body and head a model draws with for an appearance; `helm` says
/// whether its helm shows.
fn shape_of(asset: &CharacterAsset, race: u32, look: &Appearance, helm: bool) -> Shape {
    outfit::shape(
        race,
        look,
        helm,
        |body| asset.pieces.contains(&Piece::Body(body)),
        |head| asset.pieces.contains(&Piece::Head(head)),
    )
}

/// Tells each admission whether the player's model is one of the newer
/// (Luclin) ones, and again when that changes: the original client tells
/// other players of armor from the neck down only with those.
pub(super) fn tell_model(
    online: Res<super::online::OnlineState>,
    outbox: ResMut<crate::outbox::Outbox>,
    player: Query<&super::character::AnimatedCharacter, With<crate::Player>>,
    mut told: Local<eq_client_state::told::Told<bool>>,
) {
    let world = online.world();
    let (Some(stamp), Ok(player)) = (outbox.peek(world), player.single()) else {
        return;
    };
    if !world.can(eq_client_core::Capability::TellingGear) {
        return;
    }
    let on = player.asset.luclin();
    told.tell(stamp.session_id, &on, || {
        outbox.tell(
            world,
            eq_client_core::ClientCommand::Setting(
                stamp.on(eq_client_core::settings::SettingCommand::TellArmor { on }),
            ),
        )
    });
}

type Characters<'w, 's> = Query<
    'w,
    's,
    (
        &'static mut super::character::AnimatedCharacter,
        Option<&'static super::entities::RemoteEntity>,
        Option<&'static super::select_preview::Look>,
    ),
    (
        Without<super::creation_preview::Figure>,
        // A distant mask uses the base model and must never borrow the player's outfit.
        Without<crate::entities::outline::Distant>,
    ),
>;

/// Redraws a character's parts and held items whenever its gear changes:
/// other spawns from their spawn record and wear changes, a character
/// shown at character select from its list's look, the player and the
/// paperdoll figure from the player's.
pub(super) fn dress(
    mut commands: Commands,
    online: Res<super::online::OnlineState>,
    (settings, options): (
        Res<super::ViewerSettings>,
        Res<super::options::OptionsState>,
    ),
    (mut wardrobe, mut library): (ResMut<Wardrobe>, ResMut<super::item_models::ItemLibrary>),
    mut characters: Characters<'_, '_>,
    mut parts: Query<(&mut MeshMaterial3d<StandardMaterial>, &mut Visibility)>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let generation = wardrobe.loads.generation();
    for (mut character, remote, listed) in &mut characters {
        let ((race, look), flag) = worn(listed, remote, online.world(), options.options.show_helm);
        let helm = shown_helm(remote.is_some(), character.dressed.as_ref(), &look, flag);
        if character.dressed_generation == generation && character.dressed == Some((look, helm)) {
            continue;
        }
        let directory = settings.0.eq_directory.as_deref();
        let mut ready = hold(&mut commands, &mut character, &look, |name| {
            library.shape(name, directory)
        });
        if character.asset.luclin() {
            // A Luclin model keeps its base look: its worn armour, tints and
            // helms are named by rules not yet probed (Luclin slice L3), so
            // only its held items change (6.554).
            finish_look(&mut character, (look, helm), generation, ready);
            continue;
        }
        let shape = shape_of(&character.asset, race, &look, helm);
        let character = &mut *character;
        for part in &character.parts {
            let piece = character
                .asset
                .pieces
                .get(part.index)
                .copied()
                .unwrap_or(Piece::Fixed);
            let shown = shows(piece, shape);
            if let Some(slot) = character.shown.get_mut(part.index) {
                *slot = shown;
            }
            let helm = matches!(piece, Piece::Head(head) if head > 0);
            let handle = match character
                .asset
                .materials
                .get(part.index)
                .and_then(Option::as_ref)
            {
                Some(base_name) => wardrobe.material(
                    &character.asset,
                    (base_name, helm),
                    &part.base,
                    &look,
                    &mut materials,
                ),
                None => Asset::Ready(part.base.clone()),
            };
            let handle = match handle {
                Asset::Ready(handle) => Some(handle),
                Asset::Pending => {
                    ready = false;
                    None
                }
                Asset::Missing => Some(part.base.clone()),
            };
            if let Ok((mut material, mut visibility)) = parts.get_mut(part.entity) {
                if let Some(handle) = handle {
                    material.0 = handle;
                }
                *visibility = if shown {
                    Visibility::Inherited
                } else {
                    Visibility::Hidden
                };
            }
        }
        finish_look(character, (look, helm), generation, ready);
    }
}

fn finish_look(
    character: &mut super::character::AnimatedCharacter,
    look: (Appearance, bool),
    generation: u64,
    ready: bool,
) {
    if ready {
        character.dressed = Some(look);
        character.dressed_generation = generation;
    } else if character.dressed != Some(look) {
        character.dressed = None;
    }
    // While the same gear loads again, the old generation keeps us polling.
    // Its drawn helm must still inform shown_helm until a real head change.
}

/// Whether the helm shows, given the flag [`worn`] gives and what was last
/// drawn. Another spawn's kind 43 only sets its flag; the program doesn't
/// rebuild the model for it (read R49-13 a). The flag shows at that spawn's
/// next head build, which a head wear change makes (inferred), so until then
/// its helm stays as drawn. The player's own follows the option at once.
fn shown_helm(
    remote: bool,
    drawn: Option<&(Appearance, bool)>,
    look: &Appearance,
    flag: bool,
) -> bool {
    let head = outfit::TextureSlot::Head.index();
    match drawn {
        Some((drawn, helm))
            if remote
                && drawn.materials[head] == look.materials[head]
                && drawn.tints[head] == look.tints[head] =>
        {
            *helm
        }
        _ => flag,
    }
}

/// What a character wears, by race and appearance, and whether its helm
/// shows: a character shown at select wears its list's look, other spawns
/// their spawn record's, and the player (and the paperdoll copy) the
/// player's. Every other spawn's helm follows its own show-helm flag, as
/// the Titanium program draws it (read R49-13, checklist 6.513): the flag
/// comes from the spawn record (byte 139) and appearance kind 43, and the
/// head slot's model is nothing while it is off, with no player, NPC or
/// corpse distinction. `EQEmu` sends a player's own option and, for an NPC,
/// whether its helm texture is set. The flag counts only where the session
/// offers Show My Helm (`Capability::ShowingHelm`): elsewhere a record's
/// flag is unchecked (P99) or never said anything (`EQMac`, whose records
/// always say shown and where TAKP hides a helm as head material 0, and
/// `RoF2`), and every helm shows as before. A listed character shows its
/// helm, as its list says nothing of it; the player's own follows the Show
/// My Helm option at once. When a changed flag shows is [`dress`]'s.
fn worn(
    listed: Option<&super::select_preview::Look>,
    remote: Option<&super::entities::RemoteEntity>,
    world: &eq_client_core::world::ClientWorld,
    show_helm: bool,
) -> ((u32, Appearance), bool) {
    let (look, helm) = match (listed, remote) {
        (Some(listed), _) => (Some((listed.race, listed.appearance)), true),
        (None, Some(remote)) => {
            let spawn = world.spawn(remote.id).map(|spawn| &spawn.state);
            let flagged = world.can(eq_client_core::Capability::ShowingHelm);
            let helm = spawn.is_none_or(|spawn| !flagged || spawn.appearance.show_helm);
            (spawn.map(|spawn| (spawn.race, spawn.appearance)), helm)
        }
        (None, None) => (
            world.player().map(|player| {
                let race = world.player_form().map_or(player.race, |form| form.0);
                (race, player.appearance)
            }),
            show_helm,
        ),
    };
    (look.unwrap_or_default(), helm)
}

/// Puts the items this appearance holds in the character's hands, replacing
/// what it held before: the primary in the right hand, the secondary in the
/// left hand or, for a shield, on the shield point.
fn hold(
    commands: &mut Commands,
    character: &mut super::character::AnimatedCharacter,
    look: &Appearance,
    mut shape: impl FnMut(&str) -> Asset<Arc<super::item_models::Shape>>,
) -> bool {
    use eq_client_assets::characters::Attachment;
    use eq_client_core::outfit::TextureSlot;
    let mut ready = true;
    for (hand, slot) in [TextureSlot::Primary, TextureSlot::Secondary]
        .into_iter()
        .enumerate()
    {
        let number = look.material(slot);
        if character.held[hand].as_ref().map_or(0, |held| held.number) == number {
            continue;
        }
        let name = outfit::held_model(look, slot);
        let model = name.as_deref().map_or(Asset::Missing, &mut shape);
        if matches!(model, Asset::Pending) {
            ready = false;
            continue;
        }
        if let Some(held) = character.held[hand].take() {
            commands.entity(held.entity).despawn();
        }
        let (Some(name), Asset::Ready(model)) = (name, model) else {
            continue;
        };
        let point = if slot == TextureSlot::Primary {
            Attachment::RightHand
        } else if outfit::on_shield_point(number, model.flat) {
            Attachment::Shield
        } else {
            Attachment::LeftHand
        };
        // Held items show only at a point the skeleton has; animation keeps
        // them there.
        let (placed, shown) = character.attachments[point.index()]
            .map_or((Transform::IDENTITY, Visibility::Hidden), |point| {
                (Transform::from_matrix(point), Visibility::Inherited)
            });
        let layers = character.layers.clone();
        let mut held = commands.spawn((super::character::HeldItem, placed, shown, layers.clone()));
        populate_held(&mut held, &name, &model, &layers);
        let entity = held.id();
        commands.entity(character.model).add_child(entity);
        character.held[hand] = Some(super::character::Held {
            number,
            entity,
            point,
        });
    }
    ready
}

fn populate_held(
    held: &mut EntityCommands<'_>,
    name: &str,
    model: &super::item_models::Shape,
    layers: &bevy::camera::visibility::RenderLayers,
) {
    use crate::spell_effects::actor::{ItemJoint, Mounted};
    use bevy::mesh::skinning::SkinnedMesh;

    let mut joints = Vec::new();
    held.with_children(|parent| {
        if let Some(rig) = &model.rig {
            joints.extend(rig.asset.joints("", 0.0, false).into_iter().map(|matrix| {
                parent
                    .spawn((ItemJoint, Transform::from_matrix(matrix)))
                    .id()
            }));
        }
        for surface in model.surfaces(name) {
            let mut child = parent.spawn((surface, layers.clone()));
            if let Some(rig) = &model.rig {
                child.insert(SkinnedMesh {
                    inverse_bindposes: rig.inverse_bindposes.clone(),
                    joints: joints.clone(),
                });
            }
        }
    });
    if !model.actor_emitters.is_empty() || model.rig.is_some() {
        let rig = model.rig.as_ref().map(|shape| (Arc::clone(shape), joints));
        held.insert(Mounted::on_item(Arc::clone(&model.actor_emitters), rig));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tint_variants_share_an_image_and_keep_the_base_material_unchanged() {
        let mut images = Assets::<Image>::default();
        let image = images.add(super::super::create_image(1, 1, vec![255; 4]));
        let mut materials = Assets::<StandardMaterial>::default();
        let base = materials.add(StandardMaterial {
            base_color_texture: Some(image.clone()),
            base_color: Color::WHITE.with_alpha(0.5),
            ..default()
        });
        let red = tinted(&base, [255, 0, 0], &mut materials);
        let blue = tinted(&base, [0, 0, 255], &mut materials);
        assert_ne!(red, blue);
        for handle in [&base, &red, &blue] {
            let material = materials.get(handle).unwrap();
            assert_eq!(material.base_color_texture.as_ref(), Some(&image));
            assert_eq!(material.base_color.alpha(), 0.5);
        }
        assert_eq!(
            materials.get(&base).unwrap().base_color,
            Color::WHITE.with_alpha(0.5)
        );
        assert_eq!(images.len(), 1);
    }

    #[test]
    fn a_reloaded_chest_keeps_its_own_texture_under_the_same_dye() {
        let asset = Arc::new(CharacterAsset::testing());
        let mut wardrobe = Wardrobe::default();
        let mut materials = Assets::<StandardMaterial>::default();
        let mut images = Assets::<Image>::default();
        let mut look = Appearance::default();
        look.tints[outfit::TextureSlot::Chest.index()] = Some([12, 35, 180]);

        // Two prepared looks for the same archive and material can coexist
        // while a replacement is staged. They share the dye, not the pixels.
        let bases = [48, 192].map(|red| {
            let image = images.add(super::super::create_image(1, 1, vec![red, 0, 0, 255]));
            materials.add(StandardMaterial {
                base_color_texture: Some(image),
                ..default()
            })
        });
        for index in [0, 1, 0, 1] {
            let base = &bases[index];
            let Asset::Ready(dyed) = wardrobe.material(
                &asset,
                ("TSTCH0101_MDF", false),
                base,
                &look,
                &mut materials,
            ) else {
                panic!("the chest already has its base material");
            };
            let drawn = materials.get(&dyed).unwrap();
            assert_eq!(drawn.base_color, Color::srgb_u8(12, 35, 180));
            assert_eq!(
                drawn.base_color_texture,
                materials.get(base).unwrap().base_color_texture,
                "prepared look {index} must retain its image"
            );
        }
        assert_eq!(materials.len(), 4, "one tinted material per prepared base");
        assert_eq!(images.len(), 2);
    }

    #[test]
    fn zero_rgb_wear_restores_the_armor_texture_but_near_black_still_dyes_it() {
        let mut wardrobe = Wardrobe::default();
        let mut materials = Assets::<StandardMaterial>::default();
        let mut images = Assets::<Image>::default();
        let image = images.add(super::super::create_image(1, 1, vec![89, 67, 45, 255]));
        let base = materials.add(StandardMaterial {
            base_color_texture: Some(image.clone()),
            base_color: Color::WHITE.with_alpha(0.5),
            ..default()
        });
        let asset = Arc::new(CharacterAsset::testing());
        let mut look = Appearance::default();
        let chest = outfit::TextureSlot::Chest;
        let slot = u8::try_from(chest.index()).unwrap();
        for red in [1, 0, 1, 0] {
            let change = eq_network_game::appearance::titanium_wear_change(&[
                7, 0, 1, 0, 0, 0, red, 255, slot,
            ])
            .unwrap();
            look.apply(&change);
            assert_eq!(look.tint(chest), Some([red, 0, 0]));
            let Asset::Ready(handle) = wardrobe.material(
                &asset,
                ("TSTCH0101_MDF", false),
                &base,
                &look,
                &mut materials,
            ) else {
                panic!("the chest already has its material");
            };
            let drawn = materials.get(&handle).unwrap();
            assert_eq!(drawn.base_color_texture.as_ref(), Some(&image));
            assert_eq!(drawn.base_color.alpha(), 0.5);
            if red == 0 {
                assert_eq!(handle, base);
                assert_eq!(drawn.base_color, Color::WHITE.with_alpha(0.5));
            } else {
                assert_ne!(handle, base);
                assert_eq!(drawn.base_color, Color::srgb_u8(1, 0, 0).with_alpha(0.5));
            }
        }
        assert_eq!(materials.len(), 2);
        assert_eq!(images.len(), 1);
    }

    #[test]
    fn wardrobe_dyes_a_resolved_helmet_and_keeps_a_fallback_face_untinted() {
        let asset = Arc::new(CharacterAsset::testing());
        let mut wardrobe = Wardrobe::default();
        let mut materials = Assets::<StandardMaterial>::default();
        let face = materials.add(StandardMaterial::default());
        let helmet = materials.add(StandardMaterial::default());
        let key = (asset.source().to_owned(), "TSTHE0301_MDF".to_owned());
        wardrobe.textures.insert(key.clone(), Some(helmet.clone()));
        let mut look = Appearance::default();
        let head = outfit::TextureSlot::Head.index();
        look.materials[head] = 3;
        look.tints[head] = Some([12, 35, 180]);

        let part = ("TSTHE0001_MDF", true);
        let Asset::Ready(dyed) = wardrobe.material(&asset, part, &face, &look, &mut materials)
        else {
            panic!("helmet texture already loaded");
        };
        assert_ne!(dyed, helmet);
        assert_ne!(dyed, face);
        assert_eq!(
            materials.get(&dyed).unwrap().base_color,
            Color::srgb_u8(12, 35, 180)
        );

        wardrobe.textures.insert(key, None);
        let Asset::Ready(fallback) = wardrobe.material(&asset, part, &face, &look, &mut materials)
        else {
            panic!("missing helmet texture already resolved");
        };
        assert_eq!(fallback, face);
        assert_eq!(materials.get(&face).unwrap().base_color, Color::WHITE);
    }

    #[test]
    fn pending_held_item_keeps_the_old_visual_until_its_replacement_arrives() {
        use crate::character::{AnimatedCharacter, Held, testing};
        use bevy::ecs::system::RunSystemOnce;
        let mut world = World::new();
        testing::stores(&mut world);
        let prepared = testing::prepared(&mut world);
        let root = testing::drawn(&mut world, &prepared);
        let previous = world.spawn_empty().id();
        world.get_mut::<AnimatedCharacter>(root).unwrap().held[0] = Some(Held {
            entity: previous,
            number: 9,
            point: eq_client_assets::characters::Attachment::RightHand,
        });
        let mut look = Appearance::default();
        look.materials[outfit::TextureSlot::Primary.index()] = 10;
        let ready = world
            .run_system_once(
                move |mut commands: Commands, mut query: Query<&mut AnimatedCharacter>| {
                    hold(
                        &mut commands,
                        &mut query.get_mut(root).unwrap(),
                        &look,
                        |_| Asset::Pending,
                    )
                },
            )
            .unwrap();
        assert!(!ready);
        assert!(world.get_entity(previous).is_ok());
        assert_eq!(
            world.get::<AnimatedCharacter>(root).unwrap().held[0]
                .as_ref()
                .unwrap()
                .number,
            9
        );
        let ready = world
            .run_system_once(
                move |mut commands: Commands, mut query: Query<&mut AnimatedCharacter>| {
                    hold(
                        &mut commands,
                        &mut query.get_mut(root).unwrap(),
                        &look,
                        |name| {
                            assert_eq!(name, "IT10");
                            Asset::Ready(Arc::new(crate::item_models::Shape {
                                primitives: Vec::new(),
                                bounds: None,
                                flat: false,
                                actor_emitters: std::sync::Arc::default(),
                                rig: None,
                            }))
                        },
                    )
                },
            )
            .unwrap();
        assert!(ready);
        assert!(world.get_entity(previous).is_err());
        assert_eq!(
            world.get::<AnimatedCharacter>(root).unwrap().held[0]
                .as_ref()
                .unwrap()
                .number,
            10
        );
    }

    #[test]
    fn another_spawns_helm_follows_its_flag_only_where_the_session_offers_it() {
        use crate::online::{OnlineState, testing};
        use eq_client_core::{Capability, SpawnKind, WorldEvent};
        let spawn = |spawn_id, kind, show_helm| eq_client_core::SpawnState {
            body_type: None,
            class: None,
            spawn_id,
            name: format!("Synthetic{spawn_id}"),
            kind,
            race: 1,
            gender: 0,
            position: default(),
            velocity: [0.0; 3],
            forward: 0.0,
            walk_speed: 0.0,
            run_speed: 0.0,
            size: 6.0,
            invisible: false,
            appearance: Appearance {
                show_helm,
                ..Appearance::default()
            },
            level: 0,
            listing: eq_client_core::listing::Listing::default(),
            name_parts: eq_client_core::names::NameParts::default(),
            pet_owner: None,
            hp_percent: None,
            posture: None,
        };
        let admitted = |capabilities| {
            let mut online = OnlineState::new(true);
            testing::news(
                &mut online,
                [WorldEvent::Entered {
                    capabilities,
                    choices: Vec::new(),
                    session_id: 1,
                    zone: "qeytoqrg".into(),
                    player: Box::new(testing::player(7)),
                    far_clip: None,
                    server: eq_client_core::server_rules::Server::EqEmu,
                    zone_id: 0,
                }],
            );
            testing::connect(&mut online, true);
            for (id, kind) in [
                (2, SpawnKind::Player),
                (3, SpawnKind::Npc),
                (4, SpawnKind::PlayerCorpse),
                (5, SpawnKind::NpcCorpse),
            ] {
                testing::spawn_entry(&mut online, id, spawn(id, kind, false));
            }
            testing::spawn_entry(&mut online, 6, spawn(6, SpawnKind::Player, true));
            online
        };
        let helm = |online: &OnlineState, id| {
            worn(
                None,
                Some(&super::super::entities::RemoteEntity::new(id, None, 6.0)),
                online.world(),
                false,
            )
            .1
        };
        // Where the session offers Show My Helm, every spawn's flag counts,
        // with no player, NPC or corpse distinction (read R49-13 b).
        let mut online = admitted(vec![Capability::ShowingHelm]);
        for id in [2, 3, 4, 5] {
            assert!(!helm(&online, id), "{id}");
        }
        assert!(helm(&online, 6));
        // A kind 43 change for another player changes the flag at once; when
        // it shows is `shown_helm`'s.
        let before = worn(
            None,
            Some(&super::super::entities::RemoteEntity::new(2, None, 6.0)),
            online.world(),
            false,
        );
        testing::news(
            &mut online,
            [WorldEvent::Appearance {
                spawn_id: 2,
                change: eq_network_game::appearance::AppearanceChange::ShowHelm(true),
            }],
        );
        let after = worn(
            None,
            Some(&super::super::entities::RemoteEntity::new(2, None, 6.0)),
            online.world(),
            false,
        );
        assert_ne!(before, after);
        assert!(after.1);
        // Elsewhere (P99 unchecked; EQMac and RoF2 records that never say),
        // every helm shows as before, a record's default included.
        let online = admitted(Vec::new());
        for id in 2..=6 {
            assert!(helm(&online, id), "{id}");
        }
    }

    #[test]
    fn another_spawns_changed_flag_waits_for_its_next_head_build() {
        let look = Appearance::default();
        let drawn = (look, true);
        // Before anything is drawn, the flag decides.
        assert!(!shown_helm(true, None, &look, false));
        // A kind 43 alone doesn't redraw another spawn's helm.
        assert!(shown_helm(true, Some(&drawn), &look, false));
        // Its next head wear change does: a new material or tint.
        let mut helmed = look;
        helmed.materials[outfit::TextureSlot::Head.index()] = 3;
        assert!(!shown_helm(true, Some(&drawn), &helmed, false));
        let mut tinted = look;
        tinted.tints[outfit::TextureSlot::Head.index()] = Some([1, 2, 3]);
        assert!(!shown_helm(true, Some(&drawn), &tinted, false));
        // Another slot's change leaves the head as drawn.
        let mut chest = look;
        chest.materials[outfit::TextureSlot::Chest.index()] = 3;
        assert!(shown_helm(true, Some(&drawn), &chest, false));
        // The player's own follows the option at once.
        assert!(!shown_helm(false, Some(&drawn), &look, false));
    }

    #[test]
    fn a_character_shown_at_select_wears_its_lists_look_with_its_helm() {
        let world = eq_client_core::world::ClientWorld::default();
        let mut appearance = Appearance::default();
        appearance.materials[1] = 3;
        let listed = super::super::select_preview::Look {
            race: 8,
            appearance,
        };
        assert_eq!(
            worn(Some(&listed), None, &world, false),
            ((8, appearance), true)
        );
        // The player's own model, with no player yet, wears nothing and
        // follows Show My Helm.
        assert_eq!(
            worn(None, None, &world, false),
            ((0, Appearance::default()), false)
        );
    }
}
