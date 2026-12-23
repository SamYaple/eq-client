//! Regressions for the actual Raid floating frame and authored page tree.
use super::*;
use crate::{
    clicks::testing::click,
    online::{OnlineState, testing},
    outbox::Outbox,
    raid::{RaidChoice, details},
    windows::Shown,
};
use bevy::{ecs::system::RunSystemOnce, input_focus::InputFocus};
use eq_client_core::{
    ClientCommand, WorldEvent,
    raid::{RaidCommand, RaidMember, RaidUpdate},
    stamp::Stamped,
};
use std::{path::Path, sync::mpsc};

const XML: &str = r#"<XML>
<Button item="Options"><ScreenID>RAID_OptionsButton</ScreenID><Size><CX>60</CX><CY>20</CY></Size></Button>
<Page item="Members"><ScreenID>MemberPage</ScreenID><TabText>Members</TabText><Pieces>Options</Pieces></Page>
<Editbox item="Motd"><ScreenID>MOTDInput</ScreenID><Size><CX>180</CX><CY>40</CY></Size></Editbox>
<Editbox item="Note"><ScreenID>NoteEdit</ScreenID><Location><Y>45</Y></Location><Size><CX>180</CX><CY>40</CY></Size></Editbox>
<Button item="Update"><ScreenID>UpdateMOTDButton</ScreenID><Location><Y>90</Y></Location><Size><CX>80</CX><CY>20</CY></Size></Button>
<Button item="UpdateNote"><ScreenID>NoteUpdateButton</ScreenID><Location><Y>115</Y></Location><Size><CX>80</CX><CY>20</CY></Size></Button>
<Page item="Notes"><ScreenID>NotePage</ScreenID><TabText>Notes</TabText><Pieces>Motd</Pieces><Pieces>Note</Pieces><Pieces>Update</Pieces><Pieces>UpdateNote</Pieces></Page>
<TabBox item="Pages"><ScreenID>Subwindows</ScreenID><Size><CX>300</CX><CY>240</CY></Size><Pages>Members</Pages><Pages>Notes</Pages></TabBox>
<Screen item="RaidWindow"><Size><CX>340</CX><CY>280</CY></Size><Pieces>Pages</Pieces></Screen>
<Label item="Mode"><ScreenID>RAIDOPTIONS_CurrentLootType</ScreenID><Size><CX>80</CX><CY>20</CY></Size></Label>
<Screen item="RaidOptionsWindow"><Size><CX>210</CX><CY>180</CY></Size><Pieces>Mode</Pieces></Screen>
</XML>"#;

fn fixture(directory: &Path, skin: &str, synthetic: bool) -> (App, mpsc::Receiver<ClientCommand>) {
    fixture_xml(directory, skin, synthetic.then_some(XML))
}

fn fixture_xml(
    directory: &Path,
    skin: &str,
    xml: Option<&str>,
) -> (App, mpsc::Receiver<ClientCommand>) {
    let mut app = crate::testing::app();
    crate::systems::configure_stages(&mut app);
    let mut online = OnlineState::new(true);
    testing::admit(&mut online, 1, testing::player(7));
    testing::news(
        &mut online,
        [
            WorldEvent::Raid(RaidUpdate::Created {
                leader: "Example".into(),
            }),
            WorldEvent::Raid(RaidUpdate::Listed(RaidMember {
                name: "Friend".into(),
                group: None,
                class: 2,
                level: 10,
                group_leader: false,
            })),
        ],
    );
    let (sender, receiver) = mpsc::sync_channel(8);
    app.world_mut()
        .resource_mut::<crate::ViewerSettings>()
        .0
        .eq_directory = Some(directory.to_owned());
    app.insert_resource(crate::skin::UiSkin(skin.into()))
        .insert_resource(online)
        .insert_resource(Outbox::new(Some(sender)));
    if let Some(xml) = xml {
        let library = Library::parse("<XML/>", "<XML/>").unwrap();
        let mut screens = Screens::default();
        let key = (directory.to_owned(), skin.to_owned());
        screens.libraries.insert(key.clone(), None);
        for name in ["RaidWindow", "RaidOptionsWindow"] {
            screens.screens.insert(
                (key.clone(), name),
                Some(library.screen(xml, name).unwrap()),
            );
        }
        app.insert_resource(screens)
            .insert_resource(crate::window_skins::all());
    }
    app.world_mut().resource_mut::<Shown>().open(WindowId::Raid);
    app.world_mut()
        .resource_mut::<crate::options::OptionsState>()
        .options
        .qol
        .set(Fix::HiddenWindows, true);
    details::install(&mut app);
    app.add_systems(
        Update,
        (crate::windows::toggle, items::frames, apply, tabs)
            .chain()
            .before(crate::Slot::Buttons),
    );
    app.update();
    app.update();
    app.world_mut().resource_mut::<RaidChoice>().0 = Some("Friend".into());
    app.update();
    (app, receiver)
}

mod drawing;
mod geometry_probe;
mod member_controls;

fn named(app: &mut App, owner: WindowId, name: &str) -> Entity {
    app.world_mut()
        .query::<(Entity, &SkinId)>()
        .iter(app.world())
        .find_map(|(entity, id)| (id.window == owner && id.id == name).then_some(entity))
        .unwrap_or_else(|| panic!("missing {owner:?} {name}"))
}
fn frame_for(app: &mut App, owner: WindowId) -> Option<Entity> {
    app.world_mut()
        .query_filtered::<(Entity, &WindowId), With<crate::windows::Frame>>()
        .iter(app.world())
        .find_map(|(entity, id)| (*id == owner).then_some(entity))
}
fn choose_notes(app: &mut App) {
    let tab = app
        .world_mut()
        .query::<(Entity, &SkinTab)>()
        .iter(app.world())
        .find_map(|(entity, tab)| {
            (tab.window == WindowId::Raid && tab.depth == 0 && tab.index == 1).then_some(entity)
        })
        .expect("authored Notes tab must exist");
    click(app, tab);
    let pages: Vec<_> = app
        .world_mut()
        .query::<(&SkinPage, &Node)>()
        .iter(app.world())
        .filter(|(page, _)| page.0.window == WindowId::Raid)
        .map(|(page, node)| (page.0.index, node.display))
        .collect();
    assert_eq!(pages.len(), 2);
    assert!(pages.contains(&(0, Display::None)));
    assert!(pages.contains(&(1, Display::Flex)));
}
fn draft(app: &mut App, admission: u64, member: Option<&str>) -> Result<(), &'static str> {
    let member = member.map(str::to_owned);
    let result = app
        .world_mut()
        .run_system_once(
            move |online: Res<OnlineState>, shown: Res<Shown>, mut editors: details::Editors| {
                // Same semantic helper used by the normal RaidText script step;
                // fill the authored field, and require a separate Update click.
                details::set(
                    &online,
                    &shown,
                    admission,
                    member.as_deref(),
                    "New raid text",
                    &mut editors,
                )
            },
        )
        .unwrap();
    // The real RaidText step returns for a frame after filling. Settle the
    // authored button's state before the next physical press, as that step does.
    if result.is_ok() {
        app.update();
    }
    result
}
fn options_cycle(app: &mut App) {
    assert!(frame_for(app, WindowId::RaidOptions).is_none());
    let button = named(app, WindowId::Raid, "RAID_OptionsButton");
    assert_eq!(
        app.world()
            .get::<crate::windows::SelectorButton>(button)
            .unwrap()
            .0,
        WindowId::RaidOptions
    );
    click(app, button);
    app.update();
    let frame = frame_for(app, WindowId::RaidOptions).expect("toggle must construct a real frame");
    assert!(
        app.world()
            .resource::<Shown>()
            .displayed(WindowId::RaidOptions)
    );
    assert!(app.world().resource::<Skinned>().has(WindowId::RaidOptions));
    assert_eq!(
        app.world().get::<Node>(frame).unwrap().display,
        Display::Flex
    );
    // The script's generic toggle clicks the same authored SelectorButton.
    click(app, button);
    app.update();
    assert!(frame_for(app, WindowId::RaidOptions).is_none());
}
fn editors_submit(app: &mut App, receiver: &mpsc::Receiver<ClientCommand>) {
    let fields = app
        .world_mut()
        .query::<&details::Field>()
        .iter(app.world())
        .count();
    assert_eq!(
        fields, 2,
        "both editors must be constructed from the Notes page"
    );
    choose_notes(app);
    let field = named(app, WindowId::Raid, "MOTDInput");
    click(app, field);
    assert_eq!(app.world().resource::<InputFocus>().get(), Some(field));
    assert_eq!(draft(app, 1, None), Ok(()));
    assert!(
        receiver.try_recv().is_err(),
        "filling text must not send it"
    );
    let update = named(app, WindowId::Raid, "UpdateMOTDButton");
    click(app, update);
    assert!(
        matches!(receiver.try_recv().unwrap(), ClientCommand::Raid(Stamped {
        stamp: eq_client_core::stamp::Stamp { session_id: 1, .. },
        command: RaidCommand::SetMotd { text },
    }) if text == "New raid text")
    );
    assert!(receiver.try_recv().is_err());
    assert_eq!(draft(app, 1, Some("Friend")), Ok(()));
    let update = named(app, WindowId::Raid, "NoteUpdateButton");
    click(app, update);
    assert!(
        matches!(receiver.try_recv().unwrap(), ClientCommand::Raid(Stamped {
        command: RaidCommand::SetNote { name, text }, ..
    }) if name == "Friend" && text == "New raid text")
    );
    assert!(receiver.try_recv().is_err());
}

#[test]
fn raid_return_options_toggle_constructs_draws_and_closes_the_authored_frame() {
    let (mut app, _) = fixture(Path::new("synthetic-raid-return"), "fixture", true);
    options_cycle(&mut app);
}
#[test]
fn raid_return_notes_tab_builds_real_editors_and_update_controls() {
    let (mut app, receiver) = fixture(Path::new("synthetic-raid-return"), "fixture", true);
    editors_submit(&mut app, &receiver);
}
#[test]
fn raid_return_authored_editors_preserve_nonleader_and_stale_admission_refusals() {
    let (mut app, receiver) = fixture(Path::new("synthetic-raid-return"), "fixture", true);
    choose_notes(&mut app);
    assert!(draft(&mut app, 2, None).is_err());
    testing::news(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        [WorldEvent::Raid(RaidUpdate::Leader {
            name: "Other".into(),
        })],
    );
    app.update();
    assert!(draft(&mut app, 1, None).is_err());
    let update = named(&mut app, WindowId::Raid, "UpdateMOTDButton");
    click(&mut app, update);
    assert!(receiver.try_recv().is_err());
}
#[test]
#[ignore = "requires EQ_PROBE_INSTALL with the default and Velious Titanium skins"]
fn raid_return_installed_default_and_velious_build_options_and_editable_notes() {
    let directory = std::path::PathBuf::from(std::env::var_os("EQ_PROBE_INSTALL").unwrap());
    for skin in ["default", "velious"] {
        let (mut app, receiver) = fixture(&directory, skin, false);
        // Explicit HiddenWindows opt-in allows the default fallback for a skin
        // which intentionally authors Raid at zero size. No installed XML changes.
        options_cycle(&mut app);
        editors_submit(&mut app, &receiver);
        if skin == "velious" {
            app.world_mut()
                .resource_mut::<crate::options::OptionsState>()
                .options
                .qol
                .set(Fix::HiddenWindows, false);
            app.update();
            let visible = geometry_probe::authored_raid_visible(&mut app, &directory, skin);
            assert_eq!(
                app.world_mut()
                    .query::<&details::Field>()
                    .iter(app.world())
                    .count(),
                if visible { 2 } else { 0 },
                "nonhidden authored editors remain; hidden input borrows none"
            );
        }
    }
}

#[test]
fn raid_return_normal_scheduled_script_fills_the_authored_motd_editor() {
    use crate::script::{Phase, Program, RunStatus, Script};
    let (mut app, receiver) = fixture(Path::new("synthetic-raid-return"), "fixture", true);
    choose_notes(&mut app);
    app.init_resource::<crate::windows::Moves>()
        .init_resource::<RunStatus>()
        .add_message::<bevy::input::keyboard::KeyboardInput>()
        .add_message::<bevy::window::WindowFocused>()
        .add_message::<AppExit>()
        .add_systems(PreUpdate, crate::script::drive.before(crate::clicks::track))
        .add_systems(Update, crate::script::observe);
    let window = app
        .world_mut()
        .query_filtered::<Entity, With<bevy::window::PrimaryWindow>>()
        .single(app.world())
        .unwrap();
    app.world_mut().write_message(bevy::window::WindowFocused {
        window,
        focused: true,
    });
    let program = Program::parse("raid_motd(1, \"Scheduled text\")", Path::new(".")).unwrap();
    app.insert_resource(Script::from_program(program));
    for ms in (0..=512).step_by(16) {
        let mut time = app.world_mut().resource_mut::<Time<Real>>();
        let start = time.startup();
        time.update_with_instant(start + std::time::Duration::from_millis(ms));
        app.update();
    }
    assert_eq!(
        app.world().resource::<RunStatus>().phase(),
        Phase::Completed
    );
    let field = named(&mut app, WindowId::Raid, "MOTDInput");
    assert_eq!(
        app.world()
            .get::<bevy::text::EditableText>(field)
            .unwrap()
            .value()
            .to_string(),
        "Scheduled text"
    );
    assert!(receiver.try_recv().is_err());
}

#[test]
fn raid_return_authored_editor_retains_the_p99_capability_hold() {
    let (mut app, receiver) = fixture(Path::new("synthetic-raid-return"), "fixture", true);
    testing::enter_with(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        1,
        testing::player(7),
        None,
        Vec::new(),
    );
    testing::news(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        [WorldEvent::Raid(RaidUpdate::Created {
            leader: "Example".into(),
        })],
    );
    app.update();
    choose_notes(&mut app);
    assert!(draft(&mut app, 1, None).is_err());
    let update = named(&mut app, WindowId::Raid, "UpdateMOTDButton");
    click(&mut app, update);
    assert!(receiver.try_recv().is_err());
}
