//! Snapshot-independent syntax facts, and a side-specific, in-memory name index.
//! A blob may appear at several paths. Never cache an import destination on the blob.
mod csharp;
mod extract;
mod imports;
mod includes;
mod python;
mod resolve;
use crate::Grammar;
pub use includes::{RustIncludes, RustModulePath};
use serde::Serialize;
use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

type Name = Arc<str>;

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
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
    Macro,
    Declaration,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Role {
    Read,
    Call,
    Type,
    // The left side of a Java access can denote either a value or a type.
    Qualifier,
    Label,
    Macro,
}

#[derive(Clone, Copy, Debug, Serialize)]
pub struct Span {
    pub line: u32,
    pub columns: [u32; 2],
}

// These states are exclusive. Keep them in a single byte so that adding
// reference metadata doesn't add another machine word to every occurrence.
#[derive(Clone, Copy, PartialEq, Eq)]
enum OccurrenceKind {
    Definition,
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
    // Function body starts are distinct from zero, even at the first statement.
    python_closure: u32,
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

#[derive(Clone, Copy, PartialEq, Eq)]
enum RustSelfKind {
    Value,
    Shared,
    Mutable,
    Nested,
}

// Only parser-checked Rust declarations can establish a receiver. Keep the
// ordinary (lossy) ranking hints separate from that decision.
#[derive(Clone, Copy, PartialEq, Eq)]
enum RustDecl {
    Other,
    Nominal,
    Module,
    InlineModule,
    Typed(RustSelfKind),
    Imported(RustSelfKind),
    // Keep the tag and the full argument count in two bytes. A larger
    // enum adds a word to every definition, even outside Rust.
    ValueMethod(u8),
    SharedMethod(u8),
    MutMethod(u8),
    ImportedValueMethod(u8),
    ImportedSharedMethod(u8),
    ImportedMutMethod(u8),
    TraitMethod(RustSelfKind),
    NonItemMacro,
    // A concrete owner can rule out a competitor even when the method
    // itself (e.g. a trait override) is never a target.
    Competitor,
    ImportedCompetitor,
}

impl RustDecl {
    fn receiver(self) -> Option<RustSelfKind> {
        match self {
            Self::Typed(r) | Self::Imported(r) => Some(r),
            _ => None,
        }
    }

    fn method(self) -> Option<(RustSelfKind, u8)> {
        match self {
            Self::ValueMethod(n) | Self::ImportedValueMethod(n) => Some((RustSelfKind::Value, n)),
            Self::SharedMethod(n) | Self::ImportedSharedMethod(n) => {
                Some((RustSelfKind::Shared, n))
            }
            Self::MutMethod(n) | Self::ImportedMutMethod(n) => Some((RustSelfKind::Mutable, n)),
            _ => None,
        }
    }

    fn imported(self) -> bool {
        matches!(
            self,
            Self::Imported(_)
                | Self::ImportedValueMethod(_)
                | Self::ImportedSharedMethod(_)
                | Self::ImportedMutMethod(_)
                | Self::ImportedCompetitor
        )
    }
}

struct RustCall {
    byte: u32,
    function: u32,
    arguments: u8,
    statement_macro: bool,
    opaque_import: bool,
}

struct RustDependency {
    source: String,
    renamed: bool,
}

struct RustMacro {
    byte: u32,
    scope: std::ops::Range<u32>,
    // Imports can rename the rule, so a spelling check cannot exclude it.
    name: Option<Name>,
}

// A macro rule and its arguments may live in different files. Neither
// a callback slot alone nor an ordinary argument named path or include
// is sufficient evidence of a possible source redirect.
#[derive(Default)]
struct RustForwarding {
    include: bool,
    callback: bool,
    split_include: bool,
    adjacent_slots: bool,
    path: bool,
    attribute: bool,
    path_value: bool,
    meta: bool,
}

struct RustPath {
    literal: Option<Box<str>>,
    inline: bool,
    directory: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Visibility {
    Local,
    Parent,
    Exported,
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
    inline_modules: Vec<std::ops::Range<u32>>,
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

struct Documentation {
    plain: Box<str>,
    // Only keep a second spelling when layout matters.
    lines: Option<Box<str>>,
}

struct Definition {
    rust: RustDecl,
    pos: u32,
    kind: Kind,
    scope: std::ops::Range<u32>,
    // Usually the prefix before a declaration takes effect. A Python
    // comprehension also has a visible result expression before this gap.
    hidden: std::ops::Range<u32>,
    // Python for, with and except targets shadow earlier bindings in the suite.
    suite_end: u32,
    exception_alias: bool,
    // A Java guard may exit without establishing a definite binding.
    uncertain_from: u32,
    // Only class bindings participate in class-body lookup.
    class: Option<ClassBinding>,
    owner: Option<Name>,
    hint: Option<Name>,
    signature: Name,
    documentation: Option<Box<Documentation>>,
    local: bool,
    visibility: Visibility,
    // Class and function names that shadow a JavaScript value binding.
    js_value_name: bool,
    // Members do not introduce bare names in the enclosing lexical scope.
    js_member: bool,
    rust_string: Option<RustString>,
}

impl Definition {
    fn hidden_at(&self, n: &Occurrence) -> bool {
        if self.exception_alias && n.byte >= self.suite_end {
            return true;
        }
        if let Some(class) = self.class {
            return n.python_class != class.depth || self.hidden.contains(&n.byte);
        }
        // A closure can run after a later enclosing assignment. A
        // comprehension's own gap still applies.
        self.hidden.contains(&n.byte)
            && !(self.hidden.start == 0 && n.python_closure > self.scope.start)
    }

    fn visible_at(&self, n: &Occurrence) -> bool {
        !self.js_member && self.scope.contains(&n.byte) && !self.hidden_at(n)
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
    // Beyond a conditional class import's suite, lookup might still reach
    // an outer binding.
    class: Option<ClassBinding>,
    scope: std::ops::Range<u32>,
}

impl Import {
    fn visible_at(&self, n: &Occurrence) -> bool {
        self.scope.contains(&n.byte)
            && self
                .class
                .is_none_or(|class| n.python_class == class.depth && self.byte <= n.byte)
    }
}

// Only class declarations supply an identity for a jump (the byte of
// the declared name). Class expressions can still supply instance fields.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct JsThis {
    class: Option<u32>,
    is_static: bool,
}

const RUST_SCOPE_THRESHOLD: usize = 16;

// Preorder tree over consecutive groups of declarations. A long-lived
// outer declaration need not keep every intervening group in the search.
struct RustBindingRange {
    bytes: std::ops::Range<u32>,
    first: u32,
    after: u32,
}

pub struct Symbols {
    grammar: Grammar,
    package: String,
    csharp: csharp::Facts,
    names: Vec<Occurrence>,
    rust_calls: Vec<RustCall>,
    rust_scopes: HashMap<Name, Vec<RustBindingRange>>,
    // A tagged declaration's exact path when it differs from its
    // original short hint for ranking ambiguous matches.
    rust_declared: HashMap<u32, Name>,
    rust_paths: Vec<RustPath>,
    rust_forwarding: RustForwarding,
    rust_file_macro: bool,
    rust_macro_module: bool,
    rust_macro_use: bool,
    rust_block_macros: Vec<RustMacro>,
    definitions: HashMap<Name, Vec<Definition>>,
    // Indices into each spelling's definitions. Enum variants and other
    // values can vastly outnumber the types sharing their name.
    rust_types: HashMap<Name, Vec<RustTypeEntry>>,
    rust_root_modules: HashSet<Name>,
    containers: Vec<(std::ops::Range<u32>, Name)>,
    imports: Vec<Import>,
    uncertain_bindings: bool,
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
    js_dynamic_methods: HashSet<JsThis>,
    js_writes: HashSet<(JsThis, Option<Name>)>,
    class_deletions: HashMap<Name, Vec<python::ClassDeletion>>,
}

impl Symbols {
    pub fn len(&self) -> usize {
        self.names.len()
    }
    pub fn is_empty(&self) -> bool {
        self.names.is_empty()
    }
    pub fn grammar(&self) -> Grammar {
        self.grammar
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
                .map(|i| 128 + i.module.len() + i.alias.len() + i.name.len() + i.statement.len())
                .sum::<usize>()
            + self.rust_root_modules.capacity() * (size_of::<Name>() + 1)
            + self
                .rust_root_modules
                .iter()
                .map(|n| n.len())
                .sum::<usize>()
            + self.rust_types.capacity() * (size_of::<(Name, Vec<RustTypeEntry>)>() + 1)
            + self
                .rust_types
                .values()
                .map(|v| v.capacity() * size_of::<RustTypeEntry>())
                .sum::<usize>()
            + self.rust_scopes.capacity() * (size_of::<(Name, Vec<RustBindingRange>)>() + 1)
            + self
                .rust_scopes
                .values()
                .map(|v| v.capacity() * size_of::<RustBindingRange>())
                .sum::<usize>()
            + self.rust_declared.capacity() * (size_of::<(u32, Name)>() + 1)
            + self
                .rust_declared
                .values()
                .filter(|s| s.contains("::"))
                .map(|s| s.len() + 16)
                .sum::<usize>()
            + self.rust_calls.capacity() * size_of::<RustCall>()
            + self.rust_block_macros.capacity() * size_of::<RustMacro>()
            + self.rust_paths.capacity() * size_of::<RustPath>()
            + self
                .rust_paths
                .iter()
                .map(|p| p.literal.as_deref().map_or(0, str::len))
                .sum::<usize>()
            + self.uncertain_names.capacity() * 32
            + self.rust_methods.as_ref().map_or(0, |m| {
                size_of::<RustMethods>()
                    + m.calls.capacity() * 20
                    + m.trait_imports.capacity() * size_of::<RustTraitImport>()
                    + m.type_imports.capacity() * size_of::<(std::ops::Range<u32>, &str)>()
                    + m.includes.capacity() * size_of::<(std::ops::Range<u32>, Box<str>)>()
                    + m.includes.iter().map(|(_, path)| path.len()).sum::<usize>()
                    + m.inline_modules.capacity() * size_of::<std::ops::Range<u32>>()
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
            + self.js_dynamic_methods.capacity() * 16
            + self.js_writes.capacity() * 32
            + self.csharp.estimated_bytes()
            + self
                .class_deletions
                .values()
                .map(|v| 112 + v.capacity() * size_of::<python::ClassDeletion>())
                .sum::<usize>()
            + 512
            + self.containers.capacity() * 64
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Badge {
    Scoped,
    Resolved,
    BestMatches,
    Syntactic,
}

#[derive(Debug, Serialize)]
pub struct Location<'a> {
    pub path: &'a str,
    #[serde(flatten)]
    pub span: Span,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kind: Option<Kind>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub signature: Option<&'a str>,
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
    // Defer the whole-snapshot search until asked.
    NameOnly,
    None,
}

#[derive(Debug, Serialize)]
pub struct Link<'a> {
    #[serde(flatten)]
    pub span: Span,
    pub answer: Answer<'a>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub doc: Option<usize>,
}

struct File {
    path: String,
    rust_target: bool,
    symbols: Arc<Symbols>,
    changed: bool,
    rust: RustScope,
    rust_blocks: Vec<(u32, RustScope)>,
}

// These bindings depend on the file's place in a snapshot. A literal
// include! uses the caller's scope, even across package directories.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
struct RustScope {
    modules: bool,
    no_std: bool,
    prelude_overridden: bool,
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
    definitions: HashMap<Grammar, HashMap<Name, Vec<usize>>>,
    go_module: Option<String>,
    go_directories: HashSet<String>,
    references: HashMap<Name, Vec<(u32, u32)>>,
    globals: Vec<(usize, usize)>,
    cs_namespaces: HashSet<String>,
    cs_derived: HashSet<csharp::Scope>,
    // An own property installed by a base constructor can hide a derived
    // prototype method. None stands for a computed or otherwise unknown key.
    js_instance_properties: HashSet<Option<Name>>,
    local_statistics: bool,
    // Known only after a full pass with no omitted paths.
    missing_rust_roots: Option<HashSet<String>>,
    redirected_rust_roots: HashSet<String>,
    // Packages with modern use paths and their direct path dependencies.
    rust_packages: HashMap<String, HashMap<String, RustDependency>>,
    rust_libraries: HashMap<String, String>,
    unknown_rust_path: bool,
    rust_forwarding: RustForwarding,
    hidden_rust_module: bool,
    noncanonical_rust_names: HashSet<String>,
    rust_library_overrides: HashMap<&'static str, HashMap<String, RustOverride>>,
    rust_module_paths: bool,
    rust_unseen_root: bool,
    pub incomplete: bool,
}

#[derive(Clone, Debug)]
struct RustTypeEntry {
    index: u32,
    // Furthest end among nested scopes up to and including this entry.
    until: u32,
}

impl Index {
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

    /// Include roots retained from both indexed files and extra source inputs.
    pub fn rust_redirect_bytes(&self) -> usize {
        self.redirected_rust_roots.capacity() * (size_of::<String>() + 1)
            + self
                .redirected_rust_roots
                .iter()
                .map(String::capacity)
                .sum::<usize>()
    }

    /// Extra include inputs can redirect another crate's modules without
    /// themselves being indexed as Rust files.
    pub fn record_rust_redirects(&mut self, path: &str, symbols: &Symbols) {
        self.hidden_rust_module |= symbols.rust_macro_module;
        let seen = &mut self.rust_forwarding;
        let here = &symbols.rust_forwarding;
        seen.include |= here.include;
        seen.callback |= here.callback;
        seen.split_include |= here.split_include;
        seen.adjacent_slots |= here.adjacent_slots;
        seen.path |= here.path;
        seen.attribute |= here.attribute;
        seen.path_value |= here.path_value;
        seen.meta |= here.meta;
        self.unknown_rust_path |= seen.include && seen.callback
            || seen.split_include && seen.adjacent_slots
            || seen.path && seen.attribute
            || seen.path_value && seen.meta;
        for target in &symbols.rust_paths {
            self.record_rust_redirect(path, target);
        }
    }

    /// Supply one entry per regular, parsed file in a single immutable tree.
    pub fn insert(&mut self, path: String, symbols: Arc<Symbols>, changed: bool) {
        self.record_rust_redirects(&path, &symbols);
        // A package can re-export or construct attributes dynamically.
        // Absence of a matching definition does not prove it is the stdlib.
        self.local_statistics |= path
            .split('/')
            .any(|part| matches!(part, "statistics" | "statistics.py" | "statistics.pyi"));
        if symbols.grammar == Grammar::Go {
            self.go_directories.insert(resolve::directory(&path).into());
        }
        self.rust_module_paths |= symbols.rust_module_paths;
        // Only a crate with out-of-line modules can supply another file's
        // prelude. A #[path] in any descendant can change its directory.
        self.rust_root(&path, symbols.rust_exports);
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
        assert!(self.paths.insert(path.clone(), id).is_none());
        for (name, defs) in &symbols.definitions {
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
            if defs.iter().any(|d| !d.local) {
                self.definitions
                    .entry(resolve::family(symbols.grammar))
                    .or_default()
                    .entry(name.clone())
                    .or_default()
                    .push(id);
            }
        }
        for (i, n) in symbols.names.iter().enumerate() {
            if symbols.grammar == Grammar::Rust && !n.name.is_ascii() {
                self.record_rust_spelling(&n.name);
            }
            if n.kind == OccurrenceKind::Definition {
                continue;
            }
            self.references
                .entry(n.name.clone())
                .or_default()
                .push((id as u32, i as u32));
        }
        for (i, import) in symbols.imports.iter().enumerate() {
            if import.global {
                self.globals.push((id, i));
            }
        }
        self.files.push(File {
            path,
            rust_target: false,
            symbols,
            changed,
            rust: RustScope::default(),
            rust_blocks: Vec::new(),
        });
    }
    pub fn symbols(&self, path: &str) -> Option<&Symbols> {
        Some(&self.files[*self.paths.get(path)?].symbols)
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
    pub fn lookup(&self, path: &str, line: u32, column: u32) -> Answer<'_> {
        self.at(path, line, column)
            .map_or(Answer::None, |(file, n)| self.resolve(file, n, true, None))
    }
    pub fn links(&self, path: &str) -> impl Iterator<Item = Link<'_>> {
        self.links_from(path, 0)
    }
    pub fn links_from(&self, path: &str, offset: usize) -> impl Iterator<Item = Link<'_>> {
        self.paths.get(path).into_iter().flat_map(move |&id| {
            let f = &self.files[id];
            let mut methods = Default::default();
            f.symbols.names.iter().skip(offset).map(move |n| Link {
                span: n.span,
                answer: self.resolve(f, n, false, Some(&mut methods)),
                doc: None,
            })
        })
    }
}
