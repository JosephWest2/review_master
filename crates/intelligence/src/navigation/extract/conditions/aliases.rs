use super::*;

#[derive(Clone, Copy)]
pub(super) enum Evidence {
    Type,
    Value,
    Unknown,
}

#[derive(Clone, Copy)]
enum Binding<'a> {
    Direct(Evidence),
    Import(&'a str),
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
    macros: HashMap<&'a str, usize>,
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
        if !matches!(
            token.kind(),
            "identifier" | "field_identifier" | "type_identifier"
        ) {
            return;
        }
        if parent.kind() == "preproc_function_def"
            && parent.child_by_field_name("name") == Some(token)
        {
            self.macros.entry(text).or_insert(token.start_byte());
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
            "alias_declaration" if decl.child_by_field_name("name") == Some(token) => {
                Binding::Direct(Evidence::Type)
            }
            "type_definition" if decl.child_by_field_name("type") != Some(token) => {
                Binding::Direct(Evidence::Type)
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
        if let Some(owner) = scope(if decl.kind() == "function_definition" {
            enclosing
        } else {
            parents
        }) {
            self.names
                .entry((owner, text))
                .or_default()
                .push((token.start_byte(), binding));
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

    pub(super) fn evidence(&self, source: &str, token: Node<'_>, parents: &[Node<'_>]) -> Evidence {
        let name = &source[token.byte_range()];
        let pos = token.start_byte();
        if self.macros.get(name).is_some_and(|start| *start < pos) {
            return Evidence::Value;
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
            if let Some(result) = self.lookup(n.id(), name, at) {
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
                    if let Some(result) = self.lookup(scope, name, usize::MAX) {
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
