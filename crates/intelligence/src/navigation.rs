//! Snapshot-independent syntax facts, and a side-specific, in-memory name index.
//! A blob may appear at several paths. Never cache an import destination on the blob.
mod csharp;
mod extract;
mod imports;
mod resolve;
use crate::Grammar;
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

struct Occurrence {
    name: Name,
    span: Span,
    byte: u32,
    // Start of the Python scope evaluating this expression.
    python_scope: u32,
    role: Role,
    // Some("") for complex receivers. These must never fall through to locals.
    receiver: Option<Name>,
    definition: bool,
    qualified: bool,
}

struct Definition {
    pos: u32,
    kind: Kind,
    scope: std::ops::Range<u32>,
    // Usually the prefix before a declaration takes effect. A Python
    // comprehension also has a visible result expression before this gap.
    hidden: std::ops::Range<u32>,
    // A Python loop binds its target on entry to the body. After the
    // body an earlier binding can still apply if there were no iterations.
    loop_body_end: u32,
    owner: Option<Name>,
    hint: Option<Name>,
    signature: Name,
    local: bool,
    exported: bool,
}

impl Definition {
    fn hidden_at(&self, n: &Occurrence) -> bool {
        // A closure can read an enclosing loop target even if its body
        // appears before the loop. A comprehension's own gap still applies.
        self.hidden.contains(&n.byte)
            && !(self.loop_body_end != 0 && n.python_scope > self.scope.start)
    }

    fn visible_at(&self, n: &Occurrence) -> bool {
        self.scope.contains(&n.byte) && !self.hidden_at(n)
    }
}

struct Import {
    module: String,
    csharp_arity: u32,
    name: String,
    alias: String,
    line: u32,
    byte: u32,
    statement: String,
    global: bool,
    local: bool,
    // Beyond a conditional class import's suite, lookup might still reach
    // an outer binding.
    class_suite_end: Option<u32>,
    scope: std::ops::Range<u32>,
}

impl Import {
    fn conditional_at(&self, n: &Occurrence) -> bool {
        self.class_suite_end.is_some_and(|end| n.byte >= end)
    }

    fn visible_at(&self, n: &Occurrence) -> bool {
        self.scope.contains(&n.byte)
            && (self.class_suite_end.is_none()
                || n.python_scope == self.scope.start && self.byte <= n.byte)
    }
}

pub struct Symbols {
    grammar: Grammar,
    package: String,
    csharp: csharp::Facts,
    names: Vec<Occurrence>,
    definitions: HashMap<Name, Vec<Definition>>,
    containers: Vec<(std::ops::Range<u32>, Name)>,
    imports: Vec<Import>,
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
                        + v.iter().map(|d| d.signature.len()).sum::<usize>()
                })
                .sum::<usize>()
            + self
                .imports
                .iter()
                .map(|i| 128 + i.module.len() + i.alias.len() + i.name.len() + i.statement.len())
                .sum::<usize>()
            + self.csharp.estimated_bytes()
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
}

struct File {
    path: String,
    symbols: Arc<Symbols>,
    changed: bool,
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
    pub incomplete: bool,
}

impl Index {
    /// A module path from the root go.mod in the same snapshot.
    pub fn set_go_module(&mut self, module: &str) {
        if !module.is_empty() && module.len() <= 512 {
            self.go_module = Some(module.to_owned());
        }
    }
    /// Supply one entry per regular, parsed file in a single immutable tree.
    pub fn insert(&mut self, path: String, symbols: Arc<Symbols>, changed: bool) {
        if symbols.grammar == Grammar::Go {
            self.go_directories.insert(resolve::directory(&path).into());
        }
        let id = self.files.len();
        assert!(self.paths.insert(path.clone(), id).is_none());
        for (name, defs) in &symbols.definitions {
            if defs.iter().any(|d| !d.local) {
                self.definitions
                    .entry(resolve::family(symbols.grammar))
                    .or_default()
                    .entry(name.clone())
                    .or_default()
                    .push(id);
            }
        }
        for (i, n) in symbols
            .names
            .iter()
            .enumerate()
            .filter(|(_, n)| !n.definition)
        {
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
            symbols,
            changed,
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
    pub fn lookup(&self, path: &str, line: u32, column: u32) -> Answer<'_> {
        self.at(path, line, column)
            .map_or(Answer::None, |(file, n)| self.resolve(file, n, true))
    }
    pub fn links(&self, path: &str) -> impl Iterator<Item = Link<'_>> {
        self.links_from(path, 0)
    }
    pub fn links_from(&self, path: &str, offset: usize) -> impl Iterator<Item = Link<'_>> {
        self.paths.get(path).into_iter().flat_map(move |&id| {
            let f = &self.files[id];
            f.symbols.names.iter().skip(offset).map(move |n| Link {
                span: n.span,
                answer: self.resolve(f, n, false),
            })
        })
    }
}
