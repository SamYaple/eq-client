use super::*;

mod songs;

fn synthetic_buff(spell_id: u32) -> eq_client_core::Buff {
    eq_client_core::Buff {
        spell_id,
        caster_level: 12,
        effect_type: 2,
        bard_modifier: 10,
        duration_ticks: 30,
        counters: 0,
        caster_id: 7,
    }
}

/// Spell 42, "Constructed buff", a lasting spell with its band's short
/// flag (field 154) as given.
fn constructed_buff(beneficial: bool, short: &str) -> SpellNames {
    let mut fields = vec!["0"; 203];
    fields[0] = "42";
    fields[1] = "Constructed buff";
    fields[83] = if beneficial { "1" } else { "0" };
    fields[154] = short;
    // A lasting spell: formula 3, up to 30 ticks.
    fields[16] = "3";
    fields[17] = "30";
    SpellNames::parse(&fields.join("^"))
}

fn cancellation_fixture(
    skinned: bool,
    beneficial: Option<bool>,
) -> (
    App,
    Entity,
    std::sync::mpsc::Receiver<eq_client_core::ClientCommand>,
) {
    let mut app = crate::testing::app();
    let (sender, receiver) = std::sync::mpsc::sync_channel(8);
    let mut online = OnlineState::new(true);
    crate::online::testing::admit(&mut online, 5, crate::online::testing::player(7));
    crate::online::testing::buffs(&mut online, BTreeMap::from([(3, synthetic_buff(42))]));
    let names = beneficial.map_or_else(SpellNames::default, |beneficial| {
        constructed_buff(beneficial, "0")
    });
    app.insert_resource(online)
        .insert_resource(names)
        .insert_resource(crate::outbox::Outbox::new(Some(sender)))
        .add_systems(Update, cancel);
    let mut button = app
        .world_mut()
        .spawn((Node::default(), Button, Interaction::Hovered));
    if skinned {
        button.insert(crate::skinned::Shows::Buff(
            eq_client_core::buffs::EffectWindow::Long,
            3,
        ));
    } else {
        button.insert(Entry(3));
    }
    let button_id = button.id();
    (app, button_id, receiver)
}

/// A Titanium table of 25 empty slots.
fn clear_buffs(app: &mut App) {
    crate::online::testing::news(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        [eq_client_core::WorldEvent::BuffSnapshot(vec![None; 25])],
    );
}

/// Spell 42 taking hold on the player, with this flag, read with the
/// app's spell data.
fn lands(app: &mut App, effect_flag: u8) {
    let names = app.world_mut().remove_resource::<SpellNames>().unwrap();
    crate::online::testing::news_with(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        [eq_client_core::WorldEvent::SpellEffect(
            eq_client_core::SpellEffect {
                target_id: 7,
                caster_id: 7,
                caster_level: 12,
                instrument_modifier: 10,
                spell_id: 42,
                spell_level: 12,
                effect_flag,
                push: None,
            },
        )],
        &names,
    );
    app.insert_resource(names);
}

#[test]
fn right_click_a_modelled_landing_cancels_the_record_the_program_holds() {
    for skinned in [false, true] {
        let (mut app, button, receiver) = cancellation_fixture(skinned, Some(true));
        clear_buffs(&mut app);
        let mut button = app.world_mut().entity_mut(button);
        if skinned {
            button.insert(Shows::Buff(eq_client_core::buffs::EffectWindow::Long, 0));
        } else {
            button.remove::<Entry>().insert(Unplaced(42));
        }
        // A flag with other bits set besides 4 takes hold too.
        lands(&mut app, 0x14);
        right_press(&mut app);
        right_release(&mut app);
        let eq_client_core::ClientCommand::Buff(Stamped {
            stamp,
            command: BuffCommand::Cancel(request),
        }) = receiver.try_recv().unwrap()
        else {
            panic!("wrong command")
        };
        assert_eq!(
            (stamp.session_id, request.slot, request.spell_id),
            (5, 0, 42)
        );
        assert!(matches!(
            &request.placement,
            Placement::Modelled(record) if record.spell_id == 42
        ));
        assert!(receiver.try_recv().is_err());
    }
}

fn right_press(app: &mut App) {
    app.world_mut()
        .resource_mut::<ButtonInput<MouseButton>>()
        .press(MouseButton::Right);
    app.update();
    app.world_mut()
        .resource_mut::<ButtonInput<MouseButton>>()
        .clear_just_pressed(MouseButton::Right);
}

fn right_release(app: &mut App) {
    app.world_mut()
        .resource_mut::<ButtonInput<MouseButton>>()
        .release(MouseButton::Right);
    app.update();
    app.world_mut()
        .resource_mut::<ButtonInput<MouseButton>>()
        .clear();
}

#[test]
fn right_click_submits_the_exact_current_beneficial_slot_in_both_presentations() {
    for skinned in [false, true] {
        let (mut app, _, receiver) = cancellation_fixture(skinned, Some(true));
        right_press(&mut app);
        assert!(receiver.try_recv().is_err());
        right_release(&mut app);
        let eq_client_core::ClientCommand::Buff(Stamped {
            stamp,
            command: BuffCommand::Cancel(request),
        }) = receiver.try_recv().unwrap()
        else {
            panic!("wrong command")
        };
        assert_eq!(
            (
                stamp.session_id,
                request.revision,
                request.slot,
                request.spell_id
            ),
            (5, 1, 3, 42)
        );
        assert_eq!(request.beneficial, Some(true));
        assert_eq!(
            app.world()
                .resource::<OnlineState>()
                .world()
                .buffs()
                .slots()
                .unwrap()[&3]
                .spell_id,
            42
        );
        assert!(receiver.try_recv().is_err());
    }
}

#[test]
fn right_release_cannot_follow_replacement_admission_or_pointer_changes() {
    for change in 0..4 {
        let (mut app, button, receiver) = cancellation_fixture(true, Some(true));
        right_press(&mut app);
        match change {
            0 => crate::online::testing::buffs(
                &mut app.world_mut().resource_mut::<OnlineState>(),
                BTreeMap::from([(3, synthetic_buff(43))]),
            ),
            1 => crate::online::testing::admit(
                &mut app.world_mut().resource_mut::<OnlineState>(),
                6,
                crate::online::testing::player(7),
            ),
            2 => *app.world_mut().get_mut::<Interaction>(button).unwrap() = Interaction::None,
            _ => {
                app.world_mut().insert_resource(SpellNames::default());
            }
        }
        right_release(&mut app);
        assert!(receiver.try_recv().is_err(), "change {change}");
    }
}

#[test]
fn server_order_click_off_uses_corrected_slots_and_refuses_ambiguous_occupants() {
    for skinned in [false, true] {
        for during_press in [false, true] {
            let (mut app, _, receiver) = cancellation_fixture(skinned, Some(true));
            if during_press {
                right_press(&mut app);
            }
            crate::online::testing::news(
                &mut app.world_mut().resource_mut::<OnlineState>(),
                [eq_client_core::WorldEvent::Buff(
                    eq_client_core::BuffUpdate {
                        entity_id: 7,
                        slot: 3,
                        spell_id: 43,
                        record_type: 2,
                        applies: eq_client_core::buffs::Applies::FadeBySpell,
                        buff: None,
                    },
                )],
            );
            if !during_press {
                right_press(&mut app);
            }
            right_release(&mut app);
            assert!(receiver.try_recv().is_err());
        }
        let (mut app, button, receiver) = cancellation_fixture(skinned, Some(true));
        // The ordinary Titanium profile has 25 long slots. The generic helper
        // above only pads through its last occupied slot, which would make
        // index 4 a short-window button instead of the long slot tested here.
        let mut table = vec![None; 25];
        table[3] = Some(synthetic_buff(42));
        crate::online::testing::news(
            &mut app.world_mut().resource_mut::<OnlineState>(),
            [eq_client_core::WorldEvent::BuffSnapshot(table)],
        );
        assert_eq!(
            app.world()
                .resource::<OnlineState>()
                .world()
                .buffs()
                .long_slots(),
            25
        );
        crate::online::testing::news(
            &mut app.world_mut().resource_mut::<OnlineState>(),
            [eq_client_core::WorldEvent::Buff(
                eq_client_core::BuffUpdate {
                    entity_id: 7,
                    slot: 4,
                    spell_id: 42,
                    record_type: 2,
                    applies: eq_client_core::buffs::Applies::BySpell,
                    buff: Some(synthetic_buff(42)),
                },
            )],
        );
        right_press(&mut app);
        right_release(&mut app);
        assert!(receiver.try_recv().is_err());
        if skinned {
            app.world_mut()
                .entity_mut(button)
                .insert(Shows::Buff(eq_client_core::buffs::EffectWindow::Long, 4));
        } else {
            app.world_mut().entity_mut(button).insert(Entry(4));
        }
        right_press(&mut app);
        right_release(&mut app);
        let eq_client_core::ClientCommand::Buff(Stamped {
            command: BuffCommand::Cancel(request),
            ..
        }) = receiver.try_recv().unwrap()
        else {
            panic!("wrong command")
        };
        assert_eq!((request.slot, request.spell_id), (4, 42));
        assert_eq!(request.placement, Placement::Received);
    }
}

#[test]
fn harmful_unknown_and_protected_buffs_never_submit_a_cancel() {
    for beneficial in [None, Some(false)] {
        let (mut app, _, receiver) = cancellation_fixture(true, beneficial);
        right_press(&mut app);
        right_release(&mut app);
        assert!(receiver.try_recv().is_err());
    }
    let (mut app, _, receiver) = cancellation_fixture(true, Some(true));
    let mut fields = vec!["0"; 203];
    fields[0] = "42";
    fields[1] = "Constructed blocked buff";
    fields[83] = "1";
    fields[86] = "101";
    app.insert_resource(SpellNames::parse(&fields.join("^")));
    right_press(&mut app);
    right_release(&mut app);
    assert!(receiver.try_recv().is_err());
}

#[test]
fn right_click_an_unslotted_effect_explains_why_without_submitting() {
    for (skinned, beneficial) in [(false, true), (true, true), (false, false), (true, false)] {
        let (mut app, button, receiver) = cancellation_fixture(skinned, Some(beneficial));
        // Nothing holds the spell, and a malformed band flag leaves the
        // program's slot for its landing unknown.
        clear_buffs(&mut app);
        app.insert_resource(constructed_buff(beneficial, "bad"));
        let mut button = app.world_mut().entity_mut(button);
        if skinned {
            // The first empty long-window button shows the received effect,
            // but this presentation position is not an actual server slot.
            button.insert(Shows::Buff(eq_client_core::buffs::EffectWindow::Long, 0));
        } else {
            button.remove::<Entry>().insert(Unplaced(42));
        }
        lands(&mut app, 4);
        right_press(&mut app);
        assert_eq!(
            app.world().resource::<crate::chat::ChatState>().newest(),
            ""
        );
        right_release(&mut app);
        // A harmful effect could not be cancelled anyway, so its slot is
        // not offered as the reason.
        assert_eq!(
            app.world().resource::<crate::chat::ChatState>().newest(),
            if beneficial {
                "Cannot cancel Constructed buff: its current buff slot is unknown."
            } else {
                ""
            }
        );
        assert!(receiver.try_recv().is_err());
    }
}

#[test]
fn a_short_window_button_for_an_unplaced_effect_does_not_authorize_cancellation() {
    use eq_client_core::buffs::{EffectWindow, Shown};

    let (mut app, button, receiver) = cancellation_fixture(true, Some(true));
    let mut slots = vec![None; 25];
    // The absent definition for this held buff prevents a stacking comparison.
    slots[0] = Some(synthetic_buff(11));
    crate::online::testing::news(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        [eq_client_core::WorldEvent::BuffSnapshot(slots)],
    );
    app.insert_resource(constructed_buff(true, "1"));
    app.world_mut()
        .entity_mut(button)
        .insert(Shows::Buff(EffectWindow::Short, 0));
    lands(&mut app, 4);
    let tracker = app.world().resource::<OnlineState>().world().buffs();
    assert!(matches!(tracker.in_window(EffectWindow::Short, 0),
        Some(Shown::Unplaced(effect)) if effect.spell_id == 42));
    assert_eq!(tracker.slot_of(42), None);
    right_press(&mut app);
    right_release(&mut app);
    assert_eq!(
        app.world().resource::<crate::chat::ChatState>().newest(),
        "Cannot cancel Constructed buff: its current buff slot is unknown."
    );
    assert!(receiver.try_recv().is_err());
}

#[test]
fn a_buff_says_about_how_long_it_has_left() {
    use std::time::Duration;
    let about = |seconds| time_left_label(TimeLeft::About(Duration::from_secs(seconds)));
    assert_eq!(about(42), "About 42s left");
    assert_eq!(about(270), "About 4m 30s left");
    assert_eq!(about(4385), "About 1h 13m left");
    assert_eq!(about(0), "About to fade");
    assert_eq!(time_left_label(TimeLeft::Lasting), "No time limit");
    // A buff in a slot counts down from the server's ticks.
    let names = SpellNames::default();
    let qol = eq_client_core::qol::Settings::default();
    let buff = eq_client_core::Buff {
        spell_id: 42,
        caster_level: 0,
        effect_type: 2,
        bard_modifier: 10,
        duration_ticks: 10,
        counters: 0,
        caster_id: 7,
    };
    let left = Some(TimeLeft::About(Duration::from_secs(45)));
    let text = details(&buff, left, &names, &qol);
    assert_eq!(text.lines().nth(1), Some("About 45s left"));
    // An effect without a slot counts down its spell's own duration
    // from when it landed.
    let now = Instant::now();
    let landed = now.checked_sub(Duration::from_secs(20)).unwrap();
    let ticks = |count| eq_client_assets::spells::BaseDuration::Ticks(count);
    assert_eq!(
        base_time_left(ticks(10), landed, now),
        TimeLeft::About(Duration::from_secs(40))
    );
    assert_eq!(
        base_time_left(eq_client_assets::spells::BaseDuration::Aura, landed, now),
        TimeLeft::Lasting
    );
}

#[test]
fn bonus_hint_distinguishes_estimates_partial_effects_and_missing_levels() {
    let mut mechanics = eq_client_assets::spells::Mechanics::from_fields(&vec!["0"; 98]).unwrap();
    mechanics.effects[0] = eq_client_assets::spells::Effect {
        id: 9,
        base: -3,
        limit: 0,
        maximum: 0,
        formula: 100,
    };
    mechanics.effects[1] = eq_client_assets::spells::Effect {
        id: 97,
        base: 10,
        limit: 0,
        maximum: 0,
        formula: 102,
    };
    assert_eq!(
        resource_hint(Some(&mechanics), Some(2)),
        "\nBase bonuses (estimate)\nWIS -3\nMax mana +12"
    );
    mechanics.effects[2].id = 999;
    assert!(resource_hint(Some(&mechanics), Some(2)).ends_with("Some effects unavailable"));
    assert_eq!(
        resource_hint(Some(&mechanics), Some(0)),
        "\nBonuses unavailable"
    );
    assert_eq!(resource_hint(None, Some(2)), "\nBonuses unavailable");
    assert_eq!(
        resource_hint(Some(&mechanics), None),
        "\nBonuses unavailable"
    );
}

#[test]
fn the_own_list_draws_received_and_modelled_buffs_in_slot_order_then_unslotted_ones() {
    let mut app = crate::testing::app();
    app.insert_resource({
        let mut online = OnlineState::new(true);
        crate::online::testing::admit(&mut online, 1, crate::online::testing::player(7));
        online
    })
    .add_systems(Update, update);
    // 42 held in 1; 50 and 51 lasting with their bands; 52 with a
    // malformed band flag.
    let line = |id: &str, short: &str| {
        let mut fields = vec!["0"; 203];
        fields[0] = id;
        fields[1] = "Constructed";
        fields[16] = "3";
        fields[17] = "30";
        fields[154] = short;
        // No effects (254 in each of the twelve), so none could replace
        // another.
        fields[86..98].fill("254");
        fields.join("^")
    };
    let names = SpellNames::parse(
        &[
            line("42", "0"),
            line("50", "0"),
            line("51", "0"),
            line("52", "bad"),
        ]
        .join("\n"),
    );
    let mut table = vec![None; 25];
    table[1] = Some(synthetic_buff(42));
    let landing = |spell_id| {
        eq_client_core::WorldEvent::SpellEffect(eq_client_core::SpellEffect {
            target_id: 7,
            caster_id: 7,
            caster_level: 12,
            instrument_modifier: 10,
            spell_id,
            spell_level: 12,
            effect_flag: 4,
            push: None,
        })
    };
    crate::online::testing::news_with(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        [
            eq_client_core::WorldEvent::BuffSnapshot(table),
            landing(50),
            landing(51),
            landing(52),
        ],
        &names,
    );
    app.update();
    let grid = app
        .world_mut()
        .query_filtered::<&ChildOf, With<Entry>>()
        .single(app.world())
        .unwrap()
        .parent();
    let children: Vec<Entity> = app.world().get::<Children>(grid).unwrap().to_vec();
    let drawn: Vec<(Option<u32>, Option<u16>, Option<String>)> = children
        .iter()
        .map(|child| {
            let caption = app
                .world()
                .get::<Children>(*child)
                .into_iter()
                .flatten()
                .find_map(|part| app.world().get::<Text>(*part).map(|text| text.0.clone()));
            (
                app.world().get::<Entry>(*child).map(|entry| entry.0),
                app.world().get::<Unplaced>(*child).map(|effect| effect.0),
                caption,
            )
        })
        .collect();
    assert_eq!(
        drawn,
        [
            (None, Some(50), Some("1".into())),
            (Some(1), None, Some("2".into())),
            (None, Some(51), Some("3".into())),
            (None, Some(52), None),
        ]
    );
}

#[test]
fn updates_keep_the_frame_and_remove_faded_icons_and_stale_admissions() {
    let mut app = crate::testing::app();
    app.insert_resource({
        let mut online = OnlineState::new(true);
        crate::online::testing::admit(&mut online, 1, crate::online::testing::player(7));
        online
    })
    .add_systems(Update, (update, hover).chain());
    let buff = eq_client_core::Buff {
        spell_id: 42,
        caster_level: 1,
        effect_type: 2,
        bard_modifier: 10,
        duration_ticks: 5,
        counters: 0,
        caster_id: 7,
    };
    crate::online::testing::buffs(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        BTreeMap::from([(3, buff.clone())]),
    );
    app.update();
    let frame = app
        .world_mut()
        .query_filtered::<Entity, With<Panel>>()
        .single(app.world())
        .unwrap();
    let entries: Vec<_> = app
        .world_mut()
        .query::<&Entry>()
        .iter(app.world())
        .map(|entry| entry.0)
        .collect();
    assert_eq!(entries, [3]);
    crate::online::testing::buffs(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        BTreeMap::from([(6, buff)]),
    );
    app.update();
    assert_eq!(
        app.world_mut()
            .query_filtered::<Entity, With<Panel>>()
            .single(app.world())
            .unwrap(),
        frame
    );
    let entries: Vec<_> = app
        .world_mut()
        .query::<&Entry>()
        .iter(app.world())
        .map(|entry| entry.0)
        .collect();
    assert_eq!(entries, [6]);
    crate::online::testing::connect(&mut app.world_mut().resource_mut::<OnlineState>(), false);
    app.update();
    assert_eq!(
        app.world_mut().query::<&Entry>().iter(app.world()).count(),
        0
    );
    assert!(app.world().get_entity(frame).is_err());
}

fn frame_names(flag: &str) -> SpellNames {
    let mut fields = vec!["0"; 203];
    fields[0] = "42";
    fields[1] = "Constructed buff";
    fields[16] = "3";
    fields[17] = "30";
    fields[83] = flag;
    SpellNames::parse(&fields.join("^"))
}

fn frame_piece(x: u32) -> eq_client_assets::sidl::Piece {
    eq_client_assets::sidl::Piece {
        texture: "spells01.tga".into(),
        x,
        y: 0,
        width: 8,
        height: 8,
    }
}

fn frame_fixture() -> (
    App,
    Entity,
    std::sync::mpsc::Receiver<eq_client_core::ClientCommand>,
) {
    let (mut app, button, receiver) = cancellation_fixture(true, Some(true));
    crate::sheets::testing::blank(&mut app);
    for file in ["spells01.tga", "spells02.tga"] {
        crate::sheets::testing::sheet(
            &mut app,
            file,
            image::RgbaImage::from_pixel(80, 8, image::Rgba([255; 4])),
        );
    }
    crate::sheets::testing::definitions(
        &mut app,
        "<XML><Ui2DAnimation item=\"BlueIconBackground\"><Frames><Texture>spells02.tga</Texture>\
        <Location><X>10</X><Y>0</Y></Location><Size><CX>8</CX><CY>8</CY></Size></Frames></Ui2DAnimation>\
        <Ui2DAnimation item=\"RedIconBackground\"><Frames><Texture>spells01.tga</Texture>\
        <Location><X>20</X><Y>0</Y></Location><Size><CX>8</CX><CY>8</CY></Size></Frames></Ui2DAnimation></XML>",
    );
    app.world_mut()
        .resource_mut::<crate::ViewerSettings>()
        .0
        .eq_directory = Some("synthetic-install".into());
    app.world_mut().entity_mut(button).insert((
        BuffFrame(eq_client_assets::sidl::ButtonLook {
            normal: Some(frame_piece(20)),
            flyby: Some(frame_piece(30)),
            pressed: Some(frame_piece(40)),
            pressed_flyby: Some(frame_piece(50)),
            disabled: Some(frame_piece(60)),
        }),
        Interaction::None,
        ImageNode {
            color: Color::srgba(0.2, 0.4, 0.6, 0.35),
            ..default()
        },
    ));
    app.add_systems(Update, frames);
    (app, button, receiver)
}

fn frame_rect(app: &App, button: Entity) -> Option<Rect> {
    app.world().get::<ImageNode>(button).unwrap().rect
}

fn assert_neutral_frame(app: &App, button: Entity) {
    let image = app.world().get::<ImageNode>(button).unwrap();
    assert_eq!(image.image, bevy::image::TRANSPARENT_IMAGE_HANDLE);
    assert_eq!(image.rect, None);
}

#[test]
fn buff_normal_frames_distinguish_positive_detrimental_and_unknown_flags() {
    for (flag, expected) in [
        ("0", Some("RedIconBackground")),
        ("1", Some("BlueIconBackground")),
        ("2", Some("BlueIconBackground")),
        ("bad", None),
    ] {
        assert_eq!(
            normal_frame(frame_names(flag).beneficial(42)),
            expected,
            "{flag}"
        );
    }
    assert_eq!(normal_frame(SpellNames::default().beneficial(42)), None);
}

fn frame_provenance(app: &mut App, button: Entity, kind: u8) {
    use eq_client_core::buffs::{EffectWindow, Shown};
    if kind != 0 {
        if kind == 1 {
            clear_buffs(app);
        } else {
            // Partial received occupancy cannot prove the landing's slot.
            crate::online::testing::buffs(
                &mut app.world_mut().resource_mut::<OnlineState>(),
                BTreeMap::from([(3, synthetic_buff(11))]),
            );
        }
        lands(app, 4);
        app.world_mut()
            .entity_mut(button)
            .insert(Shows::Buff(EffectWindow::Long, 0));
    }
    let index = if kind == 0 { 3 } else { 0 };
    let shown = app
        .world()
        .resource::<OnlineState>()
        .world()
        .buffs()
        .in_window(EffectWindow::Long, index);
    assert!(
        match kind {
            0 => matches!(shown, Some(Shown::Slot(_, _))),
            1 => matches!(shown, Some(Shown::Modelled(_, _))),
            _ => matches!(shown, Some(Shown::Unplaced(_))),
        },
        "provenance {kind}: {shown:?}"
    );
}

#[test]
fn buff_frames_classify_received_modelled_and_unplaced_effects_alike() {
    for kind in 0..3 {
        for (flag, x) in [("1", Some(10.0)), ("0", Some(20.0)), ("bad", None)] {
            let (mut app, button, receiver) = frame_fixture();
            frame_provenance(&mut app, button, kind);
            if flag == "0" {
                // The reverse contradiction: harmful data over sample blue.
                app.world_mut()
                    .get_mut::<BuffFrame>(button)
                    .unwrap()
                    .0
                    .normal = Some(eq_client_assets::sidl::Piece {
                    texture: "spells02.tga".into(),
                    ..frame_piece(10)
                });
            }
            app.insert_resource(frame_names(flag));
            app.update();
            if let Some(x) = x {
                assert_eq!(
                    frame_rect(&app, button),
                    Some(Rect::new(x, 0.0, x + 8.0, 8.0))
                );
            } else {
                assert_neutral_frame(&app, button);
            }
            assert!(receiver.try_recv().is_err());
        }
    }
}

#[test]
fn buff_frames_refresh_and_clear_without_changing_alpha_icons_or_hit_geometry() {
    let (mut app, button, receiver) = frame_fixture();
    let child = app
        .world_mut()
        .spawn((Node::default(), ImageNode::default()))
        .id();
    app.world_mut().entity_mut(button).add_child(child);
    let original = app.world().get::<Node>(button).unwrap().clone();
    let tint = app.world().get::<ImageNode>(button).unwrap().color;
    let icon = app.world().get::<ImageNode>(child).unwrap().clone();
    for flag in ["1", "0", "bad", "1"] {
        app.insert_resource(frame_names(flag));
        app.update();
        assert_eq!(app.world().get::<Node>(button).unwrap(), &original);
        assert_eq!(app.world().get::<ImageNode>(button).unwrap().color, tint);
        assert_eq!(
            app.world().get::<ImageNode>(child).unwrap().image,
            icon.image
        );
        if flag == "bad" {
            assert_neutral_frame(&app, button);
        } else {
            assert_eq!(
                frame_rect(&app, button).unwrap().min.x,
                if flag == "1" { 10.0 } else { 20.0 }
            );
        }
    }
    app.insert_resource(SpellNames::default());
    app.update();
    assert_neutral_frame(&app, button);
    let mut pending = frame_names("1");
    pending.bind(eq_client_core::spell_tables::Binding::new(
        eq_client_core::spell_tables::Policy::Project1999,
    ));
    app.insert_resource(pending);
    app.update();
    assert_neutral_frame(&app, button);
    app.insert_resource(frame_names("1"));
    // Caster metadata and a known slot do not select another frame.
    let mut buff = synthetic_buff(42);
    buff.caster_id = 99;
    crate::online::testing::buffs(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        BTreeMap::from([(3, buff)]),
    );
    app.update();
    assert_eq!(frame_rect(&app, button).unwrap().min.x, 10.0);
    app.world_mut()
        .get_mut::<ImageNode>(button)
        .unwrap()
        .color
        .set_alpha(0.0);
    app.update();
    assert_eq!(
        app.world().get::<ImageNode>(button).unwrap().color.alpha(),
        0.0
    );
    clear_buffs(&mut app);
    app.update();
    assert_neutral_frame(&app, button);
    crate::online::testing::admit(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        6,
        crate::online::testing::player(7),
    );
    app.update();
    assert_neutral_frame(&app, button);
    assert!(receiver.try_recv().is_err());
}

#[test]
fn buff_frames_preserve_custom_states_and_clear_missing_semantic_art() {
    let (mut app, button, _) = frame_fixture();
    for (interaction, greyed, x) in [
        (Interaction::Hovered, false, 30.0),
        (Interaction::Pressed, false, 50.0),
        (Interaction::Pressed, true, 60.0),
        (Interaction::None, false, 10.0),
    ] {
        *app.world_mut().get_mut::<Interaction>(button).unwrap() = interaction;
        if greyed {
            app.world_mut()
                .entity_mut(button)
                .insert(crate::skinned::Greyed);
        } else {
            app.world_mut()
                .entity_mut(button)
                .remove::<crate::skinned::Greyed>();
        }
        app.update();
        assert_eq!(frame_rect(&app, button).unwrap().min.x, x);
    }
    app.world_mut()
        .get_mut::<BuffFrame>(button)
        .unwrap()
        .0
        .pressed_flyby = None;
    *app.world_mut().get_mut::<Interaction>(button).unwrap() = Interaction::Pressed;
    app.update();
    assert_eq!(frame_rect(&app, button).unwrap().min.x, 40.0);
    *app.world_mut().get_mut::<Interaction>(button).unwrap() = Interaction::None;
    app.insert_resource(SpellNames::default());
    *app.world_mut().get_mut::<Interaction>(button).unwrap() = Interaction::Hovered;
    app.update();
    assert_eq!(frame_rect(&app, button).unwrap().min.x, 30.0);
    *app.world_mut().get_mut::<Interaction>(button).unwrap() = Interaction::None;
    app.update();
    assert_neutral_frame(&app, button);
    app.insert_resource(frame_names("1"));
    crate::sheets::testing::definitions(&mut app, "<XML/>");
    app.update();
    assert_neutral_frame(&app, button);
    // No installation must not revive the authored sample either.
    app.world_mut()
        .resource_mut::<crate::ViewerSettings>()
        .0
        .eq_directory = None;
    app.update();
    assert_neutral_frame(&app, button);
    app.world_mut()
        .resource_mut::<crate::ViewerSettings>()
        .0
        .eq_directory = Some("synthetic-install".into());
    app.insert_resource(crate::skin::UiSkin("replacement".into()));
    crate::sheets::testing::sheet(
        &mut app,
        "replacement.tga",
        image::RgbaImage::from_pixel(80, 8, image::Rgba([255; 4])),
    );
    crate::sheets::testing::definitions(
        &mut app,
        "<XML><Ui2DAnimation item=\"BlueIconBackground\"><Frames><Texture>replacement.tga</Texture>        <Location><X>70</X><Y>0</Y></Location><Size><CX>8</CX><CY>8</CY></Size></Frames></Ui2DAnimation></XML>",
    );
    app.update();
    assert_eq!(frame_rect(&app, button).unwrap().min.x, 70.0);
}

#[test]
fn buff_frames_leave_harmful_unknown_and_uncertain_cancellation_closed() {
    for kind in 0..3 {
        for flag in ["0", "bad"] {
            let (mut app, button, receiver) = frame_fixture();
            frame_provenance(&mut app, button, kind);
            app.insert_resource(frame_names(flag));
            right_press(&mut app);
            right_release(&mut app);
            assert!(
                receiver.try_recv().is_err(),
                "provenance {kind}, flag {flag}"
            );
        }
    }
    let (mut app, button, receiver) = frame_fixture();
    frame_provenance(&mut app, button, 2);
    app.update();
    assert_eq!(frame_rect(&app, button).unwrap().min.x, 10.0);
    right_press(&mut app);
    right_release(&mut app);
    assert!(receiver.try_recv().is_err(), "blue is not slot authority");
    let (mut app, _, receiver) = frame_fixture();
    let mut fields = vec!["0"; 203];
    fields[0] = "42";
    fields[83] = "1";
    fields[86] = "101";
    app.insert_resource(SpellNames::parse(&fields.join("^")));
    right_press(&mut app);
    right_release(&mut app);
    assert!(
        receiver.try_recv().is_err(),
        "a protected beneficial effect stays protected"
    );
}

/// Uses the existing installed buff probe; actual skins and textures stay local.
fn installed_buff_frames(path: &std::path::Path, names: &SpellNames) {
    use eq_client_assets::sidl::Library;
    use eq_client_core::buffs::EffectWindow;
    for skin in ["default", "velious"] {
        let library = Library::read(path, skin).unwrap();
        let screen = library
            .window(path, skin, "EQUI_BuffWindow.xml", "BuffWindow")
            .unwrap();
        assert!(
            screen.pieces.iter().any(|(_, piece)| {
                matches!(piece, eq_client_assets::sidl::Element::Button(button)
                if button.id.as_deref() == Some("Buff0"))
            }),
            "{skin} has the authored buff control"
        );
        let (mut app, old, receiver) = cancellation_fixture(true, Some(true));
        app.world_mut().entity_mut(old).despawn();
        app.insert_resource(SpellNames::from_definitions(
            eq_client_assets::spells::Definitions::read(
                path,
                &eq_client_assets::spells::Layout::TITANIUM,
            )
            .unwrap()
            .into(),
        ))
        .insert_resource(crate::skin::UiSkin(skin.into()))
        .insert_resource(crate::skinned::Skinned::of(&[windows::WindowId::Effects]));
        app.world_mut()
            .resource_mut::<crate::ViewerSettings>()
            .0
            .eq_directory = Some(path.to_owned());
        app.world_mut()
            .resource_mut::<windows::Shown>()
            .open(windows::WindowId::Effects);
        app.add_systems(
            Update,
            (update, crate::skinned::apply, crate::readouts::show, frames).chain(),
        );
        for ids in [[717, 312, 278, 202, 14], [14, 278, 312, 717, 202]] {
            let mut table = vec![None; 25];
            for (index, spell) in ids.into_iter().enumerate() {
                table[index] = Some(synthetic_buff(spell));
            }
            crate::online::testing::news(
                &mut app.world_mut().resource_mut::<OnlineState>(),
                [eq_client_core::WorldEvent::BuffSnapshot(table)],
            );
            app.update();
            for (index, spell) in ids.into_iter().enumerate() {
                let beneficial = names.beneficial(spell).unwrap();
                assert_eq!(beneficial, spell != 14, "installed spell {spell}");
                let wanted = library
                    .named_piece(normal_frame(Some(beneficial)).unwrap())
                    .unwrap();
                let shown = Shows::Buff(EffectWindow::Long, u32::try_from(index).unwrap());
                let world = app.world_mut();
                let mut buttons = world.query::<(&Shows, &BuffFrame, &ImageNode)>();
                let (_, _, image) = buttons
                    .iter(world)
                    .find(|(value, _, _)| **value == shown)
                    .unwrap();
                assert_ne!(
                    image.image,
                    bevy::image::TRANSPARENT_IMAGE_HANDLE,
                    "{skin} {spell}"
                );
                let float = |value| f32::from(u16::try_from(value).unwrap());
                assert_eq!(
                    image.rect,
                    Some(Rect::new(
                        float(wanted.x),
                        float(wanted.y),
                        float(wanted.x + wanted.width),
                        float(wanted.y + wanted.height)
                    )),
                    "{skin} {spell}"
                );
                assert!(
                    world
                        .resource::<Assets<Image>>()
                        .get(&image.image)
                        .is_some()
                );
            }
        }
        assert!(receiver.try_recv().is_err());
    }
}

/// Real received occupancy, synthetic skin assets and the production render owners.
fn missing_buff_fixture() -> (
    App,
    Entity,
    Entity,
    Entity,
    std::sync::mpsc::Receiver<eq_client_core::ClientCommand>,
) {
    use eq_client_core::buffs::EffectWindow;
    let (mut app, button, receiver) = frame_fixture();
    crate::sheets::testing::sheet(
        &mut app,
        "buff-icons.tga",
        image::RgbaImage::from_pixel(16, 8, image::Rgba([255; 4])),
    );
    crate::sheets::testing::definitions(
        &mut app,
        "<XML><Ui2DAnimation item=\"BlueIconBackground\"><Frames><Texture>spells02.tga</Texture>\
        <Location><X>10</X><Y>0</Y></Location><Size><CX>8</CX><CY>8</CY></Size></Frames></Ui2DAnimation>\
        <Ui2DAnimation item=\"RedIconBackground\"><Frames><Texture>spells01.tga</Texture>\
        <Location><X>20</X><Y>0</Y></Location><Size><CX>8</CX><CY>8</CY></Size></Frames></Ui2DAnimation>\
        <Ui2DAnimation item=\"BuffIcons\"><Grid>true</Grid><CellWidth>8</CellWidth><CellHeight>8</CellHeight>\
        <Frames><Texture>buff-icons.tga</Texture><Size><CX>16</CX><CY>8</CY></Size></Frames></Ui2DAnimation>\
        <Ui2DAnimation item=\"A_SpellIcons\"><Grid>true</Grid><CellWidth>8</CellWidth><CellHeight>8</CellHeight>\
        <Frames><Texture>spells01.tga</Texture><Size><CX>80</CX><CY>8</CY></Size></Frames></Ui2DAnimation></XML>",
    );
    app.world_mut()
        .get_mut::<BuffFrame>(button)
        .unwrap()
        .0
        .flyby = None;
    app.world_mut().entity_mut(button).insert((
        Interaction::Hovered,
        crate::tooltip::Tooltip::default(),
        Visibility::Visible,
        Node {
            width: px(40),
            height: px(40),
            ..default()
        },
    ));
    // This ID is in range but absent from a populated parsed file (spell 42).
    app.insert_resource(frame_names("1"));
    // The ordinary tooltip always estimates remaining time. Bind both receipt
    // and presentation to the existing test clock, so no real second is lost.
    let now = Instant::now();
    let mut slots = vec![None; 25];
    slots[3] = Some(synthetic_buff(71));
    crate::online::testing::news_at(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        [eq_client_core::WorldEvent::BuffSnapshot(slots)],
        now,
    );
    app.insert_resource(crate::real_clock::TestNow(now));
    let icon = app
        .world_mut()
        .spawn(spell_icons::artwork(
            spell_icons::Source::Window(EffectWindow::Long, 3),
            32.0,
        ))
        .id();
    app.world_mut().entity_mut(button).add_child(icon);
    let label = app
        .world_mut()
        .spawn((
            Shows::BuffName(EffectWindow::Long, 3),
            Text::default(),
            TextColor::default(),
        ))
        .id();
    app.add_systems(
        Update,
        (
            spell_icons::update,
            skinned_details,
            skinned_labels,
            crate::readouts::show,
        ),
    );
    (app, button, icon, label, receiver)
}

#[test]
fn loaded_missing_received_buff_uses_unknown_spell_presentation() {
    use eq_client_core::buffs::{EffectWindow, Shown};
    let (mut app, button, icon, label, receiver) = missing_buff_fixture();
    app.update();
    assert!(matches!(
        app.world().resource::<OnlineState>().world().buffs().in_window(EffectWindow::Long, 3),
        Some(Shown::Slot(3, buff)) if buff.spell_id == 71
    ));
    assert_eq!(
        app.world().get::<Visibility>(button),
        Some(&Visibility::Inherited)
    );
    assert_eq!(
        frame_rect(&app, button),
        Some(Rect::new(20.0, 0.0, 28.0, 8.0))
    );
    assert_eq!(
        app.world().get::<Node>(icon).unwrap().display,
        Display::Flex
    );
    let image = app.world().get::<ImageNode>(icon).unwrap();
    assert_eq!(image.rect, Some(Rect::new(0.0, 0.0, 8.0, 8.0)));
    assert_ne!(
        image.image,
        app.world().get::<ImageNode>(button).unwrap().image,
        "BuffIcons frame zero must not come from the unrelated spell atlas"
    );
    assert_eq!(app.world().get::<Text>(label).unwrap().0, "Unknown Spell");
    assert_eq!(
        app.world()
            .get::<crate::tooltip::Tooltip>(button)
            .unwrap()
            .0,
        "Unknown Spell\nAbout 3m 0s left\nBonuses unavailable"
    );
    let names = app.world().resource::<SpellNames>();
    assert!(names.spell(71).is_none());
    assert_eq!(names.beneficial(71), None);
    assert!(names.mechanics(71).is_none());
    right_press(&mut app);
    right_release(&mut app);
    assert!(
        receiver.try_recv().is_err(),
        "display fallback grants no cancel"
    );
}

fn assert_no_missing_buff_art(app: &App, button: Entity, icon: Entity) {
    assert_neutral_frame(app, button);
    assert_eq!(
        app.world().get::<Node>(icon).unwrap().display,
        Display::None
    );
    assert!(
        !app.world()
            .get::<crate::tooltip::Tooltip>(button)
            .unwrap()
            .0
            .starts_with("Unknown Spell")
    );
}

#[test]
fn missing_buff_presentation_keeps_unavailable_and_partial_records_neutral() {
    for names in [
        SpellNames::default(),
        SpellNames::parse(""),
        SpellNames::parse("42^Known\nbad^Skipped"),
        SpellNames::parse("71^Partial"),
        SpellNames::parse("71"),
    ] {
        let (mut app, button, icon, label, receiver) = missing_buff_fixture();
        let expected = names.label(71);
        app.insert_resource(names);
        app.update();
        assert_no_missing_buff_art(&app, button, icon);
        assert_eq!(app.world().get::<Text>(label).unwrap().0, expected);
        right_press(&mut app);
        right_release(&mut app);
        assert!(receiver.try_recv().is_err());
    }
    let (mut app, button, icon, label, receiver) = missing_buff_fixture();
    let mut fields = vec!["0"; 203];
    fields[0] = "71";
    fields[1] = "Known unclassified";
    fields[83] = "bad";
    fields[144] = "1";
    app.insert_resource(SpellNames::parse(&fields.join("^")));
    app.update();
    assert_neutral_frame(&app, button);
    assert_eq!(
        app.world().get::<Node>(icon).unwrap().display,
        Display::Flex
    );
    assert_eq!(
        app.world().get::<ImageNode>(icon).unwrap().rect,
        Some(Rect::new(8.0, 0.0, 16.0, 8.0))
    );
    assert_eq!(
        app.world().get::<Text>(label).unwrap().0,
        "Known unclassified"
    );
    right_press(&mut app);
    right_release(&mut app);
    assert!(receiver.try_recv().is_err());
}

fn buff_table(
    names: &mut SpellNames,
    binding: eq_client_core::spell_tables::Binding,
    revision: u64,
    stage: eq_client_core::spell_tables::Stage,
    table: eq_client_core::spell_tables::Table,
) {
    use eq_client_core::spell_tables::{Context, Event, Fact, Update};
    names.receive(&binding.envelope(Fact::Table(Event::new(
        Context::new(7, revision, stage),
        Update::Table(table),
    ))));
}

#[test]
fn missing_buff_presentation_waits_for_p99_and_retires_on_failure() {
    use eq_client_core::spell_tables::{Binding, Fact, Policy, Stage, Table};
    let (mut app, button, icon, _, receiver) = missing_buff_fixture();
    let binding = Binding::new(Policy::Project1999);
    let mut names = frame_names("1");
    names.bind(binding);
    names.receive(&binding.envelope(Fact::RunStarted {
        run_id: 7,
        attempt: 1,
    }));
    app.insert_resource(names);
    app.update();
    assert_no_missing_buff_art(&app, button, icon);
    buff_table(
        &mut app.world_mut().resource_mut::<SpellNames>(),
        binding,
        1,
        Stage::World,
        Table::Registration(vec![]),
    );
    app.update();
    assert_no_missing_buff_art(&app, button, icon);
    app.world_mut()
        .resource_mut::<SpellNames>()
        .receive(&binding.envelope(Fact::ZonePending { run_id: 7 }));
    buff_table(
        &mut app.world_mut().resource_mut::<SpellNames>(),
        binding,
        2,
        Stage::Zone { session_id: 5 },
        Table::Replay(vec![]),
    );
    app.update();
    assert_eq!(frame_rect(&app, button).unwrap().min.x, 20.0);
    assert_eq!(
        app.world().get::<Node>(icon).unwrap().display,
        Display::Flex
    );
    app.world_mut()
        .resource_mut::<SpellNames>()
        .receive(&binding.envelope(Fact::RunUnavailable { attempt: 2 }));
    app.update();
    assert_no_missing_buff_art(&app, button, icon);
    right_press(&mut app);
    right_release(&mut app);
    assert!(receiver.try_recv().is_err());
}

#[test]
fn missing_buff_presentation_checks_range_and_retires_empty_slots() {
    let (mut app, button, icon, label, receiver) = missing_buff_fixture();
    for id in [1, 9_999, 0, 10_000, u32::from(u16::MAX), u32::MAX] {
        crate::online::testing::buffs(
            &mut app.world_mut().resource_mut::<OnlineState>(),
            BTreeMap::from([(3, synthetic_buff(id))]),
        );
        app.update();
        if (1..10_000).contains(&id) {
            assert_eq!(frame_rect(&app, button).unwrap().min.x, 20.0);
            assert_eq!(app.world().get::<Text>(label).unwrap().0, "Unknown Spell");
            assert_eq!(
                app.world().get::<Node>(icon).unwrap().display,
                Display::Flex
            );
        } else {
            assert_no_missing_buff_art(&app, button, icon);
            assert_ne!(app.world().get::<Text>(label).unwrap().0, "Unknown Spell");
        }
    }
    clear_buffs(&mut app);
    app.update();
    assert_neutral_frame(&app, button);
    assert_eq!(
        app.world().get::<Visibility>(button),
        Some(&Visibility::Hidden)
    );
    assert_eq!(
        app.world().get::<Node>(icon).unwrap().display,
        Display::None
    );
    assert_eq!(app.world().get::<Text>(label).unwrap().0, "");
    assert_eq!(
        app.world()
            .get::<crate::tooltip::Tooltip>(button)
            .unwrap()
            .0,
        ""
    );
    assert!(receiver.try_recv().is_err());
}

#[test]
fn missing_buff_presentation_preserves_skin_states_geometry_and_unrelated_icons() {
    let (mut app, button, icon, _, receiver) = missing_buff_fixture();
    let node = app.world().get::<Node>(button).unwrap().clone();
    let tint = app.world().get::<ImageNode>(button).unwrap().color;
    let unrelated = app
        .world_mut()
        .spawn(spell_icons::artwork(
            spell_icons::Source::BookPlace(0),
            32.0,
        ))
        .id();
    let mut book = eq_client_core::SpellBook::default();
    book.apply(&eq_client_core::SpellUpdate::Slot {
        slot: 0,
        spell_id: 71,
        mode: 0,
    });
    crate::online::testing::news(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        [eq_client_core::WorldEvent::SpellBook(book)],
    );
    app.update();
    assert_eq!(
        app.world().get::<Node>(unrelated).unwrap().display,
        Display::None
    );
    assert_eq!(app.world().resource::<SpellNames>().label(71), "Spell 71");
    assert_eq!(
        app.world().get::<bevy::ui::FocusPolicy>(icon),
        Some(&bevy::ui::FocusPolicy::Pass)
    );
    *app.world_mut().get_mut::<Interaction>(button).unwrap() = Interaction::Pressed;
    app.update();
    assert_eq!(frame_rect(&app, button).unwrap().min.x, 50.0);
    app.world_mut()
        .entity_mut(button)
        .insert(crate::skinned::Greyed);
    app.update();
    assert_eq!(frame_rect(&app, button).unwrap().min.x, 60.0);
    app.world_mut()
        .entity_mut(button)
        .remove::<crate::skinned::Greyed>();
    *app.world_mut().get_mut::<Interaction>(button).unwrap() = Interaction::Hovered;
    app.world_mut().resource_mut::<crate::skin::UiSkin>().0 = "alternate".into();
    for file in ["buff-icons.tga", "spells01.tga"] {
        crate::sheets::testing::sheet(
            &mut app,
            file,
            image::RgbaImage::from_pixel(80, 8, image::Rgba([255; 4])),
        );
    }
    crate::sheets::testing::definitions(
        &mut app,
        "<XML><Ui2DAnimation item=\"RedIconBackground\"><Frames><Texture>spells01.tga</Texture>\
        <Location><X>70</X><Y>0</Y></Location><Size><CX>8</CX><CY>8</CY></Size></Frames></Ui2DAnimation>\
        <Ui2DAnimation item=\"BuffIcons\"><Grid>true</Grid><CellWidth>8</CellWidth><CellHeight>8</CellHeight>\
        <Frames><Texture>buff-icons.tga</Texture><Location><X>8</X><Y>0</Y></Location>\
        <Size><CX>16</CX><CY>8</CY></Size></Frames></Ui2DAnimation></XML>",
    );
    app.update();
    assert_eq!(frame_rect(&app, button).unwrap().min.x, 70.0);
    assert_eq!(
        app.world().get::<ImageNode>(icon).unwrap().rect,
        Some(Rect::new(8.0, 0.0, 16.0, 8.0))
    );
    assert_eq!(app.world().get::<Node>(button).unwrap(), &node);
    assert_eq!(app.world().get::<ImageNode>(button).unwrap().color, tint);
    crate::sheets::testing::definitions(&mut app, "<XML/>");
    // A changed skin resource invalidates cached artwork even when the ID stays.
    app.world_mut()
        .resource_mut::<crate::skin::UiSkin>()
        .set_changed();
    app.update();
    assert_neutral_frame(&app, button);
    assert_eq!(
        app.world().get::<Node>(icon).unwrap().display,
        Display::None
    );
    assert!(receiver.try_recv().is_err());
}

#[test]
fn missing_own_buff_art_does_not_replace_occupied_gem_book_or_pet_art() {
    use spell_icons::Source;
    let (mut app, button, _, _, receiver) = missing_buff_fixture();
    let mut player = crate::online::testing::player(7);
    player.memorized_spells[0] = Some(71);
    let mut online = app.world_mut().resource_mut::<OnlineState>();
    crate::online::testing::admit(&mut online, 5, player);
    crate::online::testing::buffs(&mut online, BTreeMap::from([(3, synthetic_buff(71))]));
    crate::online::testing::spawn_entry(&mut online, 8, crate::online::testing::pet(8, 7));
    let mut book = eq_client_core::SpellBook::default();
    book.apply(&eq_client_core::SpellUpdate::Slot {
        slot: 0,
        spell_id: 71,
        mode: 0,
    });
    crate::online::testing::news(
        &mut online,
        [
            eq_client_core::WorldEvent::SpellBook(book),
            eq_client_core::WorldEvent::PetBuffs(eq_client_core::pets::PetBuffs {
                pet: 8,
                slots: vec![Some(eq_client_core::pets::PetBuff {
                    spell_id: 71,
                    ticks: 5,
                })],
            }),
        ],
    );
    assert_eq!(online.world().gem(0), Some(71));
    assert_eq!(
        online.world().pet_buffs().unwrap().slots[0]
            .unwrap()
            .spell_id,
        71
    );
    let own = app
        .world_mut()
        .spawn(spell_icons::artwork(Source::Buff(3), 32.0))
        .id();
    let unrelated: Vec<_> = [Source::Gem(0), Source::BookPlace(0), Source::PetBuff(0)]
        .into_iter()
        .map(|source| {
            app.world_mut()
                .spawn(spell_icons::artwork(source, 32.0))
                .id()
        })
        .collect();
    app.update();
    assert_eq!(frame_rect(&app, button).unwrap().min.x, 20.0);
    assert_eq!(app.world().get::<Node>(own).unwrap().display, Display::Flex);
    for entity in unrelated {
        assert_eq!(
            app.world().get::<Node>(entity).unwrap().display,
            Display::None
        );
    }
    assert_eq!(app.world().resource::<SpellNames>().icon(71), None);
    assert_eq!(app.world().resource::<SpellNames>().label(71), "Spell 71");
    assert!(receiver.try_recv().is_err());
}

#[test]
fn missing_buff_duration_keeps_fixed_clock_countdown_and_bonus_disclosure() {
    use std::time::Duration;
    let (mut app, button, _, _, receiver) = missing_buff_fixture();
    let received_at = app.world().resource::<crate::real_clock::TestNow>().0;
    for (seconds, duration) in [
        (0, "About 3m 0s left"),
        (7, "About 2m 53s left"),
        (179, "About 1s left"),
        (180, "About to fade"),
    ] {
        app.insert_resource(crate::real_clock::TestNow(
            received_at + Duration::from_secs(seconds),
        ));
        app.update();
        assert_eq!(
            app.world()
                .get::<crate::tooltip::Tooltip>(button)
                .unwrap()
                .0,
            format!("Unknown Spell\n{duration}\nBonuses unavailable"),
        );
        let world = app.world().resource::<OnlineState>().world();
        assert_eq!(world.buffs().slots().unwrap()[&3].duration_ticks, 30);
        let names = app.world().resource::<SpellNames>();
        assert!(names.spell(71).is_none());
        assert!(names.mechanics(71).is_none());
        assert_eq!(names.beneficial(71), None);
        assert_eq!(names.label(71), "Spell 71");
        let catalog: &dyn eq_client_core::world::SpellCatalog = names;
        assert!(catalog.buff_band(71).is_none());
        assert!(catalog.effect_ids(71).is_none());
        assert!(catalog.cast_duration(71).is_none());
    }
    right_press(&mut app);
    right_release(&mut app);
    assert!(
        receiver.try_recv().is_err(),
        "elapsed display time grants no cancel"
    );
}

#[test]
fn buff_name_feature_presentation_refreshes_known_missing_and_empty_slots() {
    let (mut app, _, _, label, receiver) = missing_buff_fixture();
    for (spell, expected) in [
        (Some(42), "Constructed buff"),
        (Some(71), "Unknown Spell"),
        (None, ""),
    ] {
        let mut slots = vec![None; 25];
        slots[3] = spell.map(synthetic_buff);
        let now = app.world().resource::<crate::real_clock::TestNow>().0;
        crate::online::testing::news_at(
            &mut app.world_mut().resource_mut::<OnlineState>(),
            [eq_client_core::WorldEvent::BuffSnapshot(slots)],
            now,
        );
        app.world_mut().get_mut::<Text>(label).unwrap().0 = "stale".into();
        app.update();
        assert_eq!(app.world().get::<Text>(label).unwrap().0, expected);
    }
    assert!(receiver.try_recv().is_err());
}
