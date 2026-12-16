# 18. Packages with utkal

`utkal` is Kalinga's package manager. It creates projects, downloads the Kalinga packages a
project uses (from git repositories or folders), pins their versions, and builds, runs and
tests the project. It is installed next to `kalinga` (see [24. Tooling](24-tooling.md)).

## A new project

```bash
utkal new space-game
cd space-game
utkal run
```

```text
Hello from Kalinga!
```

`utkal new` creates:

```text
space-game/
├── utkal.toml       the project's manifest
├── .gitignore       ignores target/
└── src/
    └── main.kl      fn main() { ... }
```

`utkal new mylib --lib` creates a library instead: `src/lib.kl` (a starter file whose exports callers see when
they import it) and `tests/greet.kl`. `utkal new site --web` creates a web app: a page in
`src/main.kl` and `styles.css` (see [29. Web](29-web.md#web-projects)).

## utkal.toml

```toml
[package]
name = "space-game"
version = "0.1.0"
kalinga = "0.5"

[dependencies]
mathx = { git = "https://github.com/someone/mathx", version = "0.4" }
shared = { path = "../shared" }

[rust-dependencies]
fastrand = "2"
macroquad = { version = "0.4", features = ["audio"] }
```

| Section | Meaning |
|---|---|
| `[package]` | the project's name (letters, digits, `-`, `_`) and version; for a web app also `target = "web"` and `styles = [...]` |
| `[dependencies]` | Kalinga packages, from a `git` repository or a `path` on disk |
| `[rust-dependencies]` | crates.io crates for the project's Rust code; no `use crate` lines needed |

A git dependency can say which commit to use in one of four ways:

| Key | Picks |
|---|---|
| `version = "0.4"` | the newest tag matching the requirement: `v0.4.0`…`v0.4.x` (Cargo's rules: `"1.2"` = `^1.2`, `"~1.2.3"`, `"=1.0.0"`, `">=0.3"`, `"*"`) |
| `tag = "v0.4.2"` | exactly that tag |
| `branch = "main"` | the newest commit on the branch |
| `rev = "a1b2c3d"` | exactly that commit |
| (none) | the repository's default branch |

Tags look like `v1.2.3` or `1.2.3`.

## Adding and removing packages

`utkal add` edits `utkal.toml` and downloads the package right away (a mistake is reported
and the edit undone):

```bash
utkal add mathx --git https://github.com/someone/mathx --version 0.4
utkal add shared --path ../shared
utkal add fastrand --rust 2
utkal add macroquad --rust 0.4 --features audio
utkal remove shared
```

## Using a package

A dependency named `mathx` has root module `mathx`. Its public declarations
come from all direct source files in its `src/` directory. Use a dotted path
for a subdirectory. A hyphen in a package name becomes an underscore in code.

```kalinga
import mathx
import mathx.noise as noise

fn main() {
    v = mathx.Vec2(3.0, 4.0)
    println(v.length(), noise.perlin(0.5, 0.5))
}
```

## Namespaces: `import ... as`

Each file can give a module its own local alias. Two dependencies can both
export `Point`. Write `import graphics as gfx` and `import mathx`, then use
`gfx.Point` and `mathx.Point`. See [Modules](17-modules.md).

## Versions and utkal.lock

The first build picks a commit for every git package and writes it to `utkal.lock`:

```toml
[[package]]
name = "mathx"
source = "git https://github.com/someone/mathx version 0.4"
commit = "dedceb4f1e2302f9d6024003663629a0654a07c1"
```

Later builds use exactly those commits, so the project builds the same way on every
machine and next year. Commit `utkal.lock` together with `utkal.toml`.

```bash
utkal update      # pick the newest allowed versions and rewrite utkal.lock
```

Packages can depend on other packages. Each package is used in **one** version per
project; if two packages ask for incompatible versions, utkal names both:

```text
package `mathx` is required as `git https://github.com/someone/mathx version 0.2` by `app` but as `git https://github.com/someone/mathx tag v0.1.0` by `helper`; make them agree
```

Downloaded packages are kept in `~/.utkal/cache` (set `UTKAL_HOME` to move it), one copy per
commit, shared by all projects.

## Building, running and testing

| Command | Does |
|---|---|
| `utkal build` | downloads what is missing, compiles the root module to `target/<name>` (`.exe` on Windows) |
| `utkal run [args...]` | builds, then runs with the arguments |
| `utkal serve [--port n]` | for a web app: serves it at `http://localhost:8080`, building again on every change |
| `utkal check` | checks all source modules |
| `utkal test` | runs the `test fn`s in `src/` and `tests/` (see [Testing](24-tooling.md#testing)), and every other `tests/*.kl` program, which passes when it exits with code 0 |
| `utkal update` | refreshes `utkal.lock` |

`utkal new --lib` starts `tests/greet.kl` with a test:

```kalinga
import mylib

test fn greets_by_name() {
    assert_eq(mylib.greet("utkal"), "Hello, utkal!")
}
```

```text
tests/greet.kl
running 1 test
test greets_by_name ... ok

test result: ok. 1 passed; 0 failed

1 file(s) passed, 0 failed
```

`kalinga run`, `kalinga check` and the VS Code extension also find the nearest
`utkal.toml` above a file, so packages work there too once `utkal build` has downloaded
them.

## Rust dependencies

Crates in `[rust-dependencies]` are available to the project's Rust code (`use rust` files
and `= rust { ... }` bodies) without a `use crate` line:

```kalinga
extern fn roll() -> int = rust { fastrand::i64(1..=6) }

fn main() {
    println(roll())
}
```

The crates of the project and of all its packages, plus any `use crate` lines, are merged:
compatible versions (`"0.4"` and `"0.4.16"`) become the higher one and features are
combined; incompatible versions (`"0.3"` and `"0.4"`) are an error.

## Publishing a package

There is no central registry yet: a package is a git repository with a `utkal.toml` and a
source files in `src/`. Push it, tag releases as `v0.1.0`, `v0.2.0`, ..., and others add it with
`utkal add name --git <url> --version 0.1`.

---

Previous: [17. Modules](17-modules.md) · Next: [19. Rust Interop](19-rust-interop.md)
