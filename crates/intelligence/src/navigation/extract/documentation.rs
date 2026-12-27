//! Read only syntax attached to a declaration in this parse.
use super::*;

const LIMIT: usize = 320;

fn plain_text<'a>(lines: impl IntoIterator<Item = &'a str>) -> Option<Box<str>> {
    let mut out = String::new();
    let mut remaining = LIMIT;
    for word in lines.into_iter().flat_map(str::split_whitespace) {
        if !out.is_empty() {
            if remaining < 2 {
                out.push('…');
                break;
            }
            out.push(' ');
            remaining -= 1;
        }
        for c in word.chars() {
            if remaining == 0 {
                out.push('…');
                return Some(out.into());
            }
            out.push(c);
            remaining -= 1;
        }
    }
    (!out.is_empty()).then(|| out.into())
}

// Retain blank lines and spacing inside examples for the reader. Each spelling
// has its own scalar budget, so a long indent cannot expand the navigation page.
pub(super) fn excerpt<'a>(
    lines: impl Iterator<Item = &'a str> + Clone,
) -> Option<Box<Documentation>> {
    let plain = plain_text(lines.clone())?;
    let mut layout = String::new();
    let mut remaining = LIMIT;
    let mut blank = false;
    'lines: for line in lines {
        let line = line.trim_end();
        if line.is_empty() {
            blank = true;
            continue;
        }
        let separator = if layout.is_empty() {
            ""
        } else if blank {
            "\n\n"
        } else {
            "\n"
        };
        blank = false;
        for c in separator.chars().chain(line.chars()) {
            if remaining == 0 {
                layout.push('…');
                break 'lines;
            }
            remaining -= 1;
            layout.push(c);
        }
    }
    let lines = (layout != *plain).then(|| layout.into());
    Some(Box::new(Documentation { plain, lines }))
}

// The first star in /** belongs to the opener. On later lines strip a
// decorative margin only when it runs through the whole block. In particular,
// a dereference in an otherwise undecorated example is source text.
pub(super) fn block_lines(block: &str) -> impl Iterator<Item = &str> + Clone {
    let mut lines = block.lines();
    let first = lines.next().unwrap_or_default();
    let first = first.strip_prefix('*').unwrap_or(first);
    let decorated = lines.clone().all(|line| {
        let text = line.trim_start();
        text.is_empty() || text == "*" || text.starts_with("* ") || text.starts_with("*\t")
    });
    std::iter::once(first.strip_prefix(' ').unwrap_or(first)).chain(lines.map(move |line| {
        if decorated && let Some(text) = line.trim_start().strip_prefix('*') {
            text.strip_prefix(' ').unwrap_or(text)
        } else {
            line
        }
    }))
}

fn starts_with_any(text: &str, prefixes: &[&str]) -> bool {
    prefixes.iter().any(|prefix| {
        text.get(..prefix.len())
            .is_some_and(|start| start.eq_ignore_ascii_case(prefix))
    })
}

// A line that begins like this is about the file, not the declaration.
fn notice(line: &str) -> bool {
    let line = line.trim_start_matches([' ', '\t', '*']);
    starts_with_any(
        line,
        &[
            "copyright (c)",
            "copyright 1",
            "copyright 2",
            "licensed under",
            "this file is distributed under",
            "spdx-",
            "@license",
            "@generated",
            "do not edit",
        ],
    ) || {
        let line = line.to_ascii_lowercase();
        line.contains("generated") && line.contains("do not edit")
    }
}

fn typescript_directive(text: &str) -> bool {
    let Some((tag, mut attrs)) = text
        .trim()
        .strip_suffix("/>")
        .and_then(|s| s.split_once(char::is_whitespace))
    else {
        return false;
    };
    // Consume quoted values whole so a target inside a description doesn't count.
    let mut target = false;
    while !attrs.trim().is_empty() {
        let Some((key, value)) = attrs.split_once('=') else {
            return false;
        };
        let value = value.trim_start();
        let Some(quote @ ('\'' | '"')) = value.chars().next() else {
            return false;
        };
        let Some((_, rest)) = value[1..].split_once(quote) else {
            return false;
        };
        match (tag, key.trim()) {
            ("<reference", "types" | "path" | "lib" | "no-default-lib")
            | ("<amd-module", "name")
            | ("<amd-dependency", "path" | "name") => target = true,
            ("<reference", "preserve" | "resolution-mode") => {}
            _ => return false,
        }
        attrs = rest;
    }
    target
}

fn rust_doc<'a>(item: Node<'_>, source: &'a str) -> Option<&'a str> {
    let attr = item.named_child(0)?;
    if attr.has_error() || &source[attr.named_child(0)?.byte_range()] != "doc" {
        return None;
    }
    let value = attr.child_by_field_name("value")?;
    let literal = &source[value.byte_range()];
    match value.kind() {
        "string_literal" => literal.strip_prefix('"')?.strip_suffix('"'),
        "raw_string_literal" if literal.starts_with('r') => {
            Some(&source[value.named_child(0)?.byte_range()])
        }
        _ => None,
    }
}

// Match complete file pragmas, not documentation about an option.
fn js_pragma(text: &str) -> bool {
    let mut words = text.split_whitespace();
    matches!(
        (words.next(), words.next(), words.next()),
        (Some("@format" | "@noflow"), None, None)
            | (
                Some("@flow"),
                None | Some("strict" | "strict-local" | "weak"),
                None
            )
            | (Some("@jsxImportSource"), Some(_), None)
            | (Some("istanbul" | "c8"), Some("ignore"), Some("next"))
            if words.next().is_none()
    )
}

fn directive(grammar: Grammar, text: &str) -> bool {
    let trimmed = text.trim_start();
    match grammar {
        Grammar::Python => {
            let text = trimmed.trim_end();
            text.starts_with("type:")
                || starts_with_any(text, &["noqa"])
                || matches!(
                    text,
                    "fmt: off" | "fmt: on" | "ruff: noqa" | "mypy: ignore-errors"
                )
                || text
                    .strip_prefix("ruff: noqa:")
                    .or_else(|| text.strip_prefix("pylint: disable="))
                    .is_some_and(|rules| {
                        rules.split(',').all(|rule| {
                            let rule = rule.trim();
                            !rule.is_empty()
                                && rule.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
                        })
                    })
        }
        Grammar::Javascript | Grammar::Jsx | Grammar::Typescript | Grammar::Tsx => {
            trimmed.starts_with("eslint-")
                || trimmed.starts_with("@ts-")
                || trimmed.trim_end() == "prettier-ignore"
                || js_pragma(trimmed)
        }
        Grammar::C | Grammar::Cpp => trimmed.starts_with("clang-format"),
        Grammar::Go => {
            trimmed.starts_with("+build ")
                || text.starts_with("go:")
                || text == "nolint"
                || text.starts_with("nolint:")
                || text.starts_with("nolint ")
                || text
                    .strip_prefix("line ")
                    .and_then(|s| s.rsplit_once(':'))
                    .is_some_and(|(_, n)| n.parse::<u32>().is_ok_and(|n| n > 0))
        }
        _ => false,
    }
}

// Some grammars nest leading annotations inside a declaration, others
// put them beside it. Start at the first token after a nested prefix so
// the same backwards walk checks every gap and intervening comment.
fn annotation(node: Node<'_>) -> bool {
    matches!(
        node.kind(),
        "decorator"
            | "attribute_declaration"
            | "attribute_list"
            | "annotation"
            | "marker_annotation"
            | "attribute_group"
    )
}

fn declaration_start(root: Node<'_>) -> Option<Node<'_>> {
    let Some(mut node) = root.child(0) else {
        return Some(root);
    };
    if node.kind() == "modifiers" {
        node = node.child(0)?;
    }
    if !annotation(node) {
        return Some(root);
    }
    for _ in 0..64 {
        if !annotation(node) && !node.is_extra() {
            return Some(node);
        }
        node = match node.next_sibling() {
            Some(next) => next,
            None if node.parent()? != root => node.parent()?.next_sibling()?,
            None => return None,
        };
    }
    None
}

fn interrupted(prev: Node<'_>, part: Node<'_>) -> bool {
    prev.is_extra() || part.start_position().row > prev.end_position().row + 1
}

// Return the name and the start of its uninterrupted prefix. A pointer,
// reference or parenthesis can enclose a closer comment. Follow only the
// declarator edge so parameters and initializers cannot supply one.
fn c_declarator<'t>(mut part: Node<'t>, remaining: &mut usize) -> Option<(Node<'t>, Node<'t>)> {
    let mut site = part;
    loop {
        let next = match part.kind() {
            // These wrappers have no declarator field. Exhausting the
            // search here must not make the outer comment look adjacent.
            "reference_declarator" | "parenthesized_declarator" => part
                .named_children(&mut part.walk())
                .take(*remaining)
                .find(|child| !child.is_extra())?,
            _ => match part.child_by_field_name("declarator") {
                Some(next) => next,
                None => return Some((part, site)),
            },
        };
        *remaining = remaining.checked_sub(1)?;
        let prefix = c_prefix(part, next, part.start_byte(), remaining)?;
        if prefix != part {
            site = prefix;
        }
        part = next;
    }
}

// Look for the nearest break in the declaration between two positions.
// Return the parent when the whole prefix is contiguous. Syntax grouping
// (unsigned long, a qualified type, a parenthesized alias) is transparent.
// Parameter lists, template arguments, bodies and expressions are opaque.
fn c_prefix<'t>(
    parent: Node<'t>,
    mut part: Node<'t>,
    start: usize,
    remaining: &mut usize,
) -> Option<Node<'t>> {
    while part.start_byte() > start {
        let Some(prev) = part.prev_sibling() else {
            part = part.parent()?;
            continue;
        };
        *remaining = remaining.checked_sub(1)?;
        if interrupted(prev, part) {
            return Some(part);
        }
        part = prev;
        while part.end_byte() > start {
            part = match part.kind() {
                "sized_type_specifier"
                | "struct_specifier"
                | "union_specifier"
                | "class_specifier"
                | "enum_specifier"
                | "dependent_type"
                | "qualified_identifier"
                | "template_type"
                | "pointer_declarator"
                | "reference_declarator"
                | "parenthesized_declarator"
                | "function_declarator"
                | "attributed_declarator" => {
                    part.child(part.child_count().checked_sub(1)? as u32)?
                }
                // The array size is a sibling of the opening bracket.
                "array_declarator" => part
                    .children(&mut part.walk())
                    .take(*remaining)
                    .find(|n| n.kind() == "[")?,
                _ => break,
            };
            *remaining = remaining.checked_sub(1)?;
        }
    }
    Some(parent)
}

// C and C++ names on the first line share the statement's comment.
// A typedef also shares it across a wrapped list of aliases. Check the
// whole path to the name within a single bounded search.
fn c_comment_site<'t>(statement: Node<'t>, member: Node<'t>, typedef: bool) -> Option<Node<'t>> {
    let Some(first) = statement.child_by_field_name("declarator") else {
        return Some(statement);
    };
    let mut remaining = 64;
    let (name, site) = c_declarator(member, &mut remaining)?;
    if site != member {
        return Some(site);
    }
    let (first_name, first_site) = if first == member {
        (name, site)
    } else {
        c_declarator(first, &mut remaining)?
    };
    if !typedef && name.start_position().row != first_name.start_position().row {
        return Some(member);
    }
    // A comment within a middle alias describes only that alias. Any
    // interruption since the first name ends sharing of the leading note.
    if member != first
        && c_prefix(statement, member, first_name.end_byte(), &mut remaining)? != statement
    {
        return Some(member);
    }
    if first_site != first {
        return Some(first_site);
    }
    // Leave leading attributes and a recovered typedef's original keyword
    // to the outer walk.
    let start = declaration_start(statement)?.start_byte();
    c_prefix(statement, first, start, &mut remaining)
}

fn docstring(node: Node<'_>, source: &str) -> Option<Box<Documentation>> {
    let body = node.child_by_field_name("body")?;
    let first = body
        .named_children(&mut body.walk())
        .find(|n| !n.is_extra())?;
    if first.kind() != "expression_statement" || first.named_child_count() != 1 {
        return None;
    }
    let string = first.named_child(0)?;
    if string.kind() != "string" || string.has_error() {
        return None;
    }
    let start = string.named_child(0)?;
    let prefix = source[start.byte_range()].trim_end_matches(['\'', '"']);
    if !matches!(prefix, "" | "r" | "R" | "u" | "U") {
        return None;
    }
    let end = string.named_child(string.named_child_count().checked_sub(1)? as u32)?;
    let text = &source[start.end_byte()..end.start_byte()];
    let margin = text
        .lines()
        .skip(1)
        .filter(|s| !s.trim().is_empty())
        .map(|s| s.len() - s.trim_start_matches([' ', '\t']).len())
        .min()
        .unwrap_or(0);
    excerpt(text.lines().enumerate().map(|(i, s)| {
        if i == 0 {
            s.trim_start()
        } else {
            s.get(margin..).unwrap_or("")
        }
    }))
}

impl Site<'_, '_, '_> {
    pub(super) fn documentation(&self, i: usize, kind: Kind) -> Option<Box<Documentation>> {
        if matches!(kind, Kind::Parameter | Kind::Label | Kind::Lifetime) {
            return None;
        }
        let mut node = self.ancestors[i].node;
        let source = self.source;
        if self.grammar == Grammar::Python
            && matches!(node.kind(), "function_definition" | "class_definition")
            && let Some(text) = docstring(node, source)
        {
            return Some(text);
        }
        let doxygen = matches!(self.grammar, Grammar::C | Grammar::Cpp);
        if doxygen
            && matches!(
                node.kind(),
                "declaration" | "field_declaration" | "type_definition" | "function_definition"
            )
        {
            let member = self.ancestors.get(i + 1).map_or(self.node, |e| e.node);
            node = c_comment_site(node, member, kind == Kind::Type)?;
        }
        // Walk back from the individual variable. The first can reach the
        // statement's comment through its keyword. A comma stops the rest.
        let declarator = (node.kind() == "variable_declarator"
            && resolve::family(self.grammar) == Grammar::Typescript)
            .then_some(node);
        let mut export = None;
        for edge in self.ancestors[..i].iter().rev() {
            // Start inside the export. Comments, gaps and decorators can
            // occur on either side of the export and default keywords.
            if edge.node.kind() == "export_statement" {
                export = Some(edge.node);
                break;
            }
            if !matches!(
                edge.node.kind(),
                "decorated_definition"
                    | "lexical_declaration"
                    | "variable_declaration"
                    | "field_declaration"
                    | "type_declaration"
                    | "const_declaration"
                    | "var_declaration"
                    | "expression_statement"
                    | "ambient_declaration"
            ) {
                break;
            }
            // A grouped Go declaration owns the group comment. Each
            // spec inside the parentheses has its own leading siblings.
            if self.grammar == Grammar::Go
                && edge
                    .node
                    .children(&mut edge.node.walk())
                    .skip(1)
                    .take(64)
                    .find(|n| !n.is_extra())
                    .is_some_and(|n| n.kind() == "(")
            {
                break;
            }
            node = edge.node;
        }
        let root = export.unwrap_or(node);
        node = declaration_start(declarator.unwrap_or(node))?;
        // The C++ retry blanks the typedef keyword. Check adjacency in the
        // saved source and skip any comments inside that declaration.
        let mut typedef = self
            .typedefs
            .get(&root.start_byte())
            .copied()
            .filter(|&keyword| keyword <= node.start_byte());
        let mut lines: Vec<&str> = Vec::new();
        let mut explicit = false;
        // Keep the nearest ordinary Rust group as a fallback. Stop
        // extending it at a block or attribute, but keep looking for docs.
        let mut fallback_complete = false;
        // Each step back through a run of comments costs time in proportion
        // to the run. The cap covers the longest real doc comments seen; a
        // walk that reaches it would show the middle, so it shows nothing.
        let mut steps = 0..1024;
        loop {
            steps.next()?;
            if node != root
                && node.start_byte() >= root.start_byte()
                && node.prev_sibling().is_none()
            {
                node = node.parent()?;
                continue;
            }
            let in_export = export.is_some() && node.parent() == export;
            let in_declaration = declarator.is_some() && node != root;
            let prev = if in_export || in_declaration {
                node.prev_sibling()
            } else {
                node.prev_named_sibling()
            };
            // Python puts comments before the first statement beside
            // the block, just outside it.
            let Some(prev) = prev.or_else(|| {
                let block = node.parent()?;
                (self.grammar == Grammar::Python && node == root && block.kind() == "block")
                    .then(|| block.prev_named_sibling())
                    .flatten()
            }) else {
                break;
            };
            // Java groups annotations under modifiers, PHP groups attributes.
            let prev = if matches!(prev.kind(), "modifiers" | "attribute_list")
                && prev.child(0).is_some_and(annotation)
            {
                prev.child((prev.child_count() - 1) as u32)?
            } else {
                prev
            };
            // C++ nests the declaration inside the template. Check both
            // sides of a requires clause before leaving the template.
            let template_header =
                matches!(prev.kind(), "template_parameter_list" | "requires_clause")
                    && node
                        .parent()
                        .is_some_and(|p| p.kind() == "template_declaration");
            // With a newline before the first decorator, the JS grammars
            // can parse a bare export as a separate expression statement.
            let keyword = in_export && matches!(prev.kind(), "export" | "default")
                || in_declaration && matches!(prev.kind(), "const" | "let" | "var" | "declare")
                || prev.kind() == "expression_statement"
                    && node == root
                    && root.kind() == "class_declaration"
                    && root.child(0).is_some_and(|n| n.kind() == "decorator")
                    && &source[prev.byte_range()] == "export";
            if !template_header
                && !keyword
                && !annotation(prev)
                && !matches!(
                    prev.kind(),
                    "attribute_item"
                        | "comment"
                        | "line_comment"
                        | "block_comment"
                        | "documentation_comment"
                )
            {
                break;
            }
            if typedef.is_some_and(|start| prev.start_byte() >= start) {
                node = prev;
                continue;
            }
            let raw = source[prev.byte_range()].trim_end();
            // Some grammars include the newline in a line comment.
            let end = typedef.take().unwrap_or_else(|| node.start_byte());
            let gap = source.get(prev.start_byte() + raw.len()..end)?;
            if gap.matches('\n').count() > 1 || !gap.trim().is_empty() {
                break;
            }
            if template_header || keyword {
                if !lines.is_empty() {
                    break;
                }
                node = if prev.kind() == "template_parameter_list" {
                    prev.parent()?
                } else {
                    prev
                };
                continue;
            }
            node = prev;
            if annotation(node) {
                // Python includes a trailing comment in the decorator itself.
                if !lines.is_empty()
                    || node
                        .named_child_count()
                        .checked_sub(1)
                        .and_then(|i| node.named_child(i as u32))
                        .is_some_and(|last| last.kind() == "comment")
                {
                    break;
                }
                continue;
            }
            if node.kind() == "attribute_item" {
                // Only literal Rust doc attributes. Never evaluate macros.
                if let Some(value) = rust_doc(node, source) {
                    if !explicit {
                        lines.clear();
                    }
                    explicit = true;
                    lines.push(value);
                } else if !lines.is_empty() && !explicit {
                    fallback_complete = true;
                }
                continue;
            }
            let start = node.start_byte();
            if !source[start - node.start_position().column..start]
                .trim()
                .is_empty()
                || self.grammar == Grammar::Python
                    && node.start_position().column != root.start_position().column
                || self.grammar == Grammar::Rust
                    && (raw.starts_with("//!") || raw.starts_with("/*!"))
                || ["#!", "////"].iter().any(|s| raw.starts_with(s))
            {
                break;
            }
            // JavaScript tools keep a /*! comment in what they build, for a licence.
            if raw.starts_with("/*!") && resolve::family(self.grammar) == Grammar::Typescript {
                break;
            }
            if let Some(block) = raw.strip_prefix("/*").and_then(|s| s.strip_suffix("*/")) {
                let rust = self.grammar == Grammar::Rust;
                let marked = rust && block.starts_with('*') && !block.starts_with("**");
                let block = if doxygen {
                    block.strip_prefix('!').unwrap_or(block)
                } else {
                    block
                };
                // Directives can have irregular margins.
                let mut body = block
                    .lines()
                    .map(str::trim_start)
                    .map(|s| s.strip_prefix('*').unwrap_or(s).trim_start())
                    .filter(|s| !s.is_empty());
                if body.next().is_some_and(|s| directive(self.grammar, s)) {
                    continue;
                }
                if !rust && !lines.is_empty() {
                    break;
                }
                let content = block_lines(block).take_while(|line| !notice(line));
                if !rust {
                    return excerpt(content);
                }
                if marked && !explicit {
                    lines.clear();
                } else if !marked && (explicit || fallback_complete || !lines.is_empty()) {
                    continue;
                }
                fallback_complete = true;
                // The walk stores lines backwards. A block can contain
                // many more lines than could ever fit in the excerpt.
                let start = lines.len();
                let mut blank = true;
                for line in content {
                    let empty = line.trim().is_empty();
                    if !empty || !blank {
                        lines.push(line);
                    }
                    blank = empty;
                    if lines.len() - start > LIMIT {
                        break;
                    }
                }
                lines[start..].reverse();
                explicit = marked;
                continue;
            }
            let marked = raw.starts_with("///") || doxygen && raw.starts_with("//!");
            let text = if marked {
                &raw[3..]
            } else if let Some(text) = raw.strip_prefix("//").or_else(|| raw.strip_prefix('#')) {
                text
            } else {
                break;
            };
            if directive(self.grammar, text)
                || marked
                    && matches!(self.grammar, Grammar::Typescript | Grammar::Tsx)
                    && typescript_directive(text)
            {
                continue;
            }
            if notice(text) {
                // Rust can have its explicit docs above.
                if self.grammar == Grammar::Rust {
                    continue;
                }
                break;
            }
            if self.grammar == Grammar::Rust {
                // Ordinary comments are a fallback until an explicit
                // Rust doc appears, even across an attribute.
                if marked && !explicit {
                    lines.clear();
                } else if !marked && (explicit || fallback_complete) {
                    continue;
                }
            } else if explicit && !marked {
                break;
            }
            explicit = marked;
            lines.push(text.strip_prefix(' ').unwrap_or(text));
        }
        excerpt(lines.iter().rev().copied())
    }
}
