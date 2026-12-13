use super::*;

#[derive(Clone, Copy)]
pub(super) enum Evidence {
    Type,
    Value,
    Unknown,
}

#[derive(Clone, Copy)]
enum Binding {
    Tag(usize),
    Direct(Evidence),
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
    names: HashMap<(usize, &'a str), Vec<(usize, Binding)>>,
    owners: HashMap<&'a str, Option<usize>>,
    enclosing: HashMap<usize, usize>,
    bases: HashMap<usize, Option<&'a str>>,
    // A qualified definition with an unresolved owner stops lexical lookup.
    definitions: HashMap<usize, Option<usize>>,
    namespaces: HashMap<(usize, &'a str), Option<usize>>,
    namespace_blocks: HashMap<usize, usize>,
    // Persistent directives by origin, including implicit inline and unnamed ones.
    exports: HashMap<usize, Vec<(usize, Option<usize>)>>,
    // All directives by the common ancestor used for unqualified lookup.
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
    let mut outer = parents.iter().rev().copied().take(256);
    while let Some(n) = outer.next() {
        match n.kind() {
            "parameter_declaration"
            | "optional_parameter_declaration"
            | "variadic_parameter_declaration" => {
                if let Some(prototype) = cpp_prototype(outer.clone()) {
                    return Some(prototype.id());
                }
                parameter = true;
            }
            "template_template_parameter_declaration" if parameter => return Some(n.id()),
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

    // The definition's qualifier supplies the scopes missing from the syntax
    // tree. Search the function and its template heads before the owner.
    // An unresolved qualifier (e.g. Reader<T>) can hide class members,
    // so keep only the function and scopes inside it in that case.
    fn lexical_scope(&self, parents: &[Node<'_>]) -> Option<(usize, Option<usize>)> {
        if parents.len() > 256 {
            return None;
        }
        for (i, n) in parents.iter().enumerate().rev() {
            if let Some(owner) = self.definitions.get(&n.id()) {
                let mut start = i;
                while owner.is_some()
                    && start > 0
                    && parents[start - 1].kind() == "template_declaration"
                {
                    start -= 1;
                }
                return Some((start, *owner));
            }
            if matches!(n.kind(), "namespace_definition" | "translation_unit") {
                return Some((i + 1, Some(self.canonical(n.id()))));
            }
        }
        None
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
                    self.exports
                        .entry(outer)
                        .or_default()
                        .push((owner.start_byte(), Some(scope)));
                }
            }
            inline = false;
            outer = scope;
        }
    }

    // Only the first component is looked up lexically. Directives contribute
    // there at the common ancestor, while a qualified search follows the
    // namespace's own directives regardless of where that ancestor lies.
    fn namespace_member(
        &self,
        id: usize,
        name: &str,
        lexical: Option<usize>,
        pos: usize,
        allow_class: bool,
    ) -> Option<Option<usize>> {
        let direct = |scope| {
            if allow_class && let Some(entries) = self.names.get(&(scope, name)) {
                return Some(match entries.last()?.1 {
                    Binding::Tag(owner) if self.enclosing.contains_key(&owner) => Some(owner),
                    _ => None,
                });
            }
            // An inherited name could hide a namespace in the parent.
            if let Some(base) = self.bases.get(&scope)
                && *base != Some(name)
                && self.lookup(scope, name, pos).is_some()
            {
                return Some(None);
            }
            self.namespaces.get(&(scope, name)).copied()
        };
        let mut found = direct(id);
        let mut pending = Vec::new();
        let mut remaining = 256;
        if let Some(origin) = lexical {
            for directive in self.directives.get(&id).into_iter().flatten() {
                if remaining == 0 {
                    return Some(None);
                }
                remaining -= 1;
                if directive.active.contains(&pos)
                    && self.chain(origin).any(|n| n == directive.origin)
                {
                    let Some(target) = directive.target else {
                        return Some(None);
                    };
                    pending.push(target);
                }
            }
        } else {
            pending.push(id);
        }

        let mut visited = HashSet::new();
        while let Some(scope) = pending.pop() {
            if !visited.insert(scope) {
                continue;
            }
            if let Some(member) = direct(scope) {
                if found.is_some() && found != Some(member) {
                    return Some(None);
                }
                found = Some(member);
            }
            for &(start, target) in self.exports.get(&scope).into_iter().flatten() {
                if remaining == 0 {
                    return Some(None);
                }
                remaining -= 1;
                if start >= pos {
                    break;
                }
                let Some(target) = target else {
                    return Some(None);
                };
                // A transitive directive can move a name to another
                // common ancestor. Don't rank it at this level.
                if lexical.is_some() && !self.chain(target).any(|n| n == scope) {
                    return Some(None);
                }
                pending.push(target);
            }
        }
        found
    }

    // A function-like macro cannot expand immediately before ::, but
    // an object-like or conditional definition can change the path.
    fn uncertain_macro(&self, name: &str) -> bool {
        self.macros
            .get(name)
            .and_then(|changes| changes.last())
            .is_some_and(|change| matches!(change.binding, Some(Evidence::Unknown)))
    }

    fn qualified_target(&self, parents: &[Node<'_>], path: &'a str) -> Option<usize> {
        let site = parents.last()?;
        let member = |id, name: &str, origin| {
            if self.uncertain_macro(name) {
                return Some(None);
            }
            self.namespace_member(
                id,
                name,
                origin,
                site.start_byte(),
                site.kind() == "qualified_identifier",
            )
        };
        let mut components = path.split("::").map(str::trim);
        let first = components.next()?;
        let mut id = if first.is_empty() {
            parents.first()?.id()
        } else {
            let (start, scope) = self.lexical_scope(parents)?;
            let scope = scope?;
            parents[start..]
                .iter()
                .rev()
                .find_map(|node| {
                    // A dependent qualifier cannot be resolved by following
                    // a same-named namespace outside the template.
                    if matches!(node.kind(), "template_declaration" | "lambda_expression")
                        && self.names.contains_key(&(node.id(), first))
                    {
                        return Some(None);
                    }
                    member(node.id(), first, Some(scope))
                })
                .or_else(|| {
                    self.chain(scope)
                        .find_map(|id| member(id, first, Some(scope)))
                })??
        };
        for (i, name) in components.enumerate() {
            if i >= 256 || name.is_empty() {
                return None;
            }
            id = member(id, name, None)??;
        }
        Some(id)
    }

    // A namespace directive survives reopening, but contributes only inside
    // its origin. A block directive also expires at the closing brace.
    fn directive(&mut self, parents: &[Node<'_>], start: usize, target: Option<usize>) {
        let Some((_, Some(origin))) = self.lexical_scope(parents) else {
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
            self.exports
                .entry(origin)
                .or_default()
                .push((start, target));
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

    fn definition_owner(
        &self,
        function: Node<'_>,
        mut name: Node<'_>,
        parents: &[Node<'_>],
        source: &'a str,
    ) -> Option<usize> {
        let body = function.child_by_field_name("body")?;
        let close = body.child(body.child_count().checked_sub(1)? as u32)?;
        if close.kind() != "}" || close.is_missing() || name.has_error() {
            return None;
        }
        let start = name.start_byte();
        for _ in 0..256 {
            name = name.child_by_field_name("name")?;
            if name.kind() != "qualified_identifier" {
                let path = source[start..name.start_byte()]
                    .trim_end()
                    .strip_suffix("::")?;
                return self.qualified_target(parents, path);
            }
        }
        None
    }

    fn record_owner(&mut self, token: Node<'_>, parents: &[Node<'_>], source: &'a str) {
        let Some(parent) = parents.last() else { return };
        // Resolve the entire qualifier once, at the first :: of the
        // declarator. A qualified return type or parameter is not an owner.
        if token.kind() == "::" && parent.kind() == "qualified_identifier" {
            let mut outer = &parents[..parents.len() - 1];
            while let Some((n, rest)) = outer.split_last() {
                match n.kind() {
                    "function_declarator"
                    | "pointer_declarator"
                    | "reference_declarator"
                    | "parenthesized_declarator" => outer = rest,
                    "function_definition" if outer.len() + 1 < parents.len() => {
                        let owner = self.definition_owner(*n, *parent, parents, source);
                        self.definitions.insert(n.id(), owner);
                        break;
                    }
                    _ => break,
                }
            }
            return;
        }
        if token.kind() == "{"
            && matches!(parent.kind(), "field_declaration_list" | "declaration_list")
            && let [enclosing @ .., owner, _] = parents
            && (class(owner.kind()) || owner.kind() == "namespace_definition")
            && enclosing.len() <= 256
        {
            if owner.kind() == "namespace_definition" {
                if let Some((_, Some(outer))) = self.lexical_scope(enclosing) {
                    self.record_namespace(*owner, outer, source);
                }
                return;
            }
            let Some(name) = owner.child_by_field_name("name") else {
                return;
            };
            if let Some(outer) = enclosing.iter().rev().find(|n| {
                class(n.kind()) || matches!(n.kind(), "namespace_definition" | "translation_unit")
            }) {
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

    pub(super) fn record(
        &mut self,
        token: Node<'_>,
        parents: &[Node<'_>],
        source: &'a str,
        typedefs: &HashMap<usize, usize>,
    ) {
        if matches!(token.kind(), "{" | ":" | "::") && parents.len() <= 256 {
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
        if matches!(parent.kind(), "preproc_function_def" | "preproc_def")
            && parent.child_by_field_name("name") == Some(token)
        {
            self.macros.entry(text).or_default().push(MacroChange::new(
                token,
                parents,
                Some(if parent.kind() == "preproc_def" {
                    Evidence::Unknown
                } else {
                    Evidence::Value
                }),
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
                    | "attributed_declarator"
                    | "reference_declarator"
                    | "parenthesized_declarator"
                    | "function_declarator"
                    | "array_declarator"
                    | "variadic_declarator"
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
                    && (decl.kind() != "optional_type_parameter_declaration"
                        || decl.child_by_field_name("name") == Some(token)) =>
            {
                // Parameters inside a template-template parameter end at
                // its own list, even when the outer template uses the name.
                if let Some([template, _]) = enclosing
                    .windows(2)
                    .rev()
                    .find(|pair| pair[1].kind() == "template_parameter_list")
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
            "type_definition" | "declaration" | "field_declaration"
                if (decl.kind() == "type_definition"
                    || typedefs.contains_key(&decl.start_byte()))
                    && decl.child_by_field_name("type") != Some(token) =>
            {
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
                Some(owner) if !decl.has_error() && !self.uncertain_macro(text) => {
                    let qualifier = &source[owner.byte_range()];
                    let qualified = parents[outer.len()];
                    let path = source[qualified.start_byte()..token.start_byte()]
                        .trim_end()
                        .strip_suffix("::")
                        .unwrap_or(qualifier);
                    // Freeze the answer here. A later, file-wide search by
                    // short name could bypass a hidden or ambiguous qualifier.
                    Binding::Direct(
                        self.qualified_target(parents, path)
                            .and_then(|id| self.lookup(id, text, token.start_byte()))
                            .unwrap_or(Evidence::Unknown),
                    )
                }
                _ => Binding::Direct(Evidence::Unknown),
            },
            _ if token.kind() == "type_identifier" || parent.kind() == "qualified_identifier" => {
                return;
            }
            "lambda_capture_initializer" if decl.child_by_field_name("left") == Some(token) => {
                Binding::Direct(Evidence::Value)
            }
            "init_declarator"
            | "parameter_declaration"
            | "optional_parameter_declaration"
            | "variadic_parameter_declaration"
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
            if entries.is_empty()
                || !matches!(binding, Binding::Tag(_))
                || (decl.child_by_field_name("body").is_some()
                    && matches!(entries.last(), Some((_, Binding::Tag(_)))))
            {
                entries.push((token.start_byte(), binding));
            }
        }
    }

    // Follow only simple, unique in-file bases. Cap malformed cycles.
    fn lookup(&self, mut id: usize, name: &str, mut pos: usize) -> Option<Evidence> {
        for _ in 0..16 {
            let binding = self.names.get(&(id, name)).and_then(|entries| {
                let end = entries.partition_point(|(start, _)| *start < pos);
                entries[..end].last().map(|(_, b)| *b)
            });
            let owner = match binding {
                Some(Binding::Tag(_)) => return Some(Evidence::Type),
                Some(Binding::Direct(evidence)) => return Some(evidence),
                None => match self.bases.get(&id) {
                    Some(Some(base)) => base,
                    Some(None) => return Some(Evidence::Unknown),
                    None => return None,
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
                .exports
                .get(&target)
                .and_then(|entries| entries.first())
                .is_some_and(|(start, _)| *start < pos)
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
        let Some((start, owner)) = self.lexical_scope(parents) else {
            return Evidence::Unknown;
        };
        for n in parents[start..].iter().rev() {
            let at = if class(n.kind()) { usize::MAX } else { pos };
            if let Some(result) = self.lookup(n.id(), name, at) {
                return result;
            }
        }
        owner
            .and_then(|id| self.owner_lookup(id, name, pos))
            .unwrap_or(Evidence::Unknown)
    }
}
