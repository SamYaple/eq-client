use super::*;
use crate::chat::{ChatState, commands::Runner};
use crate::controls_base::Interaction;
use crate::online::testing;
use crate::outbox::Outbox;
use eq_client_core::{
    ClientCommand, PostureState, WorldEvent,
    group::{GroupCommand, GroupUpdate, InvitationId, InvitationKind},
};

fn admitted() -> OnlineState {
    let mut online = OnlineState::new(true);
    testing::admit(&mut online, 7, testing::player(1));
    testing::spawn_entry(
        &mut online,
        2,
        eq_client_core::SpawnState {
            kind: SpawnKind::Player,
            name: "Friend".into(),
            ..testing::pet(2, 0)
        },
    );
    testing::spawn_entry(&mut online, 3, testing::pet(3, 1));
    online
}

#[test]
fn invite_needs_another_player_and_a_group_leader_with_a_free_slot() {
    let mut online = admitted();
    assert!(Button::Invite.shown(online.world(), false, false));
    assert!(!Button::Follow.shown(online.world(), false, false));
    assert!(!Button::Disband.enabled(online.world(), None, false));
    for (target, wanted) in [
        (None, false),
        (Some(1), false),
        (Some(3), false),
        (Some(2), true),
    ] {
        online.select_target(target);
        assert_eq!(Button::Invite.enabled(online.world(), None, false), wanted);
    }
    for (leader, groupsize, wanted) in [
        ("Friend", 1, false),
        ("Example", 5, false),
        ("Example", 4, true),
    ] {
        testing::news(
            &mut online,
            [WorldEvent::Group(GroupUpdate::Members {
                leader: leader.into(),
                members: (0..groupsize)
                    .map(|index| format!("Member{index}"))
                    .collect(),
            })],
        );
        assert_eq!(Button::Invite.enabled(online.world(), None, false), wanted);
        assert!(Button::Disband.enabled(online.world(), None, false));
        assert!(!Button::Follow.enabled(online.world(), None, false));
    }
}

fn group_button(id: &str) -> eq_client_assets::sidl::Button {
    use eq_client_assets::{sidl, ui::Area};
    let area = Area {
        x: 0.0,
        y: 0.0,
        width: 52.0,
        height: 22.0,
    };
    sidl::Button {
        id: Some(id.into()),
        area,
        placed: true,
        anchors: None,
        look: sidl::ButtonLook::default(),
        checkbox: false,
        text: None,
        text_color: None,
        font: None,
        decal: None,
        decal_area: None,
        decal_grid: None,
        tooltip: None,
    }
}

fn group_control(app: &mut App, id: &str) -> Entity {
    use crate::{
        skinned::{Site, bound},
        windows::WindowId,
    };
    let button = group_button(id);
    let area = button.area;
    let owner = WindowId::Group;
    let binding = bound(id, crate::window_skins::owner(owner)).unwrap();
    let entity = app
        .world_mut()
        .spawn((
            Interaction::None,
            Visibility::Inherited,
            binding.twin.unwrap(),
        ))
        .id();
    binding.attach(
        &mut app.world_mut().commands().entity(entity),
        &Site {
            button: &button,
            area,
            owner,
        },
    );
    app.world_mut().flush();
    entity
}

#[test]
fn ungrouped_window_keeps_both_controls_and_applies_the_actions_gate_on_release() {
    use crate::windows::{Shown, WindowId};
    let (tx, rx) = std::sync::mpsc::sync_channel(4);
    let mut app = App::new();
    crate::clicks::testing::install(&mut app);
    app.insert_resource(admitted())
        .insert_resource(Outbox::new(Some(tx)))
        .init_resource::<ChatState>()
        .init_resource::<eq_client_state::asks::Asks>()
        .insert_resource(crate::slash_commands::all())
        .init_resource::<Shown>()
        .add_systems(
            Update,
            (show, crate::chat::slash_buttons::press, press).chain(),
        );
    let invite = group_control(&mut app, "InviteButton");
    let disband = group_control(&mut app, "DisbandButton");
    assert!(app.world().resource::<Shown>().displayed(WindowId::Group));
    for (entity, action) in [(invite, Button::Invite), (disband, Button::Disband)] {
        crate::clicks::testing::click(&mut app, entity);
        assert!(rx.try_recv().is_err());
        assert_eq!(app.world().get::<Button>(entity), Some(&action));
        assert!(!action.enabled(app.world().resource::<OnlineState>().world(), None, false));
        assert_eq!(
            app.world().get::<Visibility>(entity),
            Some(&Visibility::Inherited)
        );
    }
    app.world_mut()
        .resource_mut::<OnlineState>()
        .select_target(Some(2));
    crate::clicks::testing::click(&mut app, invite);
    let ClientCommand::Group(invitation) = rx.try_recv().unwrap() else {
        panic!("expected an invitation")
    };
    assert_eq!(invitation.stamp.session_id, 7);
    assert_eq!(
        invitation.command,
        GroupCommand::Invite {
            name: "Friend".into()
        }
    );
    testing::news(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        [WorldEvent::Group(GroupUpdate::Members {
            leader: "Friend".into(),
            members: vec!["Friend".into()],
        })],
    );
    crate::clicks::testing::click(&mut app, disband);
    let ClientCommand::Group(leave) = rx.try_recv().unwrap() else {
        panic!("expected disband")
    };
    assert_eq!(leave.stamp.session_id, 7);
    assert_eq!(leave.command, GroupCommand::Disband);
    assert!(rx.try_recv().is_err());
    // Only the invitation twin system owns this control's visibility.
    app.world_mut()
        .entity_mut(disband)
        .insert(Visibility::Hidden);
    app.update();
    assert_eq!(
        app.world().get::<Visibility>(disband),
        Some(&Visibility::Hidden)
    );
}

#[test]
fn a_waiting_invitation_selects_follow_and_binds_both_answers_to_the_inviter() {
    let mut online = admitted();
    let id = InvitationId::new(12);
    testing::news(
        &mut online,
        [WorldEvent::Group(GroupUpdate::Invited {
            inviter: "Leader".into(),
            player: "Example".into(),
            kind: InvitationKind::Initial,
            id,
        })],
    );
    let (tx, rx) = std::sync::mpsc::sync_channel(4);
    let outbox = Outbox::new(Some(tx));
    let mut chat = ChatState::default();
    let mut asks = eq_client_state::asks::Asks::default();
    let mut runner = Runner {
        chat: &mut chat,
        asks: &mut asks,
        commands: &crate::slash_commands::all(),
        online: &mut online,
        outbox: &outbox,
        qol: &eq_client_core::qol::Settings::default(),
    };
    for target in [None, Some(2), Some(3)] {
        runner.online.select_target(target);
        assert!(!Button::Invite.shown(runner.online.world(), false, false));
        assert!(!Button::Invite.enabled(runner.online.world(), None, false));
        assert!(Button::Follow.shown(runner.online.world(), false, false));
        assert!(Button::Follow.enabled(runner.online.world(), None, false));
        assert!(Button::Disband.enabled(runner.online.world(), None, false));
    }
    assert_eq!(
        crate::hud::hotbar::command(eq_client_core::hotbar::Binding::Follow),
        Some("/follow")
    );
    for button in [Button::Invite, Button::Follow, Button::Disband] {
        activate(button, &mut runner, (None, None));
    }
    let ClientCommand::Group(follow) = rx.try_recv().unwrap() else {
        panic!("expected a group acceptance");
    };
    let ClientCommand::Group(decline) = rx.try_recv().unwrap() else {
        panic!("expected a group decline");
    };
    assert_eq!(follow.stamp.session_id, 7);
    assert_eq!(
        follow.command,
        GroupCommand::Follow {
            inviter: "Leader".into(),
            invitation_id: id
        }
    );
    assert_eq!(decline.stamp.session_id, 7);
    assert_eq!(
        decline.command,
        GroupCommand::Decline {
            inviter: "Leader".into(),
            invitation_id: id
        }
    );
    assert_eq!(
        rx.try_recv().err(),
        Some(std::sync::mpsc::TryRecvError::Empty)
    );
}

#[test]
fn the_actions_window_changes_the_existing_pace_while_seated_without_a_send() {
    let mut online = admitted();
    testing::news(
        &mut online,
        [WorldEvent::Posture {
            spawn_id: 1,
            posture: PostureState::Sitting,
        }],
    );
    let mut controls = Controls::default();
    controls.granted.walk_speed = Some(10.0);
    let (tx, rx) = std::sync::mpsc::sync_channel(2);
    let outbox = Outbox::new(Some(tx));
    let mut chat = ChatState::default();
    let mut asks = eq_client_state::asks::Asks::default();
    let mut runner = Runner {
        chat: &mut chat,
        asks: &mut asks,
        commands: &crate::slash_commands::all(),
        online: &mut online,
        outbox: &outbox,
        qol: &eq_client_core::qol::Settings::default(),
    };
    for walking in [true, false] {
        let pace = Button::Pace { walking };
        assert!(pace.shown(runner.online.world(), controls.choices.walking, false));
        assert!(pace.enabled(runner.online.world(), Some(&controls), false));
        activate(pace, &mut runner, (Some(&mut controls), None));
        assert_eq!(controls.choices.walking, walking);
        assert!(!pace.shown(runner.online.world(), controls.choices.walking, false));
        assert_eq!(
            runner.online.world().posture(1),
            Some(PostureState::Sitting)
        );
    }
    assert_eq!(
        rx.try_recv().err(),
        Some(std::sync::mpsc::TryRecvError::Empty)
    );
}

#[test]
fn an_actions_invite_click_uses_the_ordinary_command_and_ineligible_clicks_send_nothing() {
    let (tx, rx) = std::sync::mpsc::sync_channel(2);
    let mut app = App::new();
    crate::clicks::testing::install(&mut app);
    app.insert_resource(admitted())
        .insert_resource(Outbox::new(Some(tx)))
        .init_resource::<ChatState>()
        .init_resource::<eq_client_state::asks::Asks>()
        .insert_resource(crate::slash_commands::all())
        .add_systems(
            Update,
            (show, crate::chat::slash_buttons::press, press).chain(),
        );
    let invite = app
        .world_mut()
        .spawn((Interaction::None, Visibility::Hidden, Button::Invite))
        .id();
    crate::clicks::testing::click(&mut app, invite);
    assert_eq!(
        rx.try_recv().err(),
        Some(std::sync::mpsc::TryRecvError::Empty)
    );

    app.world_mut()
        .resource_mut::<OnlineState>()
        .select_target(Some(2));
    crate::clicks::testing::click(&mut app, invite);
    let ClientCommand::Group(invite) = rx.try_recv().unwrap() else {
        panic!("expected an invitation");
    };
    assert_eq!(invite.stamp.session_id, 7);
    assert_eq!(
        invite.command,
        GroupCommand::Invite {
            name: "Friend".into()
        }
    );
    assert_eq!(
        rx.try_recv().err(),
        Some(std::sync::mpsc::TryRecvError::Empty)
    );
}

fn label_layout(app: &mut App, scale: f32) {
    use bevy::{
        app::{HierarchyPropagatePlugin, PropagateSet, TaskPoolPlugin},
        asset::AssetPlugin,
        camera::{ComputedCameraValues, RenderTargetInfo},
        image::ImagePlugin,
        text::TextPlugin,
        ui::{
            ui_layout_system,
            ui_surface::UiSurface,
            update::{propagate_ui_target_cameras, update_clipping_system},
            widget::{measure_text_system, text_system},
        },
    };
    app.add_plugins((
        TaskPoolPlugin::default(),
        AssetPlugin::default(),
        ImagePlugin::default(),
        TextPlugin,
        bevy::camera::visibility::VisibilityPlugin,
    ))
    .init_resource::<Assets<Mesh>>()
    .init_resource::<Assets<bevy::mesh::skinning::SkinnedMeshInverseBindposes>>()
    .add_plugins(HierarchyPropagatePlugin::<ComputedUiTargetCamera>::new(
        PostUpdate,
    ))
    .add_plugins(HierarchyPropagatePlugin::<ComputedUiRenderTargetInfo>::new(
        PostUpdate,
    ))
    .init_resource::<UiSurface>()
    .init_resource::<bevy::text::RemSize>()
    .insert_resource(UiScale(scale))
    .add_systems(
        PostUpdate,
        (
            propagate_ui_target_cameras,
            measure_text_system,
            ui_layout_system,
            text_system,
            update_clipping_system,
        )
            .chain()
            .after(bevy::text::load_font_assets_into_font_collection)
            .after(bevy::text::detect_text_needs_rerender),
    )
    .configure_sets(
        PostUpdate,
        PropagateSet::<ComputedUiTargetCamera>::default()
            .after(propagate_ui_target_cameras)
            .before(measure_text_system),
    )
    .configure_sets(
        PostUpdate,
        PropagateSet::<ComputedUiRenderTargetInfo>::default()
            .after(propagate_ui_target_cameras)
            .before(measure_text_system),
    );
    app.world_mut().spawn((
        Camera2d,
        Camera {
            computed: ComputedCameraValues {
                target_info: Some(RenderTargetInfo {
                    physical_size: UVec2::new(1000, 900),
                    scale_factor: 1.0,
                }),
                ..default()
            },
            ..default()
        },
    ));
}

fn label_online() -> OnlineState {
    let mut player = testing::player(1);
    player.class = Some(9);
    let mut skills = vec![0; 100];
    for skill in [9, 55] {
        skills[skill] = 10;
    }
    player.skills = Some(skills);
    let mut online = OnlineState::new(true);
    testing::admit(&mut online, 7, player);
    online
}

fn face_button(
    app: &mut App,
    owner: crate::windows::WindowId,
    id: &str,
    words: &str,
    dimensions: Vec2,
    x: Option<u32>,
) -> Entity {
    use bevy::ecs::system::RunSystemOnce;
    use eq_client_assets::{
        sidl::{Button as Authored, ButtonLook, Piece},
        ui::Area,
    };
    let button = Authored {
        id: Some(id.into()),
        area: Area {
            x: 0.0,
            y: 0.0,
            width: dimensions.x,
            height: dimensions.y,
        },
        placed: true,
        anchors: None,
        look: ButtonLook {
            normal: x.map(|x| Piece {
                texture: "faces.tga".into(),
                x,
                y: 0,
                width: 12,
                height: 12,
            }),
            ..default()
        },
        checkbox: false,
        text: Some(words.into()),
        text_color: Some([222, 225, 230]),
        font: if id.starts_with("ASP_") {
            Some(2)
        } else if id.starts_with("AMP_") {
            None
        } else {
            Some(1)
        },
        decal: None,
        decal_area: None,
        decal_grid: None,
        tooltip: None,
    };
    let parent = app
        .world_mut()
        .run_system_once(move |mut commands: Commands, mut art: crate::sheets::Art| {
            let mut root = commands.spawn(Node {
                width: px(dimensions.x),
                height: px(dimensions.y),
                ..default()
            });
            root.with_children(|inner| {
                crate::skinned::button(
                    inner,
                    &mut art,
                    &button,
                    &button.area,
                    crate::window_skins::owner(owner),
                    &[],
                );
            });
            root.id()
        })
        .unwrap();
    let button = app.world().get::<Children>(parent).unwrap()[0];
    assert_eq!(app.world().get::<ImageNode>(button).is_some(), x.is_some());
    button
}

fn label_button(app: &mut App, id: &str, words: &str, dimensions: Vec2) -> Entity {
    face_button(
        app,
        crate::windows::WindowId::ActionsWindow,
        id,
        words,
        dimensions,
        Some(12),
    )
}

fn label_scene(scale: f32) -> App {
    let mut app = crate::testing::app();
    let online = label_online();
    let mut choices = crate::abilities::Choices::default();
    for (id, skill) in [
        ("AAP_FirstAbilityButton", 9),
        ("AAP_SecondAbilityButton", 55),
        ("ACP_FirstAbilityButton", 9),
    ] {
        choices.choose(
            online.world(),
            crate::abilities::AbilityButton::named(id).unwrap(),
            crate::abilities::choices::Slot::Skill(skill),
        );
    }
    choices.choose(
        online.world(),
        crate::abilities::AbilityButton::named("AAP_ThirdAbilityButton").unwrap(),
        crate::abilities::choices::Slot::Empty,
    );
    app.insert_resource(online)
        .insert_resource(choices)
        .insert_resource(crate::socials::State::bound_for_test("/social set Test | /sit").0)
        .add_systems(
            Update,
            (crate::abilities::present, crate::socials::page::present).chain(),
        );
    label_layout(&mut app, scale);
    // Three cuts of one sheet. The frame is the opposite colour of the
    // caption area, and the third cut has no visible face.
    let sheet = image::RgbaImage::from_fn(36, 12, |x, y| {
        let inside = (3..9).contains(&(x % 12)) && (3..9).contains(&y);
        let v = if (x < 12) == inside { 40 } else { 225 };
        image::Rgba([v, v, v, if x < 24 { 255 } else { 0 }])
    });
    app.world_mut()
        .resource_mut::<crate::ViewerSettings>()
        .0
        .eq_directory = Some(".".into());
    crate::sheets::testing::sheet(&mut app, "faces.tga", sheet);
    app
}

fn label_text(app: &mut App, button: Entity) -> Entity {
    app.world_mut()
        .query::<(Entity, &Text)>()
        .iter(app.world())
        .find_map(|(entity, _)| {
            let mut parent = entity;
            while let Some(above) = app.world().get::<ChildOf>(parent) {
                parent = above.parent();
                if parent == button {
                    return Some(entity);
                }
            }
            None
        })
        .unwrap()
}

fn label_ready(app: &mut App) {
    for _ in 0..8 {
        app.update();
        let world = app.world_mut();
        let expected = world
            .query::<&Text>()
            .iter(world)
            .filter(|text| !text.0.is_empty())
            .count();
        let ready = world
            .query::<(&Text, &bevy::text::TextLayoutInfo)>()
            .iter(world)
            .filter(|(text, layout)| !text.0.is_empty() && !layout.glyphs.is_empty())
            .count();
        if expected > 0 && ready == expected {
            return;
        }
    }
    panic!("Actions labels did not shape");
}

#[test]
fn actions_labels_center_real_text_on_both_axes_and_keep_bind_wound_on_two_lines() {
    for scale in [1.0, 1.5] {
        for main_width in [90.0, 134.0] {
            let mut app = label_scene(scale);
            let mut roots = Vec::new();
            for (id, words, size) in [
                ("AAP_FirstAbilityButton", "", Vec2::splat(40.0)),
                ("AAP_SecondAbilityButton", "", Vec2::splat(40.0)),
                ("ACP_FirstAbilityButton", "", Vec2::splat(40.0)),
                ("AMP_CampButton", "Camp", Vec2::new(main_width, 20.0)),
                ("ASP_SocialButton1", "", Vec2::new(50.0, 20.0)),
                ("AAP_ThirdAbilityButton", "", Vec2::splat(40.0)),
            ] {
                roots.push(label_button(&mut app, id, words, size));
            }
            label_ready(&mut app);
            let mut heights = Vec::new();
            for root in &roots {
                let text = label_text(&mut app, *root);
                let world = app.world();
                let social = world.get::<crate::socials::page::Caption>(text).is_some();
                assert_eq!(
                    world.get::<TextColor>(text).unwrap().0,
                    if social {
                        Color::srgb_u8(32, 32, 32)
                    } else {
                        Color::BLACK
                    }
                );
                assert_eq!(
                    world.get::<TextFont>(text).unwrap().font_size,
                    crate::theme::font(if social {
                        crate::theme::Size::Body
                    } else {
                        crate::theme::Size::Small
                    })
                    .font_size
                );
                if world.get::<Text>(text).unwrap().0.is_empty() {
                    continue;
                }
                let rect = crate::windows::logical_rect(
                    world.get::<ComputedNode>(text).unwrap(),
                    world.get::<UiGlobalTransform>(text).unwrap(),
                );
                let outer = crate::windows::logical_rect(
                    world.get::<ComputedNode>(*root).unwrap(),
                    world.get::<UiGlobalTransform>(*root).unwrap(),
                );
                assert!(
                    (rect.center() - outer.center()).abs().max_element() <= 1.0,
                    "{scale}: {rect:?} in {outer:?}"
                );
                assert!(rect.min.cmpge(outer.min).all() && rect.max.cmple(outer.max).all());
                heights.push(rect.height());
            }
            assert!(
                (heights[0] - 2.0 * heights[1]).abs() <= 1.0,
                "Bind Wound must have two centred lines"
            );
        }
    }
}

#[test]
fn actions_ability_ink_follows_the_face_after_presentation_and_retains_recovery_distinction() {
    use eq_client_core::{
        abilities::{Ability, AbilityAnswer},
        stamp::Admitted,
    };
    let mut app = label_scene(1.0);
    let button = label_button(&mut app, "AAP_SecondAbilityButton", "", Vec2::splat(40.0));
    let dark = face_button(
        &mut app,
        crate::windows::WindowId::ActionsWindow,
        "AAP_SecondAbilityButton",
        "",
        Vec2::splat(40.0),
        Some(0),
    );
    let place = crate::abilities::AbilityButton::named("AAP_SecondAbilityButton").unwrap();
    let other = app
        .world_mut()
        .spawn((
            crate::abilities::AbilityLabel(place),
            Text::default(),
            TextColor(Color::WHITE),
        ))
        .id();
    app.update();
    let label = label_text(&mut app, button);
    let light_ink = label_text(&mut app, dark);
    assert_eq!(app.world().get::<Text>(light_ink).unwrap().0, "Fishing");
    assert_eq!(
        app.world().get::<TextColor>(light_ink).unwrap().0,
        Color::WHITE
    );
    assert_eq!(app.world().get::<Text>(label).unwrap().0, "Fishing");
    assert_eq!(app.world().get::<TextColor>(label).unwrap().0, Color::BLACK);
    assert_eq!(
        app.world().get::<TextColor>(other).unwrap().0,
        crate::theme::INK_BRIGHT
    );
    testing::news(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        [WorldEvent::AbilityAnswer(Admitted {
            session_id: 7,
            event: AbilityAnswer::Used {
                ability: Ability::Fishing,
                ready_in: std::time::Duration::from_secs(30),
                string_id: None,
            },
        })],
    );
    app.update();
    assert_eq!(
        app.world().get::<TextColor>(light_ink).unwrap().0,
        Color::srgb_u8(175, 175, 175)
    );
    assert_eq!(
        app.world().get::<TextColor>(label).unwrap().0,
        Color::srgb_u8(80, 80, 80)
    );
    assert_eq!(
        app.world().get::<TextColor>(other).unwrap().0,
        crate::theme::INK_DIM
    );
}

#[test]
fn actions_captions_contrast_with_the_face_on_every_page_after_presentation() {
    use crate::windows::WindowId::ActionsWindow;
    for scale in [1.0, 1.5] {
        let mut app = label_scene(scale);
        let mut labels = Vec::new();
        for (x, normal, dim, social) in [(0, Color::WHITE, 175, 202), (12, Color::BLACK, 80, 32)] {
            for (id, words, expected) in [
                ("AMP_CampButton", "Camp", normal),
                ("AMP_InviteButton", "Invite", normal),
                ("AMP_FindButton", "Find", Color::srgb_u8(dim, dim, dim)),
                ("ACP_MeleeAttackButton", "Attack", normal),
                ("ACP_FirstAbilityButton", "", normal),
                ("AAP_FirstAbilityButton", "", normal),
                ("AAP_SecondAbilityButton", "", normal),
                ("AAP_ThirdAbilityButton", "", normal),
                ("AAP_FourthAbilityButton", "", normal),
                ("AAP_FifthAbilityButton", "", normal),
                ("AAP_SixthAbilityButton", "", normal),
                (
                    "ASP_SocialButton1",
                    "",
                    Color::srgb_u8(social, social, social),
                ),
            ] {
                let root = face_button(
                    &mut app,
                    ActionsWindow,
                    id,
                    words,
                    Vec2::splat(40.0),
                    Some(x),
                );
                labels.push((root, id, x, expected));
            }
        }
        label_ready(&mut app);
        for (root, id, x, expected) in labels {
            let text = label_text(&mut app, root);
            assert!(app.world().get::<Caption>(text).is_some());
            assert!(!app.world().get::<Text>(text).unwrap().0.is_empty(), "{id}");
            assert_eq!(
                app.world().get::<TextColor>(text).unwrap().0,
                expected,
                "{id}, x={x}, scale={scale}"
            );
        }
    }
}

#[test]
fn a_hot_buttons_words_contrast_with_its_face() {
    let mut app = label_scene(1.0);
    for (x, expected) in [(0, Color::WHITE), (12, Color::BLACK)] {
        let hotbar = crate::windows::WindowId::Actions;
        let size = Vec2::splat(40.0);
        let root = face_button(&mut app, hotbar, "HB_Button1", "", size, Some(x));
        let mut words = app
            .world_mut()
            .query_filtered::<&TextColor, With<crate::hud::hotbar::Words>>();
        assert_eq!(words.single(app.world()).unwrap().0, expected, "x={x}");
        app.world_mut().entity_mut(root).despawn();
    }
}

#[test]
fn transparent_or_absent_faces_and_other_windows_keep_the_supplied_ink() {
    use crate::windows::WindowId::{ActionsWindow, Group};
    let mut app = label_scene(1.0);
    for (owner, id, x) in [
        (ActionsWindow, "AMP_InviteButton", None),
        (ActionsWindow, "AMP_InviteButton", Some(24)),
        (Group, "InviteButton", Some(12)),
    ] {
        let root = face_button(&mut app, owner, id, "Invite", Vec2::splat(40.0), x);
        let text = label_text(&mut app, root);
        assert_eq!(
            app.world().get::<TextColor>(text).unwrap().0,
            Color::srgb_u8(222, 225, 230)
        );
    }
}

/// Draw both sets of controls with the real binding and `ScreenID` owners.
/// The two Group pairs occupy the same places, as in the installed skins.
fn group_and_actions(mut commands: Commands, mut art: crate::sheets::Art) {
    use crate::{skinned, windows::WindowId};
    use eq_client_assets::ui::Area;
    let inside = Area {
        x: 0.0,
        y: 0.0,
        width: 120.0,
        height: 24.0,
    };
    for (owner, left, buttons) in [
        (
            WindowId::Group,
            200.0,
            &[
                "InviteButton",
                "DisbandButton",
                "FollowButton",
                "DeclineButton",
            ][..],
        ),
        (
            WindowId::ActionsWindow,
            400.0,
            &["AMP_InviteButton", "AMP_DisbandButton", "AMP_FollowButton"][..],
        ),
    ] {
        commands
            .spawn((
                owner,
                skinned::at(left, 200.0, inside.width, inside.height),
                bevy::ui::FocusPolicy::Pass,
            ))
            .with_children(|root| {
                for &id in buttons {
                    let mut button = group_button(id);
                    if id.ends_with("DisbandButton") || id == "DeclineButton" {
                        button.area.x = 60.0;
                    }
                    skinned::button(
                        root,
                        &mut art,
                        &button,
                        &inside,
                        crate::window_skins::owner(owner),
                        &[],
                    );
                }
            });
    }
}

fn group_script_scene(online: OnlineState) -> (App, std::sync::mpsc::Receiver<ClientCommand>) {
    use crate::{
        clicks, group,
        script::{self, RunStatus},
        windows::{Moves, Shown, WindowId},
    };
    let (tx, rx) = std::sync::mpsc::sync_channel(4);
    let mut app = crate::testing::app();
    label_layout(&mut app, 1.0);
    app.insert_resource(online)
        .insert_resource(Outbox::new(Some(tx)))
        .init_resource::<Moves>()
        .init_resource::<RunStatus>()
        .add_message::<bevy::input::keyboard::KeyboardInput>()
        .add_message::<bevy::window::WindowFocused>()
        .add_message::<AppExit>()
        .add_systems(Startup, group_and_actions)
        .add_systems(PreUpdate, script::drive.before(clicks::track))
        .add_systems(
            Update,
            (
                script::observe,
                crate::readouts::show,
                show,
                group::join,
                crate::chat::slash_buttons::press,
                press,
            )
                .chain(),
        );
    app.world_mut()
        .resource_mut::<Shown>()
        .open(WindowId::ActionsWindow);
    app.update();
    app.update();
    let world = app.world_mut();
    let window = world
        .query_filtered::<Entity, With<bevy::window::PrimaryWindow>>()
        .single(world)
        .unwrap();
    world.write_message(bevy::window::WindowFocused {
        window,
        focused: true,
    });
    (app, rx)
}

fn scripted_group_button(
    online: OnlineState,
    source: &str,
    expected_id: &str,
    expected: &GroupCommand,
) {
    use crate::{
        clicks,
        script::{Phase, Program, RunStatus, Script},
        skinned,
        windows::WindowId,
    };
    let (mut app, rx) = group_script_scene(online);
    let world = app.world_mut();
    let mut buttons =
        world.query::<(Entity, &skinned::SkinId, &InheritedVisibility, &Interaction)>();
    let mut visible = |owner| {
        buttons
            .iter(world)
            .filter(|(_, skin, seen, _)| skin.window == owner && seen.get())
            .count()
    };
    assert_eq!(visible(WindowId::ActionsWindow), 2);
    assert_eq!(visible(WindowId::Group), 2);
    app.insert_resource(Script::from_program(
        Program::parse(source, std::path::Path::new(".")).unwrap(),
    ));
    let mut pressed = false;
    let mut released = false;
    for ms in (0..=640).step_by(16) {
        let mut time = app.world_mut().resource_mut::<Time<Real>>();
        let start = time.startup();
        time.update_with_instant(start + std::time::Duration::from_millis(ms));
        app.update();
        let world = app.world();
        for (entity, skin, _, interaction) in buttons.iter(world) {
            let clicked = world.resource::<clicks::LeftButton>().clicked(entity);
            if *interaction == Interaction::Pressed || clicked {
                assert_eq!(skin.id, expected_id);
                assert_eq!(skin.window, WindowId::Group);
                if clicked {
                    assert!(pressed && !released);
                    released = true;
                } else {
                    assert!(!released);
                    pressed = true;
                }
            }
        }
        if !released {
            assert!(rx.try_recv().is_err(), "command sent before release");
        }
        app.world_mut()
            .resource_mut::<ButtonInput<MouseButton>>()
            .clear();
    }
    let status = app.world().resource::<RunStatus>();
    assert_eq!(status.phase(), Phase::Completed, "{source}: {status:?}");
    assert!(released);
    let ClientCommand::Group(sent) = rx.try_recv().unwrap() else {
        panic!("expected group command")
    };
    assert_eq!(sent.stamp.session_id, 7);
    assert_eq!(&sent.command, expected);
    assert!(rx.try_recv().is_err());
}

#[test]
fn scripted_group_invite_releases_the_group_button_with_actions_open() {
    let mut online = admitted();
    online.select_target(Some(2));
    scripted_group_button(
        online,
        r#"click("group", "invite")"#,
        "InviteButton",
        &GroupCommand::Invite {
            name: "Friend".into(),
        },
    );
}

#[test]
fn scripted_group_disband_releases_the_group_button_with_actions_open() {
    let mut online = admitted();
    testing::news(
        &mut online,
        [WorldEvent::Group(GroupUpdate::Members {
            leader: "Friend".into(),
            members: vec!["Friend".into()],
        })],
    );
    scripted_group_button(
        online,
        r#"click("group", "disband")"#,
        "DisbandButton",
        &GroupCommand::Disband,
    );
}

#[test]
fn scripted_group_answers_use_the_visible_invitation_twins() {
    let id = InvitationId::new(12);
    for (source, screen, answer) in [
        (
            r#"click("group", "follow")"#,
            "FollowButton",
            GroupCommand::Follow {
                inviter: "Leader".into(),
                invitation_id: id,
            },
        ),
        (
            r#"click("group", "decline")"#,
            "DeclineButton",
            GroupCommand::Decline {
                inviter: "Leader".into(),
                invitation_id: id,
            },
        ),
    ] {
        let mut online = admitted();
        testing::news(
            &mut online,
            [WorldEvent::Group(GroupUpdate::Invited {
                inviter: "Leader".into(),
                player: "Example".into(),
                kind: InvitationKind::Initial,
                id,
            })],
        );
        scripted_group_button(online, source, screen, &answer);
    }
}
