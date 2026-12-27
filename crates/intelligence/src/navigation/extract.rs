mod bindings;
mod conditions;
mod css;
mod documentation;
mod rust;
use super::*;
use crate::{
    Limit,
    tree_sitter::{Node, Tree},
};
use std::time::{Duration, Instant};

// Only the parameters of the definition itself extend into its body.
// In `int run(int (*f)(int n))`, f belongs to run, but n belongs to
// the callback's prototype. A returned function type has its own list too.
fn cpp_prototype<'t>(mut outer: impl Iterator<Item = Node<'t>>) -> Option<Node<'t>> {
    let mut prototype = outer.next().filter(|n| n.kind() == "parameter_list")?;
    for (i, node) in outer.take(256).enumerate() {
        match node.kind() {
            "function_definition" | "lambda_expression" | "catch_clause" => return None,
            // Local parameters in requires(T x) { ... } are visible in
            // the requirements, even outside a function definition.
            "requires_expression" if i == 0 => return Some(node),
            "function_declarator" | "abstract_function_declarator" if i == 0 => {
                // Trailing return types and exception specifications still
                // see this list, up to the end of its own declarator.
                prototype = node;
                // In `int (*run(int n))(int m)`, the outer list declares m.
                let mut name = node.child_by_field_name("declarator");
                while let Some(paren) = name.filter(|n| n.kind() == "parenthesized_declarator") {
                    name = paren
                        .named_children(&mut paren.walk())
                        .find(|n| !n.is_extra());
                }
                if name.is_some_and(|n| {
                    matches!(n.kind(), "pointer_declarator" | "reference_declarator")
                }) {
                    break;
                }
            }
            // Parameters of f in int (*f(int n))(...) are visible in the
            // returned function type too. Its own list starts later.
            "function_declarator" | "abstract_function_declarator" => prototype = node,
            "pointer_declarator"
            | "reference_declarator"
            | "parenthesized_declarator"
            | "array_declarator"
            | "attributed_declarator" => {}
            _ => break,
        }
    }
    Some(prototype)
}

// With an unknown return type, a local `RET (*f)(T *x);` parses cleanly as
// a call of a call, `RET(*f)(T * x)`, and its parameters as expressions.
fn misread_function_pointer(function: Node<'_>) -> bool {
    let Some(body) = function.child_by_field_name("body") else {
        return false;
    };
    body.named_children(&mut body.walk()).any(|statement| {
        let call = statement
            .named_child(0)
            .filter(|c| c.kind() == "call_expression");
        let inner = call.and_then(|c| c.child_by_field_name("function"));
        let args = inner.filter(|f| f.kind() == "call_expression");
        args.and_then(|f| f.child_by_field_name("arguments"))
            .is_some_and(|a| {
                a.named_child_count() == 1
                    && a.named_child(0)
                        .is_some_and(|p| p.kind() == "pointer_expression")
            })
    })
}

// The C++ grammar only accepts '=' in an init-capture. On a broken parse,
// try [x(expr)] and [x{expr}] as [x=expr ], keeping every source offset.
// Inside braces even [&x=expr] can parse as a subscript designator. The
// reference marker doesn't affect lexical scope, so omit it in the retry.
fn cpp_direct_captures(
    source: &str,
    tree: &Tree,
    deadline: Instant,
) -> Result<Option<Tree>, Limit> {
    if !tree.root_node().has_error() || !source.contains('[') {
        return Ok(None);
    }
    // Track delimiters in parser tokens, so comments and strings cannot end
    // an initializer. Recovery can split a list across unrelated nodes,
    // including intact designators and names parsed as types. Decide by
    // token order here and check the actual binding in the retry below.
    #[derive(Clone, Copy)]
    struct Edit {
        bracket: usize,
        reference: Option<usize>,
        close: Option<usize>,
    }
    let mut stack = Vec::new();
    let mut edits = HashMap::new();
    let mut previous = [""; 4];
    let mut ampersand = 0;
    cpp_tokens(tree, deadline, |node, _| {
        let k = node.kind();
        let pos = node.start_byte();
        match k {
            "&" => ampersand = pos,
            "[" => stack.push((k, pos, None)),
            "(" | "{" | "=" => {
                let mut capture = None;
                if let Some(("[", bracket, _)) = stack.last()
                    && is_name(previous[3])
                {
                    let reference = match previous {
                        [_, "[" | ",", "&", _] | ["[" | ",", "&", "...", _] => Some(ampersand),
                        _ => None,
                    };
                    if reference.is_some()
                        || matches!(previous, [_, _, "[" | ",", _] | [_, "[" | ",", "...", _])
                    {
                        capture = Some(Edit {
                            bracket: *bracket,
                            reference,
                            close: None,
                        });
                    }
                }
                if k != "=" {
                    stack.push((k, pos, capture));
                } else if let Some(edit) = capture
                    && edit.reference.is_some()
                {
                    edits.insert(pos, edit);
                }
            }
            "]" | ")" | "}" => {
                if let Some((open, start, Some(mut edit))) = stack.pop()
                    && matches!((open, k), ("(", ")") | ("{", "}"))
                {
                    edit.close = Some(pos);
                    edits.insert(start, edit);
                }
            }
            _ => {}
        }
        previous = [previous[1], previous[2], previous[3], k];
    })?;

    // A broken subscript or array bound can also look like [f(i)]. Keep
    // only edits parsed as initializers in the matching capture list. If
    // any were rejected, restore those bytes and check the remaining set
    // together once more. Errors elsewhere don't invalidate the lambda.
    for _ in 0..2 {
        if edits.is_empty() {
            break;
        }
        let mut rewritten = source.to_owned();
        for (&start, edit) in &edits {
            if let Some(reference) = edit.reference {
                rewritten.replace_range(reference..reference + 1, " ");
            }
            if let Some(end) = edit.close {
                rewritten.replace_range(start..start + 1, "=");
                rewritten.replace_range(end..end + 1, " ");
            }
        }
        let parsed = Grammar::Cpp.parse(&rewritten, deadline)?;
        let mut valid = HashMap::new();
        cpp_tokens(&parsed, deadline, |node, parents| {
            if node.kind() == "="
                && let Some(&edit) = edits.get(&node.start_byte())
                && let [.., lambda, list, init] = parents
                && init.kind() == "lambda_capture_initializer"
                && list.kind() == "lambda_capture_specifier"
                && list.start_byte() == edit.bracket
                && lambda.kind() == "lambda_expression"
            {
                valid.insert(node.start_byte(), edit);
            }
        })?;
        if valid.len() == edits.len() {
            return Ok(Some(parsed));
        }
        edits = valid;
    }
    Ok(None)
}

/// Whether a character beyond ASCII lies outside comments and literal text.
/// Bytes of another encoding can read there as part of a name where a space
/// was, or the reverse. In a comment or a string they change nothing else.
/// They can also line up as a valid character, so any one counts.
fn code_beyond_ascii(source: &str, tree: &Tree) -> bool {
    let next = |from: usize| {
        let mut rest = source.as_bytes()[from..].iter();
        rest.position(|b| !b.is_ascii()).map(|i| from + i)
    };
    let Some(mut at) = next(0) else {
        return false;
    };
    let mut cursor = tree.walk();
    loop {
        let node = cursor.node();
        if node.end_byte() > at {
            if node.start_byte() > at {
                return true;
            }
            if literal_text(node.kind()) {
                match next(node.end_byte()) {
                    Some(following) => at = following,
                    None => return false,
                }
            } else if cursor.goto_first_child() {
                continue;
            } else {
                return true;
            }
        }
        while !cursor.goto_next_sibling() {
            if !cursor.goto_parent() {
                return true;
            }
        }
    }
}

/// The nodes that hold free text, in the grammars navigation reads. Their
/// delimiters and interpolated expressions are nodes of their own.
fn literal_text(kind: &str) -> bool {
    matches!(
        kind,
        "comment"
            | "line_comment"
            | "block_comment"
            | "html_comment"
            | "hash_bang_line"
            | "shebang"
            | "string_content"
            | "string_fragment"
            | "multiline_string_fragment"
            | "string_literal_content"
            | "raw_string_content"
            | "raw_string_literal_content"
            | "interpreted_string_literal_content"
            | "verbatim_string_literal"
            | "nowdoc_string"
            | "escape_sequence"
            | "character"
            | "character_literal"
            | "character_literal_content"
            | "char_literal"
            | "rune_literal"
            | "regex_pattern"
            | "jsx_text"
            | "text"
            | "preproc_arg"
    )
}

// Keep ancestry on the cursor walk instead of searching from the root
// for each candidate in a file with many lambdas.
fn cpp_tokens<'a>(
    tree: &'a Tree,
    deadline: Instant,
    mut visit: impl FnMut(Node<'a>, &[Node<'a>]),
) -> Result<(), Limit> {
    let mut cursor = tree.walk();
    let mut parents = Vec::new();
    loop {
        if Instant::now() >= deadline {
            return Err(Limit::Timeout);
        }
        let node = cursor.node();
        if cursor.goto_first_child() {
            parents.push(node);
            continue;
        }
        if !node.is_missing() && node.kind() != "comment" {
            visit(node, &parents);
        }
        while !cursor.goto_next_sibling() {
            if !cursor.goto_parent() {
                return Ok(());
            }
            parents.pop();
        }
    }
}

fn names_cpp(source: &str) -> bool {
    ["template", "namespace", "decltype"]
        .iter()
        .any(|word| source.contains(word))
}

/// Whether a C++ parse holds syntax that only C++ has, and whether it uses a
/// namespace in a way that could also be a C declaration.
fn cpp_syntax(tree: &Tree, deadline: Instant) -> Result<(bool, bool), Limit> {
    let mut cpp_only = false;
    let mut namespace_use = false;
    cpp_tokens(tree, deadline, |node, parents| {
        let Some(parent) = parents.last() else { return };
        match (node.kind(), parent.kind()) {
            ("(", "condition_clause")
                if !parent.has_error()
                    && (parent.child_by_field_name("initializer").is_some()
                        || parent
                            .child_by_field_name("value")
                            .is_some_and(|n| n.kind() == "declaration")) =>
            {
                cpp_only = true
            }
            ("namespace", "namespace_definition")
            | ("template", "template_declaration")
            | ("decltype", "decltype")
            | ("[", "lambda_capture_specifier")
            | (":", "for_range_loop") => cpp_only = true,
            ("namespace", "namespace_alias_definition" | "using_declaration") => {
                namespace_use = true;
            }
            _ => {}
        }
    })?;
    Ok((cpp_only, namespace_use))
}

impl Symbols {
    fn empty(grammar: Grammar) -> Self {
        Self {
            counted: Default::default(),
            grammar,
            package: String::new(),
            csharp: Default::default(),
            names: vec![],
            definitions: HashMap::new(),
            containers: vec![],
            cpp: Default::default(),
            imports: vec![],
            js_exports: vec![],
            js_ambient: vec![],
            js_exports_cut: false,
            commonjs: HashMap::new(),
            member_writes: Vec::new(),
            unsafe_loader: false,
            parse_error: false,
            misread: false,
            replaced: false,
            uncertain_bindings: false,
            rust_uses: Vec::new(),
            rust_unread: Vec::new(),
            rust_open: 0,
            rust_inline: Vec::new(),
            rust_paths: Vec::new(),
            rust_vague: Vec::new(),
            rust_attributes: Vec::new(),
            rust_module_paths: false,
            rust_exports: RustScope::default(),
            uncertain_names: HashSet::new(),
            rust_methods: None,
            written_members: HashSet::new(),
            js_this: HashMap::new(),
            js_derived: HashSet::new(),
            java_derived: vec![],
            java_cases: vec![],
            java_excluded: vec![],
            js_dynamic_methods: HashSet::new(),
            js_writes: HashSet::new(),
            class_deletions: HashMap::new(),
            php_defines: HashMap::new(),
            php_captures: HashSet::new(),
            php_const_imports: HashSet::new(),
            declared_imports: Vec::new(),
            python_stars: Vec::new(),
            python_all: None,
            python_deleted: Vec::new(),
            python_defaults: Vec::new(),
        }
    }
}

/// The source line that starts at `start`, which declares a name.
fn signature<'s>(source: &'s str, start: usize, pool: &mut Pool<'s>) -> Name {
    let line = source[start..].split('\n').next().unwrap_or("").trim();
    if line.len() > 320 {
        line.chars().take(160).collect::<String>().into()
    } else {
        intern(pool, line)
    }
}

impl Grammar {
    /// The grammar navigation reads a file with. Where only custom properties
    /// are read, that is CSS, whatever colours the file.
    pub fn indexed(path: &str, first_line: &str) -> Option<Self> {
        const STYLES: [&str; 6] = ["css", "less", "scss", "vue", "svelte", "astro"];
        let grammar = Self::detect(path, first_line).filter(|g| g.navigable());
        grammar.or_else(|| {
            let (_, extension) = path.rsplit_once('.')?;
            let styles = STYLES.iter().any(|s| extension.eq_ignore_ascii_case(s));
            styles.then_some(Self::Css)
        })
    }

    /// Whether navigation reads the syntax tree of this grammar.
    pub fn navigable(self) -> bool {
        use Grammar::*;
        matches!(
            self,
            Rust | Typescript
                | Tsx
                | Javascript
                | Jsx
                | Python
                | Go
                | C
                | Cpp
                | Java
                | CSharp
                | Php
        )
    }

    pub fn symbols(self, source: &str, deadline: Instant) -> Result<Symbols, Limit> {
        if self == Grammar::Css {
            return css::symbols(source, deadline);
        }
        let tree = self.parse(source, deadline)?;
        self.extract(source, &tree, deadline)
    }

    /// Try likely C++ declarations first to avoid parsing large templates
    /// as broken C. For ordinary array-heavy headers, prefer a clean C parse.
    /// Text alone never selects C++: confirm syntax after capture recovery.
    pub fn header_symbols(source: &str, deadline: Instant) -> Result<Symbols, Limit> {
        let c = if names_cpp(source) {
            None
        } else {
            let tree = Grammar::C.parse(source, deadline)?;
            if !(tree.root_node().has_error()
                || source.contains(['=', '*', '&']) && conditions::possible(&tree, deadline)?)
            {
                return Grammar::C.extract(source, &tree, deadline);
            }
            Some(tree)
        };
        let cpp = Grammar::Cpp.parse(source, deadline)?;
        let (recovered, bindings) = conditions::recover(source, &cpp, deadline)?;
        let tree = recovered.as_ref().unwrap_or(&cpp);
        // Prefer a clean alternative to C error recovery, even for a
        // condition declaration with no brackets or namespace keywords.
        let clean_cpp = !tree.root_node().has_error();
        if !bindings.typedefs.is_empty()
            || !bindings.loops.is_empty()
            || !bindings.uncertain.is_empty()
            || c.as_ref().is_some_and(|t| t.root_node().has_error()) && clean_cpp
        {
            return Grammar::Cpp.extract_tree(source, &cpp, recovered, bindings, deadline);
        }

        // When macros or other errors break both parses, check the syntax
        // around the binding itself. A namespace alias can also be a C
        // declaration with a typedef named namespace, so prefer a clean C tree in that case.
        let (cpp_only, namespace_use) = cpp_syntax(tree, deadline)?;
        if cpp_only {
            return Grammar::Cpp.extract_tree(source, &cpp, recovered, bindings, deadline);
        }
        let c = match c {
            Some(c) => c,
            None => Grammar::C.parse(source, deadline)?,
        };
        if c.root_node().has_error() && (clean_cpp || namespace_use) {
            Grammar::Cpp.extract_tree(source, &cpp, recovered, bindings, deadline)
        } else {
            Grammar::C.extract(source, &c, deadline)
        }
    }

    /// The grammar to colour a `.h` file with until the index has read it, and
    /// its parse. This is the choice `header_symbols` makes, without its
    /// repairs of misread C++, which cost a parse or more and seldom change
    /// the answer. A header whose C++ parse takes longer than `extra` is C.
    pub fn header(source: &str, deadline: Instant, extra: Duration) -> Result<(Self, Tree), Limit> {
        let c = if names_cpp(source) {
            None
        } else {
            let tree = Grammar::C.parse(source, deadline)?;
            if !tree.root_node().has_error() {
                return Ok((Grammar::C, tree));
            }
            Some(tree)
        };
        let limit = deadline.min(Instant::now() + extra);
        let cpp = Grammar::Cpp
            .parse(source, limit)
            .and_then(|tree| Ok((cpp_syntax(&tree, limit)?, tree)))
            .ok();
        if let Some(((true, _), tree)) = cpp {
            return Ok((Grammar::Cpp, tree));
        }
        let c = match c {
            Some(c) => c,
            None => Grammar::C.parse(source, deadline)?,
        };
        Ok(match cpp {
            Some(((_, namespace_use), cpp))
                if c.root_node().has_error() && (namespace_use || !cpp.root_node().has_error()) =>
            {
                (Grammar::Cpp, cpp)
            }
            _ => (Grammar::C, c),
        })
    }

    /// The tree must be the parse of this exact source and grammar.
    pub fn extract(self, source: &str, tree: &Tree, deadline: Instant) -> Result<Symbols, Limit> {
        let recovered = if self == Grammar::Rust && tree.root_node().has_error() {
            rust::recover_paths(source, deadline)?
        } else {
            None
        };
        let tree = recovered.as_ref().unwrap_or(tree);
        // Macro arguments are opaque token trees. For parenthesized invocations
        // containing closures, try the exact same text as an argument list.
        // Keep this only if the entire alternative parse is clean. Replacing
        // punctuation with a space preserves every position, including Unicode.
        let alternate = if self == Grammar::Rust && source.contains('|') && source.contains("!(") {
            imports::closure_arguments(source, tree, deadline)
        } else if self == Grammar::Cpp {
            let (recovered, bindings) = conditions::recover(source, tree, deadline)?;
            return self.extract_tree(source, tree, recovered, bindings, deadline);
        } else if self == Grammar::CSharp && tree.root_node().has_error() {
            csharp::extension_blocks(source, tree, deadline)?
        } else {
            None
        };
        self.extract_tree(source, tree, alternate, Default::default(), deadline)
    }

    fn extract_tree(
        self,
        source: &str,
        tree: &Tree,
        alternate: Option<Tree>,
        conditions: conditions::Bindings,
        deadline: Instant,
    ) -> Result<Symbols, Limit> {
        let tree = alternate.as_ref().unwrap_or(tree);
        let mut out = Symbols {
            parse_error: tree.root_node().has_error(),
            uncertain_bindings: tree.root_node().has_error(),
            // A caller can supply the imports for an included method call.
            rust_methods: (self == Grammar::Rust
                && (source.contains("chars") || source.contains("include")))
            .then(Box::default),
            ..Symbols::empty(self)
        };
        if !self.navigable() {
            return Ok(out);
        }
        if self == Grammar::Cpp {
            out.cpp.branches = cpp_branches(source);
        }
        let js_receivers = out.read_imports(source, tree, deadline)?;
        if self == Grammar::Python {
            out.python_all = python::read_all(tree.root_node(), source);
            out.python_deleted = python::module_deletions(tree.root_node(), source);
        }
        if self == Grammar::Rust && out.uncertain_bindings {
            // A parse error or truncated import list can hide any binding.
            // Actual globs below have a known scope at each include! site.
            out.rust_exports.prelude_overridden = true;
        }
        // C++ read with the C grammar: only C++ writes `::` outside comments,
        // strings and the operand lists of inline assembly.
        let mut c_cpp = false;
        if self == Grammar::C && tree.root_node().has_error() {
            cpp_tokens(tree, deadline, |node, parents| {
                c_cpp |= &source[node.byte_range()] == ":"
                    && source[node.end_byte()..].starts_with(':')
                    && !parents
                        .last()
                        .is_some_and(|p| p.kind().starts_with("gnu_asm"));
            })?;
        }
        // A cursor retains the ancestry and field edges in one pass. In
        // particular, don't search from the root for each identifier's parent.
        let mut cursor = tree.walk();
        let mut stack = Vec::new();
        let js = resolve::family(self) == Grammar::Typescript;
        let mut write_keys = HashSet::new();
        let mut call_writes: CallWrites<'_> = HashMap::new();
        let mut aliases = JavascriptAliases::new();
        let mut writes = Vec::new();
        let mut pool = HashMap::new();
        let mut binding_scopes = HashMap::new();
        let mut shadows = Vec::new();
        let mut declared = Vec::new();
        let mut namespaces = Namespaces::default();
        let mut external = false;
        let mut loop_writes = Vec::new();
        let mut php_block_variables = Vec::new();
        let mut oversized_rust_names = Vec::new();
        let mut rust_modules = rust::Modules::default();
        let mut count = 0;
        let mut last = 0;
        let mut column = 1;
        let mut directive_end = 0;
        let mut misread_end = 0;
        loop {
            let node = cursor.node();
            let kind = node.kind();
            external |= matches!(kind, "import_statement" | "export_statement") && stack.len() == 1
                || kind == "meta_property" && source[node.byte_range()].starts_with("import");
            count += 1;
            if count % 512 == 0 && Instant::now() >= deadline {
                return Err(Limit::Timeout);
            }
            if stack.len() > 256 || out.names.len() > 100_000 {
                return Err(Limit::Captures);
            }
            let field = cursor.field_name().unwrap_or("");
            if self == Grammar::Rust {
                if kind == "mod_item" {
                    if let Some(body) = node.child_by_field_name("body") {
                        out.rust_inline.push(range(body));
                    } else {
                        out.rust_exports.modules = true;
                        rust_modules.declare(node, &stack, source, &mut out);
                    }
                }
                if kind == "macro_invocation"
                    && let Some(methods) = &mut out.rust_methods
                    && let Some(path) = rust::included_file(node, source)
                {
                    methods.includes.push((rust::scope(&stack), path));
                }
                out.rust_open |= rust::opens(node, &stack, source);
                rust::record_root(&mut out, node, &stack, source);
            }
            if self == Grammar::CSharp {
                out.csharp.record(node, source, ty(kind))?;
                if kind == "query_expression" {
                    out.csharp.query(node, &mut binding_scopes);
                }
            }
            if self == Grammar::Python
                && matches!(kind, "default_parameter" | "typed_default_parameter")
                && let Some(function) = stack.iter().rev().nth(1).map(|e: &Edge<'_>| e.node)
                && function.child_by_field_name("type_parameters").is_some()
                && let Some(value) = node.child_by_field_name("value")
            {
                (out.python_defaults).push((range(value), function.start_byte() as u32));
            }
            if self == Grammar::Python
                && matches!(kind, "global_statement" | "nonlocal_statement")
                && let Some(item) = stack
                    .iter()
                    .rev()
                    .map(|e: &Edge<'_>| e.node)
                    .find(|n| matches!(n.kind(), "function_definition" | "class_definition"))
            {
                let body = scope_range(self, item);
                // A class's `global` reaches only the class's own scope.
                let class = (item.kind() == "class_definition")
                    .then(|| stack.iter().rposition(|e| e.node == item))
                    .flatten();
                let mut cursor = node.walk();
                let names = node.named_children(&mut cursor);
                for name in names.filter(|n| n.kind() == "identifier") {
                    let name = intern(&mut pool, &source[name.byte_range()]);
                    // The body then names the outer binding, not a type parameter.
                    for d in out.definitions.get_mut(&name).into_iter().flatten() {
                        if d.type_parameter && d.scope.start == item.start_byte() as u32 {
                            d.hidden = body.clone();
                            d.class_global = class.map(|i| i as u8);
                        }
                    }
                    if item.kind() == "function_definition" {
                        let global = kind == "global_statement";
                        declared.push(python::Declared {
                            scope: body.start,
                            name,
                            global,
                        });
                    }
                }
            }
            if self == Grammar::Go && kind == "dot" {
                out.uncertain_bindings = true;
            }
            if kind == "for_statement"
                && let Some(&name) = conditions.loops.get(&node.start_byte())
            {
                binding_scopes.insert(name, range(node));
            }
            if let Some(owner) = container(self, node, source) {
                if let Some(name) = imports::unquote(owner) {
                    let implicit = node
                        .child_by_field_name("body")
                        .is_some_and(implicit_exports);
                    namespaces
                        .modules
                        .insert(node.start_byte(), (intern(&mut pool, name), implicit));
                }
                out.containers.push((range(node), intern(&mut pool, owner)));
                for (name, body) in namespace_parts(node) {
                    out.containers
                        .push((body, intern(&mut pool, &source[name.byte_range()])));
                }
            }
            if self == Grammar::Cpp
                && matches!(
                    kind,
                    "declaration" | "labeled_statement" | "expression_statement"
                )
                && cpp_directive(node, source)
            {
                directive_end = node.end_byte();
            }
            // Type arguments stay on their type's line. Without a semicolon
            // before it, the grammar reads the next signature's parameters as
            // arguments of the type that ends the line above.
            if kind == "type_arguments"
                && resolve::family(self) == Grammar::Typescript
                && stack
                    .last()
                    .is_some_and(|p| p.node.kind() == "generic_type")
                && node
                    .prev_sibling()
                    .is_some_and(|name| name.end_position().row < node.start_position().row)
            {
                misread_end = misread_end.max(node.end_byte());
            }
            if self == Grammar::Cpp && node.has_error() {
                cpp_misread(&mut out.cpp, node, source, &mut pool);
            }
            if self == Grammar::Java
                && let Some(supertypes) = java_supertypes(node, source)
            {
                let supertypes = supertypes
                    .into_iter()
                    .map(|t| intern(&mut pool, t))
                    .collect();
                let body =
                    (node.named_children(&mut node.walk())).find(|c| c.kind().ends_with("body"));
                let body = body.map_or(node.end_byte(), |b| b.start_byte()) as u32;
                out.java_derived.push((range(node), body, supertypes));
            }
            // Member-type precedence models only simple names in the bodies
            // of ordinary top-level or member classes, interfaces and enums.
            // Exclude a whole unsupported scope, including its header and any
            // declarations that would otherwise look like outer members.
            if self == Grammar::Java
                && match kind {
                    "record_declaration"
                    | "annotation_type_declaration"
                    | "permits"
                    | "scoped_type_identifier" => true,
                    "class_declaration" | "enum_declaration" | "interface_declaration" => {
                        !matches!(
                            node.parent().map(|p| p.kind()),
                            Some(
                                "program"
                                    | "class_body"
                                    | "interface_body"
                                    | "enum_body_declarations"
                            )
                        )
                    }
                    "class_body" => matches!(
                        node.parent().map(|p| p.kind()),
                        Some("object_creation_expression" | "enum_constant")
                    ),
                    "object_creation_expression" => {
                        node.child(0).is_some_and(|c| c.kind() != "new")
                    }
                    _ => false,
                }
            {
                out.java_excluded.push(range(node));
            }
            if self == Grammar::Java && node.kind() == "switch_label" {
                let mut cursor = node.walk();
                (out.java_cases).extend(
                    (node.named_children(&mut cursor))
                        .filter(|c| c.kind() == "identifier")
                        .map(|c| c.start_byte() as u32),
                );
            }
            // Error recovery can drop a namespace or invent a qualifier.
            if self == Grammar::Cpp && !tree.root_node().has_error() {
                cpp_scopes(&mut out.cpp, node, source, &mut pool);
            }
            if js
                && kind == "variable_declarator"
                && let Some(name) = node.child_by_field_name("name")
                && name.kind() == "identifier"
                && let Some(value) = node.child_by_field_name("value")
                && value.byte_range().len() <= 256
                && ["Object.", "Reflect.", ".bind("]
                    .iter()
                    .any(|helper| source[value.byte_range()].contains(helper))
                && let Some(list) = node.parent().and_then(|d| d.parent())
                && matches!(
                    list.kind(),
                    "program" | "statement_block" | "switch_case" | "switch_default"
                )
            {
                let scope = node.end_byte()..list.end_byte();
                aliases
                    .entry(&source[name.byte_range()])
                    .or_default()
                    .push((scope, value));
            }
            let site = Site {
                source,
                ancestors: &stack,
                field,
                node,
                grammar: self,
                typedefs: &conditions.typedefs,
                aliases: &aliases,
                receivers: &js_receivers,
                c_cpp,
            };
            if js {
                // The Node wrapper exposes its loader as arguments[1].
                // Escaped identifiers can also spell any wrapper binding.
                if is_name(kind)
                    && (source[node.byte_range()].contains('\\')
                        || &source[node.byte_range()] == "arguments"
                            && !stack.iter().any(|e| {
                                function(e.node.kind()) && e.node.kind() != "arrow_function"
                            }))
                {
                    out.unsafe_loader = true;
                }
                if matches!(kind, "member_expression" | "subscript_expression")
                    && (matches!(site.javascript_write(), Some(JavascriptWrite::Binding))
                        || stack.last().is_some_and(|p| {
                            p.node.kind() == "unary_expression"
                                && p.node
                                    .child_by_field_name("operator")
                                    .is_some_and(|op| op.kind() == "delete")
                        }))
                    && let Some(key) = node.child_by_field_name("property").or_else(|| {
                        node.child_by_field_name("index")
                            .map(javascript_ungroup)
                            .filter(|k| matches!(k.kind(), "string" | "template_string"))
                    })
                {
                    let text = source[key.byte_range()].trim_matches(['\'', '"', '`']);
                    out.member_writes
                        .push((javascript_identifier(text).into(), key.start_byte() as u32));
                }
                if let Some((_, pending)) = call_writes.get(&node.id()) {
                    for write in pending {
                        if let JavascriptWrite::Members { keys, .. } = write {
                            for key in keys.iter().flatten() {
                                out.member_writes.push((
                                    intern(&mut pool, &source[key.byte_range()]),
                                    key.start_byte() as u32,
                                ));
                            }
                        }
                    }
                }
                if kind == "class_heritage"
                    && let Some(class) = stack.last()
                    && let Some(name) = class.node.child_by_field_name("name")
                {
                    out.js_derived.insert(name.start_byte() as u32);
                }
                if matches!(kind, "call_expression" | "new_expression") {
                    javascript_call_writes(&site, &mut call_writes, &mut write_keys)?;
                }
                // Quoted and computed class keys are not identifier nodes.
                if matches!(field, "name" | "property")
                    && matches!(kind, "string" | "computed_property_name")
                    && stack.last().is_some_and(|e| {
                        matches!(
                            e.node.kind(),
                            "field_definition" | "public_field_definition" | "method_definition"
                        )
                    })
                    && let Some(receiver) = site.javascript_this()
                {
                    let key = javascript_key(node, source);
                    // A computed method can replace a sibling, but unlike a
                    // field it cannot hide a method on a derived prototype.
                    if key.is_none()
                        && stack
                            .last()
                            .is_some_and(|e| e.node.kind() == "method_definition")
                    {
                        out.js_dynamic_methods.insert(receiver);
                    } else {
                        record_class_write(&mut out.js_writes, receiver, &[key], source);
                    }
                    mark_write_keys(&mut write_keys, &[key]);
                }
                if kind == "this"
                    && let Some(receiver) = site.javascript_this()
                {
                    for write in site.javascript_writes(&mut call_writes) {
                        if let JavascriptWrite::Members { prototype, keys } = write
                            && (!prototype || receiver.is_static)
                        {
                            let mut receiver = receiver;
                            receiver.is_static &= !prototype;
                            record_class_write(&mut out.js_writes, receiver, &keys, source);
                            mark_write_keys(&mut write_keys, &keys);
                        }
                    }
                }
            }
            let write_key = js && write_keys.remove(&node.id());
            let symbol = node.is_named()
                && !node.is_missing()
                // The placeholder name in a recovered C# header isn't a symbol.
                && !(self == Grammar::CSharp && alternate.is_some() && field == "name"
                    && node.parent().is_some_and(|p| csharp::generic_block(p, source)))
                && (write_key
                    || is_name(kind)
                    || (self == Grammar::Go && kind == "iota")
                    || (self == Grammar::CSharp && kind == "implicit_parameter")
                    || (self == Grammar::Rust && kind == "shorthand_field_identifier")
                    || (self == Grammar::Php && php_defined_name(node, &stack, source)))
                && node.end_byte() > node.start_byte();
            if symbol && node.end_byte() - node.start_byte() <= 512 {
                let token = &source[node.byte_range()];
                let point = node.start_position();
                let start = node.start_byte() - point.column;
                if last < start {
                    last = start;
                    column = 1
                }
                if node.start_byte() >= last && !token.contains('\n') {
                    column += source[last..node.start_byte()].chars().count() as u32;
                    let width = token.chars().count() as u32;
                    let span = Span {
                        line: point.row as u32 + 1,
                        columns: [column, column + width - 1],
                    };
                    column += width;
                    last = node.end_byte();
                    let name = if self == Grammar::CSharp {
                        match csharp::identifier(token) {
                            std::borrow::Cow::Borrowed(key) => intern(&mut pool, key),
                            std::borrow::Cow::Owned(key) => key.into(),
                        }
                    } else {
                        intern(&mut pool, token)
                    };
                    let mut n = Occurrence {
                        name,
                        span,
                        byte: node.start_byte() as u32,
                        python_class: 0,
                        body_start: 0,
                        role: Role::Read,
                        receiver: None,
                        kind: OccurrenceKind::Reference,
                        qualified: false,
                    };
                    site.usage(&mut n, &mut pool);
                    if self == Grammar::Rust {
                        rust::namespace(&mut out, node, field, &stack, source);
                    }
                    if let Some(methods) = &mut out.rust_methods {
                        if let Some(raw) = token.strip_prefix("r#") {
                            // The same binding can be spelled with or without r#.
                            methods.uncertain.insert(intern(&mut pool, raw));
                        }
                        if let Some(receiver) = site.rust_receiver(&n, &out.names) {
                            methods.calls.insert(n.byte, receiver);
                        }
                    }
                    // A closure's `use ($x)` names the enclosing `$x`, even
                    // where the closure assigns `$x`. With `use (&$x)` it
                    // assigns that same `$x`.
                    if self == Grammar::Php
                        && let [.., closure, clause, variable] = &stack[..]
                        && clause.node.kind() == "anonymous_function_use_clause"
                        && variable.node.kind() == "variable_name"
                        && let Some(scope) = closure.node.child_by_field_name("parameters")
                    {
                        n.body_start = closure.node.start_byte() as u32;
                        (out.php_captures).insert((scope.start_byte() as u32, n.name.clone()));
                    }
                    site.reference_context(
                        &mut n,
                        &mut out,
                        &mut shadows,
                        &mut loop_writes,
                        &mut namespaces,
                        &mut rust_modules,
                    );
                    if js
                        && matches!(kind, "identifier" | "shorthand_property_identifier_pattern")
                        && js_receivers.contains(token)
                    {
                        for write in site.javascript_writes(&mut call_writes) {
                            if let JavascriptWrite::Members { keys, .. } = &write {
                                mark_write_keys(&mut write_keys, keys);
                            }
                            writes.push((out.names.len(), write));
                        }
                    }
                    if js
                        && n.receiver.as_deref() == Some("this")
                        && let Some(receiver) = site.javascript_this()
                    {
                        out.js_this.insert(n.byte, receiver);
                    }
                    if node.start_byte() < directive_end {
                        out.cpp.directive_bytes.insert(n.byte);
                        out.cpp.directives.insert(n.name.clone());
                    }
                    if node.start_byte() < misread_end {
                        n.kind = OccurrenceKind::Unbound;
                    }
                    if let Some(mut def) = site.binding(
                        &n,
                        &mut pool,
                        &mut out,
                        write_key,
                        binding_scopes.remove(&n.byte),
                        &mut namespaces,
                    ) {
                        if def.js_member && site.field == "key" || js && def.kind == Kind::Module {
                            // The literal declares the property at this position,
                            // and `namespace a.b` declares `b`.
                            n.receiver = None;
                        }
                        if conditions.uncertain.contains(&n.byte) {
                            def.uncertain_from = n.byte;
                        }
                        def.pos = out.names.len() as u32;
                        let defs = out.definitions.entry(n.name.clone()).or_default();
                        if self == Grammar::Go {
                            // A name the grammar read as a type (see `declarator`).
                            if def.kind == Kind::Parameter {
                                n.role = Role::Read;
                            }
                            for scope in site.go_type_case_scopes().into_iter().skip(1) {
                                defs.push(Definition {
                                    scope,
                                    ..def.clone()
                                });
                            }
                        }
                        if self == Grammar::Php && node.kind() == "string_content" {
                            out.php_defines.insert(n.byte, php_define_reach(&stack));
                        }
                        if self == Grammar::Php
                            && let Some(catch) = php_block_variable(&stack)
                        {
                            php_block_variables.push((n.name.clone(), def.pos, catch));
                        }
                        defs.push(def);
                        n.kind = OccurrenceKind::Definition;
                    } else if js && kind == "shorthand_property_identifier_pattern" {
                        n.kind = OccurrenceKind::Unbound;
                    } else if self == Grammar::CSharp
                        && n.receiver.is_none()
                        && n.role != Role::Type
                        && site.implicit_accessor(&n.name, token)
                    {
                        out.csharp.implicit_accessors.push(n.byte);
                    } else if self == Grammar::CSharp && site.csharp_outside_primary(&n.name) {
                        out.csharp.outside_primary.push(n.byte);
                    }
                    out.names.push(n);
                }
            } else if symbol && out.rust_methods.is_some() {
                oversized_rust_names.push(&source[node.byte_range()]);
            }
            if cursor.goto_first_child() {
                stack.push(Edge { node, field });
                continue;
            }
            while !cursor.goto_next_sibling() {
                if !cursor.goto_parent() {
                    out.bind_declared(declared);
                    // A quoted module in an external module is an augmentation.
                    if external {
                        out.js_ambient.clear();
                    }
                    // An unplaced package supplies no known namespace. Keep the
                    // ordinary type lookup for the name after the dot.
                    if matches!(self, Grammar::Typescript | Grammar::Tsx) {
                        let packages: HashSet<_> = out
                            .imports
                            .iter()
                            .filter(|i| !i.module.starts_with('.'))
                            .map(|i| i.alias.as_str())
                            .collect();
                        for n in &mut out.names {
                            if (n.role == Role::Type || n.kind == OccurrenceKind::TypeQualifier)
                                && let Some(root) =
                                    n.receiver.as_deref().and_then(|r| r.split('.').next())
                                && packages.contains(root)
                            {
                                n.receiver = None;
                                n.kind = OccurrenceKind::Unbound;
                            }
                        }
                    }
                    // A bound helper in a variable names its target before the call.
                    for (target, pending) in call_writes.into_values() {
                        let byte = target.start_byte() as u32;
                        if target.kind() == "identifier"
                            && js_receivers.contains(&source[target.byte_range()])
                            && let Ok(pos) = out.names.binary_search_by_key(&byte, |n| n.byte)
                        {
                            writes.extend(pending.into_iter().map(|write| (pos, write)));
                        }
                    }
                    if !js_receivers.is_empty() {
                        out.check_javascript_writes(writes, source, deadline)?;
                    }
                    // A loop may assign through a local declared later in the
                    // file. Only an unbound target can replace a global.
                    for pos in loop_writes {
                        let n = &out.names[pos];
                        if !out
                            .definitions
                            .get(&n.name)
                            .is_some_and(|defs| defs.iter().any(|d| d.visible_at(n)))
                        {
                            out.uncertain_names.insert(n.name.clone());
                        }
                    }
                    if let Some(methods) = &mut out.rust_methods
                        && !methods.calls.is_empty()
                        && (!oversized_rust_names.is_empty() || !source.is_ascii())
                    {
                        methods.check_spellings(&pool, &oversized_rust_names, deadline)?;
                    }
                    // `foreach ($xs as &$x)`, `foreach ($xs as [$a, $b])` and
                    // `catch (E $e)` declare the variable for their block.
                    // Where the function assigns it elsewhere too (for a catch
                    // variable, inside its clause), the block is one more
                    // assignment of the function's variable.
                    for (name, pos, catch) in php_block_variables {
                        if Instant::now() >= deadline {
                            return Err(Limit::Timeout);
                        }
                        let byte = out.names[pos as usize].byte;
                        let Some(defs) = out.definitions.get_mut(&name) else {
                            continue;
                        };
                        let outer = (defs.iter())
                            .filter(|d| d.pos != pos && d.scope.contains(&byte))
                            .filter(|d| {
                                let at = out.names[d.pos as usize].byte;
                                catch.as_ref().is_none_or(|clause| clause.contains(&at))
                            })
                            .map(|d| d.scope.clone())
                            .min_by_key(|s| s.end - s.start);
                        if let Some(scope) = outer
                            && let Some(d) = defs.iter_mut().find(|d| d.pos == pos)
                        {
                            d.scope = scope;
                        }
                    }
                    namespaces.suppress(&mut out.names, deadline)?;
                    suppress_shadowed_references(&mut out.names, shadows);
                    const REPLACED: char = char::REPLACEMENT_CHARACTER;
                    out.misread = source.contains(REPLACED)
                        && (code_beyond_ascii(source, tree)
                            || out.paths().any(|path| path.contains(REPLACED)));
                    return Ok(out);
                }
                stack.pop();
            }
        }
    }
}

type Pool<'s> = HashMap<&'s str, Name>;
fn intern<'s>(pool: &mut Pool<'s>, s: &'s str) -> Name {
    pool.entry(s).or_insert_with(|| s.into()).clone()
}

// Reopened TypeScript namespaces share exported bindings, but private
// children belong to a single block. Intern each path one segment at a
// time so A.B and A { export namespace B ... } share the same identity.
#[derive(Default)]
struct Namespaces {
    modules: HashMap<usize, (Name, bool)>,
    ids: HashMap<(usize, usize, Name), usize>,
    owner: HashMap<usize, usize>,
    implicit: HashSet<usize>,
    bodies: Vec<(std::ops::Range<u32>, usize)>,
    exports: HashMap<usize, HashSet<Name>>,
}

fn implicit_exports(body: Node<'_>) -> bool {
    !body.named_children(&mut body.walk()).any(|child| {
        child.kind() == "export_statement" && child.child_by_field_name("declaration").is_none()
    })
}

impl Namespaces {
    fn segment(
        &mut self,
        scope: usize,
        body: Node<'_>,
        first: bool,
        outer: &[Edge<'_>],
        name: &Name,
    ) {
        // A dotted continuation uses the previous segment's body as its scope.
        let exported = !first
            || self.implicit.contains(&scope)
            || outer
                .iter()
                .rev()
                .find(|e| e.node.kind() != "ambient_declaration")
                .is_some_and(|e| e.node.kind() == "export_statement");
        let parent = if exported {
            self.owner.get(&scope).copied()
        } else {
            None
        };
        let (parent, private) = parent.map_or((0, scope), |id| (id, 0));
        if parent != 0 {
            self.exports.entry(parent).or_default().insert(name.clone());
        }
        let next = self.ids.len() + 1;
        let id = *self
            .ids
            .entry((parent, private, name.clone()))
            .or_insert(next);
        // A declare namespace and its nested namespaces export members
        // implicitly unless this block has its own export list. An export
        // modifier on a declaration leaves that default in place.
        if first
            && outer.iter().any(|e| e.node.kind() == "ambient_declaration")
            && implicit_exports(body)
        {
            self.implicit.insert(body.start_byte());
        }
        self.owner.insert(body.start_byte(), id);
        self.bodies.push((range(body), id));
    }

    fn export(&mut self, mut outer: &[Edge<'_>], name: &Name) {
        while let [rest @ .., edge] = outer
            && matches!(
                edge.node.kind(),
                "lexical_declaration" | "variable_declaration" | "ambient_declaration"
            )
        {
            outer = rest;
        }
        let block = match outer {
            [.., block, export] if export.node.kind() == "export_statement" => block,
            [.., block] if self.implicit.contains(&block.node.start_byte()) => block,
            _ => return,
        };
        if let Some(&id) = self.owner.get(&block.node.start_byte()) {
            self.exports.entry(id).or_default().insert(name.clone());
        }
    }

    fn suppress(self, names: &mut [Occurrence], deadline: Instant) -> Result<(), Limit> {
        // Visit only the names in each body, bounded by the parser depth
        // limit. Never copy every export into every reopening.
        for (body, id) in self.bodies {
            let Some(exports) = self.exports.get(&id) else {
                continue;
            };
            if Instant::now() >= deadline {
                return Err(Limit::Timeout);
            }
            let start = names.partition_point(|n| n.byte < body.start);
            for n in names[start..].iter_mut().take_while(|n| n.byte < body.end) {
                if n.kind == OccurrenceKind::Reference && exports.contains(&n.name) {
                    n.kind = OccurrenceKind::Other;
                }
            }
        }
        Ok(())
    }
}

// These bindings rule out a catalog answer without establishing a jump.
// Sweep in source order so nested scopes cost no extra space per occurrence.
fn suppress_shadowed_references(
    names: &mut [Occurrence],
    mut shadows: Vec<(std::ops::Range<u32>, Name)>,
) {
    if shadows.is_empty() {
        return;
    }
    shadows.sort_unstable_by_key(|(scope, _)| scope.start);
    let mut pending = shadows.into_iter().peekable();
    let mut ends = HashMap::<Name, u32>::new();
    for n in names {
        while let Some((scope, name)) = pending.next_if(|(scope, _)| scope.start <= n.byte) {
            let end = ends.entry(name).or_default();
            *end = (*end).max(scope.end);
        }
        if n.kind == OccurrenceKind::Reference
            && ends
                .get(n.receiver.as_ref().unwrap_or(&n.name))
                .is_some_and(|end| n.byte < *end)
        {
            n.kind = OccurrenceKind::Other;
        }
    }
}

fn range(node: Node<'_>) -> std::ops::Range<u32> {
    node.start_byte() as u32..node.end_byte() as u32
}

// A switch's case clauses share one lexical environment. Its discriminant
// runs outside that environment. A var ignores both switch and loop blocks,
// but is unavailable in the enclosing function's parameter defaults.
fn javascript_scope<'t>(
    declaration: Node<'t>,
    mut ancestors: impl Iterator<Item = Node<'t>>,
) -> Option<std::ops::Range<u32>> {
    let var = if declaration.kind() == "for_in_statement" {
        // A loop can assign to an existing name without declaring it.
        if declaration.child_by_field_name("kind")?.kind() != "var" {
            return Some(range(declaration));
        }
        true
    } else {
        ancestors.next()?.kind() == "variable_declaration"
    };
    for node in ancestors {
        let k = node.kind();
        if function(k) || matches!(k, "class_static_block" | "internal_module") {
            return Some(range(node.child_by_field_name("body")?));
        }
        if !var
            && matches!(
                k,
                "statement_block" | "switch_body" | "for_statement" | "for_in_statement"
            )
        {
            return Some(range(node));
        }
    }
    Some(0..u32::MAX)
}

#[derive(Clone)]
enum JavascriptWrite<'t> {
    Binding,
    Members {
        prototype: bool,
        keys: Arc<[Option<Node<'t>>]>,
    },
}

impl JavascriptWrite<'_> {
    // Only the immediate receiver is changed. The one nested receiver
    // we can also identify is the prototype of a named class.
    fn prototype(&self, source: &str) -> Option<bool> {
        match self {
            Self::Binding => Some(false),
            Self::Members {
                prototype: false,
                keys,
            } if matches!(keys.as_ref(), [Some(key)] if &source[key.byte_range()] == "prototype") => {
                Some(true)
            }
            _ => None,
        }
    }
}

fn mark_write_keys(marked: &mut HashSet<usize>, keys: &[Option<Node<'_>>]) {
    marked.extend(
        keys.iter()
            .flatten()
            .filter(|k| k.kind() != "shorthand_property_identifier")
            .map(Node::id),
    );
}

fn record_class_write(
    writes: &mut HashSet<(JsThis, Option<Name>)>,
    receiver: JsThis,
    keys: &[Option<Node<'_>>],
    source: &str,
) {
    writes.extend(
        keys.iter()
            .map(|key| (receiver, key.map(|k| source[k.byte_range()].into()))),
    );
}

fn javascript_recovered_target(node: Node<'_>) -> bool {
    let mut next = node.next_sibling();
    while let Some(comment) = next.filter(|n| n.kind() == "comment") {
        next = comment.next_sibling();
    }
    if let Some(error) = next.filter(|n| n.is_error()) {
        next = error.child(0);
    }
    next.is_some_and(|n| matches!(n.kind(), "=" | "of"))
}

fn javascript_ungroup(mut node: Node<'_>) -> Node<'_> {
    while matches!(
        node.kind(),
        "parenthesized_expression"
            | "non_null_expression"
            | "as_expression"
            | "satisfies_expression"
            | "type_assertion"
    ) {
        let Some(inner) = node
            .named_children(&mut node.walk())
            .find(|n| !matches!(n.kind(), "comment" | "type_arguments"))
        else {
            break;
        };
        node = inner;
    }
    node
}

// Compare a write with the exported key even when the writer escaped it.
fn javascript_identifier(text: &str) -> String {
    let mut value = String::new();
    let mut rest = text;
    while let Some((prefix, escape)) = rest.split_once('\\') {
        let Some((hex, suffix)) = (if let Some(escaped) = escape.strip_prefix('u') {
            escaped
                .strip_prefix('{')
                .and_then(|s| s.split_once('}'))
                .or_else(|| escaped.split_at_checked(4))
        } else {
            escape.strip_prefix('x').and_then(|s| s.split_at_checked(2))
        }) else {
            break;
        };
        let Some(c) = u32::from_str_radix(hex, 16).ok().and_then(char::from_u32) else {
            break;
        };
        value.push_str(prefix);
        value.push(c);
        rest = suffix;
    }
    value.push_str(rest);
    value
}

fn javascript_property<'t>(node: Node<'t>, source: &str) -> Option<Node<'t>> {
    if let Some(property) = node.child_by_field_name("property") {
        return javascript_key(property, source);
    }
    javascript_literal_key(node.child_by_field_name("index")?)
}

fn javascript_key<'t>(key: Node<'t>, source: &str) -> Option<Node<'t>> {
    match key.kind() {
        "property_identifier" | "private_property_identifier" | "shorthand_property_identifier"
            if key.byte_range().len() <= 512 && !source[key.byte_range()].contains('\\') =>
        {
            Some(key)
        }
        "computed_property_name" => javascript_literal_key(
            key.named_children(&mut key.walk())
                .find(|n| n.kind() != "comment")?,
        ),
        _ => javascript_literal_key(key),
    }
}

fn javascript_literal_key(key: Node<'_>) -> Option<Node<'_>> {
    let key = javascript_ungroup(key);
    // A single literal fragment excludes escapes and interpolations.
    if matches!(key.kind(), "string" | "template_string") && key.named_child_count() == 1 {
        let text = key.named_child(0)?;
        if text.kind() == "string_fragment" && text.byte_range().len() <= 512 {
            return Some(text);
        }
    }
    None
}

// Follow one structural alternative at a time. Replay only when a choice
// mattered to decoding the call (callee, list, slot key, etc.). This keeps
// each argument list together, without constructing a product of arrays.
// Every replay consumes the same call budget, even if it finds no mutator.
#[derive(Default)]
struct JavascriptChoices {
    path: Vec<usize>,
    depth: usize,
    next: Option<usize>,
}

impl JavascriptChoices {
    fn pick(&mut self, count: usize) -> usize {
        if count <= 1 {
            return 0;
        }
        let index = self.path.get(self.depth).copied().unwrap_or(0);
        if index + 1 < count {
            self.next = Some(self.depth);
        }
        self.depth += 1;
        index
    }

    fn advance(&mut self) -> bool {
        let Some(depth) = self.next.take() else {
            return false;
        };
        self.path.resize(depth + 1, 0);
        self.path[depth] += 1;
        self.depth = 0;
        true
    }

    fn value<'t>(&mut self, node: Node<'t>) -> Node<'t> {
        self.select(node, false)
    }

    fn select<'t>(&mut self, mut node: Node<'t>, scalar: bool) -> Node<'t> {
        loop {
            node = javascript_value(node);
            // Unlike a receiver, a key or length can be falsy (e.g. 0 && 1).
            let fields = if scalar
                && node
                    .child_by_field_name("operator")
                    .is_some_and(|op| matches!(op.kind(), "&&" | "&&="))
            {
                &["left", "right"][..]
            } else {
                javascript_object_fields(node)
            };
            if fields.is_empty() {
                return node;
            }
            let Some(child) = node.child_by_field_name(fields[self.pick(fields.len())]) else {
                return node;
            };
            node = child;
        }
    }

    fn builtin<'s>(&mut self, object: Node<'_>, source: &'s str) -> Option<&'s str> {
        if object.kind() == "identifier" {
            return Some(&source[object.byte_range()]);
        }
        let global = self.value(object.child_by_field_name("object")?);
        if !matches!(
            &source[global.byte_range()],
            "globalThis" | "window" | "global" | "self"
        ) {
            return None;
        }
        Some(&source[self.method(object, source)?.byte_range()])
    }

    fn method<'t>(&mut self, node: Node<'t>, source: &str) -> Option<Node<'t>> {
        if let Some(index) = node.child_by_field_name("index") {
            javascript_literal_key(self.value(index))
        } else {
            javascript_property(node, source)
        }
    }
}

// A literal array and Array.of expose the same slots. A concat chain on
// either appends arguments, flattening each array argument by one level.
// Collect the segments backwards so the work stack visits the base first.
fn javascript_array_parts<'t>(
    mut node: Node<'t>,
    source: &str,
    flatten: usize,
    choices: &mut JavascriptChoices,
) -> Option<Vec<(Node<'t>, usize)>> {
    let mut parts = Vec::new();
    while node.kind() == "call_expression" {
        let function = choices.value(node.child_by_field_name("function")?);
        let object = choices.value(function.child_by_field_name("object")?);
        let method = choices.method(function, source)?;
        let args = node.child_by_field_name("arguments")?;
        match &source[method.byte_range()] {
            "of" if choices.builtin(object, source) == Some("Array") => {
                node = args;
                break;
            }
            "concat" => {
                parts.push((args, flatten + 1));
                node = object;
            }
            _ => return None,
        }
    }
    if !matches!(node.kind(), "arguments" | "array") {
        return None;
    }
    parts.push((node, flatten));
    Some(parts)
}

// An opaque spread can supply any number of arguments, including none.
// Keep it as a marker for that uncertainty.
fn javascript_arguments<'t>(
    args: Node<'t>,
    source: &str,
    choices: &mut JavascriptChoices,
) -> Option<Vec<Node<'t>>> {
    let mut pending = Vec::new();
    let mut result = Vec::new();
    let mut parts = javascript_array_parts(args, source, 0, choices)?;
    loop {
        for (list, flatten) in parts.drain(..) {
            let start = pending.len();
            let mut empty = true;
            for child in list.children(&mut list.walk()) {
                match child.kind() {
                    "comment" => continue,
                    "," => {
                        // An elision in a spread array still occupies a slot.
                        if empty {
                            pending.push((child, 0));
                        }
                        empty = true;
                    }
                    _ if child.is_named() => {
                        pending.push((child, flatten));
                        empty = false;
                    }
                    _ => {}
                }
            }
            pending[start..].reverse();
        }
        let Some((mut arg, flatten)) = pending.pop() else {
            return Some(result);
        };
        // A spread supplies elements to this level. A concat argument
        // consumes one flattening step if it is itself a visible array.
        let nested = if arg.kind() == "spread_element" {
            arg.named_children(&mut arg.walk())
                .find(|n| n.kind() != "comment")
                .and_then(|n| javascript_array_parts(choices.value(n), source, flatten, choices))
        } else if flatten > 0 {
            arg = choices.value(arg);
            javascript_array_parts(arg, source, flatten - 1, choices)
        } else {
            None
        };
        if let Some(nested) = nested {
            parts = nested;
        } else {
            result.push(arg);
        }
    }
}

const JAVASCRIPT_CALL_BUDGET: usize = 256;

// Numeric property names are converted to strings, whereas length uses
// ToLength (including truncation). Unrecognized expressions stay uncertain.
fn javascript_number(text: &str) -> Option<f64> {
    let text = text.trim().replace('_', "");
    for (prefix, radix) in [("0x", 16), ("0b", 2), ("0o", 8)] {
        if text
            .get(..2)
            .is_some_and(|s| s.eq_ignore_ascii_case(prefix))
        {
            return u64::from_str_radix(&text[2..], radix)
                .ok()
                .map(|n| n as f64);
        }
    }
    text.parse().ok()
}

// apply also accepts array-like objects. Collect literal spreads in order,
// then read slots by index. A computed key may overwrite any one slot.
// Never allocate according to an unchecked length or property index.
fn javascript_array_like<'t>(
    object: Node<'t>,
    source: &str,
    choices: &mut JavascriptChoices,
) -> Option<Vec<Node<'t>>> {
    // Each wrapper consumes at most three leading arguments. Reflect.set
    // can then write to the fourth slot.
    const MAX: usize = 3 * JAVASCRIPT_CALL_BUDGET + 4;
    let mut length = Some(0);
    let mut slots = Vec::new();
    let mut pending = vec![object];
    while let Some(entry) = pending.pop() {
        if entry.kind() == "object" {
            let start = pending.len();
            pending.extend(entry.named_children(&mut entry.walk()));
            pending[start..].reverse();
            continue;
        }
        if entry.kind() == "comment" {
            continue;
        }
        if entry.kind() == "spread_element" {
            let spread = choices.value(
                entry
                    .named_children(&mut entry.walk())
                    .find(|n| n.kind() != "comment")?,
            );
            if spread.kind() == "object" {
                pending.push(spread);
            } else if let Some(items) = javascript_arguments(spread, source, choices) {
                // Array indices are enumerable. Its length is not. After
                // an opaque spread, later elements have uncertain indices.
                let mut known = true;
                for (i, item) in items.into_iter().enumerate() {
                    known &= item.kind() != "spread_element";
                    if item.kind() != "," {
                        slots.push((known.then_some(i), item));
                    }
                }
            } else {
                length = None;
            }
            continue;
        }
        let mut key = entry
            .child_by_field_name("key")
            .or_else(|| entry.child_by_field_name("name"))
            .unwrap_or(entry);
        if key.kind() == "computed_property_name" {
            key = choices.select(
                key.named_children(&mut key.walk())
                    .find(|n| n.kind() != "comment")?,
                true,
            );
        }
        let value = entry.child_by_field_name("value").unwrap_or(entry);
        let key = javascript_key(key, source).unwrap_or(key);
        let name = &source[key.byte_range()];
        let index = match key.kind() {
            "number" => javascript_number(name.trim_end_matches('n'))
                .map(|n| if n.fract() == 0.0 { n as usize } else { MAX }),
            "property_identifier" | "shorthand_property_identifier" | "string_fragment"
                if !name.contains('\\') =>
            {
                if name == "length" {
                    let value = choices.select(value, true);
                    let value = javascript_literal_key(value).unwrap_or(value);
                    length = matches!(
                        value.kind(),
                        "number" | "string_fragment" | "unary_expression"
                    )
                    .then(|| javascript_number(&source[value.byte_range()]))
                    .flatten()
                    .map(|n| (n as usize).min(MAX));
                    continue;
                }
                let Ok(index) = name.parse::<usize>() else {
                    continue;
                };
                if index.to_string() != name {
                    continue;
                }
                Some(index)
            }
            _ => None,
        };
        if index.is_none() && choices.pick(2) == 0 {
            // An unknown key could be "length" instead of an index.
            length = None;
        } else {
            slots.push((index, value));
        }
    }
    // A nonliteral length can include all visible entries or end earlier
    // (for instance before Reflect.set's optional receiver).
    let length = length.unwrap_or_else(|| {
        let end = slots
            .iter()
            .filter_map(|(i, _)| *i)
            .filter(|i| *i < MAX)
            .max()
            .map_or(0, |i| i + 1);
        choices.pick(end.max(4) + 1)
    });
    let mut values = vec![object.child(0)?; length];
    for (index, value) in slots {
        let index = index.unwrap_or_else(|| choices.pick(length + 1));
        if index < length {
            values[index] = value;
        }
    }
    Some(values)
}

// A comma expression evaluates to its last operand.
fn javascript_value(mut node: Node<'_>) -> Node<'_> {
    loop {
        node = javascript_ungroup(node);
        if node.kind() != "sequence_expression" {
            return node;
        }
        let Some(last) = node
            .named_children(&mut node.walk())
            .filter(|n| n.kind() != "comment")
            .last()
        else {
            return node;
        };
        node = last;
    }
}

enum JavascriptMutator {
    Properties,
    Define,
    Set,
    Identity,
    Unknown,
}

struct JavascriptCall<'t> {
    mutator: JavascriptMutator,
    returns_target: bool,
    args: JavascriptArgs<'t>,
}

// Each wrapper consumes at most three leading slots. An opaque spread
// either fills the next slot (and may still supply more), or ends before
// the next visible argument. Keep the suffix paired with each choice.
fn javascript_slot<'t>(
    args: &[Node<'t>],
    start: usize,
    choices: &mut JavascriptChoices,
) -> (Option<Node<'t>>, usize) {
    let Some(&first) = args.get(start) else {
        return (None, start);
    };
    let visible = args[start..]
        .iter()
        .position(|n| n.kind() != "spread_element");
    match visible {
        Some(i) if i == 0 || choices.pick(2) == 0 => {
            (Some(javascript_value(args[start + i])), start + i + 1)
        }
        _ => (Some(first), start),
    }
}

#[derive(Default)]
struct JavascriptArgs<'t> {
    values: Vec<Node<'t>>,
    // An applied list can be opaque even when bind supplied a visible target.
    opaque_tail: bool,
}

struct Invocation<'t> {
    function: Node<'t>,
    this_arg: Option<Node<'t>>,
    args: JavascriptArgs<'t>,
    // Arguments supplied to a function returned by this call, e.g. f.bind(x)(y).
    later: Vec<JavascriptArgs<'t>>,
}

impl<'t> Invocation<'t> {
    fn new(
        call: Node<'t>,
        source: &str,
        aliases: &JavascriptAliases<'_, 't>,
        choices: &mut JavascriptChoices,
    ) -> Option<Self> {
        let function = if call.kind() == "new_expression" {
            let constructor = choices.value(call.child_by_field_name("constructor")?);
            // new Object(obj) returns obj when it is already an object.
            (choices.builtin(constructor, source) == Some("Object")).then_some(constructor)?
        } else {
            let function = choices.value(call.child_by_field_name("function")?);
            javascript_alias(aliases, function, source).map_or(function, |v| choices.value(v))
        };
        // Avoid expanding arguments on ordinary calls.
        if function.kind() != "call_expression"
            && choices.builtin(function, source) != Some("Object")
        {
            let object = javascript_value(function.child_by_field_name("object")?);
            if javascript_object_fields(object).is_empty()
                && function.kind() != "subscript_expression"
                && object.kind() != "subscript_expression"
                && !matches!(choices.builtin(object, source), Some("Object" | "Reflect"))
                && !matches!(
                    javascript_property(function, source).map(|n| &source[n.byte_range()]),
                    Some("call" | "apply" | "bind")
                )
            {
                return None;
            }
        }
        Some(Self {
            function,
            this_arg: None,
            args: JavascriptArgs {
                values: javascript_arguments(
                    call.child_by_field_name("arguments")?,
                    source,
                    choices,
                )?,
                opaque_tail: false,
            },
            later: Vec::new(),
        })
    }

    fn peel(
        mut self,
        source: &str,
        aliases: &JavascriptAliases<'_, 't>,
        choices: &mut JavascriptChoices,
        budget: &mut usize,
    ) -> Option<JavascriptCall<'t>> {
        use JavascriptMutator::*;
        loop {
            *budget = budget.checked_sub(1)?;
            let callee = choices.value(self.function);
            if callee.kind() == "call_expression" {
                let mut inner = Self::new(callee, source, aliases, choices)?;
                self.later.push(self.args);
                inner.later = self.later;
                self = inner;
                continue;
            }
            let (mutator, returns_target) = if choices.builtin(callee, source) == Some("Object") {
                (Identity, true)
            } else {
                let object = choices.value(callee.child_by_field_name("object")?);
                let method = choices
                    .method(callee, source)
                    .map(|n| &source[n.byte_range()]);
                let builtin = choices.builtin(object, source);
                let function = self.this_arg.unwrap_or(object);
                let args = &self.args.values;
                match (builtin, method) {
                    (_, Some("call" | "bind")) => {
                        // A bind by itself performs no write. Its arguments precede
                        // those of the invocation and its this overrides the caller's.
                        let suffix = if method == Some("bind") {
                            self.later.pop()?
                        } else {
                            JavascriptArgs::default()
                        };
                        let (this_arg, start) = javascript_slot(args, 0, choices);
                        self.function = function;
                        self.this_arg = this_arg;
                        self.args.values.drain(..start);
                        self.args.values.extend(suffix.values);
                        self.args.opaque_tail |= suffix.opaque_tail;
                        continue;
                    }
                    (_, Some("apply")) => {
                        let (function, start) = if builtin == Some("Reflect") {
                            let (target, start) = javascript_slot(args, 0, choices);
                            (target?, start)
                        } else {
                            (function, 0)
                        };
                        let (this_arg, next) = javascript_slot(args, start, choices);
                        let (list, _) = javascript_slot(args, next, choices);
                        self.function = function;
                        self.this_arg = this_arg;
                        self.args = JavascriptArgs::applied(list, source, choices);
                        continue;
                    }
                    (Some("Object"), Some("assign" | "defineProperties")) => (Properties, true),
                    (Some("Object"), Some("defineProperty")) => (Define, true),
                    (
                        Some("Object"),
                        Some("seal" | "freeze" | "preventExtensions" | "setPrototypeOf"),
                    ) => (Identity, true),
                    (Some("Reflect"), Some("defineProperty")) => (Define, false),
                    (Some("Reflect"), Some("set")) => (Set, false),
                    (Some("Object"), None) => (Unknown, true),
                    (Some("Reflect"), None) => (Unknown, false),
                    _ => return None,
                }
            };
            // The inner call is visited separately. Only bind supplies a known callable.
            return self.later.is_empty().then_some(JavascriptCall {
                mutator,
                returns_target,
                args: self.args,
            });
        }
    }
}

impl<'t> JavascriptArgs<'t> {
    fn applied(list: Option<Node<'t>>, source: &str, choices: &mut JavascriptChoices) -> Self {
        let Some(list) = list.map(|n| choices.value(n)) else {
            return Self::default();
        };
        let values = match list.kind() {
            "null" => Some(Vec::new()),
            "object" => javascript_array_like(list, source, choices),
            _ => javascript_arguments(list, source, choices),
        };
        Self {
            opaque_tail: values.is_none(),
            values: values.unwrap_or_default(),
        }
    }
}

// Fields whose value can become the receiver, both for a call argument
// and for a property write. Objects are truthy, so the left operand of
// && can decide the branch but cannot supply the resulting object.
fn javascript_object_fields(node: Node<'_>) -> &'static [&'static str] {
    match node.kind() {
        "ternary_expression" => &["consequence", "alternative"],
        "assignment_expression" => &["right"],
        "binary_expression" | "augmented_assignment_expression" => {
            match node.child_by_field_name("operator").map(|op| op.kind()) {
                Some("||" | "??" | "||=" | "??=") => &["left", "right"],
                Some("&&" | "&&=") => &["right"],
                _ => &[],
            }
        }
        _ => &[],
    }
}

fn javascript_write_targets<'t>(
    arg: Node<'t>,
    source: &str,
    budget: &mut usize,
) -> Result<Vec<(Node<'t>, bool)>, Limit> {
    let mut pending = vec![(arg, false)];
    let mut targets = Vec::new();
    while let Some((expr, prototype)) = pending.pop() {
        let node = javascript_value(expr);
        match node.kind() {
            "identifier" | "this" | "call_expression" | "new_expression" => {
                targets.push((node, prototype));
            }
            "member_expression" | "subscript_expression" if !prototype => {
                if javascript_property(node, source)
                    .is_some_and(|key| &source[key.byte_range()] == "prototype")
                    && let Some(object) = node.child_by_field_name("object")
                {
                    pending.push((object, true));
                } else {
                    // No binding to blame, but `module.exports` or `a.b` can
                    // be an exported object, so its keys count as written.
                    targets.push((node, false));
                }
            }
            _ => {
                for field in javascript_object_fields(node) {
                    *budget = budget.checked_sub(1).ok_or(Limit::Captures)?;
                    if let Some(child) = node.child_by_field_name(field) {
                        pending.push((child, prototype));
                    }
                }
            }
        }
    }
    Ok(targets)
}

type CallWrites<'t> = HashMap<usize, (Node<'t>, Vec<JavascriptWrite<'t>>)>;

// A variable holding a helper (`const assign = Object.assign`, or a bound
// helper). Like a required module, it applies to later code in its statement list.
type JavascriptAliases<'s, 't> = HashMap<&'s str, Vec<(std::ops::Range<usize>, Node<'t>)>>;

fn javascript_alias<'t>(
    aliases: &JavascriptAliases<'_, 't>,
    node: Node<'t>,
    source: &str,
) -> Option<Node<'t>> {
    let name = (node.kind() == "identifier").then(|| &source[node.byte_range()])?;
    let scopes = aliases.get(name)?;
    let (_, value) = scopes
        .iter()
        .rev()
        .find(|(scope, _)| scope.contains(&node.start_byte()))?;
    Some(*value)
}

// The cursor visits outer calls first. Move writes to the returned object
// down to its target, keeping the inner call's own writes as well.
fn javascript_call_writes<'t>(
    site: &Site<'_, 't, '_>,
    writes: &mut CallWrites<'t>,
    marked: &mut HashSet<usize>,
) -> Result<(), Limit> {
    let mut choices = JavascriptChoices::default();
    let mut returned = None;
    let mut forwarded = HashSet::new();
    // Bound branching through nested wrappers just like other extraction
    // limits. Never publish a partial set of writes as complete evidence.
    let mut budget = JAVASCRIPT_CALL_BUDGET;
    loop {
        budget = budget.checked_sub(1).ok_or(Limit::Captures)?;
        if let Some(invocation) =
            Invocation::new(site.node, site.source, site.aliases, &mut choices)
            && let Some(call) =
                invocation.peel(site.source, site.aliases, &mut choices, &mut budget)
        {
            let outer = returned.get_or_insert_with(|| site.javascript_writes(writes));
            javascript_record_call(
                call,
                site,
                outer,
                &mut forwarded,
                writes,
                marked,
                &mut budget,
            )?;
        }
        if budget == 0 {
            return Err(Limit::Captures);
        }
        if !choices.advance() {
            return Ok(());
        }
    }
}

fn javascript_record_call<'t>(
    JavascriptCall {
        mutator,
        returns_target,
        args,
    }: JavascriptCall<'t>,
    site: &Site<'_, 't, '_>,
    outer: &[JavascriptWrite<'t>],
    forwarded: &mut HashSet<usize>,
    writes: &mut CallWrites<'t>,
    marked: &mut HashSet<usize>,
    budget: &mut usize,
) -> Result<(), Limit> {
    let source = site.source;
    let JavascriptArgs {
        values: args,
        opaque_tail,
    } = args;
    let set = matches!(mutator, JavascriptMutator::Set)
        || (!returns_target && matches!(mutator, JavascriptMutator::Unknown));
    // The optional fourth argument of Reflect.set receives the write.
    // With an opaque spread, a later argument can move into either slot.
    let spread = args.iter().position(|a| a.kind() == "spread_element");
    let explicit = matches!(mutator, JavascriptMutator::Set)
        && args.len() >= 4
        && spread.is_none_or(|i| i >= 4);
    for (i, (position, &arg)) in args
        .iter()
        .enumerate()
        .filter(|(_, a)| a.kind() != "spread_element")
        .take(if set { 4 } else { 1 })
        .enumerate()
    {
        let uncertain = spread.is_some_and(|first| first <= i);
        let receiver = set && (i == 3 || uncertain);
        if !receiver && ((i != 0 && !uncertain) || explicit) {
            continue;
        }
        let targets = javascript_write_targets(arg, source, budget)?;
        if targets.is_empty() {
            continue;
        }
        // If a visible argument is the target, all spreads before it
        // were empty. Read the key or sources relative to that argument.
        let keys = if (set && uncertain && spread.is_some_and(|i| i < 2))
            || matches!(mutator, JavascriptMutator::Unknown)
        {
            vec![None]
        } else if matches!(mutator, JavascriptMutator::Identity) {
            Vec::new()
        } else if matches!(mutator, JavascriptMutator::Properties) {
            let mut keys = javascript_assign_keys(args[position + 1..].iter().copied(), source);
            if opaque_tail {
                keys.push(None);
            }
            keys
        } else {
            let key = if set { 1 } else { position + 1 };
            vec![args.get(key).copied().and_then(javascript_literal_key)]
        };
        if receiver {
            // The key precedes the explicit receiver in traversal order.
            mark_write_keys(marked, &keys);
        }
        // Every alternative shares the same (potentially large) source object.
        let keys: Arc<[_]> = keys.into();
        for (target, prototype) in targets {
            // Several wrapper paths can reach the same receiver. Forward outer
            // writes once to avoid multiplying them at each nested call.
            let mut pending =
                if returns_target && !outer.is_empty() && forwarded.insert(target.id()) {
                    outer.to_vec()
                } else {
                    Vec::new()
                };
            if prototype {
                pending.retain_mut(|write| match write {
                    JavascriptWrite::Members { prototype, .. } if !*prototype => {
                        *prototype = true;
                        true
                    }
                    _ => false,
                });
            }
            if !keys.is_empty() {
                pending.push(JavascriptWrite::Members {
                    prototype,
                    keys: keys.clone(),
                });
            }
            // A bound helper in a variable names its target before the call,
            // so mark the keys here, ahead of the walk reaching them.
            if target.start_byte() < site.node.start_byte()
                && site.receivers.contains(&source[target.byte_range()])
            {
                for write in &pending {
                    if let JavascriptWrite::Members { keys, .. } = write {
                        mark_write_keys(marked, keys);
                    }
                }
            }
            if !pending.is_empty() {
                let entry = writes
                    .entry(target.id())
                    .or_insert_with(|| (target, Vec::new()));
                entry.1.extend(pending);
            }
        }
    }
    Ok(())
}

// Keep known keys even beside spreads or other unknown sources. They are
// still useful destinations when a write forces a list.
fn javascript_assign_keys<'t>(
    sources: impl Iterator<Item = Node<'t>>,
    source: &str,
) -> Vec<Option<Node<'t>>> {
    let mut keys = Vec::new();
    let mut pending: Vec<_> = sources.collect();
    while let Some(expr) = pending.pop() {
        let object = javascript_value(expr);
        let fields = javascript_object_fields(object);
        if !fields.is_empty() {
            pending.extend(
                fields
                    .iter()
                    .filter_map(|field| object.child_by_field_name(field)),
            );
            continue;
        }
        if object.kind() != "object" {
            keys.push(None);
            continue;
        }
        for entry in object.named_children(&mut object.walk()) {
            let key = match entry.kind() {
                "comment" => continue,
                "spread_element" => {
                    if let Some(value) = entry
                        .named_children(&mut entry.walk())
                        .find(|n| n.kind() != "comment")
                    {
                        pending.push(value);
                        continue;
                    }
                    None
                }
                "pair" => entry.child_by_field_name("key"),
                "method_definition" => entry.child_by_field_name("name"),
                "shorthand_property_identifier" => Some(entry),
                _ => None,
            };
            keys.push(key.and_then(|key| javascript_key(key, source)));
        }
    }
    keys
}

impl Symbols {
    fn check_javascript_writes(
        &mut self,
        writes: Vec<(usize, JavascriptWrite<'_>)>,
        source: &str,
        deadline: Instant,
    ) -> Result<(), Limit> {
        let definitions = |name: &str| self.definitions.get(name).into_iter().flatten();
        let mut reassigned = HashSet::new();
        let mut shadowed_loader = self
            .imports
            .iter()
            .any(|i| !i.commonjs && i.alias == "require");
        let modules: HashSet<_> = self
            .imports
            .iter()
            .filter(|i| i.commonjs && i.name.is_empty())
            .map(|i| i.byte)
            .collect();
        // Resolve writes after collecting all declarations. A nested parameter
        // or local can shadow a module binding even before its declaration.
        for (count, (pos, write)) in writes.into_iter().enumerate() {
            if count % 128 == 0 && Instant::now() >= deadline {
                return Err(Limit::Timeout);
            }
            let n = &self.names[pos];
            let binding = definitions(&n.name)
                .filter(|d| {
                    (matches!(d.kind, Kind::Variable | Kind::Parameter)
                        || !matches!(write, JavascriptWrite::Binding) && d.js_value_name)
                        && d.visible_at(n)
                })
                .min_by_key(|d| d.scope.len());
            let Some(d) = binding else {
                if matches!(write, JavascriptWrite::Binding) && &*n.name == "require" {
                    shadowed_loader = true;
                }
                continue;
            };
            let byte = self.names[d.pos as usize].byte;
            match write {
                JavascriptWrite::Binding => {
                    reassigned.insert(d.pos);
                }
                JavascriptWrite::Members { prototype, keys }
                    if d.kind == Kind::Type && d.js_value_name =>
                {
                    let receiver = JsThis {
                        class: Some(byte),
                        is_static: !prototype,
                    };
                    record_class_write(&mut self.js_writes, receiver, &keys, source);
                }
                JavascriptWrite::Members {
                    prototype: false,
                    keys,
                } if modules.contains(&byte) => {
                    for key in keys.iter() {
                        if let Some(key) = key {
                            self.written_members
                                .insert((d.pos, source[key.byte_range()].into()));
                        } else {
                            reassigned.insert(d.pos);
                        }
                    }
                }
                _ => {}
            }
        }
        self.unsafe_loader |=
            shadowed_loader || definitions("require").any(|d| !d.local && !d.js_member);
        self.imports.retain(|i| {
            if !i.commonjs {
                return true;
            }
            if shadowed_loader
                || definitions("require").any(|d| !d.js_member && d.scope.contains(&i.byte))
            {
                return false;
            }
            let Some(binding) =
                definitions(&i.alias).find(|d| self.names[d.pos as usize].byte == i.byte)
            else {
                return false;
            };
            // A second declaration can also initialize a var. A same-named
            // parameter can supply its initial value to a hoisted function.
            !reassigned.contains(&binding.pos)
                && !definitions(&i.alias).any(|d| {
                    !d.js_member
                        && d.pos != binding.pos
                        && (d.scope == binding.scope
                            || d.kind == Kind::Parameter && d.scope.end == binding.scope.end)
                })
        });
        Ok(())
    }
}

// Python parameters, locals and imports belong to the body. Defaults and
// annotations in the header are evaluated in the surrounding scope.
pub(super) fn scope_range(g: Grammar, node: Node<'_>) -> std::ops::Range<u32> {
    if g == Grammar::Python
        && let Some(body) = node.child_by_field_name("body")
    {
        return range(body);
    }
    range(node)
}
/// Error recovery can read a C# `case T x:` under `#if` as a statement
/// `case T` that lacks its `;`, then a label, and a PHP template's
/// `{{ name }}` as a label that lacks its `:`.
fn written_label(name: Node<'_>) -> bool {
    let cut_short = |s: Node<'_>| {
        s.children(&mut s.walk())
            .last()
            .is_some_and(|l| l.is_missing())
    };
    name.next_sibling().is_some_and(|c| c.kind() == ":")
        && !name
            .parent()
            .and_then(|s| s.prev_sibling())
            .is_some_and(cut_short)
}
/// The quoted name in PHP's `define('NAME', …)`, which declares a global
/// constant wherever the call is.
fn php_defined_name(node: Node<'_>, stack: &[Edge<'_>], source: &str) -> bool {
    let [.., call, _, argument, string] = stack else {
        return false;
    };
    let text = |n: Node<'_>| &source[n.byte_range()];
    node.kind() == "string_content"
        && matches!(string.node.kind(), "string" | "encapsed_string")
        && argument.node.kind() == "argument"
        && call.node.kind() == "function_call_expression"
        && (call.node.child_by_field_name("function")).is_some_and(|f| {
            text(f)
                .trim_start_matches('\\')
                .eq_ignore_ascii_case("define")
        })
        && text(node).starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
        && (text(node).chars()).all(|c| c.is_ascii_alphanumeric() || c == '_')
        && string.node.named_child_count() == 1
        && argument.node.prev_named_sibling().is_none()
}
/// Where a `define` is known to have run, given the ancestors of its name: the
/// block that holds the call as a statement of its own, or else no more than
/// the expression or statement, as in `defined('X') or define('X', 1);` and
/// `if (!defined('X')) define('X', 1);`. A statement of the file itself always
/// runs, so for that it is every byte.
fn php_define_reach(stack: &[Edge<'_>]) -> std::ops::Range<u32> {
    // Above the string, argument, arguments and call.
    let mut outer = stack.iter().rev().skip(4).map(|e| e.node);
    let Some(statement) = outer.next() else {
        return 0..0;
    };
    let block = outer.next().filter(|b| {
        matches!(
            b.kind(),
            "program"
                | "compound_statement"
                | "colon_block"
                | "case_statement"
                | "default_statement"
        )
    });
    match block {
        Some(b) if b.kind() == "program" => 0..u32::MAX,
        // `namespace App { … }`
        Some(_) if (outer.next()).is_some_and(|n| n.kind() == "namespace_definition") => {
            0..u32::MAX
        }
        _ => range(block.unwrap_or(statement)),
    }
}
/// Whether the name is a variable's or property's, `$x`. In a string, so is
/// `x` in `"${x}"`, and `"$a[x]"` has a plain key: neither names a constant.
fn php_variable(stack: &[Edge<'_>]) -> bool {
    match stack {
        [.., p] if p.node.kind() == "variable_name" => true,
        [.., string, p] => {
            matches!(
                p.node.kind(),
                "subscript_expression" | "dynamic_variable_name"
            ) && matches!(
                string.node.kind(),
                "encapsed_string" | "heredoc_body" | "shell_command_expression"
            ) && p.node.prev_sibling().is_none_or(|s| s.kind() != "{")
        }
        _ => false,
    }
}
/// For a `foreach` value written `&$x` or inside `[$a, $b]` or `list($a, $b)`,
/// `None`. For a catch variable, its clause.
fn php_block_variable(stack: &[Edge<'_>]) -> Option<Option<std::ops::Range<u32>>> {
    let mut nested = false;
    for edge in stack.iter().rev() {
        match edge.node.kind() {
            "variable_name" | "pair" | "array_element_initializer" => {}
            "by_ref" | "list_literal" => nested = true,
            "foreach_statement" => return nested.then_some(None),
            "catch_clause" => return Some(Some(range(edge.node))),
            _ => return None,
        }
    }
    None
}
/// The grammar can wrap the keyword in an ERROR or a declarator.
/// Read the first token after export and attributes in the parsed statement.
fn cpp_directive(mut node: Node<'_>, src: &str) -> bool {
    while let Some(first) = node.children(&mut node.walk()).find(|c| {
        !matches!(c.kind(), "comment" | "attribute_declaration") && &src[c.byte_range()] != "export"
    }) {
        node = first;
    }
    matches!(&src[node.byte_range()], "module" | "import")
}

fn is_name(k: &str) -> bool {
    matches!(
        k,
        "identifier"
            | "type_identifier"
            | "field_identifier"
            | "property_identifier"
            | "private_property_identifier"
            | "shorthand_property_identifier"
            | "shorthand_property_identifier_pattern"
            | "namespace_identifier"
            | "package_identifier"
            | "statement_identifier"
            | "label_name"
            | "name"
            | "self"
            | "primitive_type"
            | "nil"
            | "this"
    )
}
fn function(k: &str) -> bool {
    matches!(
        k,
        "function_item"
            | "function_signature_item"
            | "function_definition"
            | "function_declaration"
            | "function_expression"
            | "generator_function"
            | "generator_function_declaration"
            | "arrow_function"
            | "lambda"
            | "lambda_expression"
            | "closure_expression"
            | "method_definition"
            | "method_declaration"
            | "constructor_declaration"
            | "anonymous_function"
            | "anonymous_function_creation_expression"
            | "func_literal"
            | "local_function_statement"
    )
}
fn ty(k: &str) -> bool {
    matches!(
        k,
        "class_declaration"
            | "abstract_class_declaration"
            | "class_definition"
            | "class_specifier"
            | "struct_specifier"
            | "struct_item"
            | "union_specifier"
            | "union_item"
            | "enum_specifier"
            | "enum_item"
            | "trait_item"
            | "trait_declaration"
            | "interface_declaration"
            | "type_spec"
            | "type_alias"
            | "struct_declaration"
            | "record_declaration"
            | "enum_declaration"
    )
}

/// Go 1.26 lets `new` take a value, and `F[T](x)` can index a value, so the
/// grammar reads the operand of `new(string)`, `make(int)` and `F[string](x)`
/// as a value. A predeclared type's name there still answers as a type, as it
/// does in any other type position.
fn go_predeclared_type_operand(name: Node<'_>, src: &str) -> bool {
    const TYPES: &str = "any bool byte comparable complex64 complex128 error float32 float64 \
        int int8 int16 int32 int64 rune string uint uint8 uint16 uint32 uint64 uintptr";
    let text = &src[name.byte_range()];
    if name.kind() != "identifier" || !TYPES.split_whitespace().any(|t| t == text) {
        return false;
    }
    let mut operand = name;
    while let Some(p) = operand
        .parent()
        .filter(|p| p.kind() == "unary_expression" && p.child(0).is_some_and(|o| o.kind() == "*"))
    {
        operand = p;
    }
    let Some(p) = operand.parent() else {
        return false;
    };
    let function = p
        .parent()
        .filter(|c| c.kind() == "call_expression")
        .and_then(|c| c.child_by_field_name("function"));
    match p.kind() {
        "argument_list" => {
            p.named_child(0) == Some(operand)
                && function.is_some_and(|f| matches!(&src[f.byte_range()], "new" | "make"))
        }
        "index_expression" => p.child_by_field_name("index") == Some(name) && function == Some(p),
        _ => false,
    }
}

// The type written for the Go literal a key sits in, following an element
// literal whose type is left out to the outer literal's element type. The
// count is the element steps still to take into a named type.
fn go_key_type(key: Node<'_>) -> Option<(Node<'_>, usize)> {
    go_value_type(key.parent()?.parent()?)
}
fn go_value_type(value: Node<'_>) -> Option<(Node<'_>, usize)> {
    let p = value.parent()?;
    let t = if p.kind() == "composite_literal" {
        p.child_by_field_name("type")?
    } else {
        let e = p.parent()?;
        let keyed = e.kind() == "keyed_element";
        let in_key = keyed && e.child_by_field_name("key") == Some(p);
        let (outer, steps) = go_value_type(if keyed { e.parent()? } else { e })?;
        let part = match outer.kind() {
            "map_type" if in_key => "key",
            "map_type" => "value",
            "slice_type" | "array_type" | "implicit_length_array_type" => "element",
            "type_identifier" | "qualified_type" | "generic_type" if !in_key => {
                return Some((outer, steps + 1));
            }
            _ => return None,
        };
        outer.child_by_field_name(part)?
    };
    let t = if t.kind() == "pointer_type" {
        t.named_child(0)?
    } else {
        t
    };
    Some((t, 0))
}
// What a key in a Go type's literal is looked up through: `struct` and the
// names of its embedded types, a named type, or `[]` before the element of a
// slice, array or map.
fn go_composite(t: Node<'_>, src: &str) -> Option<String> {
    let part = match t.kind() {
        "struct_type" => {
            let list = t.named_child(0)?;
            let mut cursor = list.walk();
            let embedded = (list.named_children(&mut cursor))
                .filter(|f| f.child_by_field_name("name").is_none())
                .filter_map(|f| go_composite(f.child_by_field_name("type")?, src));
            return Some(embedded.fold("struct".into(), |s, e| s + " " + &e));
        }
        "type_identifier" | "qualified_type" => return Some(src[t.byte_range()].into()),
        "generic_type" => return go_composite(t.child_by_field_name("type")?, src),
        "pointer_type" => return go_composite(t.named_child(0)?, src),
        "map_type" => "value",
        "slice_type" | "array_type" | "implicit_length_array_type" => "element",
        _ => return None,
    };
    Some(format!(
        "[]{}",
        go_composite(t.child_by_field_name(part)?, src)?
    ))
}

fn field_text<'s>(node: Node<'_>, field: &str, source: &'s str) -> Option<&'s str> {
    let r = node.child_by_field_name(field)?.byte_range();
    (r.len() <= 512).then(|| &source[r])
}
fn simple(s: &str) -> &str {
    s.trim_matches([' ', ':', '&', '*', '?', '(', ')'])
        .split('<')
        .next()
        .unwrap_or("")
        .rsplit(['.', ':', '\\', ' ', '*', '&'])
        .next()
        .unwrap_or("")
}
/// The supertypes a Java class, interface, enum or record names, or the
/// type an anonymous class extends. None for any other node.
fn java_supertypes<'s>(node: Node<'_>, src: &'s str) -> Option<Vec<&'s str>> {
    let k = node.kind();
    let types = if matches!(k, "object_creation_expression" | "enum_constant") {
        node.named_children(&mut node.walk())
            .find(|c| c.kind() == "class_body")?;
        node.child_by_field_name("type").into_iter().collect()
    } else if ty(k) {
        let mut types = Vec::new();
        for clause in node.children(&mut node.walk()) {
            if !matches!(
                clause.kind(),
                "superclass" | "super_interfaces" | "extends_interfaces"
            ) {
                continue;
            }
            for t in clause.named_children(&mut clause.walk()) {
                if t.kind() == "type_list" {
                    types.extend(t.named_children(&mut t.walk()));
                } else {
                    types.push(t);
                }
            }
        }
        types
    } else {
        return None;
    };
    let text = |mut t: Node<'_>| {
        if t.kind() == "generic_type" {
            t = t.named_child(0).unwrap_or(t);
        }
        let text = &src[t.byte_range()];
        if text.len() > 512 { "" } else { text }
    };
    Some(types.into_iter().map(text).collect())
}
fn container<'s>(g: Grammar, node: Node<'_>, src: &'s str) -> Option<&'s str> {
    let k = node.kind();
    if ty(k) {
        return field_text(node, "name", src);
    }
    if k == "impl_item" {
        return field_text(node, "type", src).map(simple);
    }
    // A TypeScript namespace or ambient module owns its members.
    if matches!(k, "internal_module" | "module") && resolve::family(g) == Grammar::Typescript {
        return field_text(node, "name", src);
    }
    if g == Grammar::Go && k == "method_declaration" {
        return field_text(node, "receiver", src).map(simple);
    }
    None
}
/// `namespace a.b { … }` is `b` inside `a`: its names, each with the bytes it
/// contains. All end together, and `ts_members` tells them apart by where
/// they start. Empty for a single name.
fn namespace_parts(node: Node<'_>) -> Vec<(Node<'_>, std::ops::Range<u32>)> {
    let mut names = Vec::new();
    let mut path = node
        .child_by_field_name("name")
        .filter(|_| matches!(node.kind(), "internal_module" | "module"));
    while let Some(p) = path.filter(|p| dotted(p.kind())) {
        names.extend(p.named_child(p.named_child_count().saturating_sub(1) as u32));
        path = p.named_child(0);
    }
    if names.is_empty() {
        return Vec::new();
    }
    names.extend(path);
    let whole = range(node);
    let parts = names.into_iter().rev();
    parts
        .map(|name| (name, range(name).start..whole.end))
        .collect()
}
fn dotted(k: &str) -> bool {
    matches!(k, "nested_identifier" | "member_expression")
}
/// The names in each item of a namespace body that the parser misread,
/// where a dropped declaration can be: outside function bodies that close.
fn cpp_misread<'s>(cpp: &mut CppScopes, node: Node<'_>, src: &'s str, pool: &mut Pool<'s>) {
    let (Some(body), Some(namespace)) = (
        node.child_by_field_name("body")
            .filter(|_| node.kind() == "namespace_definition"),
        field_text(node, "name", src),
    ) else {
        return;
    };
    let namespace = intern(pool, namespace);
    let mut items = body.walk();
    for item in body.children(&mut items) {
        if !item.has_error() || item.kind() == "namespace_definition" {
            continue;
        }
        let mut walk = item.walk();
        loop {
            let n = walk.node();
            if is_name(n.kind()) && n.byte_range().len() <= 512 {
                (cpp.misread).insert((namespace.clone(), intern(pool, &src[n.byte_range()])));
            }
            let closed = n.kind() == "compound_statement"
                && (n.child(n.child_count().saturating_sub(1) as u32))
                    .is_some_and(|c| c.kind() == "}" && !c.is_missing());
            if !closed && walk.goto_first_child() {
                continue;
            }
            while !walk.goto_next_sibling() {
                if !walk.goto_parent() {
                    break;
                }
            }
            if walk.node() == item {
                break;
            }
        }
    }
}
/// Each branch of each `#if`, `#ifdef` or `#ifndef`, numbered within its
/// conditional, read from the directive lines alone.
fn cpp_branches(src: &str) -> Vec<(std::ops::Range<u32>, u32, u32)> {
    let (mut out, mut open, mut conditionals, mut at) = (vec![], vec![], 0, 0);
    for line in src.split_inclusive('\n') {
        let directive = line.trim_start().strip_prefix('#').map(str::trim_start);
        let word = directive.and_then(|d| d.split(|c: char| !c.is_ascii_alphabetic()).next());
        match word {
            Some("if" | "ifdef" | "ifndef") => {
                open.push((at, conditionals, 0));
                conditionals += 1;
            }
            Some("elif" | "elifdef" | "elifndef" | "else") => {
                if let Some((start, c, b)) = open.last_mut() {
                    out.push((*start..at, *c, *b));
                    (*start, *b) = (at, *b + 1);
                }
            }
            Some("endif") => out.extend(open.pop().map(|(start, c, b)| (start..at, c, b))),
            _ => {}
        }
        at += line.len() as u32;
    }
    out
}
fn cpp_scopes<'s>(cpp: &mut CppScopes, node: Node<'_>, src: &'s str, pool: &mut Pool<'s>) {
    let namespace = node.kind() == "namespace_definition";
    // A specialisation such as `W<int>` or `A<int>::B` counts as a second
    // `W` or `B`. A namespace keeps its whole name, `a::b`.
    let mut named = node
        .child_by_field_name("name")
        .filter(|_| namespace || ty(node.kind()));
    while let Some(n) = named.filter(|_| !namespace)
        && matches!(n.kind(), "qualified_identifier" | "template_type")
    {
        named = n.child_by_field_name("name");
    }
    if let Some(name) = named
        .map(|n| &src[n.byte_range()])
        .filter(|n| n.len() <= 512)
    {
        let name = intern(pool, name);
        if namespace {
            let mut parent = cpp.namespaces.len().checked_sub(1);
            while let Some(p) =
                parent.filter(|&p| !cpp.namespaces[p].0.contains(&range(node).start))
            {
                parent = cpp.namespaces[p].2;
            }
            cpp.namespaces.push((range(node), name.clone(), parent));
        }
        cpp.scopes
            .entry(name)
            .and_modify(|s| *s = None)
            .or_insert(Some((range(node), namespace)));
    }
    match node.kind() {
        "friend_declaration" => {
            cpp.friends.push(range(node));
            // `friend class S;` looks only in the namespace around it.
            let mut cursor = node.walk();
            let named = node.named_children(&mut cursor).last();
            if let Some(name) = named.filter(|n| n.kind() == "type_identifier") {
                cpp.forward.insert(name.start_byte() as u32, true);
            }
        }
        "call_expression" => {
            let function = node.child_by_field_name("function");
            let name = function.and_then(|f| match f.kind() {
                "template_function" => f.child_by_field_name("name"),
                _ => Some(f),
            });
            if let Some(arguments) = node.child_by_field_name("arguments")
                && arguments.named_child_count() > 0
                && let Some(name) = name
            {
                cpp.calls.insert(name.start_byte() as u32);
            }
        }
        "using_declaration" => {
            let mut cursor = node.walk();
            let directive = node.children(&mut cursor).any(|c| c.kind() == "namespace");
            let mut named = node.named_children(&mut cursor).last();
            while !directive && let Some(q) = named.filter(|q| q.kind() == "qualified_identifier") {
                named = q.child_by_field_name("name");
            }
            if let Some(named) = named {
                let end = node.parent().map_or(u32::MAX, |p| p.end_byte() as u32);
                let name = intern(pool, &src[named.byte_range()]);
                cpp.usings
                    .push((node.start_byte() as u32..end, name, directive));
            }
        }
        "class_specifier" | "struct_specifier" | "union_specifier" | "enum_specifier"
            if node.child_by_field_name("body").is_none()
                && node.next_sibling().is_some_and(|s| s.kind() == ";") =>
        {
            let mut parent = node.parent();
            while let Some(p) = parent.filter(|p| p.kind() == "template_declaration") {
                parent = p.parent();
            }
            let namespace =
                parent.is_some_and(|p| matches!(p.kind(), "translation_unit" | "declaration_list"));
            if let Some(name) = node.child_by_field_name("name") {
                cpp.forward.insert(name.start_byte() as u32, namespace);
            }
        }
        // Only the outermost of `a::b::f` is recorded, for its last name.
        "qualified_identifier"
            if !node.parent().is_some_and(|p| {
                p.kind() == "qualified_identifier" && p.child_by_field_name("name") == Some(node)
            }) =>
        {
            let mut nested = node.child_by_field_name("scope").is_none();
            let mut name = node.child_by_field_name("name");
            while let Some(q) = name.filter(|q| q.kind() == "qualified_identifier") {
                // `b` in `a::b::f` is qualified by `a`, and `c` in `a::b::c::f`
                // by more than one name.
                if let Some(inner) = q.child_by_field_name("scope") {
                    let at = inner.start_byte() as u32;
                    if let Some(a) = node.child_by_field_name("scope").filter(|_| !nested) {
                        cpp.inner.insert(at, intern(pool, &src[a.byte_range()]));
                    } else {
                        cpp.nested.insert(at);
                    }
                }
                nested = true;
                name = q.child_by_field_name("name");
            }
            if let Some(t) = name.filter(|t| t.kind() == "template_function") {
                name = t.child_by_field_name("name");
            }
            if nested && let Some(name) = name {
                cpp.nested.insert(name.start_byte() as u32);
            }
        }
        // The qualifiers of an out-of-line definition such as
        // `int detail::Reader::run()` apply from the name to the end of its
        // body, parameters included.
        "function_definition" => {
            let Some(body) = node.child_by_field_name("body") else {
                return;
            };
            let mut declarator = node.child_by_field_name("declarator");
            while let Some(d) = declarator
                && d.kind() != "qualified_identifier"
            {
                declarator = d.child_by_field_name("declarator").or_else(|| {
                    d.named_child(0)
                        .filter(|_| d.kind() == "reference_declarator")
                });
            }
            let from = declarator.map_or(body.start_byte(), |d| d.start_byte()) as u32;
            while let Some(q) = declarator {
                if let Some(scope) = field_text(q, "scope", src) {
                    let scope = intern(pool, simple(scope));
                    cpp.bodies.push((from..body.end_byte() as u32, scope));
                }
                declarator = q
                    .child_by_field_name("name")
                    .filter(|n| n.kind() == "qualified_identifier");
            }
        }
        _ => {}
    }
}

#[derive(Clone, Copy)]
struct Edge<'t> {
    node: Node<'t>,
    field: &'static str,
}
struct Site<'a, 't, 's> {
    source: &'s str,
    ancestors: &'a [Edge<'t>],
    field: &'static str,
    node: Node<'t>,
    grammar: Grammar,
    typedefs: &'a HashMap<usize, usize>,
    aliases: &'a JavascriptAliases<'s, 't>,
    receivers: &'a HashSet<&'s str>,
    c_cpp: bool,
}
impl<'t, 's> Site<'_, 't, 's> {
    // "value" is an ordinary parameter name, including its escaped spellings.
    // Only literal "field" can be the contextual backing-field keyword.
    fn implicit_accessor(&self, name: &str, token: &str) -> bool {
        if name != "value" && token != "field" {
            return false;
        }
        for pair in self.ancestors.windows(2).rev() {
            let parent = pair[0].node;
            let child = &pair[1];
            match parent.kind() {
                "accessor_declaration" if child.field != "body" => return false,
                "accessor_declaration" if name == "value" => {
                    return matches!(
                        field_text(parent, "name", self.source),
                        Some("set" | "init" | "add" | "remove")
                    );
                }
                "property_declaration" => {
                    return token == "field"
                        && matches!(
                            child.node.kind(),
                            "accessor_list" | "arrow_expression_clause"
                        );
                }
                _ => {}
            }
        }
        false
    }

    // A method body and its defaults bind this. Computed keys run in the
    // surrounding context, as do arrows. Object methods, ordinary functions
    // and class expressions give no evidence for a class declaration.
    fn javascript_this(&self) -> Option<JsThis> {
        for (i, edge) in self.ancestors.iter().enumerate().rev() {
            let node = edge.node;
            match node.kind() {
                "method_definition"
                | "field_definition"
                | "public_field_definition"
                | "abstract_method_signature"
                | "class_static_block" => {
                    if self
                        .ancestors
                        .get(i + 1)
                        .is_some_and(|child| child.node.kind() == "computed_property_name")
                    {
                        continue;
                    }
                    let [.., class, body] = &self.ancestors[..i] else {
                        return None;
                    };
                    if body.node.kind() != "class_body" {
                        return None;
                    }
                    let class = match class.node.kind() {
                        "class_declaration" | "abstract_class_declaration" => {
                            Some(class.node.child_by_field_name("name")?.start_byte() as u32)
                        }
                        "class" => None,
                        _ => return None,
                    };
                    return Some(JsThis {
                        class,
                        is_static: node.kind() == "class_static_block"
                            || node
                                .children(&mut node.walk())
                                .any(|c| c.kind() == "static"),
                    });
                }
                "arrow_function" => {}
                k if function(k) => return None,
                _ => {}
            }
        }
        None
    }

    fn javascript_writes(&self, pending: &mut CallWrites<'t>) -> Vec<JavascriptWrite<'t>> {
        let mut writes = pending
            .remove(&self.node.id())
            .map(|(_, w)| w)
            .unwrap_or_default();
        if let Some(write) = self.javascript_write() {
            writes.push(write);
        }
        writes
    }

    fn javascript_write(&self) -> Option<JavascriptWrite<'t>> {
        let mut field = self.field;
        let mut write = JavascriptWrite::Binding;
        let mut needs_member = false;
        for (i, edge) in self.ancestors.iter().enumerate().rev() {
            let node = edge.node;
            match (node.kind(), field) {
                ("assignment_expression" | "augmented_assignment_expression", "left")
                | ("update_expression", "argument") => return Some(write),
                ("for_in_statement", "left") => {
                    return node.child_by_field_name("kind").is_none().then_some(write);
                }
                ("unary_expression", "argument")
                    if matches!(write, JavascriptWrite::Members { .. }) =>
                {
                    return (node.child_by_field_name("operator")?.kind() == "delete")
                        .then_some(write);
                }
                ("member_expression" | "subscript_expression", "object") => {
                    needs_member = false;
                    write = JavascriptWrite::Members {
                        prototype: write.prototype(self.source)?,
                        keys: Arc::from([javascript_property(node, self.source)]),
                    };
                }
                _ if javascript_object_fields(node).contains(&field) => {
                    // A value can supply the receiver of a later property
                    // write, but is not itself a destructuring target.
                    needs_member = true;
                }
                ("sequence_expression", _) => {
                    let operand = self
                        .ancestors
                        .get(i + 1)
                        .map_or(self.node, |edge| edge.node);
                    let mut next = operand.next_named_sibling();
                    while let Some(comment) = next.filter(|n| n.kind() == "comment") {
                        next = comment.next_named_sibling();
                    }
                    if next.is_some() {
                        return None;
                    }
                }
                (
                    "parenthesized_expression"
                    | "non_null_expression"
                    | "as_expression"
                    | "satisfies_expression"
                    | "type_assertion",
                    _,
                ) => {}
                _ if needs_member => return None,
                // With a grouped target, e.g. [(api.read)] = values,
                // tree-sitter can recover a literal instead of a pattern.
                // The '=' may be inside an ERROR beside the literal, or the
                // literal can still be under the assignment's left edge.
                ("object" | "array", _) => {
                    let parent = self.ancestors.get(i.checked_sub(1)?)?;
                    if !matches!(parent.node.kind(), "pair" | "array" | "spread_element") {
                        if !parent.node.has_error() {
                            return None;
                        }
                        if parent.field != "left" {
                            return javascript_recovered_target(node).then_some(write);
                        }
                    }
                }
                ("pair_pattern" | "pair", "value")
                | ("assignment_pattern" | "object_assignment_pattern", "left")
                | ("object_pattern" | "array_pattern" | "rest_pattern" | "spread_element", _) => {}
                _ => return None,
            }
            field = edge.field;
        }
        None
    }

    // A method's defaults run in the class body, but the method itself
    // does not close over that body. Only a comprehension's first iterable
    // runs in the surrounding scope.
    fn python_scopes(&self, n: &mut Occurrence) {
        let mut field = self.field;
        let mut class_visible = true;
        for (i, edge) in self.ancestors.iter().enumerate().rev() {
            let node = edge.node;
            match node.kind() {
                "function_definition" | "lambda" if field == "body" => {
                    n.body_start = scope_range(self.grammar, node).start;
                    return;
                }
                "class_definition" if field == "body" && class_visible => {
                    n.python_class = i as u8;
                    class_visible = false;
                }
                "list_comprehension"
                | "dictionary_comprehension"
                | "set_comprehension"
                | "generator_expression" => {
                    let first_iterable = self.ancestors.get(i + 1).is_some_and(|child| {
                        child.node.kind() == "for_in_clause"
                            && node
                                .named_children(&mut node.walk())
                                .find(|n| n.kind() == "for_in_clause")
                                == Some(child.node)
                    });
                    if !first_iterable {
                        if node.kind() == "generator_expression" {
                            n.body_start = node.start_byte() as u32 + 1;
                            return;
                        }
                        class_visible = false;
                    }
                }
                _ => {}
            }
            field = edge.field;
        }
    }

    // A type parameter starts at its name or the stars of *Ts or **P.
    // The bound in [T: int] remains an ordinary reference.
    fn python_parameter_start(&self) -> usize {
        self.ancestors
            .last()
            .filter(|e| e.node.kind() == "splat_type")
            .map_or(self.node.start_byte(), |e| e.node.start_byte())
    }

    fn python_binding_scope(&self) -> std::ops::Range<u32> {
        self.ancestors
            .iter()
            .rev()
            .find(|e| matches!(e.node.kind(), "function_definition" | "class_definition"))
            .map_or(0..u32::MAX, |e| scope_range(self.grammar, e.node))
    }

    // Preserve normal navigation for unsupported binding forms. An
    // unresolved use of one of these names is not evidence of a built-in.
    fn reference_context(
        &self,
        n: &mut Occurrence,
        symbols: &mut Symbols,
        shadows: &mut Vec<(std::ops::Range<u32>, Name)>,
        loop_writes: &mut Vec<usize>,
        namespaces: &mut Namespaces,
        rust_modules: &mut rust::Modules,
    ) {
        use Grammar::*;
        let family = resolve::family(self.grammar);
        if !matches!(family, Python | Typescript | Rust | Go) {
            return;
        }
        if matches!(
            self.node.kind(),
            "property_identifier" | "field_identifier" | "package_identifier"
        ) {
            n.kind = OccurrenceKind::Other;
        }
        let mut field = self.field;
        for (i, edge) in self.ancestors.iter().enumerate().rev() {
            match (family, edge.node.kind(), field) {
                // The import extractor deliberately understands only a subset
                // of nested use lists, comments and multiline import clauses.
                (Typescript, "import_statement" | "import_alias", _)
                | (Rust, "use_declaration", _)
                | (
                    Typescript,
                    "assignment_expression" | "augmented_assignment_expression",
                    "left",
                )
                | (Python, "delete_statement" | "global_statement" | "nonlocal_statement", _) => {
                    symbols.uncertain_names.insert(n.name.clone());
                    let alias = edge.node.kind() == "import_alias" && i + 2 == self.ancestors.len();
                    n.kind = if alias {
                        OccurrenceKind::Alias
                    } else {
                        OccurrenceKind::Other
                    };
                    break;
                }
                // A capitalized pattern can be a constant or a new binding.
                // Navigation deliberately doesn't choose one in this case.
                (Rust, "match_pattern", "") | (Rust, "let_condition", "pattern")
                    if self.field != "type"
                        && n.name.starts_with(char::is_uppercase)
                        && let Some(methods) = &mut symbols.rust_methods =>
                {
                    methods.uncertain.insert(n.name.clone());
                    break;
                }
                (Rust, "extern_crate_declaration", _)
                    if let Some(methods) = &mut symbols.rust_methods =>
                {
                    methods.uncertain.insert(n.name.clone());
                    break;
                }
                (Rust, "attribute", _) if matches!(&*n.name, "path" | "r#path") => {
                    symbols.rust_module_paths = true;
                    rust_modules.attribute(self, i);
                    break;
                }
                (Rust, "attribute", _)
                    if matches!(&*n.name, "no_std" | "r#no_std")
                        && matches!(&self.ancestors[..i], [_, item] if item.node.kind() == "inner_attribute_item")
                        && let Some(name) = edge.node.named_child(0) =>
                {
                    // A crate root can select the core prelude for its
                    // children. In cfg_attr the first argument is the
                    // condition, only a later one can set no_std.
                    symbols.rust_exports.no_std |= self.node == name
                        || matches!(&self.source[name.byte_range()], "cfg_attr" | "r#cfg_attr")
                            && std::iter::successors(self.node.prev_sibling(), |s| {
                                s.prev_sibling()
                            })
                            .find(|s| !s.is_extra())
                            .is_some_and(|s| s.kind() == ",");
                    break;
                }
                (Rust, "attribute", _)
                    if &*n.name == "no_implicit_prelude"
                        && let Some(methods) = &mut symbols.rust_methods =>
                {
                    methods
                        .uncertain
                        .extend(["String".into(), "Iterator".into()]);
                    break;
                }
                (Typescript, "for_in_statement", "left")
                    if matches!(
                        self.node.kind(),
                        "identifier" | "shorthand_property_identifier_pattern"
                    ) && matches!(self.javascript_write(), Some(JavascriptWrite::Binding)) =>
                {
                    loop_writes.push(symbols.names.len());
                    break;
                }
                (Typescript, "abstract_class_declaration", "name") => {
                    namespaces.export(&self.ancestors[..i], &n.name);
                    break;
                }
                (Typescript, "export_specifier", "alias" | "name")
                    if (field == "alias" || edge.node.child_by_field_name("alias").is_none())
                        && let [outer @ .., clause] = &self.ancestors[..i]
                        && clause.node.kind() == "export_clause" =>
                {
                    namespaces.export(outer, &n.name);
                    // Continue to the export clause. The alias publishes a
                    // name without reading a global of the same spelling.
                }
                // In a declaration file, `export as namespace X` names the
                // module. The similarly shaped `export = X` reads X.
                (Typescript, "export_statement", "")
                    if i + 1 == self.ancestors.len()
                        && edge
                            .node
                            .children(&mut edge.node.walk())
                            .any(|child| child.kind() == "namespace") =>
                {
                    n.kind = OccurrenceKind::Other;
                    break;
                }
                (Typescript, "internal_module" | "module", "name") => {
                    // In A.B only A is bound in the surrounding scope.
                    let name = self.ancestors.get(i + 1).map_or(self.node, |e| e.node);
                    let first = self.node.start_byte() == name.start_byte();
                    let body = edge.node.child_by_field_name("body");
                    let scope = if first {
                        self.ancestors[..i]
                            .iter()
                            .rev()
                            // The root of a misread file is an error node.
                            .find(|e| {
                                e.node.kind() == "statement_block" || e.node.parent().is_none()
                            })
                            .map(|e| range(e.node))
                    } else {
                        body.map(range)
                    };
                    if let Some(scope) = scope {
                        if let Some(body) = body {
                            namespaces.segment(
                                scope.start as usize,
                                body,
                                first,
                                &self.ancestors[..i],
                                &n.name,
                            );
                        }
                        shadows.push((scope, n.name.clone()));
                    }
                    n.kind = OccurrenceKind::Other;
                    break;
                }
                (Python, "augmented_assignment", "left")
                    if self.ancestors[i + 1..].iter().all(|e| {
                        matches!(e.node.kind(), "tuple_pattern" | "parenthesized_expression")
                    }) =>
                {
                    // The update reads the existing binding and can replace it.
                    shadows.push((self.python_binding_scope(), n.name.clone()));
                    break;
                }
                (Python, "type_alias_statement", "left")
                    if self
                        .ancestors
                        .get(i + 1)
                        .is_some_and(|e| e.node.start_byte() == self.node.start_byte()) =>
                {
                    shadows.push((self.python_binding_scope(), n.name.clone()));
                    break;
                }
                // Another alias can write to the same module object.
                (
                    Python,
                    "assignment" | "augmented_assignment" | "for_statement" | "for_in_clause",
                    "left",
                )
                | (Python, "as_pattern", "alias")
                    if self.field == "attribute" && matches!(&*n.name, "mean" | "median") =>
                {
                    symbols.uncertain_names.insert(n.name.clone());
                    break;
                }
                (Typescript, "index_signature", "name") => {
                    n.kind = OccurrenceKind::Unbound;
                    break;
                }
                (Typescript, "nested_type_identifier", "module") => {
                    // The start of a longer path is an ordinary member, which
                    // an unplaced package answers as one outside.
                    let start = self.field == "property"
                        && (self.ancestors.last())
                            .is_some_and(|p| p.node.kind() == "member_expression");
                    // `i < a.length >> 1` is read as `i<a.length>` and `> 1`,
                    // and `let as = a.length` as a cast with an error.
                    let value = match &self.ancestors[..i] {
                        [.., b, call, _] if call.node.kind() == "instantiation_expression" => {
                            b.node.kind() == "binary_expression"
                        }
                        [.., cast] => cast.node.kind() == "as_expression" && cast.node.has_error(),
                        [] => false,
                    };
                    n.kind = if start || value {
                        OccurrenceKind::Other
                    } else {
                        OccurrenceKind::TypeQualifier
                    };
                    break;
                }
                (Python, "import_statement" | "import_from_statement" | "case_pattern", _)
                | (Go, "import_spec", _)
                | (
                    Typescript,
                    "nested_type_identifier" | "export_clause" | "namespace_export",
                    _,
                ) => {
                    n.kind = OccurrenceKind::Other;
                    break;
                }
                _ => field = edge.field,
            }
        }
    }

    // An attribute, a tuple element's name, and a parameter of a member
    // whose parameters are not declarations never name a primary-constructor
    // parameter.
    fn csharp_outside_primary(&self, name: &str) -> bool {
        if self.field == "name"
            && self
                .ancestors
                .last()
                .is_some_and(|e| e.node.kind() == "tuple_element")
        {
            return true;
        }
        self.ancestors
            .iter()
            .rev()
            .map(|e| e.node)
            .take_while(|node| !ty(node.kind()))
            .any(|node| {
                node.kind() == "attribute_list"
                    || matches!(
                        node.kind(),
                        "operator_declaration"
                            | "conversion_operator_declaration"
                            | "indexer_declaration"
                            | "delegate_declaration"
                    ) && node.child_by_field_name("parameters").is_some_and(|list| {
                        list.named_children(&mut list.walk()).any(|p| {
                            p.child_by_field_name("name").is_some_and(|id| {
                                csharp::identifier(&self.source[id.byte_range()]) == name
                            })
                        })
                    })
            })
    }

    fn usage(&self, n: &mut Occurrence, pool: &mut Pool<'s>) {
        if self.grammar == Grammar::Python {
            self.python_scopes(n);
        } else if self.grammar == Grammar::CSharp {
            // A member body, unlike an initializer, sees a same-named member
            // before a primary-constructor parameter.
            n.body_start = self
                .ancestors
                .iter()
                .rev()
                .map(|e| e.node)
                .take_while(|node| !ty(node.kind()))
                .filter(|node| {
                    matches!(
                        node.kind(),
                        "method_declaration"
                            | "constructor_declaration"
                            | "destructor_declaration"
                            | "operator_declaration"
                            | "conversion_operator_declaration"
                            | "accessor_declaration"
                            | "arrow_expression_clause"
                    )
                })
                .last()
                .map_or(0, |node| node.start_byte() as u32);
        }
        // A namespace in a PHP name, `App` in `App\User` or in
        // `namespace App\Models;`, has an empty receiver. The first one of a
        // name without a leading `\` has none, since it can be a `use` alias.
        if self.grammar == Grammar::Php
            && let [.., path, names] = self.ancestors
            && names.node.kind() == "namespace_name"
            && matches!(
                path.node.kind(),
                "qualified_name" | "relative_name" | "namespace_definition"
            )
        {
            n.qualified = true;
            if path.node.start_byte() != self.node.start_byte() {
                n.receiver = Some(intern(pool, ""));
            }
            return;
        }
        // Generic member names sit one or two edges below the access. Follow
        // only the name, never identifiers within its type arguments.
        let mut ancestors = self.ancestors;
        let mut field = self.field;
        while let Some((edge, outer)) = ancestors.split_last()
            && matches!(
                (self.grammar, edge.node.kind()),
                (Grammar::CSharp, "generic_name")
                    | (
                        Grammar::Cpp,
                        "template_method" | "template_function" | "dependent_name"
                    )
            )
        {
            field = edge.field;
            ancestors = outer;
        }
        // PHP's `\App\User` and `namespace\User` take their role from where
        // they stand, as `User` would. A `use` path is from the global
        // namespace. One in a group, `use App\{Models\User}`, is not read.
        let mut prefix = None;
        if self.grammar == Grammar::Php
            && let Some((edge, outer)) = ancestors.split_last()
            && matches!(edge.node.kind(), "qualified_name" | "relative_name")
        {
            let name = edge.node.byte_range().end - self.node.byte_range().len();
            let path = &self.source[edge.node.start_byte()..name];
            let clause = outer
                .last()
                .filter(|o| o.node.kind() == "namespace_use_clause");
            prefix = match clause.and_then(|c| c.node.parent()) {
                None => Some(path.into()),
                Some(u) if u.kind() == "namespace_use_declaration" => {
                    Some(format!("\\{}", path.trim_start_matches('\\')).into())
                }
                Some(_) => None,
            };
            if prefix.is_some() {
                field = edge.field;
                ancestors = outer;
            }
        }
        let Some(parent) = ancestors.last() else {
            return;
        };
        let p = parent.node;
        let k = p.kind();
        if self.grammar == Grammar::CSharp {
            match (k, field) {
                ("qualified_name" | "alias_qualified_name", "name") => {
                    n.receiver = Some(csharp::qualifier(p, self.source).unwrap_or_default().into());
                    n.qualified = true;
                    n.role = Role::Type;
                    return;
                }
                // Neither the alias being declared nor the left of :: is
                // an ordinary type reference.
                ("using_directive", "name") | ("alias_qualified_name", "alias") => {
                    n.receiver = Some(intern(pool, ""));
                    n.role = Role::Type;
                    return;
                }
                ("qualified_name" | "using_directive" | "type_argument_list" | "base_list", _) => {
                    n.role = Role::Type;
                    return;
                }
                // `new W { Name = x }` names the member W.Name.
                ("assignment_expression", "left")
                    if p.parent()
                        .is_some_and(|i| i.kind() == "initializer_expression") =>
                {
                    let created = p
                        .parent()
                        .and_then(|i| i.parent())
                        .filter(|c| c.kind() == "object_creation_expression");
                    n.receiver = Some(intern(
                        pool,
                        created
                            .and_then(|c| field_text(c, "type", self.source))
                            .unwrap_or(""),
                    ));
                    n.qualified = created.is_some();
                    n.role = Role::Member;
                    return;
                }
                _ => {}
            }
        }
        let receiver = match (k, field) {
            ("member_expression", "property")
            | ("attribute", "attribute")
            | ("field_access", "field")
            | ("method_invocation", "name")
            | (
                "member_call_expression"
                | "member_access_expression"
                | "nullsafe_member_call_expression"
                | "nullsafe_member_access_expression",
                "name",
            ) => Some(if self.grammar == Grammar::CSharp {
                "expression"
            } else {
                "object"
            }),
            // PHP class constants and Java method references have no field
            // labels on the two sides of ::.
            ("class_constant_access_expression" | "method_reference", _)
                if self.node.start_byte() > p.start_byte() =>
            {
                Some("")
            }
            ("scoped_call_expression" | "scoped_property_access_expression", "name")
            | ("qualified_identifier", "name") => Some("scope"),
            ("qualified_type", "name") => Some("package"),
            // `ns.Type` and `Color.Red` in a TypeScript type.
            ("nested_type_identifier", "name") => Some("module"),
            ("nested_identifier", "property") => Some("object"),
            ("selector_expression", "field") => Some("operand"),
            ("field_expression", "field") => Some(if self.grammar == Grammar::Rust {
                "value"
            } else {
                "argument"
            }),
            // A Java qualified name keeps its qualifier, `a.b` in `a.b.C`.
            // Its first part is a simple name.
            ("scoped_identifier", "name") if self.grammar == Grammar::Java => Some("scope"),
            ("scoped_type_identifier", _)
                if self.grammar == Grammar::Java && self.node.start_byte() == p.start_byte() =>
            {
                None
            }
            ("scoped_type_identifier", _) if self.grammar == Grammar::Java => Some(""),
            ("scoped_identifier" | "scoped_type_identifier", "name") => Some("path"),
            ("qualified_name" | "relative_name", _) if self.grammar == Grammar::Php => Some(""),
            ("token_tree", _)
                if self
                    .node
                    .prev_sibling()
                    .is_some_and(|v| matches!(v.kind(), "." | "::")) =>
            {
                Some("")
            }
            ("pair", "key") if self.grammar != Grammar::Python => Some(""),
            ("keyword_argument", "name")
            | ("field_designator" | "member_binding_expression", _) => Some(""),
            // The value of a Rust struct literal's field is an ordinary
            // expression, not a member.
            ("field_initializer", f) if f != "value" => Some(""),
            // So is the field named before the `:` in a struct pattern. The
            // shorthand `Widget { x }` is the new binding itself.
            ("field_pattern", "name") if self.node.kind() == "field_identifier" => Some(""),
            _ => None,
        };
        if let Some(key) = receiver
            && !(k == "method_invocation" && p.child_by_field_name("object").is_none())
        {
            n.qualified = matches!(
                k,
                "qualified_identifier"
                    | "scoped_identifier"
                    | "scoped_type_identifier"
                    | "qualified_type"
            );
            let qualifier = if k == "scoped_type_identifier" && self.grammar == Grammar::Java {
                p.named_child(0)
                    .map(|q| q.byte_range())
                    .filter(|r| r.len() <= 512)
                    .map(|r| &self.source[r])
            } else {
                field_text(p, key, self.source)
            };
            n.receiver = Some(intern(pool, qualifier.unwrap_or("")));
            // The qualifier of PHP's `Tax::RATE` has no field label. The
            // receiver keeps the `::` that marks a constant, unlike the
            // receiver of `Tax::$count` or `Tax::make()`.
            if self.grammar == Grammar::Php
                && k == "class_constant_access_expression"
                && let Some(scope) = p.named_child(0)
                && scope.byte_range().len() <= 512
            {
                n.receiver = Some(format!("{}::", &self.source[scope.byte_range()]).into());
            }
        }
        // `$count` in `Counter::$count` is a static property, not a variable.
        if self.grammar == Grammar::Php
            && k == "variable_name"
            && parent.field == "name"
            && let Some(access) = p.parent()
            && access.kind() == "scoped_property_access_expression"
        {
            let scope = field_text(access, "scope", self.source).unwrap_or("");
            n.receiver = Some(intern(pool, scope));
        }
        // The receiver is the namespace path with its final `\`.
        if let Some(prefix) = prefix {
            n.receiver = Some(prefix);
            n.qualified = true;
        }
        // `ns::N<1>`, `ns::N<1>::type` and `ns::template N<1>` are qualified
        // names too, while `N<1>::type` is not.
        if self.grammar == Grammar::Cpp && k == "template_type" && field == "name" {
            let before = self.source[..self.node.start_byte()].trim_end();
            let before = before.strip_suffix("template").unwrap_or(before);
            n.qualified = before.trim_end().ends_with("::");
        }
        // The name before `=` in `Trait<X = …>` is the trait's associated
        // type. It is received through the trait only where the path is
        // bare or `self::` and the nearest module, or block for a bare path,
        // declares that trait with that type, since nothing else there can
        // be named so.
        if k == "type_binding" && field == "name" {
            let path = p.parent().and_then(|a| a.parent());
            let path = path.and_then(|t| t.child_by_field_name("type"));
            let bare = path.is_some_and(|t| t.kind() == "type_identifier");
            let path = path.filter(|t| bare || field_text(*t, "path", self.source) == Some("self"));
            let trait_name = path.map(|t| simple(&self.source[t.byte_range()]));
            let module = self.ancestors.iter().rev().map(|e| e.node).find(|m| {
                matches!((m.kind(), bare), ("block", true) | ("source_file", _))
                    || m.parent().is_some_and(|i| i.kind() == "mod_item")
            });
            let named = |n: Node, name| field_text(n, "name", self.source) == name;
            let item = field_text(p, "name", self.source);
            let declared = module.is_some_and(|m| {
                m.named_children(&mut m.walk())
                    .filter(|c| c.kind() == "trait_item" && named(*c, trait_name))
                    .filter_map(|c| c.child_by_field_name("body"))
                    .any(|b| {
                        b.named_children(&mut b.walk())
                            .any(|t| t.kind() == "associated_type" && named(t, item))
                    })
            });
            n.receiver = Some(intern(pool, trait_name.filter(|_| declared).unwrap_or("")));
        }
        // A Go key names a field only in a struct's literal. A named type
        // declared in the repository is looked up for one.
        let go_key = (k == "literal_element" && parent.field == "key")
            .then(|| go_key_type(p))
            .flatten();
        // An element literal of a named type is looked up as `T[]`.
        let named = go_key
            .and_then(|(t, steps)| Some(go_composite(t, self.source)? + &"[]".repeat(steps)))
            .filter(|t| !t.starts_with('[') && t.split(' ').next() != Some("struct"));
        if let Some(t) = &named {
            n.receiver = Some(t.as_str().into());
        }
        // C#'s `goto case X` names a constant, not a label.
        n.role = if matches!(
            k,
            "goto_statement" | "labeled_statement" | "break_statement" | "continue_statement"
        ) && !p.children(&mut p.walk()).any(|c| c.kind() == "case")
            || k == "named_label_statement" && written_label(self.node)
            || self.grammar == Grammar::Rust && k == "label"
            // The name in Go's `package x` is no use, and no label is in
            // scope there.
            || k == "package_clause"
        {
            Role::Label
        } else if self.grammar == Grammar::Rust && k == "lifetime" {
            Role::Lifetime
        } else if matches!((k, field), ("argument", "name") | ("pair_pattern", "key"))
            || k == "jsx_attribute"
            || go_key.is_some_and(|(t, _)| t.kind() == "struct_type")
        {
            Role::Member
        } else if named.is_some() {
            Role::Key
        } else if k == "macro_invocation"
            // Macro arguments with a closure can be reparsed as a call.
            || self.grammar == Grammar::Rust
                && field == "function"
                && self.source[self.node.end_byte()..].starts_with('!')
        {
            Role::Macro
        } else if self.grammar == Grammar::Java
            && k == "method_reference"
            && p.child(p.child_count() as u32 - 1)
                .is_some_and(|last| last.kind() == "new")
        {
            // In T::<Args>new the receiver must be a type, even when a
            // variable or field has the same name. T::method can use either.
            Role::Type
        } else if self.grammar == Grammar::Java
            && (matches!(k, "method_invocation" | "field_access") && field == "object"
                || k == "method_reference" && self.node.start_byte() == p.start_byte())
        {
            Role::Qualifier
        } else if k == "new_expression"
            && field == "constructor"
            && resolve::family(self.grammar) == Grammar::Typescript
        {
            // The constructor is a value and may be a local or parameter.
            Role::Call
        } else if self.node.kind() == "type_identifier"
            || self.grammar == Grammar::Go && go_predeclared_type_operand(self.node, self.source)
            || self.grammar == Grammar::Php
                && (matches!(
                    k,
                    "scoped_call_expression" | "scoped_property_access_expression"
                ) && field == "scope"
                    || k == "class_constant_access_expression"
                        && self.node.start_byte() == p.start_byte()
                    // A class after extends, implements or instanceof, or a
                    // trait a class uses.
                    || matches!(k, "base_clause" | "class_interface_clause" | "use_declaration")
                    || k == "binary_expression" && field == "right"
                        && p.child_by_field_name("operator")
                            .is_some_and(|o| o.kind() == "instanceof"))
            || matches!(field, "type" | "returns")
            // An annotation names its type, never a field.
            || self.grammar == Grammar::Java
                && matches!(k, "annotation" | "marker_annotation")
                && field == "name"
            || matches!(
                k,
                "named_type" | "object_creation_expression" | "new_expression" | "type"
            )
        {
            Role::Type
        } else if field == "function"
            || matches!(
                k,
                "method_invocation" | "member_call_expression" | "scoped_call_expression"
            ) && field == "name"
            || n.receiver.is_some() && parent.field == "function"
        {
            Role::Call
        } else if self.grammar == Grammar::Php && php_variable(self.ancestors) {
            Role::Variable
        } else {
            Role::Read
        };
    }
}
