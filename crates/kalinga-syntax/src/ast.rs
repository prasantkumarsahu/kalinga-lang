use crate::error::Span;

#[derive(Debug, Clone, PartialEq)]
pub enum TypeExpr {
    Int,
    Float,
    Bool,
    Str,
    Void,
    /// A class, interface or enum name, with type arguments for generic classes.
    Named(String, Vec<TypeExpr>, Span),
    Array(Box<TypeExpr>),
    Map(Box<TypeExpr>, Box<TypeExpr>),
    Optional(Box<TypeExpr>),
    /// `fn(int, str) -> bool`
    Func(Vec<TypeExpr>, Box<TypeExpr>),
    /// `(int, str)`
    Tuple(Vec<TypeExpr>),
}

#[derive(Debug, Clone)]
pub struct Param {
    pub name: String,
    pub ty: TypeExpr,
    pub pos: Span,
}

/// The bounds of one type parameter: `T: Show + Shape + Store<int>`.
#[derive(Debug, Clone)]
pub struct BoundDecl {
    pub param: String,
    /// Interface names with their type arguments, or `Show`, `Eq`, `Ord`.
    pub names: Vec<(String, Vec<TypeExpr>, Span)>,
}

#[derive(Debug, Clone)]
pub struct FnDecl {
    pub name: String,
    /// `#[...]` lines written before it.
    pub attrs: Vec<Attribute>,
    /// Type parameters: `fn first<T>(...)`.
    pub tparams: Vec<String>,
    /// Bounds on the type parameters that have them.
    pub bounds: Vec<BoundDecl>,
    pub params: Vec<Param>,
    pub ret: TypeExpr,
    pub body: Vec<Stmt>,
    pub is_override: bool,
    pub is_private: bool,
    pub is_static: bool,
    /// `abstract fn` has no body.
    pub is_abstract: bool,
    /// `mut fn` in a struct: the method may change `self`.
    pub is_mut: bool,
    /// `async fn`: calling it gives an `Async<T>` to `await`.
    pub is_async: bool,
    pub pos: Span,
}

/// `#[name]` or `#[name("text", ...)]` before a declaration. Only `deprecated` exists so far.
#[derive(Debug, Clone)]
pub struct Attribute {
    pub name: String,
    pub args: Vec<String>,
    pub pos: Span,
}

#[derive(Debug, Clone)]
pub struct FieldDecl {
    pub name: String,
    /// `#[...]` lines written before it.
    pub attrs: Vec<Attribute>,
    pub ty: TypeExpr,
    pub default: Option<Expr>,
    pub is_private: bool,
    /// `private(set)`: readable anywhere, assignable only inside its class or struct.
    pub is_private_set: bool,
    /// `var name: T`: can be changed; other fields are set once (default or `init`).
    pub is_var: bool,
    pub pos: Span,
}

/// `const NAME: Type = value` at the top level or in a class or struct (used there as
/// `Type.NAME`), or `static var name: Type = value` in a class or struct: one variable
/// shared by all code on a thread.
#[derive(Debug, Clone)]
pub struct StaticDecl {
    pub name: String,
    /// `#[...]` lines written before it.
    pub attrs: Vec<Attribute>,
    pub ty: TypeExpr,
    pub value: Expr,
    /// `static var` rather than `const`.
    pub mutable: bool,
    pub pos: Span,
}

#[derive(Debug, Clone)]
pub struct InitDecl {
    pub params: Vec<Param>,
    pub body: Vec<Stmt>,
    pub pos: Span,
}

#[derive(Debug, Clone)]
pub struct ClassDecl {
    pub name: String,
    /// `#[...]` lines written before it.
    pub attrs: Vec<Attribute>,
    /// Type parameters: `class Stack<T>`.
    pub tparams: Vec<String>,
    pub bounds: Vec<BoundDecl>,
    /// Names after `:` — at most one class, any number of interfaces.
    pub bases: Vec<(String, Span)>,
    /// The type arguments of each base, in the same order (`Store<int>`).
    pub base_args: Vec<Vec<TypeExpr>>,
    pub fields: Vec<FieldDecl>,
    pub init: Option<InitDecl>,
    pub methods: Vec<FnDecl>,
    /// `const` and `static var` members, used as `Class.NAME`.
    pub statics: Vec<StaticDecl>,
    pub is_abstract: bool,
    pub pos: Span,
}

#[derive(Debug, Clone)]
pub struct MethodSig {
    pub name: String,
    /// `#[...]` lines written before it.
    pub attrs: Vec<Attribute>,
    /// The method's own type parameters: `fn map<R>(...)`.
    pub tparams: Vec<String>,
    pub bounds: Vec<BoundDecl>,
    pub params: Vec<Param>,
    pub ret: TypeExpr,
    /// `async fn`: calling it gives an `Async<T>` to `await`.
    pub is_async: bool,
    /// A default body: classes implementing the interface get it unless they override it.
    pub body: Option<Vec<Stmt>>,
    pub pos: Span,
}

#[derive(Debug, Clone)]
pub struct InterfaceDecl {
    pub name: String,
    /// `#[...]` lines written before it.
    pub attrs: Vec<Attribute>,
    /// Type parameters: `interface Store<T>`.
    pub tparams: Vec<String>,
    /// Super-interfaces after `:`.
    pub bases: Vec<(String, Span)>,
    /// The type arguments of each super-interface, in the same order.
    pub base_args: Vec<Vec<TypeExpr>>,
    pub methods: Vec<MethodSig>,
    pub pos: Span,
}

/// `op +(other: Vec2) -> Vec2 { ... }` inside a struct.
#[derive(Debug, Clone)]
pub struct OpDecl {
    /// `+`, `-`, `*`, `/` or `%`.
    pub op: BinOp,
    /// Empty for unary minus.
    pub params: Vec<Param>,
    pub ret: TypeExpr,
    pub body: Vec<Stmt>,
    pub pos: Span,
}

/// `struct Vec2 { x: float, y: float }`: a value type, copied on assignment.
#[derive(Debug, Clone)]
pub struct StructDecl {
    pub name: String,
    /// `#[...]` lines written before it.
    pub attrs: Vec<Attribute>,
    /// Type parameters: `struct Grid<T>`.
    pub tparams: Vec<String>,
    pub bounds: Vec<BoundDecl>,
    /// The built-in interfaces listed after `:` (`struct Version : Ord`).
    pub bases: Vec<(String, Span)>,
    pub fields: Vec<FieldDecl>,
    pub methods: Vec<FnDecl>,
    pub ops: Vec<OpDecl>,
    /// `const` and `static var` members, used as `Struct.NAME`.
    pub statics: Vec<StaticDecl>,
    pub pos: Span,
}

#[derive(Debug, Clone)]
pub struct CrateDep {
    pub name: String,
    pub version: String,
    pub features: Vec<String>,
    pub pos: Span,
}

/// A Rust function Kalinga can call.
#[derive(Debug, Clone)]
pub struct ExternFn {
    pub name: String,
    pub params: Vec<Param>,
    pub ret: TypeExpr,
    /// Rust path to call; defaults to `name` (found in a `use rust` file).
    pub path: Option<String>,
    /// `= rust { ... }`: an inline Rust body.
    pub body: Option<String>,
    /// `= js { ... }`: an inline JavaScript body, for web builds.
    pub js: Option<String>,
    pub pos: Span,
}

#[derive(Debug, Clone)]
pub struct VariantDecl {
    pub name: String,
    pub fields: Vec<Param>,
    pub pos: Span,
}

#[derive(Debug, Clone)]
pub struct EnumDecl {
    pub name: String,
    /// `#[...]` lines written before it.
    pub attrs: Vec<Attribute>,
    /// Type parameters: `enum Tree<T>`.
    pub tparams: Vec<String>,
    pub bounds: Vec<BoundDecl>,
    pub variants: Vec<VariantDecl>,
    pub pos: Span,
}

#[derive(Debug, Clone)]
pub struct Import {
    /// Dotted module path, with the package first.
    pub segments: Vec<String>,
    pub alias: Option<String>,
    pub pos: Span,
}

#[derive(Debug, Clone, Default)]
pub struct Program {
    /// Public declarations in this source file, before namespace resolution.
    pub exports: std::collections::HashSet<String>,
    pub imports: Vec<Import>,
    /// Set by the driver when the program uses `std.game`: `main` must then run on the
    /// process's main thread, which owns the window.
    pub main_thread: bool,
    /// `use rust "file.rs"`: Rust source files compiled into the program. After loading,
    /// the paths are absolute.
    pub rust_files: Vec<(String, Span)>,
    /// `use crate "name" = "version" [features [...]]`: crates.io dependencies.
    pub crates: Vec<CrateDep>,
    /// `extern type Name`: opaque Rust types.
    pub extern_types: Vec<(String, Span)>,
    /// `extern fn name(...) -> T [= "rust::path"]`
    pub extern_fns: Vec<ExternFn>,
    pub functions: Vec<FnDecl>,
    pub classes: Vec<ClassDecl>,
    pub interfaces: Vec<InterfaceDecl>,
    pub enums: Vec<EnumDecl>,
    pub structs: Vec<StructDecl>,
    /// Top-level `const NAME: Type = value`.
    pub consts: Vec<StaticDecl>,
    /// `test fn name() { ... }`, run by `kalinga test`.
    pub tests: Vec<FnDecl>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinOp {
    Add,
    Sub,
    Mul,
    Div,
    Rem,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    And,
    Or,
}

impl BinOp {
    pub fn rust(self) -> &'static str {
        match self {
            BinOp::Add => "+",
            BinOp::Sub => "-",
            BinOp::Mul => "*",
            BinOp::Div => "/",
            BinOp::Rem => "%",
            BinOp::Eq => "==",
            BinOp::Ne => "!=",
            BinOp::Lt => "<",
            BinOp::Le => "<=",
            BinOp::Gt => ">",
            BinOp::Ge => ">=",
            BinOp::And => "&&",
            BinOp::Or => "||",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnOp {
    Neg,
    Not,
}

#[derive(Debug, Clone)]
pub struct Expr {
    pub kind: ExprKind,
    pub pos: Span,
}

#[derive(Debug, Clone)]
pub enum ExprKind {
    Int(i64),
    Float(f64),
    Str(String),
    Bool(bool),
    None,
    SelfRef,
    Ident(String),
    Array(Vec<Expr>),
    /// `(a, b)`; parts are read as `t.0`, `t.1` (a `Field` named by the index).
    Tuple(Vec<Expr>),
    /// `{k: v, ...}`
    Map(Vec<(Expr, Expr)>),
    /// `"text {expr} text"`
    Interp(Vec<InterpPart>),
    Binary(BinOp, Box<Expr>, Box<Expr>),
    Unary(UnOp, Box<Expr>),
    /// `name(args)` / `name<T>(args)` — a function call or a constructor.
    Call(String, Vec<TypeExpr>, Vec<Expr>),
    /// `obj.name(args)`
    MethodCall(Box<Expr>, String, Vec<Expr>),
    /// `obj.name`
    Field(Box<Expr>, String),
    /// `opt?.name`: the field of an optional's value, or `none`.
    OptField(Box<Expr>, String),
    /// `opt?.name(args)`: calls the method on an optional's value, or gives `none`.
    OptMethodCall(Box<Expr>, String, Vec<Expr>),
    Index(Box<Expr>, Box<Expr>),
    /// `base[from..to]`; either end may be left out (`s[..3]`, `xs[2..]`).
    Slice(Box<Expr>, Option<Box<Expr>>, Option<Box<Expr>>),
    /// `super(args)` inside `init`
    SuperInit(Vec<Expr>),
    /// `super.name(args)`
    SuperCall(String, Vec<Expr>),
    /// `x as Dog` (an optional) or `x is Dog` (a bool)
    Downcast {
        value: Box<Expr>,
        class: String,
        test_only: bool,
    },
    /// `await expr`
    Await(Box<Expr>),
    /// `expr?`: unwrap an `Ok` / non-`none` value or return the error / `none` early.
    Try(Box<Expr>),
    /// `if cond { ... a } else { ... b }` used as a value. Each branch ends with an
    /// expression statement, its value; `else if` is an `otherwise` holding one `If`.
    If {
        /// `if let NAME = value`: `cond` is the optional value, and `then` sees `NAME`.
        binding: Option<String>,
        cond: Box<Expr>,
        then: Vec<Stmt>,
        otherwise: Vec<Stmt>,
    },
    /// `match value { Pattern => a, ... }` used as a value; each arm's body ends with an
    /// expression statement, its value.
    Match {
        value: Box<Expr>,
        arms: Vec<MatchArm>,
    },
    /// `name: value`, a named argument of a call.
    Named(String, Box<Expr>),
    /// `fn(x: int) -> int { ... }` or `fn(x) => x * 2`
    Lambda {
        params: Vec<(String, Option<TypeExpr>, Span)>,
        ret: Option<TypeExpr>,
        body: LambdaBody,
    },
}

impl Expr {
    /// The expressions directly inside this one, in source order. A lambda's body is left
    /// out: it runs when the lambda is called, not when this expression is evaluated.
    pub fn children(&self) -> Vec<&Expr> {
        match &self.kind {
            ExprKind::Int(_)
            | ExprKind::Float(_)
            | ExprKind::Str(_)
            | ExprKind::Bool(_)
            | ExprKind::None
            | ExprKind::SelfRef
            | ExprKind::Ident(_)
            | ExprKind::Lambda { .. } => vec![],
            ExprKind::Array(xs)
            | ExprKind::Tuple(xs)
            | ExprKind::Call(_, _, xs)
            | ExprKind::SuperInit(xs)
            | ExprKind::SuperCall(_, xs) => xs.iter().collect(),
            ExprKind::Map(entries) => entries.iter().flat_map(|(k, v)| [k, v]).collect(),
            ExprKind::Interp(parts) => parts
                .iter()
                .filter_map(|p| match p {
                    InterpPart::Expr(e) => Some(e),
                    InterpPart::Lit(_) => None,
                })
                .collect(),
            ExprKind::Binary(_, a, b) | ExprKind::Index(a, b) => vec![a, b],
            ExprKind::Unary(_, a)
            | ExprKind::Field(a, _)
            | ExprKind::OptField(a, _)
            | ExprKind::Await(a)
            | ExprKind::Try(a)
            | ExprKind::Downcast { value: a, .. }
            | ExprKind::Named(_, a) => vec![a],
            ExprKind::MethodCall(recv, _, args) | ExprKind::OptMethodCall(recv, _, args) => {
                std::iter::once(&**recv).chain(args).collect()
            }
            ExprKind::Slice(base, from, to) => {
                std::iter::once(&**base).chain(from.as_deref()).chain(to.as_deref()).collect()
            }
            // Statements inside the branches are not included, only the values they end with.
            ExprKind::If { cond, then, otherwise, .. } => {
                std::iter::once(&**cond).chain(block_value(then)).chain(block_value(otherwise)).collect()
            }
            ExprKind::Match { value, arms } => {
                std::iter::once(&**value).chain(arms.iter().filter_map(|a| block_value(&a.body))).collect()
            }
        }
    }
}

/// The expression a value block (a branch of an `if` or `match` expression) ends with.
pub fn block_value(stmts: &[Stmt]) -> Option<&Expr> {
    match stmts.last().map(|s| &s.kind) {
        Some(StmtKind::Expr(e)) => Some(e),
        _ => None,
    }
}

#[derive(Debug, Clone)]
pub enum LambdaBody {
    Expr(Box<Expr>),
    Block(Vec<Stmt>),
}

#[derive(Debug, Clone)]
pub enum InterpPart {
    Lit(String),
    Expr(Expr),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AssignOp {
    Set,
    Add,
    Sub,
    Mul,
    Div,
    Rem,
}

#[derive(Debug, Clone)]
pub enum ForIter {
    /// `a..b`, or `a..=b` when the flag is set.
    Range(Expr, Expr, bool),
    Each(Expr),
}

#[derive(Debug, Clone)]
pub enum Pattern {
    Wildcard,
    /// `Circle(r)` / `Shape.Circle(r)` / `Empty`; `_` bindings are skipped.
    Variant(String, Vec<String>),
    Int(i64),
    Str(String),
    Bool(bool),
    /// `(a, Circle(r), 0)`: one pattern per part of a tuple. Inside a tuple, a lower-case
    /// name that is not a variant (`Variant(name, [])` here) binds that part.
    Tuple(Vec<(Pattern, Span)>),
}

#[derive(Debug, Clone)]
pub struct MatchArm {
    pub pattern: Pattern,
    pub body: Vec<Stmt>,
    pub pos: Span,
}

#[derive(Debug, Clone)]
pub struct Stmt {
    pub kind: StmtKind,
    pub pos: Span,
}

#[derive(Debug, Clone)]
pub enum StmtKind {
    /// `let (a, b) = value` (or `var`): takes a tuple apart.
    LetTuple {
        names: Vec<(String, Span)>,
        mutable: bool,
        value: Expr,
    },
    Let {
        name: String,
        mutable: bool,
        ty: Option<TypeExpr>,
        value: Expr,
    },
    Assign {
        target: Expr,
        op: AssignOp,
        value: Expr,
    },
    If {
        cond: Expr,
        then: Vec<Stmt>,
        otherwise: Option<Vec<Stmt>>,
    },
    IfLet {
        name: String,
        value: Expr,
        then: Vec<Stmt>,
        otherwise: Option<Vec<Stmt>>,
    },
    While {
        cond: Expr,
        body: Vec<Stmt>,
    },
    /// `while let name = optional { ... }`: runs while the value is not `none`.
    WhileLet {
        name: String,
        value: Expr,
        body: Vec<Stmt>,
    },
    Match {
        value: Expr,
        arms: Vec<MatchArm>,
    },
    /// `for var in iter` or `for index, var in iter` (index or key, then element or value).
    For {
        index: Option<String>,
        var: String,
        iter: ForIter,
        body: Vec<Stmt>,
    },
    Return(Option<Expr>),
    Break,
    Continue,
    Expr(Expr),
}
