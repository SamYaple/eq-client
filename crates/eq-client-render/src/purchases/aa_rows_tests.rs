use super::*;
use crate::online::testing;
use eq_client_core::{
    WorldEvent,
    alternate_advancement::{AdvancementAnswer, Points, Rank, Selection, Update},
    stamp::Admitted,
};

fn rank(id: u32, previous: i32, number: u32) -> Rank {
    Rank {
        id,
        required_level: 51,
        classes: 2,
        sequence: 100,
        rank: number,
        hotkey_sid: 0,
        hotkey_sid2: 0,
        title_sid: 11,
        desc_sid: 11,
        cost: number,
        prereq_skill: 0,
        prereq_minpoints: 0,
        kind: 1,
        spellid: -1,
        spell_type: 0,
        spell_refresh: 0,
        max_level: 15,
        last_id: previous,
        next_id: -1,
        cost2: number,
        effects: Vec::new(),
    }
}

#[test]
fn fallback_aa_has_one_current_rank_row_and_buys_the_next_exact_definition() {
    let mut online = OnlineState::new(true);
    let mut player = testing::player(7);
    player.level = 60;
    testing::admit(&mut online, 9, player);
    let mut updates = vec![
        Update::Selections(Some(vec![Selection { id: 12, value: 2 }])),
        Update::Points(Some(Points {
            aapoints: 7,
            aapoints_spent: 3,
            exp_aa: 0,
        })),
    ];
    for (id, previous, number) in [(11, -1, 1), (12, 11, 2), (13, 12, 3)] {
        updates.push(Update::Definition {
            id,
            rank: Some(rank(id, previous, number)),
        });
    }
    testing::news(
        &mut online,
        [WorldEvent::AdvancementAnswer(Admitted {
            session_id: 9,
            event: AdvancementAnswer::Updated { updates },
        })],
    );
    let rows = display(
        online.world(),
        WindowId::AlternateAdvancement,
        &Titles::parse("11^1^Ability"),
        9,
    )
    .1;
    assert_eq!(rows.len(), 1);
    assert!(rows[0].caption.contains("2/15"));
    assert!(rows[0].caption.contains("3 points"));
    assert!(matches!(
        rows[0].key,
        Some(OfferKey {
            purchase: Purchase::Advancement { rank: 13, cost: 3 },
            ..
        })
    ));
}

#[test]
fn fallback_owned_aa_row_colors_follow_next_rank_eligibility_instead_of_ownership() {
    let mut online = OnlineState::new(true);
    let mut player = testing::player(7);
    player.level = 60;
    testing::admit(&mut online, 9, player);
    let updates = vec![
        Update::Selections(Some(vec![Selection { id: 12, value: 2 }])),
        Update::Definition {
            id: 12,
            rank: Some(rank(12, 11, 2)),
        },
        Update::Definition {
            id: 13,
            rank: Some(rank(13, 12, 3)),
        },
    ];
    testing::news(
        &mut online,
        [WorldEvent::AdvancementAnswer(Admitted {
            session_id: 9,
            event: AdvancementAnswer::Updated { updates },
        })],
    );
    for (points, eligible) in [(2, false), (3, true), (0, false), (3, true)] {
        testing::news(
            &mut online,
            [WorldEvent::AdvancementAnswer(Admitted {
                session_id: 9,
                event: AdvancementAnswer::Updated {
                    updates: vec![Update::Points(Some(Points {
                        aapoints: points,
                        aapoints_spent: 3,
                        exp_aa: 0,
                    }))],
                },
            })],
        );
        let rows = display(
            online.world(),
            WindowId::AlternateAdvancement,
            &Titles::default(),
            9,
        )
        .1;
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].key.is_some(), eligible);
        assert_eq!(
            rows[0].tone.ink(),
            if eligible {
                Color::WHITE
            } else {
                Color::srgb_u8(192, 192, 192)
            }
        );
    }
}

/// A script's `train_aa` is the purchase the window's button makes: the same
/// ranks are on offer, and one purchase waits at a time.
#[test]
fn a_scripts_training_is_the_windows_purchase() {
    let mut online = OnlineState::new(true);
    let mut player = testing::player(7);
    player.level = 60;
    testing::admit(&mut online, 9, player);
    let (queue, commands) = std::sync::mpsc::sync_channel(4);
    let outbox = Outbox::new(Some(queue));
    let now = Instant::now();
    let refused = Ok(Some("You can't train that ability now"));
    // A rank the client doesn't know is not on offer.
    assert_eq!(train(&mut online, &outbox, 11, now), refused);
    let points = |aapoints| {
        Update::Points(Some(Points {
            aapoints,
            aapoints_spent: 0,
            exp_aa: 0,
        }))
    };
    let news = |online: &mut OnlineState, updates| {
        testing::news(
            online,
            [WorldEvent::AdvancementAnswer(Admitted {
                session_id: 9,
                event: AdvancementAnswer::Updated { updates },
            })],
        );
    };
    news(
        &mut online,
        vec![
            Update::Definition {
                id: 11,
                rank: Some(rank(11, -1, 1)),
            },
            Update::Selections(Some(Vec::new())),
            points(0),
        ],
    );
    // Nor is one it can't pay for.
    assert_eq!(train(&mut online, &outbox, 11, now), refused);
    news(&mut online, vec![points(3)]);
    assert!(commands.try_recv().is_err());
    assert_eq!(train(&mut online, &outbox, 11, now), Ok(None));
    assert!(matches!(
        commands.try_recv(),
        Ok(ClientCommand::Advancement(sent))
            if sent.command == AdvancementCommand::Train { rank_id: 11 }
    ));
    // The window's button waits for its answer, and so does the next step.
    assert!(online.world().buying().is_some());
    assert_eq!(
        train(&mut online, &outbox, 11, now),
        Ok(Some("A purchase is still waiting for the server"))
    );
    assert!(commands.try_recv().is_err());
}
