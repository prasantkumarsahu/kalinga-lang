//! Kalinga's bundled standard modules (`import std.name`). They are compiled into the
//! `kalinga` executable and written to a folder on first use, so the compiler stays a
//! single file.

use std::path::PathBuf;

use crate::error::{DriverError, Result};

/// (file name inside `std/`, contents)
const FILES: &[(&str, &str)] = &[
    ("math2d/math2d.kl", include_str!("../std/math2d/math2d.kl")),
    ("game/game.kl", include_str!("../std/game/game.kl")),
    ("game/game_glue.rs", include_str!("../std/game/game_glue.rs")),
    ("fs/fs.kl", include_str!("../std/fs/fs.kl")),
    ("fs/fs_glue.rs", include_str!("../std/fs/fs_glue.rs")),
    ("reactive/reactive.kl", include_str!("../std/reactive/reactive.kl")),
    ("reactive/reactive_glue.rs", include_str!("../std/reactive/reactive_glue.rs")),
    ("http/server.native.kl", include_str!("../std/http/server.native.kl")),
    ("http/server_glue.rs", include_str!("../std/http/server_glue.rs")),
    ("http/http.kl", include_str!("../std/http/http.kl")),
    ("http/http_glue.rs", include_str!("../std/http/http_glue.rs")),
    ("json/json.kl", include_str!("../std/json/json.kl")),
    ("web/web.kl", include_str!("../std/web/web.kl")),
];

/// The folder holding this compiler version's std files, written if missing or stale.
pub fn dir() -> Result<PathBuf> {
    let dir = std::env::temp_dir().join("kalinga-build").join(format!("std-modules-{}", env!("CARGO_PKG_VERSION")));
    std::fs::create_dir_all(&dir).map_err(DriverError::io("create", &dir))?;
    for (name, text) in FILES {
        let path = dir.join(name);
        if let Some(folder) = path.parent() {
            std::fs::create_dir_all(folder).map_err(DriverError::io("create", folder))?;
        }
        if std::fs::read_to_string(&path).ok().as_deref() != Some(*text) {
            std::fs::write(&path, text).map_err(DriverError::io("write", &path))?;
        }
    }
    Ok(dir)
}

/// The bundled modules' names (`"math2d"`, ...).
pub fn modules() -> Vec<&'static str> {
    let mut names: Vec<_> = FILES
        .iter()
        .filter(|(n, _)| n.ends_with(".kl"))
        .filter_map(|(n, _)| n.split_once('/').map(|(module, _)| module))
        .collect();
    names.sort();
    names.dedup();
    names
}

pub fn has(module: &str) -> bool {
    modules().contains(&module)
}

/// Select embedded sources only, ignoring stale files in the extraction cache.
pub fn files(module: &str, web: bool) -> Result<Vec<PathBuf>> {
    let base = dir()?;
    Ok(sources(module)
        .filter(|(name, _)| !web || !name.ends_with(".native.kl"))
        .map(|(name, _)| base.join(name))
        .collect())
}

fn sources(module: &str) -> impl Iterator<Item = &'static (&'static str, &'static str)> {
    FILES.iter().filter(move |(n, _)| n.ends_with(".kl") && n.split_once('/').is_some_and(|(m, _)| m == module))
}

/// The migration reads the same public API as normal compilation.
pub fn exports(module: &str) -> Option<std::collections::HashSet<String>> {
    if !has(module) {
        return None;
    }
    let mut names = std::collections::HashSet::new();
    for (_, source) in sources(module) {
        let tokens = kalinga_syntax::lexer::lex(source, 0).ok()?;
        names.extend(kalinga_syntax::parser::parse(tokens).ok()?.exports);
    }
    Some(names)
}
