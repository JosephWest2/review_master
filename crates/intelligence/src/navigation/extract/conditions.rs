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
    // Map the start of a retried typedef back to its original declaration.
    pub typedefs: HashMap<usize, usize>,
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
    if (tree.root_node().has_error() || source.contains("[["))
        && source.contains("typedef")
        && (source.contains("noexcept") || source.contains("->"))
        && let Some((text, parsed)) = callback_typedefs(source, tree, deadline, &mut bindings)?
    {
        let (recovered, bindings) = conditions(&text, &parsed, deadline, bindings)?;
        return Ok((Some(recovered.unwrap_or(parsed)), bindings));
    }
    conditions(source, tree, deadline, bindings)
}

// The C++ grammar can split a callback typedef at ')' or read names
// inside sizeof as declarations. Work by statement, since a typedef can
// introduce several callbacks and the damaged tree can lose any of them.
fn callback_typedefs(
    source: &str,
    tree: &Tree,
    deadline: Instant,
    bindings: &mut Bindings,
) -> Result<Option<(String, Tree)>, Limit> {
    #[derive(Default)]
    struct Candidate {
        depth: i32,
        keyword: usize,
        first: usize,
        end: usize,
        params_end: Option<usize>,
        owners: Vec<std::ops::Range<usize>>,
    }
    let mut current: Option<Candidate> = None;
    let mut suspended = Vec::new();
    let mut bodies = HashSet::new();
    let mut broken = HashMap::new();
    let mut braces = 0;
    let mut open = None;
    let mut close = None;
    let mut previous = "";
    cpp_tokens(tree, deadline, |token, _| {
        let pos = token.start_byte();
        let kind = token.kind();
        // Suspend only declarations that span this brace. A lambda body
        // can contain independent typedefs, each with its own semicolon.
        if kind == "{" || kind == "}" {
            if kind == "{" {
                if let Some(candidate) = current.take()
                    && (candidate.depth > 0 || candidate.params_end.is_some())
                {
                    suspended.push((braces, pos, candidate));
                }
                braces += 1;
            } else {
                current = None;
                braces -= 1;
                if suspended.last().is_some_and(|(level, ..)| *level == braces) {
                    current = suspended.pop().map(|(_, start, candidate)| {
                        bodies.insert(start..token.end_byte());
                        candidate
                    });
                }
            }
            open = None;
            close = None;
            previous = kind;
            return;
        }
        // A leading attribute can turn the keyword into a type name.
        if kind == "typedef" || (is_name(kind) && &source[token.byte_range()] == "typedef") {
            current = Some(Candidate {
                keyword: pos,
                ..Default::default()
            });
            open = None;
            close = None;
            return;
        }
        let Some(candidate) = &mut current else {
            return;
        };
        if candidate.first == 0 {
            candidate.first = pos;
        }
        // Comments are extras. Include a simple template-id in an owner
        // such as (api::Reader<long>::*F).
        if !is_name(kind)
            && !matches!(
                kind,
                "::" | ":"
                    | "*"
                    | "<"
                    | ">"
                    | ">>"
                    | "long"
                    | "short"
                    | "signed"
                    | "unsigned"
                    | "number_literal"
                    | "template"
            )
        {
            open = None;
        }
        match kind {
            ";" => {
                if let Some(mut candidate) = current.take()
                    && let Some(end) = candidate.params_end
                {
                    candidate.end = token.end_byte();
                    broken.insert(end, candidate);
                }
            }
            "(" => {
                candidate.depth += 1;
                open = (candidate.depth == 1).then_some(token.end_byte());
                close = None;
            }
            ")" => {
                candidate.depth -= 1;
                close = (candidate.depth == 0).then_some(token.end_byte());
                open = None;
            }
            "*" => {
                // (Reader::*F) is also unrecognized in field declarations.
                // Retry as (*F) without moving the alias or its parameters.
                if let Some(start) = open.take()
                    && matches!(previous, "::" | ":")
                {
                    candidate.owners.push(start..pos);
                }
                close = None;
            }
            _ if close.is_some() => match &source[token.byte_range()] {
                "const" | "volatile" | "&" | "&&" => {}
                "noexcept" | "->" => {
                    // Keep the first suffix even when other callbacks follow.
                    candidate.params_end = candidate.params_end.or(close.take());
                }
                _ => close = None,
            },
            _ => {}
        }
        previous = kind;
    })?;
    if broken.is_empty() {
        return Ok(None);
    }
    let mut bytes = source.as_bytes().to_vec();
    for candidate in broken.values() {
        blank(&mut bytes[candidate.keyword..candidate.keyword + "typedef".len()]);
        for owner in &candidate.owners {
            blank(&mut bytes[owner.clone()]);
        }
    }
    let text = String::from_utf8(bytes).unwrap();
    let parsed = Grammar::Cpp.parse(&text, deadline)?;
    cpp_tokens(&parsed, deadline, |token, parents| {
        if token.kind() == ")"
            && let [.., statement, decl, params] = parents
            && params.kind() == "parameter_list"
            && decl.kind() == "function_declarator"
            && matches!(statement.kind(), "declaration" | "field_declaration")
            && decl.end_byte() > params.end_byte()
            && let Some(candidate) = broken.get(&params.end_byte())
            && candidate.end == statement.end_byte()
            && intact_callback(*statement, &bodies, deadline)
            && (candidate.first == statement.start_byte()
                || (statement.start_byte() < candidate.keyword
                    && statement
                        .child_by_field_name("type")
                        .is_some_and(|ty| ty.start_byte() == candidate.first)))
        {
            let start = statement.start_byte();
            bindings
                .typedefs
                .insert(start, start.min(candidate.keyword));
            broken.remove(&params.end_byte());
        }
    })?;
    if broken.is_empty() {
        return Ok(Some((text, parsed)));
    }
    // Keep the alias but omit an unverified suffix from navigation.
    let mut bytes = text.into_bytes();
    // The prefix can itself contain a verified typedef. Undo only the
    // edits belonging to failed statements, then omit their suffixes in
    // source order so overlapping failures cannot restore each other.
    let mut suffixes = Vec::new();
    for (end, candidate) in broken {
        let keyword = candidate.keyword..candidate.keyword + "typedef".len();
        bytes[keyword.clone()].copy_from_slice(&source.as_bytes()[keyword]);
        for owner in candidate.owners {
            bytes[owner.clone()].copy_from_slice(&source.as_bytes()[owner]);
        }
        suffixes.push(end..candidate.end - 1);
    }
    suffixes.sort_unstable_by_key(|range| range.start);
    let mut omitted_until = 0;
    for range in suffixes {
        if range.end > omitted_until {
            blank(&mut bytes[range.start.max(omitted_until)..range.end]);
            omitted_until = range.end;
        }
    }
    let text = String::from_utf8(bytes).unwrap();
    let parsed = Grammar::Cpp.parse(&text, deadline)?;
    Ok(Some((text, parsed)))
}

// Errors propagate to every ancestor. A lambda body is a separate scope
// when both braces match the original tokens. Check its own declarations
// independently, while still rejecting errors anywhere in the declarator.
fn intact_callback(
    statement: Node<'_>,
    bodies: &HashSet<std::ops::Range<usize>>,
    deadline: Instant,
) -> bool {
    if !statement.has_error() {
        return true;
    }
    let mut cursor = statement.walk();
    loop {
        if Instant::now() >= deadline {
            return false;
        }
        let node = cursor.node();
        if node.has_error()
            && !(node.kind() == "compound_statement" && bodies.contains(&node.byte_range()))
        {
            if node.is_error() || node.is_missing() || !cursor.goto_first_child() {
                return false;
            }
            continue;
        }
        while !cursor.goto_next_sibling() {
            if !cursor.goto_parent() {
                return true;
            }
        }
    }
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
