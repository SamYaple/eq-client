//! Offline screenshot regression checks for the client's looks.
//!
//! `capture` launches the built client once per scene in its offline
//! screenshot mode, `compare` checks a set of pictures against approved
//! baselines and draws where they differ, and `approve` makes chosen pictures
//! the new baselines once a person has approved them. Pictures show the
//! installation's art, so they and the baselines stay outside the
//! repository. See `docs/visual-checks.md`.
mod capture;
mod compare;
mod review;
mod scenes;

use anyhow::{Context, Result, bail};
use clap::{Parser, Subcommand};
use image::RgbImage;
use scenes::SceneFile;
use serde::Serialize;
use std::{
    fmt::Write as _,
    fs,
    io::Write as _,
    path::{Path, PathBuf},
    process::ExitCode,
};

#[derive(Parser)]
#[command(about, version)]
struct Arguments {
    /// The scene list.
    #[arg(long, default_value = "visual-checks/scenes.json")]
    scenes: PathBuf,
    /// Only scenes whose names start with one of these.
    #[arg(long, value_delimiter = ',')]
    only: Vec<String>,
    #[command(subcommand)]
    command: Action,
}

#[derive(Subcommand)]
enum Action {
    /// Draw every scene with the client and save its picture.
    Capture {
        /// The built client program.
        #[arg(long)]
        client: PathBuf,
        /// The installation to draw from.
        #[arg(long)]
        eq_dir: PathBuf,
        /// A settings folder copied fresh for every scene.
        #[arg(long)]
        settings_profile: Option<PathBuf>,
        /// The run folder.
        #[arg(long)]
        out: PathBuf,
        /// Capture every scene this many times, to measure noise.
        #[arg(long, default_value_t = 1)]
        repeat: u32,
    },
    /// Compare pictures with the approved ones; exits 1 when any differ.
    Compare {
        /// The approved pictures (or an earlier repeat, to measure noise).
        #[arg(long)]
        expected: PathBuf,
        /// The new pictures.
        #[arg(long)]
        actual: PathBuf,
        /// Where the diff pictures and report go.
        #[arg(long)]
        out: PathBuf,
    },
    /// Make the named scenes' new pictures the baselines. Only after a
    /// person has approved each one.
    Approve {
        /// The new pictures.
        #[arg(long)]
        actual: PathBuf,
        /// The approved pictures.
        #[arg(long)]
        baselines: PathBuf,
        /// Scenes to approve, by exact name.
        #[arg(long, value_delimiter = ',', required = true)]
        scene: Vec<String>,
        /// Who approved them and where, for the record.
        #[arg(long)]
        approved_by: String,
        /// The client commit the pictures came from.
        #[arg(long)]
        commit: String,
    },
}

/// One scene's outcome, as the report and the review page show it.
#[derive(Serialize)]
pub(crate) struct SceneReport<'a> {
    pub(crate) scene: &'a str,
    pub(crate) guards: &'a str,
    pub(crate) status: &'static str,
    #[serde(flatten)]
    pub(crate) comparison: Option<compare::Comparison>,
    pub(crate) note: Option<String>,
}

fn load(path: &Path) -> Result<RgbImage> {
    Ok(image::open(path)
        .with_context(|| format!("reading {}", path.display()))?
        .to_rgb8())
}

fn compare_all(
    scenes: &SceneFile,
    only: &[String],
    expected: &Path,
    actual: &Path,
    out: &Path,
) -> Result<bool> {
    fs::create_dir_all(out)?;
    let mut reports = Vec::new();
    let mut summary = String::from(
        "| Scene | Result | Changed | Worst tile | Brightness | Note |\n| --- | --- | --- | --- | --- | --- |\n",
    );
    let mut all_passed = true;
    for scene in scenes.selected(only) {
        let file = format!("{}.png", scene.name);
        let (before, after) = (expected.join(&file), actual.join(&file));
        for (picture, folder) in [(&before, "baseline"), (&after, "new")] {
            if picture.is_file() {
                fs::create_dir_all(out.join(folder))?;
                fs::copy(picture, out.join(folder).join(&file))?;
            }
        }
        let report = if !after.is_file() {
            SceneReport {
                scene: &scene.name,
                guards: &scene.guards,
                status: "missing",
                comparison: None,
                note: Some("no new picture".to_owned()),
            }
        } else if !before.is_file() {
            SceneReport {
                scene: &scene.name,
                guards: &scene.guards,
                status: "new",
                comparison: None,
                note: Some("no approved picture yet".to_owned()),
            }
        } else {
            let (expected_picture, actual_picture) = (load(&before)?, load(&after)?);
            let tolerance = scenes.tolerance(scene);
            let comparison =
                compare::compare(&expected_picture, &actual_picture, &scene.masks, tolerance);
            if !comparison.passed() {
                compare::diff_picture(
                    &expected_picture,
                    &actual_picture,
                    &scene.masks,
                    tolerance,
                    &comparison,
                )
                .save(out.join(format!("{}-diff.png", scene.name)))?;
            }
            SceneReport {
                scene: &scene.name,
                guards: &scene.guards,
                status: if comparison.passed() { "pass" } else { "fail" },
                note: (!comparison.passed()).then(|| comparison.failures.join("; ")),
                comparison: Some(comparison),
            }
        };
        all_passed &= report.status == "pass";
        let numbers = report.comparison.as_ref().map_or_else(
            || "| |".to_owned(),
            |comparison| {
                format!(
                    "{:.3}% | {:.1}% | {:+.1}",
                    comparison.changed_fraction * 100.0,
                    comparison.worst_tile_fraction * 100.0,
                    comparison.mean_luma_shift
                )
            },
        );
        writeln!(
            summary,
            "| {} | {} | {numbers} | {} |",
            report.scene,
            report.status,
            report.note.as_deref().unwrap_or("")
        )?;
        reports.push(report);
    }
    fs::write(
        out.join("report.json"),
        serde_json::to_string_pretty(&reports)?,
    )?;
    fs::write(out.join("summary.md"), &summary)?;
    fs::write(out.join("review.html"), review::page(&reports))?;
    print!("{summary}");
    Ok(all_passed)
}

fn approve(
    actual: &Path,
    baselines: &Path,
    names: &[String],
    approved_by: &str,
    commit: &str,
) -> Result<()> {
    if approved_by.trim().is_empty() {
        bail!("say who approved the pictures");
    }
    fs::create_dir_all(baselines)?;
    let log = baselines.join("APPROVALS.tsv");
    let new_log = !log.exists();
    let mut record = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&log)?;
    if new_log {
        writeln!(record, "approved_at\tscene\tcommit\tapproved_by")?;
    }
    let now = jiff::Timestamp::now();
    for name in names {
        let picture = actual.join(format!("{name}.png"));
        if !picture.is_file() {
            bail!("no new picture for {name} at {}", picture.display());
        }
        fs::copy(&picture, baselines.join(format!("{name}.png")))?;
        writeln!(record, "{now}\t{name}\t{commit}\t{approved_by}")?;
        println!("approved {name}");
    }
    Ok(())
}

fn main() -> Result<ExitCode> {
    let arguments = Arguments::parse();
    let scenes = SceneFile::load(&arguments.scenes)?;
    match arguments.command {
        Action::Capture {
            client,
            eq_dir,
            settings_profile,
            out,
            repeat,
        } => {
            let results = capture::run(
                &scenes,
                &arguments.only,
                &capture::Capture {
                    client: &client,
                    eq_dir: &eq_dir,
                    settings_profile: settings_profile.as_deref(),
                    out: &out,
                    repeat: repeat.max(1),
                },
            )?;
            Ok(if results.iter().all(|result| result.saved) {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            })
        }
        Action::Compare {
            expected,
            actual,
            out,
        } => Ok(
            if compare_all(&scenes, &arguments.only, &expected, &actual, &out)? {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            },
        ),
        Action::Approve {
            actual,
            baselines,
            scene,
            approved_by,
            commit,
        } => {
            for name in &scene {
                if !scenes.scenes.iter().any(|known| &known.name == name) {
                    bail!("{name} is not in the scene list");
                }
            }
            approve(&actual, &baselines, &scene, &approved_by, &commit)?;
            Ok(ExitCode::SUCCESS)
        }
    }
}
