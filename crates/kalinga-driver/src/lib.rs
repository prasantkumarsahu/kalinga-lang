//! Turns a `.kl` file into Rust source, then into a native executable via `rustc`.

// Library code reports problems instead of panicking.
#![warn(clippy::unwrap_used)]

mod error;
pub mod fix;
pub mod fmt;
mod stdlib;
pub mod web;

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::Command;

use kalinga_sema::index::Index;
use kalinga_sema::{Model, namespaces};
use kalinga_syntax::ast::{CrateDep, Import, Program};
use kalinga_syntax::error::Diagnostic;
use kalinga_syntax::{lexer, parser};

pub use error::{CompileErrors, DriverError, Result, SourceMap};
pub use fix::kl_files;

/// The utkal project a file belongs to (if any) and its packages.
#[derive(Default)]
struct Packages {
    /// Package name → folder.
    dirs: BTreeMap<String, PathBuf>,
    rust_deps: Vec<CrateDep>,
    in_project: bool,
}

/// Finds the `utkal.toml` above `file` and the packages it uses, from the lock file and
/// the local cache (never the network: `utkal build` downloads).
fn packages_for(file: &str) -> Result<Packages> {
    let Some(project) = kalinga_project::find_project(Path::new(file)) else { return Ok(Packages::default()) };
    let r = kalinga_project::resolve(&project, kalinga_project::Mode::Offline)?;
    Ok(Packages { dirs: r.packages, rust_deps: r.rust_deps, in_project: true })
}

/// A failure while loading: errors in the program (shown with their source lines) or
/// anything else.
enum Failure {
    Program(Vec<Diagnostic>),
    Other(DriverError),
}

impl From<Diagnostic> for Failure {
    fn from(d: Diagnostic) -> Self {
        Failure::Program(vec![d])
    }
}

impl From<Vec<Diagnostic>> for Failure {
    fn from(ds: Vec<Diagnostic>) -> Self {
        Failure::Program(ds)
    }
}

impl From<DriverError> for Failure {
    fn from(e: DriverError) -> Self {
        Failure::Other(e)
    }
}

/// The files of one compilation, as they are loaded.
/// What a program is built for. Some features exist only for one of them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Backend {
    /// A native executable (through Rust).
    Native,
    /// JavaScript for a browser (or Node.js).
    Web,
}

struct Loader<'a> {
    /// The build's target; `None` (editors, `kalinga check`) allows both.
    backend: Option<Backend>,
    pkgs: Packages,
    map: SourceMap,
    /// Canonical path of each file in `map` (by id), when it has one.
    paths: Vec<Option<PathBuf>>,
    /// Text of files open in an editor, by canonical path; read instead of the disk.
    open: &'a HashMap<PathBuf, String>,
    units: namespaces::Units,
    program: Program,
    /// Canonical paths of files already queued.
    seen: HashSet<PathBuf>,
    /// Canonical path → unit, for files imported more than once.
    file_units: HashMap<PathBuf, String>,
    /// Files still to read: (path, display name, text, unit).
    queue: Vec<(PathBuf, String, String, String)>,
    /// Some file imports `std/web`.
    uses_web: bool,
}

/// Parses `root` and, transitively, every file it imports, into one program.
/// Each file is loaded once, so import cycles are harmless.
fn load(root_name: &str, root_source: &str, backend: Option<Backend>) -> Result<(Program, SourceMap)> {
    let no_open_files = HashMap::new();
    let mut l = Loader::new(root_name, root_source, &no_open_files)?;
    l.backend = backend;
    match l.load_all() {
        Ok(()) => Ok((l.program, l.map)),
        Err(Failure::Program(ds)) => Err(DriverError::compile_all(l.map, ds)),
        Err(Failure::Other(e)) => Err(e),
    }
}

/// Everything an editor needs to know about a file and the files it imports.
pub struct Analysis {
    /// The files read, by id (`Span::file`); 0 is the analysed file.
    pub sources: SourceMap,
    /// Canonical path of each file (by id), when it has one.
    pub paths: Vec<Option<PathBuf>>,
    /// The package (unit) of each file and what each unit imports.
    pub units: namespaces::Units,
    /// The program, when every file parsed.
    pub program: Option<Program>,
    /// The declarations, when they follow the rules.
    pub model: Option<Model>,
    /// What names refer to, and what the completion probe saw.
    pub index: Index,
    /// Every problem found, in all files.
    pub diagnostics: Vec<Diagnostic>,
    /// The build the file was checked for: its project's `target`, else a web build when
    /// it imports `std/web`; `None` allows both.
    pub backend: Option<Backend>,
}

/// Analyses `file` with the text `source` (and its imports, reading files open in the
/// editor from `open`, by canonical path). Like `kalinga check`, `fn main()` is optional.
pub fn analyze(file: &str, source: &str, open: &HashMap<PathBuf, String>) -> Analysis {
    let mut out = Analysis {
        sources: SourceMap::default(),
        paths: vec![],
        units: namespaces::Units::default(),
        program: None,
        model: None,
        index: Index::default(),
        diagnostics: vec![],
        backend: None,
    };
    let new = |backend| {
        Loader::new(file, source, open).map(|mut l| {
            l.backend = backend;
            l
        })
    };
    let backend = project_backend(Path::new(file));
    let mut l = match new(backend) {
        Ok(l) => l,
        Err(e) => {
            out.sources.files.push((file.to_string(), source.to_string()));
            out.diagnostics.push(Diagnostic::error(e.to_string(), Default::default()));
            return out;
        }
    };
    let mut loaded = l.load_all();
    // Outside a project, a program that imports `std/web` is checked as a web build.
    let mut backend = backend;
    if backend.is_none()
        && l.uses_web
        && let Ok(mut web) = new(Some(Backend::Web))
    {
        loaded = web.load_all();
        l = web;
        backend = Some(Backend::Web);
    }
    out.backend = backend;
    (out.sources, out.paths, out.units) = (l.map, l.paths, l.units);
    match loaded {
        Ok(()) => {}
        Err(Failure::Program(ds)) => {
            out.diagnostics = ds;
            return out;
        }
        Err(Failure::Other(e)) => {
            out.diagnostics.push(Diagnostic::error(e.to_string(), Default::default()));
            return out;
        }
    }
    let program = l.program;
    // Broken rules about classes still leave the declarations complete, so bodies are
    // checked too and every problem is shown.
    let (model, rules) = Model::build_all(&program, false);
    out.diagnostics = rules;
    if let Some(model) = model {
        let (typed, index) = kalinga_sema::typeck::analyze(&program, &model);
        match typed {
            Ok(typed) if backend == Some(Backend::Web) => {
                let web = kalinga_sema::web::web_errors(&typed);
                out.diagnostics.extend(web.into_iter().map(|(d, name)| on_name(&out.sources, d, &name)));
            }
            Ok(_) => {}
            Err(ds) => out.diagnostics.extend(ds),
        }
        let warnings = kalinga_sema::warnings::warnings(&program, &model, &index);
        out.diagnostics.extend(warnings.into_iter().map(|(d, name)| on_name(&out.sources, d, &name)));
        out.index = index;
        out.model = Some(model);
    }
    out.program = Some(program);
    out
}

impl<'a> Loader<'a> {
    fn new(root_name: &str, root_source: &str, open: &'a HashMap<PathBuf, String>) -> Result<Self> {
        let root_path = PathBuf::from(root_name);
        Ok(Loader {
            backend: None,
            pkgs: packages_for(root_name)?,
            map: SourceMap::default(),
            paths: vec![],
            open,
            units: namespaces::Units::default(),
            program: Program::default(),
            seen: HashSet::from([canonical(&root_path)]),
            file_units: HashMap::new(),
            queue: vec![(root_path, root_name.to_string(), root_source.to_string(), String::new())],
            uses_web: false,
        })
    }

    fn load_all(&mut self) -> std::result::Result<(), Failure> {
        for c in &self.pkgs.rust_deps {
            kalinga_project::merge_crate(&mut self.program.crates, c).map_err(DriverError::from)?;
        }
        while !self.queue.is_empty() {
            let (path, name, source, unit) = self.queue.remove(0);
            self.load_file(&path, name, source, unit)?;
        }
        self.map.display = namespaces::apply(&mut self.program, &self.units)?;
        Ok(())
    }

    fn load_file(
        &mut self,
        path: &Path,
        name: String,
        source: String,
        unit: String,
    ) -> std::result::Result<(), Failure> {
        let id = self.map.files.len() as u32;
        self.map.files.push((name, source));
        self.paths.push(std::fs::canonicalize(path).ok());
        self.units.file_unit.push(unit.clone());
        self.units.file_aliases.push(Default::default());
        let tokens = lexer::lex(&self.map.files[id as usize].1, id)?;
        let mut parsed = parser::parse(tokens)?;
        // A standard module for both targets: in a native build, its `js { }` functions are
        // the ones of the same names in its Rust file.
        if self.backend == Some(Backend::Native) && unit.starts_with("std_") && !parsed.rust_files.is_empty() {
            for x in &mut parsed.extern_fns {
                x.js = None;
            }
        }
        let wrong_target = self.target_errors(&parsed, &unit);
        if !wrong_target.is_empty() {
            return Err(Failure::Program(wrong_target));
        }
        if !parsed.rust_files.is_empty() || parsed.extern_fns.iter().any(|x| x.body.is_some()) {
            self.units.rust_units.insert(unit.clone());
        }
        let dir = path.parent().map(Path::to_path_buf).unwrap_or_default();
        for (file, pos) in &parsed.rust_files {
            self.add_rust_file(&dir, file, *pos)?;
        }
        for dep in &parsed.crates {
            kalinga_project::merge_crate(&mut self.program.crates, dep)
                .map_err(|e| Diagnostic::error(e.to_string(), dep.pos))?;
        }
        for import in &parsed.imports {
            self.add_import(&dir, id, &unit, import)?;
        }
        let p = &mut self.program;
        p.extern_types.extend(parsed.extern_types);
        p.extern_fns.extend(parsed.extern_fns);
        p.imports.extend(parsed.imports);
        p.functions.extend(parsed.functions);
        p.classes.extend(parsed.classes);
        p.interfaces.extend(parsed.interfaces);
        p.enums.extend(parsed.enums);
        p.structs.extend(parsed.structs);
        p.consts.extend(parsed.consts);
        p.tests.extend(parsed.tests);
        Ok(())
    }

    /// Declarations of a file that the build's target cannot run: Rust code in a web
    /// build (the standard library's own glue excepted), JavaScript in a native one.
    fn target_errors(&self, parsed: &Program, unit: &str) -> Vec<Diagnostic> {
        let mut out = vec![];
        let std = unit.starts_with("std_");
        match self.backend {
            Some(Backend::Web) if !std => {
                for (_, pos) in &parsed.rust_files {
                    out.push(Diagnostic::error("`use rust` is not available in a web build", *pos));
                }
                for c in &parsed.crates {
                    out.push(Diagnostic::error("`use crate` is not available in a web build", c.pos));
                }
                for x in parsed.extern_fns.iter().filter(|x| x.js.is_none()) {
                    out.push(Diagnostic::error(
                        format!(
                            "`extern fn {}` calls Rust, which a web build cannot run; give it a `js {{ ... }}` body",
                            x.name
                        ),
                        x.pos,
                    ));
                }
            }
            Some(Backend::Native) => {
                for x in parsed.extern_fns.iter().filter(|x| x.js.is_some()) {
                    out.push(Diagnostic::error(
                        format!(
                            "`extern fn {}` has a `js {{ ... }}` body, which runs only in a web build (`kalinga run --web`)",
                            x.name
                        ),
                        x.pos,
                    ));
                }
            }
            _ => {}
        }
        out
    }

    /// `use rust "file.rs"`, relative to the folder of the file that says it.
    fn add_rust_file(
        &mut self,
        dir: &Path,
        file: &str,
        pos: kalinga_syntax::error::Span,
    ) -> std::result::Result<(), Failure> {
        let target = dir.join(file);
        let canonical = std::fs::canonicalize(&target).map_err(|_| {
            Diagnostic::error(format!("cannot find Rust file `{}` (looked for {})", file, target.display()), pos)
        })?;
        let shown = canonical.display().to_string();
        // Windows canonical paths start with `\\?\`, which `#[path]` does not need.
        let shown = shown.strip_prefix(r"\\?\").unwrap_or(&shown).to_string();
        let rust_files = &mut self.program.rust_files;
        if rust_files.iter().any(|(p, _)| p == &shown) {
            return Ok(());
        }
        let module = shown.rsplit(['/', '\\']).next().unwrap_or("").to_string();
        if rust_files.iter().any(|(p, _)| p.rsplit(['/', '\\']).next() == Some(module.as_str())) {
            return Err(Diagnostic::error(format!("two Rust files are named `{}`; rename one", module), pos).into());
        }
        rust_files.push((shown, pos));
        Ok(())
    }

    /// Where an import points and which unit (namespace) the target belongs to.
    fn import_target(
        &mut self,
        dir: &Path,
        unit: &str,
        import: &Import,
    ) -> std::result::Result<(PathBuf, String), Failure> {
        let fail = |m: String| Failure::from(Diagnostic::error(m, import.pos));
        if let Some(module) = import.path.strip_prefix("std/") {
            let module = module.strip_suffix(".kl").unwrap_or(module);
            if module == "game" {
                self.program.main_thread = true;
            }
            if module == "web" {
                self.uses_web = true;
            }
            if !stdlib::has(module) {
                return Err(fail(format!("there is no standard module `std/{}`", module)));
            }
            if self.backend == Some(Backend::Web) && matches!(module, "fs" | "game") {
                return Err(fail(format!("`std/{}` is not available in a web build", module)));
            }
            if self.backend == Some(Backend::Native) && module == "web" {
                return Err(fail(
                    "`std/web` needs a web build, and this project builds a native program: set `target = \"web\"` in [package] of utkal.toml".to_string(),
                ));
            }
            return Ok((stdlib::dir()?.join(format!("{}.kl", module)), format!("std_{}", module)));
        }
        if import.path.ends_with(".kl") {
            return Ok((dir.join(&import.path), unit.to_string()));
        }
        let (pkg, rest) = import.path.split_once('/').unwrap_or((&import.path, "lib"));
        match self.pkgs.dirs.get(pkg) {
            Some(pdir) => Ok((pdir.join("src").join(format!("{}.kl", rest)), kalinga_project::unit_name(pkg))),
            None if self.pkgs.in_project => Err(fail(format!(
                "unknown package `{}`: add it to utkal.toml (`utkal add {} --git <url>` or `--path <folder>`); files are imported with a `.kl` ending",
                pkg, pkg
            ))),
            None => Err(fail(format!(
                "unknown package `{}`: packages need a utkal.toml project (`utkal new`); files are imported with a `.kl` ending",
                pkg
            ))),
        }
    }

    fn add_import(&mut self, dir: &Path, id: u32, unit: &str, import: &Import) -> std::result::Result<(), Failure> {
        let fail = |m: String| Failure::from(Diagnostic::error(m, import.pos));
        let (target, target_unit) = self.import_target(dir, unit, import)?;
        let Ok(canonical) = std::fs::canonicalize(&target) else {
            return Err(fail(format!("cannot find `{}` (looked for {})", import.path, target.display())));
        };
        let target_unit = self.file_units.get(&canonical).cloned().unwrap_or(target_unit);
        if let Some(alias) = &import.alias {
            self.units.file_aliases[id as usize].insert(alias.clone(), target_unit.clone());
        } else if target_unit != unit {
            self.units.imports.entry(unit.to_string()).or_default().insert(target_unit.clone());
        }
        if self.seen.insert(canonical.clone()) {
            let text = match self.open.get(&canonical) {
                Some(text) => text.clone(),
                None => std::fs::read_to_string(&canonical)
                    .map_err(|err| fail(format!("cannot read `{}`: {}", import.path, err)))?,
            };
            self.file_units.insert(canonical, target_unit.clone());
            self.queue.push((target.clone(), target.display().to_string(), text, target_unit));
        }
        Ok(())
    }
}

/// The standard modules, as imported after `std/`.
pub fn std_modules() -> Vec<&'static str> {
    stdlib::modules()
}

/// `path` made absolute and canonical when it exists, as is otherwise.
fn canonical(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

/// What a compilation is for.
#[derive(Clone, Copy, PartialEq)]
enum Purpose {
    /// A program, which needs `fn main()`.
    Program,
    /// Only finding errors; `fn main()` is optional.
    Check,
    /// A program running the file's `test fn`s.
    Tests,
}

/// Compiles Kalinga source (plus its imports) to Rust source.
/// `file` is the name used for the root file and to resolve its imports.
pub fn to_rust(file: &str, source: &str) -> Result<String> {
    compile(file, source, Purpose::Program).map(|(rust, _)| rust)
}

/// What the Rust build needs besides the generated source.
struct Native {
    /// crates.io dependencies.
    crates: Vec<CrateDep>,
    /// Whether the program calls hand-written Rust (`use rust` / `extern fn`).
    uses_rust: bool,
    /// `main` runs on the process's main thread (games), so it needs a big main stack.
    main_thread: bool,
}

/// Reports errors without requiring `fn main()`, so files meant to be imported can be
/// checked on their own (this is what editors run).
pub fn check(file: &str, source: &str) -> Result<()> {
    compile(file, source, Purpose::Check).map(|_| ())
}

/// Like [`check`], with the errors of a build for `backend` too (a web build cannot use
/// threads or `std/fs`, a native one cannot use `std/web`).
pub fn check_for(file: &str, source: &str, backend: Backend) -> Result<()> {
    check_program(file, source, Purpose::Check, Some(backend)).map(|_| ())
}

/// A loaded and type-checked program, ready for a code generator.
struct Checked {
    program: kalinga_syntax::ast::Program,
    model: kalinga_sema::Model,
    typed: kalinga_sema::tast::TypedProgram,
    files: Vec<String>,
}

fn check_program(file: &str, source: &str, purpose: Purpose, backend: Option<Backend>) -> Result<Checked> {
    let (program, map) = load(file, source, backend)?;
    let model = match kalinga_sema::Model::build(&program, purpose == Purpose::Program) {
        Ok(m) => m,
        Err(d) => return Err(DriverError::compile(map, d)),
    };
    let (typed, index) = kalinga_sema::typeck::analyze(&program, &model);
    let typed = match typed {
        Ok(t) => t,
        Err(ds) => return Err(DriverError::compile_all(map, ds)),
    };
    if backend == Some(Backend::Web) {
        let errors: Vec<Diagnostic> =
            kalinga_sema::web::web_errors(&typed).into_iter().map(|(d, name)| on_name(&map, d, &name)).collect();
        if !errors.is_empty() {
            return Err(DriverError::compile_all(map, errors));
        }
    }
    // Warnings do not stop the build; they are shown only when there are no errors.
    for (d, name) in kalinga_sema::warnings::warnings(&program, &model, &index) {
        eprintln!("{}", map.render(&on_name(&map, d, &name)));
    }
    let files: Vec<String> = map.files.iter().map(|(name, _)| name.clone()).collect();
    Ok(Checked { program, model, typed, files })
}

fn compile(file: &str, source: &str, purpose: Purpose) -> Result<(String, Native)> {
    let backend = if purpose == Purpose::Check { None } else { Some(Backend::Native) };
    let c = check_program(file, source, purpose, backend)?;
    let target = kalinga_codegen::Target { tests: purpose == Purpose::Tests, files: &c.files };
    let rust = kalinga_codegen::generate(&c.program, &c.model, &c.typed, &target);
    let program = &c.program;
    let native = Native {
        crates: program.crates.clone(),
        uses_rust: !program.rust_files.is_empty() || !program.extern_fns.is_empty() || !program.crates.is_empty(),
        main_thread: program.main_thread,
    };
    Ok((rust, native))
}

/// Compiles Kalinga source (plus its imports) to JavaScript, for web builds; with `tests`,
/// a program that runs the root file's `test fn`s.
pub fn to_js(file: &str, source: &str, tests: bool) -> Result<String> {
    let purpose = if tests { Purpose::Tests } else { Purpose::Program };
    let c = check_program(file, source, purpose, Some(Backend::Web))?;
    let target = kalinga_codegen_js::Target { tests, files: &c.files };
    Ok(kalinga_codegen_js::generate(&c.program, &c.model, &c.typed, &target))
}

/// Compiles `input` to JavaScript and runs it with Node.js (`kalinga run --web`), or its
/// `test fn`s with `tests`; returns the exit code.
pub fn run_web(input: &Path, tests: bool) -> Result<i32> {
    let source = std::fs::read_to_string(input).map_err(DriverError::io("read", input))?;
    let js = to_js(&input.display().to_string(), &source, tests)?;
    let work = std::env::temp_dir().join("kalinga-build");
    std::fs::create_dir_all(&work).map_err(DriverError::io("create", &work))?;
    let suffix = if tests { "_tests" } else { "" };
    let path = work.join(format!("{}{}.js", build_name(input), suffix));
    let js = format!("{}\n{}", kalinga_codegen_js::NODE_DOM, js);
    std::fs::write(&path, js).map_err(DriverError::io("write", &path))?;
    let status = Command::new("node")
        .arg("--stack-size=65500")
        .arg(&path)
        .status()
        .map_err(DriverError::tool_missing("node"))?;
    Ok(status.code().unwrap_or(1))
}

/// Compiles `input` for the browser: `dir/app.js`, `dir/index.html` loading it, and the
/// styles (see [`web::plan`]: a project's `dist` and `styles`, or `dist` and the `.css`
/// files next to `input`). Returns the folder written.
pub fn build_web(input: &Path, dir: Option<PathBuf>) -> Result<PathBuf> {
    let plan = web::plan(input, dir)?;
    web::write(input, &plan, false)?;
    Ok(plan.out)
}

/// What `file` builds for when no `--web` is given: its project's `target`, else a web
/// build when it imports `std/web` (directly or through its imports), else `None`.
pub fn detect_backend(file: &Path) -> Option<Backend> {
    let source = std::fs::read_to_string(file).ok()?;
    backend_of(&file.display().to_string(), &source)
}

/// [`detect_backend`] for the source `source` of `file`.
pub fn backend_of(file: &str, source: &str) -> Option<Backend> {
    if let Some(b) = project_backend(Path::new(file)) {
        return Some(b);
    }
    let open = HashMap::new();
    let mut l = Loader::new(file, source, &open).ok()?;
    let _ = l.load_all();
    l.uses_web.then_some(Backend::Web)
}

/// What the project holding `file` builds (its `target`), when it is in one.
pub fn project_backend(file: &Path) -> Option<Backend> {
    let project = kalinga_project::find_project(file)?;
    let manifest = kalinga_project::read_manifest(&project).ok()?;
    Some(match manifest.target {
        kalinga_project::Target::Native => Backend::Native,
        kalinga_project::Target::Web => Backend::Web,
    })
}
/// `d` moved onto the first `name` at or after where it points (a use is recorded where its
/// expression starts: `dog.bark()` starts at `dog`).
fn on_name(map: &SourceMap, mut d: Diagnostic, name: &str) -> Diagnostic {
    if d.span.line == 0 || d.span.file as usize >= map.len() {
        return d;
    }
    let (_, text) = map.file(d.span.file);
    let Some(line) = text.lines().nth(d.span.line - 1) else { return d };
    let chars: Vec<char> = line.chars().collect();
    let want: Vec<char> = name.chars().collect();
    let ident = |c: &char| c.is_alphanumeric() || *c == '_';
    for i in d.span.col.saturating_sub(1)..chars.len() {
        let whole = (i == 0 || !ident(&chars[i - 1])) && !chars.get(i + want.len()).is_some_and(ident);
        if chars[i..].starts_with(&want) && whole {
            d.span.col = i + 1;
            d.span.len = want.len();
            break;
        }
    }
    d
}

fn stem(path: &Path) -> String {
    let s: String = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("program")
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    if s.starts_with(|c: char| c.is_ascii_digit()) { format!("kl_{}", s) } else { s }
}

/// Name for the build files of `input`: its stem plus a short hash of the full path, so
/// two programs called `main.kl` in different folders can build at the same time.
fn build_name(input: &Path) -> String {
    use std::hash::{Hash, Hasher};
    let full = std::fs::canonicalize(input).unwrap_or_else(|_| input.to_path_buf());
    let mut h = std::collections::hash_map::DefaultHasher::new();
    full.hash(&mut h);
    format!("{}_{:08x}", stem(input), h.finish() as u32)
}

/// Compiles `input` to a native executable at `output` (or a temp location).
pub fn build(input: &Path, output: Option<PathBuf>) -> Result<PathBuf> {
    build_for(input, output, Purpose::Program)
}

fn build_for(input: &Path, output: Option<PathBuf>, purpose: Purpose) -> Result<PathBuf> {
    let source = std::fs::read_to_string(input).map_err(DriverError::io("read", input))?;
    let (rust, native) = compile(&input.display().to_string(), &source, purpose)?;

    let name = if purpose == Purpose::Tests { format!("{}_tests", build_name(input)) } else { build_name(input) };
    let work = std::env::temp_dir().join("kalinga-build");
    std::fs::create_dir_all(&work).map_err(DriverError::io("create", &work))?;
    let exe = output.unwrap_or_else(|| work.join(format!("{}{}", name, std::env::consts::EXE_SUFFIX)));
    if !native.crates.is_empty() {
        return build_with_cargo(&work, &name, &rust, &native, &exe);
    }
    let rs_path = work.join(format!("{}.rs", name));
    std::fs::write(&rs_path, rust).map_err(DriverError::io("write", &rs_path))?;

    let result = Command::new("rustc")
        .args(["--edition", "2024", "-O", "-C", "overflow-checks=on", "--crate-name", &name])
        .args(native_flags(native.main_thread))
        .arg(&rs_path)
        .arg("-o")
        .arg(&exe)
        .output()
        .map_err(DriverError::tool_missing("rustc"))?;
    if !result.status.success() {
        return Err(rust_rejected(&native, rs_path, &result.stderr));
    }
    Ok(exe)
}

/// Extra rustc flags. On Windows (MSVC) the C runtime is linked into the executable, so
/// a finished game runs on any Windows PC without installing the Visual C++ runtime; and
/// programs whose `main` stays on the main thread (games) get a 256 MB main stack, like
/// the worker thread other programs run on.
fn native_flags(main_thread: bool) -> Vec<&'static str> {
    let mut flags = vec![];
    if cfg!(target_env = "msvc") {
        flags.extend(["-C", "target-feature=+crt-static"]);
        if main_thread {
            flags.extend(["-C", "link-arg=/STACK:268435456"]);
        }
    }
    flags
}

fn host_triple() -> Result<String> {
    let out = Command::new("rustc").arg("-vV").output().map_err(DriverError::tool_missing("rustc"))?;
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .find_map(|l| l.strip_prefix("host: ").map(|h| h.trim().to_string()))
        .ok_or(DriverError::UnknownHost)
}

fn rust_rejected(native: &Native, generated: PathBuf, stderr: &[u8]) -> DriverError {
    DriverError::RustRejected {
        generated,
        stderr: String::from_utf8_lossy(stderr).into_owned(),
        uses_rust: native.uses_rust,
    }
}

/// `Cargo.toml` for a program that uses `crates`.
fn cargo_manifest(name: &str, crates: &[CrateDep]) -> String {
    let mut manifest = format!(
        "[package]\nname = \"{}\"\nversion = \"0.0.0\"\nedition = \"2024\"\n\n[workspace]\n\n[profile.release]\noverflow-checks = true\n\n[dependencies]\n",
        name.replace('_', "-")
    );
    for dep in crates {
        if dep.features.is_empty() {
            manifest.push_str(&format!("{} = {:?}\n", dep.name, dep.version));
        } else {
            let fs: Vec<String> = dep.features.iter().map(|f| format!("{:?}", f)).collect();
            manifest.push_str(&format!(
                "{} = {{ version = {:?}, features = [{}] }}\n",
                dep.name,
                dep.version,
                fs.join(", ")
            ));
        }
    }
    manifest
}

/// Builds a program that uses crates.io libraries with cargo. Compiled libraries are kept
/// in a shared target folder, so only the first build that uses a crate is slow.
fn build_with_cargo(work: &Path, name: &str, rust: &str, native: &Native, exe: &Path) -> Result<PathBuf> {
    let project = work.join("cargo").join(name);
    let src = project.join("src");
    std::fs::create_dir_all(&src).map_err(DriverError::io("create", &src))?;
    let manifest = cargo_manifest(name, &native.crates);
    let manifest_path = project.join("Cargo.toml");
    let deps_changed = std::fs::read_to_string(&manifest_path).ok().as_deref() != Some(manifest.as_str());
    std::fs::write(&manifest_path, &manifest).map_err(DriverError::io("write", &manifest_path))?;
    let main_rs = src.join("main.rs");
    std::fs::write(&main_rs, rust).map_err(DriverError::io("write", &main_rs))?;

    let target = work.join("cargo-target");
    if deps_changed {
        eprintln!("building with cargo (a crate used for the first time is downloaded and compiled once)...");
    }
    // With an explicit `--target`, RUSTFLAGS only reach the program, not build scripts or
    // proc-macros (which must not link the C runtime statically on Windows).
    let host = host_triple()?;
    let result = Command::new("cargo")
        .args(["build", "--release", "--quiet", "--target", &host, "--manifest-path"])
        .arg(&manifest_path)
        .env("CARGO_TARGET_DIR", &target)
        .env("RUSTFLAGS", native_flags(native.main_thread).join(" "))
        .output()
        .map_err(DriverError::tool_missing("cargo"))?;
    if !result.status.success() {
        let stderr = String::from_utf8_lossy(&result.stderr);
        if ["failed to select a version", "no matching package", "failed to get"].iter().any(|m| stderr.contains(m)) {
            return Err(DriverError::CratesUnavailable { stderr: stderr.into_owned() });
        }
        return Err(rust_rejected(native, main_rs, &result.stderr));
    }
    let built =
        target.join(&host).join("release").join(format!("{}{}", name.replace('_', "-"), std::env::consts::EXE_SUFFIX));
    std::fs::copy(&built, exe).map_err(|source| DriverError::Copy {
        from: built.clone(),
        to: exe.to_path_buf(),
        source,
    })?;
    Ok(exe.to_path_buf())
}

/// Builds and runs the program, returning its exit code.
pub fn run(input: &Path) -> Result<i32> {
    let exe = build(input, None)?;
    let status = Command::new(&exe).status().map_err(|source| DriverError::Run { exe: exe.clone(), source })?;
    Ok(status.code().unwrap_or(1))
}

/// Builds and runs the `test fn`s of `input` (not those of the files it imports),
/// returning the exit code: 0 when every test passed.
pub fn test(input: &Path) -> Result<i32> {
    let exe = build_tests(input)?;
    let status = Command::new(&exe).status().map_err(|source| DriverError::Run { exe: exe.clone(), source })?;
    Ok(status.code().unwrap_or(1))
}

/// Compiles a program that runs the `test fn`s of `input` and reports which fail.
pub fn build_tests(input: &Path) -> Result<PathBuf> {
    build_for(input, None, Purpose::Tests)
}

/// Does `source` declare a `test fn`?
pub fn has_tests(source: &str) -> bool {
    lexer::lex(source, 0).is_ok_and(|ts| {
        ts.windows(2).any(|w| {
            matches!(&w[0].tok, kalinga_syntax::token::Tok::Ident(n) if n == "test")
                && w[1].tok == kalinga_syntax::token::Tok::Fn
        })
    })
}
