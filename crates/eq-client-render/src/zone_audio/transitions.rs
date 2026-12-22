//! Headless coverage of the normal attack and zone-audio systems.
use super::*;
use crate::{
    ViewerSettings,
    chat::ChatState,
    combat,
    hud::{hotbar::Bindings, messages::Messages},
    online::{OnlineState, testing},
    options::OptionsState,
    outbox::Outbox,
    sounds::Sounds,
};
use bevy::time::TimeUpdateStrategy;
use eq_client_core::{
    ClientCommand,
    options::{Level, Toggle},
};
use eq_client_core::{combat::CombatCommand, stamp::Stamped};
use std::{sync::mpsc::Receiver, time::Duration};

fn world_with_theme() -> (App, Receiver<ClientCommand>) {
    let mut online = OnlineState::new(true);
    testing::admit(&mut online, 7, testing::player(12));
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    crate::keys::testing::install(&mut app);
    let (tx, rx) = std::sync::mpsc::sync_channel(4);

    // No audio plugin is needed to test which queues the renderer requests.
    // The installed-track probe separately decodes both real streams.
    let mut assets = Assets::<AudioSource>::default();
    let theme = assets.add(AudioSource {
        bytes: Arc::from([]),
    });
    app.insert_resource(assets)
        .insert_resource(ZoneAudio {
            zone: Some((7, online.world().zone().to_ascii_lowercase())),
            loaded: Some(Loaded {
                emitters: vec![],
                names: vec![],
                sequences: vec![],
                mp3: HashMap::new(),
            }),
            combat: CombatTheme::Mp3(theme, "combattheme1.mp3"),
            ..ZoneAudio::default()
        })
        .insert_resource(online)
        .insert_resource(Outbox::new(Some(tx)))
        .insert_resource(Messages::parse("EQST0002\n0 0\n12370 On.\n12371 Off.\n"))
        .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs(1)))
        .init_resource::<ViewerSettings>()
        .init_resource::<ButtonInput<KeyCode>>()
        .init_resource::<OptionsState>()
        .init_resource::<ChatState>()
        .init_resource::<Bindings>()
        .init_resource::<Sounds>()
        .add_systems(Update, (combat::input, update).chain());
    (app, rx)
}

fn attack(app: &mut App, rx: &Receiver<ClientCommand>, enabled: bool) {
    let command = if enabled { "/attack on" } else { "/attack off" };
    app.world_mut()
        .resource_scope(|world, mut chat: Mut<ChatState>| {
            let online = world.resource::<OnlineState>();
            let outbox = world.resource::<Outbox>();
            combat::request(command, &mut chat, online.world(), outbox)
                .unwrap()
                .unwrap();
        });
    app.update();
    assert!(
        matches!(rx.try_recv(), Ok(ClientCommand::Combat(Stamped { command: CombatCommand::AutoAttack { enabled: value, .. }, .. })) if value == enabled)
    );
}

fn playing(app: &mut App) -> usize {
    app.world_mut()
        .query::<(&ZoneMusic, &AudioPlayer<AudioSource>)>()
        .iter(app.world())
        .count()
}

#[test]
fn combat_music_follows_attack_and_its_own_toggle_and_mutes_with_the_music_bus() {
    let (mut app, rx) = world_with_theme();
    app.world_mut()
        .resource_mut::<OptionsState>()
        .options
        .set(Toggle::EnvironmentSounds, false);
    app.update();
    assert_eq!(playing(&mut app), 0);
    attack(&mut app, &rx, true);
    assert_eq!(playing(&mut app), 1);
    app.update();
    assert_eq!(playing(&mut app), 1);
    attack(&mut app, &rx, false);
    assert_eq!(playing(&mut app), 1, "the old voice is fading");
    attack(&mut app, &rx, true);
    assert_eq!(
        playing(&mut app),
        1,
        "rapid reactivation cannot duplicate the theme"
    );
    app.world_mut()
        .resource_mut::<OptionsState>()
        .options
        .set(Toggle::CombatMusic, false);
    for _ in 0..5 {
        app.update();
    }
    assert_eq!(playing(&mut app), 0);

    app.world_mut()
        .resource_mut::<OptionsState>()
        .options
        .set(Toggle::CombatMusic, true);
    app.update();
    assert_eq!(playing(&mut app), 1);
    app.world_mut()
        .resource_mut::<OptionsState>()
        .options
        .set_level(Level::MusicVolume, 0);
    app.update();
    assert_eq!(playing(&mut app), 0);
    app.world_mut()
        .resource_mut::<OptionsState>()
        .options
        .set_level(Level::MusicVolume, 70);
    app.update();
    assert_eq!(playing(&mut app), 1);
    testing::connect(&mut app.world_mut().resource_mut::<OnlineState>(), false);
    app.update();
    assert_eq!(playing(&mut app), 0);
}
