//! CSS custom properties, read without a grammar: the same declarations and
//! uses occur in stylesheets of every dialect and in components that hold one.
use super::*;

fn name_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_') || b >= 0x80
}

/// From `at`, past white space.
fn skip(source: &str, at: usize) -> usize {
    source.len() - source[at..].trim_ascii_start().len()
}

/// The custom property named at `at`, unless the name is too long to follow.
fn property(source: &str, at: usize) -> Option<std::ops::Range<usize>> {
    let bytes = &source.as_bytes()[at..];
    let end = bytes.iter().position(|&b| !name_byte(b));
    let len = end.unwrap_or(bytes.len());
    (bytes.starts_with(b"--") && (3..=512).contains(&len)).then(|| at..at + len)
}

/// The comment that ends right above the line of `name`, alone on its lines.
fn comment_above(
    source: &str,
    comment: std::ops::Range<usize>,
    name: usize,
) -> Option<Box<Documentation>> {
    let line = source[..comment.start].rsplit('\n').next()?;
    let gap = &source[comment.end..name];
    let text = &source[comment.start + 2..comment.end - 2];
    let lint = text.trim_start().starts_with("stylelint-");
    (line.trim().is_empty() && gap.trim().is_empty() && gap.matches('\n').count() == 1 && !lint)
        .then(|| documentation::excerpt(documentation::block_lines(text)))?
}

pub(super) fn symbols(source: &str) -> Result<Symbols, Limit> {
    let bytes = source.as_bytes();
    let last_close = source.rfind("*/").unwrap_or(0);
    let mut out = Symbols::empty(Grammar::Css);
    let mut pool = HashMap::new();
    let mut comment = None;
    // The last byte that is neither white space nor in a comment.
    let mut previous = 0;
    let (mut line, mut column, mut counted) = (1, 1, 0);
    let mut i = 0;
    while i < bytes.len() {
        let rest = &bytes[i..];
        let before = i.checked_sub(1).map_or(b' ', |i| bytes[i]);
        // Not the `/*` of a path or a MIME type, as in `accept="image/*"`.
        if rest.starts_with(b"/*")
            && i + 2 <= last_close
            && !before.is_ascii_alphanumeric()
            && !b"\"'`*./".contains(&before)
        {
            let end = source[i + 2..]
                .find("*/")
                .map_or(bytes.len(), |n| i + n + 4);
            comment = Some(i..end);
            i = end;
            continue;
        }
        if rest.starts_with(b"//") && before.is_ascii_whitespace() {
            i += rest.iter().position(|&b| b == b'\n').unwrap_or(rest.len());
            continue;
        }
        let declared = if rest.starts_with(b"--") {
            let attribute = || {
                let quoted = source[..i].trim_ascii_end();
                quoted.ends_with("style=\"") || quoted.ends_with("style='")
            };
            // A key on a line of its own in a Sass map, which a mixin writes out.
            let key = || {
                let line = source[..i].rsplit('\n').next();
                matches!(previous, b'(' | b',') && line.is_some_and(|l| l.trim().is_empty())
            };
            property(source, i)
                .filter(|_| matches!(previous, b'{' | b';' | b'}') || attribute() || key())
                .filter(|name| bytes.get(skip(source, name.end)) == Some(&b':'))
        } else if rest.starts_with(b"@property") {
            property(source, skip(source, i + 9))
        } else {
            None
        };
        // A name that goes on with an interpolation is not known.
        let used = (rest.starts_with(b"var(") && !name_byte(before))
            .then(|| property(source, skip(source, i + 4)))
            .flatten()
            .filter(|name| matches!(bytes.get(skip(source, name.end)), Some(b',' | b')')));
        let definition = declared.is_some();
        let Some(name) = declared.or(used) else {
            if !bytes[i].is_ascii_whitespace() {
                previous = bytes[i];
            }
            i += 1;
            continue;
        };
        // A file without a custom property is complete however long its lines are.
        if out.names.is_empty() {
            Grammar::check_size(source)?;
        }
        for c in source[counted..name.start].chars() {
            column += 1;
            if c == '\n' {
                (line, column) = (line + 1, 1);
            }
        }
        counted = name.start;
        let text = &source[name.clone()];
        let width = text.chars().count() as u32;
        let key = intern(&mut pool, text);
        if definition {
            let defs = out.definitions.entry(key.clone()).or_default();
            defs.push(Definition {
                pos: out.names.len() as u32,
                kind: Kind::Variable,
                scope: 0..bytes.len() as u32,
                signature: signature(source, name.start, &mut pool),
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
        previous = b'-';
        i = name.end;
    }
    if out.names.len() > 100_000 {
        return Err(Limit::Captures);
    }
    Ok(out)
}
