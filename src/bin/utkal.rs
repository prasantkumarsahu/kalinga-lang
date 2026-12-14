//! utkal — the Kalinga package manager and project tool.

use std::path::{Path, PathBuf};
use std::process::{Command, exit};

use kalinga_driver as driver;
use kalinga_project::{self as project, MANIFEST, Mode};

/// Errors from the libraries and the command's own messages, shown as text.
type CliResult<T> = Result<T, Box<dyn std::error::Error>>;

const USAGE: &str = "utkal — the Kalinga package manager

usage:
  utkal new <name> [--lib | --web]  create a project (an app, a library with --lib, or a
                                    web app with --web)
  utkal add <name> --git <url> [--tag <t> | --branch <b> | --rev <commit> | --version <req>]
  utkal add <name> --path <folder>  add a Kalinga package
  utkal add <crate> --rust <version> [--features a,b]
                                    add a Rust crate from crates.io
  utkal remove <name>               remove a package or Rust crate
  utkal build                       compile the root module to target/<name> (a web app:
                                    to dist/, with index.html, app.js and the styles)
  utkal run [args...]               build and run (a web app runs with Node.js)
  utkal serve [--port <n>]          build a web app, serve it at http://localhost:8080 and
                                    build again (reloading the page) on every change
  utkal check                       check every module in src/
  utkal fix                         update src/ and tests/ for this Kalinga version
  utkal fmt [--check]               lay out src/ and tests/ in the standard style
  utkal test                        run the `test fn`s in src/ and tests/, and every other
                                    tests/*.kl program (it passes when it exits with 0)
  utkal update                      fetch the newest allowed versions and rewrite utkal.lock
  utkal -v | --version              print the installed version";

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let rest: Vec<&str> = args.iter().skip(1).map(String::as_str).collect();
    let result = match args.first().map(String::as_str) {
        Some("-v" | "-version" | "--version" | "version") => {
            println!("utkal {}", env!("CARGO_PKG_VERSION"));
            Ok(0)
        }
        Some("new") => new(&rest),
        Some("add") => add(&rest),
        Some("remove") => remove(&rest),
        Some("build") => project_dir().and_then(|dir| build(&dir)).map(|exe| {
            println!("built {}", exe.display());
            0
        }),
        Some("run") => run(&rest),
        Some("serve") => serve(&rest),
        Some("check") => check(),
        Some("fix") => fix(),
        Some("fmt") => fmt(rest.contains(&"--check")),
        Some("test") => test(),
        Some("update") => project_dir().and_then(|dir| {
            let r = project::resolve(&dir, Mode::Update)?;
            println!("{} package(s) up to date", r.packages.len());
            Ok(0)
        }),
        Some(other) => Err(format!("unknown command `{}`\n\n{}", other, USAGE).into()),
        None => Err(USAGE.into()),
    };
    match result {
        Ok(code) => exit(code),
        Err(msg) => {
            eprintln!("{}", msg);
            exit(1);
        }
    }
}

/// The project folder: the nearest one above the current folder holding `utkal.toml`.
fn project_dir() -> CliResult<PathBuf> {
    let cwd = std::env::current_dir().map_err(|e| format!("cannot read the current folder: {}", e))?;
    project::find_project(&cwd).ok_or_else(|| {
        format!("no {} here or in any parent folder (create a project with `utkal new <name>`)", MANIFEST).into()
    })
}

fn new(args: &[&str]) -> CliResult<i32> {
    let Some(name) = args.first().filter(|a| !a.starts_with('-')) else {
        return Err("usage: utkal new <name> [--lib | --web]".into());
    };
    let lib = args.contains(&"--lib");
    let web = args.contains(&"--web");
    if lib && web {
        return Err("choose one of `--lib` and `--web`".into());
    }
    let dir = PathBuf::from(name);
    let pkg = dir.file_name().and_then(|n| n.to_str()).unwrap_or(name).to_string();
    if !project::valid_package_name(&pkg) {
        return Err(format!(
            "`{}` is not a valid package name (use letters, digits, `-` and `_`, starting with a letter)",
            pkg
        )
        .into());
    }
    if dir.exists() {
        return Err(format!("{} already exists", dir.display()).into());
    }
    let src = dir.join("src");
    let write =
        |p: PathBuf, text: &str| std::fs::write(&p, text).map_err(|e| format!("cannot write {}: {}", p.display(), e));
    std::fs::create_dir_all(&src).map_err(|e| format!("cannot create {}: {}", src.display(), e))?;
    let web_lines = if web { "target = \"web\"\nstyles = [\"styles.css\"]\n" } else { "" };
    write(
        dir.join(MANIFEST),
        &format!(
            "[package]\nname = \"{}\"\nversion = \"0.1.0\"\nkalinga = \"{}\"\n{}\n[dependencies]\n\n[rust-dependencies]\n",
            pkg,
            language_version(),
            web_lines
        ),
    )?;
    write(dir.join(".gitignore"), if web { "target/\ndist/\n" } else { "target/\n" })?;
    if web {
        write(src.join("main.kl"), WEB_MAIN)?;
        write(dir.join("styles.css"), WEB_STYLES)?;
    } else if lib {
        write(
            src.join("lib.kl"),
            "// The public part of this package: other projects use it with\n// `import NAME` once they `utkal add` it.\n\npublic fn greet(who: str) -> str {\n    return \"Hello, {who}!\"\n}\n"
                .replace("NAME", &project::unit_name(&pkg))
                .as_str(),
        )?;
        std::fs::create_dir_all(dir.join("tests")).map_err(|e| e.to_string())?;
        write(
            dir.join("tests").join("greet.kl"),
            "// `utkal test` runs every `test fn`.\nimport NAME\n\ntest fn greets_by_name() {\n    assert_eq(NAME.greet(\"utkal\"), \"Hello, utkal!\")\n}\n".replace("NAME",&project::unit_name(&pkg)).as_str(),
        )?;
    } else {
        write(src.join("main.kl"), "fn main() {\n    println(\"Hello from Kalinga!\")\n}\n")?;
    }
    let kind = if lib {
        "library"
    } else if web {
        "web app"
    } else {
        "app"
    };
    println!("created {} `{}` in {}", kind, pkg, dir.display());
    if web {
        println!("run `utkal serve` in it and open http://localhost:8080");
    }
    Ok(0)
}

/// `src/main.kl` of `utkal new --web`.
const WEB_MAIN: &str = r#"// `utkal serve` builds this page and opens it at http://localhost:8080; it builds again
// on every change. `std.web` makes the elements; `std.reactive` keeps them up to date.
import std.reactive
import std.web

fn main() {
    app = web.Document.app()
    count = reactive.signal(0)

    title = app.append(web.Document.create(web.Tag.H1))
    title.set_text("Hello from Kalinga!")

    shown = app.append(web.Document.create(web.Tag.P))
    reactive.effect(fn() {
        shown.set_text("Clicked {count.get()} times")
    })

    button = app.append(web.Document.create(web.Tag.Button))
    button.set_text("Click me")
    button.on(web.EventKind.Click, fn(e: web.Event) { count.update(fn(n) => n + 1) })
}
"#;

/// `styles.css` of `utkal new --web`.
const WEB_STYLES: &str = "body {
  font-family: system-ui, sans-serif;
  max-width: 40rem;
  margin: 3rem auto;
  padding: 0 1rem;
}

button {
  font-size: 1rem;
  padding: 0.4rem 1rem;
  cursor: pointer;
}
";

/// Value of `--flag value` in `args`.
fn flag<'a>(args: &[&'a str], name: &str) -> Option<&'a str> {
    args.iter().position(|a| *a == name).and_then(|i| args.get(i + 1).copied())
}

fn toml_str(s: &str) -> String {
    toml::Value::String(s.to_string()).to_string()
}

fn add(args: &[&str]) -> CliResult<i32> {
    let Some(name) = args.first().filter(|a| !a.starts_with('-')) else {
        return Err(format!("usage:\n{}", USAGE).into());
    };
    let dir = project_dir()?;
    let (section, line) = if let Some(version) = flag(args, "--rust") {
        let line = match flag(args, "--features") {
            Some(fs) => {
                let fs: Vec<String> = fs.split(',').map(|f| toml_str(f.trim())).collect();
                format!("{} = {{ version = {}, features = [{}] }}", name, toml_str(version), fs.join(", "))
            }
            None => format!("{} = {}", name, toml_str(version)),
        };
        ("rust-dependencies", line)
    } else {
        if !project::valid_package_name(name) {
            return Err(format!("`{}` is not a valid package name", name).into());
        }
        let source = match (flag(args, "--git"), flag(args, "--path")) {
            (Some(url), None) => {
                let mut s = format!("git = {}", toml_str(url));
                for key in ["tag", "branch", "rev", "version"] {
                    if let Some(v) = flag(args, &format!("--{}", key)) {
                        s.push_str(&format!(", {} = {}", key, toml_str(v)));
                    }
                }
                s
            }
            (None, Some(path)) => format!("path = {}", toml_str(&path.replace('\\', "/"))),
            _ => return Err("give the package's source: `--git <url>` or `--path <folder>` (or `--rust <version>` for a Rust crate)".into()),
        };
        ("dependencies", format!("{} = {{ {} }}", name, source))
    };
    let path = dir.join(MANIFEST);
    let old = std::fs::read_to_string(&path).map_err(|e| format!("cannot read {}: {}", path.display(), e))?;
    let text = set_entry(&old, section, name, Some(&line));
    project::parse_manifest(&text).map_err(|e| format!("cannot add `{}`: {}", name, e))?;
    std::fs::write(&path, &text).map_err(|e| format!("cannot write {}: {}", path.display(), e))?;
    // Fetch now, so mistakes show up at once; undo the change if it fails.
    if let Err(e) = project::resolve(&dir, Mode::Fetch) {
        let _ = std::fs::write(&path, &old);
        return Err(e.into());
    }
    println!("added `{}` to [{}]", name, section);
    Ok(0)
}

fn remove(args: &[&str]) -> CliResult<i32> {
    let Some(name) = args.first() else { return Err("usage: utkal remove <name>".into()) };
    let dir = project_dir()?;
    let path = dir.join(MANIFEST);
    let old = std::fs::read_to_string(&path).map_err(|e| format!("cannot read {}: {}", path.display(), e))?;
    let mut text = old.clone();
    for section in ["dependencies", "rust-dependencies"] {
        text = set_entry(&text, section, name, None);
    }
    if text == old {
        return Err(format!("`{}` is not in {}", name, MANIFEST).into());
    }
    std::fs::write(&path, &text).map_err(|e| format!("cannot write {}: {}", path.display(), e))?;
    project::resolve(&dir, Mode::Fetch)?;
    println!("removed `{}`", name);
    Ok(0)
}

/// Sets (or with `None` removes) the one-line entry `name = ...` in `[section]`, keeping
/// the rest of the file (comments included) as it is.
fn set_entry(text: &str, section: &str, name: &str, line: Option<&str>) -> String {
    let mut lines: Vec<String> = text.lines().map(str::to_string).collect();
    let header = format!("[{}]", section);
    let is_entry = |l: &str| {
        let key = l.split('=').next().unwrap_or("").trim().trim_matches('"');
        key == name && l.contains('=')
    };
    match lines.iter().position(|l| l.trim() == header) {
        Some(start) => {
            let end = lines[start + 1..]
                .iter()
                .position(|l| l.trim_start().starts_with('['))
                .map_or(lines.len(), |i| start + 1 + i);
            match (lines[start + 1..end].iter().position(|l| is_entry(l)), line) {
                (Some(i), Some(new)) => lines[start + 1 + i] = new.to_string(),
                (Some(i), None) => {
                    lines.remove(start + 1 + i);
                }
                (None, Some(new)) => {
                    // After the last non-blank line of the section.
                    let mut at = end;
                    while at > start + 1 && lines[at - 1].trim().is_empty() {
                        at -= 1;
                    }
                    lines.insert(at, new.to_string());
                }
                (None, None) => {}
            }
        }
        None => {
            if let Some(new) = line {
                if lines.last().is_some_and(|l| !l.trim().is_empty()) {
                    lines.push(String::new());
                }
                lines.push(header);
                lines.push(new.to_string());
            }
        }
    }
    let mut out = lines.join("\n");
    out.push('\n');
    out
}

/// File names do not determine module membership. Prefer the conventional
/// main.kl for diagnostics, otherwise load the first source in the root.
fn main_file(dir: &Path) -> CliResult<PathBuf> {
    project::resolve(dir, Mode::Fetch)?;
    let src = dir.join("src");
    let mut paths = std::fs::read_dir(&src)?.map(|e| e.map(|x| x.path())).collect::<std::io::Result<Vec<_>>>()?;
    paths.retain(|p| p.is_file() && p.extension().is_some_and(|e| e == "kl"));
    paths.sort();
    let main = src.join("main.kl");
    if main.is_file() {
        return Ok(main);
    }
    paths.into_iter().next().ok_or_else(|| "no source files in src/".into())
}

/// Whether the project is a web app (`target = "web"`).
fn is_web(dir: &Path) -> CliResult<bool> {
    Ok(project::read_manifest(dir)?.target == project::Target::Web)
}

/// Fetches packages, then compiles `src/main.kl` to `target/<name>`, or for a web app to
/// `dist/` (returning its `index.html`).
fn build(dir: &Path) -> CliResult<PathBuf> {
    let manifest = project::read_manifest(dir)?;
    let main = main_file(dir)?;
    if manifest.target == project::Target::Web {
        return Ok(driver::build_web(&main, None)?.join("index.html"));
    }
    let target = dir.join("target");
    std::fs::create_dir_all(&target).map_err(|e| format!("cannot create {}: {}", target.display(), e))?;
    let exe = target.join(format!("{}{}", manifest.name, std::env::consts::EXE_SUFFIX));
    Ok(driver::build(&main, Some(exe))?)
}

fn run(args: &[&str]) -> CliResult<i32> {
    let dir = project_dir()?;
    if is_web(&dir)? {
        return Ok(driver::run_web(&main_file(&dir)?, false)?);
    }
    let exe = build(&dir)?;
    let status = Command::new(&exe).args(args).status().map_err(|e| format!("cannot run {}: {}", exe.display(), e))?;
    Ok(status.code().unwrap_or(1))
}

/// `utkal serve [--port <n>]`: serves the web app and builds it again on every change.
fn serve(args: &[&str]) -> CliResult<i32> {
    let dir = project_dir()?;
    if !is_web(&dir)? {
        return Err(
            format!("`utkal serve` is for web apps: add `target = \"web\"` to [package] in {}", MANIFEST).into()
        );
    }
    let port = match flag(args, "--port") {
        Some(p) => p.parse().map_err(|_| format!("`{}` is not a port number", p))?,
        None => 8080,
    };
    driver::web::serve(&main_file(&dir)?, None, port)?;
    Ok(0)
}

/// Updates the project's code for this Kalinga version, and its `kalinga = "..."` line.
/// The code's version is the one that line said before, so fixing twice changes nothing.
fn fix() -> CliResult<i32> {
    let dir = project_dir()?;
    let from = driver::fix::project_version(&dir);
    let mut unresolved = false;
    for folder in ["src", "tests"] {
        if dir.join(folder).is_dir() {
            let report = driver::fix::fix_path(&dir.join(folder), from)?;
            for (file, n) in &report.changed {
                println!("fixed {} place(s) in {}", n, file.display());
            }
            for e in &report.skipped {
                unresolved = true;
                eprintln!("manual review required:\n{}", e);
            }
        }
    }
    if unresolved {
        return Ok(1);
    }
    let path = dir.join(MANIFEST);
    let old = std::fs::read_to_string(&path).map_err(|e| format!("cannot read {}: {}", path.display(), e))?;
    let line = format!("kalinga = {}", toml_str(&language_version()));
    let text = set_entry(&old, "package", "kalinga", Some(&line));
    if text != old {
        std::fs::write(&path, &text).map_err(|e| format!("cannot write {}: {}", path.display(), e))?;
        println!("set {} in {}", line, MANIFEST);
    }
    Ok(0)
}

/// Formats `src/` and `tests/`; with `check`, lists the files that are not formatted and
/// fails if there are any.
fn fmt(check: bool) -> CliResult<i32> {
    let dir = project_dir()?;
    let mut code = 0;
    for folder in ["src", "tests"] {
        if !dir.join(folder).is_dir() {
            continue;
        }
        let report = driver::fmt::fmt_path(&dir.join(folder), check)?;
        for file in &report.changed {
            println!("{} {}", if check { "not formatted:" } else { "formatted" }, file.display());
        }
        for e in &report.failed {
            eprintln!("cannot format a file that is not valid Kalinga:\n{}", e);
        }
        if !report.failed.is_empty() || (check && !report.changed.is_empty()) {
            code = 1;
        }
    }
    Ok(code)
}

/// This compiler's language version, `major.minor` (`0.5`).
fn language_version() -> String {
    env!("CARGO_PKG_VERSION").rsplit_once('.').map_or(env!("CARGO_PKG_VERSION"), |(v, _)| v).to_string()
}

fn check() -> CliResult<i32> {
    let dir = project_dir()?;
    project::resolve(&dir, Mode::Fetch)?;
    let backend = if is_web(&dir)? { driver::Backend::Web } else { driver::Backend::Native };
    let mut checked = std::collections::HashSet::new();
    for path in driver::kl_files(&dir.join("src"))? {
        if checked.insert(path.parent().map(Path::to_path_buf)) {
            let source = std::fs::read_to_string(&path).map_err(|e| e.to_string())?;
            driver::check_for(&path.display().to_string(), &source, backend)?;
        }
    }
    if checked.is_empty() {
        return Err("no .kl files in src/".into());
    }
    println!("no errors");
    Ok(0)
}

/// Runs the `test fn`s of every file in `src/` and `tests/` that has some, and every other
/// `tests/*.kl` program (which passes when it exits with 0).
fn test() -> CliResult<i32> {
    let dir = project_dir()?;
    project::resolve(&dir, Mode::Fetch)?;
    let mut files = vec![];
    for folder in ["src", "tests"] {
        if dir.join(folder).is_dir() {
            files.extend(driver::kl_files(&dir.join(folder))?.into_iter().map(|f| (folder, f)));
        }
    }
    let web = is_web(&dir)?;
    let mut ran = 0;
    let mut failed = vec![];
    for (folder, file) in &files {
        let source = std::fs::read_to_string(file).map_err(|e| format!("cannot read {}: {}", file.display(), e))?;
        let shown = file.strip_prefix(&dir).unwrap_or(file).display().to_string();
        let ok = if driver::has_tests(&source) {
            println!("\n{}", shown);
            if web { run_web_file(file, true) } else { run_file(&dir, driver::build_tests(file))? }
        } else if *folder == "tests" {
            let ok = if web { run_web_file(file, false) } else { run_file(&dir, driver::build(file, None))? };
            let name = file.file_name().map_or(shown.clone(), |n| n.to_string_lossy().into_owned());
            println!("test {} ... {}", name, if ok { "ok" } else { "FAILED" });
            ok
        } else {
            continue;
        };
        ran += 1;
        if !ok {
            failed.push(shown);
        }
    }
    if ran == 0 {
        println!("no tests (write `test fn`s, or put programs in tests/*.kl)");
        return Ok(0);
    }
    println!("\n{} file(s) passed, {} failed", ran - failed.len(), failed.len());
    for f in &failed {
        println!("    {}", f);
    }
    Ok(if failed.is_empty() { 0 } else { 1 })
}

/// Runs a file of a web app with Node.js (its `test fn`s with `tests`); `true` when it
/// passed.
fn run_web_file(file: &Path, tests: bool) -> bool {
    match driver::run_web(file, tests) {
        Ok(code) => code == 0,
        Err(e) => {
            eprintln!("{}", e);
            false
        }
    }
}

/// Runs a built test program in the project folder; `true` when it passed.
fn run_file(dir: &Path, built: driver::Result<PathBuf>) -> CliResult<bool> {
    match built {
        Ok(exe) => {
            let status = Command::new(&exe)
                .current_dir(dir)
                .status()
                .map_err(|e| format!("cannot run {}: {}", exe.display(), e))?;
            Ok(status.success())
        }
        Err(e) => {
            eprintln!("{}", e);
            Ok(false)
        }
    }
}
