//! The JavaScript query guards some built-ins with `#is-not? local`.
//! A binding masks that capture throughout its scope, even before the
//! declaration. Keep the normal variable/function capture underneath it.
use super::*;
use std::{collections::HashMap, ops::Range};
use tree_sitter::Node;

#[derive(Default)]
pub(super) struct Locals<'s> {
    // None masks all guarded names where the binding is uncertain.
    spans: HashMap<Option<&'s str>, Vec<Range<usize>>>,
}

impl<'s> Locals<'s> {
    pub(super) fn contains(&self, name: &str, byte: usize) -> bool {
        [Some(name), None].iter().any(|key| {
            self.spans.get(key).is_some_and(|ranges| {
                let i = ranges.partition_point(|r| r.end <= byte);
                ranges.get(i).is_some_and(|r| r.contains(&byte))
            })
        })
    }

    fn bind(&mut self, name: Option<&'s str>, scope: Range<usize>) {
        let ranges = self.spans.entry(name).or_default();
        // Definitions arrive in source order. Overlapping scopes nest: a
        // later declaration in an outer scope subsumes the inner ones.
        while let Some(last) = ranges.last() {
            if last.end <= scope.start {
                break;
            }
            if last.start <= scope.start && last.end >= scope.end {
                return;
            }
            ranges.pop();
        }
        ranges.push(scope);
    }

    pub(super) fn collect(tree: &Tree, source: &'s str, deadline: Instant) -> Result<Self, Limit> {
        let mut locals = Self::default();
        let root = tree.root_node();
        if root.has_error() {
            locals.bind(None, root.byte_range());
            return Ok(locals);
        }
        let mut cursor = root.walk();
        let mut stack = vec![Context {
            node: root,
            block: root,
            function: root,
            pattern: None,
        }];
        // Walk once without recursion. Only follow binding fields through
        // patterns: keys, initializers and computed expressions are uses.
        loop {
            if Instant::now() >= deadline {
                return Err(Limit::Timeout);
            }
            let node = cursor.node();
            if node.is_named() {
                let parent = stack.last().unwrap();
                let context = parent.child(node, cursor.field_name());
                if let Some(scope) = context.pattern
                    && matches!(
                        node.kind(),
                        "identifier" | "type_identifier" | "shorthand_property_identifier_pattern"
                    )
                {
                    let name = &source[node.byte_range()];
                    locals.bind((!name.contains('\\')).then_some(name), scope.byte_range());
                }
                if node.kind() == "with_statement"
                    && let Some(body) = node.child_by_field_name("body")
                {
                    locals.bind(None, body.byte_range());
                }
                if cursor.goto_first_child() {
                    stack.push(context);
                    continue;
                }
            }
            while !cursor.goto_next_sibling() {
                if !cursor.goto_parent() {
                    return Ok(locals);
                }
                stack.pop();
            }
        }
    }
}

struct Context<'t> {
    node: Node<'t>,
    block: Node<'t>,
    function: Node<'t>,
    pattern: Option<Node<'t>>,
}

impl<'t> Context<'t> {
    fn child(&self, node: Node<'t>, field: Option<&str>) -> Self {
        let parent = self.node;
        let pattern = match (parent.kind(), field) {
            ("variable_declaration", _) => Some(self.function),
            ("variable_declarator", Some("name")) => Some(self.pattern.unwrap_or(self.block)),
            ("for_in_statement", Some("left")) => parent.child_by_field_name("kind").map(|kind| {
                if kind.kind() == "var" {
                    self.function
                } else {
                    self.block
                }
            }),
            // Parameters cover the function, including other defaults.
            // A body-local 'var' does not cover the parameter list.
            (_, Some("parameters")) | ("arrow_function" | "catch_clause", Some("parameter")) => {
                Some(parent)
            }
            ("formal_parameters", _)
            | ("required_parameter" | "optional_parameter", Some("name" | "pattern"))
            | ("array_pattern" | "object_pattern" | "rest_pattern", _)
            | ("pair_pattern", Some("value"))
            | ("assignment_pattern" | "object_assignment_pattern", Some("left")) => self.pattern,
            ("import_clause" | "namespace_import" | "import_require_clause", _) => Some(self.block),
            // The imported spelling is not a global reference. Only its
            // alias introduces a binding in the surrounding scope.
            ("import_specifier", Some("name")) if parent.child_by_field_name("alias").is_some() => {
                Some(node)
            }
            ("import_specifier", _) => Some(self.block),
            ("import_alias", _) if parent.named_child(0) == Some(node) => Some(self.block),
            ("export_specifier", Some("alias")) => Some(node),
            (
                "function_declaration"
                | "generator_function_declaration"
                | "function_signature"
                | "class_declaration"
                | "abstract_class_declaration"
                | "enum_declaration"
                | "internal_module"
                | "module",
                Some("name"),
            ) => Some(self.block),
            ("function_expression" | "generator_function" | "class", Some("name")) => Some(parent),
            _ => None,
        };
        let block = match node.kind() {
            "statement_block" | "switch_body" | "for_statement" | "for_in_statement"
            | "catch_clause" => node,
            _ => self.block,
        };
        let function = match parent.kind() {
            "function_declaration"
            | "generator_function_declaration"
            | "function_expression"
            | "generator_function"
            | "arrow_function"
            | "method_definition"
            | "class_static_block"
            | "internal_module"
            | "module"
                if node.kind() == "statement_block" =>
            {
                node
            }
            _ => self.function,
        };
        Self {
            node,
            pattern,
            block,
            function,
        }
    }
}
