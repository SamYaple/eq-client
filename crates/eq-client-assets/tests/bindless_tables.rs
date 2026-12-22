//! Keeps every bindless material's textures able to leave the GPU.
//!
//! Bevy 0.19 frees a bindless material's textures only through its last index
//! table (`MaterialBindlessSlab::get_bindless_index_table` compares the wrong
//! way round). A material that extends another must therefore give a table
//! that starts at 0, so it covers the extended material's bindings too. See
//! `BaseLight` in eq-client-world's `rich_light.rs`. This reads the sources,
//! so a new material is caught without anyone listing it. It can go once Bevy
//! is fixed.

use std::{
    fs,
    path::{Path, PathBuf},
};

/// The bindless attributes of `text` whose own table leaves bindings out. An
/// attribute without a table is one too: Bevy then gives it a table of its
/// own bindings alone.
fn partial(text: &str) -> Vec<String> {
    let code: String = text
        .lines()
        .filter(|line| !line.trim_start().starts_with("//"))
        .flat_map(str::chars)
        .filter(|letter| !letter.is_whitespace())
        .collect();
    code.split("#[bindless")
        .skip(1)
        .filter_map(|rest| rest.split_once(']').map(|(attribute, _)| attribute))
        .filter(|attribute| !attribute.contains("index_table(range(0.."))
        .map(|attribute| format!("#[bindless{attribute}]"))
        .collect()
}

/// Every Rust source under `directory`, outside build output.
fn sources(directory: &Path, into: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(directory).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.is_dir() {
            if path.file_name().is_some_and(|name| name != "target") {
                sources(&path, into);
            }
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            into.push(path);
        }
    }
}

#[test]
fn every_bindless_material_has_a_table_from_the_first_binding() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut files = Vec::new();
    sources(&root.join("crates"), &mut files);
    sources(&root.join("apps"), &mut files);
    let this = Path::new(file!()).file_name();
    let mut bindless = 0;
    for file in files.iter().filter(|file| file.file_name() != this) {
        let text = fs::read_to_string(file).expect("a readable source");
        bindless += text.matches("#[bindless").count();
        let partial = partial(&text);
        assert!(
            partial.is_empty(),
            "{}: start the index table at 0, or the textures of the material it extends \
             stay on the GPU: {partial:?}",
            file.display()
        );
    }
    assert!(bindless > 0, "no bindless material found to check");
}

#[test]
fn a_table_that_leaves_bindings_out_is_told_from_one_that_does_not() {
    let whole = "#[bindless(index_table(range(0..51), binding(100)))]\nstruct Whole;\n";
    assert_eq!(partial(whole), Vec::<String>::new());
    let comment = "// #[bindless(limit(4))]\nstruct Plain;\n";
    assert_eq!(partial(comment), Vec::<String>::new());
    let text = "#[bindless(\n    index_table(range(50..51), binding(100))\n)]\n#[bindless]\n";
    assert_eq!(
        partial(text),
        [
            "#[bindless(index_table(range(50..51),binding(100)))]",
            "#[bindless]"
        ]
    );
}
