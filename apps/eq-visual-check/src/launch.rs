//! Launching the client once per scene to draw and save its picture.
use crate::scenes::SceneFile;
use anyhow::{Context, Result, bail};
use serde::Serialize;
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

/// Where and how to capture.
pub struct Capture<'a> {
    /// The built client program.
    pub client: &'a Path,
    /// The installation the client draws from.
    pub eq_dir: &'a Path,
    /// A settings folder copied fresh for every scene, so no scene sees what
    /// another one changed; an empty folder when unset.
    pub settings_profile: Option<&'a Path>,
    /// The run folder; pictures go in `r<N>` beneath it.
    pub out: &'a Path,
    /// Times to capture every scene, for measuring run-to-run noise.
    pub repeat: u32,
}

/// How one capture went.
#[derive(Debug, Serialize)]
pub struct Captured {
    /// Scene name.
    pub scene: String,
    /// Which repeat, from 1.
    pub repeat: u32,
    /// Seconds from launch to exit.
    pub seconds: f64,
    /// Whether a picture was saved.
    pub saved: bool,
    /// The client's exit code, or why there is none.
    pub exit: String,
}

fn copy_folder(from: &Path, to: &Path) -> Result<()> {
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_folder(&entry.path(), &target)?;
        } else {
            fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}

/// Waits for `child` up to `limit`, stopping it past that.
fn wait(child: &mut std::process::Child, limit: Duration) -> Result<String> {
    let started = Instant::now();
    loop {
        if let Some(status) = child.try_wait()? {
            return Ok(status.code().map_or_else(
                || "ended without a code".to_owned(),
                |code| code.to_string(),
            ));
        }
        if started.elapsed() > limit {
            child.kill().ok();
            child.wait().ok();
            return Ok(format!("stopped after {} s", limit.as_secs()));
        }
        thread::sleep(Duration::from_millis(200));
    }
}

/// Captures the selected scenes, `repeat` times each, and writes
/// `captures.json` in the run folder.
pub fn run(scenes: &SceneFile, only: &[String], capture: &Capture) -> Result<Vec<Captured>> {
    if !capture.client.is_file() {
        bail!("no client program at {}", capture.client.display());
    }
    let mut results = Vec::new();
    for repeat in 1..=capture.repeat {
        let pictures = capture.out.join(format!("r{repeat}"));
        fs::create_dir_all(&pictures)?;
        for scene in scenes.selected(only) {
            let settings = capture
                .out
                .join("settings")
                .join(format!("r{repeat}"))
                .join(&scene.name);
            if settings.exists() {
                fs::remove_dir_all(&settings)?;
            }
            match capture.settings_profile {
                Some(profile) => copy_folder(profile, &settings)
                    .with_context(|| format!("copying settings profile {}", profile.display()))?,
                None => fs::create_dir_all(&settings)?,
            }
            let picture: PathBuf = pictures.join(format!("{}.png", scene.name));
            if picture.exists() {
                fs::remove_file(&picture)?;
            }
            let started = Instant::now();
            let mut child = Command::new(capture.client)
                .arg("--eq-dir")
                .arg(capture.eq_dir)
                .arg("--settings-dir")
                .arg(&settings)
                .arg("--screenshot")
                .arg(&picture)
                .args(scenes.arguments(scene))
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .with_context(|| format!("starting {}", capture.client.display()))?;
            let exit = wait(
                &mut child,
                Duration::from_secs(scenes.defaults.timeout_seconds),
            )?;
            let result = Captured {
                scene: scene.name.clone(),
                repeat,
                seconds: started.elapsed().as_secs_f64(),
                saved: picture.is_file(),
                exit,
            };
            println!(
                "r{repeat} {:<28} {:>6.1} s  exit {:<12} {}",
                result.scene,
                result.seconds,
                result.exit,
                if result.saved { "saved" } else { "NO PICTURE" }
            );
            results.push(result);
        }
    }
    fs::write(
        capture.out.join("captures.json"),
        serde_json::to_string_pretty(&results)?,
    )?;
    Ok(results)
}
