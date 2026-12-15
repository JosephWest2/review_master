mod bindings;
mod conditions;
mod documentation;
pub(super) mod methods;
mod rust;
mod saved;
use super::*;
use crate::{
    Limit,
    tree_sitter::{Node, Tree},
};
use saved::SavedWriters;
use std::time::Instant;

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

impl Grammar {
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
        let tree = self.parse(source, deadline)?;
        self.extract(source, &tree, deadline)
    }

    /// Try likely C++ declarations first to avoid parsing large templates
    /// as broken C. For ordinary array-heavy headers, prefer a clean C parse.
    /// Text alone never selects C++: confirm syntax after capture recovery.
    pub fn header_symbols(source: &str, deadline: Instant) -> Result<Symbols, Limit> {
        let c = if source.contains("template")
            || source.contains("namespace")
            || source.contains("decltype")
        {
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
            grammar: self,
            package: String::new(),
            csharp: Default::default(),
            names: vec![],
            definitions: HashMap::new(),
            containers: vec![],
            imports: vec![],
            uncertain_bindings: tree.root_node().has_error(),
            rust_module_paths: false,
            rust_exports: RustScope::default(),
            uncertain_names: HashSet::new(),
            // A caller can supply the imports for an included method call.
            rust_methods: (self == Grammar::Rust
                && (source.contains("chars") || source.contains("include")))
            .then(Box::default),
            written_members: HashSet::new(),
            js_this: HashMap::new(),
            js_methods: None,
            js_derived: HashSet::new(),
            js_dynamic_methods: HashSet::new(),
            js_writes: HashSet::new(),
            class_deletions: HashMap::new(),
        };
        if !self.navigable() {
            return Ok(out);
        }
        let mut methods = methods::Collector::default();
        let js_receivers = out.read_imports(source, tree, deadline, |node| {
            methods.saved.save(node, source);
        })?;
        if self == Grammar::Rust && out.uncertain_bindings {
            // A parse error or truncated import list can hide any binding.
            // Actual globs below have a known scope at each include! site.
            out.rust_exports.prelude_overridden = true;
        }
        // A cursor retains the ancestry and field edges in one pass. In
        // particular, don't search from the root for each identifier's parent.
        let mut cursor = tree.walk();
        let mut stack = Vec::new();
        let js = resolve::family(self) == Grammar::Typescript;
        let mut write_keys = HashSet::new();
        let mut call_writes = HashMap::new();
        let mut uncertain_call_end = 0;
        let mut writes = Vec::new();
        let mut pool = HashMap::new();
        let mut binding_scopes = HashMap::new();
        let mut shadows = Vec::new();
        let mut namespaces = Namespaces::default();
        let mut loop_writes = Vec::new();
        let mut oversized_rust_names = Vec::new();
        let mut rust_modules = rust::Modules::default();
        let mut count = 0;
        let mut last = 0;
        let mut column = 1;
        loop {
            let node = cursor.node();
            let kind = node.kind();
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
                        if let Some(methods) = &mut out.rust_methods {
                            methods.inline_modules.push(range(body));
                        }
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
                rust::record_root(&mut out, node, &stack, source);
            }
            if self == Grammar::CSharp {
                out.csharp.record(node, source, ty(kind))?;
                if kind == "query_expression" {
                    out.csharp.query(node, &mut binding_scopes);
                }
            }
            if self == Grammar::Python && kind == "wildcard_import"
                || self == Grammar::Rust && kind == "use_wildcard"
                || self == Grammar::Go && kind == "dot"
            {
                out.uncertain_bindings = true;
            }
            if kind == "for_statement"
                && let Some(&name) = conditions.loops.get(&node.start_byte())
            {
                binding_scopes.insert(name, range(node));
            }
            if let Some(owner) = container(self, node, source) {
                out.containers.push((range(node), intern(&mut pool, owner)));
            }
            let site = Site {
                source,
                ancestors: &stack,
                field,
                node,
                grammar: self,
                typedefs: &conditions.typedefs,
            };
            if js {
                methods.observe(&site, &mut call_writes);
                if kind == "class_heritage"
                    && let Some(class) = stack.last()
                    && let Some(name) = class.node.child_by_field_name("name")
                {
                    out.js_derived.insert(name.start_byte() as u32);
                }
                if matches!(kind, "call_expression" | "new_expression")
                    && javascript_call_writes(
                        &site,
                        &mut call_writes,
                        &mut write_keys,
                        &mut methods,
                    )?
                {
                    uncertain_call_end = uncertain_call_end.max(node.end_byte());
                }
                // If a computed invocation was too ambiguous to finish, any
                // visible receiver (or its prototype) could have been written.
                // The cursor already visits each once. Keep known declarations
                // and don't manufacture new ones from speculative arguments.
                if node.start_byte() < uncertain_call_end
                    && matches!(
                        kind,
                        "identifier" | "shorthand_property_identifier" | "this" | "super"
                    )
                {
                    let pending = call_writes.entry(node.id()).or_default();
                    for prototype in [false, true] {
                        pending.push(JavascriptWrite::Members {
                            prototype,
                            keys: Arc::from([None]),
                            declare: false,
                        });
                    }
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
                // A super assignment or accessor uses the current receiver,
                // but its key is not a new declaration in this class.
                if matches!(kind, "this" | "super")
                    && let Some(receiver) = site.javascript_this()
                {
                    for write in site.javascript_writes(&mut call_writes) {
                        if matches!(write, JavascriptWrite::Alias) {
                            methods.alias_this(receiver);
                        }
                        if let JavascriptWrite::Members {
                            prototype,
                            keys,
                            declare,
                        } = write
                            && (!prototype || receiver.is_static)
                        {
                            let mut receiver = receiver;
                            receiver.is_static &= !prototype;
                            record_class_write(&mut out.js_writes, receiver, &keys, source);
                            if declare && kind == "this" {
                                mark_write_keys(&mut write_keys, &keys);
                            }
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
                    || (self == Grammar::Rust && kind == "shorthand_field_identifier"))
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
                        python_closure: 0,
                        role: Role::Read,
                        receiver: None,
                        kind: OccurrenceKind::Reference,
                        qualified: false,
                    };
                    site.usage(&mut n, &mut pool);
                    if let Some(methods) = &mut out.rust_methods {
                        if let Some(raw) = token.strip_prefix("r#") {
                            // The same binding can be spelled with or without r#.
                            methods.uncertain.insert(intern(&mut pool, raw));
                        }
                        if let Some(receiver) = site.rust_receiver(&n, &out.names) {
                            methods.calls.insert(n.byte, receiver);
                        }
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
                        && matches!(
                            kind,
                            "identifier"
                                | "shorthand_property_identifier"
                                | "shorthand_property_identifier_pattern"
                        )
                    {
                        let tracked = js_receivers.contains(token);
                        for write in site.javascript_writes(&mut call_writes) {
                            methods.write(out.names.len(), &write, source);
                            if tracked && !matches!(write, JavascriptWrite::Alias) {
                                if let JavascriptWrite::Members {
                                    keys,
                                    declare: true,
                                    ..
                                } = &write
                                {
                                    mark_write_keys(&mut write_keys, keys);
                                }
                                writes.push((out.names.len(), write));
                            }
                        }
                    }
                    if js
                        && n.receiver.as_deref() == Some("this")
                        && let Some(receiver) = site.javascript_this()
                    {
                        out.js_this.insert(n.byte, receiver);
                    }
                    if let Some(mut def) = site.binding(
                        &n,
                        &mut pool,
                        &mut out,
                        write_key,
                        binding_scopes.remove(&n.byte),
                        &mut namespaces,
                    ) {
                        if def.js_member && site.field == "key" {
                            // The literal declares the property at this position.
                            n.receiver = None;
                        }
                        if conditions.uncertain.contains(&n.byte) {
                            def.uncertain_from = n.byte;
                        }
                        def.pos = out.names.len() as u32;
                        let defs = out.definitions.entry(n.name.clone()).or_default();
                        if js {
                            methods.definition(&site, &def, defs.len());
                        }
                        defs.push(def);
                        n.kind = OccurrenceKind::Definition;
                    } else if self == Grammar::CSharp
                        && n.receiver.is_none()
                        && n.role != Role::Type
                        && site.implicit_accessor(&n.name, token)
                    {
                        out.csharp.implicit_accessors.push(n.byte);
                    }
                    if js && n.role == Role::Call && n.receiver.is_some() {
                        methods.call(&site, out.names.len());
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
                    namespaces.suppress(&mut out.names, deadline)?;
                    suppress_shadowed_references(&mut out.names, shadows);
                    if js && !tree.root_node().has_error() {
                        methods.finish(&mut out, deadline)?;
                    }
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
    ids: HashMap<(usize, usize, Name), usize>,
    owner: HashMap<usize, usize>,
    implicit: HashSet<usize>,
    bodies: Vec<(std::ops::Range<u32>, usize)>,
    exports: HashMap<usize, HashSet<Name>>,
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
            && !body.named_children(&mut body.walk()).any(|child| {
                child.kind() == "export_statement"
                    && child.child_by_field_name("declaration").is_none()
            })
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
    // Only the instance-method collector treats escaping to an alias as
    // a possible write. Forward it through calls returning their target.
    Alias,
    Members {
        prototype: bool,
        keys: Arc<[Option<Node<'t>>]>,
        // Possible calls through a saved function or a computed property
        // can rule out a jump, but their arguments need not be definitions.
        declare: bool,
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
                ..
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

fn javascript_wrapper(kind: &str) -> bool {
    matches!(
        kind,
        "parenthesized_expression"
            | "non_null_expression"
            | "as_expression"
            | "satisfies_expression"
            | "type_assertion"
            | "instantiation_expression"
    )
}

fn javascript_ungroup(mut node: Node<'_>) -> Node<'_> {
    while javascript_wrapper(node.kind()) {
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

fn javascript_property<'t>(node: Node<'t>, source: &str) -> Option<Node<'t>> {
    if let Some(property) = node.child_by_field_name("property") {
        return javascript_key(property, source);
    }
    javascript_literal_key(node.child_by_field_name("index")?)
}

fn javascript_member_name<'s>(node: Node<'_>, source: &'s str) -> Option<&'s str> {
    javascript_property(node, source).map(|key| &source[key.byte_range()])
}

fn javascript_key<'t>(key: Node<'t>, source: &str) -> Option<Node<'t>> {
    match key.kind() {
        "property_identifier"
        | "private_property_identifier"
        | "shorthand_property_identifier"
        | "shorthand_property_identifier_pattern"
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
    // Across all decoded alternatives, could a call supply an explicit this?
    explicit_receiver: bool,
    owner_depth: usize,
    computed_invocation: bool,
    // A returned bound function belongs to the call that produced it.
    // Its bind property can be several wrappers away (bind.call, etc.).
    bound_call: Option<usize>,
    // Re-entering an owner to invoke it must use the same interpretation
    // of each computed method that produced that owner.
    methods: Vec<(usize, Option<&'static str>)>,
    opaque_owner: Option<usize>,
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
        self.bound_call = None;
        self.methods.clear();
        self.opaque_owner = None;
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

#[derive(Clone, Copy, PartialEq, Eq)]
enum JavascriptMutator {
    Assign,
    Properties,
    Keyed,
    Set,
    Identity,
    ReceiverIdentity { computed: bool },
    Apply,
    Unknown,
}

fn javascript_helper(name: &str) -> bool {
    methods::legacy_accessor(name)
        || matches!(name, "call" | "apply" | "bind")
        || javascript_writer("Object", name).is_some()
        || javascript_writer("Reflect", name).is_some()
}

// The bool says whether the helper returns the object it writes.
fn javascript_writer(builtin: &str, method: &str) -> Option<(JavascriptMutator, bool)> {
    use JavascriptMutator::*;
    Some(match (builtin, method) {
        ("Object.prototype" | "Object" | "Reflect", "valueOf") => {
            (ReceiverIdentity { computed: false }, true)
        }
        ("Object", "assign") => (Assign, true),
        ("Object", "defineProperties") => (Properties, true),
        ("Object", "defineProperty") => (Keyed, true),
        ("Object", "seal" | "freeze" | "preventExtensions" | "setPrototypeOf") => (Identity, true),
        ("Reflect", "defineProperty" | "deleteProperty") => (Keyed, false),
        ("Reflect", "apply") => (Apply, false),
        ("Reflect", "set") => (Set, false),
        _ => return None,
    })
}

struct JavascriptCall<'t> {
    mutator: JavascriptMutator,
    returns_target: bool,
    declare: bool,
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
    call_id: usize,
    construct: bool,
    function: Node<'t>,
    this_arg: Option<Node<'t>>,
    args: JavascriptArgs<'t>,
    // Arguments supplied to a function returned by this call, e.g. f.bind(x)(y).
    later: Vec<(Option<Node<'t>>, JavascriptArgs<'t>)>,
}

impl<'t> Invocation<'t> {
    fn new(
        call: Node<'t>,
        source: &str,
        choices: &mut JavascriptChoices,
        saved: &SavedWriters<'_>,
    ) -> Option<Self> {
        let construct = call.kind() == "new_expression";
        let function = choices.value(call.child_by_field_name(if construct {
            "constructor"
        } else {
            "function"
        })?);
        // Leave qualification to peel, where a wrapper can itself return
        // the global object. Ordinary constructors need no argument walk.
        let possible_object = if function.kind() == "identifier" {
            &source[function.byte_range()] == "Object"
        } else {
            function.child_by_field_name("object").is_some()
                && javascript_member_name(function, source).is_none_or(|name| name == "Object")
        };
        let returned_function = matches!(function.kind(), "call_expression" | "new_expression");
        if construct && !possible_object && !returned_function {
            return None;
        }
        // Avoid expanding arguments on ordinary calls.
        if !returned_function && !possible_object && saved.get(function, source).is_none() {
            let object = javascript_value(function.child_by_field_name("object")?);
            if javascript_object_fields(object).is_empty()
                && function.kind() != "subscript_expression"
                && object.kind() != "subscript_expression"
                && !(object.kind() == "member_expression"
                    && javascript_member_name(object, source).is_none())
                && !(matches!(object.kind(), "call_expression" | "new_expression")
                    && javascript_member_name(function, source).is_some_and(javascript_helper))
                && !matches!(
                    javascript_member_name(object, source),
                    Some("Object" | "Reflect")
                )
                && !matches!(choices.builtin(object, source), Some("Object" | "Reflect"))
                && !matches!(
                    javascript_member_name(function, source),
                    Some("call" | "apply" | "bind" | "__defineGetter__" | "__defineSetter__")
                )
            {
                return None;
            }
        }
        Some(Self {
            call_id: call.id(),
            construct,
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

    fn apply(&mut self, start: usize, source: &str, choices: &mut JavascriptChoices) {
        let (receiver, next) = javascript_slot(&self.args.values, start, choices);
        let (list, _) = javascript_slot(&self.args.values, next, choices);
        self.this_arg = receiver;
        self.args = JavascriptArgs::applied(list, source, choices);
    }

    fn peel(
        mut self,
        source: &str,
        choices: &mut JavascriptChoices,
        budget: &mut usize,
        saved: &SavedWriters<'_>,
    ) -> Option<JavascriptCall<'t>> {
        use JavascriptMutator::*;
        let mut indirect = false;
        loop {
            *budget = budget.checked_sub(1)?;
            let callee = choices.value(self.function);
            choices.computed_invocation |= callee.child_by_field_name("index").is_some_and(|key| {
                !methods::scalar_key(key) && javascript_literal_key(key).is_none()
            });
            if matches!(callee.kind(), "call_expression" | "new_expression") {
                let mut inner = Self::new(callee, source, choices, saved)?;
                self.later.push((self.this_arg, self.args));
                inner.later = self.later;
                inner.call_id = self.call_id;
                self = inner;
                continue;
            }
            let mut declare = true;
            let (mutator, returns_target) = if let Some(receiver) = self.this_arg
                && saved.computed(callee, source)
                && self.args.may_define_accessor()
                // A saved computed helper may be either an accessor
                // or valueOf. Replay both when the arguments fit.
                && (saved.get(callee, source).is_none() || choices.pick(2) == 0)
            {
                declare = false;
                self.args.values.insert(0, receiver);
                (Keyed, false)
            } else if let Some(writer) = saved.get(callee, source) {
                declare = false;
                writer
            } else if matches!(
                saved.helper_owner(callee, source, choices, budget),
                Some(("Object", _))
            ) {
                // Object(obj) and new Object(obj) both return obj. A
                // computed property can also be an accessor, so retain
                // the ordinary call interpretation on the other replay.
                (Identity, true)
            } else if self.construct {
                // A computed constructor isn't a method call on its owner.
                return None;
            } else {
                let raw = choices.value(callee.child_by_field_name("object")?);
                let mut method = choices
                    .method(callee, source)
                    .map(|n| &source[n.byte_range()]);
                // Leave the original target in place for call/apply/bind
                // and accessors. Their receiver can itself carry writes.
                let object = if method.is_none_or(|m| {
                    javascript_writer("Object", m).is_some()
                        || javascript_writer("Reflect", m).is_some()
                }) {
                    saved.owner(raw, source, choices, budget)
                } else {
                    raw
                };
                indirect |= raw != object;
                let builtin =
                    saved
                        .helper_owner(object, source, choices, budget)
                        .map(|(name, wrapped)| {
                            indirect |= wrapped;
                            name
                        });
                // Resolve the prototype only for a possible valueOf with
                // an explicit receiver. Ordinary method calls stay opaque.
                let computed = method.is_none()
                    && callee
                        .child_by_field_name("index")
                        .is_some_and(|key| !methods::scalar_key(key));
                let value_of = self.this_arg.is_some()
                    && (method == Some("valueOf") || computed)
                    && (matches!(builtin, Some("Object" | "Reflect"))
                        || saved.inherits_value_of(object, source, choices, budget));
                // A variable key on a helper can select an invocation
                // method. Replay the ordinary subscript as well, without
                // promoting any speculative argument to a declaration.
                if computed {
                    let alternatives: &[_] = if value_of && builtin == Some("Reflect") {
                        &[None, Some("apply"), Some("valueOf")]
                    } else if value_of {
                        &[
                            None,
                            Some("call"),
                            Some("apply"),
                            Some("bind"),
                            Some("valueOf"),
                        ]
                    } else if builtin == Some("Reflect") {
                        &[None, Some("apply")]
                    } else if builtin == Some("Object")
                        // After peeling call or apply, the supplied function
                        // can own the write even for Function.prototype[key].
                        || self.this_arg.is_some()
                        || choices.bound_call == Some(object.id())
                        || saved.get(object, source).is_some()
                        // An opaque call did not return a helper on this
                        // path. Re-decoding its computed inputs as possible
                        // accessors would replay the entire chain.
                        || object.kind() != "call_expression"
                            && saved.possible_accessor(object, source)
                        || javascript_member_name(object, source).is_some_and(javascript_helper)
                    {
                        &[None, Some("call"), Some("apply"), Some("bind")]
                    } else {
                        &[None]
                    };
                    method = if let Some((_, selected)) =
                        choices.methods.iter().find(|(id, _)| *id == callee.id())
                    {
                        *selected
                    } else {
                        let selected = alternatives[choices.pick(alternatives.len())];
                        choices.methods.push((callee.id(), selected));
                        selected
                    };
                    indirect |= method.is_some();
                }
                choices.explicit_receiver |=
                    matches!(method, Some("call" | "apply" | "bind")) || computed;
                let function = self.this_arg.unwrap_or(object);
                let args = &self.args.values;
                match (builtin, method) {
                    (_, Some("valueOf")) if value_of => (ReceiverIdentity { computed }, true),
                    (_, Some("call" | "bind")) => {
                        // A bind by itself performs no write. Its arguments precede
                        // those of the invocation and its this overrides the caller's.
                        let suffix = if method == Some("bind") {
                            let Some((_, suffix)) = self.later.pop() else {
                                // An outer computed subscript can still invoke
                                // this bound function via call, apply or bind.
                                choices.bound_call = Some(self.call_id);
                                return None;
                            };
                            suffix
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
                    (Some("Reflect"), Some("apply")) => (Apply, false),
                    (_, Some("apply")) => {
                        self.function = function;
                        self.apply(0, source, choices);
                        continue;
                    }
                    // These accessors take their target from this, including
                    // when call, apply or bind supplied an explicit receiver.
                    (_, Some("__defineGetter__" | "__defineSetter__")) => {
                        // One alternative of a computed key is only a possible accessor.
                        declare = javascript_member_name(callee, source).is_some();
                        if !self.args.may_define_accessor() {
                            return None;
                        }
                        self.args.values.insert(0, function);
                        (Keyed, false)
                    }
                    // On a built-in, a computed call with an explicit this
                    // can target that receiver or the helper's arguments.
                    (Some(b @ ("Object" | "Reflect")), None)
                        if self.this_arg.is_none() || choices.pick(2) == 0 =>
                    {
                        (Unknown, b == "Object")
                    }
                    // An unknown method can be either legacy accessor. As
                    // above, call/apply/bind can supply the actual receiver.
                    (_, None)
                        if let Some(index) = callee.child_by_field_name("index")
                            && !methods::scalar_key(index) =>
                    {
                        // A computed method can hide a write. Only a known
                        // accessor can make its key a declaration.
                        declare = !matches!(builtin, Some("Object" | "Reflect"))
                            && methods::escaped_accessor(javascript_value(index), source);
                        if !self.args.may_define_accessor() {
                            return None;
                        }
                        self.args.values.insert(0, function);
                        (Keyed, false)
                    }
                    _ => {
                        // Deleting and defining have the same write target.
                        // Only the latter can introduce a declaration.
                        declare = method != Some("deleteProperty");
                        javascript_writer(builtin?, method?)?
                    }
                }
            };
            // Unlike Object(x), valueOf ignores every argument. Normalize
            // the receiver before following returned helpers or writes.
            if matches!(mutator, ReceiverIdentity { .. }) {
                self.args.values.clear();
                self.args.values.push(self.this_arg?);
            }
            if matches!(mutator, Apply) {
                choices.explicit_receiver = true;
                indirect |= !declare;
                let (target, start) = javascript_slot(&self.args.values, 0, choices);
                self.function = target?;
                self.apply(start, source, choices);
                continue;
            }
            // A returned target can itself be a writer, e.g.
            // Object.freeze(Object.assign)(item, patch). Keep the outer
            // receiver for an accessor invoked through call or apply.
            if let Some((receiver, args)) = self.later.pop() {
                if !returns_target {
                    return None;
                }
                self.construct = false;
                self.function = javascript_slot(&self.args.values, 0, choices).0?;
                self.this_arg = receiver;
                self.args = args;
                indirect = true;
                continue;
            }
            return Some(JavascriptCall {
                mutator,
                returns_target,
                declare: declare && !indirect,
                args: self.args,
            });
        }
    }
}

impl<'t> JavascriptArgs<'t> {
    // A legacy accessor requires both a property key and a function.
    fn may_define_accessor(&self) -> bool {
        self.opaque_tail
            || self.values.len() >= 2
            || self.values.iter().any(|v| v.kind() == "spread_element")
    }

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
            "identifier"
            | "shorthand_property_identifier"
            | "this"
            | "super"
            | "call_expression"
            | "new_expression" => {
                targets.push((node, prototype));
            }
            "member_expression" | "subscript_expression" if !prototype => {
                // Keep the computed target itself for the method collector.
                // It can reach the prototype through either C[key] or x[key].
                let key = javascript_member_name(node, source);
                if matches!(key, None | Some("constructor")) {
                    targets.push((node, false));
                }
                if matches!(key, None | Some("prototype"))
                    && let Some(object) = node.child_by_field_name("object")
                {
                    pending.push((object, true));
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

type CallWrites<'t> = HashMap<usize, Vec<JavascriptWrite<'t>>>;

// The cursor visits outer calls first. Move writes to the returned object
// down to its target, keeping the inner call's own writes as well.
// Return true when the cursor must conservatively mark possible receivers.
fn javascript_call_writes<'t>(
    site: &Site<'_, 't, '_>,
    writes: &mut CallWrites<'t>,
    marked: &mut HashSet<usize>,
    methods: &mut methods::Collector<'_>,
) -> Result<bool, Limit> {
    let mut choices = JavascriptChoices::default();
    let mut returned = None;
    let mut forwarded = HashMap::new();
    // Bound branching through nested wrappers just like other extraction
    // limits. Never publish a partial set of writes as complete evidence.
    let mut budget = JAVASCRIPT_CALL_BUDGET;
    loop {
        budget = budget.checked_sub(1).ok_or(Limit::Captures)?;
        if let Some(invocation) =
            Invocation::new(site.node, site.source, &mut choices, &methods.saved)
            && let Some(call) =
                invocation.peel(site.source, &mut choices, &mut budget, &methods.saved)
        {
            let outer = returned.get_or_insert_with(|| site.javascript_writes(writes));
            // An unknown Object or Reflect call can return a shared
            // prototype. A write through that result can affect even a
            // fresh instance. A standalone accessor call has no such use.
            if !outer.is_empty()
                && matches!(call.mutator, JavascriptMutator::Unknown)
                && call.args.values.first().is_none_or(|arg| {
                    let arg = javascript_value(*arg);
                    !methods::scalar_key(arg) && !matches!(arg.kind(), "string" | "template_string")
                })
            {
                methods.uncertain = true;
            }
            // A saved computed result might instead be an accessor's
            // return value. For a local, wait for writes to that binding.
            let defer = matches!(
                call.mutator,
                JavascriptMutator::ReceiverIdentity { computed: true }
            ) && matches!(outer.as_slice(), [JavascriptWrite::Alias])
                && call
                    .args
                    .values
                    .first()
                    .is_some_and(|&receiver| methods.defer_receiver(site, receiver));
            let forward = !outer.is_empty() && !defer;
            if let Err(limit) = javascript_record_call(
                call,
                site.source,
                &methods.saved,
                forward.then_some(&mut forwarded),
                writes,
                marked,
                &mut budget,
            ) && budget != 0
            {
                return Err(limit);
            }
        }
        if budget == 0 {
            if !choices.computed_invocation {
                return Err(Limit::Captures);
            }
            methods.uncertain = true;
        }
        if budget == 0 || !choices.advance() {
            methods.explicit_receiver |= choices.explicit_receiver;
            // An opaque call has no known target to forward to.
            let Some(outer) = returned else {
                writes.remove(&site.node.id());
                return Ok(budget == 0);
            };
            // Several alternatives can reach the same receiver. Forward
            // outer writes once, retaining declarations if any known call
            // reached that target without going through a saved helper.
            for (id, (prototype, declare)) in forwarded {
                let mut pending = outer.clone();
                pending.retain_mut(|write| match write {
                    JavascriptWrite::Alias => true,
                    JavascriptWrite::Binding => !prototype,
                    JavascriptWrite::Members {
                        prototype: inner,
                        declare: known,
                        ..
                    } => {
                        if prototype && *inner {
                            return false;
                        }
                        *inner |= prototype;
                        *known &= declare;
                        true
                    }
                });
                if !pending.is_empty() {
                    writes.entry(id).or_default().extend(pending);
                }
            }
            return Ok(budget == 0);
        }
    }
}

fn javascript_record_call<'t>(
    call: JavascriptCall<'t>,
    source: &str,
    saved: &SavedWriters<'_>,
    mut forwarded: Option<&mut HashMap<usize, (bool, bool)>>,
    writes: &mut CallWrites<'t>,
    marked: &mut HashSet<usize>,
    budget: &mut usize,
) -> Result<(), Limit> {
    let installs_accessor = saved.installs_accessor(&call, source);
    let JavascriptCall {
        mutator,
        returns_target,
        declare,
        args,
    } = call;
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
        let mut keys = if (set && uncertain && spread.is_some_and(|i| i < 2))
            || matches!(mutator, JavascriptMutator::Unknown)
        {
            vec![None]
        } else if matches!(
            mutator,
            JavascriptMutator::Identity | JavascriptMutator::ReceiverIdentity { .. }
        ) {
            Vec::new()
        } else if matches!(
            mutator,
            JavascriptMutator::Assign | JavascriptMutator::Properties
        ) {
            let mut keys = javascript_assign_keys(args[position + 1..].iter().copied(), source);
            if opaque_tail {
                keys.push(None);
            }
            keys
        } else {
            let key = if set { 1 } else { position + 1 };
            vec![args.get(key).copied().and_then(javascript_literal_key)]
        };
        if installs_accessor {
            keys.push(None);
        }
        if receiver && declare {
            // The key precedes the explicit receiver in traversal order.
            mark_write_keys(marked, &keys);
        }
        // Every alternative shares the same (potentially large) source object.
        let keys: Arc<[_]> = keys.into();
        for (target, prototype) in targets {
            if returns_target && let Some(forwarded) = forwarded.as_deref_mut() {
                forwarded.entry(target.id()).or_insert((prototype, false)).1 |= declare;
            }
            if !keys.is_empty() {
                writes
                    .entry(target.id())
                    .or_default()
                    .push(JavascriptWrite::Members {
                        prototype,
                        keys: keys.clone(),
                        declare,
                    });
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
        // The call interpretation of bound[key](null, []) passes
        // the empty apply list as a source. It has no enumerable keys.
        if object.kind() == "array" && object.named_child_count() == 0 {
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
                JavascriptWrite::Members {
                    prototype, keys, ..
                } if d.kind == Kind::Type && d.js_value_name => {
                    let receiver = JsThis {
                        class: Some(byte),
                        is_static: !prototype,
                    };
                    record_class_write(&mut self.js_writes, receiver, &keys, source);
                }
                JavascriptWrite::Members {
                    prototype: false,
                    keys,
                    ..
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
            | "struct_declaration"
            | "record_declaration"
            | "enum_declaration"
    )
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
fn container<'s>(g: Grammar, node: Node<'_>, src: &'s str) -> Option<&'s str> {
    let k = node.kind();
    if ty(k) {
        return field_text(node, "name", src);
    }
    if k == "impl_item" {
        return field_text(node, "type", src).map(simple);
    }
    if g == Grammar::Go && k == "method_declaration" {
        return field_text(node, "receiver", src).map(simple);
    }
    None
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
                        "class_declaration" => {
                            Some(class.node.child_by_field_name("name")?.start_byte() as u32)
                        }
                        "class" | "abstract_class_declaration" => None,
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
        let mut writes = pending.remove(&self.node.id()).unwrap_or_default();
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
                        declare: true,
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
                (kind, _) if javascript_wrapper(kind) => {}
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
                    n.python_closure = scope_range(self.grammar, node).start;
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
                            n.python_closure = node.start_byte() as u32 + 1;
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
                    n.kind = OccurrenceKind::Other;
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
                            .find(|e| matches!(e.node.kind(), "statement_block" | "program"))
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
                // Each type case has its own implicit variable. The case
                // types and the guard expression still use the outer scope.
                (Go, "type_switch_statement", "alias") => {
                    n.kind = OccurrenceKind::Other;
                    for case in edge.node.named_children(&mut edge.node.walk()) {
                        if matches!(case.kind(), "type_case" | "default_case")
                            && let Some(body) = case
                                .named_children(&mut case.walk())
                                .find(|child| child.kind() == "statement_list")
                        {
                            shadows.push((range(body), n.name.clone()));
                        }
                    }
                    break;
                }
                (Go, "receive_statement", "left")
                    if edge
                        .node
                        .children(&mut edge.node.walk())
                        .any(|child| child.kind() == ":=") =>
                {
                    n.kind = OccurrenceKind::Other;
                    if let Some(case) = self.ancestors[..i].last() {
                        shadows.push((range(edge.node).end..range(case.node).end, n.name.clone()));
                    }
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
                | (Python, "function_definition" | "class_definition", "type_parameters") => {
                    let inner = &self.ancestors[i + 1..];
                    if field == "left"
                        && inner
                            .first()
                            .is_some_and(|e| e.node.start_byte() == self.node.start_byte())
                    {
                        shadows.push((self.python_binding_scope(), n.name.clone()));
                    } else if let Some(list) =
                        inner.iter().position(|e| e.node.kind() == "type_parameter")
                        && let Some(param) = inner.get(list + 1)
                        && param.node.start_byte() == self.python_parameter_start()
                    {
                        shadows.push((range(edge.node), n.name.clone()));
                    }
                    break;
                }
                (Go, "function_declaration" | "type_spec" | "type_alias", "type_parameters")
                    if self.field == "name"
                        && self
                            .ancestors
                            .last()
                            .is_some_and(|e| e.node.kind() == "type_parameter_declaration") =>
                {
                    shadows.push((range(edge.node), n.name.clone()));
                    break;
                }
                // Receiver type arguments declare the method's own parameters.
                (Go, "method_declaration", "receiver")
                    if self.ancestors[i + 1..]
                        .iter()
                        .any(|e| e.node.kind() == "type_arguments") =>
                {
                    shadows.push((range(edge.node), n.name.clone()));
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

    fn usage(&self, n: &mut Occurrence, pool: &mut Pool<'s>) {
        if self.grammar == Grammar::Python {
            self.python_scopes(n);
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
            ("selector_expression", "field") => Some("operand"),
            ("field_expression", "field") => Some(if self.grammar == Grammar::Rust {
                "value"
            } else {
                "argument"
            }),
            ("scoped_identifier" | "scoped_type_identifier", "name") => Some("path"),
            // A qualified type's final component is not a simple imported name.
            ("scoped_type_identifier", _) if self.grammar == Grammar::Java => Some(""),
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
            | ("field_designator" | "member_binding_expression" | "field_initializer", _) => {
                Some("")
            }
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
            n.receiver = Some(intern(pool, field_text(p, key, self.source).unwrap_or("")));
        }
        n.role = if matches!(k, "goto_statement" | "labeled_statement") {
            Role::Label
        } else if k == "macro_invocation" {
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
            || self.grammar == Grammar::Php
                && (matches!(
                    k,
                    "scoped_call_expression" | "scoped_property_access_expression"
                ) && field == "scope"
                    || k == "class_constant_access_expression"
                        && self.node.start_byte() == p.start_byte())
            || matches!(field, "type" | "returns")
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
        } else {
            Role::Read
        };
    }
}
