//! The declaration model of a program: its classes, interfaces, enums, structs and
//! functions with their resolved types, and the queries the type checker and code
//! generator ask of it (inheritance, method lookup, interfaces, printability, ...).

use std::collections::{HashMap, HashSet};

use kalinga_syntax::ast::*;
use kalinga_syntax::error::{Result, Span, err};

use crate::types::{Signature, Type, is_map_key, subst, subst_sig};

/// A bound on a type parameter: what every type argument for it must allow.
#[derive(Debug, Clone, PartialEq)]
pub enum Bound {
    /// Printable: `println`, `str`, `"{x}"`.
    Show,
    /// Comparable with `==`.
    Eq,
    /// Ordered: `<`, `sort` (and `==`).
    Ord,
    /// Implements the interface (with these type arguments, when it is generic).
    Interface(String, Vec<Type>),
}

impl std::fmt::Display for Bound {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Bound::Show => write!(f, "Show"),
            Bound::Eq => write!(f, "Eq"),
            Bound::Ord => write!(f, "Ord"),
            Bound::Interface(i, args) => write!(f, "{}", Type::Interface(i.clone(), args.clone())),
        }
    }
}

/// The bounds of each type parameter that has some.
pub type Bounds = HashMap<String, Vec<Bound>>;

/// The built-in interfaces a class can list (`class Dog : Show`), and the method each one
/// gives it; the compiler writes the method from the fields unless the class overrides it.
pub const CAPABILITIES: &[(&str, &str)] = &[("Show", "as_str"), ("Eq", "equals"), ("Ord", "compare")];

impl Bound {
    /// The built-in interface named `name` that a class can list, if there is one.
    pub fn capability(name: &str) -> Option<Bound> {
        match name {
            "Show" => Some(Bound::Show),
            "Eq" => Some(Bound::Eq),
            "Ord" => Some(Bound::Ord),
            _ => None,
        }
    }

    /// The method a built-in interface gives a class.
    pub fn method(&self) -> Option<&'static str> {
        CAPABILITIES.iter().find(|(n, _)| *n == self.to_string()).map(|(_, m)| *m)
    }
}

#[derive(Debug, Clone)]
pub struct ClassInfo {
    pub decl: ClassDecl,
    pub parent: Option<String>,
    /// The type arguments of a generic base class (in terms of `tparams`).
    pub parent_args: Vec<Type>,
    /// Interfaces listed directly after `:`.
    pub interfaces: Vec<String>,
    /// The type arguments of each generic interface in `interfaces`.
    pub interface_args: HashMap<String, Vec<Type>>,
    pub fields: Vec<(String, Type)>,
    pub methods: HashMap<String, Signature>,
    /// Methods with their own type parameters (`fn map<R>(...)`).
    pub generic_methods: HashMap<String, MethodGenerics>,
    /// `static fn`s: not inherited through objects, called as `Class.name(...)`.
    pub statics: HashMap<String, Signature>,
    pub private_fields: HashSet<String>,
    /// `private(set)` fields: assignable only inside the class that declares them.
    pub private_set_fields: HashSet<String>,
    /// Fields without `var`: set by their default or the class's own `init`, never after.
    pub fixed_fields: HashSet<String>,
    pub private_methods: HashSet<String>,
    pub abstract_methods: HashSet<String>,
    /// `static async fn`s.
    pub async_statics: HashSet<String>,
    pub init: Option<Signature>,
    pub children: Vec<String>,
    /// Built-in interfaces listed after `:` (`class Dog : Show`).
    pub capabilities: Vec<Bound>,
    /// Methods the compiler writes for this class (from `capabilities`), not the user.
    pub generated: HashSet<String>,
    /// Type parameters of a generic class (empty otherwise).
    pub tparams: Vec<String>,
    pub bounds: Bounds,
    /// `const` and `static var` members, in declaration order.
    pub static_values: Vec<(String, StaticInfo)>,
}

/// What a method with its own type parameters was declared with. Its [`Signature`] in
/// `methods` has those parameters erased (see [`erased_param`]), since one compiled body
/// serves every type.
#[derive(Debug, Clone)]
pub struct MethodGenerics {
    pub tparams: Vec<String>,
    pub bounds: Bounds,
    /// The signature for calls: the method's type parameters are named as [`call_param`]
    /// does, so they are never confused with those of the code making the call.
    pub sig: Signature,
}

/// The name of a method's type parameter `t` while a call to the method is checked.
pub fn call_param(t: &str) -> String {
    format!("{}'", t)
}

impl MethodGenerics {
    /// The signature as written, for the method's body.
    pub fn body_sig(&self) -> Signature {
        let named = |t: &String| (call_param(t), Type::Param(t.clone()));
        subst_sig(&self.sig, &self.tparams.iter().map(named).collect())
    }

    /// The signature as written, for messages: `<R: Show>(x: R) -> R`.
    pub fn describe(&self) -> String {
        let param = |t: &String| match self.bounds.get(t) {
            Some(bs) => format!("{}: {}", t, bs.iter().map(|b| b.to_string()).collect::<Vec<_>>().join(" + ")),
            None => t.clone(),
        };
        let params: Vec<String> = self.tparams.iter().map(param).collect();
        format!("<{}>{}", params.join(", "), self.body_sig().describe())
    }

    /// With the type parameters of the class or interface replaced.
    pub fn subst(&self, map: &HashMap<String, Type>) -> MethodGenerics {
        MethodGenerics { sig: subst_sig(&self.sig, map), ..self.clone() }
    }
}

/// A `const` or `static var` member, used as `Type.NAME`.
#[derive(Debug, Clone)]
pub struct StaticInfo {
    pub ty: Type,
    /// `static var` rather than `const`.
    pub mutable: bool,
}

#[derive(Debug, Clone)]
pub struct InterfaceInfo {
    /// Type parameters of a generic interface (empty otherwise).
    pub tparams: Vec<String>,
    /// Methods declared by this interface itself.
    pub methods: Vec<(String, Signature)>,
    /// Methods with their own type parameters (`fn map<R>(...)`).
    pub generic_methods: HashMap<String, MethodGenerics>,
    /// Interfaces listed after `:`.
    pub supers: Vec<String>,
    /// The type arguments of each generic super-interface (in terms of `tparams`).
    pub super_args: HashMap<String, Vec<Type>>,
    /// Methods declared here with a default body.
    pub defaults: HashSet<String>,
}

#[derive(Debug, Clone, Default)]
pub struct EnumInfo {
    /// Type parameters of a generic enum (empty otherwise).
    pub tparams: Vec<String>,
    pub bounds: Bounds,
    pub variants: Vec<(String, Vec<(String, Type)>)>,
    /// `(variant, field index)` of the fields that lead back to this enum by value
    /// (`Add(a: Expr, b: Expr)`); they are boxed in Rust so the enum has a finite size.
    pub boxed: HashSet<(String, usize)>,
}

impl EnumInfo {
    pub fn variant(&self, name: &str) -> Option<&Vec<(String, Type)>> {
        self.variants.iter().find(|(n, _)| n == name).map(|(_, f)| f)
    }

    pub fn is_boxed(&self, variant: &str, field: usize) -> bool {
        self.boxed.contains(&(variant.to_string(), field))
    }
}

#[derive(Debug, Clone)]
pub struct StructMethod {
    pub sig: Signature,
    pub is_mut: bool,
    /// A `static async fn`. (An `async fn` on a value has `Async<T>` as its `sig.ret`.)
    pub is_async: bool,
    pub is_static: bool,
    pub is_private: bool,
}

#[derive(Debug, Clone)]
pub struct StructOp {
    pub op: BinOp,
    /// `None` for unary minus.
    pub param: Option<Type>,
    pub ret: Type,
    /// Index among this struct's operators, used for the Rust method name.
    pub index: usize,
}

#[derive(Debug, Clone)]
pub struct StructInfo {
    pub decl: StructDecl,
    pub tparams: Vec<String>,
    pub bounds: Bounds,
    pub fields: Vec<(String, Type)>,
    pub private_fields: HashSet<String>,
    /// `private(set)` fields: assignable only inside the struct.
    pub private_set_fields: HashSet<String>,
    /// Fields without `var`: set when the struct is built, never after.
    pub fixed_fields: HashSet<String>,
    pub methods: HashMap<String, StructMethod>,
    pub ops: Vec<StructOp>,
    /// Built-in interfaces listed after `:` (`struct Version : Ord`).
    pub capabilities: Vec<Bound>,
    /// Methods the compiler writes from the fields (`compare` for `Ord`), not the user.
    pub generated: HashSet<String>,
    /// `const` and `static var` members, in declaration order.
    pub static_values: Vec<(String, StaticInfo)>,
}

impl StructInfo {
    /// Arguments `Name(...)` needs: fields without a default must be given, trailing
    /// fields with defaults may be left out.
    pub fn required_args(&self) -> usize {
        self.decl.fields.iter().rposition(|f| f.default.is_none()).map(|i| i + 1).unwrap_or(0)
    }
}

/// Names of user-defined types, used to resolve `TypeExpr::Named`.
#[derive(Debug, Default)]
pub struct TypeNames {
    pub classes: HashSet<String>,
    pub ifaces: HashSet<String>,
    pub enums: HashSet<String>,
    pub structs: HashSet<String>,
    /// Generic structs and their number of type parameters.
    pub struct_arity: HashMap<String, usize>,
    pub externs: HashSet<String>,
    /// Generic classes and their number of type parameters.
    pub generic: HashMap<String, usize>,
    /// Generic enums and their number of type parameters.
    pub enum_arity: HashMap<String, usize>,
    /// Generic interfaces and their number of type parameters.
    pub iface_arity: HashMap<String, usize>,
}

impl TypeNames {
    /// Is `name` any declared type (class, interface, enum, struct or extern type)?
    pub fn contains(&self, name: &str) -> bool {
        self.classes.contains(name)
            || self.ifaces.contains(name)
            || self.enums.contains(name)
            || self.structs.contains(name)
            || self.externs.contains(name)
    }
}

#[derive(Debug)]
pub struct Model {
    pub classes: HashMap<String, ClassInfo>,
    /// Classes ordered so that parents come before children.
    pub class_order: Vec<String>,
    pub interfaces: HashMap<String, InterfaceInfo>,
    pub interface_order: Vec<String>,
    pub functions: HashMap<String, Signature>,
    /// `extern fn`s: signature and the Rust path to call.
    pub extern_fns: HashMap<String, (Signature, String)>,
    /// Type parameters of generic functions.
    pub fn_tparams: HashMap<String, Vec<String>>,
    pub fn_bounds: HashMap<String, Bounds>,
    /// Top-level `async fn`s.
    pub async_fns: HashSet<String>,
    pub enums: HashMap<String, EnumInfo>,
    pub enum_order: Vec<String>,
    /// Enums whose payloads can all be printed and compared.
    pub plain_enums: HashSet<String>,
    /// Top-level `const`s and their types.
    pub consts: HashMap<String, Type>,
    pub structs: HashMap<String, StructInfo>,
    pub struct_order: Vec<String>,
    /// Structs whose fields can all be printed and compared.
    pub plain_structs: HashSet<String>,
    /// Enums and structs that can be printed: the plain ones, and those holding objects whose
    /// class has `Show`.
    pub show_enums: HashSet<String>,
    pub show_structs: HashSet<String>,
    /// Enums and structs that can be compared with `==`: the plain ones, and those holding
    /// objects whose class has `Eq`.
    pub eq_enums: HashSet<String>,
    pub eq_structs: HashSet<String>,
    pub names: TypeNames,
    /// Declarations marked `#[deprecated]`, with the message, if any.
    pub deprecated: HashMap<crate::index::Symbol, Option<String>>,
}

pub const BUILTINS: &[&str] =
    &["print", "println", "len", "str", "int", "float", "input", "chr", "args", "assert", "assert_eq"];
pub(crate) const RESERVED_TYPES: &[&str] = &[
    "Rc", "RefCell", "String", "Vec", "BTreeMap", "Result", "Ok", "Err", "Thread", "Channel", "Shared", "Task",
    "Async", "Math", "Random", "Time", "Option", "Some", "None", "Box", "Self", "std", "main", "int", "float", "bool",
    "str", "void",
];

impl Model {
    /// The class itself followed by its parents up to the root.
    pub fn ancestors(&self, name: &str) -> Vec<String> {
        let mut out = vec![];
        let mut cur = Some(name.to_string());
        while let Some(n) = cur {
            cur = self.classes[&n].parent.clone();
            out.push(n);
        }
        out
    }

    pub fn has_subclasses(&self, name: &str) -> bool {
        !self.classes[name].children.is_empty()
    }

    pub fn is_subclass(&self, child: &str, parent: &str) -> bool {
        self.ancestors(child).iter().any(|a| a == parent)
    }

    /// The type parameters of `ancestor` (a base class of `class`), in terms of `class`'s
    /// own. Empty for `class` itself, whose parameters stand for themselves.
    pub fn ancestor_bindings(&self, class: &str, ancestor: &str) -> HashMap<String, Type> {
        let mut map = HashMap::new();
        let mut cur = class;
        while cur != ancestor {
            let info = &self.classes[cur];
            let Some(p) = &info.parent else { break };
            let args: Vec<Type> = info.parent_args.iter().map(|t| subst(t, &map)).collect();
            map = self.bindings(p, &args);
            cur = p;
        }
        map
    }

    /// The type of an object of class `class<args>` (`args` empty when not generic).
    pub fn object_type(class: &str, args: Vec<Type>) -> Type {
        if args.is_empty() { Type::Class(class.to_string()) } else { Type::Generic(class.to_string(), args) }
    }

    /// `class` with its own type parameters as arguments: the type of `self` in it.
    pub fn self_type(&self, class: &str) -> Type {
        Self::object_type(class, self.classes[class].tparams.iter().cloned().map(Type::Param).collect())
    }

    /// `class<args>` seen as its base class `target` (or itself), or `None` when it is not one.
    pub fn as_ancestor(&self, class: &str, args: &[Type], target: &str) -> Option<Type> {
        if !self.is_subclass(class, target) {
            return None;
        }
        let own = self.bindings(class, args);
        let up = self.ancestor_bindings(class, target);
        Some(subst(&subst(&self.self_type(target), &up), &own))
    }

    /// All fields with their declaring class, root fields first.
    pub fn all_fields(&self, name: &str) -> Vec<(String, Type, String)> {
        let mut out = vec![];
        for a in self.ancestors(name).iter().rev() {
            let map = self.ancestor_bindings(name, a);
            for (f, t) in &self.classes[a].fields {
                out.push((f.clone(), subst(t, &map), a.clone()));
            }
        }
        out
    }

    /// Most-derived definition of a method: (owner class, signature in `class`'s terms).
    pub fn find_method(&self, class: &str, method: &str) -> Option<(String, Signature)> {
        for a in self.ancestors(class) {
            if let Some(sig) = self.classes[&a].methods.get(method) {
                let sig = subst_sig(sig, &self.ancestor_bindings(class, &a));
                return Some((a, sig));
            }
        }
        None
    }

    /// The type parameters of `class`'s method `method` itself (its own, inherited, or a
    /// default from an interface), if it has any; in `class`'s terms.
    pub fn method_generics(&self, class: &str, method: &str) -> Option<MethodGenerics> {
        if let Some((owner, _)) = self.find_method(class, method) {
            let g = self.classes[&owner].generic_methods.get(method)?;
            return Some(g.subst(&self.ancestor_bindings(class, &owner)));
        }
        let (iface, _) = self.default_method(class, method)?;
        let args = self.class_iface_args(class, &iface).unwrap_or_default();
        self.iface_method_generics(&iface, &args, method)
    }

    /// The same for method `method` of the interface type `iface<args>`.
    pub fn iface_method_generics(&self, iface: &str, args: &[Type], method: &str) -> Option<MethodGenerics> {
        let d = self.declaring_interface(iface, method)?;
        let g = self.interfaces[&d].generic_methods.get(method)?;
        let dargs = self.iface_args(iface, args, &d)?;
        Some(g.subst(&self.iface_bindings(&d, &dargs)))
    }

    /// Nearest strictly-above definition, used by `super.m()`.
    pub fn find_super_method(&self, class: &str, method: &str) -> Option<(String, Signature)> {
        let parent = self.classes[class].parent.as_ref()?;
        let (owner, sig) = self.find_method(parent, method)?;
        Some((owner, subst_sig(&sig, &self.ancestor_bindings(class, parent))))
    }

    pub fn find_init(&self, class: &str) -> Option<(String, Signature)> {
        for a in self.ancestors(class) {
            if let Some(sig) = &self.classes[&a].init {
                let sig = subst_sig(sig, &self.ancestor_bindings(class, &a));
                return Some((a, sig));
            }
        }
        None
    }

    /// The `init` that `super(...)` in `class`'s `init` runs.
    pub fn find_super_init(&self, class: &str) -> Option<(String, Signature)> {
        let parent = self.classes[class].parent.as_ref()?;
        let (owner, sig) = self.find_init(parent)?;
        Some((owner, subst_sig(&sig, &self.ancestor_bindings(class, parent))))
    }

    /// Every method name visible on a class, mapped to its most-derived owner.
    pub fn method_table(&self, class: &str) -> Vec<(String, String, Signature)> {
        let mut seen = HashSet::new();
        let mut out = vec![];
        for a in self.ancestors(class) {
            let map = self.ancestor_bindings(class, &a);
            let mut names: Vec<&String> = self.classes[&a].methods.keys().collect();
            names.sort();
            for mname in names {
                if seen.insert(mname.clone()) {
                    let sig = subst_sig(&self.classes[&a].methods[mname], &map);
                    out.push((mname.clone(), a.clone(), sig));
                }
            }
        }
        out.sort_by(|a, b| a.0.cmp(&b.0));
        out
    }

    /// Interfaces implemented by a class, directly, through a base class, or as
    /// super-interfaces of those.
    pub fn all_interfaces(&self, class: &str) -> Vec<String> {
        let mut out: Vec<String> = vec![];
        for a in self.ancestors(class).iter().rev() {
            for i in &self.classes[a].interfaces {
                for s in self.iface_closure(i) {
                    if !out.contains(&s) {
                        out.push(s);
                    }
                }
            }
        }
        out
    }

    /// The interface followed by all of its super-interfaces (each once).
    pub fn iface_closure(&self, iface: &str) -> Vec<String> {
        let mut out = vec![iface.to_string()];
        let mut i = 0;
        while i < out.len() {
            for s in &self.interfaces[&out[i]].supers {
                if !out.contains(s) {
                    out.push(s.clone());
                }
            }
            i += 1;
        }
        out
    }

    /// Like `iface_closure`, but keeps repeats so cycles can be detected.
    pub(crate) fn iface_closure_of(&self, iface: &str) -> Vec<String> {
        let mut out = vec![iface.to_string()];
        let mut i = 0;
        while i < out.len() && out.len() < 1000 {
            let supers = self.interfaces[&out[i]].supers.clone();
            for s in supers {
                if s == iface {
                    out.push(s);
                    return out;
                }
                if !out.contains(&s) {
                    out.push(s);
                }
            }
            i += 1;
        }
        out
    }

    /// Signature of a method visible on an interface (own or inherited), as declared (a
    /// generic interface's type parameters left in).
    pub fn interface_method(&self, iface: &str, method: &str) -> Option<Signature> {
        self.declaring_interface(iface, method)
            .and_then(|d| self.interfaces[&d].methods.iter().find(|(n, _)| n == method).map(|(_, s)| s.clone()))
    }

    /// Method `method` of the interface type `iface<args>`, with the type arguments filled in.
    pub fn interface_method_of(&self, iface: &str, args: &[Type], method: &str) -> Option<Signature> {
        let d = self.declaring_interface(iface, method)?;
        let sig = self.interfaces[&d].methods.iter().find(|(n, _)| n == method).map(|(_, s)| s.clone())?;
        let dargs = self.iface_args(iface, args, &d)?;
        Some(subst_sig(&sig, &self.iface_bindings(&d, &dargs)))
    }

    /// A generic interface's type parameters mapped to `args`.
    pub fn iface_bindings(&self, iface: &str, args: &[Type]) -> HashMap<String, Type> {
        self.interfaces[iface].tparams.iter().cloned().zip(args.iter().cloned()).collect()
    }

    /// The type arguments `target` gets when it is reached from `iface<args>` (itself or
    /// through super-interfaces), or `None` when `target` is not among them.
    pub fn iface_args(&self, iface: &str, args: &[Type], target: &str) -> Option<Vec<Type>> {
        self.iface_args_seen(iface, args, target, &mut HashSet::new())
    }

    fn iface_args_seen(
        &self,
        iface: &str,
        args: &[Type],
        target: &str,
        seen: &mut HashSet<String>,
    ) -> Option<Vec<Type>> {
        if iface == target {
            return Some(args.to_vec());
        }
        if !seen.insert(iface.to_string()) {
            return None;
        }
        let info = &self.interfaces[iface];
        let map = self.iface_bindings(iface, args);
        for s in &info.supers {
            let sargs: Vec<Type> = info.super_args.get(s).into_iter().flatten().map(|t| subst(t, &map)).collect();
            if let Some(found) = self.iface_args_seen(s, &sargs, target, seen) {
                return Some(found);
            }
        }
        None
    }

    /// A method `class` gets from a default body in one of its interfaces (when neither it nor
    /// an ancestor defines the method): (the interface that declares it, the signature with
    /// the class's type arguments filled in).
    pub fn default_method(&self, class: &str, method: &str) -> Option<(String, Signature)> {
        if self.find_method(class, method).is_some() {
            return None;
        }
        self.all_interfaces(class).into_iter().find_map(|i| {
            if !self.interfaces[&i].defaults.contains(method) {
                return None;
            }
            let args = self.class_iface_args(class, &i).unwrap_or_default();
            self.interface_method_of(&i, &args, method).map(|sig| (i, sig))
        })
    }

    /// The type arguments with which `class` (or an ancestor) implements `target`, in terms
    /// of `class`'s type parameters.
    pub fn class_iface_args(&self, class: &str, target: &str) -> Option<Vec<Type>> {
        for a in self.ancestors(class) {
            let info = &self.classes[&a];
            let map = self.ancestor_bindings(class, &a);
            for i in &info.interfaces {
                let args: Vec<Type> =
                    info.interface_args.get(i).into_iter().flatten().map(|t| subst(t, &map)).collect();
                if let Some(found) = self.iface_args(i, &args, target) {
                    return Some(found);
                }
            }
        }
        None
    }

    /// The type arguments with which the object type `class<args>` is a `target`.
    pub fn object_iface_args(&self, class: &str, args: &[Type], target: &str) -> Option<Vec<Type>> {
        let map = self.bindings(class, args);
        let found = self.class_iface_args(class, target)?;
        Some(found.iter().map(|t| subst(t, &map)).collect())
    }

    /// The interface (this one or a super-interface) that declares `method`.
    pub fn declaring_interface(&self, iface: &str, method: &str) -> Option<String> {
        self.iface_closure(iface).into_iter().find(|i| self.interfaces[i].methods.iter().any(|(n, _)| n == method))
    }

    /// `static fn` visible on a class (own or inherited): (owner, signature).
    pub fn find_static(&self, class: &str, method: &str) -> Option<(String, Signature)> {
        for a in self.ancestors(class) {
            if let Some(sig) = self.classes[&a].statics.get(method) {
                return Some((a, sig.clone()));
            }
        }
        None
    }

    /// Methods that get declared in the class's own Rust trait: introduced by this
    /// class (not inherited, not an override) and not part of an interface it implements.
    pub fn new_trait_methods(&self, class: &str) -> Vec<(String, Signature)> {
        let info = &self.classes[class];
        let ifaces = self.all_interfaces(class);
        let mut out: Vec<(String, Signature)> = info
            .methods
            .iter()
            .filter(|(n, _)| info.parent.as_ref().and_then(|p| self.find_method(p, n)).is_none())
            .filter(|(n, _)| !ifaces.iter().any(|i| self.interface_method(i, n).is_some()))
            .map(|(n, s)| (n.clone(), s.clone()))
            .collect();
        out.sort_by(|a, b| a.0.cmp(&b.0));
        out
    }

    /// Rust trait that declares `method` when called through static type `class`.
    pub fn dispatch_trait(&self, class: &str, method: &str) -> String {
        for i in self.all_interfaces(class) {
            if self.interfaces[&i].methods.iter().any(|(n, _)| n == method) {
                return i;
            }
        }
        // Topmost class that defines it.
        let mut owner = class.to_string();
        for a in self.ancestors(class) {
            if self.classes[&a].methods.contains_key(method) {
                owner = a;
            }
        }
        class_trait(&owner)
    }

    pub fn resolve(&self, t: &TypeExpr, tparams: &[String]) -> Result<Type> {
        resolve_type(t, &self.names, tparams)
    }

    /// Fields of a generic class whose type is a bare type parameter are stored as
    /// `Option<T>` (there is no default value for an unknown type), also in subclasses that
    /// say what `T` is.
    pub fn is_wrapped_field(&self, class: &str, field: &str) -> bool {
        let wrapped = |c: &ClassInfo| c.fields.iter().any(|(n, t)| n == field && matches!(t, Type::Param(_)));
        self.classes.contains_key(class) && self.ancestors(class).iter().any(|a| wrapped(&self.classes[a]))
    }

    /// Maps a generic class's type parameters to concrete arguments.
    pub fn bindings(&self, class: &str, args: &[Type]) -> HashMap<String, Type> {
        self.classes[class].tparams.iter().cloned().zip(args.iter().cloned()).collect()
    }

    /// Whether class `c` (or a base class) lists the built-in interface `b`.
    /// `Ord` includes `Eq`.
    pub fn class_has(&self, c: &str, b: &Bound) -> bool {
        self.capability_root(c, b).is_some()
    }

    /// Whether struct `st` lists the built-in interface `b` (`Ord` includes `Eq`).
    pub fn struct_has(&self, st: &str, b: &Bound) -> bool {
        self.structs
            .get(st)
            .is_some_and(|s| s.capabilities.contains(b) || (*b == Bound::Eq && s.capabilities.contains(&Bound::Ord)))
    }

    /// Whether struct `st` lists `b` and writes its method itself (`override fn equals`).
    pub fn struct_writes(&self, st: &str, b: &Bound) -> bool {
        self.struct_has(st, b) && b.method().is_some_and(|m| !self.structs[st].generated.contains(m))
    }

    /// The first class from the root down to `c` that lists `b` (or `Ord`, for `Eq`): the
    /// type of the `other` parameter of its `equals` / `compare`.
    pub fn capability_root(&self, c: &str, b: &Bound) -> Option<String> {
        if !self.classes.contains_key(c) {
            return None;
        }
        let lists = |a: &String| {
            let caps = &self.classes[a].capabilities;
            caps.contains(b) || (*b == Bound::Eq && caps.contains(&Bound::Ord))
        };
        self.ancestors(c).into_iter().rev().find(lists)
    }

    /// The built-in interface whose method `method` class `c` gets, if any.
    pub fn capability_of(&self, c: &str, method: &str) -> Option<Bound> {
        CAPABILITIES
            .iter()
            .filter(|(_, m)| *m == method)
            .filter_map(|(n, _)| Bound::capability(n))
            .find(|b| self.class_has(c, b))
    }

    /// The signature of the method the built-in interface `b` gives class `c`.
    pub fn capability_signature(&self, c: &str, b: &Bound) -> Signature {
        let other = || {
            let root = self.capability_root(c, b).unwrap_or(c.to_string());
            vec![("other".to_string(), subst(&self.self_type(&root), &self.ancestor_bindings(c, &root)))]
        };
        match b {
            Bound::Show => Signature { params: vec![], ret: Type::Str },
            Bound::Eq => Signature { params: other(), ret: Type::Bool },
            Bound::Ord => Signature { params: other(), ret: Type::Int },
            Bound::Interface(..) => unreachable!("only built-in interfaces give methods"),
        }
    }

    /// Values that can be compared with `==`: what `is_plain_with` allows, and objects whose
    /// class has `Eq` (also inside arrays, optionals, maps, tuples, results, structs, enums).
    pub fn comparable_with(&self, t: &Type, param: &dyn Fn(&str) -> bool) -> bool {
        let cmp = |t: &Type| self.comparable_with(t, param);
        match t {
            Type::Class(c) | Type::Generic(c, _) => self.class_has(c, &Bound::Eq),
            Type::Array(i) | Type::Optional(i) => cmp(i),
            Type::Map(k, v) => self.is_plain_with(k, param) && cmp(v),
            Type::Tuple(parts) => parts.iter().all(cmp),
            Type::Result(t, e) => (**t == Type::Void || cmp(t)) && cmp(e),
            Type::Struct(st, args) => {
                (self.plain_structs.contains(st) || self.eq_structs.contains(st) || self.struct_has(st, &Bound::Eq))
                    && args.iter().all(cmp)
            }
            Type::Enum(e, args) => (self.plain_enums.contains(e) || self.eq_enums.contains(e)) && args.iter().all(cmp),
            other => self.is_plain_with(other, param),
        }
    }

    /// Values that can be ordered with `<` and `sort`: numbers, strings, booleans and objects
    /// whose class has `Ord`.
    pub fn ordered_with(&self, t: &Type, param: &dyn Fn(&str) -> bool) -> bool {
        match t {
            Type::Int | Type::Float | Type::Str | Type::Bool => true,
            Type::Class(c) | Type::Generic(c, _) => self.class_has(c, &Bound::Ord),
            Type::Struct(st, _) => self.struct_has(st, &Bound::Ord),
            Type::Param(p) => param(p),
            _ => false,
        }
    }

    /// Values that can be printed: what `is_plain_with` allows, and objects whose class has
    /// `Show` (also inside arrays, optionals, maps, tuples and results).
    pub fn showable_with(&self, t: &Type, param: &dyn Fn(&str) -> bool) -> bool {
        let show = |t: &Type| self.showable_with(t, param);
        match t {
            Type::Class(c) | Type::Generic(c, _) => self.class_has(c, &Bound::Show),
            Type::Array(i) | Type::Optional(i) => show(i),
            Type::Map(k, v) => self.is_plain_with(k, param) && show(v),
            Type::Tuple(parts) => parts.iter().all(show),
            Type::Result(t, e) => (**t == Type::Void || show(t)) && show(e),
            Type::Struct(st, args) => {
                (self.plain_structs.contains(st) || self.show_structs.contains(st) || self.struct_has(st, &Bound::Show))
                    && args.iter().all(show)
            }
            Type::Enum(e, args) => {
                (self.plain_enums.contains(e) || self.show_enums.contains(e)) && args.iter().all(show)
            }
            other => self.is_plain_with(other, param),
        }
    }

    /// Can a value of type `t` lead to an object of class `c`, directly or through the
    /// fields of the objects and structs it holds? A generated `as_str` for `c` would then
    /// print forever.
    pub fn reaches_class(&self, t: &Type, c: &str, seen: &mut HashSet<String>) -> bool {
        match t {
            Type::Array(i) | Type::Optional(i) => self.reaches_class(i, c, seen),
            Type::Map(_, v) => self.reaches_class(v, c, seen),
            Type::Tuple(parts) => parts.iter().any(|p| self.reaches_class(p, c, seen)),
            Type::Result(a, e) => self.reaches_class(a, c, seen) || self.reaches_class(e, c, seen),
            Type::Struct(st, args) => {
                if !seen.insert(format!("struct {}", st)) {
                    return false;
                }
                let map = self.struct_bindings(st, args);
                self.structs[st].fields.iter().any(|(_, ft)| self.reaches_class(&subst(ft, &map), c, seen))
            }
            Type::Class(d) | Type::Generic(d, _) => {
                // A `d` field can hold a `c` when `c` is `d` or derives from it, and the reverse.
                if self.is_subclass(c, d) || self.is_subclass(d, c) {
                    return true;
                }
                if !seen.insert(d.clone()) {
                    return false;
                }
                let mut classes = vec![d.clone()];
                let mut i = 0;
                while i < classes.len() {
                    classes.extend(self.classes[&classes[i]].children.iter().cloned());
                    i += 1;
                }
                classes.iter().any(|x| self.all_fields(x).iter().any(|(_, ft, _)| self.reaches_class(ft, c, seen)))
            }
            Type::Interface(i, _) => {
                let implementers: Vec<String> =
                    self.class_order.iter().filter(|x| self.all_interfaces(x).contains(i)).cloned().collect();
                implementers.into_iter().any(|x| self.reaches_class(&Type::Class(x), c, seen))
            }
            _ => false,
        }
    }

    /// Values that can be printed and compared with `==`.
    pub fn is_plain(&self, t: &Type) -> bool {
        self.is_plain_with(t, &|_| false)
    }

    /// `is_plain`, with `param(T)` saying whether the type parameter `T` counts as plain.
    pub fn is_plain_with(&self, t: &Type, param: &dyn Fn(&str) -> bool) -> bool {
        let plain = |t: &Type| self.is_plain_with(t, param);
        match t {
            Type::Int | Type::Float | Type::Bool | Type::Str => true,
            Type::Param(p) => param(p),
            Type::Array(i) | Type::Optional(i) => plain(i),
            Type::Map(k, v) => plain(k) && plain(v),
            Type::Enum(e, args) => self.plain_enums.contains(e) && args.iter().all(plain),
            Type::Struct(st, args) => self.plain_structs.contains(st) && args.iter().all(plain),
            Type::Result(t, e) => (**t == Type::Void || plain(t)) && plain(e),
            Type::Tuple(parts) => parts.iter().all(plain),
            _ => false,
        }
    }

    /// Can values of this type be moved to another thread? Plain data, channels and
    /// shared cells can; objects, function values and type parameters cannot.
    pub fn is_sendable(&self, t: &Type) -> bool {
        match t {
            Type::Int | Type::Float | Type::Bool | Type::Str | Type::Void | Type::Extern(_) => true,
            Type::Channel(_) | Type::Shared(_) => true,
            Type::Array(i) | Type::Optional(i) => self.is_sendable(i),
            Type::Map(k, v) | Type::Result(k, v) => self.is_sendable(k) && self.is_sendable(v),
            Type::Tuple(parts) => parts.iter().all(|p| self.is_sendable(p)),
            Type::Struct(st, args) => {
                let map = self.struct_bindings(st, args);
                self.structs[st].fields.iter().all(|(_, ft)| self.is_sendable(&subst(ft, &map)))
            }
            Type::Enum(e, args) => {
                let info = self.enum_variants(e, args);
                info.variants.iter().all(|(_, fs)| fs.iter().all(|(_, ft)| self.is_sendable(ft)))
            }
            _ => false,
        }
    }

    /// `is_plain`, but type parameters count as plain (used for generic struct definitions).
    pub(crate) fn is_plain_params_ok(&self, t: &Type) -> bool {
        self.is_plain_with(t, &|_| true)
    }

    /// The `const` and `static var` members of the class or struct `owner`.
    pub fn static_values_of(&self, owner: &str) -> Option<&[(String, StaticInfo)]> {
        match (self.classes.get(owner), self.structs.get(owner)) {
            (Some(c), _) => Some(&c.static_values),
            (_, Some(s)) => Some(&s.static_values),
            _ => None,
        }
    }

    /// `owner.name` as a `const` or `static var` member.
    pub fn static_value(&self, owner: &str, name: &str) -> Option<&StaticInfo> {
        self.static_values_of(owner)?.iter().find(|(n, _)| n == name).map(|(_, s)| s)
    }

    /// The enum `e` with its type parameters replaced by `args` (as is when not generic).
    pub fn enum_variants(&self, e: &str, args: &[Type]) -> EnumInfo {
        let mut info = self.enums[e].clone();
        let map: HashMap<String, Type> = info.tparams.iter().cloned().zip(args.iter().cloned()).collect();
        for (_, fields) in &mut info.variants {
            for (_, t) in fields.iter_mut() {
                *t = subst(t, &map);
            }
        }
        info
    }

    /// A struct's type parameters mapped to `args` (empty for non-generic structs).
    pub fn struct_bindings(&self, st: &str, args: &[Type]) -> HashMap<String, Type> {
        self.structs[st].tparams.iter().cloned().zip(args.iter().cloned()).collect()
    }

    /// Does the enum or struct `current` hold `target` by value (not behind an array,
    /// map, object or boxed enum field)? Such a type would be infinitely large.
    pub(crate) fn value_contains(&self, current: &str, target: &str, seen: &mut HashSet<String>) -> bool {
        if !seen.insert(current.to_string()) {
            return false;
        }
        let mut inner = vec![];
        if let Some(en) = self.enums.get(current) {
            for (v, fs) in &en.variants {
                for (i, (_, t)) in fs.iter().enumerate() {
                    if !en.is_boxed(v, i) {
                        held_by_value(t, &mut inner);
                    }
                }
            }
        }
        if let Some(st) = self.structs.get(current) {
            for (_, t) in &st.fields {
                held_by_value(t, &mut inner);
            }
        }
        inner.iter().any(|e| e == target || self.value_contains(e, target, seen))
    }

    /// Does a value of type `t` hold the enum or struct `target` by value?
    pub(crate) fn type_contains(&self, t: &Type, target: &str) -> bool {
        let mut inner = vec![];
        held_by_value(t, &mut inner);
        inner.iter().any(|e| e == target || self.value_contains(e, target, &mut HashSet::new()))
    }

    /// Can a value of type `from` be used where `to` is expected?
    pub fn assignable(&self, from: &Type, to: &Type) -> bool {
        if from == to {
            return true;
        }
        match (from, to) {
            (Type::NoneLit, Type::Optional(_)) => true,
            (Type::Optional(a), Type::Optional(b)) => self.assignable(a, b),
            (Type::Result(a, ea), Type::Result(b, eb)) => ea == eb && self.assignable(a, b),
            (f, Type::Optional(inner)) => self.assignable(f, inner),
            (Type::Class(_) | Type::Generic(..), Type::Class(c) | Type::Generic(c, _)) => {
                let (d, dargs) = object_parts(from).unwrap_or_default();
                self.as_ancestor(d, dargs, c).as_ref() == Some(to)
            }
            (Type::Class(_) | Type::Generic(..), Type::Interface(i, args)) => {
                let (d, dargs) = object_parts(from).unwrap_or_default();
                self.object_iface_args(d, dargs, i).as_deref() == Some(args)
            }
            (Type::Interface(a, aa), Type::Interface(b, ba)) => self.iface_args(a, aa, b).as_deref() == Some(ba),
            (Type::Array(a), Type::Array(b)) => self.assignable(a, b),
            (Type::Map(ka, va), Type::Map(kb, vb)) => ka == kb && self.assignable(va, vb),
            (Type::Tuple(a), Type::Tuple(b)) => {
                a.len() == b.len() && a.iter().zip(b).all(|(x, y)| self.assignable(x, y))
            }
            _ => false,
        }
    }
}

/// Gives a position to errors raised without one (e.g. from type resolution).
pub fn at_pos(mut e: kalinga_syntax::error::Diagnostic, pos: Span) -> kalinga_syntax::error::Diagnostic {
    if e.span == Span::default() {
        e.span = pos;
    }
    e
}

/// The class and type arguments of an object type.
pub fn object_parts(t: &Type) -> Option<(&str, &[Type])> {
    match t {
        Type::Class(c) => Some((c, &[])),
        Type::Generic(c, args) => Some((c, args)),
        _ => None,
    }
}

pub fn class_trait(class: &str) -> String {
    format!("__I_{}", class)
}

pub(crate) fn resolve_type(t: &TypeExpr, names: &TypeNames, tparams: &[String]) -> Result<Type> {
    Ok(match t {
        TypeExpr::Int => Type::Int,
        TypeExpr::Float => Type::Float,
        TypeExpr::Bool => Type::Bool,
        TypeExpr::Str => Type::Str,
        TypeExpr::Void => Type::Void,
        TypeExpr::Array(inner) => {
            let i = resolve_type(inner, names, tparams)?;
            if i == Type::Void {
                return err("array of void is not allowed", Span::default());
            }
            Type::Array(Box::new(i))
        }
        TypeExpr::Tuple(parts) => {
            if parts.len() > 6 {
                return err("a tuple has at most 6 parts; use a struct for more", Span::default());
            }
            let mut out = vec![];
            for p in parts {
                let t = resolve_type(p, names, tparams)?;
                if t == Type::Void {
                    return err("a tuple part cannot be `void`", Span::default());
                }
                out.push(t);
            }
            Type::Tuple(out)
        }
        TypeExpr::Map(k, v) => {
            let kt = resolve_type(k, names, tparams)?;
            if !is_map_key(&kt) {
                return err(format!("map keys must be `int`, `str` or `bool`, not `{}`", kt), Span::default());
            }
            let vt = resolve_type(v, names, tparams)?;
            if vt == Type::Void {
                return err("map of void is not allowed", Span::default());
            }
            Type::Map(Box::new(kt), Box::new(vt))
        }
        TypeExpr::Func(ps, r) => {
            let mut params = Vec::new();
            for p in ps {
                let t = resolve_type(p, names, tparams)?;
                if t == Type::Void {
                    return err("a function parameter cannot be void", Span::default());
                }
                params.push(t);
            }
            Type::Func(params, Box::new(resolve_type(r, names, tparams)?))
        }
        TypeExpr::Optional(inner) => {
            let i = resolve_type(inner, names, tparams)?;
            if matches!(i, Type::Optional(_)) {
                return err("nested optional `T??` is not allowed", Span::default());
            }
            Type::Optional(Box::new(i))
        }
        TypeExpr::Named(n, args, pos) => resolve_named(n, args, *pos, names, tparams)?,
    })
}

/// A named type, `Name` or `Name<args>`: a type parameter, a built-in generic type, or a
/// declared class, interface, enum, struct or extern type.
fn resolve_named(n: &str, args: &[TypeExpr], pos: Span, names: &TypeNames, tparams: &[String]) -> Result<Type> {
    if tparams.iter().any(|t| t == n) {
        if !args.is_empty() {
            return err(format!("type parameter `{}` does not take type arguments", n), pos);
        }
        return Ok(Type::Param(n.to_string()));
    }
    if matches!(n, "Channel" | "Shared" | "Task" | "Async") {
        if args.len() != 1 {
            return err(format!("`{}` needs one type: `{}<int>`", n, n), pos);
        }
        let t = Box::new(resolve_type(&args[0], names, tparams)?);
        return Ok(match n {
            "Channel" => Type::Channel(t),
            "Shared" => Type::Shared(t),
            "Async" => Type::Async(t),
            _ => Type::Task(t),
        });
    }
    if n == "Result" {
        if args.len() != 2 {
            return err("`Result` needs two types: `Result<T, E>` (value type, error type)", pos);
        }
        let t = resolve_type(&args[0], names, tparams)?;
        let e = resolve_type(&args[1], names, tparams)?;
        if e == Type::Void {
            return err("the error type of a `Result` cannot be void", pos);
        }
        return Ok(Type::Result(Box::new(t), Box::new(e)));
    }
    if let Some(&arity) = names.iface_arity.get(n) {
        if args.len() != arity {
            return err(format!("`{}` needs {} type argument(s), e.g. `{}<int>`", n, arity, n), pos);
        }
        let mut targs = Vec::new();
        for a in args {
            targs.push(resolve_type(a, names, tparams)?);
        }
        return Ok(Type::Interface(n.to_string(), targs));
    }
    if let Some(&arity) = names.enum_arity.get(n) {
        if args.len() != arity {
            return err(format!("`{}` needs {} type argument(s), e.g. `{}<int>`", n, arity, n), pos);
        }
        let mut targs = Vec::new();
        for a in args {
            targs.push(resolve_type(a, names, tparams)?);
        }
        return Ok(Type::Enum(n.to_string(), targs));
    }
    if let Some(&arity) = names.struct_arity.get(n) {
        if args.len() != arity {
            return err(format!("`{}` needs {} type argument(s), e.g. `{}<int>`", n, arity, n), pos);
        }
        let mut targs = Vec::new();
        for a in args {
            targs.push(resolve_type(a, names, tparams)?);
        }
        return Ok(Type::Struct(n.to_string(), targs));
    }
    if let Some(&arity) = names.generic.get(n) {
        if args.len() != arity {
            return err(format!("`{}` needs {} type argument(s), e.g. `{}<int>`", n, arity, n), pos);
        }
        let mut targs = Vec::new();
        for a in args {
            let t = resolve_type(a, names, tparams)?;
            if t == Type::Void {
                return err("`void` cannot be a type argument", pos);
            }
            targs.push(t);
        }
        return Ok(Type::Generic(n.to_string(), targs));
    }
    if !args.is_empty() {
        return err(format!("`{}` is not generic and takes no type arguments", n), pos);
    }
    let n = n.to_string();
    Ok(if names.classes.contains(&n) {
        Type::Class(n)
    } else if names.ifaces.contains(&n) {
        Type::Interface(n, vec![])
    } else if names.enums.contains(&n) {
        Type::Enum(n, vec![])
    } else if names.structs.contains(&n) {
        Type::Struct(n, vec![])
    } else if names.externs.contains(&n) {
        Type::Extern(n)
    } else {
        let declared =
            names.classes.iter().chain(&names.ifaces).chain(&names.enums).chain(&names.structs).chain(&names.externs);
        let builtin = ["int", "float", "bool", "str", "void", "Result", "Channel", "Shared", "Task", "Async"];
        let all = declared.map(String::as_str).chain(builtin);
        return crate::suggest::unknown(format!("unknown type `{}`", n), pos, &n, all);
    })
}

/// The enums and structs a value of type `t` holds directly (not behind an array, map or object).
fn held_by_value(t: &Type, out: &mut Vec<String>) {
    match t {
        Type::Enum(e, _) | Type::Struct(e, _) => out.push(e.clone()),
        Type::Optional(i) => held_by_value(i, out),
        _ => {}
    }
}
