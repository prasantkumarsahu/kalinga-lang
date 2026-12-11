//! Prints a type-checked program as Rust source.
//!
//! The input is the typed tree from `kalinga_sema::typeck`, so nothing here can fail: every
//! name is resolved and every conversion is explicit. Object model (see How It Works in
//! the docs): every object is `Rc<RefCell<Struct>>`. A class with subclasses is referred to
//! through `Rc<RefCell<dyn __I_Class>>` so calls dispatch dynamically; leaf classes use the
//! concrete struct for static dispatch.

// Library code reports problems instead of panicking.
#![warn(clippy::unwrap_used)]

mod expr;
mod items;
mod stmt;

use std::cell::{Cell, RefCell};
use std::collections::HashMap;

use kalinga_sema::tast::TypedProgram;
use kalinga_sema::{Model, Signature, Type, class_trait, erased_bounds, object_parts};
use kalinga_syntax::ast::Program;

/// What to generate.
pub struct Target<'a> {
    /// A program that runs the analysed file's `test fn`s instead of `main`.
    pub tests: bool,
    /// The source files' names (by `Span::file`), for the places messages point at.
    pub files: &'a [String],
}

/// The Rust source of a checked program.
pub fn generate(prog: &Program, model: &Model, typed: &TypedProgram, target: &Target) -> String {
    Gen {
        m: model,
        t: typed,
        tests: target.tests,
        files: target.files,
        params: RefCell::default(),
        me: Cell::new(Me::Borrowed),
    }
    .program(prog)
}

struct Gen<'a> {
    m: &'a Model,
    t: &'a TypedProgram,
    tests: bool,
    files: &'a [String],
    /// The Rust types that type parameters stand for in the code being written, when they
    /// are not Rust type parameters themselves: a generic base class's in the code its
    /// subclasses get, and a method's own.
    params: RefCell<HashMap<String, String>>,
    /// What `self` is in the code being written.
    me: Cell<Me>,
}

/// What `self` is in a method's body.
#[derive(Clone, Copy, PartialEq)]
enum Me {
    /// `&mut self` (or `&self`).
    Borrowed,
    /// The `Rc<RefCell<..>>` named `__me`: in an `async fn` of a class, whose job outlives
    /// the call and must not keep the object borrowed while it waits.
    Object,
    /// The copy named `__me`: in an `async fn` of a struct.
    Copy,
}

impl Gen<'_> {
    /// Writes code in which type parameters stand for the Rust types in `params`.
    fn with_params<T>(&self, params: HashMap<String, String>, write: impl FnOnce() -> T) -> T {
        let outer = self.params.replace(params);
        let out = write();
        self.params.replace(outer);
        out
    }

    /// `file:line` of a position, for messages.
    fn place_of(&self, pos: kalinga_syntax::error::Span) -> String {
        let file = self.files.get(pos.file as usize).map_or("?", String::as_str);
        format!("{}:{}", file, pos.line)
    }
}

const RUST_KEYWORDS: &[&str] = &[
    "as", "async", "await", "const", "dyn", "enum", "extern", "impl", "loop", "match", "mod", "move", "mut", "pub",
    "ref", "static", "struct", "trait", "type", "unsafe", "use", "where", "yield", "abstract", "become", "box", "do",
    "final", "macro", "priv", "typeof", "unsized", "virtual", "try", "gen", "union",
];

/// Rust identifier for a user-chosen variable, field or method name.
fn rid(name: &str) -> String {
    if name == "crate" || name == "Self" {
        format!("{}_", name)
    } else if RUST_KEYWORDS.contains(&name) {
        format!("r#{}", name)
    } else if name.starts_with(|c: char| c.is_uppercase()) {
        // Keep locals out of the type/constructor namespace (`None`, `Some`, ...).
        format!("__u_{}", name)
    } else {
        name.to_string()
    }
}

/// Rust name for a user function.
fn fn_id(name: &str) -> String {
    format!("kl_{}", name)
}

fn clone_if(code: String, ty: &Type) -> String {
    if ty.is_copy() { code } else { format!("{}.clone()", code) }
}

fn indent(n: usize) -> String {
    "    ".repeat(n)
}

impl Gen<'_> {
    fn rty(&self, t: &Type) -> String {
        match t {
            Type::Int => "i64".into(),
            Type::Float => "f64".into(),
            Type::Bool => "bool".into(),
            Type::Str => "String".into(),
            Type::Void | Type::NoneLit => "()".into(),
            Type::Array(i) => format!("Vec<{}>", self.rty(i)),
            Type::Map(k, v) => format!("BTreeMap<{}, {}>", self.rty(k), self.rty(v)),
            Type::Optional(i) => format!("Option<{}>", self.rty(i)),
            Type::Result(t, e) => format!("Result<{}, {}>", self.rty(t), self.rty(e)),
            Type::Channel(t) => format!("__Channel<{}>", self.rty(t)),
            Type::Shared(t) => format!("__Shared<{}>", self.rty(t)),
            Type::Task(t) => format!("__Task<{}>", self.rty(t)),
            Type::Async(t) => format!("__Async<{}>", self.rty(t)),
            Type::Class(c) | Type::Generic(c, _) => {
                let args = object_parts(t).unwrap_or_default().1;
                if self.m.has_subclasses(c) {
                    format!("Rc<RefCell<dyn {}>>", self.path(&class_trait(c), args))
                } else {
                    format!("Rc<RefCell<{}>>", self.path(c, args))
                }
            }
            Type::Interface(i, args) => format!("Rc<RefCell<dyn {}>>", self.path(i, args)),
            Type::Extern(e) => e.clone(),
            Type::Enum(e, args) if args.is_empty() => e.clone(),
            Type::Enum(e, args) => format!("{}<{}>", e, self.rtys(args)),
            Type::Struct(n, args) if args.is_empty() => n.clone(),
            Type::Struct(n, args) => format!("{}<{}>", n, self.rtys(args)),
            Type::Func(ps, r) if **r == Type::Void => format!("Rc<dyn Fn({})>", self.rtys(ps)),
            Type::Func(ps, r) => format!("Rc<dyn Fn({}) -> {}>", self.rtys(ps), self.rty(r)),
            Type::Tuple(parts) => format!("({})", self.rtys(parts)),
            Type::Unknown => "_".into(),
            Type::Param(_) if erased_bounds(t).is_some() => "__Any".into(),
            Type::Param(n) => self.params.borrow().get(n).unwrap_or(n).clone(),
        }
    }

    fn rtys(&self, ts: &[Type]) -> String {
        ts.iter().map(|t| self.rty(t)).collect::<Vec<_>>().join(", ")
    }

    /// A class's, class trait's or interface's name with its type arguments: `Store<i64>`.
    fn path(&self, name: &str, args: &[Type]) -> String {
        if args.is_empty() { name.to_string() } else { format!("{}<{}>", name, self.rtys(args)) }
    }

    /// `::<A, B>` for explicit type arguments (empty when there are none).
    fn turbofish(&self, types: &[Type]) -> String {
        if types.is_empty() { String::new() } else { format!("::<{}>", self.rtys(types)) }
    }

    /// Return type of a generated function; `async fn`s return `__Async<T>`.
    fn fn_ret(&self, t: &Type, is_async: bool) -> String {
        if is_async { format!(" -> {}", self.rty(&Type::Async(Box::new(t.clone())))) } else { self.ret_suffix(t) }
    }

    fn ret_suffix(&self, t: &Type) -> String {
        if *t == Type::Void { String::new() } else { format!(" -> {}", self.rty(t)) }
    }

    fn params_decl(&self, sig: &Signature) -> String {
        sig.params.iter().map(|(n, t)| format!("{}: {}", rid(n), self.rty(t))).collect::<Vec<_>>().join(", ")
    }

    fn params_names(&self, sig: &Signature) -> String {
        sig.params.iter().map(|(n, _)| rid(n)).collect::<Vec<_>>().join(", ")
    }

    fn comma_params(&self, sig: &Signature) -> String {
        if sig.params.is_empty() { String::new() } else { format!(", {}", self.params_decl(sig)) }
    }

    /// `code` (of type `from`) as type `to`: optional wrapping, upcasts, element-wise
    /// conversions. Type checking has made sure `from` can be used as `to`.
    fn convert(&self, code: String, from: &Type, to: &Type) -> String {
        if from == to {
            return code;
        }
        // Into and out of the box for a method's type parameters.
        if let Some(bounds) = erased_bounds(to) {
            let t = self.rty(from);
            let with = |b| match b {
                's' => format!(".with_show::<{}>()", t),
                'e' => format!(".with_eq::<{}>()", t),
                _ => format!(".with_ord::<{}>()", t),
            };
            return format!("__Any::of::<{}>({}){}", t, code, bounds.chars().map(with).collect::<String>());
        }
        if erased_bounds(from).is_some() {
            return format!("({}).get::<{}>()", code, self.rty(to));
        }
        match (from, to) {
            (Type::NoneLit, Type::Optional(_)) => "None".into(),
            (Type::Result(a, e), Type::Result(b, f)) if e != f => {
                let ok = self.convert("__v".into(), a, b);
                format!("({}).map(|__v| {}).map_err(|__v| {})", code, ok, self.convert("__v".into(), e, f))
            }
            (Type::Func(ps, r), Type::Func(qs, s)) => {
                let params: Vec<String> =
                    qs.iter().enumerate().map(|(i, q)| format!("__x{}: {}", i, self.rty(q))).collect();
                let args: Vec<String> =
                    qs.iter().zip(ps).enumerate().map(|(i, (q, p))| self.convert(format!("__x{}", i), q, p)).collect();
                format!(
                    "{{ let __g = {}; let __f: {} = Rc::new(move |{}| {}); __f }}",
                    code,
                    self.rty(to),
                    params.join(", "),
                    self.convert(format!("__g({})", args.join(", ")), r, s)
                )
            }
            (Type::Result(a, _), Type::Result(b, _)) | (Type::Optional(a), Type::Optional(b)) => {
                format!("({}).map(|__v| {})", code, self.convert("__v".into(), a, b))
            }
            (f, Type::Optional(inner)) => format!("Some({})", self.convert(code, f, inner)),
            (Type::Param(_), Type::Interface(i, _)) => format!("({}).__to_{}()", code, i),
            (
                Type::Class(_) | Type::Generic(..) | Type::Interface(..),
                Type::Class(_) | Type::Generic(..) | Type::Interface(..),
            ) => {
                format!("({} as {})", code, self.rty(to))
            }
            (Type::Map(_, a), Type::Map(_, b)) => format!(
                "({}).into_iter().map(|(__k, __v)| (__k, {})).collect::<BTreeMap<_, _>>()",
                code,
                self.convert("__v".into(), a, b)
            ),
            (Type::Tuple(a), Type::Tuple(b)) => {
                let names: Vec<String> = (0..a.len()).map(|i| format!("__p{}", i)).collect();
                let parts: Vec<String> =
                    names.iter().zip(a.iter().zip(b)).map(|(n, (x, y))| self.convert(n.clone(), x, y)).collect();
                format!("{{ let ({}) = {}; ({}) }}", names.join(", "), code, parts.join(", "))
            }
            (Type::Async(a), Type::Async(b)) => {
                let done = self.convert("__v".into(), a, b);
                format!("{{ let __j = {}; __Async::new(async move {{ let __v = __j.await; {} }}) }}", code, done)
            }
            (Type::Array(a), Type::Array(b)) => {
                format!("({}).into_iter().map(|__v| {}).collect::<Vec<_>>()", code, self.convert("__v".into(), a, b))
            }
            _ => code,
        }
    }
}

/// The start of every generated program.
const HEADER: &str = r#"// Generated by the Kalinga compiler. Do not edit.
#![allow(warnings)]
#![allow(arithmetic_overflow, unconditional_panic)]
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

"#;

/// The runtime support code pasted into every generated program, after `HEADER`. It lives
/// in `runtime/*.rs` as ordinary Rust, so it is compiled and linted on its own (see the
/// `runtime` test module below).
const RUNTIME: &str = concat!(
    include_str!("../runtime/show.rs"),
    include_str!("../runtime/compare.rs"),
    include_str!("../runtime/any.rs"),
    include_str!("../runtime/collections.rs"),
    include_str!("../runtime/random.rs"),
    include_str!("../runtime/threads.rs"),
    include_str!("../runtime/async_rt.rs"),
    include_str!("../runtime/channels.rs"),
    include_str!("../runtime/time.rs"),
    include_str!("../runtime/io.rs"),
    include_str!("../runtime/main.rs"),
);

/// Compiles the runtime as one module, so rustc and clippy check it like any other code.
#[cfg(test)]
#[allow(dead_code)]
mod runtime {
    use std::cell::RefCell;
    use std::collections::BTreeMap;
    use std::rc::Rc;

    include!("../runtime/show.rs");
    include!("../runtime/compare.rs");
    include!("../runtime/any.rs");
    include!("../runtime/collections.rs");
    include!("../runtime/random.rs");
    include!("../runtime/threads.rs");
    include!("../runtime/async_rt.rs");
    include!("../runtime/channels.rs");
    include!("../runtime/time.rs");
    include!("../runtime/io.rs");
    include!("../runtime/main.rs");
}
