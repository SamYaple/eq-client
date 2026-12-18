//! A minidump of the whole process: every thread's stack and the loaded
//! modules, which a debugger reads with the same build's symbols. Only
//! Windows has one; elsewhere the report says so.
use std::path::Path;

/// Writes the dump to `path`, from the calling thread. Every thread is in
/// it; the caller is the one marked as having the trouble.
#[cfg(windows)]
pub(crate) fn write(path: &Path) -> Result<(), String> {
    use minidump_writer::{MinidumpType, minidump_writer::MinidumpWriter};
    let mut file = std::fs::File::create(path).map_err(|error| error.to_string())?;
    // Stacks, thread details and modules: enough for a backtrace of each
    // thread without the size of the whole heap.
    let kind =
        MinidumpType::Normal | MinidumpType::WithThreadInfo | MinidumpType::WithUnloadedModules;
    MinidumpWriter::dump_local_context(None, None, Some(kind), &mut file)
        .map_err(|error| error.to_string())
}

#[cfg(not(windows))]
pub(crate) fn write(_path: &Path) -> Result<(), String> {
    Err("minidumps are written on Windows only".to_owned())
}
