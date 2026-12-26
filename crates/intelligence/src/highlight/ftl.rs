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
    let message = source
        .trim_start_matches('\u{feff}')
        .lines()
        .map(str::trim_end)
        .find(|line| !line.is_empty() && !line.starts_with('#'))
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
    // Fluent has `{ $price }`, also after a dollar sign, and by mistake
    // `${price}`. A file with only the last is a template.
    let variable = || {
        let mut braces = source.split('{').skip(1);
        braces.any(|rest| rest.trim_start_matches(' ').starts_with('$'))
    };
    let s = source.as_bytes();
    message
        && (!source.contains("${") || variable())
        && !(0..s.len()).any(|i| tag(s, i, b'<').or_else(|| tag(s, i, b'[')).is_some())
}

/// The grammar cuts a reference such as `{ Command }` after its capitals, which
/// it takes for a function. This gives them a small first letter, which keeps
/// the offsets. None when there is no such reference.
pub(super) fn references(source: &str) -> Option<String> {
    let space = [' ', '\r', '\n'];
    let capitals = source.match_indices('{').filter_map(|(brace, _)| {
        let rest = source[brace + 1..].trim_start_matches(space);
        let name = |c: char| c.is_ascii_alphanumeric() || matches!(c, '_' | '-');
        let function = || {
            let after = rest.trim_start_matches(name);
            after.trim_start_matches(space).starts_with('(')
        };
        (rest.starts_with(|c: char| c.is_ascii_uppercase()) && !function())
            .then_some(source.len() - rest.len())
    });
    let mut s = String::new();
    for at in capitals {
        s.push_str(&source[s.len()..at]);
        s.push(source.as_bytes()[at].to_ascii_lowercase().into());
    }
    if s.is_empty() {
        return None;
    }
    s.push_str(&source[s.len()..]);
    Some(s)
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
    b.is_ascii_alphanumeric() || matches!(b, b'_' | b'@') || b >= 0x80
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
    // FreeMarker, so `[#…]` in one that uses `<#…>` is text. In an
    // interpolation it is part of a string.
    let mut inside = false;
    let square = (0..n)
        .find(|&i| {
            inside = interpolation(s, i) || inside && s[i] != b'}';
            let after = tag(s, i, b'<').or_else(|| tag(s, i, b'['));
            !inside && after.is_some_and(|after| s[after - 1] == b'#')
        })
        .is_some_and(|i| s[i] == b'[');
    let (open, close) = if square { (b'[', b']') } else { (b'<', b'>') };
    let mut unclosed = [n; 3];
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
            match expression(s, &mut classes, i + 2, open, b'}', false, &mut unclosed) {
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
            let end = comment_end(s, after + 2, close, &mut unclosed);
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
        let end = match expression(s, &mut classes, name, open, close, declares, &mut unclosed) {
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
        // The text in these two is not read as FreeMarker.
        let name = &source[after..name];
        let verbatim = matches!(name, "noparse" | "noParse" | "comment");
        if s[after - 2] == open && directive && verbatim {
            let start = [&[open], &b"/#"[..], name.as_bytes()].concat();
            i = find(s, i, &start).unwrap_or(n);
            if name == "comment" {
                classes[end..i].fill(COMMENT);
            }
        }
    }
    Ok(Styles::new(NAMES, classes, source))
}

/// The offset after a comment. `unclosed` holds the offset from which none ends
/// any more, so that the rest of the file is not searched for each. Before it one
/// can end: after a tag that fails, the lexer goes back to the tag's start.
fn comment_end(s: &[u8], from: usize, close: u8, unclosed: &mut [usize; 3]) -> Option<usize> {
    let end = (from < unclosed[0]).then(|| find(s, from, &[b'-', b'-', close]))?;
    if end.is_none() {
        unclosed[0] = from;
    }
    end.map(|end| end + 3)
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
    unclosed: &mut [usize; 3],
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
            let close = if open == b'[' { b']' } else { b'>' };
            (comment_end(s, i, close, unclosed).ok_or(i)?, COMMENT)
        } else if matches!(b, b'"' | b'\'') {
            let raw = i > from && s[i - 1] == b'r' && !(i > from + 1 && word_byte(s[i - 2]));
            // As with comments, a quote that never ends is searched for once.
            let never = &mut unclosed[if b == b'"' { 1 } else { 2 }];
            let mut j = if i >= *never && !raw { n } else { i + 1 };
            while j < n && s[j] != b {
                j += if s[j] == b'\\' && !raw { 2 } else { 1 };
            }
            if j >= n {
                *never = i.min(*never);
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
                || before.ends_with(b"?")
                || s.get(end) == Some(&b'(')
            {
                FUNCTION
            } else if before.ends_with(b".") {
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
            // By mistake, beside a right one.
            "a = ${b} c\nd = { $e }\n",
            "#Suit\na = b\n",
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
            "#define A ${b}\n",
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
            coloured("<#if 'a <b ${1 <#-- c <#if 1 <#t>[@id] [#if]"),
            [("<#t>", "keyword")]
        );
        assert_eq!(
            coloured("<#if 1 <#t> <#-- c --> x>"),
            [("<#t>", "keyword"), ("<#-- c -->", "comment")]
        );
    }

    #[test]
    fn a_string_does_not_choose_the_syntax() {
        assert_eq!(
            coloured("${\"[#id]\"}<#t>"),
            [
                ("${", "keyword"),
                ("\"[#id]\"", "string"),
                ("}<#t>", "keyword"),
            ]
        );
    }

    #[test]
    fn verbatim_text_and_comments() {
        assert_eq!(
            coloured("<#noParse>${a}</#noParse><#comment>b</#comment>"),
            [
                ("<#noParse>", "keyword"),
                ("</#noParse><#comment>", "keyword"),
                ("b", "comment"),
                ("</#comment>", "keyword"),
            ]
        );
    }

    /// A part read wrongly here colours the text after it.
    #[test]
    fn strings_numbers_and_names() {
        assert_eq!(
            coloured(r#"<@_a.b-c d=r"\" e='\'' />#{1.5}</@>${1..f()}<#macro g h>"#),
            [
                ("<@_a.b-c", "function"),
                ("=", "operator"),
                (r#""\""#, "string"),
                ("=", "operator"),
                (r"'\''", "string"),
                ("/", "operator"),
                (">", "function"),
                ("#{", "keyword"),
                ("1.5", "number"),
                ("}", "keyword"),
                ("</@>", "function"),
                ("${", "keyword"),
                ("1", "number"),
                ("f", "function"),
                ("}<#macro", "keyword"),
                ("g", "function"),
                (">", "keyword"),
            ]
        );
    }

    /// The tags between a broken one and the last quote are whole.
    #[test]
    fn a_missing_quote_leaves_later_tags_alone() {
        assert_eq!(
            coloured("<#if \"x> <#if \"y\"> ${\"z\"}"),
            [
                ("<#if", "keyword"),
                ("\"y\"", "string"),
                (">", "keyword"),
                ("${", "keyword"),
                ("\"z\"", "string"),
                ("}", "keyword"),
            ]
        );
    }

    #[test]
    fn a_comment_in_a_broken_tag_is_whole() {
        assert_eq!(
            coloured("<#if a <#-- b --> c <#-- d"),
            [("<#-- b -->", "comment")]
        );
    }

    #[test]
    fn text_left_open_is_read_once() {
        for text in ["<#-- a\n", "<#a <#-- b\n", "${\\\"\n", "${ a\n"] {
            let source = text.repeat(200_000 / text.len());
            highlight(&source, Instant::now() + Duration::from_secs(3)).unwrap();
        }
        let limit = |source: &str| highlight(source, Instant::now()).err();
        assert_eq!(limit("${a}"), Some(Limit::Timeout));
        assert_eq!(limit(&"a".repeat(17 << 10)), Some(Limit::Size));
    }

    #[test]
    fn a_fluent_reference_can_start_with_a_capital() {
        let source = "a = { Bb-Cc } { NUMBER($d) }\nnext = e\n";
        let deadline = Instant::now() + Duration::from_secs(3);
        let styles = Grammar::Fluent.highlight(source, deadline).unwrap();
        let line = source.lines().next().unwrap();
        let tokens = styles.tokens(1, line).into_iter();
        let words: Vec<_> = tokens.map(|(a, b, _)| &line[a - 1..b]).collect();
        assert!(
            words.contains(&"Bb-Cc") && words.contains(&"NUMBER"),
            "{words:?}"
        );
        assert!(styles.tokens(2, "next = e").contains(&(1, 4, "property")));
    }
}
