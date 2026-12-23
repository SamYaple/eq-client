//! The program's sums by hand, from the read's own steps.
use super::*;

/// A level 50 Human Warrior in 100 points of armor.
const ARMORED: Armor = Armor {
    class: 1,
    race: 1,
    level: 50,
    items: 100,
    spells: 0,
    avoidance: 0,
    defense: 210,
    agility: 80,
    weight: 0,
    drunk: 0,
};

#[test]
fn the_armor_class_adds_mitigation_and_avoidance() {
    // 133 + 70 + 4, and 37 + 373.
    assert_eq!((ARMORED.mitigation(), ARMORED.avoided()), (207, 410));
    assert_eq!(ARMORED.shown(), 728);
    // Cloth takes its armor whole, more of the skill and a third of a spell.
    let wizard = Armor {
        class: 12,
        level: 10,
        items: 30,
        spells: 9,
        defense: 100,
        agility: 75,
        ..ARMORED
    };
    assert_eq!((wizard.mitigation(), wizard.avoided()), (86, 197));
    assert_eq!(wizard.shown(), 334);
    let spells = 40;
    assert_eq!(Armor { spells, ..ARMORED }.mitigation(), 217);
    // An item's avoidance counts up to 100.
    for (avoidance, wanted) in [(30, 440), (150, 510)] {
        assert_eq!(
            Armor {
                avoidance,
                ..ARMORED
            }
            .avoided(),
            wanted
        );
    }
    assert_eq!(
        Armor {
            items: -900,
            defense: 0,
            agility: 0,
            ..ARMORED
        }
        .shown(),
        1
    );
}

#[test]
fn agility_and_level_decide_the_untrained_avoidance() {
    for (agility, level, wanted) in [
        (0, 50, -25),
        (39, 50, 0),
        (40, 50, 0),
        (60, 50, 0),
        (61, 50, 0),
        (74, 50, 2),
        (75, 6, 6),
        (75, 7, 20),
        (75, 20, 30),
        (75, 40, 36),
        (200, 50, 53),
        (255, 50, 53),
    ] {
        assert_eq!(agile(agility, level), wanted, "{agility} at {level}");
    }
}

#[test]
fn a_monks_load_takes_the_bonus_and_then_more() {
    // 55 x 4 / 3 at level 50, with a limit of 36 and 17 carried free.
    for (weight, wanted) in [
        (0, 73),
        (17, 73),
        (20, 58),
        (34, 0),
        (37, 0),
        (38, -8),
        (200, -73),
    ] {
        let monk = Armor {
            class: 7,
            weight,
            ..ARMORED
        };
        assert_eq!(monk.trained(), wanted, "{weight}");
    }
}

#[test]
fn rogues_beastlords_and_iksar_have_their_own_armor() {
    for (class, race, level, agility, wanted) in [
        (9, 1, 29, 100, 0),
        (9, 1, 30, 75, 0),
        (9, 1, 30, 76, 1),
        (9, 1, 30, 100, 5),
        (9, 1, 60, 100, 12),
        (15, 9, 10, 100, 0),
        (15, 9, 20, 80, 5),
        (15, 9, 60, 100, 16),
        (1, 128, 5, 80, 10),
        (1, 128, 20, 80, 20),
        (1, 128, 60, 80, 35),
    ] {
        let armor = Armor {
            class,
            race,
            level,
            agility,
            ..ARMORED
        };
        assert_eq!(armor.trained(), wanted, "{class} {race} {level} {agility}");
    }
}

/// A level 50 Warrior with a sword and 100 strength.
const ARMED: Attack = Attack {
    ranger: false,
    level: 50,
    berserk: false,
    offense: 210,
    weapon: 200,
    attribute: 100,
    spells: 0,
    worn: 0,
    profile: 0,
    drunk: 0,
};

#[test]
fn the_attack_adds_offence_and_the_strike() {
    assert_eq!((ARMED.offence(), ARMED.strike()), (417, 216));
    assert_eq!(ARMED.shown(), 850);
    let berserk = Attack {
        berserk: true,
        ..ARMED
    };
    assert_eq!(berserk.offence(), 437);
    assert_eq!(berserk.shown(), 877);
    // Drink clouds the offence and takes the place of the berserk's part.
    for (drunk, wanted) in [(41, 437), (42, 371), (100, 250), (200, 41)] {
        assert_eq!(Attack { drunk, ..berserk }.offence(), wanted, "{drunk}");
    }
    let ranger = Attack {
        ranger: true,
        level: 60,
        spells: 30,
        worn: 20,
        profile: 5,
        attribute: 74,
        ..ARMED
    };
    assert_eq!(ranger.strike(), 200 + 24 + 55);
}

#[test]
fn an_items_type_names_the_skill_and_the_best_share_counts() {
    let skills = [0, 1, 2, 3, 4, 5, 7, 9, 10, 35, 45].map(weapon_skill);
    assert_eq!(
        skills,
        [1, 3, 36, 0, 2, 7, 51, -1, 15, 36, 28].map(|skill| u32::try_from(skill).ok())
    );
    let share = |skill, percent, limit| SkillModifier {
        skill,
        percent,
        limit,
    };
    let worn = [share(1, 5, 0), share(1, 10, 15), share(15, 50, 0)];
    assert_eq!(best_share(&worn, 1, 200), 15);
    assert_eq!(best_share(&worn, 1, 100), 10);
    assert_eq!(best_share(&worn, 33, 200), 0);
}
