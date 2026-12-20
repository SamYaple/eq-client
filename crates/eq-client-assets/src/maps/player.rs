//! Only the player's own toolbar layers can be saved in pack mode.
use super::{ZoneMap, latin1, latin1_bytes};
use crate::pack_paths as packs;
use std::{
    fs,
    io::{self, Write as _},
    path::Path,
};

fn existing(path: &Path) -> io::Result<bool> {
    match packs::metadata(path) {
        Ok(info) if info.is_file() => Ok(true),
        Ok(_) => Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "expected an ordinary player map",
        )),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e),
    }
}

pub(super) fn load(map: &mut ZoneMap, maps: &Path, zone: &str) -> io::Result<()> {
    let folder = maps.join("player");
    match packs::directory(&folder) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        other => other?,
    }
    for layer in 1..=3 {
        let file = folder.join(format!("{zone}_{layer}.txt"));
        if existing(&file)? {
            map.read(&latin1(&fs::read(file)?), layer);
        }
    }
    Ok(())
}

pub(super) fn save(map: &ZoneMap, maps: &Path, zone: &str) -> io::Result<()> {
    packs::directory(maps)?;
    let folder = maps.join("player");
    match fs::create_dir(&folder) {
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
        other => other?,
    }
    packs::directory(&folder)?;
    for layer in 1..=3 {
        let file = folder.join(format!("{zone}_{layer}.txt"));
        let text = map.layer_text(layer);
        if !existing(&file)? && text.is_empty() {
            continue;
        }
        // Replace the entry rather than writing through a possible hard link.
        let temp = file.with_extension(format!("{}.tmp", std::process::id()));
        let mut staged = fs::File::create_new(&temp)?;
        let result = staged
            .write_all(&latin1_bytes(&text))
            .and_then(|()| staged.sync_all());
        drop(staged);
        if let Err(error) = result.and_then(|()| fs::rename(&temp, &file)) {
            let _ = fs::remove_file(&temp);
            return Err(error);
        }
    }
    Ok(())
}
