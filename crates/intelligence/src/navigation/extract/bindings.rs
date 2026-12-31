//! Identify declaration edges, then compute the enclosing visibility region.
use super::*;
impl<'t, 's> Site<'_, 't, 's> {
    // In an is-expression the grammar parses `is var (x, y)` as
    // an invocation. Only plain tuple elements are designations.
    fn csharp_var_tuple(&self) -> bool {
        for edge in self.ancestors.iter().rev() {
            match edge.node.kind() {
                "argument" | "tuple_expression" | "argument_list" => {}
                "invocation_expression" => {
                    return edge
                        .node
                        .child_by_field_name("function")
                        .filter(|f| f.kind() == "is_expression")
                        .and_then(|f| f.child_by_field_name("right"))
                        .is_some_and(|t| t.kind() == "implicit_type");
                }
                _ => break,
            }
        }
        false
    }

    // An if condition declares into the surrounding block. A guard
    // returning early can leave the name usable after the statement.
    fn csharp_local_scope(&self) -> std::ops::Range<u32> {
        let mut child = self.node;
        let mut field = self.field;
        for edge in self.ancestors.iter().rev() {
            let node = edge.node;
            match node.kind() {
                "foreach_statement" if field == "left" => {
                    return node.child_by_field_name("body").map_or(0..0, range);
                }
                "if_statement" if matches!(field, "consequence" | "alternative") => {
                    return range(child);
                }
                // The grammar leaves the embedded statement of lock and fixed
                // unnamed. The lock expression itself declares into the outer block.
                "lock_statement" | "fixed_statement" if child.kind().ends_with("_statement") => {
                    return range(child);
                }
                "foreach_statement" | "while_statement" | "do_statement" | "for_statement"
                | "using_statement"
                    if field == "body" =>
                {
                    return range(child);
                }
                // Case patterns and guards belong to their section. Statements
                // directly under a label share the surrounding switch block.
                "switch_section" if child.kind().ends_with("_statement") => {}
                "switch_body"
                | "block"
                | "property_declaration"
                | "foreach_statement"
                | "switch_section"
                | "switch_expression_arm"
                | "catch_clause"
                | "for_statement"
                | "while_statement"
                | "do_statement"
                | "using_statement"
                | "fixed_statement"
                | "arrow_expression_clause"
                | "anonymous_method_expression"
                | "accessor_declaration"
                | "compilation_unit" => return range(node),
                // The initial source and each join source are evaluated
                // outside the query lambdas. Other expressions have their
                // own scope, including each side of a join key.
                "group_clause" | "order_by_clause" => return range(child),
                "from_clause" if node.prev_named_sibling().is_some() => return range(node),
                "join_clause"
                    if node
                        .children(&mut node.walk())
                        .take_while(|part| part.start_byte() < child.start_byte())
                        .any(|part| part.kind() == "on") =>
                {
                    return range(child);
                }
                "query_expression" if !matches!(child.kind(), "from_clause" | "join_clause") => {
                    return range(child);
                }
                k if function(k) => return range(node),
                "variable_declaration"
                    if node.parent().is_some_and(|p| {
                        matches!(p.kind(), "field_declaration" | "event_field_declaration")
                    }) =>
                {
                    return range(child);
                }
                _ => {}
            }
            field = edge.field;
            child = node;
        }
        0..0
    }

    // Track the truth value that guarantees a match. Only a short-circuit
    // operand evaluated on that path, and the matching branch, see the name.
    /// One scope per case of the type switch that this name is the alias
    /// of: from the case's colon, so that a declaration in the body is
    /// nearer, to the end of the case.
    pub(super) fn go_type_case_scopes(&self) -> Vec<std::ops::Range<u32>> {
        let [.., statement, alias] = self.ancestors else {
            return Vec::new();
        };
        if self.grammar != Grammar::Go
            || alias.field != "alias"
            || statement.node.kind() != "type_switch_statement"
        {
            return Vec::new();
        }
        let p = statement.node;
        p.named_children(&mut p.walk())
            .filter(|case| go_case(case.kind()))
            .filter_map(|case| {
                let colon = case.children(&mut case.walk()).find(|c| c.kind() == ":")?;
                Some(colon.start_byte() as u32..case.end_byte() as u32)
            })
            .collect()
    }

    /// Whether a `:=` in `scope` assigns to `n`, because the same scope has it
    /// already. The parameters of a function are in the scope of its body, and
    /// what the head of a case declares is in the scope of its statements.
    /// `outer` is what the `:=` is in.
    fn go_assigns(
        n: &Occurrence,
        scope: &std::ops::Range<u32>,
        outer: &[Edge<'_>],
        out: &Symbols,
    ) -> bool {
        // What error recovery leaves at file level assigns to nothing.
        if !outer.iter().any(|e| function(e.node.kind())) {
            return false;
        }
        // A label can stand before the `:=`.
        let labeled = |e: &&Edge<'_>| e.node.kind() == "labeled_statement";
        let case = outer.iter().rev().skip_while(labeled).nth(1);
        let case = case.filter(|e| go_case(e.node.kind()));
        let case = case.map(|e| e.node.end_byte() as u32);
        // Generated code can declare a name in tens of thousands of blocks.
        let mut defs = (out.definitions.get(&n.name).into_iter().flatten().rev()).take(1000);
        defs.any(|d| match d.kind {
            Kind::Parameter => d.hidden.end == scope.start,
            Kind::Variable => d.scope == *scope || case == Some(d.scope.end),
            _ => false,
        })
    }

    fn java_pattern_scope(
        &self,
        i: usize,
        uncertain_from: &mut u32,
    ) -> (std::ops::Range<u32>, std::ops::Range<u32>) {
        let mut scope = range(self.node);
        let mut gap = 0..0;
        let mut positive = true;
        for j in (0..i).rev() {
            let node = self.ancestors[j].node;
            let field = self.ancestors[j + 1].field;
            match node.kind() {
                "record_pattern_body"
                | "record_pattern"
                | "pattern"
                | "instanceof_expression"
                | "switch_label"
                | "parenthesized_expression" => {}
                "switch_rule" | "switch_block_statement_group" => {
                    scope.end = range(node).end;
                    break;
                }
                "guard" if positive => {}
                "unary_expression" if field_text(node, "operator", self.source) == Some("!") => {
                    positive = !positive;
                }
                "binary_expression"
                    if field_text(node, "operator", self.source)
                        == Some(if positive { "&&" } else { "||" }) =>
                {
                    if field == "left" {
                        scope.end = range(node).end;
                    }
                }
                "if_statement" | "ternary_expression" if field == "condition" => {
                    let yes = node.child_by_field_name("consequence");
                    let no = node.child_by_field_name("alternative");
                    let (matched, other) = if positive { (yes, no) } else { (no, yes) };
                    if let Some(branch) = matched {
                        scope.end = range(branch).end;
                    }
                    if let Some(other) = other {
                        gap = range(other);
                        if node.kind() == "if_statement" {
                            java_after_guard(node, other, &mut scope, uncertain_from);
                        }
                    }
                    break;
                }
                "while_statement" | "for_statement" | "do_statement" if field == "condition" => {
                    if positive && node.kind() != "do_statement" {
                        scope.end = range(node).end;
                    } else if !positive && let Some(body) = node.child_by_field_name("body") {
                        gap = range(self.ancestors[j + 1].node).end..range(node).end;
                        java_after_guard(node, body, &mut scope, uncertain_from);
                    }
                    break;
                }
                _ => break,
            }
        }
        (scope, gap)
    }

    /// The declaration that a Java, C++, Go or Python type parameter belongs
    /// to, when this name declares one. Rust, TypeScript and C# name theirs
    /// in a `name` field.
    fn type_parameter_item(&self, i: usize) -> Option<Node<'t>> {
        use Grammar::*;
        let up = |j: usize| self.ancestors.get(i.checked_sub(j)?).map(|e| e.node);
        match (self.grammar, up(0)?.kind()) {
            (Typescript | Tsx, "mapped_type_clause") if self.field == "name" => up(1),
            // Only the true branch sees a name introduced by `infer`.
            (Typescript | Tsx, "infer_type") if up(0)?.named_child(0) == Some(self.node) => self
                .ancestors[..i]
                .iter()
                .rev()
                .find(|e| e.node.kind() == "conditional_type")?
                .node
                .child_by_field_name("consequence"),
            (Java, "type_parameter") if self.node.kind() == "type_identifier" => up(2),
            // `class T`, `class... T` and `class T = int`, but not the default.
            (Cpp, "type_parameter_declaration" | "variadic_type_parameter_declaration")
            | (Cpp, "optional_type_parameter_declaration")
                if self.node.kind() == "type_identifier" && self.field != "default_type" =>
            {
                // A template template parameter belongs to the outer list.
                let list = (1..=2)
                    .find(|&j| up(j).is_some_and(|l| l.kind() == "template_parameter_list"))?;
                // An unexpanded macro can stretch a template over the next
                // one, so only a template that parsed cleanly is trusted.
                up(list + 1).filter(|t| !t.has_error())
            }
            (Go, "type_parameter_declaration") if self.field == "name" => up(2),
            // `func (b *Box[T]) Get() T` declares the method's own T.
            (Go, "type_elem") => {
                let mut j = 1;
                for kind in [
                    "type_arguments",
                    "generic_type",
                    "pointer_type",
                    "parameter_declaration",
                ] {
                    if up(j)?.kind() == kind {
                        j += 1;
                    } else if kind != "pointer_type" {
                        return None;
                    }
                }
                let receiver = &self.ancestors[i - j];
                (receiver.field == "receiver").then(|| up(j + 1)).flatten()
            }
            (Python, "type" | "splat_type" | "list_splat" | "ERROR") => {
                let list = self
                    .ancestors
                    .iter()
                    .rposition(|e| e.node.kind() == "type_parameter")?;
                let param = self.ancestors.get(list + 1)?.node;
                let list_node = self.ancestors[list].node;
                if list_node.has_error() {
                    // tree-sitter-python has no PEP 696 yet (upstream pull request
                    // 346); remove this when it reads defaults. It reads a default,
                    // `[T = int]`, as an error, so the list is read as text: a parameter is a name after `[`
                    // or a top-level `,` (and `*` or `**`), before `:`, `=`,
                    // `,` or `]`. A string or comment there declares nothing.
                    let before = &self.source[list_node.start_byte()..self.node.start_byte()];
                    let after = self.source[self.node.end_byte()..].trim_start();
                    let open = before.matches(['[', '(', '{']).count();
                    let lead = before.trim_end().trim_end_matches('*').trim_end();
                    if open != before.matches([']', ')', '}']).count() + 1
                        || before.contains(['"', '\'', '#'])
                        || !lead.ends_with(['[', ','])
                        || !after.starts_with([':', '=', ',', ']'])
                    {
                        return None;
                    }
                } else if param.start_byte() != self.python_parameter_start() {
                    return None;
                }
                let owner = &self.ancestors[list - 1];
                match owner.node.kind() {
                    "function_definition" | "class_definition" => Some(owner.node),
                    // `type Alias[T] = …`
                    "generic_type" => {
                        let alias = self.ancestors.get(list.checked_sub(3)?)?;
                        (alias.node.kind() == "type_alias_statement"
                            && self.ancestors[list - 2].field == "left")
                            .then_some(alias.node)
                    }
                    _ => None,
                }
            }
            _ => None,
        }
    }

    fn declarator(&self, n: &Occurrence) -> Option<(usize, Kind)> {
        use Kind::*;
        let g = self.grammar;
        let mut i = self.ancestors.len().checked_sub(1)?;
        let mut field = self.field;
        let mut p = self.ancestors[i].node;
        // Either name of `namespace a.b`.
        if resolve::family(g) == Grammar::Typescript
            && dotted(p.kind())
            && let Some(i) = self.ancestors.iter().rposition(|e| !dotted(e.node.kind()))
            && matches!(self.ancestors[i].node.kind(), "internal_module" | "module")
        {
            return Some((i, Module));
        }
        if g == Grammar::CSharp {
            match (p.kind(), field) {
                (
                    "declaration_expression"
                    | "declaration_pattern"
                    | "var_pattern"
                    | "recursive_pattern"
                    | "list_pattern"
                    | "parenthesized_variable_designation"
                    | "tuple_pattern",
                    "name",
                ) => {
                    return (&self.source[self.node.byte_range()] != "_").then_some((i, Variable));
                }
                ("argument", "") if self.csharp_var_tuple() => {
                    return (&self.source[self.node.byte_range()] != "_").then_some((i, Variable));
                }
                _ => {}
            }
        }
        // tree-sitter-go splits a list of ten or more names, reading the first
        // ones as unnamed parameters of a type. Go has no list that mixes
        // named and unnamed parameters, so where the last one has a name, so do they.
        if g == Grammar::Go
            && (p.kind(), field, self.node.kind())
                == ("parameter_declaration", "type", "type_identifier")
            && p.child_by_field_name("name").is_none()
            // A function type's names are declared in the enclosing function (#473).
            && p.parent()
                .filter(|list| list.parent().is_some_and(|o| o.kind() != "function_type"))
                .and_then(|list| list.named_child(list.named_child_count().checked_sub(1)? as u32))
                .is_some_and(|last| last.child_by_field_name("name").is_some())
        {
            return Some((i, Parameter));
        }
        // The grammar reads a variance modifier as the name and puts the
        // real name in an error node, inside or just after the parameter.
        if matches!(g, Grammar::Typescript | Grammar::Tsx)
            && (p.is_error() || p.kind() == "type_parameter")
        {
            let param = if p.is_error() {
                p.prev_named_sibling()
                    .filter(|s| s.kind() == "type_parameter")
                    .or_else(|| p.parent())
            } else {
                Some(p)
            };
            if let Some(param) = param.filter(|s| s.kind() == "type_parameter")
                && matches!(field_text(param, "name", self.source), Some("in" | "out"))
                && let Some(error) = param
                    .named_child(1)
                    .or_else(|| param.next_named_sibling())
                    .filter(Node::is_error)
                && let Some(name) =
                    error.named_child(error.named_child_count().checked_sub(1)? as u32)
            {
                return (name == self.node).then_some((i, Type));
            }
        }
        let mut callable = false;
        // Follow declarator and binding patterns only on their binding edge.
        while i > 0
            && match p.kind() {
                "parenthesized_declarator"
                | "variable_name"
                | "self_parameter"
                | "expression_list"
                | "tuple_pattern"
                | "list_pattern"
                | "pattern_list"
                | "object_pattern"
                | "array_pattern"
                | "rest_pattern"
                | "ref_pattern"
                | "mut_pattern"
                | "reference_declarator" => true,
                "attributed_declarator"
                | "structured_binding_declarator"
                | "variadic_declarator"
                    if g == Grammar::Cpp =>
                {
                    true
                }
                "list_splat_pattern"
                | "dictionary_splat_pattern"
                | "as_pattern_target"
                | "tuple"
                | "list"
                | "list_splat"
                | "parenthesized_expression"
                    if g == Grammar::Python =>
                {
                    true
                }
                "as_pattern" if g == Grammar::Python => field == "alias",
                "tuple_struct_pattern" | "struct_pattern" if g == Grammar::Rust => field != "type",
                "field_pattern" if g == Grammar::Rust => {
                    field == "pattern" || self.node.kind() == "shorthand_field_identifier"
                }
                "slice_pattern" | "reference_pattern" | "captured_pattern" | "or_pattern"
                    if g == Grammar::Rust =>
                {
                    true
                }
                "pair"
                    if g == Grammar::Php
                        && self.ancestors[i - 1].node.kind() == "foreach_statement" =>
                {
                    true
                }
                // `[$a, 'k' => $b] = …` and `list($a, $b) = …` bind each
                // element's value. A key before `=>` is read.
                // `foreach ($xs as &$x)` and `[&$x] = …` bind `$x`.
                "by_ref"
                    if g == Grammar::Php
                        && matches!(
                            self.ancestors[i - 1].node.kind(),
                            "foreach_statement" | "pair" | "list_literal"
                        ) =>
                {
                    true
                }
                "list_literal" if g == Grammar::Php => {
                    let element = self.ancestors.get(i + 1).map_or(self.node, |e| e.node);
                    element.next_sibling().is_none_or(|s| s.kind() != "=>")
                }
                "pair_pattern" => field == "value",
                "assignment_pattern" | "object_assignment_pattern" => field == "left",
                "function_declarator" if field == "declarator" => {
                    callable = true;
                    true
                }
                "pointer_declarator" | "array_declarator" | "init_declarator" => {
                    field == "declarator"
                }
                _ => false,
            }
        {
            field = self.ancestors[i].field;
            i -= 1;
            p = self.ancestors[i].node;
        }
        let k = p.kind();
        let kind = match (k, field) {
            // Also of an anonymous interface, which has no owner.
            ("method_elem", "name") => Method,
            ("function_definition", "declarator")
            | ("function_signature" | "method_signature" | "abstract_method_signature", "name") => {
                Function
            }
            (k, "name") if function(k) => Function,
            (
                "struct_specifier" | "union_specifier" | "enum_specifier" | "class_specifier",
                "name",
            ) if p.child_by_field_name("body").is_none() => return None,
            ("class", "name") if resolve::family(g) == Grammar::Typescript => Type,
            ("internal_module" | "module", "name") if resolve::family(g) == Grammar::Typescript => {
                Module
            }
            ("enum_body" | "enum_assignment", "name")
                if resolve::family(g) == Grammar::Typescript =>
            {
                Constant
            }
            (k, "name") if ty(k) => Type,
            (
                "type_alias_declaration"
                | "type_item"
                | "associated_type"
                | "alias_declaration"
                | "type_parameter",
                "name",
            )
            | ("type_definition", "declarator") => Type,
            _ if self.type_parameter_item(i).is_some() => Type,
            ("macro_definition" | "preproc_function_def" | "preproc_def", "name") => Macro,
            ("mod_item", "name") => Module,
            (
                "const_item"
                | "static_item"
                | "const_spec"
                | "enum_variant"
                | "enumerator"
                | "enum_constant"
                | "enum_member_declaration",
                "name",
            ) => Constant,
            ("declaration" | "field_declaration", "declarator")
                if self.typedefs.contains_key(&p.start_byte()) =>
            {
                Type
            }
            ("field_declaration", "name" | "declarator")
            | (
                "property_declaration"
                | "property_signature"
                | "public_field_definition"
                | "field_definition"
                | "property_element"
                | "property_promotion_parameter",
                "name" | "property",
            ) => Field,
            ("labeled_statement", "label") => Label,
            ("labeled_statement" | "named_label_statement", "")
                if p.named_child(0) == Some(self.node) && written_label(self.node) =>
            {
                Label
            }
            ("label", _)
                if g == Grammar::Rust
                    && !matches!(
                        self.ancestors[i - 1].node.kind(),
                        "break_expression" | "continue_expression"
                    ) =>
            {
                Label
            }
            ("lifetime", _)
                if g == Grammar::Rust
                    && matches!(
                        self.ancestors[i - 1].node.kind(),
                        "lifetime_parameter" | "for_lifetimes"
                    ) =>
            {
                Lifetime
            }
            (
                "parameters"
                | "formal_parameters"
                | "lambda_parameters"
                | "closure_parameters"
                | "inferred_parameters",
                _,
            )
            | ("arrow_function", "parameter")
            | (
                "parameter"
                | "formal_parameter"
                | "simple_parameter"
                | "required_parameter"
                | "optional_parameter"
                | "catch_formal_parameter"
                | "parameter_declaration"
                | "default_parameter"
                | "typed_default_parameter"
                | "catch_declaration",
                "name" | "pattern" | "declarator",
            )
            | ("typed_parameter", "") => Parameter,
            // The grammar puts a params parameter directly on the list.
            ("parameter_list", "name") if g == Grammar::CSharp => Parameter,
            ("optional_parameter_declaration" | "variadic_parameter_declaration", "declarator")
                if g == Grammar::Cpp =>
            {
                Parameter
            }
            ("variadic_parameter_declaration", "name") if g == Grammar::Go => Parameter,
            ("catch_clause", "parameter")
                if matches!(
                    g,
                    Grammar::Javascript | Grammar::Jsx | Grammar::Typescript | Grammar::Tsx
                ) =>
            {
                Parameter
            }
            ("let_condition", "pattern") | ("match_pattern", "") if g == Grammar::Rust => {
                // A bare path can also be a constant or unit variant (e.g. None).
                if n.name.starts_with(char::is_uppercase) {
                    return None;
                }
                Variable
            }
            ("for_in_clause", "left") | ("with_item" | "except_clause", "alias")
                if g == Grammar::Python =>
            {
                Variable
            }
            ("with_item" | "except_clause", "value")
                if g == Grammar::Python
                    && self
                        .ancestors
                        .get(i + 1)
                        .is_some_and(|e| e.node.kind() == "as_pattern") =>
            {
                Variable
            }
            ("type_switch_statement", "alias") if g == Grammar::Go => Variable,
            ("receive_statement" | "range_clause", "left")
                if g == Grammar::Go && p.children(&mut p.walk()).any(|c| c.kind() == ":=") =>
            {
                Variable
            }
            // Without `:=` they assign.
            ("range_clause", "left") => return None,
            ("resource" | "instanceof_expression", "name") if g == Grammar::Java => Variable,
            ("type_pattern" | "record_pattern_component", "")
                if g == Grammar::Java && self.node.kind() == "identifier" =>
            {
                Variable
            }
            ("for_range_loop", "declarator") if g == Grammar::Cpp => Variable,
            ("lambda_capture_initializer", "left") if g == Grammar::Cpp => Variable,
            // Recovery can leave a direct initializer looking like a simple
            // capture followed by a missing ']'. Keep both possible targets.
            ("lambda_capture_specifier", _)
                if g == Grammar::Cpp && p.has_error() && self.node.kind() == "identifier" =>
            {
                Variable
            }
            ("let_declaration" | "for_expression", "pattern")
            | ("var_spec" | "variable_declarator", "name")
            | ("short_var_declaration" | "for_statement" | "for_in_statement", "left")
            | ("enhanced_for_statement", "name")
            | ("foreach_statement", "left") => Variable,
            ("foreach_statement", "")
                if g == Grammar::Php
                    && p.named_child(0)
                        .is_some_and(|first| first.end_byte() <= self.node.start_byte()) =>
            {
                Variable
            }
            ("attribute", "attribute")
                if g == Grammar::Python
                    && self.ancestors[i].field == "left"
                    && self.ancestors[..i].last().is_some_and(|e| {
                        matches!(e.node.kind(), "assignment" | "augmented_assignment")
                    })
                    && n.receiver.as_deref() == Some("self") =>
            {
                Field
            }
            ("assignment", "left") | ("named_expression", "name") if g == Grammar::Python => {
                Variable
            }
            ("splat_pattern" | "as_pattern", "")
                if g == Grammar::Python
                    && self.ancestors[..i]
                        .iter()
                        .any(|e| e.node.kind() == "case_pattern") =>
            {
                Variable
            }
            // A single name in a case pattern captures the matched value.
            ("dotted_name", _)
                if g == Grammar::Python
                    && p.named_child_count() == 1
                    && self.ancestors[..i].last().is_some_and(|e| {
                        matches!(e.node.kind(), "case_pattern" | "keyword_pattern")
                    })
                    && &*n.name != "_" =>
            {
                Variable
            }
            ("delete_statement", _) if g == Grammar::Python => Variable,
            ("assignment_expression", "left") if g == Grammar::Php => Variable,
            ("catch_clause", "name") if g == Grammar::Php => Variable,
            // The name in `define('NAME', …)` (see `php_defined_name`).
            ("string" | "encapsed_string", _)
                if g == Grammar::Php && self.node.kind() == "string_content" =>
            {
                Constant
            }
            ("enum_case", "name") if g == Grammar::Php => Constant,
            // `const A = B;` declares only its first name.
            ("const_element", "") if g == Grammar::Php && p.named_child(0) == Some(self.node) => {
                Constant
            }
            ("declaration", "declarator") => {
                if callable {
                    Declaration
                } else {
                    Variable
                }
            }
            ("lambda_expression", "parameters") if matches!(g, Grammar::CSharp | Grammar::Java) => {
                Parameter
            }
            ("arrow_function", "parameters") => Parameter,
            ("pair", "key")
                if resolve::family(g) == Grammar::Typescript
                    && p.child_by_field_name("value").is_some_and(|v| {
                        matches!(
                            v.kind(),
                            "arrow_function" | "function_expression" | "generator_function"
                        )
                    }) =>
            {
                Field
            }
            ("member_expression", "property")
                if matches!(
                    g,
                    Grammar::Javascript | Grammar::Jsx | Grammar::Typescript | Grammar::Tsx
                ) && self.ancestors[i].field == "left"
                    // `this.m && this.m()` reads `this.m`.
                    && self.ancestors[i - 1].node.kind() != "binary_expression" =>
            {
                let obj = n.receiver.as_deref()?;
                if !matches!(obj, "exports" | "module.exports" | "this")
                    && !obj.ends_with(".prototype")
                    && !self.ancestors[..i].iter().rev().take(3).any(|e| {
                        e.node.kind() == "assignment_expression"
                            && e.node.child_by_field_name("right").is_some_and(|v| {
                                matches!(
                                    v.kind(),
                                    "function_expression"
                                        | "arrow_function"
                                        | "assignment_expression"
                                )
                            })
                    })
                {
                    return None;
                }
                if obj == "this" { Field } else { Function }
            }
            _ => return None,
        };
        Some((i, kind))
    }
    pub(super) fn binding(
        &self,
        n: &Occurrence,
        pool: &mut Pool<'s>,
        out: &mut Symbols,
        write_key: bool,
        binding_scope: Option<std::ops::Range<u32>>,
        namespaces: &mut Namespaces,
    ) -> Option<Definition> {
        use Kind::*;
        let (i, mut kind) = binding_scope
            .as_ref()
            .map(|_| (self.ancestors.len() - 1, Variable))
            .or_else(|| self.declarator(n))
            .or_else(|| write_key.then(|| (self.ancestors.len() - 1, Field)))?;
        let p = self.ancestors[i].node;
        let k = p.kind();
        let g = self.grammar;
        if g == Grammar::CSharp
            && k == "local_function_statement"
            && out.csharp.is_extension(n.byte)
        {
            kind = Method;
        }
        // A bare parameter sits directly on the lambda. Include that
        // function in the same scope walk used for a parameter list.
        let outer = if kind == Parameter && k == "lambda_expression" {
            &self.ancestors[..=i]
        } else {
            &self.ancestors[..i]
        };
        let js = resolve::family(g) == Grammar::Typescript;
        let js_variable = js && matches!(k, "variable_declarator" | "for_in_statement");
        // The namespace that `a.` in `namespace a.b` puts around `b`.
        let around = (js && kind == Module)
            .then(|| {
                let parts = namespace_parts(p);
                let own = parts.iter().position(|(name, _)| *name == self.node)?;
                parts.into_iter().nth(own.checked_sub(1)?)
            })
            .flatten();
        if !namespaces.owner.is_empty() && around.is_none() {
            namespaces.export(outer, &n.name);
        }
        let private_name =
            js && matches!(k, "function_expression" | "generator_function" | "class");
        let mut owner = outer
            .iter()
            .rev()
            .find_map(|e| {
                let c = container(g, e.node, self.source);
                // A Go field declared in a method is not its receiver's.
                match g == Grammar::Go && kind == Field && function(e.node.kind()) {
                    true => c.map(|_| "func"),
                    false => c,
                }
            })
            .or_else(|| container(g, p, self.source).filter(|_| kind == Function));
        // A namespace member stays a function or variable, named bare inside.
        let namespaced = js
            && (outer.iter().rev())
                .find(|e| container(g, e.node, self.source).is_some())
                .is_some_and(|e| matches!(e.node.kind(), "internal_module" | "module"));
        let mut scope = 0..u32::MAX;
        let mut local = false;
        let mut inside_fn = false;
        let mut scoped = false;
        let mut class = None;
        let js_member = write_key
            || js
                && kind != Module
                && matches!(
                    self.node.kind(),
                    "property_identifier" | "private_property_identifier"
                );
        if js_member {
            if matches!(
                k,
                "method_definition"
                    | "field_definition"
                    | "public_field_definition"
                    | "abstract_method_signature"
            ) && let Some(receiver) = self.javascript_this()
            {
                out.js_this.insert(n.byte, receiver);
            } else if n.receiver.as_deref() == Some("this") && !out.js_this.contains_key(&n.byte) {
                owner = None;
            }
        }
        let generic = (kind == Type)
            .then(|| self.type_parameter_item(i))
            .flatten();
        let mut template_value = false;
        let c_enumerator =
            g == Grammar::C && k == "enumerator" && c_enumerator_named_outside(outer);
        for (depth, e) in outer.iter().enumerate().rev() {
            if js_variable || private_name || generic.is_some() {
                break;
            }
            let block = e.node.kind();
            // A C enum constant, like a nested struct, belongs to the scope
            // around its enum and any struct or union that holds it. An enum
            // in a function's return type is outside the function; one in its
            // body has already met the body's block.
            if c_enumerator && (ty(block) || function(block)) {
                continue;
            }
            if function(block)
                || g == Grammar::CSharp
                    && matches!(
                        block,
                        "accessor_declaration" | "anonymous_method_expression"
                    )
            {
                inside_fn = true;
                if !scoped
                    || matches!(kind, Parameter | Label)
                    || matches!(g, Grammar::Python | Grammar::Php)
                {
                    scope = scope_range(g, e.node);
                    // A parameter can shadow an expression's private name.
                    // In Java and PHP the function's own name, which comes
                    // before its parameters, is never a use of one of its
                    // parameters or PHP locals.
                    if (js && kind == Parameter || matches!(g, Grammar::Java | Grammar::Php))
                        && let Some(params) = e.node.child_by_field_name("parameters")
                    {
                        scope.start = params.start_byte() as u32;
                    }
                }
                local = true;
                break;
            }
            if js
                && matches!(block, "class" | "object")
                && matches!(
                    k,
                    "method_definition" | "field_definition" | "public_field_definition" | "pair"
                )
            {
                owner = field_text(e.node, "name", self.source);
                if kind == Function {
                    kind = Method;
                }
                scope = range(e.node);
                break;
            }
            if ty(block) || block == "impl_item" {
                scope = scope_range(g, e.node);
                if g == Grammar::Python {
                    let suite = outer.iter().rev().find(|e| e.node.kind() == "block")?;
                    class = Some(ClassBinding {
                        depth: depth as u8,
                        suite_end: suite.node.end_byte() as u32,
                    });
                }
                break;
            }
            if block == "namespace_declaration" {
                break;
            }
            if block == "namespace_definition" && g == Grammar::Cpp {
                scope = range(e.node);
                break;
            }
            // Python suites do not create a scope, including at module level.
            if g != Grammar::Python
                && !scoped
                && (matches!(
                    block,
                    "block"
                        | "compound_statement"
                        | "statement_block"
                        | "for_statement"
                        | "for_in_statement"
                        | "catch_clause"
                        | "if_statement"
                        | "match_arm"
                        | "mod_item"
                        | "namespace_definition"
                        | "switch_body"
                        | "switch_block"
                ) || g == Grammar::Cpp
                    && matches!(
                        block,
                        "switch_statement" | "while_statement" | "for_range_loop"
                    )
                    // A switch statement and each case body are blocks.
                    || g == Grammar::Go
                        && (matches!(block, "expression_switch_statement" | "type_switch_statement")
                            || block == "statement_list"
                                && e.node.parent().is_some_and(|case| go_case(case.kind()))))
            {
                scoped = true;
                scope = range(e.node);
                local = true;
            }
        }
        // Error recovery can leave a Go `:=` outside any function, where it
        // is an uncertain local.
        let recovered = g == Grammar::Go && k == "short_var_declaration" && !local;
        local |= recovered;
        if g == Grammar::Go
            && k == "short_var_declaration"
            && Self::go_assigns(n, &scope, outer, out)
        {
            return None;
        }
        if k == "delete_statement" {
            out.record_deletion(n, class?, scope, p.end_byte() as u32);
            return None;
        }
        if private_name {
            // A named expression introduces a private lexical scope.
            // Parameters and locals can shadow the name inside it.
            scope = range(p);
            local = true;
        } else if js_variable {
            scope = javascript_scope(p, outer.iter().rev().map(|e| e.node))?;
            local = scope.end != u32::MAX;
        } else if g != Grammar::Python
            && matches!(
                k,
                "for_statement"
                    | "for_expression"
                    | "for_in_statement"
                    | "enhanced_for_statement"
                    | "foreach_statement"
                    | "arrow_function"
            )
        {
            scope = range(p);
            local = true;
        }
        // Only the handler's own parameter binds here. C++ wraps it in a
        // parameter list, unlike Java and C#. A nested function keeps its own.
        let handler = match (g, k, outer) {
            (Grammar::Java, "catch_formal_parameter", [.., clause])
            | (Grammar::CSharp, "catch_declaration", [.., clause]) => Some(clause.node),
            (Grammar::Cpp, "parameter_declaration", [.., clause, params])
                if params.field == "parameters" && clause.node.kind() == "catch_clause" =>
            {
                Some(clause.node)
            }
            _ => None,
        };
        // A primary-constructor parameter is in scope in its type, after its list.
        let mut java_component = false;
        let mut java_accessor = false;
        let primary = g == Grammar::CSharp
            && kind == Parameter
            && matches!(outer, [.., t, list]
                if ty(t.node.kind()) && list.node.kind() == "parameter_list"
                    // A misparsed base argument list can follow it.
                    && t.node.children(&mut t.node.walk()).find(|c| c.kind() == "parameter_list") == Some(list.node));
        if k == "catch_clause" {
            scope = range(p);
            local = true;
        } else if let Some(handler) = handler {
            scope = range(handler);
        } else if kind == Parameter
            && (g == Grammar::Cpp
                // Error recovery around an unexpanded macro can make an
                // expression or a real function's parameters look like a
                // callback's, so C trusts only a function that parsed cleanly.
                || g == Grammar::C
                    && outer
                        .iter()
                        .rev()
                        .find(|e| e.node.kind() == "function_definition")
                        .is_some_and(|e| !e.node.has_error() && !misread_function_pointer(e.node))
                    // `RET(CALL *f)(void *)` with unexpanded macros reads as
                    // a function returning a function, which C does not have.
                    && !matches!(outer, [.., outer_fn, list_fn, _]
                        if [outer_fn, list_fn]
                            .iter()
                            .all(|e| e.node.kind().ends_with("function_declarator"))))
            && let Some(prototype) = cpp_prototype(outer.iter().rev().map(|e| e.node))
        {
            scope = range(outer.last()?.node).start..range(prototype).end;
            local = true;
        } else if kind == Parameter
            && g == Grammar::Cpp
            && outer
                .last()
                .is_some_and(|e| e.node.kind() == "template_parameter_list")
            && let Some(t) = outer
                .iter()
                .rev()
                .find(|e| e.node.kind() == "template_declaration")
        {
            scope = range(t.node);
            local = true;
            // As for a type parameter, only a template that parsed cleanly
            // outside its list, where a default such as `= int` can fail.
            let list = outer.last()?.node;
            let mut parts = (0..t.node.child_count()).filter_map(|c| t.node.child(c as u32));
            template_value = parts.all(|c| c == list || !c.has_error());
        } else if kind == Parameter
            && g == Grammar::Java
            && !inside_fn
            && let [.., record, list] = outer
            && record.node.kind() == "record_declaration"
            && list.field == "parameters"
        {
            // A record component is named in the record by its field, by
            // the compact constructor's parameter and, unless the record
            // declares that itself, by the call of its accessor.
            let body = record.node.child_by_field_name("body");
            java_component = true;
            java_accessor = !body.is_some_and(|b| {
                b.named_children(&mut b.walk()).any(|m| {
                    m.kind() == "method_declaration"
                        && field_text(m, "name", self.source) == Some(&*n.name)
                })
            });
        } else if kind == Parameter {
            local = true;
            if js && !inside_fn && k != "arrow_function" {
                // A signature's parameter is named in that signature only, and
                // a tuple's label nowhere else. `{ x }` names a property of the
                // type. A misread signature can hold the ones after it.
                let list = outer.last()?.node;
                let signature = (list.kind() == "formal_parameters")
                    .then(|| list.parent())
                    .flatten();
                if self.node.kind() == "shorthand_property_identifier_pattern"
                    || outer.iter().any(|e| e.node.is_error())
                    || signature.is_some_and(|s| s.has_error())
                {
                    return None;
                }
                scope = signature.map_or(range(self.node), |s| range(list).start..range(s).end);
                owner = None;
            } else if !inside_fn && k != "arrow_function" && !primary && g != Grammar::Go {
                return None;
            }
        }
        // Default values in the list do not see the parameters.
        if primary {
            scope.start = range(outer.last()?.node).end;
        }
        // A Go function's own parameter is in scope in its body. One of an
        // interface method or of a function type in a signature names only
        // itself.
        let go_fn = outer
            .iter()
            .rev()
            .find(|e| function(e.node.kind()))
            .map(|e| e.node);
        let go_body = go_fn.and_then(|f| f.child_by_field_name("body")).map(range);
        let go_own = go_body.is_some() && outer.last().and_then(|l| l.node.parent()) == go_fn;
        let go_signature = go_body.as_ref().is_none_or(|b| n.byte < b.start);
        // Error recovery can read a function literal as a type, so one
        // beside an error keeps a body's parameter.
        let go_type = outer.last().and_then(|l| l.node.parent()?.parent());
        let go_trusted = go_signature || !go_type.is_some_and(|t| t.has_error());
        if g == Grammar::Go && kind == Parameter && (!inside_fn || !go_own && go_trusted) {
            scope = range(self.node);
            owner = None;
        }
        // A type parameter list in an error node can be the arguments of a
        // type, so a name in it is not surely a declaration.
        let misread = js
            && matches!(k, "type_parameter" | "ERROR")
            && (outer.iter().skip(1).any(|e| e.node.is_error())
                || (outer.iter().rev())
                    .find(|e| !matches!(e.node.kind(), "type_parameter" | "type_parameters"))
                    .is_some_and(|e| e.node.is_error()));
        let mut uncertain_from = if recovered || misread { 0 } else { u32::MAX };
        let pattern_scope = match (g, k) {
            (Grammar::Go, _) if kind == Parameter && go_signature && go_own => {
                Some((scope.clone(), 0..go_body?.start))
            }
            (Grammar::Cpp, _) if kind == Parameter => {
                // A name in an earlier parameter or in this parameter's
                // own type still sees the enclosing binding.
                p.child_by_field_name("declarator")
                    .map(|name| (scope.clone(), 0..range(name).end))
            }
            (Grammar::Cpp, _) if binding_scope.is_some() => {
                Some((binding_scope?, 0..self.node.end_byte() as u32))
            }
            (
                Grammar::Java,
                "instanceof_expression" | "type_pattern" | "record_pattern_component",
            ) => Some(self.java_pattern_scope(i, &mut uncertain_from)),
            (
                Grammar::Cpp,
                "for_range_loop" | "lambda_capture_initializer" | "lambda_capture_specifier",
            ) => {
                // Both the range expression and all capture initializers see
                // enclosing names. Only the body sees the new binding.
                let statement = if k == "for_range_loop" {
                    p
                } else {
                    outer
                        .iter()
                        .rev()
                        .find(|e| e.node.kind() == "lambda_expression")?
                        .node
                };
                let body = range(statement.child_by_field_name("body")?);
                if k != "for_range_loop" && statement.child_by_field_name("captures")?.has_error() {
                    uncertain_from = body.start;
                }
                Some((n.byte..body.end, range(self.node).end..body.start))
            }
            // Ordinary locals share the statement boundaries of pattern locals,
            // but remain hidden through their own initializer. Keep fields on
            // the member lookup path.
            (Grammar::CSharp, "variable_declarator") => {
                let statement = outer.iter().rev().nth(1);
                statement
                    .is_some_and(|e| e.node.kind().ends_with("_statement"))
                    .then(|| (self.csharp_local_scope(), 0..p.end_byte() as u32))
            }
            (Grammar::CSharp, _) if kind == Variable => {
                let region = binding_scope.unwrap_or_else(|| self.csharp_local_scope());
                Some((region, 0..self.node.end_byte() as u32))
            }
            (Grammar::Java, "resource") => {
                // Later resources and the try body see the name. Handlers do not.
                let [.., statement, _resources] = outer else {
                    return None;
                };
                let body = statement.node.child_by_field_name("body")?;
                Some((
                    p.start_byte() as u32..body.end_byte() as u32,
                    0..p.end_byte() as u32,
                ))
            }
            (Grammar::Python, "for_in_clause") => {
                // The result is written first but evaluated last. Each target is
                // visible there and in the clauses following its own iterable.
                let comprehension = outer.last()?.node;
                let end = comprehension.child_by_field_name("body")?.end_byte() as u32;
                Some((range(comprehension), end..p.end_byte() as u32))
            }
            (Grammar::Rust, "let_condition") => {
                // A successful let extends through later conditions and the body,
                // excluding the initializer and any else branch.
                let parent = outer
                    .iter()
                    .rev()
                    .find(|e| e.node.kind() != "let_chain")?
                    .node;
                let body = match parent.kind() {
                    "if_expression" => parent.child_by_field_name("consequence")?,
                    "while_expression" => parent.child_by_field_name("body")?,
                    "match_pattern" => parent.parent()?.child_by_field_name("value")?,
                    _ => return None,
                };
                Some((
                    p.start_byte() as u32..body.end_byte() as u32,
                    0..p.end_byte() as u32,
                ))
            }
            // Each type case declares its own variable. Extract adds one
            // definition for each later case.
            (Grammar::Go, "type_switch_statement") => {
                Some((self.go_type_case_scopes().into_iter().next()?, 0..0))
            }
            // The received value is bound for the rest of its case only.
            (Grammar::Go, "receive_statement") => {
                let case = outer.last()?.node;
                Some((p.end_byte() as u32..case.end_byte() as u32, 0..0))
            }
            (Grammar::Rust, "match_pattern") => {
                let start = p
                    .child_by_field_name("condition")
                    .map_or(p.end_byte(), |guard| guard.start_byte())
                    as u32;
                Some((range(outer.last()?.node), 0..start))
            }
            _ => None,
        };
        if pattern_scope.is_some() || handler.is_some() {
            class = None;
            local = true;
        } else if owner.is_some()
            && !inside_fn
            && !js_variable
            && !private_name
            && !primary
            && !namespaced
        {
            if kind == Function {
                kind = Method
            }
            if kind == Variable {
                kind = Field
            }
            local = false;
        }
        if kind == Field || kind == Method || write_key {
            local = false
        }
        local |= java_component;
        let defined = g == Grammar::Php && self.node.kind() == "string_content";
        if kind == Macro && matches!(g, Grammar::C | Grammar::Cpp) || defined {
            local = false;
            scope = 0..u32::MAX
        }
        if defined {
            owner = None;
        }
        // A `const` outside a class is global, in a braced namespace too.
        if g == Grammar::Php && k == "const_element" && owner.is_none() {
            local = false;
            scope = 0..u32::MAX
        }
        // A trait's associated type is named at its own declaration or
        // through `Self::`, never by its bare name, so no lexical lookup
        // finds it. An extern block's `type` stays undeclared.
        if k == "associated_type" {
            owner?;
            scope = 0..0;
        }
        if let Some((name, body)) = &around {
            owner = Some(&self.source[name.byte_range()]);
            // From the dot, which is in the container of `a` and not of `b`.
            scope = range(self.node).start - 1..body.end;
            local = true;
        }
        // A type parameter covers the declaration that lists it, and so
        // does a lifetime.
        if let Some(item) = generic {
            local = true;
            scope = range(item);
            // A receiver's base type, the first `Box` in `func (Box[Box])`,
            // is outside its parameters.
            if g == Grammar::Go && item.kind() == "method_declaration" {
                scope.start = self.ancestors[i - 1].node.start_byte() as u32;
            }
        }
        // A lifetime covers the item that declares it. A label that only
        // `break` and `continue` name covers its own statement, so the next
        // loop can use the same label. A `goto` label covers its function,
        // or in C# its block. C and C++ labels already did.
        if matches!(kind, Label | Lifetime) && !matches!(g, Grammar::C | Grammar::Cpp) {
            local = true;
            if kind == Lifetime {
                let [item, _] = outer
                    .windows(2)
                    .rev()
                    .find(|w| matches!(w[1].node.kind(), "type_parameters" | "for_lifetimes"))?
                else {
                    return None;
                };
                // `for<'a> T: Bound<'a>` covers the whole where predicate.
                let predicate = item.node.parent().filter(|p| p.kind() == "where_predicate");
                scope = range(predicate.unwrap_or(item.node));
            } else if g == Grammar::Rust {
                scope = range(outer.last()?.node);
            } else if js || g == Grammar::Java {
                scope = range(p);
            } else if g == Grammar::CSharp
                && let Some(block) = outer.iter().rev().find(|e| e.node.kind() == "block")
            {
                // C# can reuse a label in another block of the same method.
                scope = range(block.node);
            }
        }
        if !js_variable
            && matches!(
                k,
                "for_expression" | "enhanced_for_statement" | "for_in_statement"
            )
            && let Some(body) = p.child_by_field_name("body")
        {
            scope = range(body)
        }
        // A TypeScript namespace member is exported by an `export` inside the
        // namespace, or by an ambient namespace that exports all it declares.
        let namespace = js
            .then(|| {
                (outer.iter()).rposition(|e| matches!(e.node.kind(), "internal_module" | "module"))
            })
            .flatten();
        let inner = &outer[namespace.map_or(0, |i| i + 1)..];
        let implicit = namespace
            .and_then(|i| outer[i].node.child_by_field_name("body"))
            .is_some_and(|b| namespaces.implicit.contains(&b.start_byte()));
        let exported = !js_member
            && (inner.iter().any(|e| e.node.kind() == "export_statement")
                || implicit
                || around.is_some())
            || matches!(n.receiver.as_deref(), Some("exports" | "module.exports"))
            // Only a plain `pub` item can be named from another crate.
            || g == Grammar::Rust
                && (p.children(&mut p.walk()))
                    .any(|c| c.kind() == "visibility_modifier" && &self.source[c.byte_range()] == "pub")
            // A `#[macro_export]` macro is named at its crate's root.
            || k == "macro_definition"
                && std::iter::successors(p.prev_named_sibling(), |s| s.prev_named_sibling())
                    .take_while(|s| s.kind() == "attribute_item")
                    .any(|s| self.source[s.byte_range()].contains("macro_export"));
        let reach = match g {
            Grammar::Rust => Reach::of(p, self.source),
            _ => Reach::Module,
        };
        // Only direct declarations belong to a quoted module. In particular
        // a var inside its global block does not, whatever its lexical scope.
        if let Some(i) = namespace.filter(|_| around.is_none())
            && let Some((module, implicit)) = namespaces.modules.get(&outer[i].node.start_byte())
            && (*implicit || exported)
            && !inner.iter().any(|e| {
                e.node.kind() == "export_statement"
                    && e.node
                        .children(&mut e.node.walk())
                        .any(|c| c.kind() == "default")
            })
            && inner.iter().skip(1).all(|e| {
                matches!(
                    e.node.kind(),
                    "export_statement" | "lexical_declaration" | "variable_declaration"
                )
            })
        {
            out.js_ambient
                .push((module.clone(), out.names.len() as u32));
        }
        // A Go type keeps what a key in its literal is looked up through.
        let hint = if g == Grammar::Go && matches!(k, "type_spec" | "type_alias") {
            let t = p.child_by_field_name("type");
            t.and_then(|t| go_composite(t, self.source)).map(Name::from)
        } else if let Some(tag) = (g == Grammar::C && kind == Type)
            .then(|| c_tag(p, self.node, &n.name, self.source))
            .flatten()
        {
            Some(tag)
        } else {
            field_text(p, "type", self.source)
                .or_else(|| {
                    if matches!(k, "variable_declarator" | "property_element") {
                        field_text(outer.last()?.node, "type", self.source)
                    } else {
                        None
                    }
                })
                .map(simple)
                .filter(|s| !s.is_empty() && *s != "var")
                .map(|s| intern(pool, s))
        };
        let exception_alias = g == Grammar::Python && k == "except_clause";
        let mut suite_end = 0;
        let hidden = if let Some((region, gap)) = pattern_scope {
            scope = region;
            gap
        } else if g == Grammar::Python && k == "for_statement" {
            // The iterable is evaluated before the first assignment. A normal
            // for target, unlike a comprehension target, stays in this scope.
            let body = range(p.child_by_field_name("body")?);
            suite_end = body.end;
            if let Some(class) = &mut class {
                class.suite_end = body.end;
            }
            0..body.start
        } else if g == Grammar::Python && k == "with_item" {
            // Earlier context managers are already bound in later items.
            let statement = outer
                .iter()
                .rev()
                .find(|e| e.node.kind() == "with_statement")?;
            suite_end = statement.node.end_byte() as u32;
            0..p.end_byte() as u32
        } else if exception_alias {
            // A closure can already exist when the handler runs. Python
            // clears the alias on leaving the handler.
            let block = p
                .named_children(&mut p.walk())
                .find(|child| child.kind() == "block")?;
            suite_end = block.end_byte() as u32;
            if let Some(mut class) = class {
                // The handler may never run. If it does, its alias is
                // cleared on exit, even if a value existed beforehand.
                class.suite_end = suite_end;
                out.record_deletion(n, class, scope.clone(), suite_end);
            }
            local = true;
            kind = Variable;
            0..block.start_byte() as u32
        } else if class.is_some() && k == "assignment" && p.child_by_field_name("right").is_none() {
            // A bare annotation declares a field for self.name but never
            // installs a value in the executing class dictionary.
            0..scope.end
        } else if g == Grammar::Python && !local {
            0..p.end_byte() as u32
        } else if matches!(g, Grammar::C | Grammar::Cpp) && kind == Variable && k == "declaration" {
            // The name becomes visible after its own declarator, including
            // array bounds, but before its initializer or the next declarator.
            let declarator = self.ancestors.get(i + 1).map_or(self.node, |e| e.node);
            let end = if declarator.kind() == "init_declarator" {
                declarator.child_by_field_name("declarator")?.end_byte()
            } else {
                declarator.end_byte()
            };
            0..end as u32
        } else if kind == Variable
            && matches!(
                g,
                Grammar::Javascript | Grammar::Typescript | Grammar::Jsx | Grammar::Tsx
            )
        {
            // A lexical binding shadows the whole block, including closures
            // written before its initializer. var is also hoisted.
            0..0
        } else if (kind == Variable || g == Grammar::Go && k == "const_spec")
            && !matches!(g, Grammar::Python | Grammar::Php)
            // A Go package's variables and constants are visible in all of it.
            && (local || g != Grammar::Go)
            && !matches!(
                k,
                "for_expression" | "for_statement" | "for_in_statement" | "enhanced_for_statement"
            )
        {
            0..p.end_byte() as u32
        } else if g == Grammar::Go && local && matches!(k, "type_spec" | "type_alias") {
            // Unlike a constant, a type can name itself.
            0..self.node.start_byte() as u32
        } else {
            0..0
        };
        // The declaration's own name, as in `func Slice[Slice ~[]int]`,
        // is not a use of its parameter.
        let mut hidden = hidden;
        // A C enum constant is named from the end of its enumerator to the
        // end of its block, or of the `#if` arm around its enum.
        if c_enumerator {
            hidden = 0..p.end_byte() as u32;
            if let Some(arm) = c_arm(outer) {
                scope = scope.start.max(arm.start)..scope.end.min(arm.end);
            }
        }
        if let Some(name) = generic.and_then(|item| {
            item.child_by_field_name("name").or_else(|| {
                let alias = item.child_by_field_name("left")?.named_child(0)?;
                alias
                    .named_child(0)
                    .filter(|_| alias.kind() == "generic_type")
            })
        }) {
            hidden = range(name);
        }
        // `[$a] = f($a)` reads the earlier `$a`.
        if g == Grammar::Php
            && k == "assignment_expression"
            && self.ancestors.get(i + 1).map(|e| e.node.kind()) == Some("list_literal")
            && let Some(right) = p.child_by_field_name("right")
        {
            hidden = range(right);
        }
        let start = self.node.start_byte() - self.node.start_position().column;
        let signature = signature(self.source, start, pool);
        let owner = owner.or_else(|| {
            if g != Grammar::Cpp || kind == Macro {
                return None;
            }
            field_text(
                outer
                    .iter()
                    .rev()
                    .find(|e| e.node.kind() == "namespace_definition")?
                    .node,
                "name",
                self.source,
            )
        });
        let owner = if k == "member_expression"
            && kind == Function
            && !matches!(n.receiver.as_deref(), Some("exports" | "module.exports"))
        {
            n.receiver.clone()
        } else {
            owner.map(|s| intern(pool, s))
        };
        let mut java_access = JavaAccess::Package;
        if g == Grammar::Java && kind == Type {
            if matches!(outer, [.., e] if e.node.kind() == "interface_body") {
                java_access = JavaAccess::PublicOrProtected;
            } else if let Some(m) = p.child(0).filter(|m| m.kind() == "modifiers") {
                for modifier in m.children(&mut m.walk()) {
                    match modifier.kind() {
                        "private" => java_access = JavaAccess::Private,
                        "public" | "protected" => java_access = JavaAccess::PublicOrProtected,
                        _ => {}
                    }
                }
            }
        }
        let type_parameter = generic.is_some()
            || template_value
            || matches!(k, "type_parameter" | "ERROR") && kind == Type;
        let symbol = match type_parameter {
            true => Symbol::Unlisted,
            false => self.symbol(i, kind),
        };
        Some(Definition {
            java_access,
            kind,
            symbol,
            pos: 0,
            scope,
            hidden,
            suite_end,
            exception_alias,
            closure: g == Grammar::Python,
            conditional: g == Grammar::Python && outer.iter().any(|e| e.node.kind() == "block"),
            uncertain_from,
            class,
            owner,
            hint,
            signature,
            documentation: self.documentation(i, kind),
            local,
            exported,
            reach,
            js_member,
            type_parameter,
            class_global: None,
            c_key: if g != Grammar::C {
                0
            } else if !matches!(kind, Function | Declaration) {
                c_branch(self.ancestors)
            } else if !self.c_cpp && c_function_read_whole(self.ancestors) {
                c_parameters(self.node, self.source).map_or(u32::MAX, |p| {
                    use std::hash::{Hash, Hasher};
                    let mut h = std::hash::DefaultHasher::new();
                    (c_branch(self.ancestors), p).hash(&mut h);
                    (h.finish() as u32).min(u32::MAX - 1)
                })
            } else {
                u32::MAX
            },
            rust_string: if g == Grammar::Rust {
                rust::string_binding(p, self.node, self.source)
            } else {
                None
            },
            java_component,
            java_accessor,
            js_abstract_class: k == "abstract_class_declaration",
            js_inline_object: js
                && (p
                    .child_by_field_name("value")
                    .is_some_and(|v| v.kind() == "object")
                    || p.child_by_field_name("type")
                        .and_then(|t| t.named_child(0))
                        .is_some_and(|t| t.kind() == "object_type")),
            js_value_name: private_name
                || js
                    && matches!(
                        k,
                        "class_declaration"
                            | "abstract_class_declaration"
                            | "enum_declaration"
                            | "function_declaration"
                            | "generator_function_declaration"
                    ),
        })
    }
}

// A guard that exits on a failed match leaves the binding in scope for
// the rest of its block. More complex control flow only supplies a candidate.
fn go_case(kind: &str) -> bool {
    matches!(
        kind,
        "type_case" | "expression_case" | "default_case" | "communication_case"
    )
}

fn java_after_guard(
    node: Node<'_>,
    other: Node<'_>,
    scope: &mut std::ops::Range<u32>,
    uncertain_from: &mut u32,
) {
    let Some(block) = node.parent().filter(|p| {
        matches!(
            p.kind(),
            "block" | "constructor_body" | "switch_block_statement_group"
        )
    }) else {
        return;
    };
    // A break can bypass the loop condition on the way out.
    if node.kind() != "if_statement" {
        *uncertain_from = range(node).end;
        scope.end = range(block).end;
        return;
    }
    let mut last = other;
    while last.kind() == "block" {
        let mut tail = last.named_child(last.named_child_count().saturating_sub(1) as u32);
        while let Some(comment) = tail.filter(|n| n.is_extra()) {
            tail = comment.prev_named_sibling();
        }
        let Some(stmt) = tail else { return };
        last = stmt;
    }
    match last.kind() {
        "return_statement" | "throw_statement" | "continue_statement" | "break_statement"
        | "yield_statement" => {}
        "expression_statement" | "local_variable_declaration" | "assert_statement" => return,
        _ => *uncertain_from = range(node).end,
    }
    scope.end = range(block).end;
}

/// Marks the two declarations `typedef struct Foo {…} Foo` makes, which
/// resolution reads as one: a C struct, union or enum with a body has its
/// keyword, and a typedef whose declarator is the bare name of the tag it is
/// declared with has `struct Foo`.
fn c_tag(p: Node, node: Node, name: &str, source: &str) -> Option<Name> {
    let alias = p.kind() == "type_definition";
    let tag = if alias {
        p.child_by_field_name("type")?
    } else {
        p
    };
    let keyword = match tag.kind() {
        "struct_specifier" => "struct",
        "union_specifier" => "union",
        "enum_specifier" => "enum",
        _ => return None,
    };
    if !alias {
        return Some(keyword.into());
    }
    (node.parent() == Some(p) && field_text(tag, "name", source) == Some(name))
        .then(|| format!("{keyword} {name}").into())
}

/// Whether the grammar read a C function as written. Error recovery reads a
/// run of macro invocations at file scope as functions returning the
/// invocation before them, and C++ class bodies as blocks, where C has no
/// function definitions.
fn c_function_read_whole(ancestors: &[Edge]) -> bool {
    let mut outer = (ancestors.iter().rev())
        .skip_while(|e| !matches!(e.node.kind(), "declaration" | "function_definition"));
    let Some(d) = outer.next() else { return true };
    let macro_type =
        (d.node.child_by_field_name("type")).is_some_and(|t| t.kind() == "macro_type_specifier");
    let in_block = d.node.kind() == "function_definition"
        && outer.any(|e| e.node.kind() == "compound_statement");
    !macro_type && !in_block
}

/// The parameter types of the C function `name` declares, without the
/// parameters' names, or None where the grammar read no function declarator.
/// `(void)`, and an old-style list of names, are written as `()`.
fn c_parameters(name: Node, source: &str) -> Option<String> {
    let declarator = name
        .parent()
        .filter(|p| p.kind() == "function_declarator")?;
    let list = declarator.child_by_field_name("parameters")?;
    let (mut types, mut stack) = (String::new(), vec![list]);
    while let Some(node) = stack.pop() {
        if node.child_count() > 0 {
            stack.extend(
                (node.children(&mut node.walk()).collect::<Vec<_>>())
                    .into_iter()
                    .rev(),
            );
        } else if !node.is_extra() && node.kind() != "identifier" {
            types.push_str(&source[node.byte_range()]);
            types.push(' ');
        }
    }
    Some(if types == "( void ) " {
        "( ) ".into()
    } else {
        types
    })
}

/// The start of the innermost `#if` arm among `ancestors` whose conditional
/// has another arm, or 0. Declarations in two arms are never both compiled.
fn c_branch(ancestors: &[Edge]) -> u32 {
    (ancestors.iter().rev())
        .find(|e| match e.node.kind() {
            "preproc_else" | "preproc_elif" | "preproc_elifdef" => true,
            "preproc_if" | "preproc_ifdef" => e.node.child_by_field_name("alternative").is_some(),
            _ => false,
        })
        .map_or(0, |e| e.node.start_byte() as u32)
}

/// Whether a C enumerator is named outside its enum: when the grammar read
/// the enum body without error, which macro invocations and `#if` lines in
/// it are not.
fn c_enumerator_named_outside(ancestors: &[Edge]) -> bool {
    let Some(list) = (ancestors.iter().rev().map(|e| e.node))
        .find(|n| !n.kind().starts_with("preproc_"))
        .filter(|n| n.kind() == "enumerator_list")
    else {
        return false;
    };
    !list.has_error() || !has_error_node(list)
}

fn has_error_node(node: Node) -> bool {
    node.is_error() || (node.children(&mut node.walk())).any(|c| c.has_error() && has_error_node(c))
}

/// The innermost `#if` arm around a C enum, up to where another arm starts.
fn c_arm(ancestors: &[Edge]) -> Option<std::ops::Range<u32>> {
    let arm = (ancestors.iter().rev().map(|e| e.node))
        .skip_while(|n| n.kind() != "enum_specifier")
        .find(|n| n.kind().starts_with("preproc_if") || n.kind().starts_with("preproc_el"))?;
    let end = arm
        .child_by_field_name("alternative")
        .map_or(arm.end_byte(), |a| a.start_byte());
    Some(arm.start_byte() as u32..end as u32)
}
