//! Derived, private cache files. Unexpected data and I/O failures are misses.
//! File names come only from source digests, never from member names.
use super::{BC_TEXTURES, BlockFormat, Ordering, Texture, Textures};
use bevy::prelude::{info, warn};
use std::{
    fs::{self, File},
    io::{self, BufReader, BufWriter, Read, Write},
    path::{Path, PathBuf},
    time::SystemTime,
};

const ENTRY: u64 = 1024 * 1024 * 1024;
const TOTAL: u64 = 4 * ENTRY;
const KEEP_FREE: u64 = 1024 * 1024 * 1024;
const MAX_IMAGES: usize = 16_384;
const MAX_NAME: usize = 1024;

pub(super) struct Cache {
    folder: PathBuf,
    pub(super) key: [u8; 32],
}

impl Cache {
    pub(super) fn new(install: &Path, root: &Path, key: [u8; 32]) -> Option<Self> {
        let folder = cache_folder(root).and_then(|folder| {
            check_directory(&folder)?;
            if folder.starts_with(install.canonicalize()?) {
                return Err(io::Error::other("cache inside the game installation"));
            }
            Ok(folder)
        });
        let folder = folder
            .inspect_err(|e| warn!("Zone texture cache unavailable: {e}"))
            .ok()?;
        Some(Self { folder, key })
    }

    fn path(&self) -> PathBuf {
        self.folder
            .join(format!("{}.mips", blake3::Hash::from(self.key)))
    }

    pub(super) fn read(&self) -> Option<Textures> {
        self.open_entry()
            .and_then(|file| self.decode(file))
            .inspect_err(|e| info!("Zone texture cache miss: {e}"))
            .ok()
    }

    fn open_entry(&self) -> io::Result<File> {
        check_directory(&self.folder)?;
        let path = self.path();
        if !regular_file(&path)? {
            return Err(io::Error::new(io::ErrorKind::NotFound, "no saved entry"));
        }
        // Windows needs write access to update the timestamp. A read-only
        // entry can still be used if updating its recency is not possible.
        File::options()
            .read(true)
            .write(true)
            .open(&path)
            .or_else(|_| File::open(path))
    }

    fn decode(&self, file: File) -> io::Result<Textures> {
        let size = file.metadata()?.len();
        if !(40..=ENTRY).contains(&size) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "invalid texture entry size",
            ));
        }
        let mut reader = Reader {
            file: BufReader::new(file),
            remaining: size - 32,
            hash: hasher(&self.key),
        };
        let table = reader.table().ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                "invalid or incomplete image data",
            )
        })?;
        // Touch only the verified file handle, never a concurrent replacement.
        if let Err(e) = reader.file.get_ref().set_modified(SystemTime::now()) {
            warn!("Could not update zone texture cache last use: {e}");
        }
        Ok(table)
    }

    pub(super) fn save(&self, table: &Textures) {
        let Some(size) = encoded_size(table) else {
            info!("Zone texture cache save skipped: empty table or entry limits exceeded");
            return;
        };
        if let Err(e) = self.publish(table, size, |folder| fs2::available_space(folder)) {
            warn!("Zone texture cache save skipped: {e}");
        }
    }

    fn publish(
        &self,
        table: &Textures,
        size: u64,
        space: impl FnOnce(&Path) -> io::Result<u64>,
    ) -> io::Result<()> {
        if !check_directory(&self.folder)? {
            fs::create_dir(&self.folder)?;
        }
        let _lock = writer(&self.folder)?;
        let partial = self.folder.join("images.partial");
        if regular_file(&partial)? {
            fs::remove_file(&partial)?;
        }
        let destination = self.path();
        regular_file(&destination)?;
        // Reserve space for the whole staged file before evicting anything.
        // Neither old entries nor the file being replaced count as free yet.
        let free = space(&self.folder)
            .map_err(|e| io::Error::other(format!("free space unknown: {e}")))?;
        if free < KEEP_FREE + size {
            return Err(io::Error::other("saving would leave less than 1 GiB free"));
        }
        make_room(&self.folder, TOTAL - size)?;
        let mut file = BufWriter::new(File::create_new(&partial)?);
        let result = write_table(&mut file, table, &self.key).and_then(|()| file.flush());
        drop(file);
        if let Err(e) = result.and_then(|()| fs::rename(&partial, destination)) {
            let _ = fs::remove_file(partial);
            return Err(e);
        }
        Ok(())
    }
}

fn encoded_size(table: &Textures) -> Option<u64> {
    if table.images.is_empty() || table.images.len() > MAX_IMAGES {
        return None;
    }
    // Two u32 fields and a digest, then name length, dimensions, format
    // and mask flag in addition to each image's name and pixels.
    let mut size = 40u64;
    for t in table.images.iter() {
        if t.name.len() > MAX_NAME {
            return None;
        }
        let payload = t
            .name
            .len()
            .checked_add(t.opaque.len())?
            .checked_add(t.masked.as_ref().map_or(0, Vec::len))?;
        size = (size + 14).checked_add(u64::try_from(payload).ok()?)?;
        if size > ENTRY {
            return None;
        }
    }
    Some(size)
}

fn linked(info: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt as _;
        if info.file_attributes() & 0x400 != 0 {
            return true;
        }
    }
    info.is_symlink()
}

fn check_directory(path: &Path) -> io::Result<bool> {
    match path.symlink_metadata() {
        Ok(meta) if meta.is_dir() && !linked(&meta) => Ok(true),
        Ok(_) => Err(io::Error::other("cache path is not a regular directory")),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e),
    }
}

fn regular_file(path: &Path) -> io::Result<bool> {
    match path.symlink_metadata() {
        Ok(meta) if meta.is_file() && !linked(&meta) => Ok(true),
        Ok(_) => Err(io::Error::other("cache path is not a regular file")),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e),
    }
}

fn cache_folder(root: &Path) -> io::Result<PathBuf> {
    if !root.is_absolute() || !check_directory(root)? {
        return Err(io::Error::other("expected an existing absolute cache root"));
    }
    Ok(root.canonicalize()?.join("zone-textures"))
}

fn writer(folder: &Path) -> io::Result<File> {
    check_directory(folder)?;
    let path = folder.join("writer.lock");
    regular_file(&path)?;
    let lock = File::options()
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)?;
    lock.try_lock()?;
    Ok(lock)
}

/// Bytes occupied by saved textures and any interrupted save.
/// No files or directories are created by this query.
///
/// # Errors
/// Returns an error if the root is unsafe or inaccessible, the cache is
/// busy, or the entries cannot be inspected.
pub fn usage(root: &Path) -> io::Result<u64> {
    let folder = cache_folder(root)?;
    if !check_directory(&folder)? {
        return Ok(0);
    }
    let path = folder.join("writer.lock");
    let lock = if regular_file(&path)? {
        let lock = File::open(&path)?;
        lock.try_lock_shared()?;
        Some(lock)
    } else {
        None
    };
    let (_, total) = entries(&folder)?;
    if lock.is_none() && regular_file(&path)? {
        return Err(io::Error::new(
            io::ErrorKind::WouldBlock,
            "cache writer started during inventory",
        ));
    }
    Ok(total)
}

/// Remove saved zone textures under the local cache root, leaving unrelated
/// files, links, directories and writer state alone.
///
/// # Errors
/// Returns an error if the cache is busy, unsafe or inaccessible, or any
/// entry could not be removed. The other entries are still tried.
pub fn clear(root: &Path) -> io::Result<()> {
    let folder = cache_folder(root)?;
    if !check_directory(&folder)? {
        return Ok(());
    }
    let _lock = writer(&folder)?;
    let mut failure = None;
    for entry in entries(&folder)?.0 {
        if let Err(error) = fs::remove_file(entry.path) {
            failure = Some(error);
        }
    }
    failure.map_or(Ok(()), Err)
}

struct Entry {
    path: PathBuf,
    modified: SystemTime,
    bytes: u64,
}

fn entries(folder: &Path) -> io::Result<(Vec<Entry>, u64)> {
    check_directory(folder)?;
    let mut files = vec![];
    let mut total = 0u64;
    for file in fs::read_dir(folder)? {
        let item = file?;
        let name = item.file_name();
        // A save interrupted by process exit still occupies space. The writer
        // lock excludes live saves while we measure or clear this directory.
        if name != "images.partial"
            && !name
                .to_str()
                .and_then(|s| s.strip_suffix(".mips"))
                .is_some_and(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
        {
            continue;
        }
        let meta = item.metadata()?;
        if !meta.is_file() || linked(&meta) {
            continue;
        }
        total = total
            .checked_add(meta.len())
            .ok_or_else(|| io::Error::other("cache size overflow"))?;
        files.push(Entry {
            path: item.path(),
            modified: meta.modified()?,
            bytes: meta.len(),
        });
    }
    Ok((files, total))
}

pub(super) fn make_room(folder: &Path, limit: u64) -> io::Result<()> {
    evict(folder, limit, |path| fs::remove_file(path))
}

fn evict(
    folder: &Path,
    limit: u64,
    mut remove: impl FnMut(&Path) -> io::Result<()>,
) -> io::Result<()> {
    let (mut files, mut total) = entries(folder)?;
    files.sort_unstable_by_key(|entry| entry.modified);
    for entry in files {
        if total <= limit {
            break;
        }
        match remove(&entry.path) {
            Ok(()) => total -= entry.bytes,
            Err(e) => warn!("Could not evict zone texture cache entry: {e}"),
        }
    }
    if total > limit {
        return Err(io::Error::other(
            "cannot make room within the zone texture cache limit",
        ));
    }
    Ok(())
}

fn hasher(key: &[u8; 32]) -> blake3::Hasher {
    let mut h = blake3::Hasher::new();
    h.update(key);
    h
}

fn write_table(file: &mut impl Write, table: &Textures, key: &[u8; 32]) -> io::Result<()> {
    let mut hash = hasher(key);
    let mut put = |bytes: &[u8]| {
        hash.update(bytes);
        file.write_all(bytes)
    };
    let number = |n: usize| u32::try_from(n).unwrap_or(u32::MAX).to_le_bytes();
    put(&number(table.images.len()))?;
    put(&number(table.objects_start))?;
    for t in table.images.iter() {
        put(&number(t.name.len()))?;
        put(t.name.as_bytes())?;
        put(&t.width.to_le_bytes())?;
        put(&t.height.to_le_bytes())?;
        let format = match t.blocks {
            None => 0,
            Some(BlockFormat::Bc1) => 1,
            Some(BlockFormat::Bc2) => 2,
            Some(BlockFormat::Bc3) => 3,
        };
        put(&[format, u8::from(t.masked.is_some())])?;
        put(&t.opaque)?;
        if let Some(bytes) = &t.masked {
            put(bytes)?;
        }
    }
    file.write_all(hash.finalize().as_bytes())
}

struct Reader {
    file: BufReader<File>,
    remaining: u64,
    hash: blake3::Hasher,
}

impl Reader {
    fn table(&mut self) -> Option<Textures> {
        let count = self.number()?;
        let objects_start = self.number()?;
        if count == 0 || count > MAX_IMAGES || objects_start > count {
            return None;
        }
        let mut images = Vec::with_capacity(count);
        for _ in 0..count {
            images.push(self.image()?);
        }
        let mut digest = [0; 32];
        self.file.read_exact(&mut digest).ok()?;
        if self.remaining != 0 || digest != *self.hash.finalize().as_bytes() {
            return None;
        }
        Some(Textures {
            objects_start,
            images: images.into(),
        })
    }

    fn get(&mut self, bytes: &mut [u8]) -> Option<()> {
        self.remaining = self.remaining.checked_sub(bytes.len().try_into().ok()?)?;
        self.file.read_exact(bytes).ok()?;
        self.hash.update(bytes);
        Some(())
    }

    fn number(&mut self) -> Option<usize> {
        let mut n = [0; 4];
        self.get(&mut n)?;
        u32::from_le_bytes(n).try_into().ok()
    }

    fn bytes(&mut self, n: usize) -> Option<Vec<u8>> {
        if u64::try_from(n).ok()? > self.remaining {
            return None;
        }
        let mut result = Vec::new();
        result.try_reserve_exact(n).ok()?;
        result.resize(n, 0);
        self.get(&mut result)?;
        Some(result)
    }

    fn image(&mut self) -> Option<Texture> {
        let len = self.number()?;
        if len > MAX_NAME {
            return None;
        }
        let name = String::from_utf8(self.bytes(len)?).ok()?;
        let width = self.number()?;
        let height = self.number()?;
        if !(1..=8192).contains(&width) || !(1..=8192).contains(&height) {
            return None;
        }
        let mut flags = [0; 2];
        self.get(&mut flags)?;
        if flags[0] != 0
            && (!BC_TEXTURES.load(Ordering::Relaxed)
                || !width.is_multiple_of(4)
                || !height.is_multiple_of(4))
        {
            return None;
        }
        let blocks = match flags[0] {
            0 => None,
            1 => Some(BlockFormat::Bc1),
            2 => Some(BlockFormat::Bc2),
            3 => Some(BlockFormat::Bc3),
            _ => return None,
        };
        let opaque = self.bytes(chain(width, height, blocks))?;
        let masked = match flags[1] {
            0 => None,
            1 => Some(self.bytes(chain(width, height, None))?),
            _ => return None,
        };
        Some(Texture {
            name,
            width: width.try_into().ok()?,
            height: height.try_into().ok()?,
            blocks,
            opaque,
            masked,
        })
    }
}

// Called only after checking both sides against the 8192 limit.
fn chain(mut w: usize, mut h: usize, blocks: Option<BlockFormat>) -> usize {
    let mut bytes = 0;
    loop {
        bytes += match blocks {
            None => w * h * 4,
            Some(format) => {
                w.div_ceil(4) * h.div_ceil(4) * if format == BlockFormat::Bc1 { 8 } else { 16 }
            }
        };
        if w == 1 && h == 1 {
            return bytes;
        }
        w = (w / 2).max(1);
        h = (h / 2).max(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eq_client_state::profile_files::Scratch;
    use std::time::{Duration, UNIX_EPOCH};

    fn cache(root: &Scratch, key: u8) -> Cache {
        let game = root.0.join("game");
        fs::create_dir_all(&game).unwrap();
        Cache::new(&game, &root.0, [key; 32]).unwrap()
    }

    fn table() -> Textures {
        Textures {
            objects_start: 1,
            images: vec![Texture {
                name: "stone".into(),
                width: 1,
                height: 1,
                blocks: None,
                opaque: vec![255; 4],
                masked: Some(vec![0; 4]),
            }]
            .into(),
        }
    }

    fn backdate(path: &Path, age: u64) {
        File::options()
            .write(true)
            .open(path)
            .unwrap()
            .set_modified(UNIX_EPOCH + Duration::from_secs(1_600_000_000 + age))
            .unwrap();
    }

    #[test]
    fn saving_requires_known_space_for_the_whole_staged_file_above_the_floor() {
        let root = Scratch::new();
        let first = cache(&root, 1);
        let second = cache(&root, 2);
        let table = table();
        let size = encoded_size(&table).unwrap();
        let threshold = 1024 * 1024 * 1024 + size;
        first.publish(&table, size, |_| Ok(threshold)).unwrap();
        assert_eq!(usage(&root.0).unwrap(), size);
        let old = fs::read(first.path()).unwrap();
        for result in [
            Err(io::Error::other("space unavailable")),
            Ok(0),
            Ok(threshold - 1),
        ] {
            assert!(second.publish(&table, size, |_| result).is_err());
            assert!(!second.path().exists());
            assert!(!second.folder.join("images.partial").exists());
            assert_eq!(fs::read(first.path()).unwrap(), old);
        }
        assert!(first.publish(&table, size, |_| Ok(threshold - 1)).is_err());
        assert_eq!(fs::read(first.path()).unwrap(), old);
    }

    #[test]
    fn verified_hits_refresh_eviction_order_but_invalid_data_does_not() {
        let root = Scratch::new();
        let first = cache(&root, 1);
        let second = cache(&root, 2);
        let table = table();
        let size = encoded_size(&table).unwrap();
        first.publish(&table, size, |_| Ok(u64::MAX)).unwrap();
        second.publish(&table, size, |_| Ok(u64::MAX)).unwrap();
        backdate(&first.path(), 0);
        backdate(&second.path(), 60);
        assert!(first.read().is_some());
        make_room(&first.folder, size).unwrap();
        assert!(first.path().is_file());
        assert!(!second.path().exists());
        let mut damaged = fs::read(first.path()).unwrap();
        *damaged.last_mut().unwrap() ^= 1;
        fs::write(first.path(), damaged).unwrap();
        backdate(&first.path(), 0);
        let modified = || fs::metadata(first.path()).unwrap().modified().unwrap();
        let before = modified();
        assert!(first.read().is_none());
        assert_eq!(modified(), before);
    }

    #[test]
    fn failed_removals_are_skipped_but_still_count_towards_the_cap() {
        let root = Scratch::new();
        let oldest = cache(&root, 1);
        let next = cache(&root, 2);
        let newest = cache(&root, 3);
        fs::create_dir(&oldest.folder).unwrap();
        for (file, age) in [(&oldest, 0), (&next, 60), (&newest, 120)] {
            fs::write(file.path(), [0; 16]).unwrap();
            backdate(&file.path(), age);
        }
        let remove = |path: &Path| {
            if path == oldest.path() {
                return Err(io::Error::from(io::ErrorKind::PermissionDenied));
            }
            fs::remove_file(path)
        };
        evict(&oldest.folder, 32, remove).unwrap();
        assert!(oldest.path().exists());
        assert!(!next.path().exists());
        assert!(newest.path().exists());
        assert_eq!(usage(&root.0).unwrap(), 32);
        assert!(evict(&oldest.folder, 15, remove).is_err());
        assert!(!newest.path().exists());
        assert_eq!(usage(&root.0).unwrap(), 16);
    }

    #[test]
    fn usage_and_clear_include_interrupted_saves_but_respect_the_writer_and_other_files() {
        let root = Scratch::new();
        let valid = cache(&root, 1);
        let empty = cache(&root, 2);
        let nested = cache(&root, 3);
        let folder = &valid.folder;
        assert_eq!(usage(&root.0).unwrap(), 0);
        clear(&root.0).unwrap();
        assert!(!folder.exists());
        fs::create_dir_all(nested.path()).unwrap();
        fs::write(valid.path(), b"damaged").unwrap();
        fs::write(empty.path(), []).unwrap();
        let keep = [
            nested.path().join("user"),
            folder.join("custom.mips"),
            folder.join(format!("{}.mips", "z".repeat(64))),
            folder.join("other.partial"),
        ];
        for path in &keep {
            fs::write(path, b"preserve").unwrap();
        }
        let partial = folder.join("images.partial");
        fs::write(&partial, b"part").unwrap();
        assert_eq!(usage(&root.0).unwrap(), 11);
        assert!(!folder.join("writer.lock").exists());
        let lock = writer(folder).unwrap();
        assert!(usage(&root.0).is_err());
        assert!(clear(&root.0).is_err());
        assert!(valid.path().exists() && empty.path().exists());
        assert_eq!(fs::read(&partial).unwrap(), b"part");
        drop(lock);
        clear(&root.0).unwrap();
        assert_eq!(usage(&root.0).unwrap(), 0);
        assert!(!valid.path().exists() && !empty.path().exists());
        assert!(!partial.exists());
        assert!(folder.join("writer.lock").is_file());
        for path in keep {
            assert_eq!(fs::read(path).unwrap(), b"preserve");
        }
    }

    #[cfg(unix)]
    #[test]
    fn linked_entries_and_replaced_cache_folders_are_not_followed_or_removed() {
        use std::os::unix::fs::symlink;

        let root = Scratch::new();
        let cache = cache(&root, 1);
        let game = root.0.join("game");
        let original = game.join(cache.path().file_name().unwrap());
        fs::write(&original, b"game data").unwrap();
        fs::create_dir(&cache.folder).unwrap();
        symlink(&original, cache.path()).unwrap();
        assert_eq!(usage(&root.0).unwrap(), 0);
        clear(&root.0).unwrap();
        assert!(cache.path().is_symlink());
        fs::rename(&cache.folder, root.0.join("old")).unwrap();
        symlink(&game, &cache.folder).unwrap();
        assert!(Cache::new(&game, &root.0, [1; 32]).is_none());
        assert!(usage(&root.0).is_err());
        assert!(clear(&root.0).is_err());
        assert!(make_room(&cache.folder, 0).is_err());
        assert!(cache.read().is_none());
        cache.save(&table());
        assert!(!game.join("writer.lock").exists());
        assert_eq!(fs::read(original).unwrap(), b"game data");
    }
}
