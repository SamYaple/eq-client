use super::*;
use eq_network_game::{binding::BindAnswer, gm::GmNotice, stamp::Admitted};

fn bind(session_id: u64, string_id: u32) -> WorldEvent {
    WorldEvent::BindAnswer(Admitted {
        session_id,
        event: BindAnswer::Refused { string_id },
    })
}

#[test]
fn bind_refusal_checks_the_admission_and_preserves_both_string_ids_and_color() {
    let mut world = admitted();
    for id in [105, 259] {
        let changes = game(&mut world, bind(1, id));
        assert_eq!(
            changes.notices,
            [Notice::ServerString {
                id,
                arguments: Vec::new(),
                message_type: Some(0x121)
            }]
        );
        assert_eq!(changes.unshown, None);
    }
    game(&mut world, entered(2));
    for stale in [bind(1, 105), bind(1, 259)] {
        assert_eq!(
            game(&mut world, stale),
            Changes {
                ignored: true,
                ignored_why: Some(Ignored::Earlier),
                ..Changes::default()
            }
        );
    }
}

#[test]
fn gm_notices_match_the_own_name_and_leave_other_targets_silent() {
    let mut world = admitted();
    let snapshot = world.player().cloned();
    for gm_name in [None, Some(String::from("Guide"))] {
        let kick = |name: &str| {
            WorldEvent::Gm(GmNotice::Kicked {
                name: name.to_owned(),
                gm_name: gm_name.clone(),
            })
        };
        let kill = |name: &str| {
            WorldEvent::Gm(GmNotice::Killed {
                name: name.to_owned(),
                gm_name: gm_name.clone(),
            })
        };
        assert_eq!(
            game(&mut world, kick("exAMple")).notices,
            [Notice::ServerString {
                id: 1392,
                arguments: Vec::new(),
                message_type: Some(10)
            }]
        );
        assert_eq!(
            game(&mut world, kill("ExAmPle")).notices,
            [Notice::ServerString {
                id: 1391,
                arguments: vec!["ExAmPle".into()],
                message_type: Some(10)
            }]
        );
        for other in [kick(""), kick("Exampled"), kill("Guide"), kill("Exam")] {
            assert_eq!(game(&mut world, other), Changes::default());
        }
    }
    assert_eq!(world.player(), snapshot.as_ref());
    assert!(world.connected());
    assert!(!world.is_dead());
}

#[test]
fn bind_and_gm_notice_rules_are_scoped_to_titanium_and_the_current_session() {
    let events = [
        bind(1, 105),
        WorldEvent::Gm(GmNotice::Killed {
            name: "Example".into(),
            gm_name: None,
        }),
    ];
    for dialect in [crate::GameDialect::EqMac, crate::GameDialect::Rof2] {
        let mut world = admitted();
        world.carry_as(dialect);
        for event in events.clone() {
            let unshown = crate::gaps::variant_name(&event);
            assert_eq!(
                game(&mut world, event),
                Changes {
                    unshown,
                    ..Changes::default()
                }
            );
        }
    }
    let mut world = admitted();
    connection(&mut world, false, true);
    for event in events {
        assert_eq!(
            game(&mut world, event),
            Changes {
                ignored: true,
                ignored_why: Some(Ignored::NotConnected),
                ..Changes::default()
            }
        );
    }
}
