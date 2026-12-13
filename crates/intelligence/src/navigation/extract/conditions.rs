mod aliases;
use super::*;
use aliases::{Aliases, Evidence};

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
    type_pos: usize,
    uncertain: bool,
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

#[derive(Default)]
pub(super) struct Bindings {
    pub loops: HashMap<usize, u32>,
    pub uncertain: HashSet<u32>,
    // Statement starts in the retry where the typedef keyword was blanked.
    pub typedefs: HashSet<usize>,
}

// T(*x) = p can be a call returning an lvalue, and T *(x){p} can
// multiply a compound literal. Record grouping first, then check
// the leading name once all class members are available.
#[derive(Default)]
struct Grouping {
    active: bool,
    type_pos: usize,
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
) -> Result<(Option<Tree>, Bindings), Limit> {
    // A comment between # and the directive can turn the hash into an
    // ERROR token and the rest of the line into part of the next function.
    // Repair those hashes in one parse, leaving offsets and newlines intact.
    if tree.root_node().has_error() && source.contains("/*") && source.contains('#') {
        let mut edited = None;
        cpp_tokens(tree, deadline, |token, _| {
            if !token.is_error() || source[token.byte_range()].trim_end() != "#" {
                return;
            }
            let tail = &source[token.start_byte() + 1..];
            let mut rest = tail.trim_start_matches([' ', '\t']);
            if !rest.starts_with("/*") {
                return;
            }
            while let Some(comment) = rest.strip_prefix("/*") {
                let Some((_, after)) = comment.split_once("*/") else {
                    return;
                };
                rest = after.trim_start_matches([' ', '\t']);
            }
            if rest.starts_with(|c: char| c.is_ascii_alphabetic()) {
                let end = source.len() - rest.len();
                let bytes = edited.get_or_insert_with(|| source.as_bytes().to_vec());
                blank(&mut bytes[token.start_byte()..end]);
                bytes[end - 1] = b'#';
            }
        })?;
        if let Some(bytes) = edited {
            let normalized = std::str::from_utf8(&bytes).unwrap();
            let parsed = Grammar::Cpp.parse(normalized, deadline)?;
            let (recovered, bindings) = recover_conditions(normalized, &parsed, deadline)?;
            return Ok((Some(recovered.unwrap_or(parsed)), bindings));
        }
    }
    recover_conditions(source, tree, deadline)
}

fn recover_conditions(
    source: &str,
    tree: &Tree,
    deadline: Instant,
) -> Result<(Option<Tree>, Bindings), Limit> {
    let mut bindings = Bindings::default();
    if tree.root_node().has_error()
        && source.contains("typedef")
        && (source.contains("noexcept") || source.contains("->"))
        && let Some((text, parsed)) = callback_typedefs(source, tree, deadline, &mut bindings)?
    {
        let (recovered, bindings) = conditions(&text, &parsed, deadline, bindings)?;
        return Ok((Some(recovered.unwrap_or(parsed)), bindings));
    }
    conditions(source, tree, deadline, bindings)
}

// A typedef can end at ')' in the C++ grammar. Its suffix may even
// parse as a second function declaring a parameter inside sizeof.
// Retry all such declarations together, keeping byte positions intact.
fn callback_typedefs(
    source: &str,
    tree: &Tree,
    deadline: Instant,
    bindings: &mut Bindings,
) -> Result<Option<(String, Tree)>, Limit> {
    struct Candidate {
        keyword: std::ops::Range<usize>,
        first: usize,
        suffix: std::ops::Range<usize>,
    }
    let mut pending = None;
    let mut broken = HashMap::new();
    let mut keyword = None;
    let mut start = None;
    let mut suffix = None;
    cpp_tokens(tree, deadline, |token, parents| {
        if let Some(pos) = keyword.take() {
            start = Some((pos, token.start_byte()));
        }
        if token.kind() == "typedef" {
            keyword = Some(token.byte_range());
        }
        if let Some((params, keyword, first)) = pending.take()
            && matches!(&source[token.byte_range()], "noexcept" | "->")
        {
            suffix = Some((params, keyword, first, token.start_byte()));
        }
        if token.kind() == ";"
            && let Some((params, keyword, first, from)) = suffix.take()
        {
            broken.insert(
                params,
                Candidate {
                    keyword,
                    first,
                    suffix: from..token.start_byte(),
                },
            );
        }
        if token.kind() == ")"
            && let [outer @ .., decl, params] = parents
            && params.kind() == "parameter_list"
            && decl.kind() == "function_declarator"
            && decl.end_byte() == params.end_byte()
            && let Some(def) = outer
                .iter()
                .rev()
                .take(2)
                .find(|p| p.kind() == "type_definition" && p.has_error())
            && let Some((pos, first)) = &start
            && pos.start == def.start_byte()
        {
            pending = Some((range(*params), pos.clone(), *first));
        }
    })?;
    if broken.is_empty() {
        return Ok(None);
    }
    let mut text = source.to_owned();
    for candidate in broken.values() {
        text.replace_range(candidate.keyword.clone(), "       ");
    }
    let parsed = Grammar::Cpp.parse(&text, deadline)?;
    cpp_tokens(&parsed, deadline, |token, parents| {
        if token.kind() == ")"
            && let [.., statement, decl, params] = parents
            && params.kind() == "parameter_list"
            && decl.kind() == "function_declarator"
            && matches!(statement.kind(), "declaration" | "field_declaration")
            && !statement.has_error()
            && decl.end_byte() > params.end_byte()
            && let Some(candidate) = broken.get(&range(*params))
            && candidate.first == statement.start_byte()
        {
            bindings.typedefs.insert(candidate.first);
            broken.remove(&range(*params));
        }
    })?;
    if broken.is_empty() {
        return Ok(Some((text, parsed)));
    }
    // Keep the alias but omit an unverified suffix from navigation.
    let mut bytes = text.into_bytes();
    for candidate in broken.into_values() {
        bytes[candidate.keyword].copy_from_slice(b"typedef");
        blank(&mut bytes[candidate.suffix]);
    }
    let text = String::from_utf8(bytes).unwrap();
    let parsed = Grammar::Cpp.parse(&text, deadline)?;
    Ok(Some((text, parsed)))
}

fn conditions(
    source: &str,
    tree: &Tree,
    deadline: Instant,
    mut bindings: Bindings,
) -> Result<(Option<Tree>, Bindings), Limit> {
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
        aliases.record(token, parents, source, &bindings.typedefs);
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
                    header.type_pos = group.type_pos;
                    header.parens = std::mem::take(&mut group.parens);
                }
                _ => {}
            }
            if matches!(prev, "(" | ";") && (!header.is_for || header.semis == 1) {
                group = Grouping {
                    active: matches!(kind, "primitive_type" | "identifier" | "type_identifier"),
                    type_pos: pos,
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
    let groups: HashMap<_, _> = headers
        .values()
        .filter(|h| !h.parens.is_empty())
        .map(|h| (h.type_pos, h.start))
        .collect();
    if !groups.is_empty() {
        cpp_tokens(tree, deadline, |token, parents| {
            let Some(start) = groups.get(&token.start_byte()) else {
                return;
            };
            let header = headers.get_mut(start).unwrap();
            match aliases.evidence(source, token, parents) {
                Evidence::Value => header.parens.clear(),
                Evidence::Unknown => header.uncertain = true,
                Evidence::Type => {}
            }
        })?;
        headers.retain(|_, h| h.update.is_some() || h.equal.is_some() || !h.parens.is_empty());
    }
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
        if h.update.is_none() && !h.uncertain {
            return;
        }
        let Some(declarator) = decl.child_by_field_name("declarator") else {
            return;
        };
        let Some(name) = declarator_name(declarator) else {
            return;
        };
        if h.uncertain {
            bindings.uncertain.insert(name.start_byte() as u32);
            if h.update.is_none() {
                return;
            }
        }
        blank(&mut rewritten[decl.start_byte()..name.start_byte()]);
        blank(&mut rewritten[name.end_byte()..declarator.end_byte()]);
        if let Some(value) = decl.child_by_field_name("value")
            && value.kind() == "initializer_list"
        {
            rewritten[value.start_byte()] = b'(';
            rewritten[value.end_byte() - 1] = b')';
        }
        bindings
            .loops
            .insert(stmt.start_byte(), name.start_byte() as u32);
    })?;
    if rewritten == source.as_bytes() {
        return Ok((fallback()?, bindings));
    }
    let rewritten = std::str::from_utf8(&rewritten).unwrap();
    let parsed = Grammar::Cpp.parse(rewritten, deadline)?;
    let recovered = cpp_direct_captures(rewritten, &parsed, deadline)?;
    Ok((Some(recovered.unwrap_or(parsed)), bindings))
}
