//! UI snapshot tests.
//!
//! Every `tests/ui/<group>/<name>.kl` (one level deep; deeper folders hold helper files) is
//! a test. It is run with `kalinga run`, or `kalinga check` when its first line is
//! `// ui: check` (`kalinga test` for `// ui: test`), and its output is compared with the
//! files next to it:
//! `<name>.stdout`, `<name>.stderr` (both default to empty) and `<name>.exit` (defaults
//! to 0). Programs from `examples/` are snapshotted under `tests/ui/examples/`.
//!
//! `BLESS=1 cargo test --test ui` rewrites the snapshots from the current output. Tests
//! whose first line is `// ui: network` (they download crates) run only with `--ignored`.
//!
//! A test whose first line is `// ui: web` is a web program: it always runs with `--web`.
//!
//! `ui_web` runs the same programs again as JavaScript (`kalinga run --web`, with Node.js)
//! and compares them with the same snapshots, so both backends behave alike. Programs
//! using what a browser does not have (threads, files, Rust code) are listed in `NOT_WEB`.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;

/// Example programs and the snapshot name they are stored under in `tests/ui/examples`.
const EXAMPLES: &[(&str, &str)] = &[
    ("examples/hello/main.kl", "hello"),
    ("examples/oop/main.kl", "oop"),
    ("examples/fib/main.kl", "fib"),
    ("examples/inventory/main.kl", "inventory"),
    ("examples/pipeline/main.kl", "pipeline"),
    ("examples/particles/main.kl", "particles"),
    ("examples/shapes/main.kl", "shapes"),
    ("examples/interop/main.kl", "interop"),
];

/// Programs the web pass skips: they use threads, files or Rust code (or test the errors
/// for JavaScript in a native build).
const NOT_WEB: &[&str] = &[
    "tests/ui/errors/extern_dup.kl",
    "tests/ui/errors/game_needs_methods.kl",
    "tests/ui/errors/js_extern_native.kl",
    "tests/ui/errors/rust_missing.kl",
    "tests/ui/interop/main.kl",
    "tests/ui/run/async.kl",
    "tests/ui/run/inline_rust.kl",
    "tests/ui/run/std_fs.kl",
    "tests/ui/run/threads.kl",
    "tests/ui/runtime/thread_fail.kl",
];

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Run,
    Check,
    Test,
}

struct Case {
    /// The program, relative to the repository root.
    source: PathBuf,
    /// Snapshot path without extension.
    snapshot: PathBuf,
    mode: Mode,
    network: bool,
    /// `// ui: web`: always built as JavaScript.
    web: bool,
}

struct Outcome {
    stdout: String,
    stderr: String,
    exit: i32,
}

fn cases() -> Vec<Case> {
    let mut out = vec![];
    let mut groups: Vec<PathBuf> =
        std::fs::read_dir("tests/ui").expect("tests/ui").map(|e| e.unwrap().path()).filter(|p| p.is_dir()).collect();
    groups.sort();
    for group in groups {
        let mut files: Vec<PathBuf> = std::fs::read_dir(&group)
            .unwrap()
            .map(|e| e.unwrap().path())
            .filter(|p| p.extension().is_some_and(|x| x == "kl"))
            .collect();
        files.sort();
        for source in files {
            let first = std::fs::read_to_string(&source).unwrap().lines().next().unwrap_or("").trim().to_string();
            out.push(Case {
                snapshot: source.with_extension(""),
                mode: match first.as_str() {
                    "// ui: check" => Mode::Check,
                    "// ui: test" => Mode::Test,
                    _ => Mode::Run,
                },
                network: first == "// ui: network",
                web: first == "// ui: web",
                source,
            });
        }
    }
    for (source, name) in EXAMPLES {
        out.push(Case {
            source: PathBuf::from(source),
            snapshot: Path::new("tests/ui/examples").join(name),
            mode: Mode::Run,
            network: false,
            web: false,
        });
    }
    out
}

/// Line endings and path separators differ between systems; snapshots use `\n` and `/`.
/// Build progress lines (printed only when crates are compiled for the first time) are dropped.
fn normalize(bytes: &[u8]) -> String {
    let text = String::from_utf8_lossy(bytes).replace("\r\n", "\n").replace('\\', "/");
    text.lines().filter(|l| !l.starts_with("building with cargo")).map(|l| format!("{}\n", l)).collect()
}

fn run(case: &Case, web: bool) -> Outcome {
    let cmd = match case.mode {
        Mode::Run => "run",
        Mode::Check => "check",
        Mode::Test => "test",
    };
    let source = case.source.to_str().unwrap().replace('\\', "/");
    let mut command = Command::new(env!("CARGO_BIN_EXE_kalinga"));
    // Independent snapshot programs must not share one directory module.
    if source.starts_with("tests/ui/") && !matches!(source.split('/').nth(2), Some("interop")) {
        let dir = std::env::current_dir().unwrap().join("target/ui-modules").join(format!(
            "{}-{}-{}",
            std::process::id(),
            web,
            case.source.file_stem().unwrap().to_string_lossy()
        ));
        let dest = dir.join(&case.source);
        let folder = dest.parent().unwrap();
        std::fs::create_dir_all(folder).unwrap();
        std::fs::copy(&case.source, &dest).unwrap();
        let copy = |file: &str| {
            std::fs::copy(file, folder.join(Path::new(file).file_name().unwrap())).unwrap();
        };
        match source.as_str() {
            "tests/ui/crates/main.kl" => {
                std::fs::create_dir_all(folder.join("native")).unwrap();
                std::fs::copy("tests/ui/crates/native/rng.rs", folder.join("native/rng.rs")).unwrap();
            }
            "tests/ui/game/pong_logic.kl" => copy("examples/pong/logic.kl"),
            "tests/ui/imports/cycle.kl" => {
                copy("tests/ui/imports/lib/geo.kl");
                copy("tests/ui/imports/lib/util.kl");
            }
            "tests/ui/imports/error_in_import.kl" => {
                std::fs::create_dir_all(folder.join("lib")).unwrap();
                std::fs::copy("tests/ui/imports/lib/bad.kl", folder.join("lib/bad.kl")).unwrap();
            }
            _ => {}
        }
        command.current_dir(dir);
    }
    command.args([cmd, &source]);
    if web || case.web {
        command.arg("--web");
    }
    let out = command.output().expect("failed to run kalinga");
    Outcome { stdout: normalize(&out.stdout), stderr: normalize(&out.stderr), exit: out.status.code().unwrap_or(-1) }
}

fn read(path: &Path) -> String {
    std::fs::read_to_string(path).map(|s| s.replace("\r\n", "\n")).unwrap_or_default()
}

/// Writes `text` to `path`, or removes the file when `text` is empty (the default).
fn write(path: &Path, text: &str) {
    if text.is_empty() {
        let _ = std::fs::remove_file(path);
    } else {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
}

fn compare(case: &Case, got: &Outcome) -> Option<String> {
    let snap = |ext: &str| case.snapshot.with_extension(ext);
    let expected_exit: i32 = read(&snap("exit")).trim().parse().unwrap_or(0);
    let mut problems = vec![];
    if got.exit != expected_exit {
        problems.push(format!("exit code: expected {}, got {}", expected_exit, got.exit));
    }
    for (ext, text) in [("stdout", &got.stdout), ("stderr", &got.stderr)] {
        let expected = read(&snap(ext));
        if &expected != text {
            problems.push(format!("{}:\n--- expected\n{}--- got\n{}", ext, expected, text));
        }
    }
    if problems.is_empty() { None } else { Some(format!("{}\n{}", case.source.display(), problems.join("\n"))) }
}

fn bless(case: &Case, got: &Outcome) {
    write(&case.snapshot.with_extension("stdout"), &got.stdout);
    write(&case.snapshot.with_extension("stderr"), &got.stderr);
    write(
        &case.snapshot.with_extension("exit"),
        &if got.exit == 0 { String::new() } else { format!("{}\n", got.exit) },
    );
}

fn run_all(network: bool, web: bool) {
    let blessing = std::env::var_os("BLESS").is_some() && !web;
    let wanted = |c: &Case| {
        let path = c.source.to_str().unwrap().replace('\\', "/");
        c.network == network
            && (!web
                || (c.mode != Mode::Check
                    && !c.web
                    && c.source.starts_with("tests/ui")
                    && !NOT_WEB.contains(&path.as_str())))
    };
    let queue = Mutex::new(cases().into_iter().filter(wanted).collect::<Vec<_>>());
    let failures = Mutex::new(vec![]);
    let workers = std::thread::available_parallelism().map_or(4, |n| n.get());
    std::thread::scope(|s| {
        for _ in 0..workers {
            s.spawn(|| {
                while let Some(case) = queue.lock().unwrap().pop() {
                    let got = run(&case, web);
                    if blessing {
                        bless(&case, &got);
                    } else if let Some(f) = compare(&case, &got) {
                        failures.lock().unwrap().push(f);
                    }
                }
            });
        }
    });
    let failures = failures.into_inner().unwrap();
    assert!(
        failures.is_empty(),
        "{} UI test(s) failed (BLESS=1 to accept new output):\n\n{}",
        failures.len(),
        failures.join("\n\n")
    );
}

#[test]
fn ui() {
    run_all(false, false);
}

/// The same programs compiled to JavaScript and run with Node.js (skipped without Node).
#[test]
fn ui_web() {
    if Command::new("node").arg("--version").output().is_err() {
        eprintln!("skipping the web UI tests: Node.js is not installed");
        return;
    }
    run_all(false, true);
}

/// Downloads crates the first time: `cargo test --test ui -- --ignored`.
#[test]
#[ignore]
fn ui_network() {
    run_all(true, false);
}
