use super::*;
use crate::online::{OnlineState, testing};

/// An admitted rogue of this class with these skills above zero.
fn character(class: u32, level: u8, skills: &[u32]) -> OnlineState {
    let mut online = OnlineState::new(true);
    let mut player = testing::player(7);
    player.class = Some(class);
    player.level = level;
    let mut values = vec![0; 100];
    for &skill in skills {
        values[usize::try_from(skill).unwrap()] = 5;
    }
    player.skills = Some(values);
    testing::admit(&mut online, 1, player);
    online
}

const ROGUE: u32 = 9;
const WARRIOR: u32 = 1;
const PALADIN: u32 = 3;

/// Backstab, Bind Wound, Disarm Traps, Hide, Pick Lock, Sense Heading,
/// Sneak, Pick Pockets, Fishing, Sense Traps and Begging.
const ROGUE_SKILLS: [u32; 11] = [8, 9, 17, 29, 35, 40, 42, 48, 55, 62, 67];

fn button(page: Page, index: usize) -> AbilityButton {
    AbilityButton { page, index }
}

fn names(offers: &[Offer]) -> Vec<&'static str> {
    offers.iter().map(|offer| offer.name).collect()
}

fn offers(world: &ClientWorld, page: Page) -> Vec<Offer> {
    offered(world, page, crate::skills::ListFacts::default())
}

#[test]
fn a_first_level_rogues_zero_skill_choices_preserve_native_racial_eligibility_and_order() {
    for (race, expected) in [
        (1, &[9, 40, 42, 55, 67][..]),
        (11, &[9, 29, 40, 42, 55, 67][..]),
    ] {
        let mut online = OnlineState::new(true);
        let mut player = testing::player(7);
        player.race = race;
        player.class = Some(ROGUE);
        player.level = 1;
        player.skills = Some(vec![0; 100]);
        testing::admit(&mut online, 1, player);
        let offers = offers(online.world(), Page::Abilities);
        assert_eq!(
            offers.iter().map(|offer| offer.slot).collect::<Vec<_>>(),
            expected
                .iter()
                .copied()
                .map(Slot::Skill)
                .collect::<Vec<_>>()
        );
        assert!(offers.iter().all(|offer| offer.value == Some(0)));
        if race == 11 {
            assert_eq!(
                names(&offers),
                [
                    "Bind Wound",
                    "Hide",
                    "Sense Heading",
                    "Sneak",
                    "Fishing",
                    "Begging"
                ]
            );
        }
    }
}

#[test]
fn picker_presence_matches_the_shared_rules_without_inventing_look_ahead() {
    use eq_client_assets::skills::{LookAhead, Presence, SkillInputs};
    let unknown = LookAhead::default();
    let ahead = LookAhead {
        player_spawn: Some(true),
        bound: Some(3),
    };
    for (race, raw, look_ahead, expected) in [
        (1, 0, unknown, Presence::Hidden),
        (11, 0, unknown, Presence::Shown),
        (1, 5, unknown, Presence::Unresolved),
        (1, 5, ahead, Presence::Shown),
        (
            1,
            5,
            LookAhead {
                player_spawn: Some(true),
                bound: None,
            },
            Presence::Unresolved,
        ),
        (
            1,
            5,
            LookAhead {
                player_spawn: None,
                bound: Some(3),
            },
            Presence::Unresolved,
        ),
        (
            1,
            5,
            LookAhead {
                player_spawn: Some(false),
                bound: Some(3),
            },
            Presence::Hidden,
        ),
        (
            1,
            5,
            LookAhead {
                player_spawn: Some(true),
                bound: Some(1),
            },
            Presence::Hidden,
        ),
    ] {
        let mut online = OnlineState::new(true);
        let mut player = testing::player(7);
        player.race = race;
        player.class = Some(ROGUE);
        player.level = 1;
        let mut skills = vec![0; 100];
        skills[29] = raw;
        player.skills = Some(skills);
        testing::admit(&mut online, 1, player);
        let facts = crate::skills::ListFacts {
            inputs: crate::skills::SkillWindowInputs { look_ahead },
            ..Default::default()
        };
        assert_eq!(
            facts.client.skill_rules().presence(
                29,
                raw,
                SkillInputs {
                    race,
                    class: Some(ROGUE),
                    level: 1,
                    look_ahead,
                }
            ),
            expected
        );
        let rows = offered(online.world(), Page::Abilities, facts);
        assert_eq!(
            rows.iter().any(|row| row.slot == Slot::Skill(29)),
            expected == Presence::Shown,
            "race={race} raw={raw} look_ahead={look_ahead:?}"
        );
    }
}

#[test]
fn missing_profile_class_or_raw_skill_never_invents_a_picker_row() {
    let empty = OnlineState::new(true);
    assert_eq!(offers(empty.world(), Page::Abilities), []);
    for (class, skills) in [
        (None, Some(vec![0; 100])),
        (Some(ROGUE), None),
        (Some(ROGUE), Some(Vec::new())),
    ] {
        let mut online = OnlineState::new(true);
        let mut player = testing::player(7);
        player.class = class;
        player.level = 1;
        player.skills = skills;
        testing::admit(&mut online, 1, player);
        assert_eq!(offers(online.world(), Page::Abilities), []);
    }
}

#[test]
fn other_installed_generations_keep_the_previous_learned_skill_picker_order() {
    use eq_client_assets::ui::InstalledClient;
    let online = character(ROGUE, 21, &ROGUE_SKILLS);
    for client in [InstalledClient::EqMac, InstalledClient::Rof2] {
        let facts = crate::skills::ListFacts {
            client,
            ..Default::default()
        };
        assert_eq!(
            names(&offered(online.world(), Page::Abilities, facts)),
            [
                "Disarm Traps",
                "Hide",
                "Pick Lock",
                "Sense Heading",
                "Sneak",
                "Pick Pockets",
                "Fishing",
                "Sense Traps",
                "Begging",
                "Backstab",
                "Bind Wound",
            ]
        );
        assert_eq!(
            names(&offered(online.world(), Page::Combat, facts)),
            ["Backstab", "Bind Wound"]
        );
    }
}

#[test]
fn the_pickers_scan_supported_skills_by_id_and_combat_keeps_its_category() {
    let online = character(ROGUE, 21, &ROGUE_SKILLS);
    let world = online.world();
    assert_eq!(
        names(&offers(world, Page::Abilities)),
        [
            "Backstab",
            "Bind Wound",
            "Disarm Traps",
            "Hide",
            "Pick Lock",
            "Sense Heading",
            "Sneak",
            "Pick Pockets",
            "Fishing",
            "Sense Traps",
            "Begging",
        ]
    );
    // Fishing, an ability skill, is never on the Combat page's list.
    assert_eq!(
        names(&offers(world, Page::Combat)),
        ["Backstab", "Bind Wound"]
    );
    assert_eq!(offers(world, Page::Abilities)[8].value, Some(5));
    // Only skills the player has: a fresh character has no Sense Traps.
    let fresh = character(ROGUE, 1, &[55]);
    assert!(!names(&offers(fresh.world(), Page::Abilities)).contains(&"Sense Traps"));
}

#[test]
fn a_knights_ability_and_the_disciplines_come_after_the_programs_list() {
    let online = character(PALADIN, 1, &[9]);
    let combat = offers(online.world(), Page::Combat);
    assert_eq!(names(&combat), ["Bind Wound", "Taunt", "Lay on Hands"]);
    // The program's special number for it (R17b).
    assert_eq!(combat[2].slot, Slot::Skill(107));
    let offers = offers(online.world(), Page::Abilities);
    assert_eq!(names(&offers).last(), Some(&"Lay on Hands"));
}

#[test]
fn before_the_first_choice_combat_defaults_follow_the_character_then_all_ten_are_kept() {
    let mut online = character(WARRIOR, 1, &[30]);
    let mut choices = Choices::default();
    let combat = |online: &OnlineState, choices: &Choices, index| {
        assigned(online.world(), choices, button(Page::Combat, index))
    };
    assert_eq!(
        combat(&online, &choices, 0),
        Some(Binding::Ability(Ability::Kick))
    );
    assert_eq!(combat(&online, &choices, 1), None);
    assert!(!choices.kept());
    // A skill gained later shows as it would without the picker.
    online = character(WARRIOR, 5, &[30, 73]);
    assert_eq!(
        combat(&online, &choices, 1),
        Some(Binding::Ability(Ability::Taunt))
    );
    choices.choose(
        online.world(),
        button(Page::Abilities, 0),
        Slot::Skill(Ability::Fishing.skill()),
    );
    assert!(choices.kept());
    assert_eq!(
        choices.slot(button(Page::Combat, 1)),
        Slot::Skill(Ability::Taunt.skill())
    );
    assert_eq!(choices.slot(button(Page::Combat, 2)), Slot::Empty);
    // Kept now: another skill gained no longer moves the buttons.
    online = character(WARRIOR, 10, &[30, 73, 74]);
    assert_eq!(
        combat(&online, &choices, 1),
        Some(Binding::Ability(Ability::Taunt))
    );
    assert_eq!(combat(&online, &choices, 2), None);
    assert_eq!(
        assigned(online.world(), &choices, button(Page::Abilities, 0)),
        Some(Binding::Ability(Ability::Fishing))
    );
}

#[test]
fn the_program_keys_carry_only_skill_numbers_and_the_rest_goes_in_the_clients_own_section() {
    let online = character(PALADIN, 1, &[9]);
    let mut choices = Choices::default();
    choices.choose(online.world(), button(Page::Combat, 1), Slot::Skill(107));
    choices.choose(
        online.world(),
        button(Page::Abilities, 5),
        Slot::Discipline(4503),
    );
    choices.choose(online.world(), button(Page::Abilities, 4), Slot::Skill(71));
    let text = choices.text();
    // Unassigned Abilities remain empty; the Combat knight default and
    // its explicitly selected second copy retain their special numbers.
    assert!(text.contains("[Abilities]\nAbility1=-1\n"));
    assert!(text.contains(
        "Ability5=71\nAbility6=-1\n[CombatSkills]\nCombatSkill1=107\nCombatSkill2=107\n"
    ));
    assert!(text.contains("[ClientAbilities]\nAbility6=discipline:4503\n"));
    assert!(!text.contains("knight:"));
    let read = Choices::read(&text);
    assert_eq!(read, choices);
    assert_eq!(read.text(), text);
}

#[test]
fn a_file_read_back_keeps_empty_unknown_and_own_buttons() {
    let read = Choices::read(
        "[Abilities]\nAbility1=55\nAbility2=-1\nAbility3=72\nAbility9=8\n[CombatSkills]\nCombatSkill1=105\n[ClientAbilities]\nAbility4=discipline:unknown\n",
    );
    assert!(read.kept());
    assert_eq!(read.slot(button(Page::Abilities, 0)), Slot::Skill(55));
    assert_eq!(read.slot(button(Page::Abilities, 1)), Slot::Empty);
    assert_eq!(read.slot(button(Page::Abilities, 2)), Slot::Skill(72));
    assert_eq!(read.slot(button(Page::Abilities, 3)), Slot::Empty);
    // A special number reads back as itself.
    assert_eq!(read.slot(button(Page::Combat, 0)), Slot::Skill(105));
    // A missing key is empty once the file is the player's own.
    assert_eq!(read.slot(button(Page::Combat, 3)), Slot::Empty);
}

#[test]
fn a_discipline_an_earlier_version_saved_by_name_reads_back_as_its_spell() {
    let read = Choices::read(
        "[Abilities]\nAbility1=-1\nAbility2=-1\n[ClientAbilities]\nAbility1=discipline:evasive\nAbility2=discipline:4585\n",
    );
    assert_eq!(
        read.slot(button(Page::Abilities, 0)),
        Slot::Discipline(4503)
    );
    assert_eq!(
        read.slot(button(Page::Abilities, 1)),
        Slot::Discipline(4585)
    );
    // Disciplines live in the Combat Abilities window now: a warrior who
    // knows one finds none in this client's order or the picker.
    let mut online = character(WARRIOR, 60, &[]);
    testing::news(
        &mut online,
        [eq_client_core::WorldEvent::Disciplines(vec![4503])],
    );
    for page in [Page::Combat, Page::Abilities] {
        assert!(
            offers(online.world(), page)
                .iter()
                .all(|offer| !matches!(offer.slot, Slot::Discipline(_)))
        );
        for index in 0..COMBAT_BUTTONS {
            assert!(!matches!(
                assigned(online.world(), &Choices::default(), button(page, index)),
                Some(Binding::Discipline(_))
            ));
        }
    }
    // The kept button still holds it.
    assert_eq!(
        assigned(online.world(), &read, button(Page::Abilities, 0)),
        Some(Binding::Discipline(4503))
    );
}

#[test]
fn the_installed_clients_choices_seed_the_buttons_but_are_not_the_players_own() {
    let installed = Choices::installed(&eq_client_assets::ui::AbilityChoices {
        abilities: [Some(55), Some(-1), None, None, None, None],
        combat: [Some(105), None, None, None],
    });
    assert!(!installed.kept());
    assert_eq!(installed.slot(button(Page::Abilities, 0)), Slot::Skill(55));
    assert_eq!(installed.slot(button(Page::Abilities, 1)), Slot::Empty);
    assert_eq!(installed.slot(button(Page::Abilities, 2)), Slot::Follows);
    assert_eq!(installed.slot(button(Page::Combat, 0)), Slot::Skill(105));
}

#[test]
fn a_choice_the_client_cannot_use_is_not_empty_and_says_so() {
    let online = character(ROGUE, 21, &ROGUE_SKILLS);
    let world = online.world();
    let mut choices = Choices::default();
    let place = button(Page::Abilities, 2);
    choices.choose(world, place, Slot::Skill(105));
    assert_eq!(assigned(world, &choices, place), None);
    assert!(!empty(world, &choices, place));
    assert_eq!(
        caption(
            world,
            &choices,
            &crate::spellbook::SpellNames::default(),
            place
        ),
        UNUSABLE
    );
    choices.choose(world, place, Slot::Empty);
    assert!(empty(world, &choices, place));
    assert_eq!(
        caption(
            world,
            &choices,
            &crate::spellbook::SpellNames::default(),
            place
        ),
        "3"
    );
    // A skill no longer held keeps its button; the session refuses a press.
    let fresh = character(ROGUE, 1, &[]);
    choices.choose(fresh.world(), place, Slot::Skill(Ability::PickLock.skill()));
    assert_eq!(
        assigned(fresh.world(), &choices, place),
        Some(Binding::Ability(Ability::PickLock))
    );
}

#[test]
fn a_special_number_survives_a_save_and_another_classs_is_kept_unusable() {
    let online = character(PALADIN, 1, &[9]);
    let place = button(Page::Combat, 0);
    let mut choices = Choices::default();
    choices.choose(online.world(), place, Slot::Skill(107));
    assert_eq!(
        assigned(online.world(), &choices, place),
        Some(Binding::KnightAbility(KnightAbility::LayOnHands))
    );
    let text = choices.text();
    assert!(text.contains("CombatSkill1=107\n"));
    assert_eq!(Choices::read(&text), choices);
    // Another class's special, or one the client has no use for, is kept
    // and unusable.
    let rogue = character(ROGUE, 21, &ROGUE_SKILLS);
    assert_eq!(assigned(rogue.world(), &choices, place), None);
    assert_eq!(
        caption(
            rogue.world(),
            &choices,
            &crate::spellbook::SpellNames::default(),
            place
        ),
        UNUSABLE
    );
    for special in [111, 114, 115] {
        let mut kept = choices;
        kept.choose(rogue.world(), place, Slot::Skill(special));
        assert_eq!(
            Choices::read(&kept.text()).slot(place),
            Slot::Skill(special)
        );
        assert_eq!(assigned(rogue.world(), &kept, place), None);
    }
}

#[test]
fn fresh_abilities_are_numbered_empty_before_and_after_skills_change() {
    let choices = Choices::default();
    let names = crate::spellbook::SpellNames::default();
    for skills in [&[][..], &ROGUE_SKILLS[..]] {
        let online = character(ROGUE, 21, skills);
        for index in 0..ABILITY_BUTTONS {
            let place = button(Page::Abilities, index);
            assert_eq!(assigned(online.world(), &choices, place), None);
            assert!(empty(online.world(), &choices, place));
            assert_eq!(
                caption(online.world(), &choices, &names, place),
                (index + 1).to_string()
            );
        }
        assert!(!choices.kept());
    }
    // Combat defaults and knight bindings belong to the separate page.
    let online = character(PALADIN, 1, &[]);
    assert_eq!(
        assigned(online.world(), &choices, button(Page::Combat, 0)),
        Some(Binding::KnightAbility(KnightAbility::LayOnHands))
    );
}

#[test]
fn a_manual_choice_leaves_other_abilities_empty_and_survives_skill_changes_and_reload() {
    let online = character(ROGUE, 1, &[55]);
    let mut choices = Choices::default();
    let place = button(Page::Abilities, 4);
    choices.choose(online.world(), place, Slot::Skill(55));
    let text = choices.text();
    assert!(choices.kept());
    assert_eq!(Choices::read(&text), choices);
    let trained = character(ROGUE, 21, &ROGUE_SKILLS);
    for index in 0..ABILITY_BUTTONS {
        let expected = if index == 4 {
            Some(Binding::Ability(Ability::Fishing))
        } else {
            None
        };
        assert_eq!(
            assigned(
                trained.world(),
                &Choices::read(&text),
                button(Page::Abilities, index)
            ),
            expected
        );
        assert_eq!(
            choices.slot(button(Page::Abilities, index)),
            if index == 4 {
                Slot::Skill(55)
            } else {
                Slot::Empty
            }
        );
    }
    choices.choose(trained.world(), place, Slot::Empty);
    assert_eq!(Choices::read(&choices.text()).slot(place), Slot::Empty);
    assert_eq!(
        caption(
            trained.world(),
            &choices,
            &crate::spellbook::SpellNames::default(),
            place
        ),
        "5"
    );
}

#[test]
fn installed_ability_choices_keep_explicit_assignments_and_leave_missing_slots_empty() {
    let online = character(ROGUE, 21, &ROGUE_SKILLS);
    let choices = Choices::installed(&eq_client_assets::ui::AbilityChoices {
        abilities: [Some(55), Some(-1), None, None, None, None],
        combat: [None; COMBAT_BUTTONS],
    });
    assert_eq!(
        assigned(online.world(), &choices, button(Page::Abilities, 0)),
        Some(Binding::Ability(Ability::Fishing))
    );
    for index in 1..ABILITY_BUTTONS {
        assert_eq!(
            assigned(online.world(), &choices, button(Page::Abilities, index)),
            None
        );
    }
    assert!(!choices.kept());
}
