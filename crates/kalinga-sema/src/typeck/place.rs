//! Assignments, the places they store into, and field and operator lookups.

use kalinga_syntax::ast::*;
use kalinga_syntax::error::{Result, Span, err};

use super::{Checker, Ctx};
use crate::model::{StructOp, object_parts};
use crate::suggest::unknown;
use crate::tast::*;
use crate::types::{Type, subst};

impl Checker<'_> {
    pub(super) fn assign(&self, cx: &mut Ctx, target: &Expr, op: AssignOp, value: &Expr) -> Result<TStmt> {
        // A field of a base-class reference: go through the generated setter.
        if let ExprKind::Field(recv, f) = &target.kind
            && !matches!(recv.kind, ExprKind::SelfRef)
            && self.static_owner(cx, recv).is_none()
        {
            let recv_t = self.expr(cx, recv, None)?;
            if let Some((c, targs)) = object_parts(&recv_t.ty)
                && self.m.has_subclasses(c)
            {
                let ft = subst(&self.field_type(cx, c, f, target.pos)?, &self.m.bindings(c, targs));
                self.check_settable(cx, c, f, target.pos)?;
                self.note_field(target.pos, &recv_t.ty, f, &ft);
                let value = self.assign_value(cx, op, &ft, value)?;
                return Ok(TStmt::SetField { recv: recv_t, field: f.clone(), op, value });
            }
        }
        // `m[k] = v` inserts (the key may be new).
        if let (ExprKind::Index(base, key), AssignOp::Set) = (&target.kind, op) {
            let map = self.place(cx, base)?;
            if let Type::Map(k, vt) = map.ty().clone() {
                let value = self.expr_to(cx, value, &vt)?;
                let key = self.expr_to(cx, key, &k)?;
                return Ok(TStmt::MapInsert { map, key, value });
            }
        }
        let place = self.place(cx, target)?;
        if op != AssignOp::Set
            && let Type::Struct(st, sargs) = place.ty().clone()
        {
            return self.struct_assign(cx, place, &st, &sargs, op, value);
        }
        let ty = place.ty().clone();
        let value = self.assign_value(cx, op, &ty, value)?;
        Ok(TStmt::Assign { place, op, value })
    }

    /// `v += w` on a struct, with its `op +`.
    fn struct_assign(
        &self,
        cx: &mut Ctx,
        place: TPlace,
        st: &str,
        sargs: &[Type],
        op: AssignOp,
        value: &Expr,
    ) -> Result<TStmt> {
        let bin = match op {
            AssignOp::Add => BinOp::Add,
            AssignOp::Sub => BinOp::Sub,
            AssignOp::Mul => BinOp::Mul,
            AssignOp::Div => BinOp::Div,
            _ => BinOp::Rem,
        };
        let v = self.expr(cx, value, None)?;
        let ty = place.ty().clone();
        let Some(o) = self.find_op(st, sargs, bin, Some(&v.ty)) else {
            return err(format!("`{}` has no `op {}` taking a `{}`", ty, bin.rust(), v.ty), value.pos);
        };
        if o.ret != ty {
            return err(
                format!("`{}=` needs `op {}` to return `{}`, but it returns `{}`", bin.rust(), bin.rust(), st, o.ret),
                value.pos,
            );
        }
        let param = o.param.clone().unwrap_or(Type::Void);
        let value = self.convert(v, &param)?;
        Ok(TStmt::StructAssign { place, index: o.index, value })
    }

    fn assign_value(&self, cx: &mut Ctx, op: AssignOp, ty: &Type, value: &Expr) -> Result<TExpr> {
        if op != AssignOp::Set {
            let ok = match op {
                AssignOp::Add => matches!(ty, Type::Int | Type::Float | Type::Str),
                _ => matches!(ty, Type::Int | Type::Float),
            };
            if !ok {
                return err(format!("`{}=` is not supported for `{}`", op_sym(op), ty), value.pos);
            }
        }
        self.expr_to(cx, value, ty)
    }

    /// Where an assignment (or a method that changes its receiver) stores into.
    pub(super) fn place(&self, cx: &mut Ctx, e: &Expr) -> Result<TPlace> {
        let p = self.place_kind(cx, e)?;
        self.note_place(cx, e, &p);
        Ok(p)
    }

    fn place_kind(&self, cx: &mut Ctx, e: &Expr) -> Result<TPlace> {
        match &e.kind {
            ExprKind::Ident(name) => match cx.lookup(name) {
                Some(v) if v.mutable && v.shared => Ok(TPlace::SharedLocal { name: name.clone(), ty: v.ty }),
                Some(v) if v.mutable => Ok(TPlace::Local { name: name.clone(), ty: v.ty }),
                // A lambda changes a `var` from outside: it is shared (`body` checks again).
                Some(v) if v.captured && v.is_var => {
                    self.shared.borrow_mut().insert(v.decl);
                    err(format!("`{}` is changed inside a lambda", name), e.pos)
                }
                // The hidden local of a `?.` chain.
                Some(_) if name.starts_with("__opt") => err("cannot change a value through `?.`", e.pos),
                Some(_) => err(
                    format!("cannot change `{}`: it is fixed (declare it `var {}` to change it)", name, name),
                    e.pos,
                ),
                None if self.m.consts.contains_key(name) => {
                    err(format!("`{}` is a fixed value and cannot be changed", name), e.pos)
                }
                None => {
                    let locals = cx.visible();
                    unknown(format!("unknown variable `{}`", name), e.pos, name, locals.iter().map(|(n, _)| n.as_str()))
                }
            },
            ExprKind::Field(recv, f) => self.field_place(cx, recv, f, e.pos),
            ExprKind::Index(base, idx) => {
                let base = self.place(cx, base)?;
                let (index, ty) = match base.ty().clone() {
                    Type::Map(k, v) => (self.expr_to(cx, idx, &k)?, *v),
                    Type::Array(elem) => (self.expr_to(cx, idx, &Type::Int)?, *elem),
                    Type::Str => {
                        return err(
                            "a string cannot be changed in place; build a new one (with `+`, a slice or `replace`)",
                            e.pos,
                        );
                    }
                    other => return err(format!("cannot index into `{}`", other), e.pos),
                };
                Ok(TPlace::Index { base: Box::new(base), index: Box::new(index), ty })
            }
            ExprKind::SelfRef => err("cannot assign to `self`", e.pos),
            _ => err("cannot assign to this expression", e.pos),
        }
    }

    /// `Type` in `Type.NAME`: a class or struct name that no local variable hides.
    pub(super) fn static_owner<'e>(&self, cx: &Ctx, recv: &'e Expr) -> Option<&'e String> {
        match &recv.kind {
            ExprKind::Ident(n) if cx.lookup(n).is_none() && self.m.static_values_of(n).is_some() => Some(n),
            _ => None,
        }
    }

    fn field_place(&self, cx: &mut Ctx, recv: &Expr, f: &str, pos: Span) -> Result<TPlace> {
        if let Some(n) = self.static_owner(cx, recv) {
            return match self.m.static_value(n, f) {
                Some(s) if s.mutable => Ok(TPlace::Static { owner: n.clone(), name: f.to_string(), ty: s.ty.clone() }),
                Some(_) => err(format!("`{}.{}` is fixed; declare it `static var` to change it", n, f), pos),
                None => err(format!("`{}` has no `static var` named `{}`", n, f), pos),
            };
        }
        if self.type_receiver(cx, recv).is_some() {
            return err("cannot assign to an enum variant", pos);
        }
        if matches!(recv.kind, ExprKind::SelfRef) {
            if let Some(st) = cx.strukt.clone() {
                if cx.is_async {
                    return err("an `async fn` of a struct works on a copy of it, so it cannot change `self`", pos);
                }
                if !cx.self_mut {
                    return err("this method changes `self`; declare it `mut fn`", pos);
                }
                let sargs = self.struct_param_args(&st);
                let ty = self.struct_field_type(cx, &st, &sargs, f, pos)?;
                self.check_struct_settable(&st, f, pos)?;
                return Ok(TPlace::SelfField { field: f.to_string(), ty, wrapped: false });
            }
            let class = self.self_class(cx, recv.pos)?;
            let ty = self.field_type(cx, &class, f, pos)?;
            self.check_settable(cx, &class, f, pos)?;
            return Ok(TPlace::SelfField { field: f.to_string(), ty, wrapped: self.m.is_wrapped_field(&class, f) });
        }
        let recv_t = self.expr(cx, recv, None)?;
        match recv_t.ty.clone() {
            // A field of a struct value: change it where the struct lives.
            Type::Struct(st, sargs) => {
                let ty = self.struct_field_type(cx, &st, &sargs, f, pos)?;
                if self.m.structs[&st].private_set_fields.contains(f) && cx.strukt.as_deref() != Some(st.as_str()) {
                    return err(format!("`{}` can only be changed inside `{}` (it is `private(set)`)", f, st), pos);
                }
                self.check_struct_settable(&st, f, pos)?;
                let base = self.place(cx, recv)?;
                Ok(TPlace::StructField { base: Box::new(base), field: f.to_string(), ty })
            }
            Type::Class(c) | Type::Generic(c, _) if !self.m.has_subclasses(&c) => {
                let (_, targs) = object_parts(&recv_t.ty).unwrap_or_default();
                let ty = subst(&self.field_type(cx, &c, f, pos)?, &self.m.bindings(&c, targs));
                self.check_settable(cx, &c, f, pos)?;
                let wrapped = self.m.is_wrapped_field(&c, f);
                Ok(TPlace::ObjectField { recv: Box::new(recv_t), field: f.to_string(), ty, wrapped })
            }
            Type::Class(_) | Type::Generic(..) => err(
                "cannot modify part of a field through a base-class reference; add a method to the class instead",
                pos,
            ),
            other => err(format!("`{}` has no fields", other), pos),
        }
    }

    /// Type of a class's field, checking `private`.
    pub(super) fn field_type(&self, cx: &Ctx, class: &str, field: &str, pos: Span) -> Result<Type> {
        match self.m.all_fields(class).into_iter().find(|(n, _, _)| n == field) {
            Some((_, t, owner)) => {
                if self.m.classes[&owner].private_fields.contains(field) && cx.class.as_deref() != Some(owner.as_str())
                {
                    return err(format!("field `{}` is private to `{}`", field, owner), pos);
                }
                Ok(t)
            }
            None => {
                let fields = self.m.all_fields(class);
                unknown(
                    format!("`{}` has no field `{}`", class, field),
                    pos,
                    field,
                    fields.iter().map(|(n, _, _)| n.as_str()),
                )
            }
        }
    }

    /// A `private(set)` field of class `class` (or a base class) is changed only inside the
    /// class that declares it.
    /// A fixed field (no `var`) is set only by its default or its own class's `init`.
    fn check_settable(&self, cx: &Ctx, class: &str, field: &str, pos: Span) -> Result<()> {
        let Some((_, _, owner)) = self.m.all_fields(class).into_iter().find(|(n, _, _)| n == field) else {
            return Ok(());
        };
        let info = &self.m.classes[&owner];
        let inside = cx.class.as_deref() == Some(owner.as_str());
        if info.fixed_fields.contains(field) && !(inside && cx.in_init) {
            return err(
                format!(
                    "cannot change `{}`: it is a fixed field of `{}`, set only in its `init` (declare it `var {}` to change it)",
                    field, owner, field
                ),
                pos,
            );
        }
        if info.private_set_fields.contains(field) && !inside {
            return err(format!("`{}` can only be changed inside `{}` (it is `private(set)`)", field, owner), pos);
        }
        Ok(())
    }

    /// A struct's fixed field (no `var`) is set when the struct is built, never after.
    fn check_struct_settable(&self, st: &str, field: &str, pos: Span) -> Result<()> {
        if self.m.structs[st].fixed_fields.contains(field) {
            return err(
                format!(
                    "cannot change `{}`: it is a fixed field of `{}` (declare it `var {}` to change it)",
                    field, st, field
                ),
                pos,
            );
        }
        Ok(())
    }

    /// Type of struct field `f` (with the struct's type arguments), checking `private`.
    pub(super) fn struct_field_type(&self, cx: &Ctx, st: &str, args: &[Type], f: &str, pos: Span) -> Result<Type> {
        let info = &self.m.structs[st];
        match info.fields.iter().find(|(n, _)| n == f) {
            Some((_, t)) => {
                if info.private_fields.contains(f) && cx.strukt.as_deref() != Some(st) {
                    return err(format!("field `{}` is private to `{}`", f, st), pos);
                }
                Ok(subst(t, &self.m.struct_bindings(st, args)))
            }
            None if info.methods.contains_key(f) => {
                err(format!("`{}` is a method of `{}`; call it with `()`", f, st), pos)
            }
            None => {
                unknown(format!("`{}` has no field `{}`", st, f), pos, f, info.fields.iter().map(|(n, _)| n.as_str()))
            }
        }
    }

    /// A struct's own type parameters, as type arguments (inside its methods).
    pub(super) fn struct_param_args(&self, st: &str) -> Vec<Type> {
        self.m.structs[st].tparams.iter().map(|t| Type::Param(t.clone())).collect()
    }

    /// The operator method of struct `st` for `op` with a right-hand side of type `rhs`.
    pub(super) fn find_op(&self, st: &str, args: &[Type], op: BinOp, rhs: Option<&Type>) -> Option<StructOp> {
        let map = self.m.struct_bindings(st, args);
        let ops: Vec<StructOp> = self.m.structs[st]
            .ops
            .iter()
            .filter(|o| o.op == op)
            .map(|o| StructOp {
                param: o.param.as_ref().map(|p| subst(p, &map)),
                ret: subst(&o.ret, &map),
                ..o.clone()
            })
            .collect();
        match rhs {
            None => ops.into_iter().find(|o| o.param.is_none()),
            Some(rt) => {
                let with_param: Vec<&StructOp> = ops.iter().filter(|o| o.param.is_some()).collect();
                with_param
                    .iter()
                    .find(|o| o.param.as_ref() == Some(rt))
                    .or_else(|| with_param.iter().find(|o| o.param.as_ref().is_some_and(|p| self.m.assignable(rt, p))))
                    .map(|o| (*o).clone())
            }
        }
    }
}

pub(super) fn op_sym(op: AssignOp) -> &'static str {
    match op {
        AssignOp::Set => "",
        AssignOp::Add => "+",
        AssignOp::Sub => "-",
        AssignOp::Mul => "*",
        AssignOp::Div => "/",
        AssignOp::Rem => "%",
    }
}
