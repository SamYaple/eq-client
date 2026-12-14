use std::{fmt::Write as _, path::Path, time::Duration};

use super::*;
use crate::{Program, Step, execution::FlowStatus, language::Field};

/// Runs a program offline to its end: its reports, in order.
fn reports(source: &str) -> Result<Vec<String>, String> {
    let program = Program::parse(source, Path::new(".")).unwrap();
    let (_, actions, code) = program.into_parts();
    let mut run = Run::new(code.expect("a structured program"), actions);
    let mut status = RunStatus {
        flow: Some(FlowStatus::default()),
        ..RunStatus::default()
    };
    let mut reports = Vec::new();
    let mut now = Duration::ZERO;
    while !run.done() {
        now += Duration::from_secs(1);
        if let Tick::Action(queued) = run.execute(&|_| Value::Unknown, &mut status, now)?
            && let Step::Report(text) = queued.step
        {
            reports.push(text);
        }
    }
    Ok(reports)
}

/// Runs a program offline to its end, or its error: the flow status.
fn finished(source: &str) -> Result<FlowStatus, String> {
    let program = Program::parse(source, Path::new(".")).unwrap();
    let (_, actions, code) = program.into_parts();
    let mut run = Run::new(code.expect("a structured program"), actions);
    let mut status = RunStatus {
        flow: Some(FlowStatus::default()),
        ..RunStatus::default()
    };
    let mut now = Duration::ZERO;
    while !run.done() {
        now += Duration::from_secs(1);
        run.execute(&|_| Value::Unknown, &mut status, now)?;
    }
    Ok(status.flow.unwrap())
}

#[test]
fn functions_run_when_called_before_or_after_their_definition() {
    let source = "pick(1)\ndef pick(n: int):\n    if n == 1:\n        report(\"one\")\n    else:\n        report(\"other\")\npick(2)\n";
    assert_eq!(reports(source).unwrap(), ["one", "other"]);
    // Arguments are expressions, read in the caller.
    let source = "a: int = 3\ndef show(n: int, loud: bool, word: text):\n    if loud and n == 4 and word == \"hi\":\n        report(\"yes\")\ndef outer(n: int):\n    show(n + 1, True, \"hi\")\nouter(a)\n";
    assert_eq!(reports(source).unwrap(), ["yes"]);
    // A function with no parameters, and one with only pass.
    let source =
        "def nothing():\n    pass\ndef hello():\n    report(\"hello\")\nnothing()\nhello()\n";
    assert_eq!(reports(source).unwrap(), ["hello"]);
}

#[test]
fn globals_are_shared_and_locals_belong_to_one_call() {
    let source = "count: int = 0\ndef bump():\n    step: int = 1\n    count += step\nbump()\nbump()\nif count == 2:\n    report(\"two\")\n";
    assert_eq!(reports(source).unwrap(), ["two"]);
    // Each recursive call has its own parameter and loop.
    let source = "def tour(n: int):\n    for i in range(2):\n        report(\"step\")\n        if n > 0:\n            tour(n - 1)\n    if n == 1:\n        report(\"back\")\ntour(1)\n";
    assert_eq!(
        reports(source).unwrap(),
        ["step", "step", "step", "step", "step", "step", "back"]
    );
    // A global declared below the function is unset until its line runs.
    let early =
        "show()\ng: int = 1\ndef show():\n    if g == 1:\n        report(\"set\")\nshow()\n";
    let error = reports(early).unwrap_err();
    assert_eq!(
        error,
        "'g' is read before its declaration ran (in show, called from line 1)"
    );
    let known = "show()\ng: int = 1\ndef show():\n    if known(g):\n        pass\n";
    assert!(
        reports(known)
            .unwrap_err()
            .starts_with("'g' is read before")
    );
    // Assigning it is the same error, and the declaration's value is
    // never overwritten by an earlier call.
    let assigned = "set()\ng: int = 1\ndef set():\n    g = 5\n";
    assert_eq!(
        reports(assigned).unwrap_err(),
        "'g' is assigned before its declaration ran (in set, called from line 1)"
    );
    let compound = "set()\ng: int = 1\ndef set():\n    g += 5\n";
    assert_eq!(reports(compound), reports(assigned));
    let late = "g: int = 1\nshow()\ndef show():\n    if g == 1:\n        report(\"set\")\n";
    assert_eq!(reports(late).unwrap(), ["set"]);
}

#[test]
fn return_leaves_the_call_and_its_loops() {
    let source = "def first():\n    for i in range(5):\n        if i == 2:\n            return\n        report(\"i\")\n    report(\"never\")\nfor j in range(2):\n    first()\nreport(\"after\")\n";
    assert_eq!(reports(source).unwrap(), ["i", "i", "i", "i", "after"]);
    let source =
        "def stop():\n    while True, limit=10:\n        return\nstop()\nreport(\"after\")\n";
    assert_eq!(reports(source).unwrap(), ["after"]);
}

#[test]
fn calls_nest_at_most_eight_deep() {
    let source = "def dive(n: int):\n    if n < 20:\n        dive(n + 1)\ndive(1)\n";
    let error = reports(source).unwrap_err();
    assert!(
        error.starts_with("calls can nest at most 8 deep"),
        "{error}"
    );
    assert!(error.ends_with("(in dive, called from line 3)"), "{error}");
    let source = "def dive(n: int):\n    if n < 8:\n        dive(n + 1)\ndive(1)\nreport(\"ok\")\n";
    assert_eq!(reports(source).unwrap(), ["ok"]);
}

#[test]
fn a_call_is_one_statement_and_the_cap_counts_function_bodies() {
    let flow = finished("def f():\n    pass\nf()\nf()\n").unwrap();
    assert_eq!(flow.statements(), 2);
    let flow = finished("def f():\n    n: int = 1\nf()\n").unwrap();
    assert_eq!(flow.statements(), 2);
    let source =
        "def busy():\n    for i in range(100):\n        pass\nfor j in range(100):\n    busy()\n";
    let error = finished(source).unwrap_err();
    assert!(
        error.starts_with("maximum of 5000 executed statements reached (in busy"),
        "{error}"
    );
}

#[test]
fn an_elif_chain_takes_exactly_one_branch() {
    for (n, taken) in [(1, "one"), (2, "two"), (3, "three"), (5, "other")] {
        let source = format!(
            "n: int = {n}\nif n == 1:\n    report(\"one\")\nelif n == 2:\n    report(\"two\")\nelif n == 3:\n    report(\"three\")\nelse:\n    report(\"other\")\nreport(\"after\")\n"
        );
        assert_eq!(reports(&source).unwrap(), [taken, "after"], "{n}");
    }
    // An elif chain is one nesting level, so a chain can be long.
    let mut chain = "n: int = 20\nif n == 0:\n    report(\"0\")\n".to_owned();
    for k in 1..=20 {
        write!(chain, "elif n == {k}:\n    report(\"{k}\")\n").unwrap();
    }
    assert_eq!(reports(&chain).unwrap(), ["20"]);
}

#[test]
fn for_loops_count_from_zero_and_break_and_continue_their_own_loop() {
    let source = "total: int = 0\nfor i in range(6):\n    if i == 1:\n        continue\n    if i == 4:\n        break\n    total += i\n    report(\"tick\")\nif total == 5:\n    report(\"five\")\n";
    assert_eq!(reports(source).unwrap(), ["tick", "tick", "tick", "five"]);
    let nested = "for i in range(2):\n    for j in range(3):\n        if j == 1:\n            break\n        report(\"inner\")\n    report(\"outer\")\n";
    assert_eq!(
        reports(nested).unwrap(),
        ["inner", "outer", "inner", "outer"]
    );
    let sibling = "for i in range(2):\n    pass\nfor i in range(1):\n    if i == 0:\n        report(\"again\")\n";
    assert_eq!(reports(sibling).unwrap(), ["again"]);
    assert_eq!(
        reports("for _ in range(0):\n    report(\"never\")\n").unwrap(),
        [""; 0]
    );
    assert!(
        reports("n: int = 101\nfor _ in range(n):\n    pass\n")
            .unwrap_err()
            .contains("from 0 to 100")
    );
}

#[test]
fn a_while_cap_counts_iterations_a_continue_ends() {
    let source = "n: int = 0\nwhile True, limit=5:\n    n += 1\n    if n < 3:\n        continue\n    report(\"late\")\n";
    assert_eq!(reports(source).unwrap(), ["late", "late", "late"]);
    let broken = "n: int = 0\nwhile n < 50, limit=100:\n    n += 1\n    if n == 2:\n        break\n    report(\"once\")\nif n == 2:\n    report(\"left at two\")\n";
    assert_eq!(reports(broken).unwrap(), ["once", "left at two"]);
}

#[test]
fn loop_counters_are_read_only_and_scoped_to_their_loop() {
    let base = Path::new(".");
    for (source, message) in [
        ("for i in range(2):\n    i = 1\n", "loop variable"),
        ("for i in range(2):\n    i += 1\n", "loop variable"),
        (
            "for i in range(2):\n    for i in range(2):\n        pass\n",
            "already declared",
        ),
        (
            "i: int = 0\nfor i in range(2):\n    pass\n",
            "already declared",
        ),
        (
            "for i in range(2):\n    pass\nj: int = i\n",
            "unknown variable",
        ),
        ("for i in range(True):\n    pass\n", "expected int"),
        ("for i in [1, 2]:\n    pass\n", "range(count)"),
        ("for wait in range(2):\n    pass\n", "reserved"),
        ("t: text = \"a\"\nt += \"b\"\n", "int"),
        ("break\n", "outside a loop"),
        ("if True:\n    continue\n", "outside a loop"),
    ] {
        let errors = Program::diagnostics(source, base);
        assert!(
            errors
                .first()
                .is_some_and(|error| error.message.contains(message)),
            "{source}: {errors:?}"
        );
    }
}

/// Runs a program offline under the default length's counts or without
/// them, for at most `ticks` statements: its result, flow, reports and
/// whether it ended.
fn lengthened(
    source: &str,
    counted: bool,
    ticks: usize,
) -> (Result<(), String>, RunStatus, usize, bool) {
    let program = Program::parse(source, Path::new(".")).unwrap();
    let (_, actions, code) = program.into_parts();
    let mut run = Run::new(code.expect("a structured program"), actions);
    run.counted(counted);
    let mut status = RunStatus {
        flow: Some(FlowStatus::default()),
        ..RunStatus::default()
    };
    let mut reports = 0;
    let mut now = Duration::ZERO;
    for _ in 0..ticks {
        if run.done() {
            break;
        }
        now += Duration::from_secs(1);
        match run.execute(&|_| Value::Unknown, &mut status, now) {
            Ok(Tick::Action(_)) => reports += 1,
            Ok(Tick::Logic) => (),
            Err(error) => return (Err(error), status, reports, false),
        }
    }
    let done = run.done();
    (Ok(()), status, reports, done)
}

#[test]
fn only_the_default_length_counts_statements_actions_and_loops() {
    // A while with no written cap: the default's 5,000 statements end it;
    // a longer length lets it go, one statement a tick, until Stop.
    let spin = "while True:\n    pass\n";
    let (result, ..) = lengthened(spin, true, 20_000);
    assert_eq!(
        result.unwrap_err(),
        "maximum of 5000 executed statements reached"
    );
    let (result, status, _, done) = lengthened(spin, false, 20_000);
    assert!(result.is_ok() && !done);
    assert_eq!(status.flow.as_ref().unwrap().statements(), 20_000);
    // Nothing the run keeps grows with its length (L4).
    assert!(status.events().len() <= 64);
    assert!(status.flow.as_ref().unwrap().loops().len() <= 1);
    // 600 actions: past the default's 500.
    let many = "for i in range(600):\n    report(\"x\")\n";
    let (result, ..) = lengthened(many, true, 5_000);
    assert!(
        result
            .unwrap_err()
            .contains("range count must be from 0 to 100")
    );
    let (result, _, reports, done) = lengthened(many, false, 5_000);
    assert!(result.is_ok() && done);
    assert_eq!(reports, 600);
    let capped = "for i in range(100):\n    for j in range(6):\n        report(\"x\")\n";
    let (result, ..) = lengthened(capped, true, 5_000);
    assert_eq!(
        result.unwrap_err(),
        "maximum of 500 executed actions reached"
    );
    // A range past 100 is refused only under the default length.
    let wide = "for i in range(101):\n    pass\n";
    let (result, ..) = lengthened(wide, true, 1_000);
    assert!(result.unwrap_err().contains("under the default run length"));
    let (result, _, _, done) = lengthened(wide, false, 1_000);
    assert!(result.is_ok() && done);
    let (result, ..) = lengthened("for i in range(0 - 1):\n    pass\n", false, 10);
    assert!(result.unwrap_err().contains("negative"));
}

#[test]
fn a_longer_length_keeps_the_action_pace() {
    for counted in [true, false] {
        let source = "n: int = 0\nreport(\"a\")\nreport(\"b\")\n";
        let program = Program::parse(source, Path::new(".")).unwrap();
        let (_, actions, code) = program.into_parts();
        let mut run = Run::new(code.unwrap(), actions);
        run.counted(counted);
        let mut status = RunStatus {
            flow: Some(FlowStatus::default()),
            ..RunStatus::default()
        };
        let start = Duration::from_secs(1);
        // The declaration is logic; the first report is the action.
        assert!(matches!(
            run.execute(&|_| Value::Unknown, &mut status, start),
            Ok(Tick::Logic)
        ));
        assert!(matches!(
            run.execute(&|_| Value::Unknown, &mut status, start),
            Ok(Tick::Action(_))
        ));
        // The next action waits the same 100 ms under any length.
        assert!(run.paced(start + ACTION_INTERVAL.saturating_sub(Duration::from_millis(1))));
        assert!(!run.paced(start + ACTION_INTERVAL));
    }
}

/// Runs a program to its end with these field values: its steps, in order.
fn steps_reading(source: &str, read: &impl crate::language::Observe) -> Result<Vec<Step>, String> {
    let program = Program::parse(source, Path::new(".")).unwrap();
    let (_, actions, code) = program.into_parts();
    let mut run = Run::new(code.expect("a structured program"), actions);
    let mut status = RunStatus {
        flow: Some(FlowStatus::default()),
        ..RunStatus::default()
    };
    let mut steps = Vec::new();
    let mut now = Duration::ZERO;
    while !run.done() {
        now += Duration::from_secs(1);
        if let Tick::Action(queued) = run.execute(read, &mut status, now)? {
            steps.push(queued.step);
        }
    }
    Ok(steps)
}

fn steps(source: &str) -> Result<Vec<Step>, String> {
    steps_reading(source, &|_| Value::Unknown)
}

#[test]
fn action_arguments_can_be_int_expressions_put_together_when_they_run() {
    use crate::ClickTarget;
    let slots = |steps: Vec<Step>| {
        steps
            .into_iter()
            .map(|step| match step {
                Step::Click(ClickTarget::Slot(slot)) => slot,
                other => panic!("{other:?}"),
            })
            .collect::<Vec<_>>()
    };
    // One gem from bag 1 cell 5 into each of bag 2's cells 1 to 3.
    let source = "for i in range(3):\n    click(\"bag\", 2, i + 1)\n";
    assert_eq!(slots(steps(source).unwrap()), [261, 262, 263]);
    let source = "first: int = 251\nclick(\"slot\", first + 4)\nclick(\"pack\", 8)\n";
    assert_eq!(slots(steps(source).unwrap()), [255, 29]);
    // A function's parameter, and a modified click.
    let source = "def take(cell: int):\n    click_with(\"ctrl\", \"bag\", 1, cell)\ntake(5)\n";
    assert!(matches!(
        &steps(source).unwrap()[..],
        [Step::ClickWith {
            target: ClickTarget::Slot(255),
            right: false,
            ..
        }]
    ));
    // Checked when it runs: a number out of range stops the run on its line.
    let error = steps("n: int = 11\nclick(\"bag\", 1, n)\n").unwrap_err();
    assert_eq!(
        error,
        "click(bag, 1, 11): a bag cell number runs from 1 to 10"
    );
    // A value the client doesn't show yet is no number.
    let error = steps("click(\"bag\", 1, player.level)\n").unwrap_err();
    assert_eq!(error, "an argument of click is unknown");
    // A composed action counts as an action: paced, and under the cap.
    let source = "for _ in range(3):\n    wait(1 + 1)\n";
    assert_eq!(steps(source).unwrap().len(), 3);
}

#[test]
fn inventory_readings_take_place_numbers_from_expressions() {
    use crate::language::Place;
    let read = |field: Field| match field {
        Field::ItemCount(Place {
            pack: 0,
            cell: Some(4),
        }) => Value::Int(20),
        Field::ItemName(Place {
            pack: 0,
            cell: Some(4),
        }) => Value::Text("Bloodstone".into()),
        Field::ItemName(_) => Value::Text("".into()),
        Field::IsBag(pack) => Value::Bool(pack < 2),
        Field::BagSize(pack) if pack < 2 => Value::Int(8),
        Field::BagOpen(_) => Value::Bool(true),
        Field::ItemCount(_) | Field::BagSize(_) | Field::CursorCount => Value::Int(0),
        _ => Value::Unknown,
    };
    // Fill each empty cell of bag 2 with one gem from bag 1 cell 5.
    let source = r#"
if is_bag(2) and bag_open(1) and bag_open(2) and cursor.count == 0:
    for i in range(bag_size(2)):
        if item_count(2, i + 1) == 0 and item_name(1, 5) == "Bloodstone":
            click_with("ctrl", "bag", 1, 5)
            click("bag", 2, i + 1)
if not is_bag(3) and item_name(3) == "" and item_count(3) == 0:
    report("pack 3 is empty")
"#;
    let steps = steps_reading(source, &read).unwrap();
    assert_eq!(steps.len(), 17);
    assert_eq!(steps.last(), Some(&Step::Report("pack 3 is empty".into())));
    // A number out of range is a run error; an unknown one reads unknown.
    let error = steps_reading("n: int = 0\nif is_bag(n):\n    pass\n", &read).unwrap_err();
    assert_eq!(error, "a pack number runs from 1 to 8");
    let source = "if not known(item_count(1, player.level)):\n    report(\"unknown\")\n";
    assert_eq!(reports(source).unwrap(), ["unknown"]);
}

#[test]
fn a_combat_loop_reads_distance_motion_and_chat_lines() {
    use crate::language::Observe;
    struct Fight;
    impl Observe for Fight {
        fn read(&self, field: Field) -> Value {
            match field {
                Field::TargetMoving => Value::Bool(true),
                Field::TargetDistance => Value::Int(30),
                Field::LastLine => Value::Text("You begin casting Root.".into()),
                _ => Value::Unknown,
            }
        }
        fn seen_text(&self, text: &str) -> Value {
            Value::Bool(text == "adhere to the ground")
        }
    }
    let source = r#"
if target.moving and target.distance < 40:
    forget_text()
    wait_text("adhere to the ground", 8000)
    keep_away(60, 3000)
if seen_text("adhere to the ground") and not seen_text("resisted"):
    report("rooted")
line: text = chat.last
if line != "":
    report("chat has a line")
"#;
    assert_eq!(
        steps_reading(source, &Fight).unwrap(),
        [
            Step::ForgetText,
            Step::WaitText("adhere to the ground".into(), Duration::from_secs(8)),
            Step::KeepAway(60.0, Duration::from_secs(3)),
            Step::Report("rooted".into()),
            Step::Report("chat has a line".into()),
        ]
    );
}

#[test]
fn the_root_and_nuke_example_ends_cleanly_when_its_target_dies_mid_loop() {
    // The documented example, from its section in examples.md.
    // A Windows checkout may give the page CRLF line ends.
    let examples = include_str!("../../../../../docs/scripts/examples.md").replace("\r\n", "\n");
    let source = examples
        .split("## Root, keep away and nuke")
        .nth(1)
        .and_then(|section| section.split("```eqscript\n").nth(1))
        .and_then(|section| section.split("```").next())
        .unwrap();
    // The loop's test reads the kind twice. The first pass sees an NPC on
    // the move with both gems lit and casts the root; on the second it is still an NPC, but
    // its motion and place are already unknown, as when it dies between
    // two lines; the third finds its corpse.
    let reads = std::cell::Cell::new(0);
    let read = |field: Field| match field {
        Field::TargetKind => {
            reads.set(reads.get() + 1);
            Value::Text(if reads.get() <= 4 { "npc" } else { "corpse" }.into())
        }
        Field::TargetMoving if reads.get() <= 2 => Value::Bool(true),
        Field::GemReady(_) => Value::Bool(reads.get() <= 2),
        Field::Casting => Value::Bool(false),
        _ => Value::Unknown,
    };
    assert_eq!(
        steps_reading(source, &read).unwrap(),
        [
            Step::Slash("/cast 1".into()),
            Step::Wait(Duration::from_millis(500)),
            Step::Wait(Duration::from_millis(250)),
        ]
    );
}

#[test]
fn the_root_and_nuke_example_gives_up_on_a_root_that_never_holds() {
    let examples = include_str!("../../../../../docs/scripts/examples.md").replace("\r\n", "\n");
    let source = examples
        .split("## Root, keep away and nuke")
        .nth(1)
        .and_then(|section| section.split("```eqscript\n").nth(1))
        .and_then(|section| section.split("```").next())
        .unwrap();
    // A target that keeps moving, out of reach, with the root always lit.
    let read = |field: Field| match field {
        Field::TargetKind => Value::Text("npc".into()),
        Field::TargetMoving | Field::GemReady(_) => Value::Bool(true),
        Field::TargetDistance => Value::Int(150),
        Field::Casting => Value::Bool(false),
        _ => Value::Unknown,
    };
    let steps = steps_reading(source, &read).unwrap();
    let casts = steps
        .iter()
        .filter(|step| **step == Step::Slash("/cast 1".into()))
        .count();
    assert_eq!(casts, 5);
    assert_eq!(
        steps.last(),
        Some(&Step::Report("the root did not hold".into()))
    );
}

#[test]
fn raid_notes_selector_uses_evaluated_arguments_for_normal_click_helpers() {
    let result = steps(
        "n: int = 2\nclick(\"raid_row\", \"notes\", n)\nright_click(\"raid_row\", \"notes\", n)\n",
    )
    .unwrap();
    let Step::Click(target) = result[0] else {
        panic!("expected the evaluated Notes click");
    };
    assert_eq!(result[1], Step::RightClick(target));
}
