//! utkal projects end to end: path and git packages, the lock file, namespaces.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

/// A fresh folder for one test, with its own utkal cache.
fn workspace(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join("kalinga-tests").join("utkal").join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// The test's own package cache: `<workspace>/.home`.
fn home(dir: &Path) -> PathBuf {
    let ws = dir.ancestors().find(|a| a.parent().and_then(|p| p.file_name()).is_some_and(|n| n == "utkal")).unwrap();
    ws.join(".home")
}

fn utkal(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_utkal"))
        .args(args)
        .current_dir(dir)
        .env("UTKAL_HOME", home(dir))
        .output()
        .expect("failed to run utkal")
}

fn kalinga(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_kalinga"))
        .args(args)
        .current_dir(dir)
        .env("UTKAL_HOME", home(dir))
        .output()
        .expect("failed to run kalinga")
}

fn ok(out: &Output) -> String {
    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
    assert!(out.status.success(), "failed:\n{}\n{}", stdout, String::from_utf8_lossy(&out.stderr));
    stdout
}

fn fails(out: &Output) -> String {
    assert!(!out.status.success(), "should have failed:\n{}", String::from_utf8_lossy(&out.stdout));
    String::from_utf8_lossy(&out.stderr).to_string()
}

fn write(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

fn git(dir: &Path, args: &[&str]) {
    let out = Command::new("git")
        .args(["-c", "user.name=test", "-c", "user.email=test@example.com", "-c", "core.autocrlf=false"])
        .args(args)
        .current_dir(dir)
        .output()
        .expect("git");
    assert!(out.status.success(), "git {:?}: {}", args, String::from_utf8_lossy(&out.stderr));
}

#[test]
fn new_build_run_and_test() {
    let ws = workspace("new");
    ok(&utkal(&ws, &["new", "hello"]));
    let app = ws.join("hello");
    assert!(app.join("utkal.toml").is_file() && app.join("src/main.kl").is_file());
    assert_eq!(ok(&utkal(&app, &["run"])).trim(), "Hello from Kalinga!");
    assert!(app.join("target").join(format!("hello{}", std::env::consts::EXE_SUFFIX)).is_file());

    ok(&utkal(&ws, &["new", "greeter", "--lib"]));
    let lib = ws.join("greeter");
    let out = ok(&utkal(&lib, &["test"]));
    assert!(out.contains("test greets_by_name ... ok"), "{}", out);
    // A `tests/*.kl` program without `test fn`s passes when it exits with 0.
    write(&lib.join("tests/broken.kl"), "fn main() -> Result<void, str> {\n    return Err(\"nope\")\n}\n");
    let out = utkal(&lib, &["test"]);
    assert!(String::from_utf8_lossy(&out.stdout).contains("test broken.kl ... FAILED"));
    assert!(!out.status.success());
}

#[test]
fn web_projects() {
    let ws = workspace("web");
    let out = ok(&utkal(&ws, &["new", "site", "--web"]));
    assert!(out.contains("utkal serve"), "{}", out);
    let app = ws.join("site");
    let manifest = std::fs::read_to_string(app.join("utkal.toml")).unwrap();
    assert!(manifest.contains("target = \"web\"") && manifest.contains("styles = [\"styles.css\"]"), "{}", manifest);
    ok(&utkal(&app, &["check"]));
    ok(&utkal(&app, &["build"]));
    let page = std::fs::read_to_string(app.join("dist/index.html")).unwrap();
    assert!(page.contains("<link rel=\"stylesheet\" href=\"styles.css\">") && page.contains("app.js"), "{}", page);
    assert!(app.join("dist/styles.css").is_file() && app.join("dist/app.js").is_file());
    assert!(!page.contains("__kalinga"), "only `serve` adds the reload script");
    ok(&utkal(&app, &["run"]));

    // `kalinga` follows the project's target without `--web`.
    std::fs::remove_dir_all(app.join("dist")).unwrap();
    ok(&kalinga(&app, &["build", "src/main.kl"]));
    assert!(app.join("dist/index.html").is_file(), "a project's web build goes to its own dist/");

    // Tests run with Node.js, on the stand-in page.
    write(
        &app.join("tests/page.kl"),
        "import std.web\n\ntest fn makes_a_button() {\n    b = web.Document.app().append(web.Document.create(web.Tag.Button))\n    b.set_text(\"Go\")\n    assert_eq(web.Document.app().html(), \"<div id=\\\"app\\\"><button>Go</button></div>\")\n}\n",
    );
    let out = ok(&utkal(&app, &["test"]));
    assert!(out.contains("test makes_a_button ... ok"), "{}", out);

    // A web app cannot use what a browser lacks; `check` says so.
    let main = std::fs::read_to_string(app.join("src/main.kl")).unwrap();
    write(&app.join("src/main.kl"), &format!("import std.fs\n{}", main));
    assert!(fails(&utkal(&app, &["check"])).contains("web build"));
    write(&app.join("src/main.kl"), &main);

    // Listed styles must exist, and keep their folder in the build.
    write(&app.join("styles/extra.css"), "p { color: red; }\n");
    write(&app.join("utkal.toml"), &manifest.replace("[\"styles.css\"]", "[\"styles.css\", \"styles/extra.css\"]"));
    ok(&utkal(&app, &["build"]));
    assert!(app.join("dist/styles/extra.css").is_file());
    write(&app.join("utkal.toml"), &manifest.replace("styles.css", "missing.css"));
    assert!(fails(&utkal(&app, &["build"])).contains("missing.css"));
    write(&app.join("utkal.toml"), &manifest.replace("\"web\"", "\"phone\""));
    assert!(fails(&utkal(&app, &["build"])).contains("`target` must be"));
    write(&app.join("utkal.toml"), &manifest);

    // `utkal serve` serves the build and reloads it on changes.
    let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let mut server = Command::new(env!("CARGO_BIN_EXE_utkal"))
        .args(["serve", "--port", &port.to_string()])
        .current_dir(&app)
        .env("UTKAL_HOME", home(&app))
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .unwrap();
    let get = |path: &str| -> Option<String> {
        use std::io::{Read, Write};
        let mut s = std::net::TcpStream::connect(("127.0.0.1", port)).ok()?;
        write!(s, "GET {} HTTP/1.1\r\nHost: localhost\r\n\r\n", path).ok()?;
        let mut text = String::new();
        s.read_to_string(&mut text).ok()?;
        Some(text)
    };
    let mut page = None;
    for _ in 0..100 {
        page = get("/");
        if page.is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    let served = (page, get("/styles.css"), get("/items/3"));
    let _ = server.kill();
    let _ = server.wait();
    let (page, css, route) = served;
    let page = page.expect("utkal serve did not answer");
    assert!(page.starts_with("HTTP/1.1 200 OK") && page.contains("/__kalinga/version"), "{}", page);
    assert!(css.unwrap().contains("text/css"));
    assert!(route.unwrap().contains("<div id=\"app\">"), "an app's own paths get the page");
}

#[test]
fn path_packages_and_namespaces() {
    let ws = workspace("paths");
    ok(&utkal(&ws, &["new", "geo", "--lib"]));
    write(
        &ws.join("geo/src/lib.kl"),
        "public struct Point {\n    x: int\n    y: int\n}\n\npublic fn origin() -> Point {\n    return Point(0, 0)\n}\n\npublic fn describe(p: Point) -> str {\n    return \"geo point {p.x},{p.y}\"\n}\n",
    );
    write(&ws.join("geo/src/extra.kl"), "public fn extra() -> str {\n    return \"extra\"\n}\n");
    ok(&utkal(&ws, &["new", "pixels", "--lib"]));
    write(
        &ws.join("pixels/src/lib.kl"),
        "public struct Point {\n    px: float\n}\n\npublic fn describe(p: Point) -> str {\n    return \"pixel {p.px}\"\n}\n",
    );
    ok(&utkal(&ws, &["new", "app"]));
    let app = ws.join("app");
    ok(&utkal(&app, &["add", "geo", "--path", "../geo"]));
    ok(&utkal(&app, &["add", "pixels", "--path", "../pixels"]));
    let manifest = std::fs::read_to_string(app.join("utkal.toml")).unwrap();
    assert!(manifest.contains("geo = { path = \"../geo\" }"), "{}", manifest);
    assert!(!app.join("utkal.lock").exists(), "path packages need no lock file");

    // Three `Point`s and two `describe`s: the project's own, plus one per package via `as`.
    write(
        &app.join("src/main.kl"),
        r#"import geo
import pixels as px

struct Point {
    label: str
}

fn describe(p: Point) -> str {
    return "mine {p.label}"
}

fn main() {
    a: geo.Point = geo.Point(1, 2)
    b = px.Point(0.5)
    println(geo.describe(a), px.describe(b), describe(Point("x")), geo.origin().x, geo.extra())
}
"#,
    );
    assert_eq!(ok(&utkal(&app, &["run"])).trim(), "geo point 1,2 pixel 0.5 mine x 0 extra");
    // The compiler finds the project on its own (this is what editors run).
    ok(&kalinga(&app, &["check", "src/main.kl"]));

    // A name two plain imports both define is an error that suggests `as`.
    write(&app.join("src/main.kl"), "import geo\nimport pixels\n\nfn main() {\n    println(describe(origin()))\n}\n");
    let err = fails(&utkal(&app, &["build"]));
    assert!(err.contains("qualified name"), "{err}");

    // Error messages name package types as `package.Name`.
    write(
        &app.join("src/main.kl"),
        "import geo\nimport pixels as px\n\nfn main() {\n    p: geo.Point = px.Point(1.0)\n}\n",
    );
    let err = fails(&utkal(&app, &["build"]));
    assert!(err.contains("pixels.Point"), "{}", err);

    write(&app.join("src/main.kl"), "import geo as g\n\nfn main() {\n    println(g.nothing())\n}\n");
    assert!(fails(&utkal(&app, &["build"])).contains("module `geo` has no `nothing`"));
    write(&app.join("src/main.kl"), "import missing\n\nfn main() {\n}\n");
    assert!(fails(&utkal(&app, &["build"])).contains("unknown package `missing`"));

    ok(&utkal(&app, &["remove", "pixels"]));
    assert!(!std::fs::read_to_string(app.join("utkal.toml")).unwrap().contains("pixels"));
}

#[test]
fn git_packages_versions_and_lock() {
    let ws = workspace("git");
    // A library with two tagged releases.
    ok(&utkal(&ws, &["new", "mathx", "--lib"]));
    let lib = ws.join("mathx");
    write(&lib.join("src/lib.kl"), "public fn mathx_version() -> str {\n    return \"0.1.0\"\n}\n");
    git(&lib, &["init", "-q"]);
    git(&lib, &["add", "-A"]);
    git(&lib, &["commit", "-qm", "first"]);
    git(&lib, &["tag", "v0.1.0"]);
    write(&lib.join("src/lib.kl"), "public fn mathx_version() -> str {\n    return \"0.1.5\"\n}\n");
    git(&lib, &["commit", "-qam", "fix"]);
    git(&lib, &["tag", "v0.1.5"]);
    write(&lib.join("src/lib.kl"), "public fn mathx_version() -> str {\n    return \"0.2.0\"\n}\n");
    git(&lib, &["commit", "-qam", "breaking"]);
    git(&lib, &["tag", "v0.2.0"]);
    let url = lib.display().to_string();

    ok(&utkal(&ws, &["new", "app"]));
    let app = ws.join("app");
    write(&app.join("src/main.kl"), "import mathx\n\nfn main() {\n    println(mathx.mathx_version())\n}\n");
    ok(&utkal(&app, &["add", "mathx", "--git", &url, "--version", "0.1"]));
    assert_eq!(ok(&utkal(&app, &["run"])).trim(), "0.1.5", "newest 0.1.x");
    let lock = std::fs::read_to_string(app.join("utkal.lock")).unwrap();
    assert!(lock.contains("name = \"mathx\"") && lock.contains("commit = "), "{}", lock);

    // A new matching release does not change the build until `utkal update`.
    write(&lib.join("src/lib.kl"), "public fn mathx_version() -> str {\n    return \"0.1.9\"\n}\n");
    git(&lib, &["commit", "-qam", "another fix"]);
    git(&lib, &["tag", "v0.1.9"]);
    assert_eq!(ok(&utkal(&app, &["run"])).trim(), "0.1.5", "the lock file pins the commit");
    ok(&utkal(&app, &["update"]));
    assert_eq!(ok(&utkal(&app, &["run"])).trim(), "0.1.9");

    // Exact tags.
    ok(&utkal(&app, &["add", "mathx", "--git", &url, "--tag", "v0.2.0"]));
    assert_eq!(ok(&utkal(&app, &["run"])).trim(), "0.2.0");

    // Two packages asking for incompatible versions.
    ok(&utkal(&ws, &["new", "helper", "--lib"]));
    let helper = ws.join("helper");
    ok(&utkal(&helper, &["add", "mathx", "--git", &url, "--version", "0.1"]));
    let err = fails(&utkal(&app, &["add", "helper", "--path", "../helper"]));
    assert!(
        err.contains("package `mathx` is required as") && err.contains("by `app`") && err.contains("by `helper`"),
        "{}",
        err
    );
    assert!(!std::fs::read_to_string(app.join("utkal.toml")).unwrap().contains("helper"), "a failed add is undone");
    // ...and compatible ones: tag v0.1.5 satisfies helper's "0.1".
    ok(&utkal(&app, &["add", "mathx", "--git", &url, "--tag", "v0.1.5"]));
    ok(&utkal(&app, &["add", "helper", "--path", "../helper"]));
    assert_eq!(ok(&utkal(&app, &["run"])).trim(), "0.1.5");

    // No release matches.
    let err = fails(&utkal(&app, &["add", "mathx", "--git", &url, "--version", "3"]));
    assert!(err.contains("no tag matches version `3`"), "{}", err);
    assert!(std::fs::read_to_string(app.join("utkal.toml")).unwrap().contains("tag = \"v0.1.5\""));
}

#[test]
fn imports_outside_a_project() {
    let ws = workspace("outside");
    write(&ws.join("main.kl"), "import mathx\n\nfn main() {\n}\n");
    let err = fails(&kalinga(&ws, &["check", "main.kl"]));
    assert!(err.contains("unknown package `mathx`") && err.contains("utkal.toml"), "{}", err);
}

/// Needs crates.io access: `[rust-dependencies]` are usable without `use crate`.
#[test]
#[ignore]
fn rust_dependencies_from_the_manifest() {
    let ws = workspace("rustdeps");
    ok(&utkal(&ws, &["new", "dice"]));
    let app = ws.join("dice");
    ok(&utkal(&app, &["add", "fastrand", "--rust", "2"]));
    write(
        &app.join("src/main.kl"),
        "extern fn roll() -> int = rust { fastrand::i64(1..=6) }\n\nfn main() {\n    r = roll()\n    println(r >= 1 && r <= 6)\n}\n",
    );
    assert_eq!(ok(&utkal(&app, &["run"])).trim(), "true");
}

#[test]
fn fix_updates_0_4_code_once() {
    let ws = workspace("fix");
    ok(&utkal(&ws, &["new", "old"]));
    let app = ws.join("old");
    // This compiler's language version, `major.minor`.
    let version = env!("CARGO_PKG_VERSION").rsplit_once('.').map(|(v, _)| v.to_string()).unwrap();
    let current = format!("kalinga = \"{}\"", version);
    let manifest = std::fs::read_to_string(app.join("utkal.toml")).unwrap();
    assert!(manifest.contains(&current), "{}", manifest);
    write(&app.join("utkal.toml"), &manifest.replace(&current, "kalinga = \"0.4\""));
    write(&app.join("src/main.kl"), "fn main() {\n    print(\"a\")\n}\n");
    ok(&utkal(&app, &["fix"]));
    assert_eq!(std::fs::read_to_string(app.join("src/main.kl")).unwrap(), "fn main() {\n    println(\"a\")\n}\n");
    assert!(std::fs::read_to_string(app.join("utkal.toml")).unwrap().contains(&current));
    // Now current code: a `print` added afterwards is meant, and a second fix leaves it.
    write(&app.join("src/main.kl"), "fn main() {\n    print(\"a\")\n}\n");
    ok(&utkal(&app, &["fix"]));
    assert_eq!(std::fs::read_to_string(app.join("src/main.kl")).unwrap(), "fn main() {\n    print(\"a\")\n}\n");
}

#[test]
fn directory_modules() {
    let dir = workspace("modules");
    write(&dir.join("utkal.toml"), "[package]\nname = \"test-shop\"\nversion = \"0.1.0\"\n");
    let src = dir.join("src");
    let main = src.join("main.kl");
    write(&src.join("users/types.kl"), "public struct User { id: int }\nprivate fn next() -> int { return 7 }\n");
    write(&src.join("users/service.kl"), "public fn create() -> User { return User(next()) }\n");
    write(&src.join("admin/users/types.kl"), "public struct User { name: str }\n");
    write(&src.join("unreachable/fault.kl"), "bad syntax");
    write(
        &main,
        "import test_shop.users\nimport test_shop.admin.users as staff\nfn main() {\n    a: users.User = users.create()\n    println(a.id, staff.User(\"Ali\").name)\n}\n",
    );
    assert_eq!(ok(&utkal(&dir, &["run"])).trim(), "7 Ali");
    std::fs::rename(&main, src.join("start.kl")).unwrap();
    assert_eq!(ok(&utkal(&dir, &["run"])).trim(), "7 Ali");
    std::fs::rename(src.join("start.kl"), &main).unwrap();
    std::fs::rename(src.join("users/types.kl"), src.join("users/renamed.kl")).unwrap();
    ok(&kalinga(&dir, &["check", "src/main.kl", "--web"]));
    write(&src.join("unreachable/fault.kl"), "fn unused() {}\n");
    for (text, want) in [
        ("import test_shop.users\nfn main() { println(users.next()) }", "private to module"),
        ("import test_shop.users\nfn main() { println(next()) }", "qualified name"),
        ("import test_shop.users\nimport test_shop.admin.users", "duplicate module alias"),
        ("import test_shop.users\nfn users() {}", "conflicts with a declaration"),
        ("import test_shop.users as _", "invalid module alias"),
        ("import test_shop.missing", "available directories"),
        ("import \"users/types.kl\"", "kalinga fix"),
        ("struct Secret { id: int }\npublic fn leak() -> [Secret] { return [] }", "exposes private type"),
    ] {
        write(&main, text);
        let err = fails(&utkal(&dir, &["check"]));
        assert!(err.contains(want), "{err}");
    }
    write(&main, "import test_shop.users\nfn main() {}");
    write(&src.join("users/service.kl"), "import test_shop\n");
    let err = fails(&utkal(&dir, &["check"]));
    assert!(err.contains("test_shop.users → test_shop → test_shop.users"), "{err}");
}

#[test]
fn module_fix_and_library_without_entry_file() {
    let dir = workspace("directory-lib");
    write(&dir.join("utkal.toml"), "[package]\nname = \"shared\"\nversion = \"0.1.0\"\n");
    let src = dir.join("src");
    write(&src.join("helpers.kl"), "private fn value() -> int { return 12 }\n");
    let file = src.join("api.kl");
    write(
        &file,
        "import \"helpers.kl\"\nimport \"std/json\"\npublic fn data() -> str { return Json.from_int(value()).as_str() }\n",
    );
    ok(&kalinga(&dir, &["fix", "src", "--from", "0.8"]));
    let fixed = std::fs::read_to_string(&file).unwrap();
    assert!(
        fixed.contains("import std.json") && fixed.contains("json.Json.from_int") && !fixed.contains("helpers.kl"),
        "{fixed}"
    );
    ok(&utkal(&dir, &["check"]));
    write(&dir.join("tests/data.kl"), "import shared\ntest fn data() { assert_eq(shared.data(), \"12\") }\n");
    ok(&utkal(&dir, &["test"]));
}
