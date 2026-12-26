//! CSS custom properties, read without a grammar: the same declarations and
//! uses occur in stylesheets of every dialect and in components that hold one.
use super::*;

fn name_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_') || b >= 0x80
}

/// The comment that ends right above the line of `name`, alone on its lines.
fn comment_above(
    source: &str,
    comment: std::ops::Range<usize>,
    name: usize,
) -> Option<Box<Documentation>> {
    let gap = &source[comment.end..name];
    if !gap.trim().is_empty() || gap.matches('\n').count() != 1 {
        return None;
    }
    let line = source[..comment.start].rsplit('\n').next()?;
    let text = &source[comment.start + 2..comment.end - 2];
    if !line.trim().is_empty() || text.trim_start().starts_with("stylelint-") {
        return None;
    }
    documentation::excerpt(documentation::block_lines(text))
}

/// Reads each byte a fixed number of times, whatever the file holds: names
/// and comments are taken whole, and a decision looks back a few bytes only.
pub(super) fn symbols(source: &str, deadline: Instant) -> Result<Symbols, Limit> {
    let bytes = source.as_bytes();
    let mut out = Symbols::empty(Grammar::Css);
    let mut pool = HashMap::new();
    let mut comment: Option<std::ops::Range<usize>> = None;
    // The end of the last text that is neither white space nor a comment, and
    // whether only white space came before on this line.
    let (mut last, mut first_on_line) = (0, true);
    // Whether the last `(` can open a Sass map. One after a word opens a call
    // or a condition, as in `style(` and `@supports not (`, but for the words
    // that take a value.
    let mut map = false;
    let (mut line, mut line_start, mut column, mut counted) = (1, 0, 1, 0);
    // What is open: `{` for a rule, `#` for an interpolation, and a quote for a
    // string inside one, where braces are text. Then the end of the last
    // `}` that closed no rule.
    let (mut open, mut interpolated) = (Vec::new(), 0);
    // Declarations on one line share their signature.
    let mut signed: Option<(u32, Name)> = None;
    let mut i = 0;
    for step in 0.. {
        if step % 512 == 0 && Instant::now() >= deadline {
            return Err(Limit::Timeout);
        }
        let Some(&byte) = bytes.get(i) else { break };
        if byte.is_ascii_whitespace() {
            first_on_line |= byte == b'\n';
            // No string goes on past its line, so a lone quote ends there.
            if byte == b'\n' && matches!(open.last(), Some(b'"' | b'\'' | b'`')) {
                open.pop();
            }
            i += 1;
            continue;
        }
        let quote = open.last().copied().filter(|&b| !b"{#".contains(&b));
        if quote.is_some() && byte == b'\\' {
            i = (i + 2).min(bytes.len());
            last = i;
            continue;
        }
        let rest = &bytes[i..];
        let before = i.checked_sub(1).map_or(b' ', |i| bytes[i]);
        // Not one that a script only spells, as in `"<!--"` or `/<!--/`.
        if rest.starts_with(b"<!--") && !b"\"'`/".contains(&before) {
            i = source[i..].find("-->").map_or(bytes.len(), |n| i + n + 3);
            continue;
        }
        // Not the `/*` of a path or a MIME type, as in `accept="image/*"`.
        if rest.starts_with(b"/*")
            && (comment.as_ref().is_some_and(|c| c.end == i)
                || !before.is_ascii_alphanumeric() && !b"\"'`*./".contains(&before))
        {
            let end = source[i + 2..]
                .find("*/")
                .map_or(bytes.len(), |n| i + n + 4);
            comment = Some(i..end);
            first_on_line = false;
            i = end;
            continue;
        }
        if rest.starts_with(b"//") && before.is_ascii_whitespace() {
            i += rest.iter().position(|&b| b == b'\n').unwrap_or(rest.len());
            continue;
        }
        // Take a word whole, so that no part of it is read again.
        let word = rest.iter().position(|&b| !name_byte(b));
        let name = i..i + word.unwrap_or(rest.len()).max(1);
        let head = &bytes[..last];
        let starts_line = std::mem::replace(&mut first_on_line, false);
        (i, last) = (name.end, name.end);
        match byte {
            // `#{…}` in Sass, `@{…}` in Less, `${…}` in a script.
            b'{' if matches!(before, b'#' | b'@' | b'$') => open.push(b'#'),
            b'{' if quote.is_none() => open.push(b'{'),
            b'}' if quote.is_some() || open.pop() != Some(b'{') => interpolated = last,
            b'"' | b'\'' | b'`' if quote == Some(byte) => _ = open.pop(),
            b'"' | b'\'' | b'`' if open.last() == Some(&b'#') => open.push(byte),
            b'(' => {
                map = !head.last().is_some_and(|&b| name_byte(b))
                    || head.ends_with(b"@return")
                    || head.ends_with(b" in")
            }
            _ => {}
        }
        // A longer name is not followed, as in every language.
        if !rest.starts_with(b"--") || name.len() > 512 {
            continue;
        }
        let next = bytes[i..].iter().find(|b| !b.is_ascii_whitespace());
        // The `}` of an interpolation closes no rule: the name goes on from
        // what it writes.
        let rule = match head.last() {
            Some(b'}') => head.len() != interpolated,
            before => matches!(before, Some(b'{' | b';')),
        };
        // A key on a line of its own in a Sass map, which a mixin writes out.
        let key = starts_line && (map && head.ends_with(b"(") || head.ends_with(b","));
        let definition = head.ends_with(b"@property")
            || next == Some(&b':')
                && (rule || head.ends_with(b"style=\"") || head.ends_with(b"style='") || key);
        // A name that goes on with an interpolation is not known.
        let used = matches!(next, Some(b',' | b')'))
            && (head.strip_suffix(b"var(")).is_some_and(|h| {
                h.len() != interpolated && !h.last().is_some_and(|&b| name_byte(b))
            });
        if !definition && !used {
            continue;
        }
        // A file without a custom property is complete however long its lines are.
        if out.names.is_empty() {
            Grammar::check_size(source)?;
        }
        for (at, c) in source[counted..name.start].char_indices() {
            column += 1;
            if c == '\n' {
                (line, column, line_start) = (line + 1, 1, counted + at + 1);
            }
        }
        counted = name.start;
        let text = &source[name.clone()];
        let width = text.chars().count() as u32;
        let key = intern(&mut pool, text);
        if definition {
            if signed.as_ref().is_none_or(|(at, _)| *at != line) {
                signed = Some((line, signature(source, line_start, &mut pool)));
            }
            let defs = out.definitions.entry(key.clone()).or_default();
            defs.push(Definition {
                pos: out.names.len() as u32,
                kind: Kind::Variable,
                scope: 0..bytes.len() as u32,
                signature: signed.as_ref().unwrap().1.clone(),
                documentation: comment
                    .take()
                    .and_then(|c| comment_above(source, c, name.start)),
                exported: true,
                ..Default::default()
            });
        }
        out.names.push(Occurrence {
            name: key,
            span: Span {
                line,
                columns: [column, column + width - 1],
            },
            byte: name.start as u32,
            python_class: 0,
            body_start: 0,
            role: Role::Read,
            receiver: None,
            kind: if definition {
                OccurrenceKind::Definition
            } else {
                OccurrenceKind::Reference
            },
            qualified: false,
        });
        if out.names.len() > 100_000 {
            return Err(Limit::Captures);
        }
    }
    Ok(out)
}
