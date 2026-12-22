use super::*;
use crate::profile_files::Scratch;

#[test]
fn background_sound_work_is_drained_once_without_inflating_frame_time() {
    let trace = SoundTrace::default();
    let worker = trace.clone();
    worker.record(ms(3), ms(40), Some(ms(10)));
    worker.record(ms(1), ms(5), None);
    let start = Instant::now();
    let mut frame = Frame::new(1, start);
    frame.sounds = trace.take();
    let row = frame.json(start + ms(2));
    assert_eq!(row["wall_us"], 2000);
    assert_eq!(
        row["background_sound"],
        json!({
            "reads": 2, "decode_attempts": 1, "lock_wait_us": 4000,
            "bank_read_us": 45000, "decoder_start_us": 10000
        })
    );
    assert_eq!(trace.take().reads, 0);
}

fn ms(value: u64) -> Duration {
    Duration::from_millis(value)
}

#[test]
fn a_controlled_delay_stays_with_its_stage_and_overlapping_work_is_separate() {
    let start = Instant::now();
    for (index, (stage, name)) in STAGES.iter().enumerate() {
        let mut frame = Frame::new(1, start);
        let mut at = start;
        for (other, _) in STAGES {
            let span = &mut frame.stages[other as usize];
            span.begin = Some(at);
            at += if other == *stage { ms(75) } else { ms(1) };
            span.end = Some(at);
        }
        frame.limit.begin = Some(at);
        frame.log.begin = Some(at);
        frame.limit.end = Some(at + ms(9));
        frame.log.end = Some(at + ms(4));
        let row = frame.json(start + ms(100));
        assert_eq!(row["wall_us"], 100_000);
        assert_eq!(row["stages_us"][*name], 75_000, "stage {index}");
        let others = STAGES.len() as u64 - 1;
        assert_eq!(row["outside_stages_us"], 1000 * (100 - 75 - others));
        assert_eq!(row["last_windows_us"]["frame_limit"], 9_000);
        assert_eq!(row["last_windows_us"]["frame_log"], 4_000);
        assert!(row["gpu_us"].is_null());
    }
}

#[test]
fn missing_or_overlapping_stage_bounds_do_not_invent_a_residual() {
    let now = Instant::now();
    let mut frame = Frame::new(1, now);
    for span in &mut frame.stages {
        span.begin = Some(now);
        span.end = Some(now + ms(1));
    }
    assert!(frame.json(now + ms(10))["outside_stages_us"].is_null());
    frame.stages[Stage::Receive as usize].end = None;
    let row = frame.json(now + ms(10));
    assert!(row["stages_us"]["receive"].is_null());
    assert!(row["outside_stages_us"].is_null());
    assert!(row["last_windows_us"]["frame_log"].is_null());
}

#[test]
fn threshold_and_manual_saves_keep_only_recent_complete_frames_and_never_replace_files() {
    let root = Scratch::new();
    let mut history = History::new(Some(ms(50)));
    let mut now = Instant::now();
    for i in 1..=CAPACITY + 1 {
        let frame = Frame::new(i as u64, now);
        now += ms(10);
        assert!(history.push(frame, now, false).is_none());
    }
    let frame = Frame::new(CAPACITY as u64 + 2, now);
    now += ms(50);
    let snapshot = history.push(frame, now, false).unwrap();
    let file = root.0.join("trace.json");
    snapshot.write(&file).unwrap();
    let bytes = std::fs::read(&file).unwrap();
    let record: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(record["trigger"], "threshold");
    assert_eq!(record["frames"].as_array().unwrap().len(), CAPACITY);
    assert_eq!(record["frames"][0]["frame"], 3);
    assert_eq!(record["frames"][CAPACITY - 1]["wall_us"], 50_000);
    assert_eq!(record["summary"]["max_ms"], 50.0);
    let next = CAPACITY as u64 + 3;
    assert!(
        history
            .push(Frame::new(next, now), now + ms(100), false)
            .is_none()
    );
    now += ms(100);
    let manual = history
        .push(Frame::new(next + 1, now), now + ms(1), true)
        .unwrap();
    assert!(manual.write(&file).is_err());
    assert_eq!(std::fs::read(&file).unwrap(), bytes);
    assert_eq!(manual.json()["trigger"], "manual");
}

#[test]
fn manual_only_and_sustained_hitches_have_separate_bounded_budgets() {
    let mut history = History::new(None);
    let mut now = Instant::now();
    assert!(
        history
            .push(Frame::new(1, now), now + ms(200), false)
            .is_none()
    );
    now += ms(200);
    let mut history = History::new(Some(ms(50)));
    for i in 0..=MAX_AUTO {
        let result = history.push(Frame::new(i, now), now + ms(50), false);
        assert_eq!(result.is_some(), i < MAX_AUTO);
        now += COOLDOWN + ms(50);
    }
    for i in 0..=MAX_MANUAL {
        let result = history.push(Frame::new(i, now), now + ms(1), true);
        assert_eq!(result.is_some(), i < MAX_MANUAL);
        now += ms(1);
    }
}

#[test]
fn a_numbered_manual_request_writes_off_frame_and_leaves_the_marker_intact() {
    let root = Scratch::new();
    let marker = root.0.join("save-1.flag");
    std::fs::write(&marker, "not for collection").unwrap();
    let mut output = Output {
        root: root.0.clone(),
        check: None,
        last_poll: None,
    };
    let now = Instant::now();
    assert!(!output.requested(now, 0));
    let found = block_on(output.check.take().unwrap());
    assert!(found);
    let mut history = History::new(None);
    let snapshot = history
        .push(Frame::new(1, now), now + ms(1), found)
        .unwrap();
    block_on(output.save(snapshot));
    assert!(!output.requested(now + ms(300), history.manual));
    assert!(!block_on(output.check.take().unwrap()));
    assert_eq!(
        std::fs::read_to_string(marker).unwrap(),
        "not for collection"
    );
    let files: Vec<_> = std::fs::read_dir(&root.0)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|file| file.extension().is_some_and(|ext| ext == "json"))
        .collect();
    assert_eq!(files.len(), 1);
    let text = std::fs::read_to_string(&files[0]).unwrap();
    let json: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(json["trigger"], "manual");
    assert!(!text.contains("not for collection"));
}
