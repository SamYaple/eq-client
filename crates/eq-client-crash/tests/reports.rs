//! Reports written end to end into a folder of their own. One test, since
//! where reports go is set once a process.
use std::{fs, path::Path};

fn reports_ending(folder: &Path, kind: &str) -> Vec<std::path::PathBuf> {
    fs::read_dir(folder)
        .unwrap()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.to_string_lossy().ends_with(kind))
        .collect()
}

#[test]
fn panics_and_unended_runs_write_reports() {
    let settings = std::env::temp_dir().join(format!("eq-crash-reports-{}", std::process::id()));
    let _ = fs::remove_dir_all(&settings);
    eq_client_crash::configure(&settings, "0.1.0 test build", None);
    let reports = settings.join(eq_client_crash::FOLDER);

    // A panic, twice from the same place: one report.
    std::panic::set_hook(Box::new(eq_client_crash::report_panic));
    for _ in 0..2 {
        let _ = std::thread::Builder::new()
            .name("doomed".to_owned())
            .spawn(|| panic!("a test panic"))
            .unwrap()
            .join();
    }
    let _ = std::panic::take_hook();
    let panics = reports_ending(&reports, "-panic");
    assert_eq!(panics.len(), 1, "{panics:?}");
    let report = fs::read_to_string(panics[0].join("report.md")).unwrap();
    assert!(
        report.starts_with("# Client panic: a test panic (reports.rs:"),
        "{report}"
    );
    assert!(report.contains("- Build: 0.1.0 test build\n"));
    assert!(report.contains("- Thread: doomed\n"));
    assert!(report.contains("## Backtrace"));
    assert!(panics[0].join("recent-log.txt").exists());
    let command = fs::read_to_string(panics[0].join("bead-command.txt")).unwrap();
    assert!(command.starts_with("bd create --title \"Client panic: a test panic"));

    // A run that left its file and whose process is gone.
    let log = settings.join("eq-client.log");
    fs::write(&log, "first line\nlast words before the crash\n").unwrap();
    let runs = reports.join(".runs");
    fs::create_dir_all(&runs).unwrap();
    fs::write(
        runs.join("run-4000000000.txt"),
        format!(
            "pid=4000000000\nstart=1\nbuild=0.0.9 older\nbegan=2026-12-18 15:00:00 UTC\nlog={}\n",
            log.display()
        ),
    )
    .unwrap();
    // This process's own run is never reported as ended.
    let run = eq_client_crash::Run::begin().unwrap();
    let written = eq_client_crash::report_unclean_ends();
    assert_eq!(written.len(), 1, "{written:?}");
    let report = fs::read_to_string(written[0].join("report.md")).unwrap();
    assert!(
        report.starts_with("# Client ended without a word (run began 2026-12-18 15:00:00 UTC)")
    );
    assert!(report.contains("- Build of that run: 0.0.9 older\n"));
    assert!(!report.contains("- Build: 0.1.0"));
    let tail = fs::read_to_string(written[0].join("recent-log.txt")).unwrap();
    assert!(tail.ends_with("last words before the crash\n"));
    assert!(!runs.join("run-4000000000.txt").exists());
    assert!(
        runs.join(format!("run-{}.txt", std::process::id()))
            .exists()
    );
    run.end();
    assert!(
        !runs
            .join(format!("run-{}.txt", std::process::id()))
            .exists()
    );

    fs::remove_dir_all(settings).unwrap();
}
