//! Every shader we ship against the Bevy it is built with. A missing module
//! only logs a warning there and then nothing is drawn, so it is found here,
//! without a graphics card.
use bevy::{
    prelude::*,
    render::{
        RenderPlugin,
        settings::{RenderCreation, WgpuSettings},
    },
    shader::{Shader, ShaderImport, Source},
};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

/// The shader modules Bevy offers, by the path they are imported by.
fn modules() -> BTreeMap<String, String> {
    let mut app = App::new();
    app.add_plugins(
        DefaultPlugins
            .set(WindowPlugin {
                primary_window: None,
                ..default()
            })
            .set(RenderPlugin {
                render_creation: RenderCreation::Automatic(Box::new(WgpuSettings {
                    backends: None,
                    ..default()
                })),
                ..default()
            })
            .disable::<bevy::winit::WinitPlugin>()
            .disable::<bevy::log::LogPlugin>()
            .disable::<bevy::audio::AudioPlugin>(),
    )
    // Bevy offers the interface's own module with a material that wants it.
    .add_plugins(bevy::ui_render::prelude::UiMaterialPlugin::<
        crate::entities::outline::EdgeMaterial,
    >::default());
    app.finish();
    app.cleanup();
    let deadline = Instant::now() + Duration::from_secs(20);
    let mut found = BTreeMap::new();
    let mut quiet = 0;
    // They load in the background: done once some frames bring no more.
    while quiet < 200 {
        assert!(Instant::now() < deadline, "Bevy's shaders keep loading");
        app.update();
        let before = found.len();
        for (_, shader) in app.world().resource::<Assets<Shader>>().iter() {
            if let (ShaderImport::Custom(path), Source::Wesl(source)) =
                (&shader.import_path, &shader.source)
            {
                found.insert(path.clone(), source.to_string());
            }
        }
        quiet = if found.is_empty() || found.len() > before {
            0
        } else {
            quiet + 1
        };
    }
    found
}

fn shaders(folder: &Path, found: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            shaders(&path, found);
        } else if path.extension().is_some_and(|kind| kind == "wesl") {
            found.push(path);
        }
    }
}

/// Whether the module declares this name.
fn declares(source: &str, name: &str) -> bool {
    source.lines().any(|line| {
        let words: Vec<_> = line
            .split(|c: char| !(c.is_alphanumeric() || c == '_'))
            .filter(|word| !word.is_empty())
            .collect();
        words
            .iter()
            .position(|word| *word == name)
            .is_some_and(|at| {
                words[..at].iter().any(|word| {
                    ["fn", "struct", "const", "override", "alias", "var"].contains(word)
                })
            })
    })
}

#[test]
fn every_shader_imports_what_this_bevy_has() {
    let modules = modules();
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let mut files = Vec::new();
    for entry in fs::read_dir(crates).unwrap() {
        shaders(&entry.unwrap().path().join("src"), &mut files);
    }
    assert!(files.len() >= 5, "our shaders: {files:?}");
    let mut missing = Vec::new();
    for file in files {
        let name = file.file_name().unwrap().to_string_lossy().into_owned();
        let shader = Shader::from_wesl(fs::read_to_string(&file).unwrap(), name.clone());
        // Bevy finds no imports in a file it can't read, such as one with a
        // line of the old `#ifdef` notation.
        if shader.imports.is_empty() {
            missing.push(format!("{name}: can't be read"));
        }
        for import in &shader.imports {
            let ShaderImport::Custom(path) = import else {
                continue;
            };
            let (module, item) = path.rsplit_once("::").unwrap();
            // Bevy lists each import twice: its module, and the name in it.
            let known = modules.contains_key(path)
                || modules
                    .get(module)
                    .is_some_and(|source| declares(source, item));
            if !known {
                missing.push(format!("{name}: {path}"));
            }
        }
    }
    assert!(missing.is_empty(), "{missing:#?}");
}
