//! Presentation resources and explicit frame-order contracts.
//! Keep shared-input and deferred-entity ordering visible at this composition boundary.
use crate::{
    abilities, buffs, character, character_create, character_select, chat, clicks, coins, combat,
    combat_text, confirm, contacts, daylight, doors, entities, escape, exit_after_screenshot, give,
    ground, group, guild, hud, interact, inventory, item_models, items, keys, login, logs, map,
    motion, move_player, names, navigation, navmesh_prebuild, notices, online, options,
    orbit_camera, outbox, outfit, paperdoll, pet, profile_files, projectiles, raid, reading,
    resources, schedule_screenshot, select_preview, sharing, sheets, skills, skin, skinned, sounds,
    speed, spell_effects, spell_icons, spellbook, surname, target, tooltip, tracking, trade,
    tradeskills, training, translocate, update_hud, weather, whereabouts, who, windows, zone_audio,
};
use bevy::prelude::*;
/// Starts the presentation state (HUD, windows, chat, targeting, inventory,
/// trade, combat and motion) empty: every resource the windows keep, in one
/// list that the tests' app starts from too.
pub(super) fn init_presentation(app: &mut App) {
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
        .init_resource::<combat::CombatState>()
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
        .init_resource::<abilities::Choices>()
        .init_resource::<abilities::choices::Files>()
        .init_resource::<abilities::picker::Picker>()
        .init_resource::<crate::socials::State>()
        .init_resource::<hud::hotbar::carry::Presses>()
        .init_resource::<target::ScenePointer>()
        .init_resource::<clicks::LeftButton>()
        .init_resource::<hud::hotbar::carry::Carry>()
        .init_resource::<spellbook::BookView>()
        .init_resource::<spellbook::BookSelection>()
        .init_resource::<spellbook::BookHand>()
        .init_resource::<spellbook::sets::Sets>()
        .init_resource::<sheets::Sheets>()
        .init_resource::<skinned::Screens>()
        .init_resource::<skinned::CursorLook>()
        .init_resource::<skinned::Skinned>()
        .init_resource::<skinned::Tabs>()
        .init_resource::<skinned::looks::Looks>()
        .init_resource::<skinned::KeyFilter>()
        .init_resource::<skinned::option_lists::Selection>()
        .init_resource::<crate::viewport::State>()
        .init_resource::<chat::ChatState>()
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
        .init_resource::<select_preview::Preview>()
        .init_resource::<select_preview::History>()
        .init_resource::<windows::DragState>()
        .init_resource::<windows::Layouts>()
        .init_resource::<windows::Shown>()
        .init_resource::<windows::Stack>()
        .init_resource::<windows::menu::Menu>()
        .init_resource::<keys::Typing>()
        .init_resource::<skinned::color_picker::HexEdit>()
        .init_resource::<keys::presses::Presses>()
        .init_resource::<crate::window_mode::Windowed>()
        .init_resource::<crate::window_mode::Asked>()
        .init_resource::<character_create::Editor>()
        .init_resource::<confirm::Asked>()
        .init_resource::<login::FrontEnd>()
        .init_resource::<login::LoginLook>();
    // A feature that registers itself keeps its own state beside its systems.
    for state in FEATURE_STATE {
        state(app);
    }
}

/// The state of every feature that registers itself as a plugin. The tests
/// of the windows start from this state without the features' systems.
const FEATURE_STATE: [fn(&mut App); 10] = [
    contacts::state,
    crate::corpses::state,
    guild::state,
    map::state,
    crate::purchases::state,
    raid::state,
    reading::state,
    crate::report_windows::state,
    surname::state,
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
    crate::alarm::install(app);
    crate::bazaar::install(app);
    crate::story::install(app);
    crate::help::install(app);
    crate::tips::install(app);
    crate::player_notes::install(app);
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
/// those edges when extracting feature registration; parallelism needs a
/// measured benefit and an explicit audit of input arbitration first.
#[allow(
    clippy::too_many_lines,
    reason = "one declarative listing of every system in its stage"
)]
pub(super) fn schedule(app: &mut App) {
    app.add_systems(
        PreUpdate,
        keys::presses::capture
            .after(bevy::input::InputSystems)
            .after(crate::script::drive),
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
            )
                .chain()
                .in_set(Stage::Receive),
            (
                item_models::poll,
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
                select_preview::show,
                select_preview::turn,
            )
                .chain()
                .in_set(Stage::Scene),
            (
                (
                    keys::bindings::persist,
                    keys::bindings::reload,
                    keys::bindings::capture,
                )
                    .chain(),
                login::claim,
                windows::pointer::wheel,
                // A scrollbar's press scrolls its box as the wheel does.
                skinned::scrollbar::scroll,
                (map::search_focus, skinned::color_picker::focus).chain(),
                spellbook::sets::follow,
                (spellbook::search::focus, crate::guild::notes::focus).chain(),
                spellbook::search::capture,
                chat::drag_tabs,
                chat::input,
                chat::capture,
                (spellbook::search::input, crate::guild::notes::edit).chain(),
                spellbook::search::refresh,
                login::depart,
                skinned::type_amount,
                (
                    skinned::color_picker::manage,
                    skinned::color_picker::edit_hex,
                    map::search_input,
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
                escape::route,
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
            (confirm::buttons, inventory::ground_drop::input)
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
                skinned::slash,
            ),
            hud::actions,
            hud::melody::melody.after(hud::actions),
            (
                hud::hotbar::update,
                hud::hotbar::scripts::input,
                (crate::socials::page::press, crate::socials::update)
                    .chain()
                    .after(hud::actions)
                    .after(skinned::slash),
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
                move_player,
                options::toggle,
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
                inventory::update,
                inventory::feedback,
                inventory::scroll,
                (skinned::cursor_look, inventory::cursor::update).chain(),
                (chat::follow_options, chat::look).chain(),
                items::update,
                items::scroll,
                target::update,
                combat::target_color,
                trade::present,
                trade::scroll,
                (login::login_screen, login::worlds_screen, login::scroll).chain(),
                skinned::scroll_lists,
                motion::interpolate,
                (crate::camera::fly_camera, crate::camera::look_keys).chain(),
                (select_preview::orbit_input, orbit_camera).chain(),
                crate::camera::show_player,
                update_hud,
                // Opens the give, quantity and training windows before their
                // frames are drawn.
                (
                    skinned::quantity,
                    (translocate::decline_unasked, confirm::window).chain(),
                )
                    .in_set(Slot::Opening),
            )
                .chain(),
            (
                resources::update,
                hud::update,
                (skinned::gem::refresh, hud::spell_details).chain(),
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
                        skinned::gem::pieces.after(skinned::gem::refresh),
                    )
                        .chain(),
                    (options::tell_session, options::corpse_auto_consent).chain(),
                ),
                (outbox::show, inventory::say_refusals),
                (hud::action_bar::cast_window, hud::action_bar::update),
                (skinned::frames, abilities::picker::frame).in_set(Slot::Frames),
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
                (crate::breath::fallback, skinned::show).chain(),
                (
                    skinned::actions_main::show,
                    skinned::buttons.after(hud::hotbar::scripts::presentation),
                )
                    .chain(),
                (
                    skinned::contents,
                    skinned::theirs,
                    skinned::loot,
                    (
                        trade::fill_wares,
                        trade::picture,
                        items::icon,
                        spellbook::book_frames,
                        spellbook::book_present,
                        spellbook::search::present,
                        spellbook::sets::ui::present,
                    ),
                    (skinned::open_filters, skinned::tabs).chain(),
                    abilities::present,
                    (
                        (
                            skinned::slide,
                            skinned::color_picker::pick,
                            (
                                skinned::color_picker::present,
                                skinned::color_picker::show_swatches,
                            )
                                .chain(),
                        )
                            .chain(),
                        skinned::drop_downs,
                        skinned::light_choices,
                        skinned::show_sliders,
                        options::show_filters,
                        skinned::show_amount,
                        skinned::show_choices,
                        (skinned::fill_lists, skinned::option_lists::update).chain(),
                        abilities::picker::fill,
                        (confirm::show, confirm::faces).chain(),
                        (skinned::scrollbar::page_layout, skinned::scrollbar::place),
                        skinned::rewind,
                    )
                        .in_set(Slot::Fill),
                ),
                (skinned::close, spellbook::cadence).chain(),
            )
                .chain(),
            (
                hud::hotbar::needs,
                abilities::needs,
                outbox::veil,
                outbox::grey_out,
                select_preview::veil,
                outfit::dress,
                character::animate,
                target::marker::update,
                crate::marquee::present,
                (schedule_screenshot, select_preview::next_capture).chain(),
                exit_after_screenshot,
            )
                .chain(),
        )
            .chain()
            .in_set(Stage::Present),
    );
    app.add_systems(Last, finish_profiles.after(bevy::window::ExitSystems));
}

/// Make one final attempt after ordinary saves and the window exit decision.
/// Visit this app's installed owners only. Each queue includes inactive profiles
/// and keeps its own destination policy and retry state if publication fails.
fn finish_profiles(world: &mut World, mut attempted: Local<bool>) {
    fn finish<T>(world: &mut World)
    where
        T: Resource<Mutability = bevy::ecs::component::Mutable> + AsMut<profile_files::Store>,
    {
        if let Some(owner) = world.get_resource_mut::<T>() {
            owner.into_inner().as_mut().attempt_pending_on_exit();
        }
    }

    if *attempted || world.resource::<Messages<bevy::app::AppExit>>().is_empty() {
        return;
    }
    *attempted = true;
    finish::<abilities::choices::Files>(world);
    finish::<contacts::Files>(world);
    finish::<crate::dialogs::note::Notes>(world);
    finish::<guild::notes::State>(world);
    finish::<hud::hotbar::Files>(world);
    finish::<keys::bindings::Bindings>(world);
    finish::<map::Landmarks>(world);
    finish::<map::Presentation>(world);
    finish::<map::WatchState>(world);
    finish::<options::OptionsState>(world);
    finish::<crate::player_notes::Notes>(world);
    finish::<skin::Loaded>(world);
    finish::<crate::socials::State>(world);
    finish::<spellbook::sets::Sets>(world);
    finish::<crate::story::Stories>(world);
    finish::<crate::viewport::State>(world);
    finish::<windows::ShownFiles>(world);
    finish::<windows::LayoutFiles>(world);
    if let Some(mut history) = world.get_resource_mut::<select_preview::History>() {
        for store in history.stores() {
            store.attempt_pending_on_exit();
        }
    }
}

/// The order of every frame's work. A system joins the stage for what it
/// does instead of naming the systems it must follow; within a stage, the
/// listing above orders the few that depend on one another.
#[derive(bevy::ecs::schedule::SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Stage {
    /// The session's news reaches the world, and the world's clocks run.
    Receive,
    /// The world reaches the scene: spawns, doors and items on the ground.
    Scene,
    /// The chat takes the keyboard first, and the wheel goes to one surface.
    Typing,
    /// Escape and the window stack decide what a press belongs to, and so
    /// does a hotkey on the cursor or a hold that picks one up.
    Route,
    /// Keys and clicks become requests and moves.
    Input,
    /// Windows, the HUD, the camera and the models show the world; refusals
    /// show once every input has had its say.
    Present,
}

/// The places in a stage where systems run in no order among themselves. A
/// feature's plugin adds its systems to these, so a new window needs no line
/// in the listing above. A system that must run before or after a named one
/// keeps its place in the listing instead.
#[derive(bevy::ecs::schedule::SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Slot {
    /// [`Stage::Input`]: typed commands and the session's answers become
    /// requests and open windows, after targeting and before combat.
    Answers,
    /// [`Stage::Input`]: the windows' buttons become requests, after trade
    /// and before the ability picker and the skin's own commands.
    Buttons,
    /// [`Stage::Present`]: windows open or close for what the world says,
    /// after the HUD's state and before any frame is drawn.
    Opening,
    /// [`Stage::Present`]: the windows' frames are built, after the action
    /// bar and before the skin applies its layout.
    Frames,
    /// [`Stage::Present`]: shown windows are filled, after the skin's buttons
    /// are bound and before closed windows are cleared.
    Fill,
}

pub(super) fn configure_stages(app: &mut App) {
    app.configure_sets(
        Update,
        (
            Stage::Receive,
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
                .before(skinned::slash),
            Slot::Opening
                .in_set(Stage::Present)
                .after(update_hud)
                .before(resources::update),
            Slot::Frames
                .in_set(Stage::Present)
                .after(hud::action_bar::cast_window)
                .after(hud::action_bar::update)
                .before(chat::reconcile),
            Slot::Fill
                .in_set(Stage::Present)
                .after(skinned::buttons)
                .before(skinned::close),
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
        .in_set(Stage::Input)
}

/// Registers the startup work of the overlays and the windows' shared systems.
pub(super) fn install_overlays(app: &mut App) {
    crate::socials::editor::install(app);
    app.init_resource::<chat::TabDrag>().add_systems(
        Update,
        (crate::socials::page::present, chat::paint_drag).in_set(Stage::Present),
    );
    app.add_systems(Startup, tooltip::spawn);
    // Text spans need their shaped-run hit test before the click tracker,
    // just as controls need Bevy's focus and the script's pointer first.
    app.add_systems(
        PreUpdate,
        (items::link_input, clicks::track)
            .chain()
            .after(bevy::ui::UiSystems::Focus),
    );
    app.add_systems(
        PreUpdate,
        crate::mouse::handedness.before(bevy::input::InputSystems),
    );
    // The right button's look takes the mouse before the windows see it.
    app.add_systems(
        PreUpdate,
        (crate::keys::release_on_focus_loss, crate::camera::look)
            .chain()
            .after(bevy::input::InputSystems)
            .before(crate::script::drive)
            .before(bevy::ui::UiSystems::Focus),
    );
    crate::compass::register(app);
    windows::register_layout(app);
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
    app.add_systems(
        Update,
        (profile_files::follow, map::follow_landmarks)
            .chain()
            .after(Stage::Receive)
            .before(Stage::Scene),
    );
    app.add_systems(
        Update,
        options::persist
            .after(profile_files::follow)
            .before(Stage::Scene),
    );
    app.add_systems(
        Update,
        crate::dialogs::note::sync
            .after(profile_files::follow)
            .before(Stage::Scene),
    );
    app.add_systems(
        Update,
        crate::dialogs::note::focus
            .before(chat::input)
            .in_set(Stage::Typing),
    );
    skin::register(app);
    crate::local_settings::register(app);
    skinned::register_border_pixels(app);
    app.add_systems(PostUpdate, chat::scroll.after(bevy::ui::UiSystems::Layout));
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
    fn profile_exit_saves_shown_windows() {
        pending_profile::<windows::ShownFiles>();
    }

    #[test]
    fn profile_exit_saves_window_layout() {
        pending_profile::<windows::LayoutFiles>();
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
        assert_eq!(store.read("prefs").as_deref(), Some("latest"));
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
