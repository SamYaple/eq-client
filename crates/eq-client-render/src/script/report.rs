//! State a script logs for later review.
mod alternate_advancement;
mod bazaar;
mod buffs;
mod economy;
mod guild;
mod lifecycle;
mod movement;
pub(super) use movement::report as movement_state;

use bevy::prelude::*;

use super::Observed;

/// Slot, item id, stack count, scroll spell and whether it is NO DROP.
type ReportedItem = (i32, u32, Option<u32>, Option<u32>, bool, Option<u32>);

/// EQ coordinates and heading of the movement root.
pub(super) fn placement(transform: &Transform) -> (f32, f32, f32, f32) {
    let world = crate::world_position(transform.translation.to_array(), 0.0);
    let facing = transform.rotation * Vec3::Z;
    let heading = eq_client_core::world_heading(facing.x.atan2(facing.z));
    (world.x, world.y, world.z, heading)
}

/// Logs player, resource, cast, buff, book and inventory state under a label.
#[allow(
    clippy::too_many_lines,
    reason = "one stable diagnostic event keeps its state fields together"
)]
pub(super) fn state(
    label: &str,
    online: &crate::online::OnlineState,
    observed: &Observed,
    chat: &crate::chat::ChatState,
    transform: Option<&Transform>,
    camera: Option<&crate::OrbitCamera>,
    now: std::time::Instant,
) {
    // Keep named views here: appending a resource to Observed must not change
    // which resource a report mistakes for its spell catalog.
    let hud = &observed.0;
    let trade = &observed.2;
    let spells = observed.7.as_deref();
    let option_values = observed.8.as_deref().map(super::reported_toggles);
    let option_levels = observed.8.as_ref().map(|state| {
        eq_client_core::options::Level::ALL.map(|level| (level.key(), state.options.level(level)))
    });
    let target = online.world().target().selected;
    let own_stun = online
        .world()
        .stun_revision()
        .map(|revision| (revision, online.world().is_stunned()));
    let invisible = online
        .world()
        .spawns()
        .iter()
        .filter(|(_, spawn)| spawn.state.invisible)
        .collect::<Vec<_>>();
    let known_invisible_count = online.world().session_id().map(|_| invisible.len());
    let known_invisible = online.world().session_id().map(|_| {
        invisible
            .into_iter()
            .take(16)
            .map(|(id, spawn)| {
                (
                    *id,
                    spawn.revision,
                    eq_client_core::entities::display_name(&spawn.state.name),
                    [
                        spawn.state.position.x,
                        spawn.state.position.y,
                        spawn.state.position.z,
                    ],
                )
            })
            .collect::<Vec<_>>()
    });
    let position = transform.map(placement);
    let prediction_inputs = prediction_inputs(online.world().inventory());
    let slots = buff_slots(online);
    let buff_slot_records = online.world().buffs().slots().map(|slots| {
        slots
            .iter()
            .map(|(slot, buff)| (*slot, buff.spell_id))
            .collect::<Vec<_>>()
    });
    let buff_slot_durations = buffs::slots(online.world().buffs(), now);
    let (effects_without_server_slot, unslotted_effects) = buffs::landings(online.world().buffs());
    // Every spell the player holds, slotted or not: what speed and the
    // other buff effects are read from.
    let held_spells: Vec<u32> = online.world().buffs().spells().collect();
    let modelled_slots: Vec<(u32, u16)> = online
        .world()
        .buffs()
        .modelled()
        .iter()
        .map(|(slot, spell)| (*slot, *spell))
        .collect();
    // Numeric model evidence is separate from received slot membership.
    let buff_model_records: Vec<_> = online
        .world()
        .buffs()
        .modelled()
        .values()
        .map(|spell| {
            let buffs = online.world().buffs();
            (
                *spell,
                buffs
                    .modelled_record(*spell)
                    .map(|record| (record.effect_type, record.caster_level)),
                buffs.modelled_effect_record(*spell).is_some(),
            )
        })
        .collect();
    // Each landing without a modelled slot, as it landed, and why.
    let unslotted_reasons: Vec<(u16, Option<eq_client_core::buffs::NoSlot>)> = online
        .world()
        .buffs()
        .unslotted()
        .map(|(effect, why)| (effect.spell_id, why))
        .collect();
    let posture = online
        .world()
        .player()
        .and_then(|player| online.world().posture(player.spawn_id));
    let items = items(online);
    let book = book(online);
    let pet = pet(online);
    let gems = online.world().gems();
    let breath = observed.10.as_deref();
    let breath_admitted_model = online.world().player().map(|p| (p.race, p.gender, p.size));
    let breath_own_spawn_model = online.world().player().and_then(|player| {
        let spawn = &online.world().spawn(player.spawn_id)?.state;
        Some((spawn.race, spawn.gender, spawn.size))
    });
    // Milliseconds until each memorized gem can be cast again; none for a gem
    // whose recovery the client can't time yet.
    let cooldowns: Vec<Option<u128>> = (0u8..)
        .zip(gems)
        .map(|(gem, spell)| {
            let spell = spell?;
            let linked = spells.and_then(|spells| spells.linked_timer(spell));
            let wait = online.world().casting().gem_wait(gem, spell, linked, now);
            wait.map(|wait| wait.as_millis())
        })
        .collect();
    info!(label, state = %economy::state(online.world(), trade), "Script economy report");
    info!(label, state = %bazaar::state(online.world(), now), "Script Bazaar search report");
    info!(
        label,
        alternate_advancement = %alternate_advancement::state(
            online.world()
        ),
        "Script alternate advancement report"
    );
    let track = online.world().track_window();
    let yours = online.world().player().map(|player| player.level);
    let tracked: Vec<_> = track
        .entries
        .iter()
        .take(10)
        .map(|entry| {
            let level = online
                .world()
                .spawn(entry.spawn_id)
                .map(|spawn| spawn.state.level);
            let color = yours
                .zip(level.filter(|level| *level != 0))
                .map(|(yours, theirs)| eq_client_core::world::track_color(yours, theirs));
            (entry.spawn_id, entry.distance, level, color)
        })
        .collect();
    if let (Some(choices), Some(picker)) = (observed.14.0.as_deref(), observed.14.1.as_deref()) {
        let empty = crate::spellbook::SpellNames::default();
        let names = observed.7.as_deref().unwrap_or(&empty);
        let (buttons, rows) = crate::abilities::choices::report(
            online.world(),
            choices,
            picker,
            names,
            observed.14.5.read(),
        );
        info!(
            label,
            kept = choices.kept(),
            ?buttons,
            picker = ?picker.button(),
            ?rows,
            "Script ability report"
        );
    }
    info!(
        label,
        open = track.open,
        following = ?track.following,
        selected = ?track.selected,
        entries = track.entries.len(),
        ?tracked,
        "Script tracking report"
    );
    info!(
        label,
        zone = online.world().zone(),
        capabilities = ?online.world().capabilities(),
        choices = ?online.world().choices(),
        world = ?online.world().world_name(),
        far_clip = ?online.world().far_clip(),
        connected = online.world().connected(),
        character_lifecycle = %lifecycle::state(online),
        character_deletion = %online.deletion.report(),
        guild_state = %guild::state(online.world()),
        chat_input = %chat.input_report(observed.14.2.as_deref()),
        ?position,
        ?posture,
        attached_camera_mode = ?camera.map(crate::OrbitCamera::view_name),
        camera_radius = ?camera.map(|camera| camera.radius),
        camera_yaw = ?camera.map(|camera| camera.yaw),
        camera_pitch = ?camera.map(crate::OrbitCamera::view_pitch),
        look_pitch = ?camera.map(crate::OrbitCamera::look_pitch),
        ?own_stun,
        unconscious = online.world().is_unconscious(),
        air_remaining = ?breath.and_then(crate::breath::State::air)
            .map(|air| (air.remaining, air.capacity.get())),
        breath_probe = ?breath.and_then(crate::breath::State::probe),
        ?breath_admitted_model,
        ?breath_own_spawn_model,
        breath_zone_scale = ?online.world().classic_model_scale_flag(),
        local_movement_policy_feedback = ?online.world().movement_options_result(),
        ?option_values,
        ?option_levels,
        ?known_invisible_count,
        ?known_invisible,
        hp = ?online.world().hit_points(),
        hp_reported = ?online.world().vitals().reported_hp,
        hp_item_bonus = ?online.world().vitals().item_hp,
        hp_counted = ?online.world().counted_hit_points(),
        hp_control_basis = ?online.world().hit_point_basis(),
        hp_accepted_basis = ?online.world().accepted_hit_point_basis(),
        hp_local_damage = online.world().vitals().local_hp_damage,
        hp_local_base = ?online.world().vitals().local_hp_base,
        mana = ?online.world().vitals().mana,
        endurance = ?online.world().vitals().endurance,
        estimate = ?hud.resource_estimate,
        casting = ?online.world().casting().cast.map(|(spell, _, _)| spell),
        pending = ?online.world().casting().pending,
        interrupted = ?online.world().casting().interrupted.map(|(_, id)| id),
        ?target,
        target_interaction = ?online.world().session_id().filter(|_| online.in_world()).and_then(|admission| {
            let world = online.world();
            let id = world.target().selected.filter(|_| !world.target_stale())?;
            Some((admission, id, world.spawn(id)?.revision))
        }),
        considered = ?target.and_then(|id| online.world().considered(id)),
        display_con_color = ?target.and_then(|id| online.world().consider_color(id)),
        selected_target_level = ?target.and_then(|id| online.world().spawn(id))
            .map(|spawn| spawn.state.level).filter(|&level| level != 0),
        selected_target_position = ?target.and_then(|id| online.world().spawn(id)).map(|spawn| spawn.state.position),
        selected_target_model = ?target.and_then(|id| online.world().spawn(id)).map(|spawn| (spawn.state.race, spawn.state.gender, spawn.state.size)),
        own_level = ?online.world().player().map(|player| player.level).filter(|&level| level != 0),
        camp = ?online.world().camp().map(|camp| camp.logging_out),
        ?gems,
        ?cooldowns,
        ?book,
        buff_revision = online.world().buffs().revision(),
        ?buff_slot_records,
        buff_slot_durations = %buff_slot_durations,
        ?modelled_slots,
        ?buff_model_records,
        ?unslotted_reasons,
        buff_slot_mismatches = online.world().buffs().slot_mismatches(),
        buff_cancellation = ?online.world().buffs().cancellation(),
        ?slots,
        ?effects_without_server_slot,
        ?unslotted_effects,
        ?held_spells,
        ?items,
        inventory_predicted = online.world().inventory().predicted(),
        inventory_drop_projected = online.world().inventory().ground_drop_projected(),
        inventory_stale = online.world().inventory().stale(),
        inventory_equipment_uncertain = online.world().inventory().equipment_stats_uncertain(),
        inventory_prediction_inputs = ?prediction_inputs,
        inventory_origins = ?online.world().inventory().prediction_origins()
            .map(|(slot, item)| (slot.0, item.map(|item| item.details.id)))
            .collect::<Vec<_>>(),
        load_forecasted = ?spells.and_then(|spells| crate::speed::display_load(online.world(), spells)).map(|load| load.forecasted),
        movement_weight = ?online.world().movement_weight(),
        movement_weight_conservative = online.world().worker_inventory().carried_weight_is_conservative(),
        worker_inventory_revision = online.world().worker_inventory().revision(),
        equipment_inputs = ?equipment_inputs(online, online.world().worker_inventory()),
        movement_inputs = ?spells.map(|spells| crate::speed::inputs(
            online.world(),
            spells,
            observed.8.as_ref().is_some_and(|state| {
                crate::speed::ignores_roots(&state.options.qol, online.world())
            }),
        )),
        cursor_queued = online.world().inventory().queued().count(),
        exchange = ?online.world().exchange(),
        abilities = ?online.world().abilities(),
        abilities_not_offered = ?online
            .world()
            .abilities()
            .into_iter()
            .filter(|ability| !online.world().ability_offered(*ability))
            .collect::<Vec<_>>(),
        nourishment = ?online.world().nourishment(),
        game_time = ?online.world().game_time(now),
        sky = ?online.world().sky(),
        ?pet,
        pet_ownership = %pet_ownership(online.world()),
        training = ?training(online),
        training_languages = ?training_languages(online),
        training_points = ?online.world().training_points(),
        practice_points = ?online.world().player().and_then(|player| player.practice_points),
        resurrection = ?resurrection(online),
        resurrection_consent = ?online.world().resurrection().map(|question| {
            (question.id, question.expires_at.saturating_duration_since(now).as_millis())
        }),
        translocate_consent = ?online.world().translocate().map(|question| {
            (question.id, question.offer.spell_id, question.offer.zone_id,
                question.expires_at.saturating_duration_since(now).as_millis())
        }),
        sacrifice_consent = ?online.world().sacrifice().map(|question| {
            (question.id, question.offer.caster_id,
                question.expires_at.saturating_duration_since(now).as_millis())
        }),
        duel_consent = ?online.world().duel().map(|question| (question.id, question.challenger)),
        consent_presented = ?observed.9.as_deref().and_then(crate::confirm::Asked::presented),
        consent_closure = ?online.world().last_consent_close(),
        consent_refusal = ?online.world().last_consent_refusal(),
        readable = ?readable(online),
        containers = ?containers(online),
        combining = ?online.world().combining(),
        waits = ?online.world().waits().collect::<Vec<_>>(),
        purse = ?online.world().coins(),
        load = ?carried(online, spells),
        cursor_coins = ?online.world().coins_in(eq_client_core::money::CoinPlace::Cursor),
        bank_coins = ?online.world().coins_in(eq_client_core::money::CoinPlace::Bank),
        gear = ?online.world().player().map(|player| player.appearance.materials),
        tints = ?online.world().player().map(|player| player.appearance.tints),
        face = ?online.world().player().map(|player| player.appearance.face),
        show_helm_at_entry = ?online.world().player().map(|player| player.appearance.show_helm),
        listing = ?online.world().player().map(|player| player.listing),
        group = ?group(online),
        group_invitation = ?online.world().group_invitation(),
        raid = ?raid(online),
        raid_invitation = ?online.world().raid_invitation(),
        "Script report"
    );
}

/// Attached origin and current metadata for each unconfirmed inventory slot.
fn prediction_inputs(inventory: &eq_client_core::inventory::Inventory) -> impl std::fmt::Debug {
    let item_inputs = |item: &eq_client_core::inventory::InventoryItem| {
        (
            item.details.id,
            item.details.weight_tenths,
            item.details.equipment,
            item.details.bonuses,
        )
    };
    inventory
        .prediction_origins()
        .map(|(slot, origin)| {
            (
                slot.0,
                origin.map(item_inputs),
                inventory.items().get(&slot).map(item_inputs),
            )
        })
        .collect::<Vec<_>>()
}

/// The same typed equipment contribution result the movement calculation uses.
fn equipment_inputs(
    online: &crate::online::OnlineState,
    inventory: &eq_client_core::inventory::Inventory,
) -> Option<impl std::fmt::Debug> {
    online.world().player().and_then(|player| {
        player.class.map(|class| {
            eq_client_core::resources::eqemu_equipped_modifiers(
                inventory,
                class,
                player.race,
                u16::from(player.level),
            )
        })
    })
}

/// The spell identifiers in occupied buff slots.
fn buff_slots(online: &crate::online::OnlineState) -> Vec<u32> {
    online
        .world()
        .buffs()
        .slots()
        .map(|slots| slots.values().map(|buff| buff.spell_id).collect())
        .unwrap_or_default()
}

/// The occupied spell-book slots and their spell identifiers.
fn book(online: &crate::online::OnlineState) -> Vec<(usize, u32)> {
    online
        .world()
        .spell_book()
        .map(|book| {
            book.slots()
                .iter()
                .enumerate()
                .filter_map(|(slot, spell)| spell.map(|spell| (slot, spell)))
                .collect()
        })
        .unwrap_or_default()
}

/// What the player carries and can carry, as the speed inputs count them.
fn carried(
    online: &crate::online::OnlineState,
    spells: Option<&crate::spellbook::SpellNames>,
) -> Option<(u16, Option<u32>)> {
    crate::speed::load(online.world(), spells?)
}

/// The player's raid: its leader, whether it is locked, and each member with
/// their raid group.
fn raid(online: &crate::online::OnlineState) -> Option<impl std::fmt::Debug> {
    let raid = online.world().raid()?;
    Some((
        raid.leader.clone(),
        raid.locked,
        raid.members
            .iter()
            .map(|member| (member.name.clone(), member.group))
            .collect::<Vec<_>>(),
    ))
}

/// The player's group: its leader, whether the player leads it, and each
/// other member with their health where the zone shows them.
fn group(online: &crate::online::OnlineState) -> Option<impl std::fmt::Debug> {
    let world = online.world();
    let group = world.group()?;
    let health = |name: &String| world.group_member(name).map(|spawn| spawn.health);
    Some((
        group.leader.clone(),
        world.leads_group(),
        group
            .members
            .iter()
            .map(|name| (name.clone(), health(name)))
            .collect::<Vec<_>>(),
    ))
}

/// Every item the player has, where it is and what it is.
fn items(online: &crate::online::OnlineState) -> Vec<ReportedItem> {
    online
        .world()
        .inventory()
        .items()
        .values()
        .map(|item| {
            (
                item.slot.0,
                item.details.id,
                item.stack_count,
                item.scroll_spell,
                eq_client_core::no_drop::is_no_drop(item),
                item.details.price,
            )
        })
        .collect()
}

/// The guildmaster training the player, and how many skills they teach.
fn training(online: &crate::online::OnlineState) -> Option<(u16, usize)> {
    let offer = online.world().training()?;
    Some((
        offer.trainer,
        offer.caps.iter().filter(|cap| **cap > 0).count(),
    ))
}

/// Source-backed offered language IDs with received values and training caps.
fn training_languages(online: &crate::online::OnlineState) -> Vec<(u8, Option<u32>, u32)> {
    use eq_client_core::training::TrainingSubject;
    let Some(offer) = online.world().training() else {
        return Vec::new();
    };
    offer
        .language_caps
        .iter()
        .enumerate()
        .filter_map(|(index, cap)| {
            let language = u8::try_from(index).ok()?;
            (*cap > 0).then(|| {
                (
                    language,
                    online
                        .world()
                        .player()
                        .and_then(|player| TrainingSubject::Language(language).value(player)),
                    *cap,
                )
            })
        })
        .collect()
}

/// The carried books and notes: slot, item, window kind and text name.
fn readable(online: &crate::online::OnlineState) -> Vec<(i32, u32, u8, String)> {
    online
        .world()
        .inventory()
        .items()
        .values()
        .filter_map(|item| {
            let book = item.book.as_ref()?;
            Some((item.slot.0, item.details.id, book.kind, book.file.clone()))
        })
        .collect()
}

/// The carried tradeskill containers: slot, item and bag type.
fn containers(online: &crate::online::OnlineState) -> Vec<(i32, u32, u8)> {
    online
        .world()
        .inventory()
        .items()
        .values()
        .filter(|item| eq_client_core::tradeskills::can_combine_in(item))
        .map(|item| (item.slot.0, item.details.id, item.rules.bag_type))
        .collect()
}

/// The resurrection waiting for an answer: its caster, corpse and spell.
fn resurrection(online: &crate::online::OnlineState) -> Option<(String, String, u32)> {
    let offer = &online.world().resurrection()?.offer;
    Some((offer.caster.clone(), offer.corpse.clone(), offer.spell_id))
}

/// The pet's spawn, health, posture and buffs.
fn pet(online: &crate::online::OnlineState) -> Option<impl std::fmt::Debug> {
    let id = online.world().pet()?.state.spawn_id;
    Some((
        id,
        online.world().health(id),
        online.world().posture(id),
        online.world().pet_buffs().map(|buffs| {
            buffs
                .slots
                .iter()
                .flatten()
                .map(|buff| buff.spell_id)
                .collect::<Vec<_>>()
        }),
    ))
}

/// The active pet order identity and the observed owner it refers to.
fn pet_ownership(world: &eq_client_core::world::ClientWorld) -> serde_json::Value {
    let (Some(identity), Some(pet)) = (world.pet_intent(), world.pet()) else {
        return serde_json::Value::Null;
    };
    serde_json::json!({
        "session_id": world.session_id(),
        "owner_id": pet.state.pet_owner,
        "pet_id": identity.spawn_id,
        "revision": identity.revision,
    })
}

/// A nearby spawn's gear: its id, materials per texture slot, the chest's
/// tint, whether its helm is to show and whether its head was last built so.
type Gear = (u16, [u32; 9], Option<[u8; 3]>, bool, bool);

/// A nearby spawn's model: its id, race, gender and the model they draw.
type NearbyModel = (u16, u32, u32, Option<&'static str>);

/// Spawn id, shown name, kind, class, distance and rounded EQ x, y, z.
/// Door id, open type, latest action, distance and EQ position.
type NearbyDoor = (u8, u8, Option<u8>, i32, [i32; 3]);
/// A door within [`DOOR_DETAIL_REACH`]: id, model, open type, incline,
/// parameter, the program's field (+0x66), its mechanism, the lift's offset
/// now, (floor, wall) solidity, latest action and distance.
type DoorDetail = (
    u8,
    String,
    u8,
    u32,
    u32,
    i16,
    String,
    Option<f32>,
    (bool, bool),
    Option<u8>,
    i32,
);
/// How near a door must stand for the report to give its mechanism.
const DOOR_DETAIL_REACH: f32 = 60.0;
type NearbySpawn = (u16, String, String, Option<u8>, i32, [i32; 3]);

/// A guildmaster in view: spawn, name, class, distance and position.
type NearbyGuildmaster = (u16, String, Option<u8>, i32, [i32; 3]);

/// An object near the player: id, model, kind or type, distance and
/// position.
type NearbyObject<T> = (u32, String, T, i32, [i32; 3]);

/// The objects on the ground nearest the player, and the zone's world
/// containers (such as forges and ovens) nearest first.
fn objects(
    online: &crate::online::OnlineState,
    origin: Option<Vec3>,
) -> (Vec<NearbyObject<String>>, Vec<NearbyObject<u32>>) {
    // Objects on the ground: id, model, kind, distance and position.
    let mut ground: Vec<NearbyObject<String>> = online
        .world()
        .objects()
        .entries()
        .values()
        .map(|object| {
            let position = Vec3::from_array(eq_client_core::render_position(object.position));
            #[allow(clippy::cast_possible_truncation)] // Rounded report values.
            let (distance, at) = (
                origin.map_or(-1, |origin| position.distance(origin).round() as i32),
                [object.position.x, object.position.y, object.position.z].map(|v| v.round() as i32),
            );
            let kind = format!("{:?}", object.kind());
            (object.drop_id, object.model.clone(), kind, distance, at)
        })
        .collect();
    ground.sort_by_key(|object| object.3);
    // The zone's world containers, such as forges and ovens, nearest first.
    let mut stations: Vec<NearbyObject<u32>> = online
        .world()
        .objects()
        .entries()
        .values()
        .filter(|object| object.is_tradeskill_container())
        .filter_map(|object| {
            let at = ground.iter().find(|entry| entry.0 == object.drop_id)?;
            Some((
                object.drop_id,
                object.model.clone(),
                object.object_type,
                at.3,
                at.4,
            ))
        })
        .collect();
    stations.sort_by_key(|station| station.3);
    stations.truncate(8);
    ground.truncate(5);
    (ground, stations)
}

/// Logs the nearest visible spawns, coins, open trade windows and auto-attack.
pub(super) fn surroundings(online: &crate::online::OnlineState, now: std::time::Instant) {
    let origin = online
        .world()
        .player()
        .map(|player| Vec3::from_array(eq_client_core::render_position(player.position)));
    let mut nearby: Vec<NearbySpawn> = online
        .world()
        .spawns()
        .iter()
        .map(|(id, spawn)| (id, &spawn.state))
        .filter(|(id, spawn)| {
            !spawn.invisible
                && online
                    .world()
                    .player()
                    .is_none_or(|player| player.spawn_id != **id)
        })
        .map(|(id, spawn)| {
            let position = Vec3::from_array(eq_client_core::render_position(spawn.position));
            #[allow(clippy::cast_possible_truncation)] // Rounded report distances and coordinates.
            let (distance, at) = (
                origin.map_or(-1, |origin| position.distance(origin).round() as i32),
                [spawn.position.x, spawn.position.y, spawn.position.z].map(|v| v.round() as i32),
            );
            (
                *id,
                eq_client_core::entities::display_name(&spawn.name),
                format!("{:?}", online.world().displayed_spawn_kind(spawn)),
                spawn.class,
                distance,
                at,
            )
        })
        .collect();
    nearby.sort_by_key(|entry| entry.4);
    // Guildmasters anywhere in reach of the view, for training checks.
    let guildmasters: Vec<NearbyGuildmaster> = nearby
        .iter()
        .filter(|entry| eq_client_core::services::trains(entry.3))
        .take(10)
        .map(|(id, name, _, class, distance, at)| (*id, name.clone(), *class, *distance, *at))
        .collect();
    let creatures: Vec<(u16, String, String, i32, [i32; 3])> = nearby
        .iter()
        .filter(|entry| entry.1.starts_with(|c: char| c.is_ascii_lowercase()))
        .take(10)
        .map(|(id, name, kind, _, distance, at)| (*id, name.clone(), kind.clone(), *distance, *at))
        .collect();
    nearby.truncate(12);
    // What `click("spawn", admission, id, revision)` names, for the nearest
    // spawns; objects and doors take the admission and their own id
    // (checklist 6.587).
    let admission = online.world().session_id().filter(|_| online.in_world());
    let spawn_clicks: Vec<(u64, u16, u64)> = admission.map_or_else(Vec::new, |admission| {
        nearby
            .iter()
            .filter_map(|entry| Some((admission, entry.0, online.world().spawn(entry.0)?.revision)))
            .collect()
    });
    // Doors near the player: id, open type, latest action, distance and position.
    let mut doors: Vec<NearbyDoor> = online
        .world()
        .doors()
        .entries()
        .values()
        .map(|door| {
            let position = Vec3::from_array(eq_client_core::render_position(door.position));
            #[allow(clippy::cast_possible_truncation)] // Rounded report values.
            let (distance, at) = (
                origin.map_or(-1, |origin| position.distance(origin).round() as i32),
                [door.position.x, door.position.y, door.position.z].map(|v| v.round() as i32),
            );
            (door.id, door.open_type, door.action, distance, at)
        })
        .collect();
    doors.sort_by_key(|door| door.3);
    doors.truncate(3);
    let doors_near = door_details(online, origin, now);
    let (ground, stations) = objects(online, origin);
    let (models, gear) = looks(online, &nearby);
    info!(
        ?admission,
        ?nearby,
        ?spawn_clicks,
        ?creatures,
        ?guildmasters,
        ?doors,
        ?doors_near,
        ?ground,
        ?stations,
        container = ?online
            .world()
            .container()
            .map(|view| (view.drop_id, view.name.clone(), view.object_type, view.icon)),
        ?gear,
        ?models,
        coins = ?online.world().coins(),
        trade = crate::trade::summary(online.world()),
        auto_attack = online.world().attack().on(),
        map_markers = ?map_markers(online, origin),
        "Script surroundings"
    );
}

/// How many spawns the map can show a marker for, and what
/// `click("map_marker", admission, id, revision)` names for the nearest
/// [`MARKERS_LISTED`] of them (checklist 6.589). The map shows every known
/// spawn, however far, so this reaches past the nearby list.
pub(super) fn map_markers(
    online: &crate::online::OnlineState,
    origin: Option<Vec3>,
) -> (usize, Vec<(u64, u16, u64)>) {
    let world = online.world();
    let Some(admission) = world.session_id().filter(|_| online.in_world()) else {
        return (0, Vec::new());
    };
    let mut markers: Vec<(f32, u16, u64)> = world
        .spawns()
        .iter()
        // The spawns the map draws: visible, placeable, not the player.
        .filter(|(id, spawn)| {
            !spawn.state.invisible
                && crate::map::placeable(spawn.state.position)
                && world.player().is_none_or(|player| player.spawn_id != **id)
        })
        .map(|(id, spawn)| {
            let at = Vec3::from_array(eq_client_core::render_position(spawn.state.position));
            (
                origin.map_or(0.0, |origin| at.distance(origin)),
                *id,
                spawn.revision,
            )
        })
        .collect();
    markers.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    let count = markers.len();
    let listed = markers
        .into_iter()
        .take(MARKERS_LISTED)
        .map(|(_, id, revision)| (admission, id, revision))
        .collect();
    (count, listed)
}

/// How many map markers a report lists, nearest first.
const MARKERS_LISTED: usize = 64;

/// The doors near the player with how they move and hold the player, for
/// checking each lift and door against the program's rules on a live run.
fn door_details(
    online: &crate::online::OnlineState,
    origin: Option<Vec3>,
    now: std::time::Instant,
) -> Vec<DoorDetail> {
    use eq_client_core::doors::{Slide, Vertical, titanium};
    let Some(origin) = origin else {
        return Vec::new();
    };
    let table = online.world().doors();
    let mut doors: Vec<DoorDetail> = table
        .entries()
        .values()
        .filter_map(|door| {
            // Measured to where the door stands now, so a raised lift stays
            // listed for its own rider.
            let at = eq_client_core::WorldPosition {
                z: door.position.z + table.lift_offset(door.id, now).unwrap_or(0.0),
                ..door.position
            };
            let position = Vec3::from_array(eq_client_core::render_position(at));
            let distance = position.distance(origin);
            if distance > DOOR_DETAIL_REACH {
                return None;
            }
            let mechanism = if let Some(lift) = Vertical::of(door) {
                format!(
                    "vertical {:.1} at {:.2}/{:.2}",
                    lift.travel, lift.open_speed, lift.close_speed
                )
            } else if let Some(slide) = Slide::of(door) {
                format!(
                    "slide {:.1} at {:.1}/{:.1} toward {:?}",
                    slide.distance, slide.open_speed, slide.close_speed, slide.direction
                )
            } else {
                "other".to_owned()
            };
            let solidity = table.solidity(door.id);
            #[allow(clippy::cast_possible_truncation)] // A rounded report distance.
            let distance = distance.round() as i32;
            Some((
                door.id,
                door.model.clone(),
                door.open_type,
                door.incline,
                door.parameter,
                titanium::field(door),
                mechanism,
                table.lift_offset(door.id, now),
                (solidity.floor, solidity.wall),
                door.action,
                distance,
            ))
        })
        .collect();
    doors.sort_by_key(|door| door.10);
    doors.truncate(8);
    doors
}

/// How the nearest spawns look: each one's model by race and gender, and the
/// gear of the nearest six.
fn looks(
    online: &crate::online::OnlineState,
    nearby: &[NearbySpawn],
) -> (Vec<NearbyModel>, Vec<Gear>) {
    let spawns = || {
        nearby
            .iter()
            .filter_map(|entry| Some((entry.0, online.world().spawn(entry.0)?)))
    };
    let models = spawns()
        .map(|(id, spawn)| {
            let (race, gender) = (spawn.state.race, spawn.state.gender);
            (id, race, gender, eq_client_core::races::model(race, gender))
        })
        .collect();
    let gear = spawns()
        .take(6)
        .map(|(id, spawn)| {
            let look = spawn.state.appearance;
            (
                id,
                look.materials,
                look.tints[1],
                look.show_helm,
                spawn.helm,
            )
        })
        .collect();
    (models, gear)
}

/// Logs game messages (lines without a speaker) received since the last report.
pub(super) fn game_messages(seen: &mut u64, chat: &crate::chat::ChatState) {
    for (id, line) in chat.history.lines(eq_client_core::chat::ChatTab::All) {
        if id > *seen && line.sender.as_deref().is_none_or(str::is_empty) {
            // The items a line links to, such as a recipe's components.
            let links: Vec<(&str, u32)> = line
                .message
                .item_links
                .iter()
                .map(|link| (link.text.as_str(), link.item_id))
                .collect();
            info!(
                text = line.message.text,
                ?links,
                message_type = ?line.message_type,
                "Script game message"
            );
        }
        *seen = (*seen).max(id);
    }
}

pub(super) fn item_links(
    label: &str,
    online: &crate::online::OnlineState,
    chat: &crate::chat::ChatState,
    item: &crate::items::ItemState,
) {
    if let Some(admission) = online.world().session_id().filter(|_| online.in_world()) {
        let links: Vec<_> = chat
            .script_links(admission)
            .take(32)
            .map(|(message, ordinal, link)| (message, ordinal, link.text.as_str()))
            .collect();
        let inspection = item.inspection();
        let spell_information = item.spell.as_ref().map(|spell| (spell.id, spell.transient));
        info!(
            label,
            admission,
            ?links,
            ?inspection,
            ?spell_information,
            "Script item links"
        );
    }
}

pub(super) fn dialogs(
    label: &str,
    world: &eq_client_core::world::ClientWorld,
    now: std::time::Instant,
) {
    let Some(admission) = world.session_id().filter(|_| world.in_world()) else {
        return;
    };
    let popup = world
        .popup(now)
        .map(|offer| (offer.serial, offer.popup.buttons));
    let target = world
        .target_intent()
        .and_then(|state| Some((state.spawn_id?, state.revision)));
    let inspection = world.player_inspection().map(|view| {
        let equipment = view
            .report
            .equipment
            .iter()
            .filter(|slot| !slot.name.is_empty() || slot.icon.is_some())
            .count();
        (view.report.player_id, equipment)
    });
    info!(
        label,
        admission,
        ?popup,
        ?target,
        ?inspection,
        "Script dialog and inspection state"
    );
}
