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
