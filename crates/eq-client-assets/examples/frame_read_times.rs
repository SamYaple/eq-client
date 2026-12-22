//! Times the map and skin files the client reads on its frame thread, from a
//! local installation, without a window.
//!
//! ```text
//! cargo run --release -p eq-client-assets --example frame_read_times -- \
//!     <installation> <repeats> map:<zone>[:<pack>,<pack>...] skin:<name> ...
//! ```
//!
//! The output is one JSON line for each request and pass, in milliseconds. A
//! map is read whole in one frame. A skin's library is read in the frame that
//! first needs it, and each window and picture in the frame that first draws
//! it, so those are given as their slowest and their sum.
use eq_client_assets::{maps::ZoneMap, sidl::Library, ui::texture};
use std::{
    error::Error,
    path::{Path, PathBuf},
    time::Instant,
};

/// Runs `work`, giving its result and how many milliseconds it took.
fn timed<T>(work: impl FnOnce() -> T) -> (T, f64) {
    let started = Instant::now();
    let result = work();
    (result, started.elapsed().as_secs_f64() * 1000.0)
}

/// Reads each file with `read`; the count, the slowest and the sum as JSON
/// fields named after `what`.
fn each(what: &str, files: &[String], mut read: impl FnMut(&str)) -> String {
    let mut slowest = ("", 0.0);
    let mut sum = 0.0;
    for file in files {
        let ((), ms) = timed(|| read(file));
        sum += ms;
        if ms > slowest.1 {
            slowest = (file, ms);
        }
    }
    format!(
        r#""{what}s":{},"{what}s_ms":{sum:.3},"slowest_{what}":{:?},"slowest_{what}_ms":{:.3}"#,
        files.len(),
        slowest.0,
        slowest.1
    )
}

fn skin(directory: &Path, name: &str) -> Result<String, Box<dyn Error>> {
    let mut files = Vec::new();
    for entry in std::fs::read_dir(directory.join("uifiles").join(name))? {
        files.push(entry?.file_name().to_string_lossy().into_owned());
    }
    files.sort();
    let with = |kinds: &[&str]| -> Vec<String> {
        files
            .iter()
            .filter(|file| {
                Path::new(file)
                    .extension()
                    .is_some_and(|kind| kinds.iter().any(|want| kind.eq_ignore_ascii_case(want)))
            })
            .cloned()
            .collect()
    };
    let (library, library_ms) = timed(|| Library::read(directory, name));
    let library = library?;
    let windows = each("window", &with(&["xml"]), |file| {
        // A file whose window is named otherwise is still read and parsed.
        let window = file
            .trim_start_matches("EQUI_")
            .trim_end_matches(".xml")
            .to_owned();
        let _ = library.window(directory, name, file, &window);
    });
    let pictures = each("picture", &with(&["tga", "dds", "bmp"]), |file| {
        let _ = texture(directory, name, file);
    });
    Ok(format!(
        r#""skin":{name:?},"library_ms":{library_ms:.3},{windows},{pictures}"#
    ))
}

fn map(directory: &Path, request: &str) -> Result<String, Box<dyn Error>> {
    let (zone, packs) = request.split_once(':').unwrap_or((request, ""));
    let packs: Vec<_> = packs
        .split(',')
        .filter(|pack| !pack.is_empty())
        .map(str::to_owned)
        .collect();
    let (map, ms) = timed(|| ZoneMap::load_with_packs(directory, zone, &packs));
    let found = map?.is_some();
    Ok(format!(
        r#""map":{zone:?},"packs":{},"found":{found},"read_ms":{ms:.3}"#,
        packs.len()
    ))
}

fn main() -> Result<(), Box<dyn Error>> {
    let mut args = std::env::args().skip(1);
    let usage = "supply an EQ install directory, a number of repeats, and maps or skins";
    let directory = PathBuf::from(args.next().ok_or(usage)?);
    let repeats: usize = args.next().ok_or(usage)?.parse()?;
    let requests: Vec<_> = args.collect();
    if requests.is_empty() {
        return Err(usage.into());
    }
    for pass in 1..=repeats {
        for request in &requests {
            let row = match request.split_once(':') {
                Some(("map", zone)) => map(&directory, zone)?,
                Some(("skin", name)) => skin(&directory, name)?,
                _ => return Err(usage.into()),
            };
            println!(r#"{{"pass":{pass},{row}}}"#);
        }
    }
    Ok(())
}
