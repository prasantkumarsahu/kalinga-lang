# Changelog

## Unreleased

### Breaking changes
- A source directory now forms a module. Use dotted imports such as
  `import std.json` and `import shop.users as u`. Siblings share declarations,
  and outside callers see only `public` exports. Run `kalinga fix` and review
  [the module migration guide](docs/17-modules.md#migrating).

### Standard library
- **`std.http`** adds native HTTP and HTTPS listeners, method routing and named path parameters.
- **`std/json`**: reads and writes JSON, natively and on the web.
  `doc.get("user")?.get("name")?.as_text()`, with errors that say the line and
  column. See [Standard Library](docs/15-standard-library.md#json-stdjson).
- **`std/http`**: `Http.get`, `Http.post` and `Http.send` in native programs too, over HTTPS
  as well. The first build downloads a crate. `std/web` now takes its `Http`, `Method` and
  `Response` from here. See [Standard Library](docs/15-standard-library.md#http-stdhttp).

### Changed
- `Response.headers` is a `{str: str}` map by lowercase name; it was an opaque `JsHeaders`.

### Fixed
- Reading one item of an array, map or string in a field (`self.items[i]`), a slice of it
  or its `len` copied all of it each time, which made loops over a class's own array very
  slow.
- In a web build, values in generic code print as they do natively: `2.0` instead of `2`
  and `(1, 2.0)` instead of `[1, 2]`, in generic functions, classes, structs, enums and
  methods.

## 0.8.0

**Filling the gaps.** Optional chaining, tuples in `match`, generic classes that inherit, and
async methods.

### Breaking
- `x?.y` is now optional chaining (below). It used to mean `(x?).y`, which returns `none`
  or the error from the whole function. Run `kalinga fix src/` (or `utkal fix`) to write
  the old meaning as `(x?).y`.

### Language
- **Optional chaining**: `p?.name`, `p?.greet()` and `pair?.0` read or call through an
  optional, and give `none` when it is `none`. See
  [Optionals](docs/07-optionals.md#chaining-ab).
- **Tuples in `match`**: `match (a, b) { (0, _) => ..., (n, true) => ... }`, with variants,
  literals, names and nested tuples as parts. Missing cases and arms that can never run
  are errors. See [Enums and match](docs/08-enums-and-match.md#matching-tuples).
- **Generic classes with inheritance**: `class Loud<T: Show> : Shelf<T>` and
  `class Numbers : Shelf<int>` extend a generic class, and a generic class can implement
  interfaces (`class Shelf<T> : Store<T>`), be `abstract`, and list `Show`, `Eq` and `Ord`.
  See [Generics](docs/13-generics.md#inheritance-and-interfaces).
- **Methods with type parameters**, in classes and interfaces:
  `fn map<R>(f: fn(T) -> R) -> [R]`. See
  [Generics](docs/13-generics.md#methods-with-type-parameters).
- **Async methods**: `async fn` in classes, structs and interfaces, not just `static async fn`.
  They can be abstract and overridden, and an interface can give one a body. See
  [Async](docs/21-async.md#async-methods).
- The type arguments of a call are also learnt from an object's base classes and
  interfaces: a `Numbers` given to `fn dump<T>(s: Store<T>)` says that `T` is `int`.
- `.` on an optional is an error that suggests `?.`.

### Fixed
- A generic class that does not use its type parameter in a field compiles.

### Editor
- Completion after `?.`, and a `matcht` snippet for matching a tuple.
- Completion offers `async fn` in classes and structs, and hover shows `async` methods.

## 0.7.2

**The website.** Kalinga now has a home page, with the book, live examples and downloads.
The language and the tools are unchanged from 0.7.1.

### Website
- **[kalinga-lang.prasantkumarsahu.com](https://kalinga-lang.prasantkumarsahu.com)**: the book (every chapter of `docs/`, with
  a chapter list, "on this page" links and search), live examples running in the page,
  downloads for each system and this changelog. It is built by a site generator written in
  Kalinga (`site/`), and its search box and Copy buttons are Kalinga compiled for the web
  (`site/script`). `.github/workflows/site.yml` publishes it to GitHub Pages; a broken
  link in the docs stops the build.
- New example [`examples/web/todo/main.kl`](examples/web/todo/main.kl): a to-do list with
  `std/web` and `std/reactive`.
- VS Code extension 0.7.6: links to the website.

## 0.7.1

**Kalinga for the web.** Programs can now be compiled to JavaScript and run in a browser
(or under Node.js), alongside native builds. Nothing changes for existing code. See
[29. Web](docs/29-web.md).

### Web builds
- **JavaScript backend**: `kalinga run --web` and `test --web` run a program under Node.js,
  `emit --web` prints the JavaScript, and `build --web` writes `dist/` with `index.html`,
  `app.js` and the program's `.css` files. The rules stay the same as native: ints stop
  outside ±2^53 with the overflow error, values are copied, maps iterate sorted, printing
  matches, runtime errors give the same messages and exit 101, and seeded `Random` gives
  the same numbers. Only the code reachable from `main` (or the tests) is written out.
- **What a browser lacks is a compile error** in a web build: threads, channels, `Shared`,
  `par_map`, `input()`, `import "std/fs"` and `"std/game"`, `use rust`, `use crate` and
  Rust externs. See [What a web build leaves out](docs/29-web.md#what-a-web-build-leaves-out).
- **`extern fn ... = js { ... }`** gives a function a JavaScript body; `extern type` works
  for JavaScript objects. See [Your own JavaScript](docs/29-web.md#your-own-javascript).
- **The target is detected**: a project's `target`, or else a file that imports `std/web`,
  makes `kalinga run`, `test`, `build`, `emit` and `check` build for the web without `--web`.
- **`kalinga serve file.kl [--port n]`** serves the page on localhost, rebuilds on every
  change and reloads the open page; build errors show in the page.

### std/web
- New standard module for the page: elements, events, timers and animation frames, HTTP,
  storage, the address and history, and the window. It is small and stands alone; add
  [`std/reactive`](docs/28-reactive.md) for values that update the page.
- Fixed lists are enums, so the editor completes them: `Tag`, `EventKind`, `Key`,
  `MouseButton`, `InputType` and `Method` (`el.on(EventKind.Click, ...)`,
  `Document.create(Tag.Div)`, `Document.input(InputType.Email)`), each with `Other(...)`
  where the browser allows any name.
- Example: [examples/web/counter/main.kl](examples/web/counter/main.kl).

### utkal
- `utkal.toml` takes `target = "web"` and `styles = ["styles.css"]`. `utkal new --web`
  creates a web app; `utkal build`, `run`, `test` and `check` follow the target. Builds go
  to the project's `dist/`.
- **`utkal serve [--port n]`** serves the project with live reload.

### Editor (VS Code extension 0.7.5)
- Errors follow the file's target while typing ("not available in a web build"), and the
  status bar says `web` or `native`, with the reason.
- New commands: **Build for Web**, **Serve Web App** (opens the page in VS Code's Simple
  Browser, reloading it on save; also the globe button of a web file) and **Show Generated
  JavaScript**; setting `kalinga.webPort`.
- Inside a utkal project, Run, Run Tests, Build and Serve work on the whole project with
  `utkal run`, `utkal test`, `utkal build` and `utkal serve`; setting `kalinga.utkalPath`.
  The commands are now called **Run File or Project**, **Run Tests** and **Build**.
- Where an enum is wanted (`el.on(|)`, `Document.create(|)`) completion offers its
  variants first, written in full; completion inside a call's arguments works while the
  call is still missing some.
- `js { }` bodies are highlighted as JavaScript; snippets `webapp`, `on`, `elem`, `signal`,
  `computed`, `effect` and `externjs`; `utkal.toml` hints for `target` and `styles`.

### Fixes
- `std/reactive`'s doc comments no longer use `let`.

## 0.7.0

**Breaking: fixed by default.** Code written for 0.6 needs `kalinga fix` (below); after
that it compiles and does the same thing.

### Breaking: fixed by default
- No keyword means fixed, `var` means changeable, for locals, fields and type members.
  `let` and `const` are removed (they are errors that say what to write).
- `name = value` declares a fixed variable when no `name` is visible (otherwise it changes
  that one); `name: T = value` always declares; `var name = value` as before.
  `(a, b) = pair` takes a tuple apart. See [Basics](docs/02-basics.md#variables).
- `if p = opt { }` and `while p = opt { }` replace `if let` and `while let`; `=` in a
  condition always unwraps, so `if x = 5` is an error that suggests `==`.
- **Fields are fixed unless `var`**: a fixed field is set by its default or in its own
  class's `init`, never in methods, subclasses or outside code; struct fields are set when
  the struct is built. `private(set)` needs `var`. See
  [Classes](docs/09-classes.md#fixed-and-var-fields).
- `static NAME: T = v` (fixed) and top-level `NAME: T = v` replace `const`. `static`, `static
  var` and top-level values are set at compile time: a constant expression (literals,
  operators, other static values, `none`, array / map / tuple literals, enum variants and
  struct values), never a call or a class object.
- New warning: a variable that is never used, with "did you mean `total`?" when a misspelt
  assignment (`totl = total + 1`) declared it.
- To update code, run `kalinga fix src/` (or `utkal fix`): it removes `let`, turns a `let`
  that hid another variable into `var`, rewrites `if let` / `while let` and `const`, adds
  `var` to `private(set)` fields and to every field the code changes. All examples, the
  standard modules and the docs were migrated with it.

### Language
- **Default methods in interfaces**: an interface method may have a body; classes get it
  unless they write `override fn`. See [Interfaces](docs/11-interfaces.md#default-methods).
- **Printing objects**: `class Dog : Show` gives objects a printed form generated from the
  fields (`Dog(name: Rex, age: 3)`), used by `println`, `str`, `"{...}"` and `T: Show`;
  `override fn as_str() -> str` changes it. See [Classes](docs/09-classes.md#printing-objects-show).
- **Comparing objects**: `: Eq` gives `==` / `contains` / `assert_eq` through a generated
  `equals(other)`, `: Ord` gives `<` / `sort` through `compare(other)`; both can be
  overridden. See [Classes](docs/09-classes.md#comparing-objects-eq-and-ord).
- **Structs** may list `Show`, `Eq` and `Ord` (`struct Version : Ord`). See
  [Structs](docs/14-structs-and-operators.md#show-eq-and-ord).
- **`private(set)` fields**: readable everywhere, changed only inside their class or struct.
- **Attributes and warnings**: `#[deprecated("use g")]` before a declaration makes every
  use a warning; warnings do not stop the build. See
  [Functions](docs/04-functions.md#deprecating-a-function).
- A program's own type named `Show`, `Eq` or `Ord` still means that type after `:`.

### Editor (VS Code extension 0.7.0)
- Highlighting, snippets (`ifopt`, `ifas`, ...), completion and hover follow the new rules:
  `var` and `static` fields, no `let` or `const`. Fixed fields and values are read-only
  semantic tokens, and a quick fix "Make it `var`" answers "cannot change `x`: it is fixed".
- Uses of deprecated code are struck-through warnings; hover shows the deprecation note
  and `private(set)`. Completion lists generated `as_str`, `equals`, `compare` and
  interface default methods. `#[...]` and `private(set)` are highlighted.
- Semantic highlighting: the language server colours each name by what it is (parameter,
  fixed or `var` variable, property, method, class, struct, interface, enum, variant,
  constant, built-in), and the grammar colours plain variables and parameters before it
  answers.
- Code inside a string's `{...}` is coloured as code (braces marked, names and bracket
  pairs coloured), and
  hover, go-to-definition and rename find names there instead of a later name with the
  same spelling.

### Fixes
- Completion no longer crashes on a `match` header broken over lines.

## 0.6.1

Fixes only: no new syntax, nothing that changes what working code does.

### Fixes
- `kalinga fmt` no longer refuses a file when it re-indents a line holding an interpolated
  string ("the formatter would change the program").

### Editor (VS Code extension 0.6.3)
- `import "` offers the project's own `.kl` files (and those in folders below), before the
  standard modules and packages; the list opens as you type `"` or `/`.
- Completion inside a string's `{...}`: variables and functions after `{`, members after
  `.`, also while the string is still being typed. Suggestions show while typing in
  strings, and `{` opening a block no longer opens a list.

## 0.6.0

Everything here is new; code written for 0.5 compiles and does the same thing.

### Language
- **Bounds on type parameters**: `fn largest<T: Ord>(xs: [T]) -> T?`,
  `fn total<T: Shape>(xs: [T])` (call `Shape`'s methods on a `T`), `<T: Show + Eq>`. A
  bound is an interface, `Show` (printable), `Eq` (`==`) or `Ord` (`<`, `sort`). A type that
  does not meet a bound is reported where it is used, and generic code that needs a bound
  is told which one to add. See [Generics](docs/13-generics.md#bounds).
- **Generic interfaces**: `interface Store<T>`, `class Counter : Store<int>`, values of type
  `Store<int>`, `interface Cache<T> : Store<T>`, and bounds such as `S: Store<int>`. See
  [Interfaces](docs/11-interfaces.md#generic-interfaces).
- **Generic enums**: `enum Tree<T> { Leaf, Node(value: T, left: Tree<T>, right: Tree<T>) }`;
  variants learn `T` from their values or the expected type. See
  [Enums](docs/08-enums-and-match.md#generic-enums).
- **Lambdas can change outside variables**: a `var` that a lambda changes is shared with
  it (`var count = 0; let inc = fn() { count += 1 }`), so counters and callbacks work.
  Variables no lambda changes are still copied, as before. See
  [Lambdas](docs/12-lambdas.md#lambdas-that-change-a-variable).
- **Tuples**: `(int, str)`, `return (lo, hi)`, `let (lo, hi) = min_max(xs)`,
  `for (name, age) in people`, `t.0`. See
  [Functions](docs/04-functions.md#returning-several-values-tuples).
- **`if let` as a value**: `let n = if let x = opt { x * 2 } else { 0 }`.

### Standard library
- **`std/reactive`**: `signal`, `computed`, `effect`, `batch` and `scope` keep values that
  depend on each other up to date, with no garbage collector (a scope frees what was made
  in it). See [Reactive Values](docs/28-reactive.md).

### Editor
- Hover shows bounds; completion and signature help work on bounded type parameters and
  on generic interface values, with their type arguments filled in.
- On Open VSX the extension is `kalinga-lang.kalinga-lang`, in the `kalinga-lang`
  namespace ([page](https://open-vsx.org/extension/kalinga-lang/kalinga-lang)).

### Tooling
- The release workflow can be re-run after a failed publish step ("Re-run failed jobs"):
  an existing release gets its files and notes replaced.

## 0.5.3

Fixes only: no new syntax, nothing that changes what working code does.

### Fixes
- **Hints for names from other languages**: "did you mean ...?" also suggests the
  snake_case form of a camelCase name (`s.startsWith(...)` → `starts_with`) and
  Kalinga's name for common ones (`length` and `size` → `len`, `toUpperCase` → `upper`,
  `indexOf` → `find`, ...), but only names the type actually has.
- **Every download is tested before it is published**: the release workflow runs
  `kalinga --version`, `utkal --version` and a small program with each of the four builds
  (the Intel macOS one under Rosetta).
- The release and CI workflows use actions that run on Node.js 24, and Ubuntu 24.04
  instead of whatever `ubuntu-latest` is.

### Editor
- The extension is also on [Open VSX](https://open-vsx.org/extension/kalinga-lang/kalinga-lang),
  for VSCodium, Cursor and other editors that use it.

## 0.5.2

The VS Code extension on the Marketplace; the compiler and the language are unchanged.

### Editor (VS Code extension 0.6.2)
- On the VS Code Marketplace as **Kalinga Language** (`PrasantKumarSahu.kalinga-lang`);
  each release publishes it. The extension ID changed from `kalinga.kalinga-lang`: if you
  installed a `.vsix` before, uninstall that one.

## 0.5.1

Fixes only: no new syntax, nothing that changes what working code does.

### Fixes
- **`kalinga fix` only rewrites code older than the rule.** The 0.4 → 0.5 rule
  (`print(...)` → `println(...)`) runs when the code is from 0.4: `kalinga fix --from 0.4`,
  or a project whose `utkal.toml` says `kalinga = "0.4"` (or has no `kalinga` field).
  Otherwise `print` calls are left alone and `kalinga fix` says how many; running `fix`
  twice no longer changes anything. `utkal fix` reads the version before updating it.
- **"did you mean ...?"** for misspelt variables, functions, types, fields, methods
  (inherited and built-in ones too), static methods, enum variants, constants and library
  functions.
- A reserved type name such as `Box` now says why it is reserved.
- **The language server no longer crashes on half-written code**: signature help and
  completion failed when a non-ASCII character (such as an emoji) came before a name. A
  request that still fails is answered with an error instead of stopping the server.
  A new test breaks every example and library file thousands of ways and checks that the
  compiler, the formatter and the language server never crash.

### Editor (VS Code extension 0.6.1)
- The extension is bundled into one file: a 13-file package (was 328) that loads faster.
- How to get the `.kl` icon with icon themes such as Material Icon Theme (see the
  extension's README or [Tooling](docs/24-tooling.md)).

## 0.5.0 — stable

From this release on, code that compiles keeps compiling in 0.x: any unavoidable change
comes with a `kalinga fix` rule (see [Stability](docs/27-stability.md)).

### Breaking changes
- **`print` no longer ends the line; `println` does.** `println()` prints an empty line, and
  `print` shows its text at once. `kalinga fix` (and `utkal fix`) rewrites 0.4's `print(...)`
  to `println(...)`.
- **Member constants are `const NAME: Type = value`**, no longer `static NAME: ...`; the
  parser says so and `kalinga fix` rewrites them.
- **`override fn` for interface methods too.** A method that comes from anything after `:`
  in `class C : Base, Iface`, a base class or an interface, must be marked `override fn`;
  the compiler says what to add, and the editor offers a quick fix.
- The VS Code setting `kalinga.checkOnType` is gone: the language server checks every edit.

### Language
- **Strings**: `s[i]` (one character), slices `s[a..b]` / `xs[a..b]` (either end optional),
  and `split`, `replace`, `starts_with`, `ends_with`, `find`, `code_at`, `chars`,
  `parse_int`, `parse_float`; `[str].join(sep)`; built-ins `chr(code)` and `args()`.
- **Recursive enums**: `Add(left: Expr, right: Expr)`, also through structs and optionals.
- **Constants and static variables**: top-level `const NAME: T = value`, and `const` /
  `static var` members of classes and structs, used as `Type.NAME`. Values that depend on
  themselves are rejected.
- **`if` and `match` as values**: `let x = if a > b { a } else { b }`,
  `let n = match d { Up => 1, _ => 0 }`; one-line match arms take commas.
- **Loops**: `while let x = optional { }`, `for i, x in xs`, `for k, v in m`, and inclusive
  ranges `a..=b` (in slices too).
- **Named arguments**: `clamp(15, low: 0, high: 10)`, `Rect(w: 10, h: 5)`, checked against
  the parameters; struct fields with defaults may be skipped.
- **Whole-number literals where a float is expected**: `Vec2(600, 300)`; variables still
  need `float(x)`.
- **`std/fs`**: `File`, `Dir` and `Path` for reading, writing and listing, with `Result`
  errors worded the same on every system.
- **`test fn`** with `assert(condition[, message])` and `assert_eq(value, expected)`.
- **Doc comments**: `///` above a declaration is its documentation (Markdown); plain `//` is
  not.

### Tooling
- **`kalinga lsp`**, a language server built on the compiler: errors as you type (all of
  them at once), completion, hover with docs, signature help, go to definition, find
  references, rename (methods together with what they override or implement), outline,
  quick fixes and formatting.
- **`kalinga fmt`** / **`utkal fmt`** lay code out in one standard style (`--check` for CI).
  They change only whitespace and line breaks and check that the tokens are unchanged.
- **`kalinga test`** / **`utkal test`** run `test fn`s, each on its own thread, and report
  failures with the Kalinga file and line.
- **`kalinga fix`** / **`utkal fix`** update code for a new version.
- The compiler reports up to 20 errors at once instead of the first, and the parser keeps
  going after a mistake in one declaration.

### Editor
- VS Code extension 0.6.0: a thin client of `kalinga lsp` (the old JavaScript completion
  engine is gone), with a Run Tests in File command, Format Document, a `test` snippet, and a
  Kalinga icon for `.kl` files: a 24-spoke wheel after the Ashoka Chakra.

### Internals
- The compiler is a Cargo workspace: `kalinga-syntax`, `kalinga-sema`, `kalinga-codegen`,
  `kalinga-driver`, `kalinga-project`, `kalinga-fmt` and `kalinga-lsp`.
- Type checking produces a typed tree that code generation prints; the runtime is real Rust
  files (`crates/kalinga-codegen/runtime/`), checked by rustfmt and the compiler.
- One registry of built-in functions and methods feeds the type checker, the editor and the
  docs, and tests keep them in step.
- Errors are typed values in every library crate; spans cover whole names.
- Tests: output snapshots for every UI case, every doc example run and its output checked,
  the language server's features, the formatter on all repository code. CI runs on
  Windows, Linux and macOS, with clippy, rustfmt, ESLint and Prettier.

### Fixes
- Async timers that are due at the same time now finish in time order, also on a busy
  machine.

## 0.4.0 — first playable

### Games
- **`std/game`**: a window, 2D drawing (rectangles, circles, lines, triangles, text,
  images), keyboard and mouse input, sounds and screenshots, built on macroquad. A game is
  a class implementing `Game { update(input, dt); draw(screen) }`, started with
  `Window.run(...)`. Drawing 10,000 sprites takes 0.73 ms per frame, against 0.63 ms for the
  same program in plain Rust.
- **`std/math2d`**: `Vec2` and `Rect` structs with operators and geometry helpers.
- Examples: `examples/pong/` and `examples/asteroids/`, with Pong's rules unit-tested.

### Language
- **Error handling**: `Result<T, E>` with `Ok` / `Err`, exhaustive `match`, postfix `?`
  (also on optionals), `is_ok`, `is_err`, `ok`, `err`, `unwrap_or`, `unwrap`, and
  `fn main() -> Result<void, E>`.
- **Threads** (share-nothing): `Thread.spawn(fn() => ...)` → `Task<T>` with `join()` and
  `is_done()`, `Channel<T>`, `Shared<T>`, `xs.par_map(f)` (5.4x faster on 12 cores) and
  `Thread.cores()`. Only values cross threads; using an object in a thread is a compile
  error, so there are no data races and single-threaded code is unchanged.
- **Async**: `async fn` and `static async fn`, `await`, `async fn main()`, and a built-in
  executor with `Time.wait`, `Async.spawn`, `Async.all`, `Async.run`, and `await` on thread
  tasks.
- **Generic structs** (`struct Grid<T>`), struct constants (`static ORIGIN: Vec2 = ...`) and
  numbers on the left of struct operators (`2.0 * v`).
- **Package namespaces**: `import "pkg" as alias` with `alias.Name` in code and types;
  packages may reuse names, and error messages show `pkg.Name`.

### Rust interop
- Inline Rust bodies: `extern fn roll(n: int) -> int = rust { fastrand::i64(1..=n) }`.
- `extern fn` can return `Result`.
- Crate features: `use crate "macroquad" = "0.4" features ["audio"]`; compatible versions
  of the same crate are merged.
- Windows builds link the C runtime statically, so executables run without the Visual C++
  runtime installed.

### utkal, the package manager
- New `utkal` command: `new [--lib]`, `add`, `remove`, `build`, `run`, `check`, `test`,
  `update`.
- `utkal.toml` with `[dependencies]` from git (`tag`, `branch`, `rev` or a semver
  `version` matched against tags) or a `path`, and `[rust-dependencies]` that need no
  `use crate` lines.
- `utkal.lock` pins every git package to a commit; packages are cached in `~/.utkal`.
- `kalinga` and the editor find the nearest `utkal.toml`, so packages work everywhere.

### Tooling
- VS Code extension 0.5.0: highlighting for `async`/`await`, `Ok`/`Err` and inline Rust
  bodies (and a fix for patterns that never matched, such as `fn` names); completion and
  signature help for `Thread`, `Async`, `Result`, `Channel`, `Shared`, `Task`, `std/`
  modules, packages and `alias.` names; new snippets (`resfn`, `matchr`, `externr`, `spawn`,
  `channel`, `asyncfn`, `importas`, `gameclass`); `utkal.toml` hints.
- Docs: new chapters Error Handling, Packages with utkal, Threads, Async and Making a Game;
  the rest renumbered.

## 0.3.0 — foundations for games and AI

### Language
- **Structs**: value types (`struct Vec2 { x: float, y: float }`) that are copied on
  assignment and stored inline in arrays, with methods, `mut fn` for methods that change
  `self`, `static fn` and `private`. A million struct values cost the same time and memory
  as in hand-written Rust.
- **Operator overloading** on structs: `op +(o: Vec2) -> Vec2`, several overloads per
  operator by right-hand type, unary `op -()`, and `+=` and friends.
- **Standard library**: `Math` (sqrt, pow, trig, floor/ceil/round, min/max/clamp, lerp,
  PI/TAU/E/INF), `Random` (int, float, chance, pick, shuffle, seed) and `Time` (now,
  millis, sleep).
- **Rust interop**: `use rust "file.rs"` compiles a Rust file into the program,
  `extern fn` / `extern type` declare Rust functions and opaque types, `= "rust::path"`
  binds a Rust function directly, and `use crate "name" = "version"` uses crates.io
  libraries (built with cargo; compiled crates are shared between programs).

### Performance
- Method calls and field reads borrow their receiver instead of copying a reference
  (object-heavy code: about 1.33x → 1.16x hand-written Rust).
- Objects store a self-pointer only when their class needs it (1M objects: 73 MB → 58 MB).

### Tooling
- `kalinga -v` / `--version`.
- `kalinga check` accepts files without `fn main()` (files that are only imported).
- VS Code extension 0.4.0: completion and signature help for structs, `Math`/`Random`/`Time`,
  `extern` declarations; new snippets (`struct`, `mfn`, `op`, `userust`, `usecrate`,
  `extern`, `gameloop`).

### Docs
- New chapters: Structs and Operators, Standard Library, Rust Interop (chapters now 1–21).
- New examples: `particles.kl` (a 10,000-particle simulation) and `interop/` (Rust stats
  and an opaque matrix type).

## 0.2.0

### Language
- **String interpolation**: `"Hi {name}, {len(xs)} items"`; `{{` and `}}` for literal braces.
  *Breaking:* a lone `{` or `}` inside a string is now an error.
- **Maps** `{K: V}` with `int`, `str` or `bool` keys, kept in sorted order: `m[k]`,
  `get`, `has`, `remove`, `keys`, `values`, `len`, `for k in m`.
- **Modules**: `import "file.kl"`, resolved relative to the importing file; errors point
  into the imported file.
- **Enums** with payloads (`Circle(r: float)`) and **`match`** on enums, `int`, `str` and
  `bool`, with exhaustiveness checking.
- **OOP**: `private` fields and methods, `static fn`, `abstract class` / `abstract fn`,
  interface inheritance (`interface Pet : Named`).
- **Downcasting**: `x as Dog` (gives `Dog?`) and `x is Dog`; `self` can be used as a value.
- **Lambdas and function types**: `fn(x: int) -> int { ... }`, `fn(x) => x * 2`,
  `fn(int) -> int`; named functions as values; array `map`, `filter`, `find`, `sort`,
  `sort_by`.
- **Generics**: `fn first<T>(xs: [T]) -> T?`, `class Stack<T>`, with type inference.
- A line starting with `.` continues the previous line (method chains).
- Newlines inside `{ }` are significant again even within `( )`, so block lambdas can be
  passed as arguments.

### Tooling
- VS Code extension 0.3.0: completion and signature help for all of the above, errors in
  imported files shown on the `import` line, new snippets and highlighting.

### Docs
- Five new chapters (maps, enums and match, lambdas, generics, modules); chapters
  renumbered 1–18. Every complete example is compiled by the test suite.

## 0.1.0

First version: classes, single inheritance, interfaces, optionals, arrays, compile to Rust,
`run`/`build`/`emit`/`check`, VS Code extension, documentation.
