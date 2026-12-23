//! Stamp only this application; libraries keep their normal rebuild behavior.
mod build_identity;
#[cfg(windows)]
mod windows_version;

use std::{env, fs, io, path::Path};

fn main() {
    println!("cargo:rerun-if-env-changed=EQ_CLIENT_BUILD_SHA");
    println!("cargo:rerun-if-env-changed=EQ_CLIENT_BUILD_DIRTY");
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=build_identity.rs");
    println!("cargo:rerun-if-changed=windows_version.rs");
    println!("cargo:rerun-if-changed=icon.ico");
    let manifest = env::var_os("CARGO_MANIFEST_DIR").expect("Cargo sets the manifest directory");
    let root = Path::new(&manifest).join("../..");
    let sha = env::var("EQ_CLIENT_BUILD_SHA").ok();
    let dirty = env::var("EQ_CLIENT_BUILD_DIRTY").ok();
    let identity = build_identity::identify(&root, sha.as_deref(), dirty.as_deref());
    if identity.invalid_override {
        println!(
            "cargo:warning=Invalid build provenance override; unavailable/unknown fields retained"
        );
    }
    if identity.source == "checkout" && identity.sha.is_some() {
        watch_git(&root);
    }
    let version = env::var("CARGO_PKG_VERSION").expect("Cargo sets the package version");
    #[cfg(windows)]
    windows_version::stamp(&version);
    println!(
        "cargo:rustc-env=EQ_CLIENT_BUILD_IDENTITY={}",
        identity.version(&version)
    );
    pack_shader_compiler();
}

/// Packs the file `EQ_CLIENT_SHADER_COMPILER` names into the client. A release
/// sets it to Microsoft's `dxcompiler.dll`; a build without it starts slower
/// where Direct3D 12 draws.
fn pack_shader_compiler() {
    println!("cargo:rerun-if-env-changed=EQ_CLIENT_SHADER_COMPILER");
    let out = env::var_os("OUT_DIR").expect("Cargo sets the output directory");
    let out = Path::new(&out);
    let source = if let Some(file) = env::var_os("EQ_CLIENT_SHADER_COMPILER") {
        println!("cargo:rerun-if-changed={}", file.display());
        let mut from =
            fs::File::open(&file).unwrap_or_else(|error| panic!("{}: {error}", file.display()));
        let to = fs::File::create(out.join("dxcompiler.dll.gz")).expect("a writable folder");
        let mut packer = flate2::write::GzEncoder::new(to, flate2::Compression::best());
        io::copy(&mut from, &mut packer).expect("the shader compiler packs");
        packer.finish().expect("the shader compiler packs");
        r#"Some(include_bytes!("dxcompiler.dll.gz"))"#
    } else {
        "None"
    };
    fs::write(out.join("shader_compiler.rs"), source).expect("a writable folder");
}

fn watch(path: &str) {
    if !path.contains(['\r', '\n']) && !Path::new(path).is_absolute() {
        println!("cargo:rerun-if-changed=../../{path}");
    }
}

fn watch_git(root: &Path) {
    // Git worktrees have a .git file, per-worktree HEAD/index, and shared refs.
    if root.join(".git").is_file() {
        watch(".git");
    }
    let mut names = vec![
        "HEAD".to_owned(),
        "index".to_owned(),
        "packed-refs".to_owned(),
    ];
    if let Some(reference) = build_identity::git(root, &["symbolic-ref", "-q", "HEAD"]) {
        names.push(reference.trim().to_owned());
    }
    for name in names {
        if let Some(path) = build_identity::git(
            root,
            &["rev-parse", "--path-format=relative", "--git-path", &name],
        ) {
            // Missing optional packed-refs would otherwise trigger every build.
            let path = path.trim();
            if root.join(path).exists() {
                watch(path);
            }
        }
    }
    if let Some(files) = build_identity::git(root, &["ls-files", "--cached", "-z"]) {
        for file in files.split('\0').filter(|file| !file.is_empty()) {
            watch(file);
        }
    }
}
