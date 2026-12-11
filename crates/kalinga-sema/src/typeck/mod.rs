//! Type checking of function, method, operator and `init` bodies (and default values),
//! producing the typed tree (`crate::tast`).
//!
//! Each body is checked on its own: an error in one does not stop the others from being
//! checked, so a program's independent mistakes are all reported at once.

mod branch;
mod call;
mod expr;
mod lambda;
mod library;
mod method;
mod note;
mod place;
mod stmt;

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};

use kalinga_syntax::ast::*;
use kalinga_syntax::error::{Diagnostic, Result, Span, err};

use crate::index::Index;
use crate::model::{Bound, Bounds, ClassInfo, MethodGenerics, Model};
use crate::tast::*;
use crate::types::{Signature, Type, subst};

/// Checks every body in `prog`, which `m` describes.
pub fn check(prog: &Program, m: &Model) -> std::result::Result<TypedProgram, Vec<Diagnostic>> {
    analyze(prog, m).0
}

/// Like [`check`], and also returns what every name refers to, for editors.
pub fn analyze(prog: &Program, m: &Model) -> (std::result::Result<TypedProgram, Vec<Diagnostic>>, Index) {
    let c = Checker {
        m,
        self_values: RefCell::new(HashSet::new()),
        cast_targets: RefCell::new(HashSet::new()),
        index: RefCell::new(Index::default()),
        bounds: RefCell::new(Bounds::new()),
        shared: RefCell::new(HashSet::new()),
        chains: Cell::new(0),
    };
    let mut out = TypedProgram::default();
    let mut errors = vec![];
    for cname in &m.class_order {
        c.class_bodies(cname, &mut out, &mut errors);
    }
    for sname in &m.struct_order {
        c.struct_bodies(sname, &mut out, &mut errors);
    }
    for i in &prog.interfaces {
        c.interface_defaults(i, &mut out, &mut errors);
    }
    c.static_values(prog, &mut out, &mut errors);
    for t in &prog.tests {
        let mut cx = Ctx::new(None, Type::Void, false);
        let sig = Signature { params: vec![], ret: Type::Void };
        match c.body(&mut cx, sig, BodyDecl::of_fn(t)) {
            Ok(body) => out.tests.push(TTest { name: t.name.clone(), body, pos: t.pos }),
            Err(e) => errors.push(e),
        }
    }
    for f in &prog.functions {
        let sig = m.functions[&f.name].clone();
        let mut cx = Ctx::new(None, sig.ret.clone(), false);
        cx.tparams = f.tparams.clone();
        *c.bounds.borrow_mut() = m.fn_bounds.get(&f.name).cloned().unwrap_or_default();
        cx.is_async = f.is_async;
        match c.body(&mut cx, sig, BodyDecl::of_fn(f)) {
            Ok(b) => {
                out.functions.insert(f.name.clone(), b);
            }
            Err(e) => errors.push(e),
        }
    }
    out.self_values = c.self_values.into_inner();
    out.cast_targets = c.cast_targets.into_inner();
    let index = c.index.into_inner();
    (if errors.is_empty() { Ok(out) } else { Err(errors) }, index)
}

/// What the body of an `async fn` returns, from what calling it gives.
fn job_result(ret: Type) -> Type {
    match ret {
        Type::Async(t) => *t,
        other => other,
    }
}

/// What checking a body needs from its declaration.
struct BodyDecl<'a> {
    params: &'a [Param],
    stmts: &'a [Stmt],
    pos: Span,
    /// For messages: the function's name, `init` or `op +`.
    name: String,
    is_async: bool,
}

impl<'a> BodyDecl<'a> {
    fn of_fn(f: &'a FnDecl) -> Self {
        BodyDecl { params: &f.params, stmts: &f.body, pos: f.pos, name: f.name.clone(), is_async: f.is_async }
    }
}

#[derive(Clone)]
struct Var {
    ty: Type,
    /// Can be changed here (a `var`, not seen from inside a lambda as a copy).
    mutable: bool,
    /// Declared with `var`.
    is_var: bool,
    /// A `var` some lambda changes, so lambdas share it instead of copying it.
    shared: bool,
    /// Seen from inside a lambda that captured it.
    captured: bool,
    /// Where it is declared.
    decl: Span,
}

/// Variables from outside a lambda that its body uses.
#[derive(Clone)]
struct LambdaFrame {
    /// Scopes at or above this index belong to the lambda.
    boundary: usize,
    captures: RefCell<Vec<(String, Type)>>,
}

/// Where in the program a body is being checked.
#[derive(Clone)]
struct Ctx {
    scopes: Vec<HashMap<String, Var>>,
    /// Class whose method / init body this is.
    class: Option<String>,
    ret: Type,
    in_init: bool,
    /// Struct whose method or operator body this is.
    strukt: Option<String>,
    /// Inside a struct's `mut fn`: `self` may be changed.
    self_mut: bool,
    /// Inside a `static fn`: no `self`.
    is_static: bool,
    /// Inside an `async fn`: `await` is allowed.
    is_async: bool,
    loops: usize,
    /// Lambdas being checked, innermost last.
    lambdas: Vec<LambdaFrame>,
    /// Type parameters in scope (generic function or type).
    tparams: Vec<String>,
    /// Inside an interface's default method: the interface (with its own type parameters).
    iface: Option<String>,
}

impl Ctx {
    fn new(class: Option<String>, ret: Type, in_init: bool) -> Ctx {
        Ctx {
            scopes: vec![HashMap::new()],
            class,
            ret,
            in_init,
            strukt: None,
            self_mut: false,
            is_static: false,
            is_async: false,
            loops: 0,
            lambdas: vec![],
            tparams: vec![],
            iface: None,
        }
    }

    /// Finds a variable. Variables from outside the current lambda are recorded as captures
    /// and are read-only inside it.
    fn lookup(&self, name: &str) -> Option<Var> {
        let idx = (0..self.scopes.len()).rev().find(|i| self.scopes[*i].contains_key(name))?;
        let mut var = self.scopes[idx][name].clone();
        for frame in &self.lambdas {
            if idx < frame.boundary {
                // A copy, unless a lambda changes it.
                var.mutable &= var.shared;
                var.captured = true;
                let mut caps = frame.captures.borrow_mut();
                if !caps.iter().any(|(n, _)| n == name) {
                    caps.push((name.to_string(), var.ty.clone()));
                }
            }
        }
        Some(var)
    }

    /// `declare`, for a `var` that may be `shared` with lambdas that change it.
    fn declare_var(&mut self, name: &str, ty: Type, mutable: bool, shared: bool, pos: Span) -> Result<()> {
        let scope = self.scopes.last_mut().expect("a body always has a scope");
        if scope.contains_key(name) {
            return err(format!("`{}` is already declared in this scope", name), pos);
        }
        let var = Var { ty, mutable, is_var: mutable, shared: mutable && shared, captured: false, decl: pos };
        scope.insert(name.to_string(), var);
        Ok(())
    }

    /// Finds a variable without recording it as a lambda capture.
    fn peek(&self, name: &str) -> Option<&Var> {
        self.scopes.iter().rev().find_map(|s| s.get(name))
    }

    /// Every variable in scope (inner ones hide outer ones of the same name), sorted.
    fn visible(&self) -> Vec<(String, Type)> {
        let mut out: Vec<(String, Type)> = vec![];
        for scope in self.scopes.iter().rev() {
            for (n, v) in scope {
                if !out.iter().any(|(o, _)| o == n) {
                    out.push((n.clone(), v.ty.clone()));
                }
            }
        }
        out.sort_by(|a, b| a.0.cmp(&b.0));
        out
    }

    /// Runs `f` in a new innermost scope.
    fn scoped<T>(&mut self, f: impl FnOnce(&mut Ctx) -> Result<T>) -> Result<T> {
        self.scopes.push(HashMap::new());
        let r = f(self);
        self.scopes.pop();
        r
    }
}

struct Checker<'a> {
    m: &'a Model,
    /// Classes whose methods use `self` as a value.
    self_values: RefCell<HashSet<String>>,
    /// Classes used as the target of `as` / `is`.
    cast_targets: RefCell<HashSet<String>>,
    /// What names refer to, for editors.
    index: RefCell<Index>,
    /// The bounds of the type parameters in scope (the generic item being checked).
    bounds: RefCell<Bounds>,
    /// Where the `var`s that a lambda changes are declared: lambdas share these.
    shared: RefCell<HashSet<Span>>,
    /// How many `?.` chains have been checked, to name their hidden locals.
    chains: Cell<usize>,
}

impl Checker<'_> {
    fn class_bodies(&self, cname: &str, out: &mut TypedProgram, errors: &mut Vec<Diagnostic>) {
        let info = &self.m.classes[cname];
        *self.bounds.borrow_mut() = info.bounds.clone();
        errors.extend(self.check_base_args(info).err());
        for f in &info.decl.fields {
            let (Some(e), Some((_, ty))) = (&f.default, info.fields.iter().find(|(n, _)| n == &f.name)) else {
                continue;
            };
            let mut cx = Ctx::new(None, Type::Void, false);
            cx.tparams = info.tparams.clone();
            match self.expr_to(&mut cx, e, ty) {
                Ok(v) => {
                    out.field_defaults.insert((cname.to_string(), f.name.clone()), v);
                }
                Err(e) => errors.push(e),
            }
        }
        for meth in &info.decl.methods {
            let key = (cname.to_string(), meth.name.clone());
            if meth.is_abstract {
                out.methods.insert(key, None);
                continue;
            }
            let sig = if meth.is_static { info.statics[&meth.name].clone() } else { info.methods[&meth.name].clone() };
            // A method's own type parameters are in scope in its body, as written.
            let generics = info.generic_methods.get(&meth.name);
            let mut sig = generics.map_or(sig, MethodGenerics::body_sig);
            if meth.is_async && !meth.is_static {
                sig.ret = job_result(sig.ret);
                // The job holds on to the object.
                self.self_values.borrow_mut().insert(cname.to_string());
            }
            let mut cx = Ctx::new(Some(cname.to_string()), sig.ret.clone(), false);
            cx.tparams = info.tparams.iter().chain(&meth.tparams).cloned().collect();
            let mut bounds = info.bounds.clone();
            bounds.extend(generics.into_iter().flat_map(|g| g.bounds.clone()));
            *self.bounds.borrow_mut() = bounds;
            cx.is_static = meth.is_static;
            cx.is_async = meth.is_async;
            match self.body(&mut cx, sig, BodyDecl::of_fn(meth)) {
                Ok(b) if meth.is_static => {
                    out.statics.insert(key, b);
                }
                Ok(b) => {
                    out.methods.insert(key, Some(b));
                }
                Err(e) => errors.push(e),
            }
        }
        *self.bounds.borrow_mut() = info.bounds.clone();
        if let (Some(init), Some(sig)) = (&info.decl.init, &info.init) {
            let mut cx = Ctx::new(Some(cname.to_string()), Type::Void, true);
            cx.tparams = info.tparams.clone();
            let decl = BodyDecl {
                params: &init.params,
                stmts: &init.body,
                pos: init.pos,
                name: "init".into(),
                is_async: false,
            };
            match self.body(&mut cx, sig.clone(), decl) {
                Ok(b) => {
                    out.inits.insert(cname.to_string(), b);
                }
                Err(e) => errors.push(e),
            }
        }
    }

    /// The type arguments of a generic base class must meet its bounds.
    fn check_base_args(&self, info: &ClassInfo) -> Result<()> {
        let Some(p) = &info.parent else { return Ok(()) };
        let parent = &self.m.classes[p];
        let map = self.m.bindings(p, &info.parent_args);
        for (tp, t) in parent.tparams.iter().zip(&info.parent_args) {
            for b in parent.bounds.get(tp).into_iter().flatten() {
                let b = match b {
                    Bound::Interface(i, args) => {
                        Bound::Interface(i.clone(), args.iter().map(|a| subst(a, &map)).collect())
                    }
                    other => other.clone(),
                };
                if !self.satisfies(t, &b) {
                    let pos = info.decl.bases.iter().find(|(n, _)| n == p).map_or(info.decl.pos, |(_, pos)| *pos);
                    return err(format!("`{}` does not satisfy `{}: {}` for `{}`", t, tp, b, p), pos);
                }
            }
        }
        Ok(())
    }

    /// Initial values of `const`s and `static var`s, checked like the body of a `static fn`
    /// of their type.
    fn static_values(&self, prog: &Program, out: &mut TypedProgram, errors: &mut Vec<Diagnostic>) {
        let owned = prog
            .classes
            .iter()
            .map(|c| (c.name.as_str(), &c.statics))
            .chain(prog.structs.iter().map(|s| (s.name.as_str(), &s.statics)))
            .chain(std::iter::once(("", &prog.consts)));
        for (owner, decls) in owned {
            for d in decls {
                let ty = match self.m.static_value(owner, &d.name) {
                    Some(s) => s.ty.clone(),
                    None => self.m.consts[&d.name].clone(),
                };
                let mut cx = Ctx::new(self.m.classes.get(owner).map(|_| owner.to_string()), Type::Void, false);
                cx.strukt = self.m.structs.get(owner).map(|_| owner.to_string());
                cx.is_static = true;
                match self.expr_to(&mut cx, &d.value, &ty) {
                    Ok(v) => {
                        if let Err(at) = compile_time(&v) {
                            let e = Diagnostic::error(
                                format!("`{}` is set when the program is compiled, so this cannot be computed here", d.name),
                                at,
                            )
                            .with_help(
                                "use literals, other fixed values, arrays, maps, tuples, enum variants and struct values; for an object, write `static var name: Type? = none` and set it when the program runs",
                            );
                            errors.push(e);
                        }
                        out.static_values.insert((owner.to_string(), d.name.clone()), v);
                    }
                    Err(e) => errors.push(e),
                }
            }
        }
    }

    /// The default bodies of interface `decl`'s methods. `self` is the interface value there:
    /// it can call the interface's methods, nothing else.
    fn interface_defaults(&self, decl: &InterfaceDecl, out: &mut TypedProgram, errors: &mut Vec<Diagnostic>) {
        let info = &self.m.interfaces[&decl.name];
        *self.bounds.borrow_mut() = Bounds::new();
        for meth in &decl.methods {
            let Some(stmts) = &meth.body else { continue };
            let Some((_, sig)) = info.methods.iter().find(|(n, _)| n == &meth.name) else { continue };
            let generics = info.generic_methods.get(&meth.name);
            let mut sig = generics.map_or(sig.clone(), MethodGenerics::body_sig);
            if meth.is_async {
                sig.ret = job_result(sig.ret);
            }
            *self.bounds.borrow_mut() = generics.map(|g| g.bounds.clone()).unwrap_or_default();
            let mut cx = Ctx::new(None, sig.ret.clone(), false);
            cx.tparams = info.tparams.iter().chain(&meth.tparams).cloned().collect();
            cx.iface = Some(decl.name.clone());
            cx.is_async = meth.is_async;
            let is_async = meth.is_async;
            let body = BodyDecl { params: &meth.params, stmts, pos: meth.pos, name: meth.name.clone(), is_async };
            match self.body(&mut cx, sig, body) {
                Ok(b) => {
                    out.iface_methods.insert((decl.name.clone(), meth.name.clone()), b);
                }
                Err(e) => errors.push(e),
            }
        }
    }

    fn struct_bodies(&self, name: &str, out: &mut TypedProgram, errors: &mut Vec<Diagnostic>) {
        let info = &self.m.structs[name];
        *self.bounds.borrow_mut() = info.bounds.clone();
        let struct_cx = |ret: Type| {
            let mut cx = Ctx::new(None, ret, false);
            cx.tparams = info.tparams.clone();
            cx.strukt = Some(name.to_string());
            cx
        };
        for meth in &info.decl.methods {
            let m = &info.methods[&meth.name];
            let mut sig = m.sig.clone();
            if meth.is_async && !meth.is_static {
                sig.ret = job_result(sig.ret);
            }
            let mut cx = struct_cx(sig.ret.clone());
            cx.self_mut = m.is_mut;
            cx.is_static = m.is_static;
            cx.is_async = meth.is_async;
            match self.body(&mut cx, sig, BodyDecl::of_fn(meth)) {
                Ok(b) => {
                    out.struct_methods.insert((name.to_string(), meth.name.clone()), b);
                }
                Err(e) => errors.push(e),
            }
        }
        for (o, decl) in info.ops.iter().zip(&info.decl.ops) {
            let sig = Signature {
                params: decl.params.iter().map(|p| p.name.clone()).zip(o.param.iter().cloned()).collect(),
                ret: o.ret.clone(),
            };
            let mut cx = struct_cx(o.ret.clone());
            let body = BodyDecl {
                params: &decl.params,
                stmts: &decl.body,
                pos: decl.pos,
                name: format!("op {}", o.op.rust()),
                is_async: false,
            };
            match self.body(&mut cx, sig, body) {
                Ok(b) => {
                    out.struct_ops.insert((name.to_string(), o.index), b);
                }
                Err(e) => errors.push(e),
            }
        }
    }

    /// Checks a function, method, operator or init body. When a lambda turns out to change
    /// a `var` from outside it, that `var` becomes shared and the body is checked again.
    fn body(&self, cx: &mut Ctx, sig: Signature, decl: BodyDecl) -> Result<TBody> {
        let start = cx.clone();
        loop {
            let shared = self.shared.borrow().len();
            let refs = self.index.borrow().refs.len();
            let r = self.body_once(cx, sig.clone(), &decl);
            if r.is_err() && self.shared.borrow().len() > shared {
                self.index.borrow_mut().refs.truncate(refs);
                *cx = start.clone();
                continue;
            }
            return r;
        }
    }

    fn body_once(&self, cx: &mut Ctx, sig: Signature, decl: &BodyDecl) -> Result<TBody> {
        for ((p, t), param) in sig.params.iter().zip(decl.params) {
            self.declare(cx, p, t.clone(), false, param.pos)?;
        }
        if sig.ret != Type::Void && !always_returns(decl.stmts) {
            return err(format!("`{}` must return a `{}` on every path", decl.name, sig.ret), decl.pos);
        }
        let stmts = self.stmts(cx, decl.stmts)?;
        Ok(TBody { sig, stmts, is_async: decl.is_async })
    }

    /// Type of `self` inside a class (generic classes use their own parameters).
    fn class_type(&self, class: &str) -> Type {
        self.m.self_type(class)
    }

    /// Type of `self` inside struct `st` (generic structs use their own parameters).
    fn struct_self_type(&self, st: &str) -> Type {
        Type::Struct(st.to_string(), self.m.structs[st].tparams.iter().map(|t| Type::Param(t.clone())).collect())
    }

    /// The class whose method this is, if `self` may be used here.
    fn self_class(&self, cx: &Ctx, pos: Span) -> Result<String> {
        if cx.is_static {
            return err("`self` is not available in a `static fn`", pos);
        }
        if !cx.lambdas.is_empty() && cx.class.is_some() {
            return err("`self` cannot be used inside a lambda; copy it first (`me = self`) and use `me`", pos);
        }
        if let Some(i) = &cx.iface {
            return err(format!("inside a default method of `{}`, `self` can only call `{}`'s methods", i, i), pos);
        }
        cx.class.clone().ok_or_else(|| Diagnostic::error("`self` is only available inside class methods", pos))
    }

    /// `e` converted to type `to`, or an error when it cannot be used as one.
    fn convert(&self, e: TExpr, to: &Type) -> Result<TExpr> {
        if &e.ty == to {
            return Ok(e);
        }
        if !self.assignable(&e.ty, to) {
            return err(format!("expected `{}`, found `{}`", to, e.ty), e.pos);
        }
        let pos = e.pos;
        // A type parameter becomes the interface it is bound to, and that one then `to`.
        if let Type::Param(p) = &e.ty
            && !self.m.assignable(&e.ty, to)
        {
            let target = if let Type::Optional(inner) = to { &**inner } else { to };
            if let Some(via) = self.param_bound_for(p, target) {
                let as_bound = TExpr { kind: TExprKind::Convert(Box::new(e)), ty: via, pos };
                return self.convert(as_bound, to);
            }
        }
        Ok(TExpr { kind: TExprKind::Convert(Box::new(e)), ty: to.clone(), pos })
    }

    /// `Model::assignable`, plus a type parameter where one of its bound interfaces is expected.
    fn assignable(&self, from: &Type, to: &Type) -> bool {
        if self.m.assignable(from, to) {
            return true;
        }
        match (from, to) {
            (Type::Param(p), Type::Interface(..)) => self.param_bound_for(p, to).is_some(),
            (f, Type::Optional(inner)) => self.assignable(f, inner),
            _ => false,
        }
    }

    /// The bound interface of `p` through which it can be used as `to` (an interface type).
    fn param_bound_for(&self, p: &str, to: &Type) -> Option<Type> {
        let Type::Interface(i, args) = to else { return None };
        let ifaces = self.param_interfaces(p);
        let (j, jargs) = ifaces.into_iter().find(|(j, jargs)| self.m.iface_args(j, jargs, i).as_ref() == Some(args))?;
        Some(Type::Interface(j, jargs))
    }

    /// The type arguments with which a value of type `t` is an `iface`, if it is one.
    fn iface_args_of(&self, t: &Type, iface: &str) -> Option<Vec<Type>> {
        match t {
            Type::Class(c) => self.m.class_iface_args(c, iface),
            Type::Generic(c, args) => self.m.object_iface_args(c, args, iface),
            Type::Interface(j, args) => self.m.iface_args(j, args, iface),
            Type::Param(p) => self.param_interfaces(p).iter().find_map(|(j, args)| self.m.iface_args(j, args, iface)),
            _ => None,
        }
    }

    /// Does the type parameter `p` in scope have a bound for which `f` holds?
    fn param_has(&self, p: &str, f: impl Fn(&Bound) -> bool) -> bool {
        self.bounds.borrow().get(p).is_some_and(|bs| bs.iter().any(f))
    }

    /// The interfaces (with their type arguments) the type parameter `p` is bound to.
    fn param_interfaces(&self, p: &str) -> Vec<(String, Vec<Type>)> {
        let bounds = self.bounds.borrow();
        let all = bounds.get(p).into_iter().flatten();
        all.filter_map(|b| if let Bound::Interface(i, args) = b { Some((i.clone(), args.clone())) } else { None })
            .collect()
    }

    /// Can `t` values be printed? A type parameter can with a `Show` bound.
    fn showable(&self, t: &Type) -> bool {
        self.m.showable_with(t, &|p| self.param_has(p, |b| *b == Bound::Show))
    }

    /// Can `t` values be compared with `==`? A type parameter can with `Eq` or `Ord`.
    fn comparable(&self, t: &Type) -> bool {
        self.m.comparable_with(t, &|p| self.param_has(p, |b| matches!(b, Bound::Eq | Bound::Ord)))
    }

    /// Can `t` values be ordered (`<`, `sort`)? Numbers, strings, booleans, objects whose
    /// class has `Ord`, and type parameters with an `Ord` bound.
    fn ordered(&self, t: &Type) -> bool {
        self.m.ordered_with(t, &|p| self.param_has(p, |b| *b == Bound::Ord))
    }

    /// Does the type argument `t` meet the bound `b`?
    fn satisfies(&self, t: &Type, b: &Bound) -> bool {
        match b {
            Bound::Show => self.showable(t),
            Bound::Eq => self.comparable(t),
            Bound::Ord => self.ordered(t),
            Bound::Interface(i, args) => self.assignable(t, &Type::Interface(i.clone(), args.clone())),
        }
    }

    /// `e` checked with `to` as the expected type, then converted to it.
    fn expr_to(&self, cx: &mut Ctx, e: &Expr, to: &Type) -> Result<TExpr> {
        let t = self.expr(cx, e, Some(to))?;
        self.convert(t, to)
    }
}

fn texpr(kind: TExprKind, ty: Type, pos: Span) -> TExpr {
    TExpr { kind, ty, pos }
}

/// "; add a bound: `<T: Eq>`" when `t` is a type parameter, "; add `: Eq` to `Dog`" for a class.
fn bound_hint(t: &Type, bound: &str) -> String {
    match t {
        Type::Param(p) => format!("; add a bound: `<{}: {}>`", p, bound),
        Type::Class(c) => format!("; add `: {}` to `{}`", bound.replace(" + ", ", "), c),
        _ => String::new(),
    }
}

/// Conservative check that a body returns on every path.
fn always_returns(stmts: &[Stmt]) -> bool {
    match stmts.last().map(|s| &s.kind) {
        Some(StmtKind::Return(_)) => true,
        Some(StmtKind::If { then, otherwise: Some(o), .. })
        | Some(StmtKind::IfLet { then, otherwise: Some(o), .. }) => always_returns(then) && always_returns(o),
        Some(StmtKind::While { cond: Expr { kind: ExprKind::Bool(true), .. }, body }) => !has_break(body),
        // Non-exhaustive matches are rejected when the match is checked.
        Some(StmtKind::Match { arms, .. }) => arms.iter().all(|a| always_returns(&a.body)),
        _ => false,
    }
}

/// Does a loop body contain a `break` for this loop (not nested loops)?
fn has_break(stmts: &[Stmt]) -> bool {
    stmts.iter().any(|s| match &s.kind {
        StmtKind::Break => true,
        StmtKind::If { then, otherwise, .. } | StmtKind::IfLet { then, otherwise, .. } => {
            has_break(then) || otherwise.as_deref().is_some_and(has_break)
        }
        StmtKind::Match { arms, .. } => arms.iter().any(|a| has_break(&a.body)),
        _ => false,
    })
}

/// Whether a `static` or top-level value is known at compile time: literals, other fixed
/// values, operators on them, and arrays, maps, tuples, enum variants and struct values
/// built from them. `Err` is the first part that is computed at run time.
fn compile_time(e: &TExpr) -> std::result::Result<(), Span> {
    let all = |xs: &[TExpr]| xs.iter().try_for_each(compile_time);
    match &e.kind {
        TExprKind::Int(_)
        | TExprKind::Float(_)
        | TExprKind::Str(_)
        | TExprKind::Bool(_)
        | TExprKind::None
        | TExprKind::Static { .. }
        | TExprKind::MathConst(_) => Ok(()),
        TExprKind::Convert(x) | TExprKind::Neg(x) | TExprKind::Not(x) => compile_time(x),
        TExprKind::Binary(_, a, b) => compile_time(a).and(compile_time(b)),
        TExprKind::Array(xs) | TExprKind::Tuple(xs) => all(xs),
        TExprKind::Map(kv) => kv.iter().try_for_each(|(k, v)| compile_time(k).and(compile_time(v))),
        TExprKind::Interp(parts) => parts.iter().try_for_each(|p| match p {
            TInterp::Lit(_) => Ok(()),
            TInterp::Expr(x) => compile_time(x),
        }),
        TExprKind::Variant { args, .. } => all(args),
        TExprKind::Call { callee: Callee::StructNew { .. }, args } => all(args),
        _ => Err(e.pos),
    }
}
