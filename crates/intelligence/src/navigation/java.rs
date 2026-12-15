//! Java instance calls. The variable's declared type identifies a method
//! contract even when the object assigned to it overrides that method.
mod lang;
mod modules;

use super::*;
use crate::tree_sitter::Node;
use regex::Regex;
use std::{
    borrow::Cow,
    ops::Range,
    sync::LazyLock,
    time::{Duration, Instant},
};

/// Java types cannot be extended by partial declarations. A skipped source
/// in a different package cannot add another declaration of api.View.
#[derive(Default)]
pub struct SkippedJava {
    // A single skipped source can sometimes rule out a duplicate base.
    // None means that any type in this package is possible.
    packages: HashMap<String, Option<Box<str>>>,
    unknown: bool,
}

impl SkippedJava {
    pub fn record(&mut self, grammar: Grammar, bytes: Option<&[u8]>) {
        if self.unknown || grammar != Grammar::Java {
            return;
        }
        // Bound the extra state even for a snapshot full of unreadable files.
        if self.packages.len() < 1024
            && let Some((package, only_type)) = bytes.and_then(skipped_header)
        {
            self.packages
                .entry(package)
                .and_modify(|n| *n = None)
                .or_insert(only_type);
        } else {
            self.unknown = true;
            self.packages = HashMap::new();
        }
    }
}

fn package_header(root: Node<'_>) -> Option<Node<'_>> {
    root.named_children(&mut root.walk())
        .find(|n| !matches!(n.kind(), "line_comment" | "block_comment"))
        .filter(|n| n.kind() == "package_declaration" && !n.has_error())
}

// A bad byte later in a source file need not invalidate its package header.
// Only trust a complete declaration at the start, never the directory name.
fn skipped_header(bytes: &[u8]) -> Option<(String, Option<Box<str>>)> {
    let sample = if bytes.len() <= 16384 {
        bytes
    } else {
        &bytes[..8192]
    };
    let sample = sample.split(|&b| b == 0).next()?;
    let src = String::from_utf8_lossy(sample);
    let tree = Grammar::Java
        .parse(&src, Instant::now() + Duration::from_millis(20))
        .ok()?;
    let root = tree.root_node();
    let package = package_header(root)?;
    let ambiguous = ambiguous_character(root, &src);
    if package.end_byte() > 8192
        || ambiguous.is_some_and(|i| i < package.end_byte())
        || src[..package.end_byte()].contains("\\u")
        || src[..package.end_byte()].contains(char::REPLACEMENT_CHARACTER)
    {
        return None;
    }
    let name = package_name(package, &src)?.into_owned();
    let only_type = if bytes.len() == sample.len() && ambiguous.is_none() {
        skipped_type(root, &src)
    } else {
        None
    };
    Some((name, only_type))
}

// A bad byte in a comment or string cannot change the name of a top-level
// type. Use this only to rule out a duplicate of an already indexed base.
// Never take a declaration or method from the damaged file.
fn skipped_type(root: Node<'_>, src: &str) -> Option<Box<str>> {
    let bad = char::REPLACEMENT_CHARACTER;
    let damaged =
        root.descendant_for_byte_range(src.find(bad)?, src.rfind(bad)? + bad.len_utf8())?;
    if !matches!(
        damaged.kind(),
        "line_comment" | "block_comment" | "string_fragment"
    ) {
        return None;
    }
    single_type(root, src).map(Into::into)
}

fn single_type<'s>(root: Node<'_>, src: &'s str) -> Option<&'s str> {
    if root.has_error() || src.contains("\\u") {
        return None;
    }
    let decl = unique(root.named_children(&mut root.walk()).filter(|n| {
        !n.is_extra() && !matches!(n.kind(), "package_declaration" | "import_declaration")
    }))?;
    if !matches!(
        decl.kind(),
        "class_declaration"
            | "interface_declaration"
            | "enum_declaration"
            | "record_declaration"
            | "annotation_type_declaration"
    ) {
        return None;
    }
    let name = path_text(decl.child_by_field_name("name")?, src)?;
    name.is_ascii().then_some(name)
}

pub(super) fn package_name<'s>(package: Node<'_>, src: &'s str) -> Option<Cow<'s, str>> {
    let name = package
        .named_children(&mut package.walk())
        .find(|n| matches!(n.kind(), "identifier" | "scoped_identifier"))?;
    package_path(name, src)
}

// Dots can have whitespace and comments on either side. Keep the limit on
// the actual package name, independent of the source formatting.
pub(super) fn package_path<'s>(mut node: Node<'_>, src: &'s str) -> Option<Cow<'s, str>> {
    if node.has_error() || src[node.byte_range()].contains("\\u") {
        return None;
    }
    if let Some(path) = path_text(node, src) {
        return Some(Cow::Borrowed(path));
    }
    let mut parts = Vec::new();
    let mut len = 0;
    while node.kind() == "scoped_identifier" {
        let part = path_text(node.child_by_field_name("name")?, src)?;
        len += part.len() + 1;
        if len > 512 {
            return None;
        }
        parts.push(part);
        node = node.child_by_field_name("scope")?;
    }
    let first = path_text(node, src)?;
    if node.kind() != "identifier" || len + first.len() > 512 {
        return None;
    }
    parts.push(first);
    parts.reverse();
    Some(Cow::Owned(parts.join(".")))
}

enum UncertainSource {
    ImplicitClass,
    OnlyType(Name),
    AfterPackage,
    UnknownPackage,
}

// Java ignores format characters and certain controls in identifiers
// (Character.isIdentifierIgnorable). Search the source since the parser
// can split a name or miss a declaration altogether. A bare CR also ends
// a Java line comment, while the grammar consumes through the next LF.
fn ambiguous_character(root: Node<'_>, src: &str) -> Option<usize> {
    static CHARS: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\r|[\p{Cf}\x00-\x08\x0e-\x1b\x7f-\x9f]").unwrap());
    for m in CHARS.find_iter(src) {
        let kind = || {
            root.descendant_for_byte_range(m.start(), m.end())
                .map(|n| n.kind())
        };
        if m.as_str() == "\r" {
            if src.as_bytes().get(m.end()).is_some_and(|&b| b != b'\n')
                && kind() == Some("line_comment")
            {
                return Some(m.start());
            }
        } else if !matches!(
            kind(),
            Some(
                "line_comment"
                    | "block_comment"
                    | "character_literal"
                    | "string_fragment"
                    | "multiline_string_fragment"
            )
        ) {
            return Some(m.start());
        }
    }
    None
}

// Java translates Unicode escapes before tokenizing, even inside comments
// (JLS 3.3). The raw tree is still useful for candidates. Trust an escape
// inside a literal only when it cannot change the token boundaries.
fn untranslated_escape(root: Node<'_>, src: &str) -> Option<usize> {
    for (start, _) in src.match_indices("\\u") {
        let before = &src[..start];
        // A pair of raw backslashes isn't an escape introducer. We stop
        // below if a translation itself introduces a backslash.
        if (before.len() - before.trim_end_matches('\\').len()) % 2 == 1 {
            continue;
        }
        if !root.has_error()
            && let Some(node) = root.descendant_for_byte_range(start, start + 2)
            && matches!(node.kind(), "escape_sequence" | "character_literal")
            && let Some(hex) = src.get(start + 2..start + 6)
            && let Ok(code) = u32::from_str_radix(hex, 16)
            && let Some(ch) = char::from_u32(code)
            && !matches!(ch, '\n' | '\r' | '\'' | '"' | '\\')
        {
            continue;
        }
        return Some(start);
    }
    None
}

fn uncertain_source(root: Node<'_>, src: &str, deadline: Instant) -> Option<UncertainSource> {
    let start = untranslated_escape(root, src)
        .into_iter()
        .chain(ambiguous_character(root, src))
        .min()?;
    if package_header(root).is_none_or(|p| p.end_byte() > start) {
        return Some(UncertainSource::UnknownPackage);
    }
    // A file with CR line endings needn't hide unrelated types in its
    // package. Recheck just the top-level name within the original budget.
    // Never take positions or methods from the translated tree.
    if src.as_bytes()[start] == b'\r' {
        let normalized = src.replace('\r', "\n");
        if let Ok(tree) = Grammar::Java.parse(&normalized, deadline)
            && let Some(name) = single_type(tree.root_node(), &normalized)
            && ambiguous_character(tree.root_node(), &normalized).is_none()
        {
            return Some(UncertainSource::OnlyType(name.into()));
        }
    }
    Some(UncertainSource::AfterPackage)
}

// Entries are appended in name-byte order by the normal symbol walk. The
// body's opening brace identifies a type even inside another namesake.
#[derive(Default)]
pub(super) struct Facts {
    uncertain_source: Option<UncertainSource>,
    // Only needed when the package as written differs from its identity.
    pub(super) package_spelling: Option<Box<str>>,
    import_spellings: Vec<(u32, Box<str>)>,
    module: Option<Box<modules::Descriptor>>,
    types: Vec<Owner>,
    methods: Vec<Method>,
    bindings: Vec<Binding>,
    calls: Vec<Call>,
    // Type parameters and implicit inherited types can hide imports.
    type_shadows: Vec<(Name, Range<u32>)>,
    // Initializer locals and anonymous members can leave a single
    // apparent match outside their actual scope.
    pub(super) narrowed_names: Vec<(Name, Range<u32>)>,
    // Slots in the file's per-name definitions, sorted by name. A receiver
    // can reach an anonymous member outside its lexical scope.
    pub(super) local_members: Vec<(Name, u32)>,
    // A direct member access or a variable declaration can name the
    // receiver of an anonymous body. Neither supplies a method contract.
    anonymous: Vec<(u32, u32)>,
    references: Vec<(u32, Name)>,
    disjoint: Vec<(u32, u32)>,
    bases: Vec<Bases>,
    // Sorted by alias. The file limit is 1024 imports.
    imports: Vec<(u16, bool)>,
}

struct Owner {
    byte: u32,
    body: u32,
    public: bool,
    private: bool,
    kind: OwnerKind,
}

enum OwnerKind {
    Class { is_static: bool },
    Interface,
    Enum,
    Record(Box<[Name]>),
}

// A nested body also sees member types inherited by its enclosing class.
// The outer link skips siblings in the source-order table.
struct Bases {
    scope: Range<u32>,
    names: Box<[Option<Name>]>,
    outer: Option<usize>,
}

#[derive(Clone, Copy, PartialEq)]
enum TypeUse {
    Ordinary,
    Base,
    StaticImport,
    FieldBase,
}

#[derive(Clone, Copy)]
pub(super) enum Access {
    Public,
    Protected,
    Package,
    Private,
}

impl Access {
    pub(super) fn visible(self, same_package: bool, protected: bool) -> bool {
        match self {
            Self::Public => true,
            Self::Private => false,
            Self::Protected => protected,
            Self::Package => same_package,
        }
    }

    pub(super) fn field(parent: Option<Node<'_>>) -> Self {
        match parent {
            Some(node) if node.kind() == "field_declaration" => {
                if modifier(node, "private") {
                    Self::Private
                } else if modifier(node, "protected") {
                    Self::Protected
                } else if modifier(node, "public") {
                    Self::Public
                } else {
                    Self::Package
                }
            }
            // Interface and enum constants are implicitly public.
            _ => Self::Public,
        }
    }
}

#[derive(Clone, Copy)]
pub(super) enum FieldVisibility<'a> {
    Absent,
    Found(&'a Definition),
    UnknownStatic { single: bool },
    // Bits identify bases whose own identity was unresolved in the
    // bounded walk. A known owner can itself have unknown ancestors.
    UnknownBase(Option<(usize, u16)>),
}

#[derive(Clone, Copy)]
struct FieldSearch<'a> {
    package: &'a str,
    same_package: bool,
    name: &'a str,
    static_only: bool,
}

enum Type<'a> {
    Source(&'a File, &'a Owner),
    NoMemberTypes,
}

// A few common external APIs declare and inherit no visible member types.
// This is only evidence about shadowing. They never supply a jump target.
fn no_member_types(package: &str, name: &str) -> bool {
    matches!(
        (package, name),
        (
            "java.lang",
            "Object" | "Cloneable" | "Runnable" | "Comparable" | "Exception" | "RuntimeException"
        ) | ("java.io", "Serializable")
            | ("java.util", "EventListener")
            | ("javax.servlet", "ServletContext" | "ServletException")
            | ("javax.servlet.http", "HttpServlet")
            | (
                "javax.servlet.jsp.tagext",
                "TagSupport"
                    | "BodyTagSupport"
                    | "BodyTag"
                    | "DynamicAttributes"
                    | "TryCatchFinally"
            )
            | ("javax.portlet", "GenericPortlet" | "PortletContext")
            | ("junit.framework", "TestCase")
    )
}

struct Method {
    byte: u32,
    body: u32,
    required: u32,
    varargs: bool,
    enum_constant: bool,
    record_accessor: bool,
    public: bool,
    private: bool,
    is_static: bool,
}

impl Method {
    fn accepts(&self, name: &str, arity: u32, derived: bool) -> bool {
        if arity < self.required || !self.varargs && arity != self.required {
            return false;
        }
        // An inherited overload can win on argument types. A direct,
        // fixed zero-argument declaration settles the call by itself.
        if (derived || self.enum_constant) && (arity != 0 || self.varargs) {
            return false;
        }
        // A record component supplies a fixed zero-argument accessor.
        if self.record_accessor && arity == 0 {
            return false;
        }
        // Object contributes overloads even without an explicit base. Its
        // fixed zero-argument methods take priority over a varargs method.
        match name {
            "equals" | "wait" => false,
            "hashCode" | "toString" | "getClass" | "notify" | "notifyAll" | "clone"
            | "finalize" => !self.varargs || arity > 0,
            _ => true,
        }
    }
}

struct Binding {
    byte: u32,
    body: u32,
    ty: Name,
    kind: BindingKind,
}

#[derive(PartialEq, Eq)]
enum BindingKind {
    Declared,
    Inferred,
    Constructor,
}

struct Call {
    byte: u32,
    body: u32,
    arity: u32,
}

fn path_text<'s>(node: Node<'_>, source: &'s str) -> Option<&'s str> {
    let text = &source[node.byte_range()];
    (text.len() <= 512
        && !text.contains(['/', '<', '@', '\\'])
        && !text.contains(char::is_whitespace))
    .then_some(text)
}

fn type_name<'s>(mut node: Node<'_>, source: &'s str) -> Option<&'s str> {
    if node.kind() == "generic_type" {
        node = node.named_child(0)?;
    }
    match node.kind() {
        "type_identifier" | "scoped_type_identifier" => path_text(node, source),
        _ => None,
    }
}

fn constructed<'s>(mut node: Node<'_>, source: &'s str) -> Option<&'s str> {
    while node.kind() == "parenthesized_expression" {
        node = node.named_child(0)?;
    }
    if node.kind() != "object_creation_expression"
        || node.child(0)?.kind() != "new"
        || node.child(node.child_count() as u32 - 1)?.kind() != "argument_list"
    {
        return None;
    }
    type_name(node.child_by_field_name("type")?, source)
}

fn declared<'s>(
    node: Node<'_>,
    parent: Option<Node<'_>>,
    source: &'s str,
) -> Option<(&'s str, BindingKind)> {
    if node.child_by_field_name("dimensions").is_some() {
        return None;
    }
    let ty = match node.kind() {
        "formal_parameter" | "enhanced_for_statement" | "resource" => {
            node.child_by_field_name("type")?
        }
        "variable_declarator" => parent?.child_by_field_name("type")?,
        "catch_formal_parameter" => {
            let catch = node
                .named_children(&mut node.walk())
                .find(|n| n.kind() == "catch_type")?;
            if catch.named_child_count() != 1 {
                return None;
            }
            catch.named_child(0)?
        }
        _ => return None,
    };
    // A generic type such as var<String> is an explicit declaration,
    // even though type_name drops its arguments for owner lookup.
    if ty.kind() == "type_identifier" && &source[ty.byte_range()] == "var" {
        if node.kind() != "resource" {
            let declaration = parent?;
            if declaration.kind() != "local_variable_declaration"
                || declaration
                    .children_by_field_name("declarator", &mut declaration.walk())
                    .nth(1)
                    .is_some()
            {
                return None;
            }
        }
        Some((
            constructed(node.child_by_field_name("value")?, source)?,
            BindingKind::Inferred,
        ))
    } else {
        Some((type_name(ty, source)?, BindingKind::Declared))
    }
}

fn body<'t>(mut parents: impl Iterator<Item = Node<'t>>) -> Option<u32> {
    parents
        .find(|p| {
            matches!(
                p.kind(),
                "class_body" | "interface_body" | "enum_body" | "annotation_type_body"
            )
        })
        .map(|n| n.start_byte() as u32)
}

fn component_name(param: Node<'_>) -> Option<Node<'_>> {
    let component = if param.kind() == "spread_parameter" {
        param
            .named_children(&mut param.walk())
            .find(|p| p.kind() == "variable_declarator")?
    } else {
        param
    };
    component.child_by_field_name("name")
}

fn has_component(record: Node<'_>, name: &str, src: &str) -> bool {
    let Some(params) = record.child_by_field_name("parameters") else {
        return true;
    };
    params
        .named_children(&mut params.walk())
        .filter(|p| !p.is_extra())
        .any(|param| component_name(param).is_none_or(|n| &src[n.byte_range()] == name))
}

pub(super) fn modifier(node: Node<'_>, kind: &str) -> bool {
    node.named_child(0).is_some_and(|mods| {
        mods.kind() == "modifiers" && mods.children(&mut mods.walk()).any(|m| m.kind() == kind)
    })
}

impl Facts {
    pub(super) fn new(root: Node<'_>, src: &str, deadline: Instant) -> Self {
        let mut facts = Self {
            uncertain_source: uncertain_source(root, src, deadline),
            ..Self::default()
        };
        if facts.uncertain_source.is_none() && !root.has_error() {
            let mut cursor = root.walk();
            let mut items = root
                .named_children(&mut cursor)
                .filter(|n| !n.is_extra() && n.kind() != "import_declaration")
                .peekable();
            if items
                .peek()
                .is_some_and(|n| n.kind() == "module_declaration")
            {
                facts.module = unique(items)
                    .and_then(|item| modules::Descriptor::parse(item, src))
                    .map(Box::new);
            } else if items.any(|item| item.kind() == "method_declaration") {
                // In a compact source file even types preceding the
                // first method are members of the implicit class.
                facts.uncertain_source = Some(UncertainSource::ImplicitClass);
            }
        }
        facts
    }

    pub(super) fn estimated_bytes(&self) -> usize {
        size_of::<Self>()
            + self.package_spelling.as_deref().map_or(0, str::len)
            + self.import_spellings.capacity() * size_of::<(u32, Box<str>)>()
            + self.import_spellings.iter().map(|(_, text)| text.len()).sum::<usize>()
            + self.module.as_deref().map_or(0, modules::Descriptor::estimated_bytes)
            + match &self.uncertain_source {
                Some(UncertainSource::OnlyType(name)) => name.len() + 128,
                _ => 0,
            }
            // Include space in the per-snapshot package table.
            + self.types.capacity() * size_of::<Owner>() + self.types.len() * 128
            + self.types.iter().map(|t| match &t.kind {
                OwnerKind::Record(components) => size_of_val(&**components),
                _ => 0,
            }).sum::<usize>()
            + self.bases.capacity() * size_of::<Bases>()
            + self.bases.iter().map(|b| size_of_val(&*b.names)).sum::<usize>()
            + self.methods.capacity() * size_of::<Method>()
            + self.bindings.capacity() * size_of::<Binding>()
            + self.calls.capacity() * size_of::<Call>()
            + self.type_shadows.capacity() * size_of::<(Name, Range<u32>)>()
            + self.narrowed_names.capacity() * size_of::<(Name, Range<u32>)>()
            + self.local_members.capacity() * size_of::<(Name, u32)>()
            + self.anonymous.capacity() * size_of::<(u32, u32)>()
            + self.references.capacity() * size_of::<(u32, Name)>()
            + self.disjoint.capacity() * size_of::<(u32, u32)>()
            + self.imports.capacity() * size_of::<(u16, bool)>()
    }

    pub(super) fn import(&mut self, node: Node<'_>, slot: usize, import: &Import, spelling: &str) {
        let is_static = node
            .children(&mut node.walk())
            .any(|n| n.kind() == "static");
        self.imports.push((slot as u16, is_static));
        if spelling != import.module {
            // A longer path cannot match a stored package spelling.
            let text = if spelling.len() <= 512 { spelling } else { "?" };
            self.import_spellings.push((import.byte, text.into()));
        }
    }

    pub(super) fn candidate_imports<'a>(
        &'a self,
        imports: &'a [Import],
        alias: &'a str,
    ) -> impl Iterator<Item = &'a str> {
        self.imports(imports, alias)
            .filter(|(_, is_static)| !is_static)
            .map(|(import, _)| {
                self.import_spellings
                    .binary_search_by_key(&import.byte, |(at, _)| *at)
                    .map_or(import.module.as_str(), |i| {
                        self.import_spellings[i].1.as_ref()
                    })
            })
    }

    // Even when a type cannot be resolved, its spelling is useful
    // before truncating a list. An unsupported base leaves the original
    // candidate order intact.
    pub(super) fn candidate_owners<'a>(
        &'a self,
        index: &Index,
        file: &'a File,
        site: &'a Occurrence,
        visibility: FieldVisibility<'_>,
    ) -> Option<HashSet<(&'a str, &'a str)>> {
        let imports = &file.symbols.imports;
        let mut owners = HashSet::new();
        // Bound speculative paths by the same budget as file imports.
        let mut remaining = 1024usize;
        let mut add = |path: &'a str, owner: &'a str| {
            remaining = remaining.checked_sub(1 + path.matches('.').count())?;
            owners.insert((path, owner));
            Some(())
        };
        // A written owner is useful only at the unresolved priority.
        // A wildcard owner cannot explain an explicit import's field.
        if let FieldVisibility::UnknownStatic { single } = visibility {
            let alias = if single { &*site.name } else { "*" };
            for (import, is_static) in self.imports(imports, alias) {
                if is_static && let Some((path, owner)) = import.module.rsplit_once('.') {
                    add(path, owner)?;
                }
            }
            return Some(owners);
        }
        let FieldVisibility::UnknownBase(Some((i, unresolved))) = visibility else {
            return None;
        };
        let bases = &self.bases[i];
        let header = bases.scope.start.checked_sub(1)?;
        for (slot, name) in bases.names.iter().enumerate() {
            let name = name.as_deref()?;
            if unresolved & (1 << slot) == 0 {
                continue;
            }
            let mut singles = index.java_single_type_imports(file, self, name).peekable();
            if let Some((path, owner)) = name.rsplit_once('.') {
                add(path, owner)?;
            } else if index.java_type_shadowed(self, header, name)
                || file.java_nested(name, header).next().is_some()
            {
                // A lexical or inherited member can hide even a single import.
                continue;
            } else if singles.peek().is_some() {
                for import in singles {
                    add(&import.module, name)?;
                }
            } else if index.java_types.package(file)?.contains_key(name) {
                add(&file.symbols.package, name)?;
            } else {
                for (import, is_static) in self.imports(imports, "*") {
                    // A public field does not make its package-private
                    // declaring class available through a wildcard.
                    if index.java_imported_type(file, import, is_static, name) != Some(false) {
                        add(&import.module, name)?;
                    }
                }
            }
        }
        Some(owners)
    }

    pub(super) fn imports<'a>(
        &'a self,
        imports: &'a [Import],
        name: &'a str,
    ) -> impl Iterator<Item = (&'a Import, bool)> {
        let start = self
            .imports
            .partition_point(|&(i, _)| imports[i as usize].alias.as_str() < name);
        self.imports[start..]
            .iter()
            .map(|&(i, is_static)| (&imports[i as usize], is_static))
            .take_while(move |(i, _)| i.alias == name)
    }

    fn body_at(&self, byte: u32) -> Option<usize> {
        let mut i = self
            .bases
            .partition_point(|base| base.scope.start <= byte)
            .checked_sub(1)?;
        while byte >= self.bases[i].scope.end {
            i = self.bases[i].outer?;
        }
        Some(i)
    }

    fn base_at(&self, byte: u32) -> Option<usize> {
        let mut i = self.body_at(byte)?;
        while self.bases[i].names.is_empty() {
            i = self.bases[i].outer?;
        }
        Some(i)
    }

    pub(super) fn record_bases<'s>(
        &mut self,
        body: Node<'_>,
        declaration: Node<'_>,
        src: &'s str,
        mut intern: impl FnMut(&'s str) -> Name,
    ) {
        let scope = body.start_byte() as u32..body.end_byte() as u32;
        if declaration.kind() == "enum_declaration" {
            // Enum.EnumDesc is inherited even without an explicit implements clause.
            self.type_shadows.push((intern("EnumDesc"), scope.clone()));
        }
        // Retain an unknown entry for an unsupported base. Dropping it
        // would make the other declarations look complete.
        let mut names = Vec::new();
        let mut add = |ty: Option<Node<'_>>| {
            names.push(ty.and_then(|t| type_name(t, src)).map(&mut intern));
        };
        if declaration.kind() == "object_creation_expression" {
            let ty = declaration
                .child_by_field_name("type")
                .filter(|_| declaration.child(0).is_some_and(|c| c.kind() == "new"));
            add(ty);
        } else {
            for clause in declaration.named_children(&mut declaration.walk()) {
                if !matches!(
                    clause.kind(),
                    "superclass" | "super_interfaces" | "extends_interfaces"
                ) {
                    continue;
                }
                for child in clause
                    .named_children(&mut clause.walk())
                    .filter(|n| !n.is_extra())
                {
                    if child.kind() == "type_list" {
                        child
                            .named_children(&mut child.walk())
                            .filter(|n| !n.is_extra())
                            .for_each(|ty| add(Some(ty)));
                    } else {
                        add(Some(child));
                    }
                }
            }
        }
        // Even a body without explicit bases separates an outer value
        // from a read that could refer to a member of the inner class.
        self.bases.push(Bases {
            outer: self.body_at(scope.start),
            scope,
            names: names.into_boxed_slice(),
        });
    }

    pub(super) fn record<'s, 't>(
        &mut self,
        node: Node<'t>,
        field: &str,
        src: &'s str,
        mut parents: impl Iterator<Item = Node<'t>> + Clone,
        mut intern: impl FnMut(&'s str) -> Name,
    ) -> Option<()> {
        let parent = parents.next()?;
        let byte = node.start_byte() as u32;
        if parent.kind() == "type_parameter" && node.kind() == "type_identifier" {
            let scope = parents.nth(1)?;
            self.type_shadows.push((
                intern(&src[node.byte_range()]),
                scope.start_byte() as u32..scope.end_byte() as u32,
            ));
        }
        let object = match (parent.kind(), field) {
            ("variable_declarator" | "resource", "name") => parent.child_by_field_name("value"),
            ("method_invocation", "name") | ("field_access", "field") => {
                parent.child_by_field_name("object")
            }
            ("method_reference", _) if node.start_byte() > parent.start_byte() => {
                parent.named_child(0)
            }
            _ => None,
        };
        if let Some(mut object) = object {
            while object.kind() == "parenthesized_expression" {
                object = object
                    .named_children(&mut object.walk())
                    .find(|n| !n.is_extra())?;
            }
            if object.kind() == "object_creation_expression"
                && let Some(body) =
                    object.named_child(object.named_child_count().checked_sub(1)? as u32)
                && body.kind() == "class_body"
            {
                self.anonymous.push((byte, body.start_byte() as u32));
            } else if object.kind() == "identifier"
                && (parent.kind() == "method_reference"
                    || parent
                        .child_by_field_name("object")
                        .is_some_and(|n| n != object))
            {
                // Neither side of :: has a field name. Keep the identifier
                // for a parenthesized receiver as well.
                self.references
                    .push((byte, intern(&src[object.byte_range()])));
            }
        }
        if field != "name" {
            return None;
        }
        match parent.kind() {
            "class_declaration"
            | "interface_declaration"
            | "enum_declaration"
            | "record_declaration" => {
                self.types.push(Owner {
                    byte,
                    body: parent.child_by_field_name("body")?.start_byte() as u32,
                    // Every segment of an import can be a member of an
                    // interface, including an intermediate class.
                    public: modifier(parent, "public")
                        || parent.parent().is_some_and(|body| {
                            matches!(body.kind(), "interface_body" | "annotation_type_body")
                        }),
                    private: modifier(parent, "private"),
                    kind: match parent.kind() {
                        "interface_declaration" => OwnerKind::Interface,
                        "enum_declaration" => OwnerKind::Enum,
                        "record_declaration" => {
                            let params = parent.child_by_field_name("parameters")?;
                            let components = params
                                .named_children(&mut params.walk())
                                .filter(|p| !p.is_extra())
                                .map(|p| Some(intern(&src[component_name(p)?.byte_range()])))
                                .collect::<Option<Box<[_]>>>()?;
                            OwnerKind::Record(components)
                        }
                        _ => OwnerKind::Class {
                            is_static: modifier(parent, "static"),
                        },
                    },
                });
            }
            "method_declaration" => {
                let owner = parents.next()?;
                if !matches!(owner.kind(), "class_body" | "interface_body") {
                    return None;
                }
                let params = parent.child_by_field_name("parameters")?;
                let mut required = 0;
                let mut varargs = false;
                for param in params.named_children(&mut params.walk()) {
                    match param.kind() {
                        "formal_parameter" => required += 1,
                        "spread_parameter" => varargs = true,
                        _ => {}
                    }
                }
                let declaration = parents.next()?;
                self.methods.push(Method {
                    byte,
                    body: owner.start_byte() as u32,
                    required,
                    varargs,
                    // A constant-specific class implicitly extends its enum.
                    enum_constant: declaration.kind() == "enum_constant",
                    record_accessor: varargs
                        && required == 0
                        && declaration.kind() == "record_declaration"
                        && has_component(declaration, &src[node.byte_range()], src),
                    public: modifier(parent, "public") || owner.kind() == "interface_body",
                    private: modifier(parent, "private"),
                    is_static: modifier(parent, "static"),
                });
            }
            "method_invocation" => {
                if parent.child_by_field_name("type_arguments").is_some()
                    || parent
                        .named_children(&mut parent.walk())
                        .any(|n| n.kind() == "super")
                {
                    return None;
                }
                let body = body(parents)?;
                if let Some(object) = parent.child_by_field_name("object") {
                    match object.kind() {
                        "identifier" | "this" => {}
                        "field_access"
                            if object.child_by_field_name("object")?.kind() == "this" => {}
                        _ => self.bindings.push(Binding {
                            byte,
                            body,
                            ty: intern(constructed(object, src)?),
                            kind: BindingKind::Constructor,
                        }),
                    }
                }
                let args = parent.child_by_field_name("arguments")?;
                let arity = args
                    .named_children(&mut args.walk())
                    .filter(|n| !n.is_extra())
                    .count() as u32;
                self.calls.push(Call { byte, body, arity });
            }
            _ => {
                let (ty, kind) = declared(parent, parents.clone().next(), src)?;
                self.bindings.push(Binding {
                    byte,
                    ty: intern(ty),
                    kind,
                    body: body(parents)?,
                });
            }
        }
        Some(())
    }

    pub(super) fn finish(
        &mut self,
        definitions: &HashMap<Name, Vec<Definition>>,
        imports: &[Import],
    ) {
        self.imports
            .sort_unstable_by_key(|&(i, _)| &imports[i as usize].alias);
        self.local_members.sort_unstable();
        self.type_shadows.sort_unstable_by(|a, b| a.0.cmp(&b.0));
        self.narrowed_names
            .sort_unstable_by(|(a, x), (b, y)| (a, x.start).cmp(&(b, y.start)));
        // Enclosing regions are nested or disjoint. Keep the outermost
        // for each name so a lookup needs only one predecessor.
        self.narrowed_names
            .dedup_by(|(b, y), (a, x)| a == b && x.contains(&y.start));
        // A name repeated in thousands of methods can also be a field.
        // Keep up to two runs of disjoint scopes, searched independently.
        // More overlaps use the ordinary scan, so a tie stays visible.
        for defs in definitions.values().filter(|defs| defs.len() > 8) {
            let mut splits = defs
                .windows(2)
                .enumerate()
                .filter(|(_, pair)| pair[0].scope.end > pair[1].scope.start);
            let split = splits.next().map_or(0, |(i, _)| i as u32 + 1);
            if splits.next().is_none() {
                self.disjoint.push((defs[0].pos, split));
            }
        }
        self.disjoint.sort_unstable();
    }

    pub(super) fn has_narrowed_name(&self, site: &Occurrence) -> bool {
        let end = self
            .narrowed_names
            .partition_point(|(name, scope)| (name, scope.start) <= (&site.name, site.byte));
        self.narrowed_names[..end]
            .last()
            .is_some_and(|(name, scope)| name == &site.name && scope.contains(&site.byte))
    }

    pub(super) fn in_scope<'a>(
        &self,
        defs: &'a [Definition],
        byte: u32,
    ) -> (&'a [Definition], &'a [Definition]) {
        if defs.len() > 8
            && let Ok(i) = self.disjoint.binary_search_by_key(&defs[0].pos, |d| d.0)
        {
            let (a, b) = defs.split_at(self.disjoint[i].1 as usize);
            let search = |run: &'a [Definition]| {
                let i = run.partition_point(|d| d.scope.end <= byte);
                &run[i..(i + 1).min(run.len())]
            };
            (search(a), search(b))
        } else {
            (defs, &[])
        }
    }

    fn derived(&self, body: u32) -> bool {
        self.bases
            .binary_search_by_key(&body, |b| b.scope.start)
            .is_ok_and(|i| !self.bases[i].names.is_empty())
    }

    fn call(&self, byte: u32) -> Option<&Call> {
        let i = self.calls.binary_search_by_key(&byte, |c| c.byte).ok()?;
        Some(&self.calls[i])
    }

    fn method(&self, byte: u32) -> Option<&Method> {
        let i = self.methods.binary_search_by_key(&byte, |m| m.byte).ok()?;
        Some(&self.methods[i])
    }

    fn binding(&self, byte: u32) -> Option<&Binding> {
        self.bindings
            .binary_search_by_key(&byte, |b| b.byte)
            .ok()
            .map(|i| &self.bindings[i])
    }
}

fn unique<T>(mut values: impl Iterator<Item = T>) -> Option<T> {
    let first = values.next()?;
    values.next().is_none().then_some(first)
}

impl File {
    // Match the whole written path. A field's display owner alone
    // cannot distinguish p.Child, p.A.Child and p.B.Child.
    pub(super) fn java_owner_prefix(&self, field: &Definition) -> Option<Cow<'_, str>> {
        let symbols = &self.symbols;
        let facts = symbols.java.as_ref()?;
        let body = facts.body_at(symbols.names[field.pos as usize].byte)?;
        let mut outer = facts.bases[body].outer;
        if outer.is_none() {
            return Some(Cow::Borrowed(&symbols.package));
        }
        let mut parts = Vec::new();
        while let Some(i) = outer {
            let scope = &facts.bases[i];
            let index = facts
                .types
                .binary_search_by_key(&scope.scope.start, |t| t.body)
                .ok()?;
            let byte = facts.types[index].byte;
            let name = symbols.names.binary_search_by_key(&byte, |n| n.byte).ok()?;
            parts.push(symbols.names[name].name.as_ref());
            outer = scope.outer;
        }
        parts.push(&symbols.package);
        parts.reverse();
        Some(Cow::Owned(parts.join(".")))
    }

    fn java_nested<'a>(
        &'a self,
        name: &str,
        byte: u32,
    ) -> impl Iterator<Item = &'a Definition> + use<'a> {
        self.scoped(name, byte).filter(move |d| {
            d.kind == Kind::Type
                && (d.local || d.owner.is_some())
                && d.scope.contains(&byte)
                && (!d.local || self.symbols.names[d.pos as usize].byte <= byte)
        })
    }

    pub(super) fn java_local_members<'a>(
        &'a self,
        name: &'a Name,
    ) -> impl Iterator<Item = &'a Definition> {
        self.symbols.java.iter().flat_map(move |facts| {
            let members = &facts.local_members;
            let start = members.partition_point(|(key, _)| key < name);
            members[start..]
                .iter()
                .take_while(move |(key, _)| key == name)
                .map(move |(_, slot)| &self.symbols.definitions[name][*slot as usize])
        })
    }

    pub(super) fn java_anonymous_receiver(&self, site: &Occurrence) -> Option<u32> {
        let facts = self.symbols.java.as_ref()?;
        let body = |byte| {
            facts
                .anonymous
                .binary_search_by_key(&byte, |a| a.0)
                .ok()
                .map(|i| facts.anonymous[i].1)
        };
        if facts.anonymous.is_empty() {
            return None;
        }
        if let Some(direct) = body(site.byte) {
            return Some(direct);
        }
        let receiver = facts
            .references
            .binary_search_by_key(&site.byte, |r| r.0)
            .ok()
            .map(|i| facts.references[i].1.as_ref())
            .or(site.receiver.as_deref())?;
        let binding = self
            .scoped(receiver, site.byte)
            .filter(|d| {
                d.visible_at(site)
                    && matches!(d.kind, Kind::Variable | Kind::Field | Kind::Parameter)
            })
            .min_by_key(|d| d.scope.len())?;
        body(self.symbols.names[binding.pos as usize].byte)
    }

    // An anonymous class shares its enclosing type's display name. Only
    // the actual body identifies the receiver of an explicit this.
    pub(super) fn java_this_member(&self, site: &Occurrence, d: &Definition) -> bool {
        let Some(facts) = &self.symbols.java else {
            return false;
        };
        let Some(body) = facts.body_at(site.byte) else {
            return false;
        };
        let byte = self.symbols.names[d.pos as usize].byte;
        facts.body_at(byte) == Some(body) && (!d.local || d.scope == facts.bases[body].scope)
    }

    pub(super) fn java_this_target(&self, site: &Occurrence, d: &Definition) -> bool {
        self.java_this_member(site, d)
            && self.symbols.java.as_ref().is_some_and(|facts| {
                !facts.has_narrowed_name(site) || self.check_java_binding(site, d).is_some()
            })
    }

    // A single name left after scope or namespace filtering is evidence
    // only in the body that declares it. An inner class may inherit a
    // field or a more specific overload from a different owner.
    pub(super) fn check_java_binding(&self, site: &Occurrence, d: &Definition) -> Option<()> {
        let facts = self.symbols.java.as_ref()?;
        // A parse error elsewhere can hide an overload. A visible local
        // value in this body still binds independently of other methods.
        if facts.uncertain_source.is_some()
            || self.symbols.uncertain_bindings && (site.role == Role::Call || !d.local)
        {
            return None;
        }
        let byte = self.symbols.names[d.pos as usize].byte;
        if site.role == Role::Call {
            let call = facts.call(site.byte)?;
            let method = facts.method(byte)?;
            return (method.body == call.body
                && method.accepts(&site.name, call.arity, facts.derived(call.body)))
            .then_some(());
        }
        (matches!(
            d.kind,
            Kind::Variable | Kind::Parameter | Kind::Field | Kind::Constant
        ) && facts.body_at(site.byte)? == facts.body_at(byte)?)
        .then_some(())
    }

    fn java_binding(&self, site: &Occurrence, receiver: &str, call: &Call) -> Option<&Binding> {
        let facts = self.symbols.java.as_ref()?;
        if let Some(inline) = facts.binding(site.byte) {
            return Some(inline);
        }
        let field = receiver.strip_prefix("this.");
        let mut depth = usize::MAX;
        let mut best = None;
        for d in self.scoped(field.unwrap_or(receiver), site.byte) {
            if !matches!(d.kind, Kind::Variable | Kind::Parameter | Kind::Field)
                || field.is_some() && d.kind != Kind::Field
                || !d.visible_at(site)
            {
                continue;
            }
            let len = d.scope.len();
            if len <= depth {
                best = (len < depth && site.byte < d.uncertain_from).then_some(d);
                depth = len;
            }
        }
        let binding = facts.binding(self.symbols.names[best?.pos as usize].byte)?;
        (binding.body == call.body).then_some(binding)
    }
}

// Per snapshot, key top-level type declarations by package first. Hundreds
// of packages can have an Output, and one file can call output.render()
// thousands of times. None marks a duplicate or a known type whose
// declarations the raw tree cannot reliably supply.
type Package = HashMap<Name, Option<(usize, u32)>>;

#[derive(Default)]
pub(super) struct Types {
    named: HashMap<String, Package>,
    unnamed: HashMap<String, Package>,
    // Other source roots can contribute shadows to the unnamed package,
    // even when their declarations aren't reliable jump targets.
    unnamed_names: HashSet<Name>,
    modules: modules::Modules,
    members: HashSet<Name>,
    // Raw source can hide an entire declaration, including its name.
    uncertain_packages: HashSet<String>,
}

impl Types {
    pub(super) fn insert(&mut self, id: usize, path: &str, symbols: &Symbols) {
        self.modules.insert(id, path, symbols);
        let package = if symbols.package.is_empty() {
            self.unnamed
                .entry(resolve::directory(path).into())
                .or_default()
        } else {
            self.named.entry(symbols.package.clone()).or_default()
        };
        match symbols
            .java
            .as_ref()
            .and_then(|facts| facts.uncertain_source.as_ref())
        {
            Some(UncertainSource::ImplicitClass) => {
                // When Helper.java was compiled separately, Helper.class
                // can hide a package prefix or a wildcard in another unit.
                if symbols.package.is_empty()
                    && let Some(stem) = path
                        .rsplit('/')
                        .next()
                        .and_then(|f| f.strip_suffix(".java"))
                {
                    let name = Name::from(stem);
                    self.unnamed_names.insert(name.clone());
                    package.insert(name, None);
                }
                return;
            }
            Some(UncertainSource::OnlyType(name)) => {
                package.insert(name.clone(), None);
                return;
            }
            Some(UncertainSource::AfterPackage) => {
                self.uncertain_packages.insert(symbols.package.clone());
            }
            Some(UncertainSource::UnknownPackage) => {
                self.uncertain_packages.insert("?".into());
            }
            None => {}
        }
        for (name, defs) in &symbols.definitions {
            for d in defs.iter().filter(|d| d.kind == Kind::Type && !d.local) {
                if d.owner.is_some() {
                    self.members.insert(name.clone());
                } else {
                    if symbols.package.is_empty() {
                        self.unnamed_names.insert(name.clone());
                    }
                    let byte = symbols.names[d.pos as usize].byte;
                    package
                        .entry(name.clone())
                        .and_modify(|v| *v = None)
                        .or_insert(Some((id, byte)));
                }
            }
        }
    }

    fn package(&self, file: &File) -> Option<&Package> {
        if file.symbols.package.is_empty() {
            self.unnamed.get(resolve::directory(&file.path))
        } else {
            self.named.get(&file.symbols.package)
        }
    }
}

impl Index {
    /// Only publish this after visiting every entry in the snapshot.
    pub fn set_skipped_java(&mut self, skipped: SkippedJava) {
        self.skipped_java = Some(skipped);
    }

    fn java_package_covered(&self, package: &str, indexed_base: Option<&str>) -> bool {
        let uncertain = &self.java_types.uncertain_packages;
        if uncertain.contains("?") || uncertain.contains(package) {
            return false;
        }
        if !self.incomplete {
            return true;
        }
        let Some(skipped) = self.skipped_java.as_ref().filter(|s| !s.unknown) else {
            return false;
        };
        match skipped.packages.get(package) {
            None => true,
            Some(Some(other)) => indexed_base.is_some_and(|name| name != other.as_ref()),
            Some(None) => false,
        }
    }

    // java.lang.* is in scope even when the JDK is outside the snapshot.
    // This check is independent of which bases have known inheritance.
    fn java_package_may_declare(&self, package: &str, name: &str) -> bool {
        package == "java.lang" && lang::implicit(name)
            || package.is_empty() && self.java_types.unnamed_names.contains(name)
            || !self.java_package_covered(package, None)
            || self
                .java_types
                .named
                .get(package)
                .is_some_and(|p| p.contains_key(name))
    }

    // A package in one source root can be a type in another. Any prefix
    // that names a type could make the remaining names member types.
    fn java_path_may_name_type(&self, mut path: &str) -> bool {
        let unknown = self.java_types.named.get("?");
        while let Some((package, name)) = path.rsplit_once('.') {
            // Every module reads java.base. Allow for an external type
            // below any of its public package trees, even without imports.
            if package.starts_with("java.")
                || matches!(package, "javax.crypto" | "javax.net" | "javax.security")
                || self.java_package_may_declare(package, name)
                || unknown.is_some_and(|p| p.contains_key(name))
            {
                return true;
            }
            path = package;
        }
        false
    }

    // Package spelling alone cannot establish a wildcard binding. Require
    // the same accessible declaration as for a typed receiver.
    pub(super) fn java_wildcard_target(
        &self,
        from: &File,
        site: &Occurrence,
        file: &File,
        def: &Definition,
    ) -> bool {
        def.kind == Kind::Type
            && matches!(self.java_type(from, site.byte, &site.name, TypeUse::Ordinary),
                Some(Type::Source(source, owner)) if std::ptr::eq(source, file)
                    && owner.byte == file.symbols.names[def.pos as usize].byte)
    }

    pub(super) fn java_type_may_be_hidden(&self, from: &File, site: &Occurrence) -> bool {
        let Some(facts) = &from.symbols.java else {
            return true;
        };
        if self.java_type_shadowed(facts, site.byte, &site.name) {
            return true;
        }
        // A local type already declared in this body takes precedence
        // over inherited types. An enclosing local can still be hidden.
        if from.java_nested(&site.name, site.byte).any(|d| {
            d.local
                && facts.body_at(from.symbols.names[d.pos as usize].byte)
                    == facts.body_at(site.byte)
        }) {
            return false;
        }
        self.check_java_bases(from, site.byte, &mut 16, None)
            .is_none()
    }

    fn java_type_shadowed(&self, facts: &Facts, byte: u32, first: &str) -> bool {
        // A type in an unreadable package could be a sibling, including
        // one that hides a package prefix or an implicit java.lang base.
        if self
            .java_types
            .named
            .get("?")
            .is_some_and(|p| p.contains_key(first))
        {
            return true;
        }
        let start = facts
            .type_shadows
            .partition_point(|(p, _)| p.as_ref() < first);
        facts.type_shadows[start..]
            .iter()
            .take_while(|(p, _)| p.as_ref() == first)
            .any(|(_, range)| range.contains(&byte))
            // Inherited member types take precedence over imports.
            || facts.base_at(byte).is_some() && self.java_types.members.contains(first)
    }

    // Treat a name as a package prefix or the inference keyword only
    // when no type with that spelling could be visible here.
    fn java_possible_type(&self, from: &File, facts: &Facts, byte: u32, first: &str) -> bool {
        let s = &from.symbols;
        self.java_type_shadowed(facts, byte, first)
            || from.java_nested(first, byte).next().is_some()
            || facts.imports(&s.imports, first).next().is_some()
            || self.java_package_may_declare(&s.package, first)
            || self.java_package_may_declare("java.lang", first)
            // A saved class or package-info.java cannot rule out a type
            // supplied by a dependency. Only java.lang was checked above.
            || facts
                .imports(&s.imports, "*")
                .any(|(import, is_static)| is_static || import.module != "java.lang")
    }

    fn java_type<'a>(
        &'a self,
        from: &'a File,
        byte: u32,
        text: &str,
        usage: TypeUse,
    ) -> Option<Type<'a>> {
        let s = &from.symbols;
        let facts = s.java.as_ref()?;
        let (qualified, name) = text
            .rsplit_once('.')
            .map_or((None, text), |(p, n)| (Some(p), n));
        let base = matches!(usage, TypeUse::Base | TypeUse::FieldBase);
        // A saved field can still compete in a partial index. This walk
        // supplies candidates only, never a declared receiver or method.
        let partial_field =
            self.incomplete && matches!(usage, TypeUse::FieldBase | TypeUse::StaticImport);
        let nested = || from.java_nested(name, byte);
        let mut imports = facts.imports(&s.imports, name);
        let siblings = self.java_types.package(from)?;
        let declared = |file: &'a File, byte| {
            let owner = &file.symbols;
            if owner.uncertain_bindings
                || owner.package == "?"
                || !self.java_types.modules.visible(&self.files, from, file)
            {
                return None;
            }
            let types = &owner.java.as_ref()?.types;
            let ty = &types[types.binary_search_by_key(&byte, |t| t.byte).ok()?];
            // Enums and records can supply static fields through their
            // interfaces. Their methods and implicit bases remain opaque.
            if matches!(ty.kind, OwnerKind::Enum | OwnerKind::Record(_))
                && usage != TypeUse::StaticImport
            {
                return None;
            }
            (ty.public || owner.package == s.package).then_some(Type::Source(file, ty))
        };
        let top_level = |pkg: &str| {
            if !partial_field && self.java_path_may_name_type(pkg) {
                return None;
            }
            if let Some(hit) = self.java_types.named.get(pkg).and_then(|p| p.get(name)) {
                let (id, byte) = (*hit)?;
                if !partial_field && !self.java_package_covered(pkg, base.then_some(name)) {
                    return None;
                }
                return declared(&self.files[id], byte);
            }
            (self.java_package_covered(pkg, None) && no_member_types(pkg, name))
                .then_some(Type::NoMemberTypes)
        };
        if let Some(pkg) = qualified {
            // Static imports use canonical names outside the class scope.
            if usage != TypeUse::StaticImport
                && !partial_field
                && self.java_possible_type(from, facts, byte, pkg.split('.').next()?)
                || self
                    .java_types
                    .named
                    .get("?")
                    .is_some_and(|p| p.contains_key(name))
            {
                return None;
            }
            top_level(pkg)
        } else if self.java_type_shadowed(facts, byte, name) {
            None
        } else if let Some(inner) = nested().min_by_key(|d| d.scope.len()) {
            let def = unique(nested().filter(|d| d.scope.len() == inner.scope.len()))?;
            declared(from, s.names[def.pos as usize].byte)
        } else if let Some((explicit, is_static)) = imports.next() {
            if imports.next().is_some()
                || is_static
                || from
                    .scoped(name, byte)
                    .any(|d| d.kind == Kind::Type && d.owner.is_none())
            {
                return None;
            }
            top_level(&explicit.module)
        } else if let Some(hit) = siblings.get(name) {
            let (id, byte) = (*hit)?;
            let file = &self.files[id];
            if !partial_field
                && (base || !std::ptr::eq(from, file))
                && !self.java_package_covered(&s.package, base.then_some(name))
            {
                return None;
            }
            declared(file, byte)
        } else if self.java_package_may_declare(&s.package, name) {
            None
        } else if no_member_types("java.lang", name) {
            if facts.imports(&s.imports, "*").next().is_some() {
                return None;
            }
            top_level("java.lang")
        } else {
            if self.incomplete || self.java_package_may_declare("java.lang", name) {
                return None;
            }
            let (import, is_static) = unique(facts.imports(&s.imports, "*"))?;
            if is_static {
                return None;
            }
            top_level(&import.module)
        }
    }

    // A single static import can name a method without importing a
    // same-named inner class. In that case keep looking at lower priorities.
    fn java_single_type_imports<'a>(
        &self,
        from: &'a File,
        facts: &'a Facts,
        name: &'a str,
    ) -> impl Iterator<Item = &'a Import> {
        facts
            .imports(&from.symbols.imports, name)
            .filter_map(move |(import, is_static)| {
                (!is_static || self.java_imported_type(from, import, true, name) != Some(false))
                    .then_some(import)
            })
    }

    // A wildcard may name a package or a class. Only search member
    // paths for names actually declared as members in this snapshot.
    fn java_imported_type(
        &self,
        from: &File,
        import: &Import,
        is_static: bool,
        name: &str,
    ) -> Option<bool> {
        if !is_static
            && let Some(hit) = self
                .java_types
                .named
                .get(&import.module)
                .and_then(|p| p.get(name))
        {
            let (id, byte) = (*hit)?;
            let file = &self.files[id];
            let types = &file.symbols.java.as_ref()?.types;
            let ty = &types[types.binary_search_by_key(&byte, |t| t.byte).ok()?];
            return Some(ty.public || file.symbols.package == from.symbols.package);
        }
        if !self.java_types.members.contains(name) {
            return None;
        }
        let (file, owner) =
            self.java_field_owner(from, import.byte, &import.module, TypeUse::StaticImport)?;
        let member = Self::java_member(file, owner, name)?;
        // Member interfaces, enums, records and classes declared in
        // interfaces are implicitly static.
        if is_static
            && !matches!(owner.kind, OwnerKind::Interface)
            && matches!(member.kind, OwnerKind::Class { is_static: false })
        {
            return Some(false);
        }
        // An import is outside the declaring class, even in its own package.
        Some(member.public || !member.private && file.symbols.package == from.symbols.package)
    }

    // A type at the start of Outer.Child rules out a package named
    // Outer, even on a partial index. An unchecked wildcard alone does
    // not establish that a type with this name exists.
    fn java_base_prefix_is_type(&self, from: &File, facts: &Facts, byte: u32, first: &str) -> bool {
        let imports = &from.symbols.imports;
        self.java_type_shadowed(facts, byte, first)
            || from.java_nested(first, byte).next().is_some()
            || self
                .java_single_type_imports(from, facts, first)
                .next()
                .is_some()
            || self
                .java_types
                .package(from)
                .is_some_and(|p| p.contains_key(first))
            || facts.imports(imports, "*").any(|(import, is_static)| {
                self.java_imported_type(from, import, is_static, first) == Some(true)
            })
    }

    // For a field candidate we can also follow a path of member classes.
    // Resolve each step in its declaring body. A sibling with the same
    // simple name is not evidence about this owner.
    fn java_field_owner<'a>(
        &'a self,
        from: &'a File,
        byte: u32,
        text: &str,
        usage: TypeUse,
    ) -> Option<(&'a File, &'a Owner)> {
        if let Some(Type::Source(file, owner)) = self.java_type(from, byte, text, usage) {
            return Some((file, owner));
        }
        let imports = &from.symbols.imports;
        let facts = from.symbols.java.as_ref()?;
        let imported;
        let path = if usage == TypeUse::FieldBase && !text.contains('.') {
            if self.java_type_shadowed(facts, byte, text)
                || from.java_nested(text, byte).next().is_some()
            {
                return None;
            }
            let (import, false) = unique(facts.imports(imports, text))? else {
                return None;
            };
            imported = format!("{}.{text}", import.module);
            &imported
        } else {
            text
        };
        for (dot, _) in path.match_indices('.') {
            let prefix = &path[..dot];
            if usage == TypeUse::StaticImport && !prefix.contains('.') {
                continue;
            }
            let Some(Type::Source(file, owner)) = self.java_type(from, byte, prefix, usage) else {
                continue;
            };
            return Self::java_member_owner(from, file, owner, &path[dot + 1..]);
        }
        None
    }

    fn java_member_owner<'a>(
        from: &File,
        file: &'a File,
        mut owner: &'a Owner,
        members: &str,
    ) -> Option<(&'a File, &'a Owner)> {
        for part in members.split('.') {
            owner = Self::java_member(file, owner, part)?;
            if !owner.public && file.symbols.package != from.symbols.package {
                return None;
            }
        }
        Some((file, owner))
    }

    fn java_member<'a>(file: &'a File, owner: &Owner, part: &str) -> Option<&'a Owner> {
        let facts = file.symbols.java.as_ref()?;
        let body = facts.body_at(owner.body)?;
        let member = unique(file.named(part).filter(|d| {
            d.kind == Kind::Type
                && !d.local
                && facts.body_at(file.symbols.names[d.pos as usize].byte) == Some(body)
        }))?;
        let at = file.symbols.names[member.pos as usize].byte;
        facts
            .types
            .binary_search_by_key(&at, |t| t.byte)
            .ok()
            .map(|i| &facts.types[i])
    }

    // Only a base or a matching static import can supply an unbound field.
    // If we know those owners, unrelated fields must not displace a type.
    pub(super) fn java_field_visibility<'a>(
        &'a self,
        from: &'a File,
        site: &Occurrence,
    ) -> FieldVisibility<'a> {
        use FieldVisibility::*;
        let Some(facts) = &from.symbols.java else {
            return Absent;
        };
        // One bit per base in UnknownBase.
        let mut remaining = u16::BITS as usize;
        let name = &site.name;
        let imports = &from.symbols.imports;
        // Inherited members precede static imports.
        if facts.base_at(site.byte).is_some() {
            let field = FieldSearch {
                package: &from.symbols.package,
                same_package: true,
                name,
                static_only: false,
            };
            match self.check_java_bases(from, site.byte, &mut remaining, Some(field)) {
                Some(Absent) => {}
                Some(result) => return result,
                None => return UnknownBase(None),
            }
        }
        // An unresolved single import may inherit the field. Search
        // its peers, but never let a wildcard settle that uncertainty.
        for alias in [name.as_ref(), "*"] {
            let mut unknown = false;
            for (import, is_static) in facts.imports(imports, alias) {
                if !is_static {
                    continue;
                }
                let field = FieldSearch {
                    package: &from.symbols.package,
                    same_package: true,
                    name,
                    static_only: true,
                };
                let result = self
                    .java_field_owner(from, import.byte, &import.module, TypeUse::StaticImport)
                    .and_then(|(file, owner)| {
                        // A record component declares a private instance
                        // field that hides the interface constant.
                        if let OwnerKind::Record(components) = &owner.kind
                            && components.contains(name)
                        {
                            return Some(Absent);
                        }
                        self.check_java_bases(file, owner.body, &mut remaining, Some(field))
                    });
                match result {
                    Some(found @ Found(_)) => return found,
                    Some(_) => {}
                    None => unknown = true,
                }
            }
            if unknown {
                return UnknownStatic {
                    single: alias != "*",
                };
            }
        }
        Absent
    }

    // Keep the actual declaration for ranking. Absent rules it out and
    // None leaves a base unresolved. Without a field query only coverage
    // matters. Bound the whole walk, including cycles and diamonds.
    fn check_java_bases<'a>(
        &'a self,
        from: &'a File,
        byte: u32,
        remaining: &mut usize,
        field: Option<FieldSearch<'_>>,
    ) -> Option<FieldVisibility<'a>> {
        use FieldVisibility::*;
        let facts = from.symbols.java.as_ref()?;
        let field = field.map(|mut query| {
            query.same_package &= query.package == from.symbols.package;
            query
        });
        // A lookup through a type only sees that type and its bases.
        // Enclosing classes contribute only at the original use site.
        let owner = field.is_some()
            && facts
                .body_at(byte)
                .is_some_and(|i| facts.bases[i].scope.start == byte);
        if owner && let Some(field) = field {
            let mut declared = false;
            for d in from.scoped(field.name, byte).filter(|d| {
                matches!(d.kind, Kind::Field | Kind::Constant)
                    && facts.body_at(from.symbols.names[d.pos as usize].byte) == facts.body_at(byte)
            }) {
                declared = true;
                let accessible = d.java_access.visible(
                    field.same_package,
                    !field.static_only || field.package == from.symbols.package,
                );
                if accessible && (!field.static_only || !d.java_instance_field) {
                    return Some(Found(d));
                }
            }
            // Even an inaccessible field hides namesakes in its bases.
            if declared {
                return Some(Absent);
            }
        }
        let mut next = if owner {
            facts.body_at(byte)
        } else {
            facts.base_at(byte)
        };
        let mut result = Some(Absent);
        while let Some(i) = next {
            let bases = &facts.bases[i];
            let mut unresolved = 0;
            for (slot, name) in bases.names.iter().enumerate() {
                *remaining = remaining.checked_sub(1)?;
                // Resolve in the header, outside the body that inherits the name.
                let mut member_path = false;
                let ty = name.as_deref().and_then(|name| {
                    let header = bases.scope.start.checked_sub(1)?;
                    if field.is_some() {
                        if let Some((first, rest)) = name.split_once('.')
                            && self.java_base_prefix_is_type(from, facts, header, first)
                        {
                            member_path = true;
                            let (file, owner) =
                                self.java_field_owner(from, header, first, TypeUse::FieldBase)?;
                            Self::java_member_owner(from, file, owner, rest)
                        } else {
                            self.java_field_owner(from, header, name, TypeUse::FieldBase)
                        }
                        .map(|(file, owner)| Type::Source(file, owner))
                    } else {
                        self.java_type(from, header, name, TypeUse::Base)
                    }
                });
                if ty.is_none() && !member_path {
                    unresolved |= 1 << slot;
                }
                let branch = match ty {
                    Some(Type::Source(file, owner)) => {
                        self.check_java_bases(file, owner.body, remaining, field)
                    }
                    // A wildcard may shadow the package prefix of a
                    // qualified base. Its canonical spelling can still
                    // supply a field candidate, never evidence of absence.
                    None if !member_path
                        && let Some(field) = field
                        && let Some(path) = name.as_deref().filter(|p| p.contains('.'))
                        && let Some((file, owner)) = self.java_field_owner(
                            from,
                            bases.scope.start.checked_sub(1)?,
                            path,
                            TypeUse::StaticImport,
                        ) =>
                    {
                        self.check_java_bases(file, owner.body, remaining, Some(field))
                            .filter(|result| matches!(result, Found(_)))
                    }
                    Some(Type::NoMemberTypes) if field.is_none() => Some(Absent),
                    _ => None,
                };
                match branch {
                    Some(found @ Found(_)) => return Some(found),
                    Some(_) => {}
                    None if field.is_none() => return None,
                    None => result = None,
                }
            }
            if owner {
                break;
            }
            // An unresolved inner base may hide an enclosing field.
            // Only peers in this body can still claim the field slot.
            if result.is_none() {
                return Some(UnknownBase(Some((i, unresolved))));
            }
            next = bases.outer;
        }
        result
    }

    pub(super) fn java_method<'a>(
        &'a self,
        from: &'a File,
        site: &'a Occurrence,
        receiver: &str,
    ) -> Option<(&'a File, &'a Definition)> {
        if from.symbols.uncertain_bindings || from.symbols.package == "?" {
            return None;
        }
        let facts = from.symbols.java.as_ref()?;
        if facts.uncertain_source.is_some() {
            return None;
        }
        let call = facts.call(site.byte)?;
        let binding = from.java_binding(site, receiver, call)?;
        let Type::Source(file, owner) =
            self.java_type(from, binding.byte, &binding.ty, TypeUse::Ordinary)?
        else {
            return None;
        };
        let owner_facts = file.symbols.java.as_ref()?;
        let (def, method) = unique(file.scoped(&site.name, owner.body).filter_map(|d| {
            let byte = file.symbols.names[d.pos as usize].byte;
            let m = owner_facts.method(byte)?;
            (m.body == owner.body && d.kind == Kind::Method).then_some((d, m))
        }))?;
        let derived = owner_facts.derived(owner.body);
        // An older type named `var` can change the contract only if the
        // constructed class could extend or implement it.
        if binding.kind == BindingKind::Inferred
            && derived
            && self.java_possible_type(from, facts, binding.byte, "var")
        {
            return None;
        }
        if method.is_static
            || !method.accepts(&site.name, call.arity, derived)
            || method.private && (!std::ptr::eq(from, file) || call.body != owner.body)
            || !method.public && file.symbols.package != from.symbols.package
            || matches!(owner.kind, OwnerKind::Interface) && binding.kind != BindingKind::Declared
        {
            return None;
        }
        self.check_java_bases(from, binding.byte, &mut 16, None)?;
        Some((file, def))
    }
}
