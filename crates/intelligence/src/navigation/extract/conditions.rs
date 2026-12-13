use super::*;

// The C parser accepts T *x = p and T &x = y as binary expressions,
// and int (x) = y as assignment to a call. Check the C++ syntax too.
pub(super) fn possible(tree: &Tree, deadline: Instant) -> Result<bool, Limit> {
    let mut possible = false;
    cpp_tokens(tree, deadline, |token, parents| {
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
    parens: Option<(usize, usize)>,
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
    if !source.contains('=') && !source.contains("for") {
        return Ok((fallback()?, bindings));
    }
    let mut stack: Vec<Option<Box<Header>>> = Vec::new();
    let mut previous = [("", 0); 4];
    let mut headers = HashMap::new();
    cpp_tokens(tree, deadline, |token, _| {
        let pos = token.start_byte();
        let kind = token.kind();
        let (prev, start) = previous[3];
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
                "=" => {
                    if let [
                        ("primitive_type", ty),
                        ("(", open),
                        ("identifier", _),
                        (")", close),
                    ] = previous
                        // A C function-like macro can have a name such as
                        // bool or size_t. Only unwrap a built-in C keyword.
                        && matches!(source[ty..open].trim(), "int" | "char" | "float" | "double")
                    {
                        header.parens = Some((open, close));
                    }
                }
                _ => {}
            }
        }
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
                    if header.update.is_some() || header.equal.is_some() || header.parens.is_some()
                    {
                        headers.insert(header.start, header);
                    }
                }
            }
            _ => {}
        }
        previous = [previous[1], previous[2], previous[3], (kind, pos)];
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
        if let Some((l, r)) = h.parens {
            probe[l] = b' ';
            probe[r] = b' ';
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
        if let Some((l, r)) = h.parens.filter(|(l, _)| decl.byte_range().contains(l)) {
            rewritten[l] = b' ';
            rewritten[r] = b' ';
        }
        // Keep the real for statement, including the update and body.
        // Extract its condition as an expression and supply the declarator's
        // position explicitly so ordinary assignments never bind a new name.
        if h.update.is_none() {
            return;
        }
        let Some(mut name) = decl.child_by_field_name("declarator") else {
            return;
        };
        while matches!(name.kind(), "pointer_declarator" | "reference_declarator") {
            let Some(inner) = name
                .child_by_field_name("declarator")
                .or_else(|| name.named_child(0))
            else {
                return;
            };
            name = inner;
        }
        if name.kind() != "identifier" {
            return;
        }
        blank(&mut rewritten[decl.start_byte()..name.start_byte()]);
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
