use super::*;

const SPEAK: Step<'_> = Step {
    activity_type: 4,
    target: "Synthetic Guard",
    items: "",
    goal: 1,
    skill: 0,
    spell: 0,
    words: "",
};

#[test]
fn a_step_says_its_own_words_or_its_types_string() {
    let messages = Messages::parse(
        "EQST0002\n0 5\n3468 K %1 of %2\n3470 L %1 %3\n3498 L %1 %3 at %2\n6001 S %2\n6054 U %5 on %2\n",
    );
    let say = |wanted: Step<'_>| step(wanted, &messages, None);
    assert_eq!(say(SPEAK), "S Synthetic Guard");
    assert_eq!(
        say(Step {
            words: "Own words",
            ..SPEAK
        }),
        "Own words"
    );
    let kill = Step {
        activity_type: 2,
        target: "rats",
        goal: 3,
        ..SPEAK
    };
    assert_eq!(say(kill), "K 3 of rats");
    // Loot has a string for each of its two shapes.
    let loot = Step {
        activity_type: 3,
        items: "tails",
        ..kill
    };
    assert_eq!(say(loot), "L 3 tails at rats");
    assert_eq!(say(Step { target: "", ..loot }), "L 3 tails");
    let skill = Step {
        activity_type: 10,
        skill: 30,
        ..SPEAK
    };
    assert_eq!(say(skill), "U Kick on Synthetic Guard");
}

#[test]
fn a_step_without_a_string_still_says_what_it_names() {
    let say = |wanted: Step<'_>| step(wanted, &Messages::default(), None);
    assert_eq!(say(SPEAK), "Speak with Synthetic Guard");
    assert_eq!(
        say(Step {
            activity_type: 100,
            ..SPEAK
        }),
        "Complete Synthetic Guard"
    );
    assert!(known(11) && !known(100) && !known(0) && !known(-1));
}

#[test]
fn a_description_shows_the_sections_whose_steps_are_known_and_not_all_done() {
    // Steps 1 and 2 are known, 1 is done, and 3 isn't known yet.
    let at = |number: u32| {
        (number < 3).then(|| Described {
            words: format!("step {number}"),
            done: number == 1,
        })
    };
    for (text, shown) in [
        ("Always.", "Always."),
        ("Always. [1]Done.[2]Now.", "Always. Now."),
        ("[1,2]Both.[2, 3]Later.", "Both."),
        ("[3]Later.", ""),
        ("Do %2, then %1.", "Do step 2, then step 1."),
        ("%3 and %20 and %25", " and  and step 25"),
        ("A 5% cut [see me] %x", "A 5% cut [see me] %x"),
        ("[open", "[open"),
        ("Caf\u{e9} %\u{e9}", "Caf\u{e9} %\u{e9}"),
    ] {
        assert_eq!(describe(text, at), shown, "{text}");
    }
}
