//! Snapshot-independent syntax facts, and a side-specific, in-memory name index.
//! A blob may appear at several paths. Never cache an import destination on the blob.
mod cargo;
mod csharp;
mod extract;
mod gomod;
mod imports;
mod includes;
mod jvm;
mod python;
mod resolve;
mod unread;
use crate::Grammar;
pub use gomod::GoManifest;
pub use includes::{RustIncludes, RustModulePath};
pub use jvm::jvm_packages;
use serde::Serialize;
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    sync::{
        Arc, Mutex, OnceLock, PoisonError,
        atomic::{AtomicUsize, Ordering},
    },
};
pub use unread::UnreadFile;

type Name = Arc<str>;

#[derive(Clone, Copy, Debug, Default, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Function,
    Method,
    Type,
    Constant,
    Module,
    Field,
    Variable,
    Parameter,
    Label,
    Lifetime,
    Macro,
    #[default]
    Declaration,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Role {
    Read,
    Call,
    Type,
    // The left side of a Java access can denote either a value or a type.
    Qualifier,
    Label,
    Lifetime,
    Macro,
    // A label before `:` or `=` names a member or parameter of something
    // else, never a local: a named argument, a JSX attribute, a
    // destructuring key, a Go struct literal's key or a C# initializer
    // member.
    Member,
    // A key in the literal of a named Go type: that type's field if it has
    // one, otherwise read as any other name, as in a named map type's literal.
    Key,
    // PHP's `$x`, never a constant (see `extract::php_variable`).
    Variable,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
pub struct Span {
    pub line: u32,
    pub columns: [u32; 2],
}

// These states are exclusive. Keep them in a single byte so that adding
// reference metadata doesn't add another machine word to every occurrence.
#[derive(Clone, Copy, PartialEq, Eq)]
enum OccurrenceKind {
    Definition,
    TypeQualifier,
    // The last name of `import X = N.T`: a type, a value or a namespace.
    Alias,
    // A name in a TypeScript type that no type parameter or namespace around
    // it declares: a package's member, an index signature's key, a property a
    // signature takes apart, or a name the grammar misread.
    Unbound,
    Reference,
    // A property key or import can still have a syntactic match in the
    // snapshot, but isn't eligible for a bundled reference.
    Other,
}

struct Occurrence {
    name: Name,
    span: Span,
    byte: u32,
    // Within a containing byte range the class's tree depth identifies it
    // uniquely. Zero is the module. The walk allows at most 256 ancestors.
    python_class: u8,
    // Where the enclosing body starts, or zero outside one: a Python function,
    // lambda or generator, or a C# member within its type. Starts are distinct
    // from zero, even at the first statement.
    body_start: u32,
    role: Role,
    // Some("") for complex receivers. These must never fall through to locals.
    receiver: Option<Name>,
    kind: OccurrenceKind,
    qualified: bool,
}

// A class suite runs immediately inside its enclosing closure. After a
// conditional suite ends the name can still refer to an outer binding.
#[derive(Clone, Copy)]
struct ClassBinding {
    depth: u8,
    suite_end: u32,
}

#[derive(Clone, Copy)]
enum RustString {
    Literal,
    Slice { mutable: bool },
    Owned,
}

// Only recorded for the two supported call shapes. Positions refer to
// occurrences in this blob, never to a result from a particular snapshot.
enum RustReceiver {
    Literal,
    Name { pos: u32, item: u32 },
    Chars(u32),
}

#[derive(Default)]
struct RustMethods {
    calls: HashMap<u32, RustReceiver>,
    trait_imports: Vec<RustTraitImport>,
    type_imports: Vec<(std::ops::Range<u32>, &'static str)>,
    includes: Vec<(std::ops::Range<u32>, Box<str>)>,
    module_paths: Vec<RustModulePath>,
    uncertain: HashSet<Name>,
}

const RUST_LIBRARIES: [&str; 3] = ["std", "core", "alloc"];

// Crate-root imports can redirect a child's unqualified use path in
// Rust 2015. An extern alias or a Cargo library can do so in any edition.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum RustOverride {
    Rust2015,
    AllEditions,
    // Only a library supplied by Cargo can also replace the implicit prelude.
    Cargo,
}

#[derive(PartialEq)]
struct RustTraitImport {
    scope: std::ops::Range<u32>,
    library_root: Option<usize>,
}

#[derive(Clone)]
struct Documentation {
    plain: Box<str>,
    // Only keep a second spelling when layout matters.
    lines: Option<Box<str>>,
}

#[derive(Clone, Copy, Default)]
enum JavaAccess {
    Private,
    #[default]
    Package,
    PublicOrProtected,
}

#[derive(Clone, Default)]
struct Definition {
    java_access: JavaAccess,
    pos: u32,
    kind: Kind,
    scope: std::ops::Range<u32>,
    // Usually the prefix before a declaration takes effect. A Python
    // comprehension also has a visible result expression before this gap.
    hidden: std::ops::Range<u32>,
    // Python for, with and except targets shadow earlier bindings in the suite.
    suite_end: u32,
    exception_alias: bool,
    // Only Python has the closure rule in hidden_at.
    closure: bool,
    // A Python module suite can skip this declaration.
    conditional: bool,
    // A Java guard may exit without establishing a definite binding.
    uncertain_from: u32,
    // Only class bindings participate in class-body lookup.
    class: Option<ClassBinding>,
    owner: Option<Name>,
    hint: Option<Name>,
    signature: Name,
    documentation: Option<Box<Documentation>>,
    local: bool,
    exported: bool,
    reach: Reach,
    // Class and function names that shadow a JavaScript value binding.
    js_value_name: bool,
    js_inline_object: bool,
    js_abstract_class: bool,
    // A Java record component, and whether its call names an implicit accessor.
    java_component: bool,
    java_accessor: bool,
    // Members do not introduce bare names in the enclosing lexical scope.
    js_member: bool,
    type_parameter: bool,
    // The depth of a class whose own scope declares this type parameter global.
    class_global: Option<u8>,
    rust_string: Option<RustString>,
    // In C, two declarations with equal keys are one: the start of the
    // innermost `#if` arm around the declaration whose conditional has another
    // arm, or 0, mixed for a function with its parameter types. `u32::MAX`
    // marks a function the grammar did not read as written, or whose
    // parameters cannot be compared.
    c_key: u32,
}

impl Definition {
    fn hidden_at(&self, n: &Occurrence) -> bool {
        if let Some(depth) = self.class_global {
            return n.python_class == depth && self.hidden.contains(&n.byte);
        }
        if self.exception_alias && n.byte >= self.suite_end {
            return true;
        }
        if let Some(class) = self.class {
            return n.python_class != class.depth || self.hidden.contains(&n.byte);
        }
        // A closure can run after a later enclosing assignment. A
        // comprehension's own gap still applies.
        self.hidden.contains(&n.byte)
            && !(self.closure && self.hidden.start == 0 && n.body_start > self.scope.start)
    }

    fn visible_at(&self, n: &Occurrence) -> bool {
        !self.js_member && self.scope.contains(&n.byte) && !self.hidden_at(n)
    }
}

/// How far a Rust item or `use` can be named from: inside its own module, in
/// the parent (`pub(super)`), in its crate (`pub(…)`), or anywhere (`pub`).
#[derive(Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
enum Reach {
    #[default]
    Module,
    Parent,
    Crate,
    Public,
}

impl Reach {
    /// A Rust item's or `use`'s, from its visibility.
    fn of(item: crate::tree_sitter::Node<'_>, source: &str) -> Self {
        let mut cursor = item.walk();
        let visibility = item
            .children(&mut cursor)
            .find(|c| c.kind() == "visibility_modifier");
        match visibility.map(|v| &source[v.byte_range()]) {
            Some("pub") => Reach::Public,
            Some("pub(super)") => Reach::Parent,
            Some(v) if !v.contains("self") => Reach::Crate,
            _ => Reach::Module,
        }
    }
}

struct Import {
    module: String,
    name: String,
    alias: String,
    line: u32,
    byte: u32,
    statement: String,
    global: bool,
    commonjs: bool,
    conditional: bool,
    local: bool,
    // A PHP `use function`, which binds a called name and no other.
    function: bool,
    // A Go import with no name, which binds the name its package declares.
    implicit: bool,
    // Beyond a conditional class import's suite, lookup might still reach
    // an outer binding.
    class: Option<ClassBinding>,
    scope: std::ops::Range<u32>,
    // The module path a Python import names, as bytes in the file.
    path: std::ops::Range<u32>,
    // The name a Python `from` import takes from the module, or the name a
    // Rust `use` binds.
    imported: std::ops::Range<u32>,
    reach: Reach,
}

impl Import {
    fn visible_at(&self, n: &Occurrence) -> bool {
        self.scope.contains(&n.byte)
            && self
                .class
                .is_none_or(|class| n.python_class == class.depth && self.byte <= n.byte)
    }

    /// Whether the statement, as far as its text is kept, holds `n`.
    fn statement_has(&self, n: &Occurrence) -> bool {
        (self.byte..self.byte + self.statement.len() as u32).contains(&n.byte)
    }
}

/// A top-level JavaScript or TypeScript export that no export keyword on a
/// declaration states: an export list, a default export or a re-export.
struct JsExport {
    /// The name other modules import: `default`, or `*` for `export * from`.
    name: Box<str>,
    /// The local name, or the name in `module`. `*` is the whole module, and
    /// an empty name is an anonymous default.
    local: Box<str>,
    /// The module a re-export reads from.
    module: Option<Box<str>>,
    /// The name of `export default function make`, which is not a named
    /// export, although it has an export keyword.
    declaration: Option<u32>,
}

// Only class declarations supply an identity for a jump (the byte of
// the declared name). Class expressions can still supply instance fields.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct JsThis {
    class: Option<u32>,
    is_static: bool,
}

enum CommonJs {
    Local(Box<str>),
    Property(u32),
    Anonymous,
    Forward(Box<str>),
}

/// The estimated bytes of one parsed file in a total, until the last index
/// that holds the file is gone.
struct Counted {
    bytes: usize,
    total: Arc<AtomicUsize>,
}

impl Drop for Counted {
    fn drop(&mut self) {
        self.total.fetch_sub(self.bytes, Ordering::Relaxed);
    }
}

pub struct Symbols {
    counted: OnceLock<Counted>,
    grammar: Grammar,
    parse_error: bool,
    // With replacement characters, the text may read differently from the
    // original: a character beyond ASCII is code or part of a path.
    misread: bool,
    /// The file is not UTF-8. An index needs its bytes too, for what they hide.
    pub replaced: bool,
    package: String,
    csharp: csharp::Facts,
    names: Vec<Occurrence>,
    definitions: HashMap<Name, Vec<Definition>>,
    containers: Vec<(std::ops::Range<u32>, Name)>,
    cpp: CppScopes,
    imports: Vec<Import>,
    // The namespaces a module-level Rust macro or attribute can add items
    // in, as bits, with 8 for a macro call.
    rust_open: u8,
    // The bodies of Rust inline modules.
    rust_inline: Vec<std::ops::Range<u32>>,
    // Rust names before `::`, which name a module or type, by position.
    rust_paths: Vec<u32>,
    // Rust names whose namespace is not known: in a macro's tokens or a
    // pattern, where a name is often not a path at all.
    rust_vague: Vec<u32>,
    // Rust attribute names and derive arguments: paths to a macro, which
    // can be a function or share a name with items in other namespaces.
    rust_attributes: Vec<u32>,
    js_exports: Vec<JsExport>,
    js_ambient: Vec<(Name, u32)>,
    // A limit dropped part of the module's exports when it was read.
    js_exports_cut: bool,
    commonjs: HashMap<Box<str>, CommonJs>,
    unsafe_loader: bool,
    member_writes: Vec<(Name, u32)>,
    // Python imports under `global` or `nonlocal`, which bind the outer name.
    declared_imports: Vec<Import>,
    // Python `from M import *`, which binds the names M exports.
    python_stars: Vec<Import>,
    python_all: Option<Box<python::All>>,
    // Names a module-level `del` statement removes.
    python_deleted: Vec<Box<str>>,
    // Python parameter defaults of a function with type parameters, and the
    // function's start: they are evaluated outside its type parameters.
    python_defaults: Vec<(std::ops::Range<u32>, u32)>,
    uncertain_bindings: bool,
    // Every Rust `use` statement, in order, including those not read, and
    // the inline module it is in.
    rust_uses: Vec<(std::ops::Range<u32>, std::ops::Range<u32>)>,
    // The words of each nested `use` group, which is not read, and its scope.
    rust_unread: Vec<(std::ops::Range<u32>, Box<str>)>,
    rust_module_paths: bool,
    // An import-only file can contribute bindings to a caller, even when
    // it has no calls or includes of its own.
    rust_exports: RustScope,
    uncertain_names: HashSet<Name>,
    rust_methods: Option<Box<RustMethods>>,
    // Binding position and property name, independent of statement order.
    written_members: HashSet<(u32, Name)>,
    js_this: HashMap<u32, JsThis>,
    js_derived: HashSet<u32>,
    // Java classes, including anonymous ones, with the supertypes they name
    // (`Outer.Inner` without type arguments): an inherited member can hide
    // a static import there.
    // And where each one's body starts.
    java_derived: Vec<(std::ops::Range<u32>, u32, Vec<Name>)>,
    // Where a Java `case` label is a name, which can be an enum constant.
    java_cases: Vec<u32>,
    java_excluded: Vec<std::ops::Range<u32>>,
    js_dynamic_methods: HashSet<JsThis>,
    js_writes: HashSet<(JsThis, Option<Name>)>,
    class_deletions: HashMap<Name, Vec<python::ClassDeletion>>,
    // Each PHP `define('NAME', …)` name and where it is known to have run
    // (see `extract::php_define_reach`).
    php_defines: HashMap<u32, std::ops::Range<u32>>,
    // The start of a PHP closure's scope and each name its `use ($x)` copies.
    php_captures: HashSet<(u32, Name)>,
    // The names that `use const` takes from a namespace.
    php_const_imports: HashSet<Name>,
}

// What a C++ file that parsed cleanly says about the classes and namespaces
// a name can belong to.
#[derive(Default)]
struct CppScopes {
    directives: HashSet<Name>,
    directive_bytes: HashSet<u32>,
    // The qualifiers of each out-of-line function body, outermost first.
    bodies: Vec<(std::ops::Range<u32>, Name)>,
    // Each with the index of the namespace around it.
    namespaces: Vec<(std::ops::Range<u32>, Name, Option<usize>)>,
    // Each class or namespace name with its range and whether it is a
    // namespace, or None when the file has more than one by that name.
    scopes: HashMap<Name, Option<(std::ops::Range<u32>, bool)>>,
    friends: Vec<std::ops::Range<u32>>,
    // The names of calls with arguments.
    calls: HashSet<u32>,
    // Each `using` from its start to the end of the scope around it: the
    // namespace a directive names, or the last part of a declared name.
    usings: Vec<(std::ops::Range<u32>, Name, bool)>,
    // Qualified names whose qualifier is not one plain name, as in
    // `a::b::f` or `::f`.
    nested: HashSet<u32>,
    // The qualifier of each inner name of a qualified name, `a` for `b` in
    // `a::b::f`.
    inner: HashMap<u32, Name>,
    // `#include <path>`, in C too. Quoted ones are imports.
    angled: Vec<Box<str>>,
    // In a file with a parse error, the names in the items the parser
    // misread, with the namespace around them.
    misread: HashSet<(Name, Name)>,
    // The names of forward and friend class declarations, such as
    // `struct S;`, and whether each declares its name in the namespace
    // around it rather than in a class.
    forward: HashMap<u32, bool>,
    // Each branch of a conditional, with the conditional's number and the
    // branch's.
    branches: Vec<(std::ops::Range<u32>, u32, u32)>,
}

impl Symbols {
    fn directive(&self, d: &Definition) -> bool {
        self.cpp
            .directive_bytes
            .contains(&self.names[d.pos as usize].byte)
    }
    pub fn len(&self) -> usize {
        self.names.len()
    }
    /// Every path of a module or a file that the source names in a string.
    fn paths(&self) -> impl Iterator<Item = &str> {
        let forwards = self.commonjs.values().filter_map(|c| match c {
            CommonJs::Forward(module) => Some(&**module),
            _ => None,
        });
        let includes = (self.rust_methods.iter()).flat_map(|m| m.includes.iter().map(|i| &*i.1));
        (self.imports.iter().map(|i| &*i.module))
            .chain(self.js_exports.iter().filter_map(|e| e.module.as_deref()))
            .chain(forwards)
            .chain(includes)
    }
    pub fn is_empty(&self) -> bool {
        self.names.is_empty()
    }
    pub fn grammar(&self) -> Grammar {
        self.grammar
    }
    /// Adds this file to a total, once however often it is asked.
    pub fn count_in(&self, total: &Arc<AtomicUsize>) {
        self.counted.get_or_init(|| {
            let bytes = self.estimated_bytes();
            total.fetch_add(bytes, Ordering::Relaxed);
            let total = total.clone();
            Counted { bytes, total }
        });
    }
    pub fn estimated_bytes(&self) -> usize {
        self.names.capacity() * (size_of::<Occurrence>() + 48)
            + self
                .definitions
                .values()
                .map(|v| {
                    112 + v.capacity() * size_of::<Definition>()
                        + v.iter()
                            .map(|d| {
                                d.signature.len()
                                    + d.documentation.as_deref().map_or(0, |doc| {
                                        size_of::<Documentation>()
                                            + doc.plain.len()
                                            + doc.lines.as_deref().map_or(0, str::len)
                                    })
                            })
                            .sum::<usize>()
                })
                .sum::<usize>()
            + self
                .imports
                .iter()
                .chain(&self.python_stars)
                .map(|i| 128 + i.module.len() + i.alias.len() + i.name.len() + i.statement.len())
                .sum::<usize>()
            + self
                .python_all
                .as_ref()
                .map_or(0, |all| all.estimated_bytes())
            + self
                .python_deleted
                .iter()
                .map(|d| 16 + d.len())
                .sum::<usize>()
            + self
                .js_exports
                .iter()
                .map(|e| {
                    size_of::<JsExport>()
                        + e.name.len()
                        + e.local.len()
                        + e.module.as_deref().map_or(0, str::len)
                })
                .sum::<usize>()
            + self.commonjs.capacity() * 48
            + self
                .commonjs
                .iter()
                .map(|(k, v)| {
                    k.len()
                        + match v {
                            CommonJs::Local(n) | CommonJs::Forward(n) => n.len(),
                            _ => 0,
                        }
                })
                .sum::<usize>()
            + self.member_writes.capacity() * size_of::<(Name, u32)>()
            + self.uncertain_names.capacity() * 32
            + self.rust_uses.capacity() * 16
            + self.rust_inline.capacity() * size_of::<std::ops::Range<u32>>()
            + (self.rust_paths.capacity()
                + self.rust_vague.capacity()
                + self.rust_attributes.capacity())
                * 4
            + self.rust_unread.capacity() * 48
            + self.rust_methods.as_ref().map_or(0, |m| {
                size_of::<RustMethods>()
                    + m.calls.capacity() * 20
                    + m.trait_imports.capacity() * size_of::<RustTraitImport>()
                    + m.type_imports.capacity() * size_of::<(std::ops::Range<u32>, &str)>()
                    + m.includes.capacity() * size_of::<(std::ops::Range<u32>, Box<str>)>()
                    + m.includes.iter().map(|(_, path)| path.len()).sum::<usize>()
                    + m.module_paths.capacity() * size_of::<RustModulePath>()
                    + m.module_paths
                        .iter()
                        .map(|path| match path {
                            RustModulePath::Literal { path, .. }
                            | RustModulePath::Conventional { path, .. } => path.len(),
                            RustModulePath::Unknown | RustModulePath::Truncated => 0,
                        })
                        .sum::<usize>()
                    + m.uncertain.capacity() * 32
            })
            + self.written_members.capacity() * 32
            + self.js_this.capacity() * 16
            + self.js_derived.capacity() * 8
            + self
                .java_derived
                .iter()
                .map(|(_, _, s)| 36 + s.capacity() * 16)
                .sum::<usize>()
            + self.java_cases.capacity() * 4
            + (self.php_defines.capacity() + self.php_captures.capacity()) * 32
            + self.php_const_imports.capacity() * 24
            + self.java_excluded.capacity() * 8
            + self.js_dynamic_methods.capacity() * 16
            + self.js_writes.capacity() * 32
            + self.csharp.estimated_bytes()
            + self
                .class_deletions
                .values()
                .map(|v| 112 + v.capacity() * size_of::<python::ClassDeletion>())
                .sum::<usize>()
            + 512
            + (self.containers.capacity() + self.cpp.bodies.capacity()) * 64
            + (self.cpp.namespaces.capacity() + self.cpp.scopes.capacity()) * 64
            + self.cpp.friends.capacity() * 8
            + self.cpp.directives.capacity() * 24
            + (self.cpp.calls.capacity() + self.cpp.directive_bytes.capacity()) * 8
            + self.cpp.usings.capacity() * 48
            + self.cpp.angled.iter().map(|p| 16 + p.len()).sum::<usize>()
            + self.cpp.misread.capacity() * 40
            + self.cpp.inner.capacity() * 24
            + (self.cpp.nested.capacity() + self.cpp.forward.capacity()) * 8
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Badge {
    Scoped,
    Resolved,
    BestMatches,
    Syntactic,
    Scip,
    ScipUses,
    /// The import of a package that is outside the repository.
    External,
}

#[derive(Clone, Debug, Serialize)]
pub struct Location<'a> {
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub skipped: bool,
    pub path: &'a str,
    #[serde(flatten)]
    pub span: Span,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kind: Option<Kind>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub signature: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub excerpt: Option<Box<str>>,
    #[serde(skip)]
    pub documentation: Option<&'a str>,
    #[serde(skip)]
    pub documentation_lines: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub container: Option<&'a str>,
    pub changed: bool,
}

#[derive(Debug, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Answer<'a> {
    Jump {
        badge: Badge,
        target: Location<'a>,
    },
    Matches {
        badge: Badge,
        targets: Vec<Location<'a>>,
        truncated: bool,
    },
    Outside {
        path: Option<&'a str>,
        line: Option<u32>,
        statement: &'a str,
        #[serde(skip_serializing_if = "Option::is_none")]
        reference: Option<&'static str>,
    },
    External {
        origin: &'a str,
        signature: Option<&'a str>,
        #[serde(skip)]
        documentation: Option<&'a str>,
    },
    // Index into the candidate lists shipped alongside this page of links.
    Candidates {
        id: usize,
    },
    // A caller asking just for name spans can defer candidate ranking.
    NameOnly,
    None,
}

#[derive(Hash, PartialEq, Eq)]
struct RankKey<'a> {
    path: &'a str,
    name: &'a str,
    role: Role,
    /// A Go declaration, whose list can hold fields that no bare use names.
    declares: bool,
    receiver: Option<&'a str>,
    qualified: bool,
    /// The type arguments of a C# use, and the namespace it is in.
    csharp: Option<(u32, &'a str)>,
    scope: Option<u32>,
}

// Each with whether an unread file may change it.
type JavaMembers<'a> =
    HashMap<(&'a str, u32, &'a str), (Option<Vec<(&'a File, &'a Definition)>>, bool)>;

/// Lookups that many names of a file share, reused only within a single
/// response from the same index. The index cannot change meanwhile.
#[derive(Default)]
struct Kept<'a> {
    go_bound: resolve::GoBound<'a>,
    python_named: resolve::PythonNamed<'a>,
    java_members: JavaMembers<'a>,
    rust_exports: resolve::RustExports<'a>,
}

/// Reuse a ranking only within a single response from the same index.
#[derive(Default)]
pub struct Candidates<'a> {
    kept: Kept<'a>,
    ranked: HashMap<RankKey<'a>, resolve::Ranked<'a>>,
    go_fields: HashMap<(&'a str, &'a str), usize>,
    answers: Vec<Answer<'a>>,
    ordered: HashMap<(usize, Vec<bool>), usize>,
}
impl<'a> Candidates<'a> {
    pub fn answers(&self) -> &[Answer<'a>] {
        &self.answers
    }
    /// The list with these targets first. Other names can share the list as
    /// it is, so another order is a list of its own.
    pub fn with_first(&mut self, id: usize, first: impl Fn(&Location<'a>) -> bool) -> usize {
        let Answer::Matches {
            badge,
            targets,
            truncated,
        } = &self.answers[id]
        else {
            return id;
        };
        let (badge, truncated) = (*badge, *truncated);
        let chosen: Vec<_> = targets.iter().map(first).collect();
        if chosen.is_sorted_by(|a, b| a >= b) {
            return id;
        }
        let new = self.answers.len();
        // Asking again could be slow, so sort by what is known.
        let mut order: Vec<_> = (0..targets.len()).collect();
        order.sort_by_key(|&i| !chosen[i]);
        let id = *self.ordered.entry((id, chosen)).or_insert(new);
        if id == new {
            let targets = order.into_iter().map(|i| targets[i].clone()).collect();
            self.answers.push(Answer::Matches {
                badge,
                targets,
                truncated,
            });
        }
        id
    }
}

enum Expansion<'a, 'b> {
    Names,
    Full,
    Page(&'b mut Candidates<'a>),
}

impl<'a> Expansion<'a, '_> {
    fn kept(&mut self) -> Option<&mut Kept<'a>> {
        match self {
            Expansion::Page(page) => Some(&mut page.kept),
            _ => None,
        }
    }
}

#[derive(Debug, Serialize)]
pub struct Link<'a> {
    #[serde(flatten)]
    pub span: Span,
    pub answer: Answer<'a>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub doc: Option<usize>,
    /// A file the index could not read may change this definition.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub incomplete: bool,
}

/// A source name whose parser lookup can be skipped when another index
/// covers its span. It borrows the file and its lexical context.
#[derive(Clone, Copy)]
pub struct Identifier<'a> {
    index: &'a Index,
    file: &'a File,
    occurrence: &'a Occurrence,
}
impl<'a> Identifier<'a> {
    pub fn span(self) -> Span {
        self.occurrence.span
    }

    pub fn preload(self, choices: &mut Candidates<'a>) -> Link<'a> {
        self.link(Expansion::Page(choices))
    }

    pub fn basic(self) -> Link<'a> {
        self.link(Expansion::Names)
    }

    fn link(self, expansion: Expansion<'a, '_>) -> Link<'a> {
        let (answer, unsure) =
            unread::noting(|| self.index.resolve(self.file, self.occurrence, expansion));
        Link {
            span: self.span(),
            answer,
            doc: None,
            incomplete: unsure || self.index.unsure_spelled(self.file, &self.occurrence.name),
        }
    }
}

struct File {
    cppm: bool,
    path: String,
    symbols: Arc<Symbols>,
    changed: bool,
    rust: RustScope,
    rust_blocks: Vec<(u32, RustScope)>,
    scopes: resolve::Scopes,
    // The C and C++ files this one includes, directly or not, as far as
    // the include paths resolve in the snapshot.
    included: std::sync::OnceLock<(HashSet<usize>, bool)>,
}

// These bindings depend on the file's place in a snapshot. A literal
// include! uses the caller's scope, even across package directories.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
struct RustScope {
    modules: bool,
    no_std: bool,
    prelude_overridden: bool,
    // A glob import, also of a file that includes this one.
    glob: bool,
    slice_shadowed: bool,
    owned_shadowed: bool,
    extension: bool,
    roots: [Option<RustOverride>; RUST_LIBRARIES.len()],
    // An included sibling can redirect a standard import.
    imports: [bool; RUST_LIBRARIES.len()],
}

fn rust_ancestors(path: &str) -> impl Iterator<Item = &str> {
    std::iter::once("").chain(path.match_indices('/').map(|(i, _)| &path[..i]))
}

#[derive(Default)]
pub struct Index {
    files: Vec<File>,
    paths: HashMap<String, usize>,
    // Non-source files can win Node's search before an indexed module.
    require_blockers: HashSet<String>,
    // A single write can be the export itself. Two writes always conflict.
    member_writes: HashMap<Name, Option<(usize, u32)>>,
    definitions: HashMap<Grammar, HashMap<Name, Vec<usize>>>,
    // Go, Java and PHP files by their package name.
    package_files: HashMap<Grammar, HashMap<String, Vec<usize>>>,
    go_module: Option<String>,
    // Every go.mod by directory, None when it declares no module.
    go_mods: HashMap<String, Option<gomod::Module>>,
    // Every go.work by directory.
    go_works: HashMap<String, gomod::Module>,
    // Every vendor/modules.txt by the directory that `vendor/` is in.
    go_vendors: HashMap<String, gomod::Vendor>,
    // Where each import of a Go file leads, by the file's directory and the
    // import path, and whether an unread manifest can change it. Built once,
    // after every file of the snapshot is in.
    go_found: HashMap<String, HashMap<String, (gomod::Found, bool)>>,
    // The indexed Go files of each directory, in the order they came in. A
    // directory whose files were all skipped has none.
    go_directories: BTreeMap<String, Vec<usize>>,
    // The package names declared in each directory, outside `_test.go` files.
    // Then each name that differs from its directory's last segment, or is
    // declared at the root, with those directories, and each last segment
    // that is not its directory's package name.
    go_packages: HashMap<String, Vec<String>>,
    go_renamed: HashMap<String, Vec<String>>,
    go_moved: HashSet<String>,
    php_namespaces: HashSet<String>,
    // The Java packages that files declare, each also as the path its line
    // spells, and the packages of Kotlin, Groovy and Scala files. A file of
    // those that went unread or whose package could not be read can declare
    // any package.
    packages: HashSet<String>,
    jvm_unread: bool,
    references: HashMap<Name, Vec<(u32, u32)>>,
    // Global usings by the namespace they are written in.
    globals: HashMap<String, Vec<(usize, usize)>>,
    cs_namespaces: HashSet<String>,
    cs_derived: HashSet<csharp::Scope>,
    // C# lookup results, kept until the next insert.
    cs_cache: Mutex<resolve::CsCache>,
    // C# declarations by name and a hash of their namespace and owner: the
    // file and the place in its list for that name, in candidate order.
    cs_declared: HashMap<Name, HashMap<u64, Vec<(u32, u32)>>>,
    // An own property installed by a base constructor can hide a derived
    // prototype method. None stands for a computed or otherwise unknown key.
    js_instance_properties: HashSet<Option<Name>>,
    local_statistics: bool,
    rust_library_overrides: HashMap<&'static str, HashMap<String, RustOverride>>,
    rust_module_paths: bool,
    rust_unseen_root: bool,
    rust_packages: HashSet<String>,
    // What Python modules bind through imports, filled in by lookups.
    python_exports: std::sync::Mutex<resolve::PythonExports>,
    cargo_manifests: HashMap<String, cargo::Manifest>,
    rust_crates: HashMap<String, cargo::Package>,
    unread: HashMap<Grammar, unread::Unread>,
    unread_paths: HashSet<Box<str>>,
    // Source files without names here, each with the limit that skipped it.
    left_out: HashMap<Box<str>, &'static str>,
    /// The build reached the size limit.
    pub stopped: bool,
    // The files by name, for an include path no directory above resolves.
    by_file_name: std::sync::OnceLock<HashMap<String, Vec<usize>>>,
    // The names of the TypeScript enums that have members.
    ts_enums: HashSet<Name>,
    // Direct exports of TypeScript ambient modules by package name.
    js_ambient: HashMap<Name, resolve::ExportMap>,
    // What each JavaScript or TypeScript module exports, built on first use.
    js_exports: std::sync::Mutex<HashMap<usize, Arc<resolve::ExportMap>>>,
    // A forwarding module shares the final module's entries. Each with
    // whether an unread file may change it.
    forwarded: std::sync::Mutex<HashMap<usize, (Option<usize>, bool)>>,
    /// The whole side may be missing files, such as when the build stopped.
    pub incomplete: bool,
}

impl Index {
    pub fn add_require_blocker(&mut self, path: &str) {
        self.js_exports.get_mut().unwrap().clear();
        self.forwarded.get_mut().unwrap().clear();
        self.require_blockers.insert(path.to_owned());
    }

    /// A module path from the root go.mod in the same snapshot.
    pub fn set_go_module(&mut self, module: &str) {
        if !module.is_empty() && module.len() <= 512 {
            self.go_module = Some(module.to_owned());
        }
    }
    /// A Cargo target or dependency can replace a library in the extern prelude.
    /// Keep this evidence on one snapshot, independently of the shared blobs.
    pub fn add_rust_dependencies(&mut self, path: &str, declares: impl Fn(&str) -> bool) {
        for root in RUST_LIBRARIES.into_iter().filter(|root| declares(root)) {
            self.rust_library_overrides
                .entry(root)
                .or_default()
                .insert(resolve::directory(path).to_owned(), RustOverride::Cargo);
        }
    }

    /// A `go.mod`, `go.work` or `vendor/modules.txt` in the snapshot. One that
    /// was not read goes to `add_unread`.
    pub fn add_go_manifest(&mut self, manifest: GoManifest) {
        let GoManifest { dir, says } = manifest;
        match says {
            gomod::Says::Work(work) => drop(self.go_works.insert(dir, work)),
            gomod::Says::Vendor(vendor) => drop(self.go_vendors.insert(dir, vendor)),
            gomod::Says::Mod(module) => {
                let named = Some(module).filter(|m| !m.path.is_empty());
                self.go_mods.insert(dir, named);
            }
        }
    }

    /// Resolve each Go file's imports once every `go.mod` and Go file is in.
    pub fn finish_go_modules(&mut self) {
        let mut found: HashMap<String, HashMap<_, _>> = HashMap::new();
        for f in (self.files.iter()).filter(|f| f.symbols.grammar == Grammar::Go) {
            let dir = resolve::directory(&f.path);
            for i in &f.symbols.imports {
                if !found.get(dir).is_some_and(|m| m.contains_key(&i.module)) {
                    let at = unread::noting(|| self.go_find(dir, &i.module));
                    found
                        .entry(dir.to_owned())
                        .or_default()
                        .insert(i.module.clone(), at);
                }
            }
        }
        self.go_found = found;
    }

    /// A `Cargo.toml` in the snapshot, with its text when it was read.
    pub fn add_rust_package(&mut self, manifest: &str, text: Option<&[u8]>) {
        let dir = resolve::directory(manifest).to_owned();
        if let Some(read) = text
            .and_then(|t| std::str::from_utf8(t).ok())
            .and_then(|t| cargo::read(manifest, t))
        {
            self.cargo_manifests.insert(dir.clone(), read);
        }
        self.rust_packages.insert(dir);
    }

    /// The root file of the library that `name`, the first segment of a
    /// path, names from `path`: a dependency of the file's package, or the
    /// package's own library.
    fn rust_crate(&self, path: &str, name: &str) -> Option<&str> {
        let package = self.rust_crates.get(self.rust_package(path)?)?;
        let library = match package.crates.get(name) {
            Some(dir) => self.rust_crates.get(dir.as_deref()?)?.library.as_ref(),
            None => package.library.as_ref().filter(|(own, _)| own == name),
        };
        library.map(|(_, root)| root.as_str())
    }

    /// The directory of the package a file belongs to.
    fn rust_package<'a>(&self, path: &'a str) -> Option<&'a str> {
        std::iter::successors(Some(resolve::directory(path)), |d| {
            (!d.is_empty()).then(|| resolve::directory(d))
        })
        .find(|d| self.rust_packages.contains(*d))
    }

    /// Records the packages that a Kotlin, Groovy or Scala source declares.
    /// None when the file went unread. Its other names are never indexed, so
    /// nothing else depends on it.
    pub fn add_jvm_packages(&mut self, packages: Option<Vec<String>>) {
        match packages {
            Some(packages) => self.packages.extend(packages),
            None => self.jvm_unread = true,
        }
    }

    /// An unseen crate root can redirect imports or specify no_std. It
    /// doesn't by itself supply a replacement standard library.
    pub fn mark_unseen_rust_root(&mut self) {
        self.rust_unseen_root = true;
    }

    /// Apply saved edition evidence after all batches have arrived. Without
    /// it a crate root may use 2015 paths, even in a file with no method calls.
    pub fn finish_rust_imports(
        &mut self,
        linked_paths: bool,
        modern: impl Fn(&str) -> bool,
        mut includes: RustIncludes<'_>,
    ) {
        // A directory link can move a module or a crate root across package
        // boundaries. Its saved directory no longer proves the edition or
        // rules out an override in a different part of this snapshot.
        self.rust_module_paths |= linked_paths;
        self.rust_crates = cargo::resolve(&std::mem::take(&mut self.cargo_manifests));
        includes.share_items(self);
        self.finish_rust_preludes();
        if !linked_paths {
            self.rust_library_overrides.retain(|_, dirs| {
                dirs.retain(|dir, kind| *kind != RustOverride::Rust2015 || !modern(dir));
                !dirs.is_empty()
            });
        }
        includes.finish(self);
    }

    // Compute this once per file, after seeing both the manifests and
    // possible crate roots. The same blob may use a different prelude
    // at another path or on the other side of a comparison.
    fn finish_rust_preludes(&mut self) {
        let cargo = |root: &str| {
            self.rust_library_overrides
                .get(root)
                .into_iter()
                .flatten()
                .filter_map(|(dir, kind)| (*kind == RustOverride::Cargo).then_some(dir.as_str()))
                .collect::<HashSet<_>>()
        };
        let std = cargo("std");
        let core = cargo("core");
        if std.is_empty() && core.is_empty() {
            return;
        }
        let mut no_std = HashSet::new();
        if !core.is_empty() {
            for (path, &id) in &self.paths {
                let file = &self.files[id];
                if file.symbols.rust_exports.no_std
                    && (file.symbols.rust_exports.modules || file.rust.modules)
                {
                    no_std.insert(resolve::directory(path));
                }
            }
        }
        for file in &mut self.files {
            if file.symbols.grammar != Grammar::Rust {
                continue;
            }
            let visible = |dirs: &HashSet<&str>| {
                !dirs.is_empty()
                    && (self.rust_module_paths
                        || rust_ancestors(&file.path).any(|dir| dirs.contains(dir)))
            };
            file.rust.prelude_overridden |= visible(&std)
                || visible(&core)
                    && (file.symbols.rust_exports.no_std
                        || self.rust_unseen_root
                        || visible(&no_std));
        }
    }

    fn rust_library_overridden(&self, path: &str, root: &str) -> bool {
        self.rust_unseen_root
            || self.rust_library_overrides.get(root).is_some_and(|dirs| {
                self.rust_module_paths || rust_ancestors(path).any(|dir| dirs.contains_key(dir))
            })
    }

    fn rust_root(&mut self, path: &str, scope: RustScope) {
        if scope.modules {
            for (root, binding) in RUST_LIBRARIES.into_iter().zip(scope.roots) {
                if let Some(binding) = binding {
                    let entries = self.rust_library_overrides.entry(root).or_default();
                    let entry = entries
                        .entry(resolve::directory(path).into())
                        .or_insert(binding);
                    *entry = (*entry).max(binding);
                }
            }
        }
    }

    /// The package that the Go file at `path` declares.
    fn add_go_package(&mut self, path: &str, name: &str) {
        if path.ends_with("_test.go") || matches!(name, "" | "?") {
            return;
        }
        let dir = resolve::directory(path);
        let names = self.go_packages.entry(dir.into()).or_default();
        if !names.iter().any(|n| n == name) {
            names.push(name.to_owned());
            let last = (!dir.is_empty()).then(|| dir.rsplit('/').next().unwrap_or(dir));
            if last != Some(name) {
                let keys = self.go_renamed.entry(name.to_owned()).or_default();
                keys.push(dir.to_owned());
                self.go_moved.extend(last.map(str::to_owned));
            }
        }
    }

    /// Supply one entry per regular, parsed file in a single immutable tree.
    pub fn insert(&mut self, path: String, symbols: Arc<Symbols>, changed: bool) {
        *self
            .python_exports
            .get_mut()
            .unwrap_or_else(|e| e.into_inner()) = Default::default();
        self.js_exports.get_mut().unwrap().clear();
        self.forwarded.get_mut().unwrap().clear();
        // A package can re-export or construct attributes dynamically.
        // Absence of a matching definition does not prove it is the stdlib.
        self.local_statistics |= symbols.grammar.navigable() && unread::names_statistics(&path);
        if symbols.grammar == Grammar::Go {
            let files = self.go_directories.entry(resolve::directory(&path).into());
            files.or_default().push(self.files.len());
            self.add_go_package(&path, &symbols.package);
        }
        if symbols.grammar == Grammar::Php {
            self.php_namespaces.insert(symbols.package.clone());
        }
        if symbols.grammar == Grammar::Java {
            self.packages.extend(jvm::path(&symbols.package, false));
        }
        self.rust_module_paths |= symbols.rust_module_paths;
        // Only a crate with out-of-line modules can supply another file's
        // prelude. A #[path] in any descendant can change its directory.
        self.rust_root(&path, symbols.rust_exports);
        *self
            .cs_cache
            .get_mut()
            .unwrap_or_else(PoisonError::into_inner) = Default::default();
        // A.B.C also declares A and A.B, even if neither contains a type.
        for mut ns in symbols.csharp.namespaces() {
            while !ns.is_empty() && !self.cs_namespaces.contains(ns) {
                self.cs_namespaces.insert(ns.to_owned());
                ns = ns.rsplit_once('.').map_or("", |(parent, _)| parent);
            }
        }
        // A base list on any part applies to all parts of a partial type.
        self.cs_derived.extend(symbols.csharp.derived().cloned());
        for (receiver, key) in &symbols.js_writes {
            if !receiver.is_static {
                self.js_instance_properties.insert(key.clone());
            }
        }
        let id = self.files.len();
        for (name, byte) in &symbols.member_writes {
            self.member_writes
                .entry(name.clone())
                .and_modify(|v| *v = None)
                .or_insert(Some((id, *byte)));
        }
        assert!(self.paths.insert(path.clone(), id).is_none());
        for (module, pos) in &symbols.js_ambient {
            self.js_ambient
                .entry(module.clone())
                .or_default()
                .add_ambient(&symbols.names[*pos as usize].name, id, *pos);
        }
        if matches!(symbols.grammar, Grammar::Go | Grammar::Java | Grammar::Php) {
            let packages = self.package_files.entry(symbols.grammar).or_default();
            packages
                .entry(symbols.package.clone())
                .or_default()
                .push(id);
        }
        // Identical blobs can be indexed under both .cpp and .cppm paths.
        let cppm = path
            .rsplit_once('.')
            .is_some_and(|(_, ext)| ext.eq_ignore_ascii_case("cppm"));
        for (name, defs) in &symbols.definitions {
            if symbols.grammar == Grammar::CSharp {
                for (j, d) in defs.iter().enumerate().filter(|(_, d)| !d.local) {
                    let scope = symbols.csharp.scope(symbols.names[d.pos as usize].byte);
                    let scopes = self.cs_declared.entry(name.clone()).or_default();
                    let place = (id as u32, j as u32);
                    scopes.entry(Self::cs_key(scope)).or_default().push(place);
                }
            }
            for d in defs.iter().filter(|d| resolve::ts_enum_member(d)) {
                self.ts_enums.extend(d.owner.clone());
            }
            if !symbols.js_this.is_empty()
                && defs.iter().any(|d| {
                    d.kind == Kind::Field
                        && symbols
                            .js_this
                            .get(&symbols.names[d.pos as usize].byte)
                            .is_some_and(|receiver| !receiver.is_static)
                })
            {
                self.js_instance_properties.insert(Some(name.clone()));
            }
            if defs
                .iter()
                .any(|d| !(d.local || cppm && symbols.directive(d)))
            {
                self.definitions
                    .entry(resolve::family(symbols.grammar))
                    .or_default()
                    .entry(name.clone())
                    .or_default()
                    .push(id);
            }
        }
        for (i, n) in symbols.names.iter().enumerate().filter(|(_, n)| {
            n.kind != OccurrenceKind::Definition
                && !(cppm && symbols.cpp.directive_bytes.contains(&n.byte))
        }) {
            self.references
                .entry(n.name.clone())
                .or_default()
                .push((id as u32, i as u32));
        }
        for (i, import) in symbols.imports.iter().enumerate() {
            if import.global {
                let namespace = &symbols.csharp.scope(import.byte).namespace;
                self.globals
                    .entry(namespace.clone())
                    .or_default()
                    .push((id, i));
            }
        }
        let scopes = resolve::Scopes::new(&symbols);
        self.files.push(File {
            cppm,
            path,
            symbols,
            changed,
            rust: RustScope::default(),
            rust_blocks: Vec::new(),
            scopes,
            included: Default::default(),
        });
    }
    fn cs_key(scope: &csharp::Scope) -> u64 {
        use std::hash::{BuildHasher, BuildHasherDefault, DefaultHasher};
        let hasher = BuildHasherDefault::<DefaultHasher>::default();
        hasher.hash_one((&scope.namespace, &scope.owner))
    }
    pub fn symbols(&self, path: &str) -> Option<&Symbols> {
        Some(&self.files[*self.paths.get(path)?].symbols)
    }
    /// What was parsed for each file.
    pub fn parsed(&self) -> impl Iterator<Item = (&str, &Arc<Symbols>)> {
        self.files.iter().map(|f| (f.path.as_str(), &f.symbols))
    }
    /// Why this source file has no names in the index, if it was skipped or
    /// the build stopped before it.
    pub fn left_out(&self, path: &str) -> Option<&'static str> {
        self.left_out.get(path).copied()
    }
    /// Marks the source files among `paths` that the build did not reach.
    pub fn stop<'a>(&mut self, paths: impl Iterator<Item = &'a str>, reason: &'static str) {
        self.stopped = true;
        for path in paths {
            if !self.paths.contains_key(path) {
                self.left_out.entry(path.into()).or_insert(reason);
            }
        }
    }
    pub fn file_count(&self) -> usize {
        self.files.len()
    }
    fn at(&self, path: &str, line: u32, column: u32) -> Option<(&File, &Occurrence)> {
        let file = &self.files[*self.paths.get(path)?];
        let names = &file.symbols.names;
        let n = names
            .get(names.partition_point(|n| (n.span.line, n.span.columns[1]) < (line, column)))?;
        (n.span.line == line && n.span.columns[0] <= column).then_some((file, n))
    }
    /// The source name at a point, even when its definition is ambiguous.
    pub fn name_span(&self, path: &str, line: u32, column: u32) -> Option<Span> {
        self.at(path, line, column).map(|(_, name)| name.span)
    }
    /// The declaration can have a different spelling from an import alias.
    pub fn target_name(&self, target: &Location<'_>) -> Option<&str> {
        let span = target.span;
        self.at(target.path, span.line, span.columns[0])
            .map(|(_, name)| name.name.as_ref())
    }
    /// An import alias can hide every spelling of the declaration in a
    /// file that uses it. Any unread file in the family can hold uses.
    pub fn unsure_references(&self, path: &str) -> bool {
        self.incomplete
            || self.left_out.contains_key(path)
            || self
                .paths
                .get(path)
                .is_some_and(|&id| self.unread_family(self.files[id].symbols.grammar))
    }
    /// The definition mark follows the same checks as a streamed link.
    pub fn unsure_at(&self, path: &str, line: u32, column: u32) -> bool {
        self.at(path, line, column).map_or(
            self.incomplete || self.left_out.contains_key(path),
            |(f, n)| {
                self.unsure_spelled(f, &n.name)
                    || unread::noting(|| self.resolve(f, n, Expansion::Full)).1
            },
        )
    }
    pub fn lookup(&self, path: &str, line: u32, column: u32) -> Answer<'_> {
        self.at(path, line, column)
            .map_or(Answer::None, |(file, n)| {
                self.resolve(file, n, Expansion::Full)
            })
    }
    pub fn identifiers(&self, path: &str, offset: usize) -> impl Iterator<Item = Identifier<'_>> {
        self.paths.get(path).into_iter().flat_map(move |&id| {
            let file = &self.files[id];
            file.symbols
                .names
                .iter()
                .skip(offset)
                .map(move |occurrence| Identifier {
                    index: self,
                    file,
                    occurrence,
                })
        })
    }
    /// The links of a whole file, for tests. A list stands for its place among
    /// the answers of a `Candidates`, as in a response.
    pub fn links(&self, path: &str) -> impl Iterator<Item = Link<'_>> {
        let mut lists = Candidates::default();
        self.identifiers(path, 0)
            .map(move |id| id.preload(&mut lists))
    }
}
