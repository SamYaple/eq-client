//! Keep the expensive test kinds visible as the workspace grows.
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Default, PartialEq)]
struct Counts {
    apps: usize,
    sleeps: usize,
    ignored: usize,
    deep: usize,
}

const CEILINGS: Counts = Counts {
    apps: 268,
    sleeps: 16,
    ignored: 122,
    deep: 0,
};

/// Count sleeps in inline test modules and test functions, skipping production
/// functions in the same file. A closing brace at the item's indent ends it.
fn inline_sleeps(text: &str) -> usize {
    let mut pending = false;
    let mut indent = None;
    let mut count = 0;
    for line in text.lines() {
        let code = line.trim_start();
        let column = line.len() - code.len();
        if code.is_empty() || code.starts_with("//") {
            continue;
        }
        if indent.is_none() {
            if code.starts_with("#[cfg(test)]") || code.starts_with("#[test]") {
                pending = true;
            }
            if !pending {
                continue;
            }
            if code.contains('{') {
                indent = Some(column);
                pending = false;
            } else if code.ends_with(';') {
                pending = false;
            }
        }
        if let Some(start) = indent {
            count += code.matches("thread::sleep").count();
            if column == start
                && (code.starts_with('}') || code.ends_with('}') && code.contains('{'))
            {
                indent = None;
            }
        }
    }
    count
}

impl Counts {
    fn add(&mut self, path: &Path, source: &str) {
        let text = source.replace("\r\n", "\n");
        let parts: Vec<_> = path.iter().map(|part| part.to_string_lossy()).collect();
        let folder = parts
            .iter()
            .position(|part| part == "tests" || part.ends_with("_tests"));
        let test_path = folder.is_some()
            || parts.iter().any(|part| {
                part == "tests.rs"
                    || part.ends_with("_tests.rs")
                    || part.contains("probe")
                    || part.contains("capture")
            });
        // Some files keep their tests inline or use a topic name without "tests".
        // The renderer's shared start builds an App too.
        let builds = ["App::new()", "testing::app()"];
        if (test_path || text.contains("#[test]")) && builds.iter().any(|call| text.contains(call))
        {
            self.apps += 1;
        }
        self.sleeps += if test_path {
            text.lines()
                .filter(|line| !line.trim_start().starts_with("//"))
                .map(|line| line.matches("thread::sleep").count())
                .sum::<usize>()
        } else {
            inline_sleeps(&text)
        };
        self.ignored += text
            .lines()
            .filter(|line| line.trim_start().starts_with("#[ignore"))
            .count();
        // Paths start at crates/ or apps/. Also catch a nested test folder
        // under a shallow module that would otherwise escape the depth limit.
        if test_path && (parts.len() >= 7 || folder.is_some_and(|at| parts.len() > at + 2)) {
            self.deep += 1;
        }
    }
}

/// Every Rust source under `directory`, outside build output.
fn sources(directory: &Path, into: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(directory) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            // Cargo's package output is separate from source modules named target.
            let build_output = path.file_name().is_some_and(|name| name == "target")
                && directory.join("Cargo.toml").is_file();
            if !build_output {
                sources(&path, into);
            }
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            into.push(path);
        }
    }
}

#[test]
fn slow_test_kinds_stay_within_their_ceilings() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut files = Vec::new();
    sources(&root.join("crates"), &mut files);
    sources(&root.join("apps"), &mut files);
    assert!(
        !files.is_empty(),
        "no sources found under {}",
        root.display()
    );
    let mut counts = Counts::default();
    let this = root.join("crates/eq-client-assets/tests/test_kinds.rs");
    for path in files {
        if path != this {
            let source = fs::read_to_string(&path).unwrap();
            counts.add(path.strip_prefix(&root).unwrap(), &source);
        }
    }
    let mut over = Vec::new();
    let mut under = Vec::new();
    for (name, actual, ceiling) in [
        ("test files building an App", counts.apps, CEILINGS.apps),
        ("test and probe sleeps", counts.sleeps, CEILINGS.sleeps),
        ("ignored tests", counts.ignored, CEILINGS.ignored),
        ("deep test files", counts.deep, CEILINGS.deep),
    ] {
        let report = format!("{name}: {actual} (ceiling {ceiling})");
        if actual > ceiling {
            over.push(report);
        } else if actual < ceiling {
            under.push(report);
        }
    }
    if !under.is_empty() {
        println!("under their ceilings (lower these): {under:?}");
    }
    assert!(
        over.is_empty(),
        "test kinds grew past their ceilings; fix the code or raise the ceiling in \
         tests/test_kinds.rs in the same change:\n{}\nunder their ceilings (lower these): {under:?}",
        over.join("\n")
    );
}

#[test]
fn counts_test_kinds_with_both_line_endings() {
    let sample = "fn client() { thread::sleep(wait); }\n\
                  #[cfg(test)]\nmod tests {\n    #[test]\n    #[ignore = \"requires a GPU\"]\n    \
                  fn check() { App::new(); App::new(); thread::sleep(wait); }\n}\n\
                  fn after() { thread::sleep(wait); }\n";
    for source in [sample.to_owned(), sample.replace('\n', "\r\n")] {
        let mut counts = Counts::default();
        counts.add(Path::new("crates/a/src/view.rs"), &source);
        counts.add(Path::new("crates/a/src/view/tests/topic.rs"), "App::new();");
        counts.add(
            Path::new("crates/a/src/view_tests/child/nested.rs"),
            "thread::sleep(wait);",
        );
        counts.add(
            Path::new("apps/b/src/hud/view/tests/topic.rs"),
            "#[ignore]\n",
        );
        counts.add(Path::new("crates/a/src/capture.rs"), "thread::sleep(wait);");
        counts.add(
            Path::new("crates/a/src/gpu_probe.rs"),
            "// thread::sleep(wait);\nthread::sleep(wait);",
        );
        counts.add(
            Path::new("apps/b/src/client.rs"),
            "App::new(); thread::sleep(wait);",
        );
        counts.add(
            Path::new("crates/a/src/chat/tests.rs"),
            "let mut app = crate::testing::app();",
        );
        assert_eq!(
            counts,
            Counts {
                apps: 3,
                sleeps: 4,
                ignored: 2,
                deep: 2
            }
        );
    }
}

#[test]
fn walks_source_target_modules_but_skips_package_build_outputs() {
    let root = std::env::temp_dir().join(format!(
        "eq-source-walker-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let expected = [
        "apps/client/src/main.rs",
        "crates/eq-client-render/src/map/target/tests.rs",
        "crates/eq-client-render/src/target/marker.rs",
        "crates/eq-client-render/src/target/tests.rs",
    ];
    for relative in expected.into_iter().chain([
        "target/debug/build/generated.rs",
        "crates/eq-client-render/target/debug/build/generated.rs",
    ]) {
        let path = root.join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, "// Rust source\n").unwrap();
    }
    fs::write(root.join("Cargo.toml"), "[workspace]\n").unwrap();
    fs::write(
        root.join("crates/eq-client-render/Cargo.toml"),
        "[package]\nname = \"fixture\"\nversion = \"0.0.0\"\n",
    )
    .unwrap();
    let mut files = Vec::new();
    sources(&root, &mut files);
    let mut actual: Vec<_> = files
        .iter()
        .map(|path| path.strip_prefix(&root).unwrap().to_path_buf())
        .collect();
    actual.sort();
    fs::remove_dir_all(&root).unwrap();
    assert_eq!(actual, expected.map(PathBuf::from));
}
