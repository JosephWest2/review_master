use super::*;

#[derive(Clone, Copy)]
pub(super) enum Evidence {
    Type,
    Value,
    Unknown,
}

#[derive(Clone, Copy)]
enum Binding<'a> {
    Tag(usize),
    Direct(Evidence),
    Import(&'a str),
}

struct Directive {
    origin: usize,
    active: std::ops::Range<usize>,
    target: Option<usize>,
}

struct MacroChange {
    at: usize,
    binding: Option<Evidence>,
}

impl MacroChange {
    fn new(token: Node<'_>, parents: &[Node<'_>], binding: Option<Evidence>) -> Self {
        // We have the source order but do not evaluate conditional directives.
        let conditional = parents.len() > 256
            || parents
                .iter()
                .any(|p| matches!(p.kind(), "preproc_if" | "preproc_ifdef"));
        Self {
            at: token.start_byte(),
            binding: if conditional {
                Some(Evidence::Unknown)
            } else {
                binding
            },
        }
    }
}

// Collect before looking up a condition. Within a method the entire class
// participates in lookup, even members declared below the method.
#[derive(Default)]
pub(super) struct Aliases<'a> {
    names: HashMap<(usize, &'a str), Vec<(usize, Binding<'a>)>>,
    owners: HashMap<&'a str, Option<usize>>,
    enclosing: HashMap<usize, usize>,
    bases: HashMap<usize, Option<&'a str>>,
    methods: HashMap<usize, &'a str>,
    namespaces: HashMap<(usize, &'a str), Option<usize>>,
    namespace_blocks: HashMap<usize, usize>,
    partial_namespaces: HashMap<usize, usize>,
    directives: HashMap<usize, Vec<Directive>>,
    macros: HashMap<&'a str, Vec<MacroChange>>,
}

fn class(kind: &str) -> bool {
    matches!(
        kind,
        "class_specifier" | "struct_specifier" | "union_specifier"
    )
}

// A parameter in a prototype expires with that declaration. An init-statement
// lasts through the entire control statement, including any else branch.
fn scope(parents: &[Node<'_>]) -> Option<usize> {
    let mut parameter = false;
    for n in parents.iter().rev().take(256) {
        match n.kind() {
            "parameter_declaration" | "optional_parameter_declaration" => parameter = true,
            "declaration" | "field_declaration" if parameter => return Some(n.id()),
            "compound_statement"
            | "function_definition"
            | "lambda_expression"
            | "catch_clause"
            | "if_statement"
            | "switch_statement"
            | "while_statement"
            | "for_statement"
            | "for_range_loop"
            | "namespace_definition"
            | "translation_unit" => return Some(n.id()),
            "template_declaration" if parameter => return Some(n.id()),
            kind if class(kind) => return Some(n.id()),
            _ => {}
        }
    }
    None
}

impl<'a> Aliases<'a> {
    fn canonical(&self, id: usize) -> usize {
        self.namespace_blocks.get(&id).copied().unwrap_or(id)
    }

    fn chain(&self, id: usize) -> impl Iterator<Item = usize> + '_ {
        std::iter::successors(Some(id), |id| self.enclosing.get(id).copied()).take(256)
    }

    fn namespace_scope(&self, parents: &[Node<'_>]) -> Option<usize> {
        parents
            .iter()
            .rev()
            .find(|n| matches!(n.kind(), "namespace_definition" | "translation_unit"))
            .map(|n| self.canonical(n.id()))
    }

    // Each component has one identity within its parent, shared by compact
    // definitions, expanded definitions and later extensions. The empty name
    // is reserved for that parent's unnamed namespace.
    fn record_namespace(&mut self, owner: Node<'_>, mut outer: usize, source: &'a str) {
        let mut inline = owner.child(0).is_some_and(|n| n.kind() == "inline");
        let mut parts = vec![owner.child_by_field_name("name")];
        for _ in 0..256 {
            let Some(part) = parts.pop() else {
                self.namespace_blocks.insert(owner.id(), outer);
                return;
            };
            if let Some(n) = part {
                match n.kind() {
                    "nested_namespace_specifier" => {
                        for i in (0..n.child_count().min(256)).rev() {
                            parts.push(n.child(i as u32));
                        }
                        continue;
                    }
                    "inline" => {
                        inline = true;
                        continue;
                    }
                    "namespace_identifier" => {}
                    _ => continue,
                }
            }
            let name = part.map_or("", |n| &source[n.byte_range()]);
            let id = part.unwrap_or(owner).id();
            let entry = self.namespaces.entry((outer, name)).or_insert(Some(id));
            let Some(scope) = *entry else { return };
            if scope == id {
                self.enclosing.insert(scope, outer);
                if !name.is_empty() {
                    self.owners
                        .entry(name)
                        .and_modify(|id| *id = None)
                        .or_insert(Some(scope));
                }
                if inline || name.is_empty() {
                    self.directives.entry(outer).or_default().push(Directive {
                        origin: outer,
                        active: owner.start_byte()..usize::MAX,
                        target: Some(scope),
                    });
                    self.partial_namespaces
                        .entry(outer)
                        .or_insert(owner.start_byte());
                }
            }
            inline = false;
            outer = scope;
        }
    }

    // A namespace reached through an implicit directive can itself own
    // namespaces and aliases. Do not skip a hidden or ambiguous qualifier
    // and accidentally select a same-named namespace farther out.
    fn namespace_member(&self, id: usize, name: &str) -> Option<Option<usize>> {
        let mut found = self.namespaces.get(&(id, name)).copied();
        if let Some(directives) = self.directives.get(&id) {
            for (i, directive) in directives.iter().enumerate() {
                if i >= 256 {
                    return Some(None);
                }
                if directive.origin != id || directive.active.end != usize::MAX {
                    continue;
                }
                let Some(target) = directive.target else {
                    return Some(None);
                };
                if let Some(&member) = self.namespaces.get(&(target, name)) {
                    if found.is_some() && found != Some(member) {
                        return Some(None);
                    }
                    found = Some(member);
                }
            }
        }
        found
    }

    fn qualified_target(&self, parents: &[Node<'_>], path: &'a str) -> Option<usize> {
        // In using A::name, A may be a nearer class. A namespace alias
        // or a using-namespace directive can only nominate a namespace.
        let allow_class = parents.last()?.kind() == "qualified_identifier";
        let member = |id, name| {
            if allow_class && let Some(entries) = self.names.get(&(id, name)) {
                return Some(match entries.last()?.1 {
                    Binding::Tag(owner) => Some(owner),
                    _ => None,
                });
            }
            self.namespace_member(id, name)
        };
        let mut components = path.split("::").map(str::trim);
        let first = components.next()?;
        let mut id = if first.is_empty() {
            parents.first()?.id()
        } else {
            let local = parents
                .iter()
                .rev()
                .take_while(|n| n.kind() != "namespace_definition")
                .map(Node::id);
            let scope = self.namespace_scope(parents)?;
            local
                .chain(self.chain(scope))
                .find_map(|id| member(id, first))??
        };
        for (i, name) in components.enumerate() {
            if i >= 256 {
                return None;
            }
            id = member(id, name)??;
        }
        Some(id)
    }

    // A namespace directive survives reopening, but contributes only inside
    // its origin. A block directive also expires at the closing brace.
    fn directive(&mut self, parents: &[Node<'_>], start: usize, target: Option<usize>) {
        let Some(origin) = self.namespace_scope(parents) else {
            return;
        };
        let Some(end) = parents.iter().rev().find(|n| {
            matches!(
                n.kind(),
                "compound_statement" | "namespace_definition" | "translation_unit"
            )
        }) else {
            return;
        };
        let until = if end.kind() == "compound_statement" {
            end.end_byte()
        } else {
            self.partial_namespaces.entry(origin).or_insert(start);
            usize::MAX
        };
        let owner = target
            .and_then(|id| {
                let ancestors: HashSet<_> = self.chain(id).collect();
                self.chain(origin).find(|n| ancestors.contains(n))
            })
            .unwrap_or(origin);
        self.directives.entry(owner).or_default().push(Directive {
            origin,
            active: start..until,
            target,
        });
    }

    fn record_owner(&mut self, token: Node<'_>, parents: &[Node<'_>], source: &'a str) {
        let Some(parent) = parents.last() else { return };
        if token.kind() == "{"
            && matches!(parent.kind(), "field_declaration_list" | "declaration_list")
            && let [enclosing @ .., owner, _] = parents
            && (class(owner.kind()) || owner.kind() == "namespace_definition")
            && enclosing.len() <= 256
        {
            if owner.kind() == "namespace_definition" {
                if let Some(outer) = self.namespace_scope(enclosing) {
                    self.record_namespace(*owner, outer, source);
                }
                return;
            }
            let Some(name) = owner.child_by_field_name("name") else {
                return;
            };
            if let Some(outer) = enclosing
                .iter()
                .rev()
                .find(|n| class(n.kind()) || n.kind() == "namespace_definition")
            {
                self.enclosing
                    .insert(owner.id(), self.canonical(outer.id()));
            }
            // A short qualifier cannot distinguish two different owners.
            self.owners
                .entry(&source[name.byte_range()])
                .and_modify(|id| *id = None)
                .or_insert(Some(owner.id()));
        }
        if token.kind() == ":"
            && parent.kind() == "base_class_clause"
            && let [.., owner, _] = parents
        {
            let mut children = parent.walk();
            let mut bases = parent
                .named_children(&mut children)
                .filter(|n| !n.is_extra() && n.kind() != "access_specifier");
            let base = bases
                .next()
                .filter(|n| n.kind() == "type_identifier" && bases.next().is_none());
            self.bases
                .insert(owner.id(), base.map(|n| &source[n.byte_range()]));
        }
    }

    pub(super) fn record(&mut self, token: Node<'_>, parents: &[Node<'_>], source: &'a str) {
        if matches!(token.kind(), "{" | ":") {
            self.record_owner(token, parents, source);
            return;
        }
        let Some(parent) = parents.last() else { return };
        let text = &source[token.byte_range()];
        if token.kind() == "namespace"
            && matches!(
                parent.kind(),
                "using_declaration" | "namespace_alias_definition"
            )
            && parents.len() <= 256
        {
            let target = parent
                .named_children(&mut parent.walk())
                .filter(|n| !n.is_extra())
                .last()
                .and_then(|n| self.qualified_target(parents, &source[n.byte_range()]));
            if parent.kind() == "using_declaration" {
                self.directive(parents, token.start_byte(), target);
            } else if let Some(alias) = parent.child_by_field_name("name")
                && let Some(id) = scope(parents)
            {
                self.namespaces
                    .insert((self.canonical(id), &source[alias.byte_range()]), target);
            }
            return;
        }
        // A line comment can be part of preproc_arg. A stray /* inside
        // that comment can also leave both tokens under an ERROR node.
        if token.kind() == "preproc_arg"
            && let Some(directive) = parent.child_by_field_name("directive").or_else(|| {
                token
                    .prev_named_sibling()
                    .filter(|n| parent.is_error() && n.kind() == "preproc_directive")
            })
            && source[directive.byte_range()]
                .strip_prefix('#')
                .is_some_and(|s| s.trim() == "undef")
            && let Some(name) = text.split(|c: char| c.is_whitespace() || c == '/').next()
            && let Some(changes) = self.macros.get_mut(name)
        {
            changes.push(MacroChange::new(token, parents, None));
            return;
        }
        if !matches!(
            token.kind(),
            "identifier" | "field_identifier" | "type_identifier"
        ) {
            return;
        }
        if parent.kind() == "preproc_function_def"
            && parent.child_by_field_name("name") == Some(token)
        {
            self.macros.entry(text).or_default().push(MacroChange::new(
                token,
                parents,
                Some(Evidence::Value),
            ));
            return;
        }
        if parents.len() > 256 {
            return;
        }
        let mut outer = parents;
        while let Some((n, rest)) = outer.split_last() {
            if !matches!(
                n.kind(),
                "pointer_declarator"
                    | "reference_declarator"
                    | "parenthesized_declarator"
                    | "function_declarator"
                    | "array_declarator"
                    | "structured_binding_declarator"
                    | "qualified_identifier"
                    | "ERROR"
            ) {
                break;
            }
            outer = rest;
        }
        let Some((decl, enclosing)) = outer.split_last() else {
            return;
        };
        let binding = match decl.kind() {
            kind if (class(kind) || kind == "enum_specifier")
                && decl.child_by_field_name("name") == Some(token)
                && (decl.child_by_field_name("body").is_some()
                    || enclosing.last().is_some_and(|n| {
                        matches!(
                            n.kind(),
                            "translation_unit" | "compound_statement" | "declaration_list"
                        ) || (n.kind() == "field_declaration"
                            && n.child_by_field_name("declarator").is_none())
                    })) =>
            {
                Binding::Tag(decl.id())
            }
            "type_parameter_declaration"
            | "variadic_type_parameter_declaration"
            | "optional_type_parameter_declaration"
                if token.kind() == "type_identifier"
                    && decl.child_by_field_name("default_type") != Some(token) =>
            {
                if let Some(template) = enclosing
                    .iter()
                    .rev()
                    .find(|n| n.kind() == "template_declaration")
                {
                    self.names
                        .entry((template.id(), text))
                        .or_default()
                        .push((token.start_byte(), Binding::Direct(Evidence::Type)));
                }
                return;
            }
            "alias_declaration" if decl.child_by_field_name("name") == Some(token) => {
                Binding::Direct(Evidence::Type)
            }
            "type_definition" if decl.child_by_field_name("type") != Some(token) => {
                Binding::Direct(Evidence::Type)
            }
            "using_declaration"
                if decl
                    .children(&mut decl.walk())
                    .take(16)
                    .any(|c| c.kind() == "namespace") =>
            {
                return;
            }
            "using_declaration" => match parent.child_by_field_name("scope") {
                Some(owner) if !decl.has_error() => {
                    let qualifier = &source[owner.byte_range()];
                    let qualified = parents[outer.len()];
                    let path = source[qualified.start_byte()..token.start_byte()]
                        .trim_end()
                        .strip_suffix("::")
                        .unwrap_or(qualifier);
                    if let Some(id) = self.qualified_target(parents, path) {
                        // A using-declaration binds at its declaration point.
                        Binding::Direct(
                            self.lookup(id, text, token.start_byte())
                                .unwrap_or(Evidence::Unknown),
                        )
                    } else if path == qualifier {
                        Binding::Import(qualifier)
                    } else {
                        Binding::Direct(Evidence::Unknown)
                    }
                }
                _ => Binding::Direct(Evidence::Unknown),
            },
            "function_definition" if parent.kind() == "qualified_identifier" => {
                if let Some(owner) = parent.child_by_field_name("scope") {
                    self.methods.insert(decl.id(), &source[owner.byte_range()]);
                }
                return;
            }
            _ if token.kind() == "type_identifier" || parent.kind() == "qualified_identifier" => {
                return;
            }
            "lambda_capture_initializer" if decl.child_by_field_name("left") == Some(token) => {
                Binding::Direct(Evidence::Value)
            }
            "init_declarator"
            | "parameter_declaration"
            | "optional_parameter_declaration"
            | "for_range_loop"
            | "declaration"
            | "field_declaration"
            | "function_definition"
                if decl.child_by_field_name("value") != Some(token)
                    && decl.child_by_field_name("default_value") != Some(token)
                    && decl.child_by_field_name("right") != Some(token) =>
            {
                Binding::Direct(Evidence::Value)
            }
            _ => return,
        };
        if let Some(owner) = scope(
            if decl.kind() == "function_definition" || matches!(binding, Binding::Tag(_)) {
                enclosing
            } else {
                parents
            },
        ) {
            let entries = self.names.entry((self.canonical(owner), text)).or_default();
            // A value hides a tag in the same scope, in either order.
            if entries.is_empty() || !matches!(binding, Binding::Tag(_)) {
                entries.push((token.start_byte(), binding));
            }
        }
    }

    // Follow only simple, unique in-file owners. Cap the chain even for
    // cyclic imports or malformed base lists. No overload or header search.
    fn lookup(&self, mut id: usize, name: &str, mut pos: usize) -> Option<Evidence> {
        let mut imported = false;
        for _ in 0..16 {
            let binding = self.names.get(&(id, name)).and_then(|entries| {
                let end = entries.partition_point(|(start, _)| *start < pos);
                entries[..end].last().map(|(_, b)| *b)
            });
            let owner = match binding {
                Some(Binding::Tag(_)) => return Some(Evidence::Type),
                Some(Binding::Direct(evidence)) => return Some(evidence),
                Some(Binding::Import(owner)) => {
                    imported = true;
                    owner
                }
                None => match self.bases.get(&id) {
                    Some(Some(base)) => base,
                    Some(None) => return Some(Evidence::Unknown),
                    None => return imported.then_some(Evidence::Unknown),
                },
            };
            let Some(Some(next)) = self.owners.get(owner) else {
                return Some(Evidence::Unknown);
            };
            id = *next;
            pos = usize::MAX;
        }
        Some(Evidence::Unknown)
    }

    fn namespace_lookup(
        &self,
        origin: usize,
        id: usize,
        name: &str,
        pos: usize,
    ) -> Option<Evidence> {
        let mut result = self.lookup(id, name, pos);
        let Some(directives) = self.directives.get(&id) else {
            return result;
        };
        for (i, directive) in directives.iter().enumerate() {
            if directive.active.start >= pos {
                break;
            }
            if i >= 256 {
                return Some(Evidence::Unknown);
            }
            if !directive.active.contains(&pos)
                || !self.chain(origin).any(|id| id == directive.origin)
            {
                continue;
            }
            let Some(target) = directive.target else {
                return Some(Evidence::Unknown);
            };
            if self
                .partial_namespaces
                .get(&target)
                .is_some_and(|start| *start < pos)
            {
                return Some(Evidence::Unknown);
            }
            if let Some(found) = self.lookup(target, name, pos) {
                if result.is_some() {
                    return Some(Evidence::Unknown);
                }
                result = Some(found);
            }
        }
        result
    }

    fn owner_lookup(&self, origin: usize, name: &str, pos: usize) -> Option<Evidence> {
        self.chain(origin)
            .find_map(|id| self.namespace_lookup(origin, id, name, pos))
    }

    pub(super) fn evidence(&self, source: &str, token: Node<'_>, parents: &[Node<'_>]) -> Evidence {
        let name = &source[token.byte_range()];
        let pos = token.start_byte();
        if let Some(changes) = self.macros.get(name)
            && let Some(change) =
                changes[..changes.partition_point(|change| change.at < pos)].last()
            && let Some(binding) = change.binding
        {
            return binding;
        }
        if matches!(
            name,
            "int"
                | "char"
                | "float"
                | "double"
                | "bool"
                | "wchar_t"
                | "char8_t"
                | "char16_t"
                | "char32_t"
        ) {
            return Evidence::Type;
        }
        for n in parents.iter().rev().take(256) {
            if matches!(n.kind(), "namespace_definition" | "translation_unit") {
                return self
                    .owner_lookup(self.canonical(n.id()), name, pos)
                    .unwrap_or(Evidence::Unknown);
            }
            let at = if class(n.kind()) { usize::MAX } else { pos };
            if let Some(result) = self.lookup(n.id(), name, at) {
                return result;
            }
            if let Some(owner) = self.methods.get(&n.id()) {
                let Some(Some(id)) = self.owners.get(owner) else {
                    return Evidence::Unknown;
                };
                // An out-of-line definition also sees enclosing classes.
                if let Some(result) = self.owner_lookup(*id, name, pos) {
                    return result;
                }
            }
        }
        Evidence::Unknown
    }
}
