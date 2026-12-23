//! Which compiler prepares the shaders where Direct3D 12 draws.
//!
//! The one Windows brings keeps a player waiting 7 to 10 seconds for the world
//! at every start. A released client carries Microsoft's newer one packed inside
//! ([`PackedCompiler`]) and unpacks it into the settings folder, on a PC that may
//! draw with Direct3D 12 only. Vulkan needs neither.

use std::{
    fs, io,
    path::{Path, PathBuf},
    thread::{self, JoinHandle},
    time::Instant,
};

use bevy::{
    render::{
        RenderPlugin,
        settings::{Backends, Dx12Compiler, WgpuSettings},
    },
    tasks::block_on,
};
use eq_client_state::config::{PackedCompiler, ViewerConfig};
use flate2::read::GzDecoder;
use wgpu::DeviceType;

/// The folder in the settings folder. It holds one folder for each packed file,
/// named for its checksum.
const FOLDER: &str = "shader-compiler";
const FILE: &str = "dxcompiler.dll";

/// The choice while it is made. Asking the drivers takes a tenth of a second or
/// more, so it runs beside the start's other work.
pub(crate) struct Choice(JoinHandle<(WgpuSettings, Option<String>)>);

impl Choice {
    pub(crate) fn start(config: &ViewerConfig) -> Self {
        let (packed, folder) = (config.shader_compiler, config.settings_directory.clone());
        Self(thread::spawn(move || settings(packed, folder.as_deref())))
    }

    /// The renderer's plugin with the compiler for this PC, and a line for the
    /// log, which starts later.
    pub(crate) fn finish(self) -> (RenderPlugin, Option<String>) {
        let asked = Instant::now();
        // A panic in there has been reported; the engine's own choice remains.
        let (settings, note) = self.0.join().unwrap_or_default();
        let plugin = RenderPlugin {
            render_creation: settings.into(),
            ..RenderPlugin::default()
        };
        let waited = asked.elapsed().as_millis();
        (
            plugin,
            note.map(|note| format!("{note}, waited {waited} ms")),
        )
    }
}

/// The renderer's settings, and what to log about them.
fn settings(
    packed: Option<PackedCompiler>,
    folder: Option<&Path>,
) -> (WgpuSettings, Option<String>) {
    let mut settings = WgpuSettings::default();
    if !cfg!(windows) || Dx12Compiler::from_env().is_some() {
        return (settings, None);
    }
    let started = Instant::now();
    // The engine has already chosen a compiler that lies in the working
    // directory; it goes before the packed one.
    let newer = || match &settings.dx12_shader_compiler {
        Dx12Compiler::DynamicDxc { dxc_path } => Some(Ok(dxc_path.into())),
        _ => Some(unpack(packed?, folder?)),
    };
    let backends = settings.backends.unwrap_or(Backends::all());
    let (compiler, reason) = choose(backends, newer, cards);
    settings.dx12_shader_compiler = compiler;
    let took = started.elapsed().as_millis();
    let note = format!("Compiler for Direct3D 12: {reason}; chosen in {took} ms");
    (settings, Some(note))
}

/// The compiler to use, and why. `newer` finds the newer one's file, and `cards`
/// lists the graphics cards some backends offer with a compiler.
fn choose(
    backends: Backends,
    newer: impl FnOnce() -> Option<io::Result<PathBuf>>,
    cards: impl Fn(Backends, Dx12Compiler) -> Vec<DeviceType>,
) -> (Dx12Compiler, String) {
    let windows = |reason: &str| (Dx12Compiler::Fxc, format!("Windows' own, {reason}"));
    if !backends.contains(Backends::DX12) {
        return windows("as Direct3D 12 is off");
    }
    // The engine takes the best kind of card, and Vulkan first within a kind.
    if backends.contains(Backends::VULKAN)
        && cards(Backends::VULKAN, Dx12Compiler::Fxc).contains(&DeviceType::DiscreteGpu)
    {
        return windows("as Vulkan draws");
    }
    let file = match newer() {
        None => return windows("as this build carries no newer one"),
        Some(Err(error)) => return windows(&format!("as the newer one can't be used: {error}")),
        Some(Ok(file)) => file,
    };
    let Some(dxc_path) = file.to_str().map(str::to_owned) else {
        return windows("as the newer one's path is not Unicode");
    };
    let newer = Dx12Compiler::DynamicDxc { dxc_path };
    // With the newer compiler the engine leaves out a card below shader model 6,
    // and what stays then is Windows' software renderer.
    if cards(Backends::DX12, newer.clone())
        .iter()
        .all(|kind| *kind == DeviceType::Cpu)
    {
        return windows("as no graphics card here takes the newer one's shaders");
    }
    (newer, "Microsoft's newer one".to_owned())
}

/// The kinds of graphics cards `backends` offer.
fn cards(backends: Backends, shader_compiler: Dx12Compiler) -> Vec<DeviceType> {
    let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle();
    descriptor.backends = backends;
    descriptor.flags = wgpu::InstanceFlags::empty();
    descriptor.backend_options.dx12.shader_compiler = shader_compiler;
    let instance = wgpu::Instance::new(descriptor);
    block_on(instance.enumerate_adapters(backends))
        .iter()
        .map(|card| card.get_info().device_type)
        .collect()
}

/// The packed compiler's file in the settings folder, written unless it lies
/// there already, whole. Removes the ones earlier versions of the client left.
fn unpack(PackedCompiler(packed): PackedCompiler, settings: &Path) -> io::Result<PathBuf> {
    // A gzip file ends in the checksum and the size of what it holds.
    let checksum = packed
        .last_chunk::<8>()
        .ok_or_else(|| io::Error::other("the packed file is cut short"))?;
    let name = format!("{:016x}", u64::from_be_bytes(*checksum));
    let all = settings.join(FOLDER);
    let folder = all.join(&name);
    let file = folder.join(FILE);
    if !holds(&file, packed)? {
        fs::create_dir_all(&folder)?;
        // Two clients may start at once, so each writes a file of its own.
        let part = folder.join(format!("{}.part", std::process::id()));
        let written = fs::File::create(&part)
            .and_then(|mut to| io::copy(&mut GzDecoder::new(packed), &mut to))
            .and_then(|_| fs::rename(&part, &file));
        if let Err(error) = written {
            let _ = fs::remove_file(&part);
            // The other client's file, which it has loaded, can't be replaced.
            if !holds(&file, packed)? {
                return Err(error);
            }
        }
    }
    for old in fs::read_dir(&all)?.flatten() {
        if old.file_name() != *name {
            // One that an older client still uses stays until the next start.
            let _ = fs::remove_file(old.path().join(FILE));
            let _ = fs::remove_dir(old.path());
        }
    }
    Ok(file)
}

/// Whether `file` holds just what was packed. It is code this client loads.
fn holds(file: &Path, packed: &[u8]) -> io::Result<bool> {
    let found = match fs::read(file) {
        Ok(found) => found,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(false),
        Err(error) => return Err(error),
    };
    let mut wanted = Vec::with_capacity(found.len());
    io::copy(&mut GzDecoder::new(packed), &mut wanted)?;
    Ok(found == wanted)
}

#[cfg(test)]
mod tests;
