//! `.ftl` files are FreeMarker templates or Fluent messages, and only the text
//! says which. Fluent has a grammar. FreeMarker is coloured by this lexer,
//! because the only grammar loses 5 to 26% of real templates to parse errors.
use super::sql::{COMMENT, CONSTANT, FUNCTION, KEYWORD, NAMES, NUMBER, OPERATOR, STRING};
use super::{Grammar, Limit, Styles, progress};
use std::time::Instant;

/// Fluent when the first line that is neither blank nor a comment starts a
/// message (`name =`) or term (`-name =`) and no line has FreeMarker syntax,
/// so a template for a properties file is still a template.
pub(super) fn is_fluent(source: &str) -> bool {
    let comment = |line: &&str| {
        let text = line.trim_start_matches('#');
        text.len() < line.len() && (text.is_empty() || text.starts_with(' '))
    };
    let message = source
        .trim_start_matches('\u{feff}')
        .lines()
        .map(str::trim_end)
        .find(|line| !line.is_empty() && !comment(line))
        .is_none_or(|line| {
            line.split_once('=').is_some_and(|(name, _)| {
                let name = name.trim_end_matches(' ');
                let name = name.strip_prefix('-').unwrap_or(name);
                name.starts_with(|c: char| c.is_ascii_alphabetic())
                    && name
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
            })
        });
    // `${ $price }` is a dollar sign before a Fluent variable.
    let interpolation = || {
        source.split("${").skip(1).any(|rest| {
            rest.split_once('}')
                .is_some_and(|(inside, _)| !inside.contains('$'))
        })
    };
    let s = source.as_bytes();
    message
        && !interpolation()
        && !(0..s.len()).any(|i| tag(s, i, b'<').or_else(|| tag(s, i, b'[')).is_some())
}

/// The offset after `<#`, `</#`, `<@` or `</@` when a tag or comment starts at
/// `i`. `open` is `[` in the square bracket syntax.
fn tag(s: &[u8], i: usize, open: u8) -> Option<usize> {
    if s[i] != open {
        return None;
    }
    let sign = i + 1 + usize::from(s.get(i + 1) == Some(&b'/'));
    let next = s.get(sign + 1)?;
    let starts = match s[sign] {
        b'#' => next.is_ascii_alphabetic() || s[i + 2..].starts_with(b"--"),
        // `</@>` closes any macro call.
        b'@' => next.is_ascii_alphabetic() || *next == b'_' || (sign > i + 1 && *next == b'>'),
        _ => false,
    };
    starts.then_some(sign + 1)
}

fn interpolation(s: &[u8], i: usize) -> bool {
    matches!(s[i], b'$' | b'#') && s.get(i + 1) == Some(&b'{')
}

fn word_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'_' | b'$' | b'@') || b >= 0x80
}

/// The offset of `text` at or after `from`.
fn find(s: &[u8], from: usize, text: &[u8]) -> Option<usize> {
    s[from..]
        .windows(text.len())
        .position(|w| w == text)
        .map(|p| from + p)
}

pub(super) fn highlight(source: &str, deadline: Instant) -> Result<Styles, Limit> {
    Grammar::check_size(source)?;
    let s = source.as_bytes();
    let n = s.len();
    let mut classes = vec![0; n];
    // The first directive sets the syntax for the whole template, as in
    // FreeMarker, so `[#…]` in one that uses `<#…>` is text.
    let square = (0..n)
        .find(|&i| {
            let after = tag(s, i, b'<').or_else(|| tag(s, i, b'['));
            after.is_some_and(|after| s[after - 1] == b'#')
        })
        .is_some_and(|i| s[i] == b'[');
    let (open, close) = if square { (b'[', b']') } else { (b'<', b'>') };
    let mut i = 0;
    while i < n {
        let after = tag(s, i, open);
        if after.is_none() && !interpolation(s, i) {
            i += 1;
            continue;
        }
        if progress(deadline).is_break() {
            return Err(Limit::Timeout);
        }
        // Text that never closes stays plain.
        let Some(after) = after else {
            match expression(s, &mut classes, i + 2, open, b'}', false) {
                Ok(end) => {
                    classes[i..i + 2].fill(KEYWORD);
                    classes[end - 1] = KEYWORD;
                    i = end;
                }
                Err(end) => {
                    classes[i..end].fill(0);
                    i += 2;
                }
            }
            continue;
        };
        if s[after..].starts_with(b"--") {
            let end = find(s, after + 2, &[b'-', b'-', close]).map(|p| p + 3);
            if let Some(end) = end {
                classes[i..end].fill(COMMENT);
            }
            i = end.unwrap_or(after);
            continue;
        }
        let name = s[after..]
            .iter()
            .position(|&b| !word_byte(b) && !matches!(b, b'.' | b'-'))
            .map_or(n, |p| after + p);
        let directive = s[after - 1] == b'#';
        let declares = directive && matches!(&source[after..name], "macro" | "function");
        let end = match expression(s, &mut classes, name, open, close, declares) {
            Ok(end) => end,
            Err(end) => {
                classes[i..end].fill(0);
                i = after;
                continue;
            }
        };
        let class = if directive { KEYWORD } else { FUNCTION };
        classes[i..name].fill(class);
        classes[end - 1] = class;
        i = end;
        // The text in `<#noparse>` is not read as FreeMarker.
        if s[after - 2] == open && directive && &source[after..name] == "noparse" {
            i = find(s, i, &[open, b'/', b'#', b'n', b'o', b'p']).unwrap_or(n);
        }
    }
    Ok(Styles::new(NAMES, classes, source))
}

/// Colour an expression up to the `close` that ends it. Ok is the offset after
/// that, and Err how far it was read when it does not close before the file
/// ends or another tag starts.
fn expression(
    s: &[u8],
    classes: &mut [u8],
    from: usize,
    open: u8,
    close: u8,
    mut declares: bool,
) -> Result<usize, usize> {
    let n = s.len();
    let (mut i, mut depth) = (from, 0);
    while i < n {
        let b = s[i];
        // Inside brackets `>` compares.
        if b == close && depth == 0 {
            return Ok(i + 1);
        }
        let comment = tag(s, i, open).map(|after| s[after..].starts_with(b"--"));
        if comment == Some(false) || interpolation(s, i) {
            return Err(i);
        }
        let run = |f: fn(u8) -> bool| s[i..].iter().position(|&b| !f(b)).map_or(n, |p| i + p);
        let (end, class) = if comment.is_some() {
            let end = find(s, i, if open == b'[' { b"--]" } else { b"-->" });
            (end.ok_or(i)? + 3, COMMENT)
        } else if matches!(b, b'"' | b'\'') {
            let raw = i > from && s[i - 1] == b'r' && !(i > from + 1 && word_byte(s[i - 2]));
            let mut j = i + 1;
            while j < n && s[j] != b {
                j += if s[j] == b'\\' && !raw { 2 } else { 1 };
            }
            if j >= n {
                return Err(i);
            }
            (j + 1, STRING)
        } else if b.is_ascii_digit() {
            // `1..3` is a range.
            let mut j = run(|b| b.is_ascii_digit());
            if s.get(j) == Some(&b'.') && s.get(j + 1).is_some_and(u8::is_ascii_digit) {
                j += 1;
                while j < n && s[j].is_ascii_digit() {
                    j += 1;
                }
            }
            (j, NUMBER)
        } else if word_byte(b) {
            let end = run(word_byte);
            let before = &s[from..i];
            let class = if std::mem::take(&mut declares)
                || (before.ends_with(b"?") && !before.ends_with(b"??"))
                || s.get(end) == Some(&b'(')
            {
                FUNCTION
            } else if before.ends_with(b".") && !before.ends_with(b"..") {
                0
            } else {
                match &s[i..end] {
                    b"as" | b"in" | b"using" | b"gt" | b"gte" | b"lt" | b"lte" => KEYWORD,
                    b"true" | b"false" => CONSTANT,
                    _ => 0,
                }
            };
            (end, class)
        } else {
            match b {
                b'(' | b'[' | b'{' => depth += 1,
                b')' | b']' | b'}' if depth == 0 => return Err(i),
                b')' | b']' | b'}' => depth -= 1,
                _ => {}
            }
            let operator = b"+-*/%=<>!&|?".contains(&b);
            (i + 1, if operator { OPERATOR } else { 0 })
        };
        classes[i..end].fill(class);
        i = end;
    }
    Err(n)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn the_text_says_which_format() {
        for source in [
            "-brand = Firefox\nprice = ${ $amount }\n",
            "\u{feff}\r\n# Licence\r\n\r\n### Group\r\nab_c-1= x\r\n",
            "# Only a comment\n",
        ] {
            assert!(is_fluent(source), "{source}");
        }
        for source in [
            "<#-- Licence -->\nname = x\n",
            "# Settings\nname = ${host}\n",
            "name = x\n[#if a]y = 1[/#if]\n",
            "#define A 1\n",
            "##\n    # Settings\n",
            "Dear customer,\n",
        ] {
            assert!(!is_fluent(source), "{source}");
        }
    }

    /// The coloured text of one source, in order.
    fn coloured(source: &str) -> Vec<(&str, &str)> {
        let styles = highlight(source, Instant::now() + Duration::from_secs(3)).unwrap();
        assert!(source.is_ascii() && !source.contains('\n'));
        let tokens = styles.tokens(1, source).into_iter();
        tokens.map(|(a, b, c)| (&source[a - 1..b], c)).collect()
    }

    #[test]
    fn tags_end_where_freemarker_ends_them() {
        // `>` ends the tag except in brackets and strings.
        assert_eq!(
            coloured("<p><#if (a > 1) && b != \">\">x > 1</#if>"),
            [
                ("<#if", "keyword"),
                (">", "operator"),
                ("1", "number"),
                ("&&", "operator"),
                ("!=", "operator"),
                ("\">\"", "string"),
                (">", "keyword"),
                ("</#if>", "keyword"),
            ]
        );
        assert_eq!(
            coloured("[#if a[0] > 1]<#b>[/#if][@m.x /]"),
            [
                ("[#if", "keyword"),
                ("0", "number"),
                (">", "operator"),
                ("1", "number"),
                ("]", "keyword"),
                ("[/#if]", "keyword"),
                ("[@m.x", "function"),
                ("/", "operator"),
                ("]", "function"),
            ]
        );
    }

    #[test]
    fn text_is_plain() {
        // Verbatim, left open, or the other bracket syntax.
        assert_eq!(
            coloured("<#noparse>${a}<#if></#noparse>"),
            [("<#noparse>", "keyword"), ("</#noparse>", "keyword")]
        );
        assert_eq!(
            coloured("<#if 'a <b ${1 <#-- c <#t>[@id] [#if]"),
            [("<#t>", "keyword")]
        );
    }
}
