//! Authored Raid controls through the normal release path, without a renderer.
use super::*;
use crate::raid::controls::Control;
use std::fmt::Write as _;

const BUTTONS: &[&str] = &[
    "RAID_InviteButton",
    "RAID_AcceptButton",
    "RAID_DeclineButton",
    "RAID_DisbandButton",
    "RAID_LockButton",
    "RAID_UnlockButton",
    "RAID_NoGroupButton",
    "RAID_RemoveLeaderButton",
    "RAID_MakeLeaderButton",
    "RAID_AddLooterButton",
    "RAID_RemoveLooterButton",
    "RAID_MainAssistButton",
    "RAID_MarkNPCButton",
    "RAID_FindPCButton",
    "RAID_DumpButton",
];

fn xml() -> String {
    let mut xml = drawing::xml().replace(
        "<ScreenID>RAID_OptionsButton</ScreenID><Size>",
        "<ScreenID>RAID_OptionsButton</ScreenID><Location><X>240</X><Y>90</Y></Location><Size>",
    );
    let mut pieces = String::new();
    let mut buttons = String::new();
    for (index, id) in BUTTONS
        .iter()
        .map(|id| (*id).to_owned())
        .chain((1..=12).map(|group| format!("RAID_Group{group}Button")))
        .enumerate()
    {
        // Keep actual pointer targets clear of the roster and one another.
        let x = (index % 8) * 30;
        let y = 90 + (index / 8) * 26;
        write!(&mut buttons, r#"<Button item="{id}"><ScreenID>{id}</ScreenID><Location><X>{x}</X><Y>{y}</Y></Location><Size><CX>20</CX><CY>20</CY></Size></Button>"#).unwrap();
        write!(&mut pieces, "<Pieces>{id}</Pieces>").unwrap();
    }
    xml = xml.replace(
        "<Page item=\"Members\">",
        &format!("{buttons}<Page item=\"Members\">"),
    );
    xml.replace(
        "<Pieces>Options</Pieces>",
        &format!("<Pieces>Options</Pieces>{pieces}"),
    )
}

fn setup() -> (App, mpsc::Receiver<ClientCommand>) {
    let (mut app, receiver) =
        fixture_xml(Path::new("synthetic-raid-members"), "fixture", Some(&xml()));
    drawing::prepare(&mut app);
    (app, receiver)
}

#[track_caller]
fn state(app: &mut App, id: &str, enabled: bool, shown: bool) {
    let entity = named(app, WindowId::Raid, id);
    assert_eq!(
        app.world().get::<Control>(entity).unwrap().enabled(),
        enabled,
        "{id}"
    );
    assert_eq!(
        app.world().get::<Node>(entity).unwrap().display != Display::None,
        shown,
        "{id}"
    );
    assert_eq!(app.world().get::<Greyed>(entity).is_none(), enabled, "{id}");
}

fn locked(app: &mut App, value: bool) {
    testing::news(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        [WorldEvent::Raid(RaidUpdate::Locked {
            locked: value,
            by: "Example".into(),
        })],
    );
    app.update();
}

fn members(app: &mut App) {
    for id in ["RAID_DisbandButton", "RAID_OptionsButton"] {
        state(app, id, true, true);
    }
    state(app, "RAID_LockButton", false, true);
    state(app, "RAID_UnlockButton", false, false);
    for id in [
        "RAID_InviteButton",
        "RAID_NoGroupButton",
        "RAID_RemoveLeaderButton",
        "RAID_MakeLeaderButton",
        "RAID_AddLooterButton",
        "RAID_RemoveLooterButton",
        "RAID_MainAssistButton",
        "RAID_MarkNPCButton",
    ] {
        state(app, id, false, true);
    }
    for group in 1..=12 {
        state(app, &format!("RAID_Group{group}Button"), false, true);
    }
    state(app, "UpdateMOTDButton", false, false);
}

#[test]
fn raid_member_controls_swap_leader_lock_and_group_states_without_member_privilege() {
    let (mut app, receiver) = setup();
    state(&mut app, "RAID_LockButton", true, true);
    state(&mut app, "RAID_UnlockButton", false, false);
    state(&mut app, "RAID_Group1Button", false, true);
    let group = named(&mut app, WindowId::Raid, "RAID_Group1Button");
    click(&mut app, group);
    assert!(receiver.try_recv().is_err());
    locked(&mut app, true);
    state(&mut app, "RAID_LockButton", false, false);
    state(&mut app, "RAID_UnlockButton", true, true);
    state(&mut app, "RAID_Group1Button", true, true);
    // The synthetic fixture grants every capability. Native presentation permits
    // this button here; real sessions retain their narrower capability list.
    state(&mut app, "RAID_RemoveLeaderButton", true, true);
    drawing::leader(&mut app, "Friend");
    members(&mut app);
    click(&mut app, group);
    assert!(receiver.try_recv().is_err());
    locked(&mut app, false);
    members(&mut app);
    options_cycle(&mut app);
    let disband = named(&mut app, WindowId::Raid, "RAID_DisbandButton");
    click(&mut app, disband);
    assert!(
        matches!(receiver.try_recv(), Ok(ClientCommand::Raid(s)) if matches!(s.command, RaidCommand::Leave | RaidCommand::Remove { .. }))
    );
}

#[test]
fn raid_member_motd_update_hides_whole_button_and_rechecks_role_on_release() {
    let (mut app, receiver) = setup();
    choose_notes(&mut app);
    let update = named(&mut app, WindowId::Raid, "UpdateMOTDButton");
    state(&mut app, "UpdateMOTDButton", false, true);
    assert_eq!(draft(&mut app, 1, None), Ok(()));
    app.update();
    state(&mut app, "UpdateMOTDButton", true, true);
    crate::clicks::testing::press(&mut app, Some(update));
    drawing::leader(&mut app, "Friend");
    crate::clicks::testing::release(&mut app, Some(update));
    state(&mut app, "UpdateMOTDButton", false, false);
    drawing::surfaces(&mut app, Some(details::MotdSurface::Viewer));
    assert!(receiver.try_recv().is_err());
    drawing::leader(&mut app, "Example");
    // Existing draft storage survives a leadership-only update. Availability is
    // restored, but the earlier release was still rejected while not leader.
    state(&mut app, "UpdateMOTDButton", true, true);
    assert_eq!(draft(&mut app, 1, None), Ok(()));
    click(&mut app, update);
    assert!(
        matches!(receiver.try_recv(), Ok(ClientCommand::Raid(s)) if matches!(s.command, RaidCommand::SetMotd { .. }))
    );
    // An authoritative equal MOTD removes changed-text eligibility.
    testing::news(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        [WorldEvent::Raid(RaidUpdate::Motd {
            text: "New raid text".into(),
        })],
    );
    app.update();
    state(&mut app, "UpdateMOTDButton", false, true);
    click(&mut app, update);
    assert!(receiver.try_recv().is_err());
}

#[test]
fn raid_member_controls_keep_selected_loot_mode_and_p99_capability_gates() {
    let (mut app, receiver) = setup();
    for value in [None, Some(1), Some(2), Some(3)] {
        if let Some(value) = value {
            testing::news(
                &mut app.world_mut().resource_mut::<OnlineState>(),
                [WorldEvent::Raid(RaidUpdate::LootType { value })],
            );
            app.update();
        }
        state(&mut app, "RAID_AddLooterButton", value == Some(3), true);
    }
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
    state(&mut app, "RAID_LockButton", false, true);
    let lock = named(&mut app, WindowId::Raid, "RAID_LockButton");
    click(&mut app, lock);
    assert!(receiver.try_recv().is_err());
}

#[test]
#[ignore = "requires EQ_PROBE_INSTALL with the default and Velious Titanium skins"]
fn raid_member_controls_installed_motd_and_authored_velious_without_opt_in() {
    super::geometry_probe::raid_list_geometry_installed_default_authored_and_resized();
    super::geometry_probe::raid_list_geometry_installed_velious_keeps_the_selected_authored_size();
    let directory = std::path::PathBuf::from(std::env::var_os("EQ_PROBE_INSTALL").unwrap());
    let (mut app, receiver) = fixture(&directory, "default", false);
    drawing::prepare(&mut app);
    drawing::leader(&mut app, "Friend");
    members(&mut app);
    drawing::page(&mut app, 1);
    drawing::surfaces(&mut app, Some(details::MotdSurface::Viewer));
    let update = named(&mut app, WindowId::Raid, "UpdateMOTDButton");
    assert!(
        !drawing::visible(app.world(), update),
        "whole button including caption must be hidden"
    );
    click(&mut app, update);
    assert!(receiver.try_recv().is_err());
    // Ordinary Velious uses its selected XML, whether hidden or nonhidden;
    // it must neither acquire a forced size nor borrow Default's controls.
    let (mut app, receiver) = fixture(&directory, "velious", false);
    drawing::prepare(&mut app);
    drawing::leader(&mut app, "Friend");
    app.world_mut()
        .resource_mut::<crate::options::OptionsState>()
        .options
        .qol
        .set(Fix::HiddenWindows, false);
    app.update();
    if super::geometry_probe::authored_raid_visible(&mut app, &directory, "velious") {
        members(&mut app);
        choose_notes(&mut app);
        state(&mut app, "UpdateMOTDButton", false, false);
    }
    assert!(receiver.try_recv().is_err());
}

/// This single-window synthetic fixture uses disjoint sibling rectangles. Give
/// its headless pointer the ordinary parent-before-child painter order too.
fn pointer_stack(app: &mut App) {
    let ordered: Vec<_> = app
        .world_mut()
        .query_filtered::<Entity, With<Node>>()
        .iter(app.world())
        .map(|entity| {
            let mut depth = 0;
            let mut ancestor = entity;
            while let Some(parent) = app.world().get::<ChildOf>(ancestor) {
                depth += 1;
                ancestor = parent.parent();
            }
            (entity, depth)
        })
        .collect();
    for (entity, depth) in ordered {
        app.world_mut()
            .entity_mut(entity)
            .insert(bevy::ui::ComputedStackIndex(depth));
    }
}

fn run_script(app: &mut App, source: &str) {
    use crate::script::{Phase, Program, RunStatus, Script};
    pointer_stack(app);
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
    app.insert_resource(Script::from_program(
        Program::parse(source, Path::new(".")).unwrap(),
    ));
    for ms in (0..=1536).step_by(16) {
        let mut time = app.world_mut().resource_mut::<Time<Real>>();
        let start = time.startup();
        time.update_with_instant(start + std::time::Duration::from_millis(ms));
        app.update();
        // This headless app has no InputPlugin to clear per-frame edges. A
        // release must not retain the preceding frame's just-pressed bit.
        app.world_mut()
            .resource_mut::<ButtonInput<MouseButton>>()
            .clear();
    }
    assert_eq!(
        app.world().resource::<RunStatus>().phase(),
        Phase::Completed,
        "{:?}",
        app.world().resource::<RunStatus>()
    );
}

#[test]
fn raid_member_scripted_lock_release_cannot_queue_a_leader_command() {
    let (mut app, receiver) = setup();
    drawing::leader(&mut app, "Friend");
    state(&mut app, "RAID_LockButton", false, true);
    let lock = named(&mut app, WindowId::Raid, "RAID_LockButton");
    assert!(app.world().get::<InheritedVisibility>(lock).unwrap().get());
    assert!(
        app.world()
            .get::<ComputedNode>(lock)
            .unwrap()
            .size()
            .min_element()
            > 0.0
    );
    run_script(&mut app, r#"click("raid", "lock")"#);
    assert!(receiver.try_recv().is_err());
    assert!(
        !app.world()
            .resource::<OnlineState>()
            .world()
            .raid()
            .unwrap()
            .locked
    );
    state(&mut app, "RAID_LockButton", false, true);
}

#[test]
fn raid_member_scripted_leader_draft_then_update_uses_a_fresh_eligible_press() {
    let (mut app, receiver) = setup();
    choose_notes(&mut app);
    run_script(
        &mut app,
        r#"raid_motd(1, "Scripted MOTD")
click("button", "raid", "UpdateMOTDButton")"#,
    );
    assert!(
        matches!(receiver.try_recv(), Ok(ClientCommand::Raid(s)) if s.command == RaidCommand::SetMotd { text: "Scripted MOTD".into() })
    );
    assert!(receiver.try_recv().is_err());
    assert_eq!(
        app.world()
            .resource::<OnlineState>()
            .world()
            .raid()
            .unwrap()
            .motd
            .as_deref(),
        Some("Received MOTD")
    );
}

#[test]
fn raid_member_disabled_press_cannot_become_a_leader_click_after_promotion() {
    let (mut app, receiver) = setup();
    drawing::leader(&mut app, "Friend");
    let lock = named(&mut app, WindowId::Raid, "RAID_LockButton");
    state(&mut app, "RAID_LockButton", false, true);
    crate::clicks::testing::press(&mut app, Some(lock));
    drawing::leader(&mut app, "Example");
    state(&mut app, "RAID_LockButton", true, true);
    crate::clicks::testing::release(&mut app, Some(lock));
    assert!(
        receiver.try_recv().is_err(),
        "the disabled press must not arm a later command"
    );
    click(&mut app, lock);
    assert!(
        matches!(receiver.try_recv(), Ok(ClientCommand::Raid(s)) if s.command == RaidCommand::Lock { locked: true })
    );
    assert!(receiver.try_recv().is_err());
}

#[test]
fn raid_member_scripted_row_selection_then_disband_leaves_self() {
    let (mut app, receiver) = setup();
    drawing::leader(&mut app, "Friend");
    let before = app
        .world()
        .resource::<OnlineState>()
        .world()
        .raid()
        .cloned();
    run_script(
        &mut app,
        r#"click("raid_row", "grouped", 1)
click("button", "raid", "RAID_DisbandButton")"#,
    );
    assert_eq!(
        app.world().resource::<RaidChoice>().0.as_deref(),
        Some("Grouped")
    );
    assert!(
        matches!(receiver.try_recv(), Ok(ClientCommand::Raid(s)) if s.command == RaidCommand::Leave)
    );
    assert!(receiver.try_recv().is_err());
    assert_eq!(
        app.world().resource::<OnlineState>().world().raid(),
        before.as_ref()
    );
}

#[test]
fn raid_leader_scripted_row_selection_then_disband_removes_only_that_member() {
    let (mut app, receiver) = setup();
    let before = app
        .world()
        .resource::<OnlineState>()
        .world()
        .raid()
        .cloned();
    run_script(
        &mut app,
        r#"click("raid_row", "grouped", 1)
click("button", "raid", "RAID_DisbandButton")"#,
    );
    assert_eq!(
        app.world().resource::<RaidChoice>().0.as_deref(),
        Some("Grouped")
    );
    assert!(
        matches!(receiver.try_recv(), Ok(ClientCommand::Raid(s)) if s.command == RaidCommand::Remove { name: "Grouped".into() })
    );
    assert!(receiver.try_recv().is_err());
    assert_eq!(
        app.world().resource::<OnlineState>().world().raid(),
        before.as_ref()
    );
}

#[test]
fn raid_member_disband_release_after_role_change_cancels_until_a_fresh_press() {
    let (mut app, receiver) = setup();
    let disband = named(&mut app, WindowId::Raid, "RAID_DisbandButton");
    app.world_mut().resource_mut::<RaidChoice>().0 = Some("Friend".into());
    app.update();
    crate::clicks::testing::press(&mut app, Some(disband));
    drawing::leader(&mut app, "Friend");
    crate::clicks::testing::release(&mut app, Some(disband));
    assert!(
        receiver.try_recv().is_err(),
        "leadership loss must not turn Remove into Leave"
    );
    click(&mut app, disband);
    assert!(
        matches!(receiver.try_recv(), Ok(ClientCommand::Raid(s)) if s.command == RaidCommand::Leave)
    );
    assert!(receiver.try_recv().is_err());
}

#[test]
fn raid_member_disband_retains_the_raiding_capability_hold() {
    let (mut app, receiver) = setup();
    testing::enter_with(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        2,
        testing::player(7),
        None,
        Vec::new(),
    );
    testing::news(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        [
            WorldEvent::Raid(RaidUpdate::Created {
                leader: "Friend".into(),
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
    app.update();
    app.world_mut().resource_mut::<RaidChoice>().0 = Some("Friend".into());
    app.update();
    state(&mut app, "RAID_DisbandButton", false, true);
    let disband = named(&mut app, WindowId::Raid, "RAID_DisbandButton");
    click(&mut app, disband);
    assert!(receiver.try_recv().is_err());
}
