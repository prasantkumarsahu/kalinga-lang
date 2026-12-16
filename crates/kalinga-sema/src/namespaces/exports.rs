//! Check exported signatures before internal symbol names replace source names.
use super::*;

struct Api<'a> {
    module: &'a str,
    exports: &'a HashSet<String>,
    owners: &'a HashMap<String, Vec<String>>,
    params: &'a [String],
}

impl Api<'_> {
    fn name(&self, n: &str, pos: Span) -> Result<()> {
        if !self.params.iter().any(|p| p == n)
            && !self.exports.contains(n)
            && self.owners.get(n).is_some_and(|us| us.iter().any(|u| u == self.module))
        {
            return err(format!("public signature exposes private type `{n}` in module `{}`", self.module), pos);
        }
        Ok(())
    }
    fn ty(&self, t: &TypeExpr) -> Result<()> {
        match t {
            TypeExpr::Named(n, args, pos) => {
                self.name(n, *pos)?;
                self.types(args)
            }
            TypeExpr::Array(v) | TypeExpr::Optional(v) => self.ty(v),
            TypeExpr::Tuple(v) => self.types(v),
            TypeExpr::Func(args, r) => {
                self.types(args)?;
                self.ty(r)
            }
            TypeExpr::Map(k, v) => {
                self.ty(k)?;
                self.ty(v)
            }
            _ => Ok(()),
        }
    }
    fn types(&self, ts: &[TypeExpr]) -> Result<()> {
        ts.iter().try_for_each(|t| self.ty(t))
    }
    fn args(&self, ps: &[Param]) -> Result<()> {
        ps.iter().try_for_each(|p| self.ty(&p.ty))
    }
    fn bounds(&self, bs: &[BoundDecl]) -> Result<()> {
        for (n, ts, pos) in bs.iter().flat_map(|b| &b.names) {
            self.name(n, *pos)?;
            self.types(ts)?;
        }
        Ok(())
    }
    fn bases(&self, bs: &[(String, Span)], args: &[Vec<TypeExpr>]) -> Result<()> {
        for (name, pos) in bs {
            self.name(name, *pos)?;
        }
        args.iter().try_for_each(|ts| self.types(ts))
    }
    fn function(&self, f: &FnDecl) -> Result<()> {
        let params = [self.params, &f.tparams].concat();
        let a = Api { params: &params, ..*self };
        a.bounds(&f.bounds)?;
        a.args(&f.params)?;
        a.ty(&f.ret)
    }
    fn members(&self, fs: &[FieldDecl], ms: &[FnDecl], ss: &[StaticDecl]) -> Result<()> {
        for f in fs.iter().filter(|f| !f.is_private) {
            self.ty(&f.ty)?;
        }
        for m in ms.iter().filter(|m| !m.is_private) {
            self.function(m)?;
        }
        for s in ss {
            self.ty(&s.ty)?;
        }
        Ok(())
    }
}
pub(super) fn validate(prog: &Program, units: &Units, owners: &HashMap<String, Vec<String>>) -> Result<()> {
    let api = |pos: Span, name: &str| {
        let module = units.file_unit.get(pos.file as usize)?;
        let exports = units.exports.get(module)?;
        exports.contains(name).then_some(Api { module, exports, owners, params: &[] })
    };
    for f in &prog.functions {
        if let Some(a) = api(f.pos, &f.name) {
            a.function(f)?;
        }
    }
    for x in &prog.extern_fns {
        if let Some(a) = api(x.pos, &x.name) {
            a.args(&x.params)?;
            a.ty(&x.ret)?;
        }
    }
    for c in &prog.consts {
        if let Some(a) = api(c.pos, &c.name) {
            a.ty(&c.ty)?;
        }
    }
    for c in &prog.classes {
        if let Some(mut a) = api(c.pos, &c.name) {
            a.params = &c.tparams;
            a.bounds(&c.bounds)?;
            a.bases(&c.bases, &c.base_args)?;
            if let Some(i) = &c.init {
                a.args(&i.params)?;
            }
            a.members(&c.fields, &c.methods, &c.statics)?;
        }
    }
    for s in &prog.structs {
        if let Some(mut a) = api(s.pos, &s.name) {
            a.params = &s.tparams;
            a.bounds(&s.bounds)?;
            a.members(&s.fields, &s.methods, &s.statics)?;
            for op in &s.ops {
                a.args(&op.params)?;
                a.ty(&op.ret)?;
            }
        }
    }
    for e in &prog.enums {
        if let Some(mut a) = api(e.pos, &e.name) {
            a.params = &e.tparams;
            a.bounds(&e.bounds)?;
            for v in &e.variants {
                a.args(&v.fields)?;
            }
        }
    }
    for i in &prog.interfaces {
        if let Some(mut a) = api(i.pos, &i.name) {
            a.params = &i.tparams;
            a.bases(&i.bases, &i.base_args)?;
            for m in &i.methods {
                let params = [a.params, &m.tparams].concat();
                let method = Api { params: &params, ..a };
                method.bounds(&m.bounds)?;
                method.args(&m.params)?;
                method.ty(&m.ret)?;
            }
        }
    }
    Ok(())
}
