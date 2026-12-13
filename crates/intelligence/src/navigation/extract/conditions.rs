use super::*;

// The C parser accepts T *x = p and T &x = y as binary expressions,
// int (x) = y as assignment to a call, and T *(x){p} as multiplication
// by a compound literal. Check the C++ syntax too.
pub(super) fn possible(tree: &Tree, deadline: Instant) -> Result<bool, Limit> {
    let mut possible = false;
    cpp_tokens(tree, deadline, |token, parents| {
        if token.kind() == "("
            && let [.., parent, literal] = parents
            && literal.kind() == "compound_literal_expression"
            && parent.kind() == "binary_expression"
        {
            possible = true;
        }
        if token.kind() == "="
            && let [.., parent, assignment] = parents
            && assignment.kind() == "assignment_expression"
            && (parent.kind() == "binary_expression"
                || assignment
                    .child_by_field_name("left")
                    .is_some_and(|n| n.kind() == "call_expression"))
        {
            possible = true;
        }
    })?;
    Ok(possible)
}

#[derive(Default)]
struct Header {
    start: usize,
    is_for: bool,
    semis: usize,
    condition_initializer: bool,
    last: usize,
    update: Option<std::ops::Range<usize>>,
    equal: Option<usize>,
    parens: Vec<usize>,
}

fn declarator_name(mut node: Node<'_>) -> Option<Node<'_>> {
    for _ in 0..256 {
        node = match node.kind() {
            "identifier" => return Some(node),
            "pointer_declarator" => node.child_by_field_name("declarator")?,
            // Neither wrapper has a declarator field. Comments are named extras.
            "reference_declarator" | "parenthesized_declarator" => node
                .named_children(&mut node.walk())
                .find(|n| !n.is_extra())?,
            _ => return None,
        };
    }
    None
}

// Keep evidence for aliases local to their scope. A parameter, local or
// function-like macro with the same name can instead make T(x) a call.
#[derive(Default)]
struct Aliases<'a> {
    scopes: HashMap<&'a str, Vec<(usize, bool)>>,
    macros: HashSet<&'a str>,
}

// A callable in an init-statement hides the type through that statement
// only. A parameter in a prototype expires with the declaration itself.
fn shadow_end(parents: &[Node<'_>]) -> Option<usize> {
    let mut parameter = false;
    for n in parents.iter().rev().take(256) {
        match n.kind() {
            "parameter_declaration" | "optional_parameter_declaration" => parameter = true,
            "declaration" if parameter => return Some(n.end_byte()),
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
            | "field_declaration_list"
            | "template_declaration"
            | "translation_unit" => return Some(n.end_byte()),
            _ => {}
        }
    }
    None
}

impl<'a> Aliases<'a> {
    fn record(&mut self, token: Node<'_>, parents: &[Node<'_>], source: &'a str) {
        let Some(parent) = parents.last() else { return };
        if !matches!(token.kind(), "identifier" | "type_identifier") {
            return;
        }
        let text = &source[token.byte_range()];
        match (token.kind(), parent.kind()) {
            ("type_identifier", _) => {
                // A typedef may have several declarators, including pointers.
                let mut ancestors = parents.iter().rev().take(256).skip_while(|n| {
                    matches!(
                        n.kind(),
                        "pointer_declarator" | "reference_declarator" | "parenthesized_declarator"
                    )
                });
                let (Some(decl), Some(owner)) = (ancestors.next(), ancestors.next()) else {
                    return;
                };
                if (decl.kind() == "type_definition"
                    && decl.child_by_field_name("type") != Some(token))
                    || (decl.kind() == "alias_declaration"
                        && decl.child_by_field_name("name") == Some(token))
                {
                    self.scopes
                        .entry(text)
                        .or_default()
                        .push((owner.end_byte(), true));
                }
            }
            ("identifier", "preproc_function_def")
                if parent.child_by_field_name("name") == Some(token) =>
            {
                self.macros.insert(text);
            }
            ("identifier", "lambda_capture_initializer")
                if parent.child_by_field_name("left") != Some(token) => {}
            (
                "identifier",
                "function_declarator"
                | "parameter_declaration"
                | "optional_parameter_declaration"
                | "init_declarator"
                | "declaration"
                | "pointer_declarator"
                | "reference_declarator"
                | "parenthesized_declarator"
                | "structured_binding_declarator"
                | "lambda_capture_initializer"
                | "for_range_loop",
            ) if let Some(entries) = self.scopes.get_mut(text)
                && let Some(end) = shadow_end(parents) =>
            {
                entries.push((end, false));
            }
            _ => {}
        }
    }

    fn known(&mut self, text: &str, pos: usize) -> bool {
        if self.macros.contains(text) {
            return false;
        }
        let Some(entries) = self.scopes.get_mut(text) else {
            // The grammar also calls library names like size_t primitive.
            // Only trust actual type keywords without a declaration.
            return matches!(
                text,
                "int"
                    | "char"
                    | "float"
                    | "double"
                    | "bool"
                    | "wchar_t"
                    | "char8_t"
                    | "char16_t"
                    | "char32_t"
            );
        };
        while entries.last().is_some_and(|(end, _)| *end <= pos) {
            entries.pop();
        }
        entries.last().is_some_and(|(_, ty)| *ty)
    }
}

// T(*x) = p can be a call returning an lvalue, and T *(x){p} can
// multiply a compound literal. Only try removing grouping after a known
// type at the start of the condition. Leave the declaration to the parser.
#[derive(Default)]
struct Grouping {
    active: bool,
    parens: Vec<usize>,
}

impl Grouping {
    fn token(&mut self, kind: &str, pos: usize) {
        if !self.active {
            return;
        }
        match kind {
            "(" | ")" if self.parens.len() < 512 => self.parens.push(pos),
            "*" | "&" | "&&" | "const" | "volatile" | "primitive_type" | "identifier"
            | "type_identifier" => {}
            _ => self.active = false,
        }
    }
}

fn blank(bytes: &mut [u8]) {
    for b in bytes {
        if *b != b'\n' {
            *b = b' ';
        }
    }
}

// The C++ grammar accepts declarations in if, while and switch but not
// in a traditional for. Try all loop headers as if (init; condition) in
// one parse. Also try equivalent direct lists and unparenthesized names.
// Keep only edits confirmed by an intact declaration in the value field.
pub(super) fn recover(
    source: &str,
    tree: &Tree,
    deadline: Instant,
) -> Result<(Option<Tree>, HashMap<usize, u32>), Limit> {
    let mut bindings = HashMap::new();
    let fallback = || cpp_direct_captures(source, tree, deadline);
    if !source.contains(['=', '*', '&']) && !source.contains("for") {
        return Ok((fallback()?, bindings));
    }
    let mut stack: Vec<Option<Box<Header>>> = Vec::new();
    let mut previous = ("", 0);
    let mut group = Grouping::default();
    let mut aliases = Aliases::default();
    let mut headers = HashMap::new();
    cpp_tokens(tree, deadline, |token, parents| {
        let pos = token.start_byte();
        let kind = token.kind();
        let (prev, start) = previous;
        aliases.record(token, parents, source);
        if let Some(Some(header)) = stack.last_mut() {
            // Both grammars can parse `Node *node = next` as arithmetic
            // without an error. Probe a possible initializer between the
            // two semicolons, even when the rest of the file parsed cleanly.
            if header.is_for && header.semis == 1 && matches!(kind, "=" | "{") {
                header.condition_initializer = true;
            }
            match kind {
                ";" => {
                    header.semis += 1;
                    header.last = pos;
                }
                "{" if prev == "=" => header.equal = Some(start),
                "=" | "{" if prev == ")" && group.active => {
                    header.parens = std::mem::take(&mut group.parens);
                }
                _ => {}
            }
            if matches!(prev, "(" | ";") && (!header.is_for || header.semis == 1) {
                group = Grouping {
                    active: matches!(kind, "primitive_type" | "identifier" | "type_identifier")
                        && aliases.known(&source[token.byte_range()], pos),
                    parens: Vec::new(),
                };
            }
        }
        group.token(kind, pos);
        match kind {
            "(" | "[" | "{" => stack.push(
                (kind == "(" && matches!(prev, "if" | "while" | "switch" | "for")).then(|| {
                    Box::new(Header {
                        start,
                        is_for: prev == "for",
                        ..Header::default()
                    })
                }),
            ),
            ")" | "]" | "}" => {
                if let Some(Some(mut header)) = stack.pop()
                    && kind == ")"
                {
                    if header.condition_initializer && header.semis == 2 {
                        header.update = Some(header.last..pos);
                    }
                    if header.update.is_some()
                        || header.equal.is_some()
                        || !header.parens.is_empty()
                    {
                        headers.insert(header.start, header);
                    }
                }
            }
            _ => {}
        }
        previous = (kind, pos);
    })?;
    if headers.is_empty() {
        return Ok((fallback()?, bindings));
    }
    let mut probe = source.as_bytes().to_vec();
    for h in headers.values() {
        if Instant::now() >= deadline {
            return Err(Limit::Timeout);
        }
        if let Some(update) = &h.update {
            probe[h.start..h.start + 3].copy_from_slice(b"if ");
            blank(&mut probe[update.clone()]);
        }
        if let Some(eq) = h.equal {
            probe[eq] = b' ';
        }
        for &pos in &h.parens {
            probe[pos] = b' ';
        }
    }
    let parsed = Grammar::Cpp.parse(std::str::from_utf8(&probe).unwrap(), deadline)?;
    let mut rewritten = source.as_bytes().to_vec();
    cpp_tokens(&parsed, deadline, |token, parents| {
        if token.kind() != "(" {
            return;
        }
        let [.., stmt, clause] = parents else { return };
        if clause.kind() != "condition_clause" || clause.has_error() {
            return;
        }
        let Some(h) = headers.get(&stmt.start_byte()) else {
            return;
        };
        let Some(decl) = clause
            .child_by_field_name("value")
            .filter(|n| n.kind() == "declaration")
        else {
            return;
        };
        if let Some(eq) = h.equal.filter(|pos| decl.byte_range().contains(pos)) {
            rewritten[eq] = b' ';
        }
        for &pos in &h.parens {
            if decl.byte_range().contains(&pos) {
                rewritten[pos] = b' ';
            }
        }
        // Keep the real for statement, including the update and body.
        // Extract its condition as an expression and supply the declarator's
        // position explicitly so ordinary assignments never bind a new name.
        if h.update.is_none() {
            return;
        }
        let Some(declarator) = decl.child_by_field_name("declarator") else {
            return;
        };
        let Some(name) = declarator_name(declarator) else {
            return;
        };
        blank(&mut rewritten[decl.start_byte()..name.start_byte()]);
        blank(&mut rewritten[name.end_byte()..declarator.end_byte()]);
        if let Some(value) = decl.child_by_field_name("value")
            && value.kind() == "initializer_list"
        {
            rewritten[value.start_byte()] = b'(';
            rewritten[value.end_byte() - 1] = b')';
        }
        bindings.insert(stmt.start_byte(), name.start_byte() as u32);
    })?;
    if rewritten == source.as_bytes() {
        return Ok((fallback()?, bindings));
    }
    let rewritten = std::str::from_utf8(&rewritten).unwrap();
    let parsed = Grammar::Cpp.parse(rewritten, deadline)?;
    let recovered = cpp_direct_captures(rewritten, &parsed, deadline)?;
    Ok((Some(recovered.unwrap_or(parsed)), bindings))
}
