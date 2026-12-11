//! Top-level items: interfaces, enums, structs, classes, functions and `main`.

use std::collections::HashMap;
use std::fmt::Write as _;

use kalinga_sema::tast::TBody;
use kalinga_sema::{Bound, Bounds, MethodGenerics, Signature, Type, class_trait, object_parts, subst, subst_sig};
use kalinga_syntax::ast::Program;

use crate::{Gen, HEADER, Me, RUNTIME, clone_if, fn_id, rid};

impl Gen<'_> {
    pub(crate) fn program(&self, prog: &Program) -> String {
        let mut out = String::new();
        out.push_str(HEADER);
        out.push_str(RUNTIME);
        for (path, _) in &prog.rust_files {
            let module = format!("__rs_{}", rust_module_name(path));
            let _ = writeln!(out, "\n#[path = {:?}]\nmod {};\nuse {}::*;", path, module, module);
        }
        for x in prog.extern_fns.iter() {
            let Some(body) = &x.body else { continue };
            let (sig, _) = &self.m.extern_fns[&x.name];
            let _ = writeln!(
                out,
                "\n// extern fn {} (inline Rust)\nfn __x_{}({}){} {{{}}}",
                x.name,
                x.name,
                self.params_decl(sig),
                self.ret_suffix(&sig.ret),
                body
            );
        }
        for iname in &self.m.interface_order {
            self.interface_decl(&mut out, iname);
        }
        for ename in &self.m.enum_order {
            self.enum_decl(&mut out, ename);
        }
        for name in &self.m.struct_order {
            self.struct_decl(&mut out, name);
        }
        for cname in &self.m.class_order {
            self.class(&mut out, cname);
        }
        for f in &prog.functions {
            let Some(b) = self.t.functions.get(&f.name) else { continue };
            let _ = writeln!(
                out,
                "\nfn {}{}({}){} {{\n{}}}",
                fn_id(&f.name),
                self.generic_params(&f.tparams, self.m.fn_bounds.get(&f.name)),
                self.params_decl(&b.sig),
                self.fn_ret(&b.sig.ret, b.is_async),
                self.body(b, 1)
            );
        }
        self.statics(&mut out, prog);
        if self.tests {
            self.test_runner(&mut out);
        } else {
            self.main_fn(&mut out, prog.main_thread);
        }
        out
    }

    /// The statements of a function or method body, wrapped for `async fn`s.
    fn body(&self, b: &TBody, depth: usize) -> String {
        let body = self.block_inner(&b.stmts, depth);
        if b.is_async {
            format!("{}__Async::new(async move {{\n{}{}}})\n", crate::indent(depth), body, crate::indent(depth))
        } else {
            body
        }
    }

    /// The body of a method on a value. The job of an `async fn` has its own hold on `self`:
    /// `me` is how, and `get` the Rust for it.
    fn self_body(&self, b: &TBody, me: Me, get: &str) -> String {
        if !b.is_async {
            return self.body(b, 2);
        }
        let outer = self.me.replace(me);
        let body = self.body(b, 2);
        self.me.set(outer);
        format!("        let __me = {};\n{}", get, body)
    }

    /// The analysed file's `test fn`s, and a `main` that runs each and reports.
    fn test_runner(&self, out: &mut String) {
        let tests: Vec<_> = self.t.tests.iter().filter(|t| t.pos.file == 0).collect();
        let mut list = vec![];
        for (i, t) in tests.iter().enumerate() {
            let _ = writeln!(out, "\n// test fn {}\nfn __t_{}() {{\n{}}}", t.name, i, self.body(&t.body, 1));
            list.push(format!("({:?}, __t_{} as fn())", t.name, i));
        }
        let _ = writeln!(out, "\nfn main() {{\n    __kl_run_tests(&[{}]);\n}}", list.join(", "));
    }

    fn main_fn(&self, out: &mut String, main_thread: bool) {
        let run = if main_thread { "__kl_run_main" } else { "__kl_run" };
        let main_async = self.m.async_fns.contains("main");
        let call_main =
            if main_async { format!("__block_on({}())", fn_id("main")) } else { format!("{}()", fn_id("main")) };
        if matches!(self.m.functions.get("main").map(|s| &s.ret), Some(Type::Result(..))) {
            let _ = writeln!(
                out,
                "\nfn __kl_main_result() {{\n    if let Err(e) = {} {{\n        eprintln!(\"error: {{}}\", __KlShow::__show(&e));\n        std::process::exit(1);\n    }}\n}}",
                call_main
            );
            let _ = writeln!(out, "\nfn main() {{\n    {}(__kl_main_result);\n}}", run);
        } else if main_async {
            let _ = writeln!(
                out,
                "\nfn __kl_main_async() {{\n    {};\n}}\n\nfn main() {{\n    {}(__kl_main_async);\n}}",
                call_main, run
            );
        } else {
            let _ = writeln!(out, "\nfn main() {{\n    {}({});\n}}", run, fn_id("main"));
        }
    }

    /// `<T: Clone + 'static, U: ...>` for a Rust generic item (empty when not generic), with
    /// the Rust traits for each bound: `Show` is `__KlShow`, `Eq` is `__KlEq`, `Ord` is
    /// `__KlEq + __KlOrd`, an interface `I` is `__Has_I`.
    fn generic_params(&self, tparams: &[String], bounds: Option<&Bounds>) -> String {
        if tparams.is_empty() {
            return String::new();
        }
        let param = |t: &String| {
            let mut b = format!("{}: Clone + 'static", t);
            for bound in bounds.and_then(|bs| bs.get(t)).into_iter().flatten() {
                b += &match bound {
                    Bound::Show => " + __KlShow".to_string(),
                    Bound::Eq => " + __KlEq".to_string(),
                    Bound::Ord => " + __KlEq + __KlOrd".to_string(),
                    Bound::Interface(i, args) => format!(" + __Has_{}", self.path(i, args)),
                };
            }
            b
        };
        format!("<{}>", tparams.iter().map(param).collect::<Vec<_>>().join(", "))
    }

    fn interface_decl(&self, out: &mut String, iname: &str) {
        let info = &self.m.interfaces[iname];
        let _ = writeln!(out, "\n// interface {}", iname);
        let supers: Vec<String> =
            info.supers.iter().map(|s| self.path(s, info.super_args.get(s).map_or(&[], |a| a.as_slice()))).collect();
        let bound = if supers.is_empty() { String::new() } else { format!(": {}", supers.join(" + ")) };
        let _ = writeln!(out, "trait {}{}{} {{", iname, self.generic_params(&info.tparams, None), bound);
        for (mname, sig) in &info.methods {
            let head =
                format!("    fn {}(&mut self{}){}", rid(mname), self.comma_params(sig), self.ret_suffix(&sig.ret));
            // A default body is the trait's default method.
            match self.t.iface_methods.get(&(iname.to_string(), mname.clone())) {
                Some(b) => {
                    let get = format!("self.__me_{}()", iname);
                    let erased = erased(info.generic_methods.get(mname));
                    let body = self.with_params(erased, || self.self_body(b, Me::Object, &get));
                    let _ = writeln!(out, "{} {{\n{}    }}", head, body);
                }
                None => {
                    let _ = writeln!(out, "{};", head);
                }
            }
        }
        if self.has_async_default(iname) {
            let _ = writeln!(out, "    fn __me_{}(&self) -> {};", iname, self.iface_object(iname, &info.tparams));
        }
        let targets = self.m.class_order.iter().filter(|c| self.m.all_interfaces(c).contains(&iname.to_string()));
        for target in targets.filter(|c| self.is_cast_target(c)) {
            let _ = writeln!(
                out,
                "    fn __as_{}(&self) -> Option<{}> {{ None }}",
                target,
                self.rty(&Type::Class(target.clone()))
            );
        }
        out.push_str("}\n");
        self.has_trait(out, iname);
    }

    /// Does interface `iname` have an `async fn` with a body? Its job needs the object, so
    /// the interface's trait has a method that gives it.
    fn has_async_default(&self, iname: &str) -> bool {
        self.t.iface_methods.iter().any(|((i, _), b)| i == iname && b.is_async)
    }

    /// `Rc<RefCell<dyn I<..>>>`, for type arguments that are type parameters.
    fn iface_object(&self, iname: &str, tparams: &[String]) -> String {
        let args = tparams.iter().map(|t| Type::Param(t.clone())).collect();
        self.rty(&Type::Interface(iname.to_string(), args))
    }

    /// `trait __Has_I`: what a type parameter bound to interface `I` needs. Every type that
    /// can be used as an `I` (its classes, `I` itself and the interfaces extending it)
    /// turns itself into an `Rc<RefCell<dyn I>>`, through which `I`'s methods are called.
    fn has_trait(&self, out: &mut String, iname: &str) {
        let info = &self.m.interfaces[iname];
        let own: Vec<Type> = info.tparams.iter().map(|t| Type::Param(t.clone())).collect();
        let _ = writeln!(
            out,
            "trait __Has_{}{} {{\n    fn __to_{}(&self) -> {};\n}}",
            iname,
            self.generic_params(&info.tparams, None),
            iname,
            self.rty(&Type::Interface(iname.to_string(), own))
        );
        // (impl's type parameters, the type, the interface's type arguments)
        let mut from: Vec<(String, Type, Vec<Type>)> = vec![];
        for c in &self.m.class_order {
            if let Some(args) = self.m.class_iface_args(c, iname) {
                from.push((self.class_params(c), self.m.self_type(c), args));
            }
        }
        for j in &self.m.interface_order {
            let jinfo = &self.m.interfaces[j];
            let jparams: Vec<Type> = jinfo.tparams.iter().map(|t| Type::Param(t.clone())).collect();
            if let Some(args) = self.m.iface_args(j, &jparams, iname) {
                from.push((self.generic_params(&jinfo.tparams, None), Type::Interface(j.clone(), jparams), args));
            }
        }
        for (params, t, args) in &from {
            let iface = Type::Interface(iname.to_string(), args.clone());
            let _ = writeln!(
                out,
                "impl{} __Has_{} for {} {{\n    fn __to_{}(&self) -> {} {{ {} }}\n}}",
                params,
                self.path(iname, args),
                self.rty(t),
                iname,
                self.rty(&iface),
                self.convert("self.clone()".into(), t, &iface)
            );
        }
    }

    fn enum_decl(&self, out: &mut String, name: &str) {
        let info = &self.m.enums[name];
        let plain = self.m.plain_enums.contains(name);
        let self_ty =
            if info.tparams.is_empty() { name.to_string() } else { format!("{}<{}>", name, info.tparams.join(", ")) };
        let _ = writeln!(out, "\n// enum {}", name);
        let _ = writeln!(out, "#[derive(Clone{})]", if plain { ", PartialEq" } else { "" });
        let _ = writeln!(out, "enum {}{} {{", name, self.generic_params(&info.tparams, None));
        for (v, fields) in &info.variants {
            if fields.is_empty() {
                let _ = writeln!(out, "    {},", v);
            } else {
                let ts: Vec<String> = fields
                    .iter()
                    .enumerate()
                    .map(|(i, (_, t))| if info.is_boxed(v, i) { format!("Box<{}>", self.rty(t)) } else { self.rty(t) })
                    .collect();
                let _ = writeln!(out, "    {}({}),", v, ts.join(", "));
            }
        }
        out.push_str("}\n");
        if self.m.eq_enums.contains(name) {
            self.enum_eq(out, name, &self_ty);
        }
        if !self.m.show_enums.contains(name) {
            return;
        }
        // A generic enum prints when its type arguments do.
        let shown: Vec<String> = info.tparams.iter().map(|t| format!("{}: Clone + 'static + __KlShow", t)).collect();
        let impl_params = if shown.is_empty() { String::new() } else { format!("<{}>", shown.join(", ")) };
        let _ = writeln!(
            out,
            "impl{} __KlShow for {} {{\n    fn __show(&self) -> String {{\n        match self {{",
            impl_params, self_ty
        );
        for (v, fields) in &info.variants {
            if fields.is_empty() {
                let _ = writeln!(out, "            {}::{} => String::from({:?}),", name, v, v);
            } else {
                let binds: Vec<String> = (0..fields.len()).map(|i| format!("__f{}", i)).collect();
                let shows: Vec<String> = binds.iter().map(|b| format!("{}.__show()", b)).collect();
                let holes = vec!["{}"; fields.len()].join(", ");
                let _ = writeln!(
                    out,
                    "            {}::{}({}) => format!(\"{}({})\", {}),",
                    name,
                    v,
                    binds.join(", "),
                    v,
                    holes,
                    shows.join(", ")
                );
            }
        }
        out.push_str("        }\n    }\n}\n");
    }

    /// Top-level `const`s as functions computing the value; `const` members likewise, and
    /// `static var` members as one value per thread, in an `impl` of their type.
    fn statics(&self, out: &mut String, prog: &Program) {
        for c in &prog.consts {
            let Some(v) = self.t.static_values.get(&(String::new(), c.name.clone())) else { continue };
            let ty = &self.m.consts[&c.name];
            let _ = writeln!(
                out,
                "\nfn __k_{}() -> {} {{ {} }}",
                c.name,
                self.rty(ty),
                fixed_body(ty, &self.rty(ty), &self.expr(v))
            );
        }
        for owner in self.m.struct_order.iter().chain(&self.m.class_order) {
            let values = self.m.static_values_of(owner).unwrap_or_default();
            if values.is_empty() {
                continue;
            }
            let _ = writeln!(out, "\nimpl {} {{", owner);
            for (name, s) in values {
                let Some(v) = self.t.static_values.get(&(owner.clone(), name.clone())) else { continue };
                let (t, v) = (self.rty(&s.ty), self.expr(v));
                if s.mutable {
                    let _ = writeln!(
                        out,
                        "    fn __s_{name}() -> &'static RefCell<{t}> {{\n        thread_local! {{ static V: &'static RefCell<{t}> = Box::leak(Box::new(RefCell::new({v}))); }}\n        V.with(|v| *v)\n    }}"
                    );
                } else {
                    let _ = writeln!(out, "    fn __c_{}() -> {} {{ {} }}", name, t, fixed_body(&s.ty, &t, &v));
                }
            }
            out.push_str("}\n");
        }
    }

    /// A struct: definition, methods, constants, operators and printing.
    fn struct_decl(&self, out: &mut String, name: &str) {
        let info = &self.m.structs[name];
        let plain = self.m.plain_structs.contains(name);
        let self_ty =
            if info.tparams.is_empty() { name.to_string() } else { format!("{}<{}>", name, info.tparams.join(", ")) };
        let _ = writeln!(out, "\n// ===== struct {} =====", name);
        // A struct with its own `equals` compares through it, not field by field.
        let own_eq = self.m.struct_writes(name, &Bound::Eq);
        let _ = writeln!(out, "#[derive(Clone{})]", if plain && !own_eq { ", PartialEq" } else { "" });
        let _ = writeln!(out, "struct {}{} {{", name, self.generic_params(&info.tparams, None));
        for (f, t) in &info.fields {
            let _ = writeln!(out, "    {}: {},", rid(f), self.rty(t));
        }
        out.push_str("}\n");
        let _ = writeln!(out, "impl{} {} {{", self.generic_params(&info.tparams, Some(&info.bounds)), self_ty);
        for meth in &info.decl.methods {
            let (m, Some(b)) =
                (&info.methods[&meth.name], self.t.struct_methods.get(&(name.to_string(), meth.name.clone())))
            else {
                continue;
            };
            let body = if m.is_static { self.body(b, 2) } else { self.self_body(b, Me::Copy, "self.clone()") };
            if m.is_static {
                let _ = writeln!(
                    out,
                    "    fn __s_{}({}){} {{\n{}    }}",
                    meth.name,
                    self.params_decl(&m.sig),
                    self.fn_ret(&m.sig.ret, m.is_async),
                    body
                );
            } else {
                let recv = if m.is_mut { "&mut self" } else { "&self" };
                let _ = writeln!(
                    out,
                    "    fn {}({}{}){} {{\n{}    }}",
                    rid(&meth.name),
                    recv,
                    self.comma_params(&m.sig),
                    self.ret_suffix(&m.sig.ret),
                    body
                );
            }
        }
        self.struct_generated(out, name, &self_ty);
        for o in &info.ops {
            let Some(b) = self.t.struct_ops.get(&(name.to_string(), o.index)) else { continue };
            let _ = writeln!(
                out,
                "    fn __op_{}(&self{}){} {{\n{}    }}",
                o.index,
                self.comma_params(&b.sig),
                self.ret_suffix(&o.ret),
                self.body(b, 2)
            );
        }
        out.push_str("}\n");
        self.struct_compare(out, name, &self_ty, plain && own_eq);
        if self.m.struct_has(name, &Bound::Show) {
            let _ = writeln!(
                out,
                "impl __KlShow for {} {{\n    fn __show(&self) -> String {{ self.as_str() }}\n}}",
                self_ty
            );
        } else if self.m.show_structs.contains(name) {
            self.struct_show(out, name, &self_ty);
        }
        if self.m.struct_writes(name, &Bound::Eq) {
            // `__KlEq` comes from `struct_compare`.
        } else if self.m.eq_structs.contains(name) || self.m.struct_has(name, &Bound::Eq) {
            let info = &self.m.structs[name];
            let eqs: Vec<String> =
                info.fields.iter().map(|(f, _)| format!(" && __KlEq::__eq(&self.{0}, &o.{0})", rid(f))).collect();
            let _ = writeln!(
                out,
                "impl{} __KlEq for {} {{\n    fn __eq(&self, o: &Self) -> bool {{ true{} }}\n}}",
                trait_params(&info.tparams, "__KlEq"),
                self_ty,
                eqs.concat()
            );
        }
    }

    /// The methods the compiler writes for a struct that lists `Show`, `Eq` or `Ord`.
    fn struct_generated(&self, out: &mut String, name: &str, self_ty: &str) {
        let info = &self.m.structs[name];
        let mut generated: Vec<&String> = info.generated.iter().collect();
        generated.sort();
        for g in generated {
            let fields = &info.fields;
            let (sig, body) = match g.as_str() {
                "as_str" => {
                    let parts: Vec<String> = fields.iter().map(|(f, _)| format!("{}: {{}}", f)).collect();
                    let shows: Vec<String> =
                        fields.iter().map(|(f, _)| format!(", __KlShow::__show(&self.{})", rid(f))).collect();
                    ("-> String", format!("format!(\"{}({})\"{})", name, parts.join(", "), shows.concat()))
                }
                "equals" => {
                    let eqs: Vec<String> = fields
                        .iter()
                        .map(|(f, _)| format!(" && __KlEq::__eq(&self.{0}, &other.{0})", rid(f)))
                        .collect();
                    ("-> bool", format!("true{}", eqs.concat()))
                }
                _ => {
                    let cmps: Vec<String> = fields
                        .iter()
                        .map(|(f, _)| format!(".then_with(|| __KlOrd::__cmp(&self.{0}, &other.{0}))", rid(f)))
                        .collect();
                    ("-> i64", format!("std::cmp::Ordering::Equal{} as i64", cmps.concat()))
                }
            };
            let other = if g == "as_str" { String::new() } else { format!(", other: {}", self_ty) };
            let _ = writeln!(out, "    fn {}(&self{}) {} {{\n        {}\n    }}", g, other, sig, body);
        }
    }

    /// A struct listing `Eq` / `Ord` with its own `equals`, or listing `Ord`: `PartialEq`
    /// (when `==` on it is plain Rust), `__KlEq` and `__KlOrd` through those methods.
    fn struct_compare(&self, out: &mut String, name: &str, self_ty: &str, partial_eq: bool) {
        if partial_eq {
            let _ = writeln!(
                out,
                "impl PartialEq for {} {{\n    fn eq(&self, o: &Self) -> bool {{ self.equals(o.clone()) }}\n}}",
                self_ty
            );
        }
        if self.m.struct_writes(name, &Bound::Eq) {
            let _ = writeln!(
                out,
                "impl __KlEq for {} {{\n    fn __eq(&self, o: &Self) -> bool {{ self.equals(o.clone()) }}\n}}",
                self_ty
            );
        }
        if self.m.struct_has(name, &Bound::Ord) {
            let _ = writeln!(
                out,
                "impl __KlOrd for {} {{\n    fn __cmp(&self, o: &Self) -> std::cmp::Ordering {{ self.compare(o.clone()).cmp(&0) }}\n}}",
                self_ty
            );
        }
    }

    /// `==` for an enum whose payloads can all be compared: same variant, equal payloads.
    fn enum_eq(&self, out: &mut String, name: &str, self_ty: &str) {
        let info = &self.m.enums[name];
        let _ = writeln!(
            out,
            "impl{} __KlEq for {} {{\n    fn __eq(&self, o: &Self) -> bool {{\n        match (self, o) {{",
            trait_params(&info.tparams, "__KlEq"),
            self_ty
        );
        for (v, fields) in &info.variants {
            if fields.is_empty() {
                let _ = writeln!(out, "            ({0}::{1}, {0}::{1}) => true,", name, v);
            } else {
                let a: Vec<String> = (0..fields.len()).map(|i| format!("__a{}", i)).collect();
                let b: Vec<String> = (0..fields.len()).map(|i| format!("__b{}", i)).collect();
                let eqs: Vec<String> = (0..fields.len()).map(|i| format!("__KlEq::__eq(__a{0}, __b{0})", i)).collect();
                let _ = writeln!(
                    out,
                    "            ({0}::{1}({2}), {0}::{1}({3})) => {4},",
                    name,
                    v,
                    a.join(", "),
                    b.join(", "),
                    eqs.join(" && ")
                );
            }
        }
        out.push_str("            _ => false,\n        }\n    }\n}\n");
    }

    fn struct_show(&self, out: &mut String, name: &str, self_ty: &str) {
        let info = &self.m.structs[name];
        let parts: Vec<String> = info.fields.iter().map(|(f, _)| format!("{}: {{}}", f)).collect();
        let shows: Vec<String> = info.fields.iter().map(|(f, _)| format!("self.{}.__show()", rid(f))).collect();
        let bounds = if info.tparams.is_empty() {
            String::new()
        } else {
            let b: Vec<String> = info.tparams.iter().map(|t| format!("{}: Clone + 'static + __KlShow", t)).collect();
            format!("<{}>", b.join(", "))
        };
        let _ = writeln!(
            out,
            "impl{} __KlShow for {} {{\n    fn __show(&self) -> String {{ format!(\"{}({})\"{}{}) }}\n}}",
            bounds,
            self_ty,
            name,
            parts.join(", "),
            if shows.is_empty() { "" } else { ", " },
            shows.join(", ")
        );
    }

    /// What type parameters stand for in the code that class `cname` gets from its ancestor
    /// `a` (or from itself).
    fn inherited_params(&self, cname: &str, a: &str) -> HashMap<String, String> {
        self.m.ancestor_bindings(cname, a).iter().map(|(p, t)| (p.clone(), self.rty(t))).collect()
    }

    /// The body, in class `cname`, of the method `mname` that its ancestor `a` defines.
    fn method_body(&self, cname: &str, a: &str, mname: &str) -> String {
        let info = &self.m.classes[a];
        if info.generated.contains(mname) {
            return self.generated_body(a, mname);
        }
        let mut params = self.inherited_params(cname, a);
        params.extend(erased(info.generic_methods.get(mname)));
        match self.t.methods.get(&(a.to_string(), mname.to_string())) {
            Some(Some(b)) => {
                self.with_params(params, || self.self_body(b, Me::Object, "self.__self.upgrade().unwrap()"))
            }
            _ => "        unreachable!(\"abstract method\")\n".to_string(),
        }
    }

    /// The value field `f` of type `t`, declared by ancestor `a`, starts with in class `cname`.
    fn field_default(&self, cname: &str, a: &str, f: &str) -> String {
        match self.t.field_defaults.get(&(a.to_string(), f.to_string())) {
            Some(e) => self.with_params(self.inherited_params(cname, a), || self.expr(e)),
            None => {
                let field = self.m.classes[a].fields.iter().find(|(n, _)| n == f);
                field.map_or("Default::default()".to_string(), |(_, t)| default_value(t))
            }
        }
    }

    /// `<T: Clone + 'static + ...>` for an `impl` for class `cname` (empty when not generic).
    fn class_params(&self, cname: &str) -> String {
        let info = &self.m.classes[cname];
        self.generic_params(&info.tparams, Some(&info.bounds))
    }

    /// Class `cname` as a Rust type: `Stack<T>`.
    fn class_path(&self, cname: &str) -> String {
        self.ancestor_path(cname, cname, cname)
    }

    /// `name` with the type arguments class `cname` gives its ancestor `a`.
    fn ancestor_path(&self, name: &str, cname: &str, a: &str) -> String {
        let map = self.m.ancestor_bindings(cname, a);
        let args: Vec<Type> = self.m.classes[a].tparams.iter().map(|p| subst(&Type::Param(p.clone()), &map)).collect();
        self.path(name, &args)
    }

    fn is_cast_target(&self, class: &str) -> bool {
        self.t.cast_targets.contains(class)
    }

    /// Objects of `class` store a weak pointer to themselves only when something needs it:
    /// a method (here or inherited) that uses `self` as a value, or `as`/`is` to this class
    /// or one of its bases.
    fn needs_self_ptr(&self, class: &str) -> bool {
        self.m.ancestors(class).iter().any(|a| self.t.self_values.contains(a) || self.is_cast_target(a))
            || self.m.all_interfaces(class).iter().any(|i| self.has_async_default(i))
    }

    /// Classes sharing `root` as their topmost base class (including `root`).
    fn hierarchy(&self, root: &str) -> Vec<String> {
        self.m
            .class_order
            .iter()
            .filter(|c| self.m.ancestors(c).last().map(String::as_str) == Some(root))
            .cloned()
            .collect()
    }

    /// `fn __as_T(&self)` that succeeds, for an object whose class is `T` or derives from it.
    fn downcast_hook(&self, out: &mut String, target: &str) {
        let ty = self.rty(&Type::Class(target.to_string()));
        let _ = writeln!(
            out,
            "    fn __as_{}(&self) -> Option<{}> {{ self.__self.upgrade().map(|__r| __r as {}) }}",
            target, ty, ty
        );
    }

    fn class(&self, out: &mut String, cname: &str) {
        let info = &self.m.classes[cname];
        let generic = !info.tparams.is_empty();
        let self_ty = self.class_path(cname);
        let self_ptr = self.needs_self_ptr(cname);
        let _ = writeln!(out, "\n// ===== class {} =====", cname);
        // Types that mention a class trait need its type arguments to meet these bounds.
        let _ = writeln!(out, "struct {}{} {{", cname, self.generic_params(&info.tparams, None));
        if self_ptr {
            let _ = writeln!(out, "    __self: std::rc::Weak<RefCell<{}>>,", self_ty);
        }
        if generic {
            let _ = writeln!(out, "    __types: std::marker::PhantomData<({},)>,", info.tparams.join(", "));
        }
        for (f, t, _) in &self.m.all_fields(cname) {
            let rt = self.rty(t);
            let rt = if self.m.is_wrapped_field(cname, f) { format!("Option<{}>", rt) } else { rt };
            let _ = writeln!(out, "    {}: {},", rid(f), rt);
        }
        out.push_str("}\n");
        self.class_trait_decl(out, cname);
        let _ = writeln!(out, "impl{} {} {{", self.class_params(cname), self_ty);
        self.class_constructor(out, cname, &self_ty, self_ptr);
        self.class_methods(out, cname);
        out.push_str("}\n");
        self.class_trait_impls(out, cname);
        if self.m.class_has(cname, &Bound::Show) {
            self.class_show(out, cname);
        }
        self.class_compare(out, cname);
    }

    /// The class's own Rust trait, for dynamic dispatch.
    fn class_trait_decl(&self, out: &mut String, cname: &str) {
        let info = &self.m.classes[cname];
        let mut supers: Vec<String> =
            info.parent.iter().map(|p| self.ancestor_path(&class_trait(p), cname, p)).collect();
        for i in &info.interfaces {
            supers.push(self.path(i, info.interface_args.get(i).map_or(&[], |a| a.as_slice())));
        }
        let bound = if supers.is_empty() { String::new() } else { format!(": {}", supers.join(" + ")) };
        let _ = writeln!(out, "trait {}{}{} {{", class_trait(cname), self.generic_params(&info.tparams, None), bound);
        for (mname, sig) in self.m.new_trait_methods(cname) {
            let _ = writeln!(
                out,
                "    fn {}(&mut self{}){};",
                rid(&mname),
                self.comma_params(&sig),
                self.ret_suffix(&sig.ret)
            );
        }
        for (f, t) in &info.fields {
            let _ = writeln!(out, "    fn __get_{}(&self) -> {};", f, self.rty(t));
            let _ = writeln!(out, "    fn __set_{}(&mut self, v: {});", f, self.rty(t));
        }
        if info.parent.is_none() {
            for target in self.hierarchy(cname).iter().filter(|t| self.is_cast_target(t)) {
                let _ = writeln!(
                    out,
                    "    fn __as_{}(&self) -> Option<{}> {{ None }}",
                    target,
                    self.rty(&Type::Class(target.clone()))
                );
            }
        }
        out.push_str("}\n");
    }

    fn class_constructor(&self, out: &mut String, cname: &str, self_ty: &str, self_ptr: bool) {
        let ctor = self.m.find_init(cname);
        let ctor_params = ctor.as_ref().map(|(_, s)| self.params_decl(s)).unwrap_or_default();
        let _ = writeln!(out, "    fn __new({}) -> Rc<RefCell<{}>> {{", ctor_params, self_ty);
        out.push_str(if self_ptr { "        Rc::new_cyclic(|__w| {\n" } else { "        Rc::new({\n" });
        let _ = writeln!(out, "            let mut __o = {} {{", cname);
        if self_ptr {
            out.push_str("                __self: __w.clone(),\n");
        }
        if !self.m.classes[cname].tparams.is_empty() {
            out.push_str("                __types: std::marker::PhantomData,\n");
        }
        for (f, _, owner) in &self.m.all_fields(cname) {
            let default = self.field_default(cname, owner, f);
            let _ = writeln!(out, "                {}: {},", rid(f), default);
        }
        out.push_str("            };\n");
        if let Some((owner, sig)) = &ctor {
            let _ = writeln!(out, "            __o.__{}__init({});", owner, self.params_names(sig));
        }
        out.push_str("            RefCell::new(__o)\n        })\n    }\n");
    }

    /// The body of a method the compiler writes for class `owner` from its fields (`as_str`
    /// for `Show`): `Dog(name: Rex, age: 3)`, base class fields first.
    fn generated_body(&self, owner: &str, method: &str) -> String {
        let fields = self.m.all_fields(owner);
        // A field of `self`, as a value to borrow.
        let own = |f: &str| {
            let wrapped = self.m.is_wrapped_field(owner, f);
            if wrapped { format!("__unset(self.{}.clone(), {:?})", rid(f), f) } else { format!("self.{}", rid(f)) }
        };
        match method {
            "as_str" => {
                let parts: Vec<String> = fields.iter().map(|(f, _, _)| format!("{}: {{}}", f)).collect();
                let shows: Vec<String> =
                    fields.iter().map(|(f, _, _)| format!(", __KlShow::__show(&{})", own(f))).collect();
                format!("        format!(\"{}({})\"{})\n", owner, parts.join(", "), shows.concat())
            }
            "equals" | "compare" => {
                // `other` is the class that lists `Eq` / `Ord`; with subclasses it is a trait
                // object, read through its getters.
                let Some((root, _)) = object_parts(&self.m.classes[owner].methods[method].params[0].1) else {
                    unreachable!("`{}` takes an object", method)
                };
                let read = |f: &str| {
                    if self.m.has_subclasses(root) {
                        format!("__o.__get_{}()", f)
                    } else {
                        own(f).replace("self.", "__o.")
                    }
                };
                let same = "std::ptr::eq(self as *const Self as *const u8, other.as_ptr() as *const u8)";
                if method == "equals" {
                    let eqs: Vec<String> = self
                        .m
                        .all_fields(root)
                        .iter()
                        .map(|(f, _, _)| format!(" && __KlEq::__eq(&{}, &{})", own(f), read(f)))
                        .collect();
                    format!(
                        "        if {} {{ return true; }}\n        let __o = other.borrow();\n        true{}\n",
                        same,
                        eqs.concat()
                    )
                } else {
                    let cmps: Vec<String> = self
                        .m
                        .all_fields(root)
                        .iter()
                        .map(|(f, _, _)| format!(".then_with(|| __KlOrd::__cmp(&{}, &{}))", own(f), read(f)))
                        .collect();
                    format!(
                        "        if {} {{ return 0; }}\n        let __o = other.borrow();\n        std::cmp::Ordering::Equal{} as i64\n",
                        same,
                        cmps.concat()
                    )
                }
            }
            _ => unreachable!("no generated method `{}`", method),
        }
    }

    /// Objects whose class has `Eq` / `Ord` compare through `equals` / `compare` (the same
    /// object is always equal to itself, without calling them).
    fn class_compare(&self, out: &mut String, cname: &str) {
        let class = self.m.self_type(cname);
        let (ty, params) = (self.rty(&class), self.class_params(cname));
        let arg = |b: &Bound| {
            let root = &self.m.capability_signature(cname, b).params[0].1;
            self.convert("o.clone()".into(), &class, root)
        };
        if self.m.class_has(cname, &Bound::Eq) {
            let _ = writeln!(
                out,
                "impl{} __KlEq for {} {{\n    fn __eq(&self, o: &Self) -> bool {{ Rc::ptr_eq(self, o) || self.borrow_mut().equals({}) }}\n}}",
                params,
                ty,
                arg(&Bound::Eq)
            );
        }
        if self.m.class_has(cname, &Bound::Ord) {
            let _ = writeln!(
                out,
                "impl{} __KlOrd for {} {{\n    fn __cmp(&self, o: &Self) -> std::cmp::Ordering {{\n        if Rc::ptr_eq(self, o) {{ std::cmp::Ordering::Equal }} else {{ self.borrow_mut().compare({}).cmp(&0) }}\n    }}\n}}",
                params,
                ty,
                arg(&Bound::Ord)
            );
        }
    }

    /// Objects whose class has `Show` print through their `as_str`.
    fn class_show(&self, out: &mut String, cname: &str) {
        let _ = writeln!(
            out,
            "impl{} __KlShow for {} {{\n    fn __show(&self) -> String {{ self.borrow_mut().as_str() }}\n}}",
            self.class_params(cname),
            self.rty(&self.m.self_type(cname))
        );
    }

    /// Every ancestor's methods under their own names, statics, and virtual methods that
    /// resolve to the most-derived body.
    fn class_methods(&self, out: &mut String, cname: &str) {
        let info = &self.m.classes[cname];
        for a in &self.m.ancestors(cname) {
            let ainfo = &self.m.classes[a];
            let up = self.m.ancestor_bindings(cname, a);
            if let (Some(sig), Some(b)) = (&ainfo.init, self.t.inits.get(a)) {
                let sig = &subst_sig(sig, &up);
                let body = self.with_params(self.inherited_params(cname, a), || self.body(b, 2));
                let _ = writeln!(out, "    fn __{}__init(&mut self{}) {{\n{}    }}", a, self.comma_params(sig), body);
            }
            let mut names: Vec<&String> = ainfo.methods.keys().collect();
            names.sort();
            for mname in names {
                let sig = &subst_sig(&ainfo.methods[mname], &up);
                let body = self.method_body(cname, a, mname);
                let _ = writeln!(
                    out,
                    "    fn __{}__{}(&mut self{}){} {{\n{}    }}",
                    a,
                    mname,
                    self.comma_params(sig),
                    self.ret_suffix(&sig.ret),
                    body
                );
            }
        }
        let mut statics: Vec<(&String, &Signature)> = info.statics.iter().collect();
        statics.sort_by(|a, b| a.0.cmp(b.0));
        for (mname, sig) in statics {
            let body = self.t.statics.get(&(cname.to_string(), mname.clone())).map(|b| self.body(b, 2));
            let _ = writeln!(
                out,
                "    fn __s_{}({}){} {{\n{}    }}",
                mname,
                self.params_decl(sig),
                self.fn_ret(&sig.ret, info.async_statics.contains(mname)),
                body.unwrap_or_default()
            );
        }
        for (mname, owner, sig) in self.m.method_table(cname) {
            let _ = writeln!(
                out,
                "    fn {}(&mut self{}){} {{ self.__{}__{}({}) }}",
                rid(&mname),
                self.comma_params(&sig),
                self.ret_suffix(&sig.ret),
                owner,
                mname,
                self.params_names(&sig)
            );
        }
    }

    /// The traits of every ancestor and every interface, forwarding to the methods.
    fn class_trait_impls(&self, out: &mut String, cname: &str) {
        let ancestors = self.m.ancestors(cname);
        let (params, self_ty) = (self.class_params(cname), self.class_path(cname));
        let forward = |out: &mut String, mname: &str, sig: &Signature| {
            let names = self.params_names(sig);
            let args = if names.is_empty() { String::new() } else { format!(", {}", names) };
            let _ = writeln!(
                out,
                "    fn {}(&mut self{}){} {{ {}::{}(self{}) }}",
                rid(mname),
                self.comma_params(sig),
                self.ret_suffix(&sig.ret),
                cname,
                rid(mname),
                args
            );
        };
        for a in &ancestors {
            let up = self.m.ancestor_bindings(cname, a);
            let tr = self.ancestor_path(&class_trait(a), cname, a);
            let _ = writeln!(out, "impl{} {} for {} {{", params, tr, self_ty);
            for (mname, sig) in self.m.new_trait_methods(a) {
                forward(out, &mname, &subst_sig(&sig, &up));
            }
            for (f, t) in &self.m.classes[a].fields {
                let wrapped = self.m.is_wrapped_field(a, f);
                let t = &subst(t, &up);
                let (get, set) = if wrapped {
                    (format!("__unset(self.{}.clone(), {:?})", rid(f), f), "Some(v)")
                } else {
                    (clone_if(format!("self.{}", rid(f)), t), "v")
                };
                let ty = self.rty(t);
                let _ = writeln!(out, "    fn __get_{}(&self) -> {} {{ {} }}", f, ty, get);
                let _ = writeln!(out, "    fn __set_{}(&mut self, v: {}) {{ self.{} = {}; }}", f, ty, rid(f), set);
            }
            if self.m.classes[a].parent.is_none() {
                for target in ancestors.iter().filter(|t| self.is_cast_target(t)) {
                    self.downcast_hook(out, target);
                }
            }
            out.push_str("}\n");
        }
        for iname in self.m.all_interfaces(cname) {
            let args = self.m.class_iface_args(cname, &iname).unwrap_or_default();
            let _ = writeln!(out, "impl{} {} for {} {{", params, self.path(&iname, &args), self_ty);
            let map = self.m.iface_bindings(&iname, &args);
            // Methods the class does not define keep the interface's default.
            let defined =
                self.m.interfaces[&iname].methods.iter().filter(|(m, _)| self.m.find_method(cname, m).is_some());
            for (mname, sig) in defined {
                forward(out, mname, &subst_sig(sig, &map));
            }
            if self.has_async_default(&iname) {
                let object = self.rty(&Type::Interface(iname.clone(), args.clone()));
                let _ = writeln!(
                    out,
                    "    fn __me_{}(&self) -> {} {{ self.__self.upgrade().unwrap() as {} }}",
                    iname, object, object
                );
            }
            for target in
                ancestors.iter().filter(|t| self.m.all_interfaces(t).contains(&iname) && self.is_cast_target(t))
            {
                self.downcast_hook(out, target);
            }
            out.push_str("}\n");
        }
    }
}

/// What a method's own type parameters stand for in its body: the runtime's box.
fn erased(generics: Option<&MethodGenerics>) -> HashMap<String, String> {
    generics.into_iter().flat_map(|g| &g.tparams).map(|t| (t.clone(), "__Any".to_string())).collect()
}

/// `<T: Clone + 'static + Trait, ...>` for an impl of `Trait` on a generic type (empty when
/// not generic).
fn trait_params(tparams: &[String], tr: &str) -> String {
    if tparams.is_empty() {
        return String::new();
    }
    let b: Vec<String> = tparams.iter().map(|t| format!("{}: Clone + 'static + {}", t, tr)).collect();
    format!("<{}>", b.join(", "))
}

/// The value a field starts with when it declares no default.
fn default_value(t: &Type) -> String {
    match t {
        Type::Int => "0i64".into(),
        Type::Float => "0.0f64".into(),
        Type::Bool => "false".into(),
        Type::Str => "String::new()".into(),
        Type::Array(_) => "Vec::new()".into(),
        Type::Map(..) => "BTreeMap::new()".into(),
        // Optionals, and a generic class's `T` fields (stored as `Option<T>`).
        _ => "None".into(),
    }
}

/// Module name for a `use rust` file: its file name, made into a Rust identifier.
fn rust_module_name(path: &str) -> String {
    std::path::Path::new(path)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("native")
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '_' })
        .collect()
}

/// The body of the function that reads a fixed value: the value itself for numbers, `bool`
/// and `str`, otherwise built once per thread and cloned (an array or struct value is one
/// value, not rebuilt at every use).
fn fixed_body(ty: &Type, rty: &str, value: &str) -> String {
    match ty {
        Type::Int | Type::Float | Type::Bool | Type::Str => value.to_string(),
        _ => format!("thread_local! {{ static V: {rty} = {value}; }} V.with(|v| v.clone())"),
    }
}
