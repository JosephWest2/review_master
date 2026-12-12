//! The JavaScript query guards some built-ins with `#is-not? local`.
//! A binding masks that capture throughout its scope, even before the
//! declaration. Keep the normal variable/function capture underneath it.
use super::*;
use std::{collections::HashMap, ops::Range};
use tree_sitter::Node;

#[derive(Default)]
pub(super) struct Locals<'s> {
    // None suppresses every guarded name in a range.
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
                if let Some(scope) = &context.pattern
                    && matches!(
                        node.kind(),
                        "identifier" | "type_identifier" | "shorthand_property_identifier_pattern"
                    )
                {
                    let name = &source[node.byte_range()];
                    locals.bind((!name.contains('\\')).then_some(name), scope.clone());
                }
                // Re-exported names belong to the source module. They
                // neither refer to globals nor bind names in this file.
                if matches!(node.kind(), "export_clause" | "namespace_export")
                    && parent.node.child_by_field_name("source").is_some()
                {
                    locals.bind(None, node.byte_range());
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
    pattern: Option<Range<usize>>,
}

impl<'t> Context<'t> {
    fn child(&self, node: Node<'t>, field: Option<&str>) -> Self {
        let parent = self.node;
        let pattern = match (parent.kind(), field) {
            ("variable_declaration", _) => Some(self.function.byte_range()),
            ("variable_declarator", Some("name")) => Some(
                self.pattern
                    .clone()
                    .unwrap_or_else(|| self.block.byte_range()),
            ),
            ("for_in_statement", Some("left")) => parent.child_by_field_name("kind").map(|kind| {
                if kind.kind() == "var" {
                    self.function.byte_range()
                } else {
                    self.block.byte_range()
                }
            }),
            // TypeScript parses "using" as an anonymous token on the
            // assignment. Only the first declarator in a list has it.
            ("expression_statement", _) | ("for_statement", Some("initializer"))
                if node.kind() == "sequence_expression" && starts_using_list(node) =>
            {
                Some(self.block.byte_range())
            }
            ("sequence_expression", _) if node.kind() == "assignment_expression" => {
                self.pattern.clone()
            }
            ("assignment_expression", Some("left")) if has_using(parent) => {
                Some(self.block.byte_range())
            }
            // Parameters cover defaults and the body, after any computed name.
            (_, Some("parameters")) | ("arrow_function" | "catch_clause", Some("parameter")) => {
                Some(node.start_byte()..parent.end_byte())
            }
            ("formal_parameters", _)
            | ("required_parameter" | "optional_parameter", Some("name" | "pattern"))
            | ("array_pattern" | "object_pattern" | "rest_pattern", _)
            | ("pair_pattern", Some("value"))
            | (
                "assignment_expression" | "assignment_pattern" | "object_assignment_pattern",
                Some("left"),
            ) => self.pattern.clone(),
            ("import_clause" | "namespace_import" | "import_require_clause", _) => {
                Some(self.block.byte_range())
            }
            // The imported spelling is not a global reference. Only its
            // alias introduces a binding in the surrounding scope.
            ("import_specifier", Some("name")) if parent.child_by_field_name("alias").is_some() => {
                Some(node.byte_range())
            }
            ("import_specifier", _) => Some(self.block.byte_range()),
            ("import_alias", _) if parent.named_child(0) == Some(node) => {
                Some(self.block.byte_range())
            }
            ("export_specifier", Some("alias")) => Some(node.byte_range()),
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
            ) => Some(self.block.byte_range()),
            ("function_expression" | "generator_function" | "class", Some("name")) => {
                Some(parent.byte_range())
            }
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

fn has_using(assignment: Node<'_>) -> bool {
    assignment.child(0).is_some_and(|n| n.kind() == "using")
}

fn starts_using_list(sequence: Node<'_>) -> bool {
    let Some(mut first) = sequence.child(0) else {
        return false;
    };
    if first.kind() == "await_expression" {
        let mut cursor = first.walk();
        let Some(expr) = first.named_children(&mut cursor).find(|n| !n.is_extra()) else {
            return false;
        };
        first = expr;
    }
    first.kind() == "assignment_expression" && has_using(first)
}
