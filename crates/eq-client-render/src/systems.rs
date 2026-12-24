//! Presentation resources and explicit frame-order contracts.
//! Keep shared-input and deferred-entity ordering visible at this composition boundary.
use crate::{
    abilities, buffs, capture_request, character, character_create, character_select, chat, clicks,
    coins, combat, combat_text, confirm, contacts, daylight, doors, entities, escape, give, ground,
    group, guild, hud, interact, inventory, item_models, items, keys, login, logs, map, motion,
    names, navigation, navmesh_prebuild, notices, offline_walk, online, options, orbit_camera,
    outbox, outfit, paperdoll, pet, profile_files, projectiles, raid, reading, resources,
    select_preview, sharing, sheets, skills, skin, skinned, sounds, speed, spell_effects,
    spell_icons, spellbook, status_box, surname, target, tooltip, tracking, trade, tradeskills,
    training, translocate, weather, whereabouts, who, windows, zone_audio,
};
use bevy::{
    ecs::schedule::{InternedScheduleLabel, ScheduleLabel, SingleThreadedExecutor},
    prelude::*,
};
pub(crate) use eq_client_state::{InputPhase, Slot, Stage};
use keys::{Holder, Keyboard};
/// Starts the presentation state (HUD, windows, chat, targeting, inventory,
/// trade, combat and motion) empty: every resource the windows keep, in one
/// list that the tests' app starts from too.
pub(super) fn init_presentation(app: &mut App) {
    configure_input(app);
    crate::window_size::protect(app);
    crate::camera::shake::install(app);
    // Use the selected installation's bindings, or the Titanium fallback offline.
    let keys = app
        .world()
        .get_resource::<crate::ViewerSettings>()
        .map_or_else(keys::KeyMap::default, |settings| {
            keys::KeyMap::for_settings(&settings.0)
        });
    app.insert_resource(keys::bindings::Bindings::with_installed(keys.clone()))
        .insert_resource(keys);
    app.init_resource::<spell_effects::SpellParticles>()
        .init_resource::<spell_effects::ambient::Environment>()
        .init_resource::<spell_effects::actor::HeldEffects>()
        .init_resource::<sounds::Sounds>()
        .init_resource::<zone_audio::ZoneAudio>()
        .init_resource::<crate::marquee::Banners>()
        .init_resource::<doors::Hinges>()
        .init_resource::<doors::LiftReach>()
        .init_resource::<crate::carriers::Scene>()
        .init_resource::<options::OptionsState>()
        .init_resource::<options::MovementSync>()
        .init_resource::<logs::ChatLog>()
        .init_resource::<hud::HudState>()
        .init_resource::<hud::GemPress>()
        .init_resource::<buffs::BuffPress>()
        .init_resource::<crate::spell_info::Gesture>()
        .init_resource::<hud::action_bar::ActionRequests>()
        .init_resource::<combat_text::CombatText>()
        .init_resource::<weather::Field>()
        .init_resource::<weather::Cover>()
        .init_resource::<crate::breath::State>()
        .init_resource::<trade::TradeState>()
        .init_resource::<escape::Escape>()
        .init_resource::<escape::TargetClear>()
        .init_resource::<windows::pointer::Wheel>()
        .init_resource::<skin::UiSkin>()
        .init_resource::<hud::hotbar::Bindings>()
        .init_resource::<hud::hotbar::Files>()
        .init_resource::<hud::hotbar::scripts::Runs>()
        .init_resource::<crate::script::RunControl>()
        .init_resource::<crate::script::RunStatus>()
        .init_resource::<abilities::Choices>()
        .init_resource::<abilities::choices::Files>()
        .init_resource::<abilities::picker::Picker>()
        .init_resource::<crate::socials::State>()
        .init_resource::<hud::hotbar::carry::Presses>()
        .init_resource::<target::ScenePointer>()
        .init_resource::<hud::hotbar::carry::Carry>()
        .init_resource::<spellbook::BookView>()
        .init_resource::<spellbook::BookSelection>()
        .init_resource::<spellbook::BookHand>()
        .init_resource::<spellbook::sets::Sets>()
        .init_resource::<sheets::Sheets>()
        .insert_resource(crate::window_skins::all())
        .init_resource::<skinned::Screens>()
        .init_resource::<skinned::CursorLook>()
        .init_resource::<skinned::Skinned>()
        .init_resource::<skinned::Tabs>()
        .init_resource::<skinned::looks::Looks>()
        .init_resource::<crate::viewport::State>()
        .init_resource::<chat::ChatState>()
        .init_resource::<eq_client_state::asks::Asks>()
        .insert_resource(crate::slash_commands::all())
        .init_resource::<chat::ChatLook>()
        .init_resource::<profile_files::Profile>()
        .init_resource::<crate::dialogs::note::Notes>()
        .init_resource::<notices::Lines>()
        .init_resource::<items::ItemState>()
        .init_resource::<inventory::InventoryState>()
        .init_resource::<motion::Controls>()
        .init_resource::<crate::camera::MouseLook>()
        .init_resource::<crate::camera::MouseAim>()
        .init_resource::<entities::NearbyEntities>()
        .init_resource::<names::NameTags>()
        .init_resource::<item_models::ItemLibrary>()
        .init_resource::<projectiles::Flights>()
        .init_resource::<outfit::Wardrobe>()
        .init_resource::<eq_client_world::zone::Warmup>()
        .init_resource::<select_preview::Preview>()
        .init_resource::<select_preview::History>()
        .init_resource::<windows::DragState>()
        .init_resource::<windows::Layouts>()
        .init_resource::<windows::Shown>()
        .init_resource::<windows::Stack>()
        .init_resource::<windows::menu::Menu>()
        .init_resource::<keys::Typing>()
        .init_resource::<keys::presses::Presses>()
        .init_resource::<crate::window_mode::Windowed>()
        .init_resource::<crate::window_mode::Asked>()
        .init_resource::<character_create::Editor>()
        .init_resource::<confirm::Asked>()
        .init_resource::<login::FrontEnd>()
        .init_resource::<login::LoginLook>()
        .init_resource::<crate::login_scene::LoginScene>()
        .init_resource::<eq_client_world::daylight::StagedSky>();
    // A feature that registers itself keeps its own state beside its systems.
    for state in FEATURE_STATE {
        state(app);
    }
}

/// The state of every feature that registers itself as a plugin. The tests
/// of the windows start from this state without the features' systems.
const FEATURE_STATE: [fn(&mut App); 16] = [
    crate::bandolier::state,
    clicks::state,
    contacts::state,
    crate::corpses::state,
    crate::options_windows::state,
    guild::state,
    map::state,
    crate::purchases::state,
    raid::state,
    reading::state,
    crate::report_windows::state,
    surname::state,
    crate::task_journal::state,
    crate::task_offer::state,
    crate::text_entry::state,
    training::state,
];

/// The features that register themselves: each adds its systems to the
/// [`Slot`]s of the frame instead of the listing in [`schedule`].
pub(super) fn features(app: &mut App) {
    // The commands the chat notes, in the order the listing held them.
    app.add_plugins((
        who::WhoPlugin,
        whereabouts::WhereaboutsPlugin,
        crate::motd::MotdPlugin,
        crate::reports::ReportsPlugin,
        crate::fastdrop::FastdropPlugin,
        crate::slash::SlashPlugin,
        crate::shield::ShieldPlugin,
        crate::corpses::CorpsesPlugin,
        crate::chat_channels::ChatChannelsPlugin,
        crate::languages::LanguagesPlugin,
        contacts::ContactsPlugin,
        sharing::SharingPlugin,
        surname::SurnamePlugin,
        crate::targeted::TargetedPlugin,
        crate::key_lines::KeyLinesPlugin,
    ));
    app.add_plugins((
        crate::output_file::OutputFilePlugin,
        crate::key_commands::KeyCommandsPlugin,
        crate::screenshot_key::ScreenshotKeyPlugin,
        crate::safe_lock::SafeLockPlugin,
    ));
    // The windows.
    app.add_plugins((
        crate::combat_abilities::CombatAbilitiesPlugin,
        give::GivePlugin,
        group::GroupPlugin,
        guild::GuildPlugin,
        map::MapPlugin,
        pet::PetPlugin,
        crate::purchases::PurchasesPlugin,
        raid::RaidPlugin,
        reading::ReadingPlugin,
        crate::report_windows::ReportWindowsPlugin,
        skills::SkillsPlugin,
        tracking::TrackingPlugin,
        tradeskills::TradeskillsPlugin,
        training::TrainingPlugin,
    ));
    app.add_plugins((
        crate::task_journal::TaskJournalPlugin,
        crate::task_offer::TaskOfferPlugin,
        crate::bandolier::BandolierPlugin,
        crate::text_entry::TextEntryPlugin,
    ));
    crate::alarm::install(app);
    crate::bazaar::install(app);
    crate::story::install(app);
    crate::help::install(app);
    crate::tips::install(app);
    crate::player_notes::install(app);
    crate::zone_ways::install(app);
    crate::file_window::install(app);
    crate::face_pick::install(app);
    crate::music_player::install(app);
    app.add_systems(
        Update,
        (crate::view_words::answer, crate::commands::help::answer).in_set(crate::Slot::Answers),
    );
    // The systems that keep a place between two of the listing's own.
    app.add_plugins((
        crate::unconscious::UnconsciousPlugin,
        crate::poison_wait::PoisonWaitPlugin,
        crate::emotes::EmotesPlugin,
        crate::disciplines::DisciplinesPlugin,
        crate::cast_loot::CastLootPlugin,
        weather::WeatherPlugin,
    ));
    app.add_plugins((
        crate::dialogs::DialogsPlugin,
        buffs::BuffsPlugin,
        logs::LogsPlugin,
        crate::window_mode::WindowModePlugin,
        character_create::CharacterCreatePlugin,
        speed::SpeedPlugin,
        navigation::NavigationPlugin,
        tooltip::TooltipPlugin,
        coins::CoinsPlugin,
        interact::InteractPlugin,
    ));
}

/// The scene's and the sound's features that register themselves. Each
/// keeps its place between two systems of the listing in [`schedule`], or
/// of another of these plugins.
pub(super) fn scene(app: &mut App) {
    app.add_plugins((
        crate::gpu_assets::AnimationPlugin,
        daylight::DaylightPlugin,
        crate::rich_light::RichLightPlugin,
        spell_effects::SpellEffectsPlugin,
        sounds::SoundsPlugin,
        zone_audio::ZoneAudioPlugin,
        names::NamesPlugin,
    ));
}

/// Orders world reduction before scene reconciliation, then text entry before
/// routing and gameplay input, and finally presentation. The chained groups
/// also serialize shared focus/consumption and deferred entity changes. Keep
/// those edges when extracting feature registration. One thread doesn't make
/// them spare: without an edge, an unrelated change can swap two systems.
#[allow(
    clippy::too_many_lines,
    reason = "one declarative listing of every system in its stage"
)]
pub(super) fn schedule(app: &mut App) {
    app.add_systems(
        PreUpdate,
        keys::presses::capture.in_set(InputPhase::Presses),
    );
    configure_stages(app);
    app.add_systems(
        Update,
        (
            (
                online::carry_as,
                receive_world(),
                online::leave,
                online::report_bleed_out,
                login::watch,
                online::tick,
                select_preview::remember,
                select_preview::start_on_last_played,
            )
                .chain()
                .in_set(Stage::Receive),
            (
                crate::options_windows::pack_refresh::poll
                    .run_if(resource_exists::<crate::options_windows::pack_refresh::Pending>),
                item_models::poll,
                item_models::refresh,
                outfit::poll_materials,
                entities::reconcile,
                entities::interpolate,
                crate::lighting::update,
                character::lie,
                doors::reconcile,
                doors::report_radii,
                crate::carriers::reconcile,
                crate::posture::refresh,
                ground::reconcile,
                projectiles::update,
                hud::spell_visibility,
                // Before the character list's own scene, which may replace it.
                crate::login_scene::watch,
                crate::login_scene::run,
                select_preview::show,
                select_preview::turn,
            )
                .chain()
                .in_set(Stage::Scene),
            (
                (
                    keys::bindings::persist,
                    keys::bindings::reload,
                    keys::bindings::capture.in_set(Keyboard::Claims(Holder::Rebinding)),
                )
                    .chain(),
                login::claim.in_set(Keyboard::Claims(Holder::Login)),
                windows::pointer::wheel,
                // A scrollbar's press scrolls its box as the wheel does.
                skinned::scrollbar::scroll,
                (
                    map::search_focus.in_set(Keyboard::Claims(Holder::MapSearch)),
                    crate::options_windows::color_picker::focus
                        .in_set(Keyboard::Claims(Holder::ColorHex)),
                )
                    .chain(),
                spellbook::sets::follow,
                (
                    spellbook::search::focus.in_set(Keyboard::Claims(Holder::SpellSearch)),
                    crate::guild::notes::focus.in_set(Keyboard::Claims(Holder::GuildNote)),
                )
                    .chain(),
                spellbook::search::capture.before(Keyboard::Claims(Holder::MapLabel)),
                chat::drag_tabs,
                chat::input.in_set(Keyboard::Line),
                chat::capture.after(Keyboard::Reads(Holder::Script)),
                keys::carry::take,
                (
                    spellbook::search::input.in_set(Keyboard::Reads(Holder::SpellSearch)),
                    crate::guild::notes::edit.in_set(Keyboard::Reads(Holder::GuildNote)),
                )
                    .chain(),
                spellbook::search::refresh,
                navigation::update,
                login::depart,
                inventory::quantity::type_amount.in_set(Keyboard::Reads(Holder::Quantity)),
                (
                    (
                        crate::options_windows::color_picker::manage,
                        crate::options_windows::color_picker::edit_hex,
                    )
                        .chain()
                        .in_set(Keyboard::Reads(Holder::ColorHex)),
                    map::search_input.in_set(Keyboard::Reads(Holder::MapSearch)),
                )
                    .chain(),
            )
                .chain()
                .in_set(Stage::Typing),
            (
                (
                    crate::socials::prepare,
                    crate::socials::page::turn,
                    crate::socials::page::pickables,
                )
                    .chain(),
                hud::hotbar::prepare,
                hud::hotbar::page::input,
                crate::escape_route::route.in_set(escape::Routed),
                hud::hotbar::carry::route,
                map::navigate,
                crate::spell_info::input,
            )
                .chain()
                .in_set(Stage::Route),
        ),
    )
    .add_systems(
        Update,
        (
            options::tell_choices,
            (items::input, chat::links::input, chat::loot_links::click).chain(),
            (inventory::input, inventory::destruction::input).chain(),
            inventory::colors::input,
            (
                target::input.before(inventory::ground_drop::input),
                target::aim,
            )
                .chain(),
            (inventory::auto::run, abilities::choices::persist).in_set(Slot::Answers),
            (combat::input, combat::idle_swings).chain(),
            (
                trade::loot_range::input,
                trade::input,
                trade::no_drop::confirm,
                trade::no_drop::command,
            )
                .chain(),
            // Consume the drop answer in the click's frame, including the
            // last input of an unfocused script.
            (
                confirm::settle,
                confirm::buttons,
                inventory::ground_drop::input,
            )
                .chain()
                .in_set(Slot::Buttons),
            (
                (
                    abilities::picker::right_click,
                    abilities::input,
                    crate::combat_abilities::input,
                    crate::purchases::input,
                    abilities::picker::choose,
                    abilities::picker::window,
                )
                    .chain(),
                (
                    crate::chat::slash_buttons::press,
                    crate::actions_window::press,
                )
                    .chain(),
            ),
            hud::actions,
            // A song broken off for an item is sung again as a melody's step.
            (inventory::song_break, hud::melody::melody)
                .chain()
                .after(hud::actions),
            (
                hud::hotbar::update,
                hud::hotbar::scripts::input,
                (crate::socials::page::press, crate::socials::update)
                    .chain()
                    .after(hud::actions)
                    .after(crate::actions_window::press),
                hud::hotbar::persist,
            )
                .chain(),
            hud::hotbar::item_actions,
            (
                // A book the player stands up from closes before it draws.
                spellbook::seat,
                (
                    spellbook::update,
                    spellbook::book_clicks,
                    spellbook::say_book_lines,
                ),
            )
                .chain(),
            (
                // Which login screens show decides which take the presses.
                (
                    login::read_look,
                    (login::form, login::worlds, login::light),
                    (
                        crate::texture_cache::press,
                        crate::texture_cache::update.before(login::quit),
                    )
                        .chain()
                        .run_if(resource_exists::<crate::texture_cache::Preference>),
                    navmesh_prebuild::run_batch(),
                )
                    .chain(),
                (
                    character_select::update,
                    character_select::names,
                    login::quit,
                )
                    .chain(),
            ),
            (chat::close_groups, windows::input).chain(),
            (
                crate::camera::toggle_free,
                crate::camera::turn,
                offline_walk::move_player,
                options::toggle,
                crate::options_windows::pack_options::update,
                options::step_filters,
                liquid_and_movement(),
                spellbook::sets::ui::input,
            )
                .chain(),
        )
            .chain()
            .in_set(Stage::Input),
    )
    .add_systems(
        Update,
        (
            (
                // The inventory shows in the frame that draws the window it
                // opens with.
                (inventory::alongside::follow, inventory::update).chain(),
                inventory::feedback,
                inventory::hover,
                (skinned::cursor_look, inventory::cursor::update).chain(),
                (chat::follow_options, chat::look).chain(),
                items::update,
                items::hover,
                target::update,
                combat::target_color,
                trade::present,
                (
                    login::login_screen,
                    login::worlds_screen,
                    login::follow_highlight,
                )
                    .chain(),
                (
                    motion::interpolate,
                    (crate::camera::fly_camera, crate::camera::look_keys).chain(),
                    (select_preview::orbit_input, orbit_camera).chain(),
                    crate::camera::show_player,
                )
                    .chain()
                    .in_set(Slot::Camera),
                status_box::update_hud,
                // Opens the give, quantity and training windows before their
                // frames are drawn.
                (
                    inventory::quantity::window,
                    (translocate::decline_unasked, confirm::window).chain(),
                )
                    .in_set(Slot::Opening),
            )
                .chain(),
            (
                resources::update,
                hud::update,
                (crate::spell_gems::refresh, hud::spell_details).chain(),
                hud::key_help,
                target::key_help,
                hud::hotbar::item_artwork,
                (
                    hud::hotbar::presentation,
                    hud::hotbar::scripts::presentation,
                    hud::hotbar::fit_words,
                )
                    .chain(),
                spellbook::scribe_presentation,
                (
                    (
                        spell_icons::update,
                        crate::spell_gems::pieces.after(crate::spell_gems::refresh),
                    )
                        .chain(),
                    (options::tell_session, options::corpse_auto_consent).chain(),
                    outfit::tell_model,
                ),
                (inventory::say_refusals, chat::refusals::show).chain(),
                (hud::action_bar::cast_window, hud::action_bar::update),
                (crate::item_slots::frames, abilities::picker::frame).in_set(Slot::Frames),
                (
                    chat::reconcile,
                    skinned::apply,
                    (chat::sync_tabs, chat::refresh).chain(),
                    map::ensure_window,
                    skinned::place_own,
                    skinned::looks::load,
                    skinned::looks::lock,
                    skinned::looks::dress,
                )
                    .chain(),
                (
                    crate::breath::fallback,
                    (crate::readouts::show, crate::readouts::tint_boxes),
                )
                    .chain(),
                (
                    crate::actions_window::show,
                    skinned::stand.after(hud::hotbar::scripts::presentation),
                    skinned::buttons,
                )
                    .chain(),
                // A choice is taken before any window is filled, so each
                // shows it in the click's frame.
                (skinned::drop_downs, skinned::open_lists).chain(),
                (
                    (
                        (
                            skinned::slide,
                            crate::options_windows::color_picker::pick,
                            (
                                crate::options_windows::color_picker::present,
                                crate::options_windows::color_picker::show_swatches,
                            )
                                .chain(),
                        )
                            .chain(),
                        skinned::light_choices,
                        skinned::show_sliders,
                        options::show_filters,
                        (
                            inventory::quantity::slide.in_set(skinned::Slid),
                            inventory::quantity::show_amount,
                        )
                            .chain(),
                        skinned::show_choices,
                        (
                            crate::options_windows::fill_keys,
                            crate::options_windows::option_lists::update,
                            crate::options_windows::card_features::fill,
                        )
                            .chain(),
                        abilities::picker::fill,
                        (confirm::show, confirm::faces).chain(),
                        skinned::rewind,
                    )
                        .in_set(Slot::Fill),
                    (
                        crate::item_slots::contents,
                        crate::item_slots::theirs,
                        crate::item_slots::loot,
                    )
                        .chain_ignore_deferred(),
                    (trade::fill_wares, trade::picture, items::icon).chain_ignore_deferred(),
                    (
                        spellbook::book_frames,
                        spellbook::book_present,
                        spellbook::search::present,
                        spellbook::sets::ui::present,
                    )
                        .chain_ignore_deferred(),
                    (crate::options_windows::open_filters, skinned::tabs).chain(),
                    abilities::present,
                )
                    // Each fills its own window, so none waits for another's
                    // commands.
                    .chain_ignore_deferred(),
                (skinned::close, spellbook::cadence).chain(),
            )
                .chain(),
            (
                hud::hotbar::needs,
                abilities::needs,
                outbox::veil,
                outbox::grey_out,
                select_preview::veil.after(tooltip::show),
                crate::login_scene::play,
                outfit::dress,
                eq_client_world::actor_light::update,
                character::animate,
                target::marker::update,
                crate::marquee::present,
                login::silence::present,
                (
                    capture_request::schedule_screenshot,
                    select_preview::next_capture,
                )
                    .chain(),
                capture_request::exit_after_screenshot,
            )
                .chain(),
        )
            .chain()
            .in_set(Stage::Present),
    );
    app.add_systems(
        Last,
        (
            report_unread,
            finish_profiles.after(bevy::window::ExitSystems),
        )
            .chain(),
    );
}

/// Tells the player which settings files could not be read.
fn report_unread(world: &mut World) {
    let mut notices = Vec::new();
    each_store(world, &mut |store| notices.extend(store.take_notice()));
    if let Some(mut chat) = world.get_resource_mut::<chat::ChatState>() {
        for notice in notices {
            chat.history
                .push(chat::system_line(chat::Said::own(notice)));
        }
    }
}

/// Make one final attempt after ordinary saves and the window exit decision.
/// Each queue includes inactive profiles and keeps its own destination policy
/// and retry state if publication fails.
fn finish_profiles(world: &mut World, mut attempted: Local<bool>) {
    if *attempted || world.resource::<Messages<bevy::app::AppExit>>().is_empty() {
        return;
    }
    *attempted = true;
    each_store(world, &mut |store| store.attempt_pending_on_exit());
}

/// Visits every settings file owner this app installed.
fn each_store(world: &mut World, visit: &mut dyn FnMut(&mut profile_files::Store)) {
    fn owner<T>(world: &mut World, visit: &mut dyn FnMut(&mut profile_files::Store))
    where
        T: Resource<Mutability = bevy::ecs::component::Mutable> + AsMut<profile_files::Store>,
    {
        if let Some(mut owner) = world.get_resource_mut::<T>() {
            visit(owner.bypass_change_detection().as_mut());
        }
    }

    owner::<abilities::choices::Files>(world, visit);
    owner::<contacts::Files>(world, visit);
    owner::<crate::dialogs::note::Notes>(world, visit);
    owner::<guild::notes::State>(world, visit);
    owner::<hud::hotbar::Files>(world, visit);
    owner::<keys::bindings::Bindings>(world, visit);
    owner::<map::Landmarks>(world, visit);
    owner::<map::Presentation>(world, visit);
    owner::<map::WatchState>(world, visit);
    owner::<options::OptionsState>(world, visit);
    owner::<crate::player_notes::Notes>(world, visit);
    owner::<select_preview::History>(world, visit);
    owner::<skin::Loaded>(world, visit);
    owner::<crate::socials::State>(world, visit);
    owner::<spellbook::sets::Sets>(world, visit);
    owner::<crate::story::Stories>(world, visit);
    owner::<crate::texture_cache::Preference>(world, visit);
    owner::<crate::viewport::State>(world, visit);
    owner::<crate::window_size::Geometry>(world, visit);
    owner::<windows::ShownFiles>(world, visit);
    owner::<windows::LayoutFiles>(world, visit);
    owner::<crate::zone_ways::ZoneWays>(world, visit);
    if let Some(mut history) = world.get_resource_mut::<select_preview::History>() {
        history.bypass_change_detection().stores().for_each(visit);
    }
}

/// The schedules that hold the frame's systems.
fn frame_schedules() -> [InternedScheduleLabel; 5] {
    [
        First.intern(),
        PreUpdate.intern(),
        Update.intern(),
        PostUpdate.intern(),
        Last.intern(),
    ]
}

/// Orders the stages and slots of `Update`, and runs the frame's systems on
/// one thread.
///
/// The frame has hundreds of short systems. Handing each to another thread
/// costs more than running it: one thread takes a third off the frame in a
/// crowded zone. Work that is long enough to share belongs in a task, or in a
/// parallel query inside its system.
pub(super) fn configure_stages(app: &mut App) {
    for schedule in frame_schedules() {
        app.edit_schedule(schedule, |schedule| {
            schedule.set_executor(SingleThreadedExecutor::new());
        });
    }
    app.configure_sets(
        Update,
        (
            Stage::Begin,
            Stage::Receive,
            Stage::Settings,
            Stage::Scene,
            Stage::Typing,
            Stage::Route,
            Stage::Input,
            Stage::Present,
        )
            .chain(),
    );
    // Each slot stands where its group stands in the listing, between the
    // same neighbors. Moving a group in the listing moves these edges too.
    app.configure_sets(
        Update,
        (
            Slot::Answers
                .in_set(Stage::Input)
                .after(target::aim)
                .before(combat::input),
            Slot::Buttons
                .in_set(Stage::Input)
                .after(speed::report)
                .before(abilities::picker::right_click)
                .before(crate::chat::slash_buttons::press),
            Slot::Movement
                .in_set(Stage::Input)
                .after(options::step_filters)
                .before(spellbook::sets::ui::input),
            Slot::Ahead
                .in_set(Stage::Present)
                .after(inventory::update)
                .before(inventory::feedback),
            Slot::Paths
                .in_set(Stage::Present)
                .after(trade::present)
                .before(login::login_screen),
            crate::find_path::PresentationSet.in_set(Slot::Paths),
            Slot::Camera
                .in_set(Stage::Present)
                .after(login::follow_highlight)
                .before(status_box::update_hud),
            Slot::Opening
                .in_set(Stage::Present)
                .after(status_box::update_hud)
                .before(resources::update),
            Slot::Frames
                .in_set(Stage::Present)
                .after(hud::action_bar::cast_window)
                .after(hud::action_bar::update)
                .before(chat::reconcile),
            Slot::Fill
                .in_set(Stage::Present)
                .after(skinned::buttons)
                .after(skinned::open_lists)
                .before(crate::item_slots::contents),
        ),
    );
    app.configure_sets(
        Update,
        skinned::Slid
            .in_set(Slot::Fill)
            .after(skinned::slide)
            .before(skinned::show_sliders),
    );
    keys::order_keyboard(app);
}

/// Orders the phases of a frame's raw input around Bevy's own: the devices
/// are read, then the pointer's hover is known, and the script's keys are in
/// before a key reaches the box that holds the focus. What the box did with
/// the key is known before the presses are captured.
pub(crate) fn configure_input(app: &mut App) {
    app.configure_sets(
        PreUpdate,
        (
            InputPhase::Devices,
            bevy::input::InputSystems,
            InputPhase::Player,
            bevy::ui::UiSystems::Focus,
            InputPhase::Claim,
            InputPhase::Script,
            InputPhase::Presses,
        )
            .chain(),
    )
    .configure_sets(
        PreUpdate,
        (
            InputPhase::Script.before(bevy::input_focus::InputFocusSystems::Dispatch),
            InputPhase::Presses.after(
                bevy::input_focus::dispatch_focused_input::<bevy::input::keyboard::KeyboardInput>,
            ),
        ),
    );
}

pub(super) fn receive_world()
-> bevy::ecs::schedule::ScheduleConfigs<bevy::ecs::system::ScheduleSystem> {
    online::receive.in_set(Stage::Receive)
}

/// Sample the worker's observed position before a new move can advance it.
pub(super) fn liquid_and_movement()
-> bevy::ecs::schedule::ScheduleConfigs<bevy::ecs::system::ScheduleSystem> {
    (
        crate::breath::update,
        crate::arrival::place,
        crate::piloting::update,
        crate::script::interrupt_walk.run_if(resource_exists::<crate::script::Script>),
        motion::stop_autorun_after_failed_script,
        motion::input,
        motion::spend_endurance,
    )
        .chain()
        .in_set(Slot::Movement)
}

/// Registers the startup work of the overlays and the windows' shared systems.
pub(super) fn install_overlays(app: &mut App) {
    crate::socials::editor::install(app);
    app.add_observer(keys::boxes_keep_escape);
    app.init_resource::<chat::TabDrag>().add_systems(
        Update,
        (crate::socials::page::present, chat::paint_drag).in_set(Slot::Ahead),
    );
    app.add_systems(Startup, tooltip::spawn);
    // Text spans need their shaped-run hit test before the click tracker,
    // just as controls need Bevy's focus and the script's pointer first.
    app.add_systems(
        PreUpdate,
        (
            items::link_input.in_set(InputPhase::Claim),
            clicks::track.in_set(InputPhase::Presses),
        ),
    );
    app.init_resource::<crate::mouse::Handedness>().add_systems(
        PreUpdate,
        crate::mouse::handedness.in_set(InputPhase::Devices),
    );
    // The right button's look takes the mouse before the windows see it.
    app.add_systems(
        PreUpdate,
        (crate::keys::release_on_focus_loss, crate::camera::look)
            .chain()
            .in_set(InputPhase::Player),
    );
    crate::compass::register(app);
    windows::register_layout::<chat::ChatState>(app);
    paperdoll::register(app);
    crate::creation_preview::register(app);
    crate::viewport::register(app);
    app.add_systems(
        PostUpdate,
        combat_text::update
            .after(crate::viewport::Ready)
            .before(bevy::ui::UiSystems::Prepare),
    );
    entities::outline::register(app);
    crate::rich_light::register(app);
    crate::water::register(app);
    eq_client_world::blended_ground::register(app);
    eq_client_world::shader_edits::install(app);
    eq_client_world::actor_light::register(app);
    app.add_systems(
        Update,
        (profile_files::follow, map::follow_landmarks)
            .chain()
            .in_set(Stage::Settings),
    );
    app.add_systems(
        Update,
        options::persist
            .after(profile_files::follow)
            .in_set(Stage::Settings),
    );
    app.add_systems(
        Update,
        crate::dialogs::note::sync
            .after(options::persist)
            .after(windows::show::persist)
            .in_set(Stage::Settings),
    );
    windows::pointer::register(app);
    app.add_systems(
        Update,
        crate::dialogs::note::focus.in_set(Keyboard::Claims(Holder::Inspect)),
    );
    crate::load_skin::register(app);
    crate::local_settings::register(app);
    skinned::register_border_pixels(app);
    crate::bazaar::fit::register(app);
    app.add_systems(
        PostUpdate,
        chat::scroll
            .in_set(skinned::Fitted)
            .after(skinned::pixel_edges::snap)
            .before(skinned::scrollbar::place),
    );
    // After everything that asks the session for something this frame, and
    // before the frame limit's wait in `Last`, which would hold the wake up
    // by most of a frame.
    app.add_systems(PostUpdate, login::wake);
}

#[cfg(test)]
mod tests {
    use super::*;

    // Exercise the actual owner resource, final phase and atomic writer. A
    // regular file in place of its directory makes the first save fail.
    fn refuse_save(store: &mut profile_files::Store, root: &std::path::Path) {
        let directory = root.join("settings");
        std::fs::write(&directory, "blocked").unwrap();
        store.open(Some(&directory));
        let now = std::time::Instant::now();
        store.save("prefs".into(), "first".into(), now);
        let due = store.pending_retry("prefs").unwrap();
        assert!(due > now);
        store.save("prefs".into(), "latest".into(), now);
        assert_eq!(store.pending_retry("prefs"), Some(due));
        std::fs::remove_file(directory).unwrap();
    }

    fn check_saved(store: &profile_files::Store) {
        assert!(!store.pending("prefs"), "still dirty after orderly exit");
        let path = store.directory.as_ref().unwrap().join("prefs");
        assert_eq!(std::fs::read_to_string(path).unwrap(), "latest");
    }

    fn exit_owner() -> App {
        let mut app = App::new();
        app.init_resource::<crate::socials::State>();
        schedule(&mut app);
        app
    }

    fn finish(app: &mut App) {
        app.world_mut().write_message(bevy::app::AppExit::Success);
        app.world_mut().run_schedule(Last);
    }

    fn pending_profile<T>()
    where
        T: Resource<Mutability = bevy::ecs::component::Mutable>
            + Default
            + AsMut<profile_files::Store>,
    {
        let scratch = profile_files::Scratch::new();
        let mut app = exit_owner();
        app.init_resource::<T>();
        refuse_save(
            app.world_mut().resource_mut::<T>().into_inner().as_mut(),
            &scratch.0,
        );
        app.world_mut().run_schedule(Last);
        assert!(!scratch.0.join("settings").exists());
        finish(&mut app);
        check_saved(app.world_mut().resource_mut::<T>().into_inner().as_mut());
    }

    #[test]
    fn profile_exit_saves_abilities() {
        pending_profile::<abilities::choices::Files>();
    }

    #[test]
    fn profile_exit_saves_contacts() {
        pending_profile::<contacts::Files>();
    }

    #[test]
    fn profile_exit_saves_inspection_note() {
        pending_profile::<crate::dialogs::note::Notes>();
    }

    #[test]
    fn profile_exit_saves_guild_notes() {
        pending_profile::<guild::notes::State>();
    }

    #[test]
    fn profile_exit_saves_hotbar() {
        pending_profile::<hud::hotbar::Files>();
    }

    #[test]
    fn profile_exit_saves_keys() {
        pending_profile::<keys::bindings::Bindings>();
    }

    #[test]
    fn profile_exit_saves_landmarks() {
        pending_profile::<map::Landmarks>();
    }

    #[test]
    fn profile_exit_saves_map_display() {
        pending_profile::<map::Presentation>();
    }

    #[test]
    fn profile_exit_saves_map_watch() {
        pending_profile::<map::WatchState>();
    }

    #[test]
    fn profile_exit_saves_options() {
        pending_profile::<options::OptionsState>();
    }

    #[test]
    fn profile_exit_saves_player_notes() {
        pending_profile::<crate::player_notes::Notes>();
    }

    #[test]
    fn profile_exit_saves_zone_ways() {
        pending_profile::<crate::zone_ways::ZoneWays>();
    }

    #[test]
    fn profile_exit_saves_skin() {
        pending_profile::<skin::Loaded>();
    }

    #[test]
    fn profile_exit_saves_socials() {
        pending_profile::<crate::socials::State>();
    }

    #[test]
    fn profile_exit_saves_spell_sets() {
        pending_profile::<spellbook::sets::Sets>();
    }

    #[test]
    fn profile_exit_saves_stories() {
        pending_profile::<crate::story::Stories>();
    }

    #[test]
    fn profile_exit_saves_viewport() {
        pending_profile::<crate::viewport::State>();
    }

    #[test]
    fn profile_exit_saves_game_window() {
        pending_profile::<crate::window_size::Geometry>();
    }

    #[test]
    fn profile_exit_saves_shown_windows() {
        pending_profile::<windows::ShownFiles>();
    }

    #[test]
    fn profile_exit_saves_window_layout() {
        pending_profile::<windows::LayoutFiles>();
    }

    #[test]
    fn profile_exit_saves_the_character_last_played() {
        pending_profile::<select_preview::History>();
    }

    #[test]
    fn profile_exit_saves_every_character_selection_record() {
        let first = profile_files::Scratch::new();
        let second = profile_files::Scratch::new();
        let mut app = exit_owner();
        app.init_resource::<select_preview::History>();
        {
            let mut history = app.world_mut().resource_mut::<select_preview::History>();
            for character in ["First", "Second"] {
                let profile = profile_files::CharacterProfile {
                    character: character.into(),
                    world: "Example".into(),
                };
                history.open_empty_profile(&profile);
            }
            assert_eq!(history.stores().count(), 2);
            for (store, scratch) in history.stores().zip([&first, &second]) {
                refuse_save(store, &scratch.0);
            }
        }
        finish(&mut app);
        let mut history = app.world_mut().resource_mut::<select_preview::History>();
        assert_eq!(history.stores().count(), 2);
        for store in history.stores() {
            check_saved(store);
        }
    }

    #[test]
    fn profile_exit_preserves_a_refused_edit_and_does_not_try_twice() {
        let scratch = profile_files::Scratch::new();
        let mut app = exit_owner();
        app.init_resource::<options::OptionsState>();
        let directory = scratch.0.join("settings");
        let due = {
            let state = app.world_mut().resource_mut::<options::OptionsState>();
            let store: &mut profile_files::Store = state.into_inner().as_mut();
            refuse_save(store, &scratch.0);
            std::fs::write(&directory, "still blocked").unwrap();
            store.pending_retry("prefs").unwrap()
        };
        finish(&mut app);
        assert_eq!(
            std::fs::read_to_string(&directory).unwrap(),
            "still blocked"
        );
        std::fs::remove_file(&directory).unwrap();
        finish(&mut app);
        let state = app.world_mut().resource_mut::<options::OptionsState>();
        let store: &mut profile_files::Store = state.into_inner().as_mut();
        assert_eq!(store.pending_retry("prefs"), Some(due));
        assert_eq!(store.text("prefs").as_deref(), Some("latest"));
        assert!(!directory.exists());
    }

    /// Why the frame's schedule cannot be ordered, if it cannot. As a run
    /// does, this takes the schedule out of the world while it builds.
    fn refusal(app: &mut App) -> Option<String> {
        let mut frame = app
            .world_mut()
            .resource_mut::<Schedules>()
            .remove(Update)
            .expect("the frame's schedule exists");
        frame
            .initialize(app.world_mut())
            .err()
            .map(|error| format!("{error}"))
    }

    /// The listing and the slots make one order: no slot's edge contradicts
    /// the listing, with every feature's plugin added.
    #[test]
    fn the_frame_schedule_builds_with_every_feature_plugin() {
        let mut app = App::new();
        schedule(&mut app);
        features(&mut app);
        scene(&mut app);
        assert_eq!(refusal(&mut app), None, "the frame's schedule has no order");
    }

    /// Handing the frame's short systems to other threads costs more than running
    /// them.
    #[test]
    fn one_system_places_children_and_it_is_not_bevys() {
        let mut app = App::new();
        assert!(eq_client_world::transforms::install(&mut app).is_err());
        app.add_plugins((TaskPoolPlugin::default(), TransformPlugin));
        eq_client_world::transforms::install(&mut app).unwrap();
        app.update();
        let schedule = app.get_schedule(PostUpdate).unwrap();
        let names: Vec<_> = schedule
            .systems()
            .unwrap()
            .map(|(_, system)| system.name().to_string())
            .filter(|name| name.contains("propagate"))
            .collect();
        assert_eq!(names, ["eq_client_world::transforms::propagate"]);
    }

    #[test]
    fn the_frame_runs_on_one_thread() {
        #[derive(Resource, Default)]
        struct Elsewhere(std::sync::atomic::AtomicUsize);

        let here = std::thread::current().id();
        let mut app = App::new();
        // Without a pool of threads every executor would pass.
        app.add_plugins(TaskPoolPlugin::default())
            .init_resource::<Elsewhere>();
        configure_stages(&mut app);
        for schedule in frame_schedules() {
            for _ in 0..64 {
                app.add_systems(schedule, move |elsewhere: Res<Elsewhere>| {
                    if std::thread::current().id() != here {
                        elsewhere
                            .0
                            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    }
                });
            }
        }
        app.update();
        let elsewhere = app.world().resource::<Elsewhere>();
        assert_eq!(elsewhere.0.load(std::sync::atomic::Ordering::Relaxed), 0);
    }

    /// Every feature's plugin runs beside the others in the slots, and none
    /// of them opens or closes the group window on the group's news.
    #[test]
    fn the_group_window_stays_as_the_player_left_it_beside_every_feature() {
        use crate::online::testing;
        use eq_client_core::{WorldEvent, group::GroupUpdate};
        let mut app = crate::testing::app();
        configure_stages(&mut app);
        features(&mut app);
        // What the program is always built with: the scene the precipitation
        // reads, the keyboard's messages the typing reads, and the preview
        // character creation draws.
        app.init_resource::<Assets<Mesh>>()
            .init_resource::<Assets<StandardMaterial>>()
            .insert_resource(crate::SceneInfo {
                zone_name: String::new(),
            })
            .add_message::<bevy::input::keyboard::KeyboardInput>()
            .init_resource::<crate::creation_preview::Preview>();
        let mut online = online::OnlineState::new(true);
        testing::admit(&mut online, 1, testing::player(7));
        app.insert_resource(online);
        app.update();
        let group = windows::WindowId::Group;
        for left_open in [true, false] {
            if !left_open {
                app.world_mut()
                    .resource_mut::<windows::Shown>()
                    .close(group);
            }
            for update in [
                GroupUpdate::Formed {
                    leader: "Example".into(),
                },
                GroupUpdate::Joined {
                    member: "Member".into(),
                },
                GroupUpdate::Disbanded,
            ] {
                testing::news(
                    &mut app.world_mut().resource_mut::<online::OnlineState>(),
                    [WorldEvent::Group(update.clone())],
                );
                app.update();
                assert_eq!(
                    app.world().resource::<windows::Shown>().displayed(group),
                    left_open,
                    "{update:?}"
                );
            }
        }
    }

    /// A slot holds its place: an edge that puts it on the other side of a
    /// neighbor is refused when the schedule builds.
    #[test]
    fn a_slot_edge_against_the_listing_is_refused() {
        let mut app = App::new();
        schedule(&mut app);
        features(&mut app);
        app.configure_sets(Update, Slot::Answers.after(combat::input));
        assert!(refusal(&mut app).is_some());
    }
}
