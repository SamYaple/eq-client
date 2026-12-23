//! The offline preview: a stand-in session for screenshots and visual
//! checks without a server. It tells the client its news through the door a
//! session uses, so the windows show it as they would a server's, and it
//! never runs alongside a session. Everything it shows is synthetic and
//! labelled so.
use super::{Player, SceneInfo, Stage, TerrainSurface, world_position};
use bevy::prelude::*;
use eq_client_core::{
    BaseAttributes, CharacterChoice, Coins, ItemHitPoints, SpawnKind, WorldEvent, WorldPosition,
    WorldUpdate,
    alternate_advancement::{AdvancementAnswer, Update},
    clock::{Fog, Weather, ZoneSky},
    exchange::ExchangeUpdate,
    inventory::{InventoryItem, InventorySlot, InventoryUpdate},
    loot::{LootResponse, LootUpdate},
    merchant::{MerchantItem, MerchantUpdate},
    movement::MotionAnswer,
    render_position,
    stamp::Admitted,
    world::NoSpells,
    zones::ZoneDescription,
};
use std::{
    sync::mpsc::{Receiver, SyncSender},
    time::Duration,
};

/// What the offline preview shows.
#[derive(Clone, Debug, Default, PartialEq)]
#[allow(clippy::struct_excessive_bools)] // Independent preview switches.
pub struct Preview {
    /// A synthetic player in the zone and nothing else, so the windows that
    /// follow the player, such as the compass, have one.
    pub player: bool,
    /// The zone's sky and fog, as its server's header gives them. Without
    /// them a zone is lit as noon outdoors, below ground too.
    pub sky: Option<ZoneSky>,
    /// The least and greatest distance the zone's header lets the view be
    /// clipped at. The original's fog ends between them, by the Far Clip Plane
    /// setting.
    pub clip: Option<[f32; 2]>,
    /// Synthetic moving entities, with synthetic chat.
    pub entities: bool,
    /// A synthetic inventory.
    pub inventory: bool,
    /// Bank storage in the inventory preview.
    pub bank: bool,
    /// A synthetic spellbook, with gems and effects.
    pub spellbook: bool,
    /// Character selection with synthetic names.
    pub character_select: bool,
    /// A particular selection spot and frozen orbit angle to inspect offline.
    /// Uses the normal selection loader, placement and camera framing.
    pub selection: Option<SelectionPreview>,
    /// A synthetic creation draft for offline visual checks.
    pub creation: Option<eq_client_core::character_creation::Draft>,
    /// Start the offline draft on Identity for scripts that walk every page.
    /// Otherwise show the chosen face immediately on Appearance.
    pub creation_identity: bool,
    /// Loot, merchant and trade windows with synthetic items: all at once,
    /// or one of them.
    pub trade: Option<TradePreview>,
    /// Synthetic weather: one kind held steady, or a sequence of them.
    pub weather: Option<WeatherPreview>,
}

/// The item windows an offline trade preview opens.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TradePreview {
    /// Loot, merchant and trade together.
    All,
    /// A corpse's loot.
    Loot,
    /// A merchant's goods.
    Merchant,
    /// A trade with another player.
    Trade,
}

impl TradePreview {
    /// Whether the preview opens `window`.
    fn opens(self, window: Self) -> bool {
        self == Self::All || self == window
    }
}

/// The synthetic weather an offline preview shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WeatherPreview {
    /// Light rain, heavy rain, snow and clear, four seconds each.
    Sequence,
    /// Light rain, held steady.
    LightRain,
    /// Heavy rain, held steady.
    HeavyRain,
    /// Snow, held steady.
    Snow,
}

impl WeatherPreview {
    /// The weather shown `elapsed` after the preview's first report.
    const fn at(self, elapsed: Duration) -> Weather {
        match self {
            Self::LightRain => Weather::Rain { intensity: 20 },
            Self::HeavyRain => Weather::Rain { intensity: 90 },
            Self::Snow => Weather::Snow { intensity: 70 },
            Self::Sequence => match elapsed.as_secs() {
                0..4 => Self::LightRain.at(elapsed),
                4..8 => Self::HeavyRain.at(elapsed),
                8..12 => Self::Snow.at(elapsed),
                _ => Weather::Clear,
            },
        }
    }
}

/// An offline selection audit. A rendered image never marks its spot reviewed.
#[derive(Clone, Debug, PartialEq)]
pub struct SelectionPreview {
    /// Zone number for the synthetic character's list entry.
    pub zone_id: u16,
    /// The proposed or hand-authored spot to inspect.
    pub spot: eq_client_core::select_spots::Spot,
    /// Offset around the normal orbit in radians; frozen for repeatable images.
    pub orbit: f32,
    /// Further frozen views to capture serially after the first screenshot.
    /// Each waits for the preceding capture and the new camera pose to settle.
    pub additional_captures: Vec<SelectionCapture>,
}

/// An additional offline selection image from a real updated camera pose.
#[derive(Clone, Debug, PartialEq)]
pub struct SelectionCapture {
    /// Absolute offset around the character's initial facing, in radians.
    pub orbit: f32,
    /// Private screenshot destination.
    pub output: std::path::PathBuf,
}

impl Preview {
    /// Whether the preview admits its player into the zone on screen.
    const fn admits(&self) -> bool {
        self.player
            || self.entities
            || self.inventory
            || self.spellbook
            || self.trade.is_some()
            || self.weather.is_some()
    }

    /// Whether the preview shows the inventory window, which needs a player
    /// with every number known.
    const fn shows_inventory(&self) -> bool {
        self.inventory || self.trade.is_some()
    }

    const fn any(&self) -> bool {
        self.admits()
            || self.character_select
            || self.selection.is_some()
            || self.creation.is_some()
    }
}

/// The preview's news on its way to the world.
#[derive(Resource)]
struct News(SyncSender<WorldUpdate>);

impl News {
    fn tell(&self, update: WorldUpdate) {
        // The viewer reads every frame and holds far more than a frame's news.
        let _ = self.0.try_send(update);
    }

    fn game(&self, event: WorldEvent) {
        self.tell(WorldUpdate::Game(event));
    }
}

/// The preview's switches, for its systems.
#[derive(Resource)]
pub(super) struct Switches(pub(super) Preview);

/// What the preview shows once its player is admitted and the windows have
/// taken their places: a player opens a bag or a merchant long after that,
/// and the windows on screen make no room for what opens then.
#[derive(bevy::ecs::schedule::SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct Shows;

/// How long, and for how many frames, no window may move before the preview
/// opens its own. Frames too, as one may take long while the zone loads.
const STILL: (Duration, u32) = (Duration::from_millis(500), 10);

/// Whether the preview has opened what it shows.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Opening {
    /// The player isn't admitted yet, or windows still find their places.
    #[default]
    Waiting,
    /// On this frame.
    Now,
    Done,
}

/// Installs what the preview shows, and returns the news it sends for the
/// viewer to read as a session's; nothing if it shows nothing.
pub(crate) fn install(app: &mut App, preview: Preview) -> Option<Receiver<WorldUpdate>> {
    if !preview.any() {
        return None;
    }
    let (sender, receiver) = std::sync::mpsc::sync_channel(4096);
    if let Some(selection) = preview
        .selection
        .as_ref()
        .filter(|selection| !selection.additional_captures.is_empty())
    {
        app.insert_resource(super::select_preview::AuditCaptures::new(selection));
    }
    app.insert_resource(News(sender));
    if preview.admits() {
        app.init_resource::<Opening>()
            .add_systems(Startup, admit.after(super::start_scene::setup_scene))
            .add_systems(Update, wait_for_places.in_set(Stage::Scene).before(Shows))
            .configure_sets(
                Update,
                Shows
                    .run_if(resource_equals(Opening::Now))
                    .in_set(Stage::Scene),
            );
    }
    if preview.character_select || preview.selection.is_some() || preview.creation.is_some() {
        app.add_systems(Startup, characters);
        app.add_systems(
            Update,
            creation
                .in_set(Stage::Input)
                .after(super::character_create::input)
                .before(super::character_create::present),
        );
    }
    if preview.inventory {
        app.add_systems(Update, inventory.in_set(Shows))
            .add_systems(
                Update,
                super::inventory::settle
                    .after(super::inventory::input)
                    .in_set(Stage::Input),
            );
    }
    if preview.spellbook {
        app.add_systems(Update, spellbook.in_set(Shows));
    }
    if preview.trade.is_some() {
        app.add_systems(Update, trade.in_set(Shows));
    }
    if preview.entities {
        app.add_systems(Update, chat.in_set(Shows))
            .add_systems(Update, entities.run_if(in_world).in_set(Stage::Scene));
    }
    if preview.weather.is_some() {
        app.add_systems(Update, weather.run_if(in_world).in_set(Stage::Scene));
    }
    app.insert_resource(Switches(preview));
    Some(receiver)
}

/// Opens a synthetic draft only after the offline list has reached the frontend.
fn creation(
    switches: Res<Switches>,
    online: Res<super::online::OnlineState>,
    mut editor: ResMut<super::character_create::Editor>,
    mut preview: ResMut<super::creation_preview::Preview>,
    mut done: Local<bool>,
) {
    if *done {
        return;
    }
    if let Some(draft) = &switches.0.creation
        && let Some(selection) = &online.selection
    {
        editor.open_preview(
            selection,
            online.world(),
            draft.clone(),
            switches.0.creation_identity,
        );
        preview.close = true;
        *done = true;
    }
}

/// Opens what the preview shows once no window on screen has moved for
/// [`STILL`].
fn wait_for_places(
    online: Res<super::online::OnlineState>,
    time: Res<Time>,
    windows: Query<
        (
            Entity,
            &UiGlobalTransform,
            &ComputedNode,
            &InheritedVisibility,
        ),
        With<super::windows::Frame>,
    >,
    mut opening: ResMut<Opening>,
    mut last: Local<Vec<(Entity, Vec2, Vec2)>>,
    mut still: Local<(Duration, u32)>,
) {
    match *opening {
        Opening::Waiting => {}
        Opening::Now => {
            *opening = Opening::Done;
            return;
        }
        Opening::Done => return,
    }
    let mut places: Vec<_> = windows
        .iter()
        .filter(|(.., visible)| visible.get())
        .map(|(window, at, node, _)| (window, at.translation, node.size()))
        .collect();
    places.sort_unstable_by_key(|(window, ..)| *window);
    if !in_world(online) || *last != places {
        *last = places;
        *still = default();
        return;
    }
    still.0 += time.delta();
    still.1 += 1;
    if still.0 >= STILL.0 && still.1 >= STILL.1 {
        *opening = Opening::Now;
    }
}

/// Whether the world has the preview's player.
fn in_world(online: Res<super::online::OnlineState>) -> bool {
    online.world().session_id().is_some()
}

/// The preview's player, standing here with these spells memorized.
pub(crate) fn player(
    position: WorldPosition,
    gems: [Option<u32>; 8],
) -> eq_client_core::PlayerState {
    eq_client_core::PlayerState {
        name: "Preview".into(),
        titanium_environment: None,
        titanium_profile_type: None,
        titanium_profile_expansions: None,
        titanium_aa_game_master: None,
        base_attributes: None,
        deity: None,
        class: Some(1),
        spawn_id: 1,
        race: 1,
        gender: 0,
        level: 1,
        position,
        mana: 0,
        endurance: Some(0),
        skills: None,
        practice_points: None,
        languages: None,
        intoxication: None,
        disciplines: None,
        spell_refresh_ms: None,
        memorized_spells: gems,
        size: 0.0,
        walk_speed: 0.0,
        run_speed: 0.0,
        hp_percent: None,
        appearance: eq_client_core::outfit::Appearance::default(),
        listing: eq_client_core::listing::Listing::default(),
        name_parts: eq_client_core::names::NameParts::default(),
        posture: None,
    }
}

/// The player of the inventory and trade previews: a Human Warrior with the
/// attributes a server's profile gives, so the inventory window adds them up
/// as it does a real character's.
pub(crate) fn character(position: WorldPosition) -> eq_client_core::PlayerState {
    eq_client_core::PlayerState {
        level: 12,
        deity: Some(396),
        base_attributes: Some(BaseAttributes {
            strength: 95,
            stamina: 100,
            agility: 80,
            dexterity: 75,
            wisdom: 75,
            intelligence: 75,
            charisma: 75,
        }),
        intoxication: Some(0),
        // What a stock server's profile gives every character.
        titanium_environment: Some(eq_client_core::hazards::TitaniumEnvironment {
            zone_id: 0,
            base_fire_resistance: 25,
            base_cold_resistance: 25,
            base_magic_resistance: 25,
            base_disease_resistance: 15,
            base_poison_resistance: 15,
            base_armor_class: 0,
            base_attack: 0,
            has_alternate_advancement: false,
        }),
        skills: Some(
            (0..75)
                .map(|skill| match skill {
                    // One-hand slashing, defense and offense.
                    1 => 61,
                    15 => 62,
                    33 => 60,
                    _ => 0,
                })
                .collect(),
        ),
        ..player(position, [None; 8])
    }
}

/// What a server tells of [`character`] after its profile: the items, coins,
/// health and endurance, and that no advancement raises an attribute. With
/// `no_buffs`, that no buff does either; the spellbook preview sends its own.
pub(crate) fn standing(session_id: u64, no_buffs: bool) -> Vec<WorldEvent> {
    let mut items = items();
    items[0].rules.titanium_item_class = Some(0);
    let sword = &mut items[0].details;
    sword.bonuses = Some(eq_client_core::ItemBonuses {
        strength: 3,
        fire_resistance: Some(0),
        cold_resistance: Some(0),
        magic_resistance: Some(5),
        disease_resistance: Some(0),
        poison_resistance: Some(0),
        armor_class: Some(4),
        avoidance: Some(0),
        attack: Some(0),
        ..default()
    });
    sword.equipment = Some(eq_client_core::EquipmentRules::default());
    let mut events = vec![
        WorldEvent::Inventory(InventoryUpdate::Snapshot(items)),
        WorldEvent::AdvancementAnswer(Admitted {
            session_id,
            event: AdvancementAnswer::Updated {
                updates: vec![Update::Selections(Some(Vec::new()))],
            },
        }),
        WorldEvent::Coins(Coins {
            platinum: 12,
            gold: 8,
            silver: 5,
            copper: 3,
        }),
        WorldEvent::CoinsElsewhere {
            cursor: Coins::default(),
            bank: Coins {
                platinum: 140,
                gold: 6,
                silver: 2,
                copper: 9,
            },
            given: Coins::default(),
            offered: Coins::default(),
        },
        WorldEvent::HitPoints {
            spawn_id: 1,
            current: 214,
            maximum: 268,
            items: ItemHitPoints::LeftOut,
        },
        WorldEvent::Resources {
            mana: 0,
            endurance: 231,
        },
    ];
    if no_buffs {
        events.push(WorldEvent::BuffSnapshot(vec![None; 25]));
    }
    events
}

/// Where the viewer stands and faces, as the world says it.
fn viewer_position(standing: &Transform) -> WorldPosition {
    let facing = standing.rotation * Vec3::Z;
    world_position(
        standing.translation.to_array(),
        eq_client_core::world_heading(facing.x.atan2(facing.z)),
    )
}

/// Admits the preview's player where the viewer stands, in the zone on
/// screen, as a session would; every part of the preview fills that world.
fn admit(
    news: Res<News>,
    scene: Res<SceneInfo>,
    players: Query<&Transform, With<Player>>,
    switches: Res<Switches>,
    settings: Res<crate::ViewerSettings>,
) {
    let Ok(standing) = players.single() else {
        return;
    };
    let origin = viewer_position(standing);
    news.game(WorldEvent::Entered {
        // The preview lets the player do everything, jumping included, so
        // it never lags what eq-network adds.
        capabilities: eq_client_core::Capability::ALL.to_vec(),
        choices: Vec::new(),
        session_id: SESSION,
        zone: scene.zone_name.clone(),
        player: Box::new(if switches.0.shows_inventory() {
            character(origin)
        } else {
            player(origin, [None; 8])
        }),
        far_clip: switches.0.clip.map(|[_, max]| max),
        server: eq_client_core::stand_in_server(crate::generations::speaks(
            settings.0.installed_client,
        )),
        zone_id: 0,
    });
    news.tell(WorldUpdate::Connection(
        eq_client_core::world::Link::Connected,
    ));
    let outdoors = ZoneSky {
        sky: 1,
        time_type: 1,
        fog: [Fog::default(); 4],
    };
    let weather = switches.0.weather.map(|_| outdoors);
    if let Some(sky) = switches.0.sky.or(weather) {
        news.game(WorldEvent::Sky(sky));
    }
    if let Some(clip) = switches.0.clip {
        news.game(WorldEvent::ZoneDescription(header(clip)));
    }
}

/// A zone header with these clip distances, as a server sends one after the
/// zone's sky. The rest leaves the zone as it is without a header.
fn header([min_clip, max_clip]: [f32; 2]) -> ZoneDescription {
    ZoneDescription {
        long_name: String::new(),
        zone_type: 0,
        gravity: 0.4,
        safe_point: [0.0; 3],
        max_z: 0.0,
        underworld: f32::MIN,
        min_clip,
        max_clip,
        experience_multiplier: 1.0,
        weather: default(),
        music: None,
        sky_lock: None,
        graveyard_minutes: None,
        classic_model_scale_flag: None,
    }
}

/// Sends each change of the preview's weather once, through the same event
/// path as live weather.
fn weather(
    news: Res<News>,
    switches: Res<Switches>,
    time: Res<Time>,
    mut start: Local<Option<Duration>>,
    mut last: Local<Option<Weather>>,
) {
    let Some(preview) = switches.0.weather else {
        return;
    };
    let elapsed = time
        .elapsed()
        .saturating_sub(*start.get_or_insert(time.elapsed()));
    let phase = preview.at(elapsed);
    if *last != Some(phase) {
        news.game(WorldEvent::Weather(phase));
        *last = Some(phase);
    }
}

/// Offers two synthetic characters to choose from, each with a synthetic
/// look, so the select screen shows them in their zones.
fn characters(news: Res<News>, settings: Res<super::ViewerSettings>, switches: Res<Switches>) {
    // Chain on the body (material 2) or plate (3), and a held model number.
    let look = |race, gender, class, material, held| {
        let mut materials = [material; 9];
        materials[7] = held;
        materials[8] = 0;
        eq_client_core::CharacterLook {
            race,
            gender,
            class,
            appearance: eq_client_core::outfit::Appearance {
                materials,
                show_helm: true,
                ..default()
            },
            ..default()
        }
    };
    news.game(WorldEvent::CharacterSelection {
        connection_id: 1,
        deletion: None,
        creation: Some(switches.0.creation.as_ref().map_or_else(
            || crate::generations::creation(settings.0.installed_client),
            |draft| draft.rules,
        )),
        selection_id: 1,
        characters: switches.0.selection.as_ref().map_or_else(
            || {
                vec![
                    CharacterChoice {
                        slot: 0,
                        name: "Examplewarrior".into(),
                        level: Some(12),
                        zone_id: Some(22),
                        look: Some(look(1, 0, 1, 2, 1)),
                    },
                    CharacterChoice {
                        slot: 3,
                        name: "Examplecleric".into(),
                        level: Some(5),
                        zone_id: Some(9),
                        look: Some(look(8, 1, 2, 3, 0)),
                    },
                ]
            },
            |selection| {
                vec![CharacterChoice {
                    slot: 0,
                    name: "Examplewarrior".into(),
                    level: Some(12),
                    zone_id: Some(u32::from(selection.zone_id)),
                    look: Some(look(1, 0, 1, 0, 0)),
                }]
            },
        ),
    });
}

/// Fills the inventory, and the bank if asked, and opens their windows.
fn inventory(
    news: Res<News>,
    switches: Res<Switches>,
    mut state: ResMut<super::inventory::InventoryState>,
    mut shown: ResMut<super::windows::Shown>,
) {
    for event in standing(SESSION, !switches.0.spellbook) {
        news.game(event);
    }
    state.preview(switches.0.bank);
    shown.open(super::windows::WindowId::Inventory);
    if switches.0.bank {
        shown.open(super::windows::WindowId::Bank);
    }
}

/// Scribes fourteen spells, memorizes eight and starts two effects, then
/// opens the book.
fn spellbook(news: Res<News>, mut shown: ResMut<super::windows::Shown>) {
    let mut book = eq_client_core::SpellBook::default();
    for slot in 0..14 {
        book.apply(&eq_client_core::SpellUpdate::Slot {
            slot,
            spell_id: slot + 1,
            mode: 0,
        });
    }
    let buff = |spell_id| eq_client_core::Buff {
        spell_id,
        caster_level: 1,
        effect_type: 2,
        bard_modifier: 10,
        duration_ticks: 5,
        counters: 0,
        caster_id: 0,
    };
    news.game(WorldEvent::SpellBook(book));
    news.game(WorldEvent::BuffSnapshot(vec![
        Some(buff(202)),
        None,
        Some(buff(200)),
    ]));
    for slot in 0..8 {
        news.game(WorldEvent::Spell(eq_client_core::SpellUpdate::Slot {
            slot,
            spell_id: slot + 1,
            mode: 1,
        }));
    }
    shown.open(super::windows::WindowId::Spellbook);
}

/// The preview's one admission.
const SESSION: u64 = 1;
/// The preview's corpse and merchant, as spawns.
const CORPSE: u16 = 101;
const MERCHANT: u16 = 102;

/// Opens the loot, merchant and trade windows the preview asks for, with
/// synthetic items.
fn trade(
    news: Res<News>,
    switches: Res<Switches>,
    mut online: ResMut<super::online::OnlineState>,
    real: crate::real_clock::RealClock,
) {
    let Some(preview) = switches.0.trade else {
        return;
    };
    let tell = |online: &mut super::online::OnlineState, event| {
        online.tell(
            &eq_client_core::WorldUpdate::Game(event),
            real.now(),
            &eq_client_core::world::NoSpells,
        );
    };
    // A window names its corpse or merchant as the player saw it on opening,
    // so each is there just that long and never drawn.
    let named = |id, name: &str| {
        WorldEvent::Spawns(vec![eq_client_core::SpawnState {
            name: name.into(),
            ..synthetic(id, 1, 0.0, WorldPosition::default())
        }])
    };
    if preview.opens(TradePreview::Merchant) {
        tell(&mut online, named(MERCHANT, "Preview merchant"));
        // The merchant opens as the server's answer opens it.
        tell(
            &mut online,
            WorldEvent::Merchant(MerchantUpdate::Opened {
                merchant_id: MERCHANT,
                accepted: true,
                rate: 1.0,
            }),
        );
        tell(&mut online, WorldEvent::Despawn(MERCHANT));
    }
    if preview.opens(TradePreview::Loot) {
        tell(&mut online, named(CORPSE, "a preview rat"));
        online.open_loot(CORPSE);
        tell(&mut online, WorldEvent::Despawn(CORPSE));
    }
    // The inventory opens with each of the windows.
    if !switches.0.inventory {
        for event in standing(SESSION, !switches.0.spellbook) {
            news.game(event);
        }
    }
    let items = items();
    if preview.opens(TradePreview::Loot) {
        loot(&news, &items);
    }
    if preview.opens(TradePreview::Merchant) {
        for (item, slot) in items.iter().skip(3).cloned().zip(1u32..) {
            news.game(WorldEvent::Merchant(MerchantUpdate::Item(Box::new(
                MerchantItem {
                    slot,
                    price: slot * 137,
                    quantity: 0,
                    item,
                },
            ))));
        }
    }
    if preview.opens(TradePreview::Trade) {
        // The trader stands beside the player, so both can be told apart.
        let mut trader = online
            .world()
            .player()
            .map(|player| player.position)
            .unwrap_or_default();
        trader.x += 8.0;
        exchange(&news, trader, items);
    }
}

/// Lists three items on the preview's corpse.
fn loot(news: &News, items: &[InventoryItem]) {
    news.game(WorldEvent::Loot(LootUpdate::Opened {
        response: LootResponse::Normal,
        coins: Coins::default(),
    }));
    for (item, place) in items.iter().take(3).zip(0u16..) {
        let mut item = item.clone();
        // The server's slot for the place, as the Titanium wire numbers them.
        item.slot = InventorySlot(22 + i32::from(place));
        news.game(WorldEvent::Loot(LootUpdate::Item {
            place,
            item: Box::new(item),
        }));
    }
    news.game(WorldEvent::Loot(LootUpdate::Listed { corpse_id: CORPSE }));
}

/// Has a synthetic player at `trader` offer two items and some coins.
fn exchange(news: &News, trader: WorldPosition, items: Vec<InventoryItem>) {
    news.game(WorldEvent::Spawns(vec![eq_client_core::SpawnState {
        body_type: None,
        name: "Preview_Trader000".into(),
        kind: SpawnKind::Player,
        ..synthetic(5, 1, 0.0, trader)
    }]));
    news.game(WorldEvent::Exchange(ExchangeUpdate::Taken { from: 5 }));
    for (index, item) in [0, 2].into_iter().zip(items) {
        news.game(WorldEvent::Exchange(ExchangeUpdate::Offered {
            index,
            item: Box::new(item),
        }));
    }
    news.game(WorldEvent::CoinsElsewhere {
        cursor: Coins::default(),
        bank: Coins::default(),
        given: Coins::default(),
        offered: Coins {
            gold: 3,
            silver: 5,
            ..Coins::default()
        },
    });
    news.game(WorldEvent::Exchange(ExchangeUpdate::Accepted { by: 5 }));
}

/// Says a line on each channel, one of them with an item link.
fn chat(news: Res<News>) {
    for line in chat_lines() {
        news.tell(WorldUpdate::Chat(line));
    }
}

/// Moves three synthetic spawns around the player: a player who sits,
/// ducks and stands, and two creatures circling; the player stands wherever
/// the viewer moved them.
///
/// The viewer walks its own player and has already drawn the step, so the
/// world takes the step here, as the player's accepted move. Sent as news, a
/// server's position would be a correction, and an accepted move would be
/// played over the step the viewer takes next.
fn entities(
    news: Res<News>,
    (time, real): (Res<Time>, super::real_clock::RealClock),
    mut online: ResMut<super::online::OnlineState>,
    players: Query<&Transform, With<Player>>,
    surface: Res<TerrainSurface>,
) {
    let Ok(standing) = players.single() else {
        return;
    };
    let origin = viewer_position(standing);
    if let Some(session_id) = online.world().session_id()
        && online.world().player().map(|player| player.position) != Some(origin)
    {
        let walked = WorldEvent::MotionAnswer(Admitted {
            session_id,
            event: MotionAnswer::Sent {
                created: real.now(),
                position: origin,
                refused: None,
            },
        });
        online
            .world
            .apply(&WorldUpdate::Game(walked), real.now(), &NoSpells);
    }
    for (id, race, offset, size) in [(2u16, 1, 0.0, 0.0), (3, 42, 2.1, 2.5), (4, 54, 4.2, 6.0)] {
        let phase = time.elapsed_secs() % 18.0;
        let angle = if id == 2 && phase < 12.0 {
            0.0
        } else {
            time.elapsed_secs() * 0.25 + offset
        };
        let mut p = origin;
        let radius = if id == 2 { 6.0 } else { 14.0 };
        p.x += angle.cos() * radius;
        p.y += angle.sin() * radius;
        let height = if size > 0.0 { size } else { 6.0 };
        let [x, _, z] = render_position(p);
        p.z = surface
            .height_below(x, z, origin.z + 10.0)
            .unwrap_or(origin.z - height * 0.5)
            + height * 0.5;
        p.heading = (-angle).rem_euclid(std::f32::consts::TAU) / std::f32::consts::TAU * 512.0;
        // A spawn appears once, then only moves, so it is not drawn again.
        news.game(if online.world().spawn(id).is_none() {
            WorldEvent::Spawns(vec![synthetic(id, race, size, p)])
        } else {
            WorldEvent::Position {
                spawn_id: id,
                position: p,
                velocity: [0.0; 3],
                forward: 0.0,
                turn: 0.0,
            }
        });
        if id == 2 {
            let posture = if phase < 6.0 {
                eq_client_core::PostureState::Sitting
            } else if phase < 12.0 {
                eq_client_core::PostureState::Ducking
            } else {
                eq_client_core::PostureState::Standing
            };
            news.game(WorldEvent::Posture {
                spawn_id: id,
                posture,
            });
        }
    }
}

/// One of the synthetic spawns: spawn 2 a player, the rest creatures.
fn synthetic(id: u16, race: u32, size: f32, position: WorldPosition) -> eq_client_core::SpawnState {
    eq_client_core::SpawnState {
        body_type: None,
        class: None,
        spawn_id: id,
        name: format!("Synthetic {id}"),
        kind: if id == 2 {
            SpawnKind::Player
        } else {
            SpawnKind::Npc
        },
        race,
        gender: 0,
        position,
        velocity: [0.0; 3],
        forward: 0.0,
        walk_speed: 0.0,
        run_speed: 0.0,
        size,
        invisible: false,
        appearance: eq_client_core::outfit::Appearance::default(),
        level: 0,
        listing: eq_client_core::listing::Listing::default(),
        name_parts: eq_client_core::names::NameParts::default(),
        pet_owner: None,
        hp_percent: None,
        posture: None,
    }
}

/// The preview's chat: a synthetic line on each channel, spoken by
/// "Preview" where a player speaks, and the game's own lines and an emote
/// whole, as a server sends them; the auction names an item by link.
pub(crate) fn chat_lines() -> Vec<eq_client_core::chat::ChatLine> {
    use eq_client_core::chat::{ChannelName, ChatLine, Message};
    [
        (
            ChannelName::System,
            "Offline preview - these are synthetic messages.",
        ),
        (
            ChannelName::Guild,
            "Meet by the tunnel when everyone is ready.",
        ),
        (ChannelName::Group, "Ready when you are."),
        (
            ChannelName::Auction,
            "WTS Fine Steel Long Sword - send a tell.",
        ),
        (ChannelName::Ooc, "Anyone heading toward the inn?"),
        (ChannelName::Tell, "I will wait here."),
        (ChannelName::Emote, "Preview waves hello."),
    ]
    .into_iter()
    .map(|(channel, text)| ChatLine {
        channel,
        message_type: None,
        tongue: None,
        sender: (!matches!(channel, ChannelName::System | ChannelName::Emote))
            .then(|| "Preview".into()),
        target: None,
        source: eq_client_core::chat::Source::Server,
        message: Message {
            message: None,
            message_hex: None,
            text: text.into(),
            item_links: if channel == ChannelName::Auction {
                let label = "Fine Steel Long Sword";
                let start = text.find(label).unwrap_or_default();
                vec![eq_client_core::ItemLink {
                    body: format!("00002A{}1234ABCD", "0".repeat(31)),
                    text: label.into(),
                    item_id: 42,
                    start: 0,
                    end: 0,
                    text_start: start,
                    text_end: start + label.len(),
                }]
            } else {
                vec![]
            },
        },
    })
    .collect()
}

/// The preview's items: a sword, two bags, arrows, rations, bandages, a
/// lantern and a bank item. Tests use them as ordinary items too.
pub(crate) fn items() -> Vec<InventoryItem> {
    use eq_client_core::ItemDetails;
    let mut items = Vec::new();
    for (slot, id, name, count, bag) in [
        (13, 1, "Preview sword", None, 0),
        (22, 2, "Preview backpack", None, 8),
        (23, 7, "Preview satchel", None, 10),
        (261, 8, "Preview arrows", Some(50), 0),
        (251, 3, "Preview rations", Some(20), 0),
        (252, 4, "Preview bandages", Some(7), 0),
        (30, 5, "Preview lantern", None, 0),
        (2000, 6, "Preview bank item", None, 0),
    ] {
        items.push(InventoryItem {
            activation: eq_client_core::inventory::ItemActivation::default(),
            scroll_spell: None,
            book: None,
            rules: eq_client_core::inventory::ItemPlacement {
                stack_size: if id == 8 { 100 } else { 20 },
                size: 1,
                bag_size: 4,
                item_type: if id == 8 { 27 } else { 0 },
                ..default()
            },
            slot: InventorySlot(slot),
            stack_count: count,
            charges: 0,
            bag_slots: bag,
            augments: Default::default(),
            details: ItemDetails {
                base_held_model: None,
                equipment: None,
                bonuses: None,
                id,
                name: name.into(),
                lore: String::new(),
                weight_tenths: 10,
                slots: if id == 1 {
                    1 << 13
                } else if id == 8 {
                    1 << 21
                } else {
                    0
                },
                classes: u32::MAX,
                races: u32::MAX,
                flags: Vec::new(),
                stats: Vec::new(),
                price: None,
                icon: Some(match id {
                    2 => 557,
                    7 => 539,
                    3 => 537,
                    4 => 538,
                    8 => 598,
                    _ => 519,
                }),
            },
        });
    }
    items
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_viewers_own_walk_is_never_a_server_correction() {
        use super::super::online::{OnlineState, testing};
        use bevy::ecs::system::RunSystemOnce;
        use std::time::Instant;

        let start = WorldPosition::default();
        let mut online = OnlineState::new(false);
        testing::admit(&mut online, 1, player(start, [None; 8]));
        testing::connect(&mut online, true);
        let (sender, receiver) = std::sync::mpsc::sync_channel(64);
        let mut world = World::new();
        world.insert_resource(News(sender));
        world.insert_resource(online);
        world.insert_resource(TerrainSurface(Vec::new()));
        world.init_resource::<Time>();
        let viewer = world.spawn((Player, Transform::default())).id();

        // Standing still, then walked and turned, then still again.
        let walked = Vec3::new(3.0, 1.0, -8.0);
        for (at, heading) in [(Vec3::ZERO, 0.0), (walked, 128.0), (walked, 128.0)] {
            let yaw = eq_client_core::render_heading(heading);
            *world.get_mut(viewer).unwrap() =
                Transform::from_translation(at).with_rotation(Quat::from_rotation_y(yaw));
            world.run_system_once(entities).unwrap();
            let mut online = world.resource_mut::<OnlineState>();
            for update in receiver.try_iter() {
                let changes = online.world.apply(&update, Instant::now(), &NoSpells);
                assert_eq!(changes.placed, None, "{update:?}");
            }
            let shown = online.world().player().unwrap().position;
            assert_eq!(shown, world_position(at.to_array(), shown.heading));
            let off = (shown.heading - heading + 256.0).rem_euclid(512.0) - 256.0;
            assert!(off.abs() < 0.01, "faces {} not {heading}", shown.heading);
        }
    }

    /// A zone whose least and greatest clip are the same draws as far at any
    /// Far Clip Plane setting, as the program does.
    #[test]
    fn the_previewed_zone_keeps_both_its_clip_distances() {
        use super::super::online::{OnlineState, testing};
        use std::time::Instant;

        let mut online = OnlineState::new(false);
        testing::admit(&mut online, 1, player(WorldPosition::default(), [None; 8]));
        let update = WorldUpdate::Game(WorldEvent::ZoneDescription(header([175.0, 175.0])));
        online.world.apply(&update, Instant::now(), &NoSpells);
        let world = online.world();
        assert_eq!(
            (world.min_clip(), world.far_clip()),
            (Some(175.0), Some(175.0))
        );
        let falls = eq_client_assets::falls::TITANIUM;
        assert_eq!(falls.zone_gravity(header([0.0; 2]).gravity), falls.gravity);
    }

    /// The windows find their places over several frames, some of them drawn
    /// late. What the preview opens comes after that, once.
    #[test]
    fn the_preview_opens_its_windows_once_the_others_stand_still() {
        use super::super::online::{OnlineState, testing};

        let mut app = App::new();
        app.insert_resource(OnlineState::new(false))
            .init_resource::<Time>()
            .init_resource::<Opening>()
            .add_systems(Update, wait_for_places);
        let step = |app: &mut App, milliseconds| {
            app.world_mut()
                .resource_mut::<Time>()
                .advance_by(Duration::from_millis(milliseconds));
            app.update();
            *app.world().resource::<Opening>()
        };
        let window = |app: &mut App| {
            let node = ComputedNode {
                size: Vec2::splat(50.0),
                ..default()
            };
            app.world_mut()
                .spawn((
                    super::super::windows::Frame::default(),
                    UiGlobalTransform::default(),
                    node,
                    InheritedVisibility::VISIBLE,
                ))
                .id()
        };
        let first = window(&mut app);
        for _ in 0..30 {
            assert_eq!(step(&mut app, 100), Opening::Waiting, "no player yet");
        }
        let mut online = app.world_mut().resource_mut::<OnlineState>();
        testing::admit(&mut online, 1, player(WorldPosition::default(), [None; 8]));
        for at in 0u8..30 {
            *app.world_mut().get_mut(first).unwrap() =
                UiGlobalTransform::from_xy(f32::from(at) + 1.0, 0.0);
            assert_eq!(step(&mut app, 100), Opening::Waiting, "it still moves");
        }
        for _ in 0..3 {
            assert_eq!(step(&mut app, 400), Opening::Waiting, "too few frames");
        }
        window(&mut app);
        for _ in 0..10 {
            assert_eq!(step(&mut app, 100), Opening::Waiting, "one more came");
        }
        assert_eq!(step(&mut app, 100), Opening::Now);
        for _ in 0..30 {
            assert_eq!(step(&mut app, 100), Opening::Done, "only once");
        }
    }

    #[test]
    fn a_named_trade_preview_opens_only_its_window() {
        let windows = [
            TradePreview::Loot,
            TradePreview::Merchant,
            TradePreview::Trade,
        ];
        assert!(
            windows
                .iter()
                .all(|&window| TradePreview::All.opens(window))
        );
        for named in windows {
            for window in windows {
                assert_eq!(named.opens(window), named == window);
            }
        }
    }

    #[test]
    fn the_viewers_position_faces_the_way_it_stands() {
        for heading in [0.0, 128.0, 256.0, 440.0] {
            let standing = Transform::from_rotation(Quat::from_rotation_y(
                eq_client_core::render_heading(heading),
            ));
            let turned = (viewer_position(&standing).heading - heading).rem_euclid(512.0);
            assert!(turned.min(512.0 - turned) < 0.01, "{heading}: {turned}");
        }
    }

    #[test]
    fn a_named_weather_holds_steady_and_the_sequence_clears() {
        let late = Duration::from_secs(60);
        assert_eq!(
            WeatherPreview::LightRain.at(late),
            Weather::Rain { intensity: 20 }
        );
        assert_eq!(
            WeatherPreview::HeavyRain.at(late),
            Weather::Rain { intensity: 90 }
        );
        assert_eq!(
            WeatherPreview::Snow.at(late),
            Weather::Snow { intensity: 70 }
        );
        let sequence = |secs| WeatherPreview::Sequence.at(Duration::from_secs(secs));
        assert_eq!(sequence(0), WeatherPreview::LightRain.at(late));
        assert_eq!(sequence(5), WeatherPreview::HeavyRain.at(late));
        assert_eq!(sequence(9), WeatherPreview::Snow.at(late));
        assert_eq!(sequence(12), Weather::Clear);
    }
}
