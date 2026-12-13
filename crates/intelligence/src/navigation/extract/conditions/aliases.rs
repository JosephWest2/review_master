use super::*;

#[derive(Clone, Copy)]
pub(super) enum Evidence {
    Type,
    Value,
    Unknown,
}

#[derive(Clone, Copy)]
enum Binding<'a> {
    Tag,
    Direct(Evidence),
    Import(&'a str),
}

struct Directive {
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
    partial_namespaces: HashSet<usize>,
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
    fn namespace(&mut self, scope: usize, name: &'a str, target: Option<usize>) {
        self.namespaces
            .entry((scope, name))
            .and_modify(|previous| {
                if let Some(id) = previous.take() {
                    self.partial_namespaces.insert(id);
                }
            })
            .or_insert(target);
    }

    // A directive is active only in its lexical scope. Its names participate
    // at the nearest namespace enclosing both the directive and its target,
    // after local variables, template parameters and class members.
    fn directive(&mut self, parents: &[Node<'_>], start: usize, target: Option<usize>) {
        let Some(end) = parents.iter().rev().find(|n| {
            matches!(
                n.kind(),
                "compound_statement" | "namespace_definition" | "translation_unit"
            )
        }) else {
            return;
        };
        // Looking into a nominated namespace is a single hop. An import
        // there may contribute even if its common ancestor is elsewhere.
        if end.kind() == "namespace_definition" {
            self.partial_namespaces.insert(end.id());
        }
        let mut common = target.and_then(|id| self.enclosing.get(&id)).copied();
        if target.is_none() {
            // A missing or qualified owner might already contribute here.
            common = parents
                .iter()
                .rev()
                .find(|n| n.kind() == "namespace_definition")
                .map(Node::id);
        }
        while let Some(id) = common {
            if parents.iter().any(|n| n.id() == id) {
                break;
            }
            common = self.enclosing.get(&id).copied();
        }
        let owner = common.unwrap_or_else(|| parents[0].id());
        // Out-of-line methods can look back into their class's namespace.
        let until = if owner == end.id() {
            usize::MAX
        } else {
            end.end_byte()
        };
        self.directives.entry(owner).or_default().push(Directive {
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
            && let Some(name) = owner.child_by_field_name("name")
        {
            if let Some(outer) = enclosing
                .iter()
                .rev()
                .take(256)
                .find(|n| class(n.kind()) || n.kind() == "namespace_definition")
            {
                self.enclosing.insert(owner.id(), outer.id());
            }
            if owner.kind() == "namespace_definition"
                && enclosing.len() <= 256
                && let Some(id) = scope(enclosing)
            {
                self.namespace(id, &source[name.byte_range()], Some(owner.id()));
                if owner.child(0).is_some_and(|n| n.kind() == "inline") {
                    self.directive(enclosing, token.start_byte(), Some(owner.id()));
                }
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
                .and_then(|n| {
                    parents.iter().rev().find_map(|owner| {
                        self.namespaces
                            .get(&(owner.id(), &source[n.byte_range()]))
                            .copied()
                    })
                })
                .flatten();
            if parent.kind() == "using_declaration" {
                self.directive(parents, token.start_byte(), target);
            } else if let Some(alias) = parent.child_by_field_name("name")
                && let Some(id) = scope(parents)
            {
                self.namespace(id, &source[alias.byte_range()], target);
            }
            return;
        }
        if token.kind() == "preproc_arg"
            && parent.kind() == "preproc_call"
            && let Some(directive) = parent.child_by_field_name("directive")
            && source[directive.byte_range()]
                .strip_prefix('#')
                .is_some_and(|s| s.trim() == "undef")
            && let Some(name) = text.split_whitespace().next()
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
                Binding::Tag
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
                Some(owner) if !decl.has_error() => Binding::Import(&source[owner.byte_range()]),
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
            if decl.kind() == "function_definition" || matches!(binding, Binding::Tag) {
                enclosing
            } else {
                parents
            },
        ) {
            let entries = self.names.entry((owner, text)).or_default();
            // A value hides a tag in the same scope, in either order.
            if entries.is_empty() || !matches!(binding, Binding::Tag) {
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
                Some(Binding::Tag) => return Some(Evidence::Type),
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

    fn namespace_lookup(&self, id: usize, name: &str, pos: usize) -> Option<Evidence> {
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
            if !directive.active.contains(&pos) {
                continue;
            }
            let Some(target) = directive.target else {
                return Some(Evidence::Unknown);
            };
            if self.partial_namespaces.contains(&target) {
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
            let at = if class(n.kind()) { usize::MAX } else { pos };
            if let Some(result) = self.namespace_lookup(n.id(), name, at) {
                return result;
            }
            // An earlier block of a reopened namespace can hide an
            // enclosing alias even if this block has no declaration.
            if n.kind() == "namespace_definition"
                && let Some(ns) = n.child_by_field_name("name")
                && matches!(self.owners.get(&source[ns.byte_range()]), Some(None))
            {
                return Evidence::Unknown;
            }
            if let Some(owner) = self.methods.get(&n.id()) {
                let Some(Some(id)) = self.owners.get(owner) else {
                    return Evidence::Unknown;
                };
                // An out-of-line definition also sees enclosing classes.
                let mut scope = *id;
                loop {
                    if let Some(result) = self.namespace_lookup(scope, name, pos) {
                        return result;
                    }
                    let Some(outer) = self.enclosing.get(&scope) else {
                        break;
                    };
                    scope = *outer;
                }
            }
        }
        Evidence::Unknown
    }
}
