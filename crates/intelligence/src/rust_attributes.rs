//! A spaced inner attribute and the items after it can disappear into a
//! single, error-free shebang token. Handle it on every Rust parse, including
//! the retries for escaped paths and closures.
use tree_sitter::{InputEdit, Point, Tree};

const UNICODE_SPACE: [char; 5] = ['\u{85}', '\u{200e}', '\u{200f}', '\u{2028}', '\u{2029}'];

pub(super) fn recover(source: &str, tree: &Tree) -> Option<(Vec<u8>, Option<InputEdit>)> {
    if !source.contains("#!") {
        return None;
    }
    let root = tree.root_node();
    let header = root
        .named_children(&mut root.walk())
        .find(|n| !n.is_extra())?;
    let shebang = header.kind() == "shebang";
    if !shebang && !root.has_error() {
        return None;
    }
    // A second attribute can follow another one on the swallowed line,
    // or a real shebang. The grammar only accepts ASCII whitespace here.
    let unicode = source.contains(UNICODE_SPACE);
    let mut input = None;
    let mut edit = None;
    let mut rest = &source[header.start_byte()..];
    while let Some((_, tail)) = rest.split_once("#!") {
        rest = tail;
        let hash = source.len() - tail.len() - 2;
        let split = shebang && hash == header.start_byte();
        if !split && !unicode {
            break;
        }
        let token = root.descendant_for_byte_range(hash, hash + 1)?;
        if !matches!(token.kind(), "#" | "shebang") || before_bracket(&mut rest).is_none() {
            continue;
        }
        let gap = &source[hash + 2..source.len() - rest.len()];
        for (i, c) in gap.match_indices(UNICODE_SPACE) {
            let bytes = input.get_or_insert_with(|| source.as_bytes().to_vec());
            let at = hash + 2 + i;
            bytes[at..at + c.len()].fill(b' ');
        }
        if split {
            // Split # and ! for the parser, then remove that byte from the
            // tree's coordinates. Comments, newlines and tokens stay put.
            let start = header.start_position();
            let point = Point::new(start.row, start.column + 1);
            edit = Some(InputEdit {
                start_byte: hash + 1,
                old_end_byte: hash + 2,
                new_end_byte: hash + 1,
                start_position: point,
                old_end_position: Point::new(point.row, point.column + 1),
                new_end_position: point,
            });
        }
    }
    if let Some(edit) = &edit {
        input
            .get_or_insert_with(|| source.as_bytes().to_vec())
            .insert(edit.start_byte, b' ');
    }
    Some((input?, edit))
}

// Rust looks past Pattern_White_Space and ordinary comments for the opening
// bracket. Documentation comments are tokens and end that lookahead.
fn before_bracket(rest: &mut &str) -> Option<()> {
    loop {
        *rest = rest
            .trim_start_matches(|c| matches!(c, ' ' | '\t'..='\r') || UNICODE_SPACE.contains(&c));
        if rest.starts_with('[') {
            return Some(());
        }
        if let Some(line) = rest.strip_prefix("//") {
            if line.starts_with('!') || line.starts_with('/') && !line.starts_with("//") {
                return None;
            }
            *rest = line.split_once('\n')?.1;
            continue;
        }
        *rest = rest.strip_prefix("/*")?;
        if rest.starts_with('!')
            || rest.starts_with('*') && !rest.starts_with("**") && !rest.starts_with("*/")
        {
            return None;
        }
        let mut depth = 1;
        while depth > 0 {
            *rest = &rest[rest.find(['/', '*'])?..];
            if let Some(tail) = rest.strip_prefix("/*") {
                depth += 1;
                *rest = tail;
            } else if let Some(tail) = rest.strip_prefix("*/") {
                depth -= 1;
                *rest = tail;
            } else {
                *rest = &rest[1..];
            }
        }
    }
}
