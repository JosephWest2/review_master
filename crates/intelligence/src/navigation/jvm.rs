//! The packages that Kotlin, Groovy or Scala sources declare, read from
//! their `package` lines without parsing them, so that Java never answers a
//! type one of them can declare as outside the repository.

/// The packages that the `package` lines of a source name, or None where
/// one cannot be read. A line can start with a comment, and its path can
/// continue on the next. A source with none is in the default package.
pub fn jvm_packages(file: &str, text: &str) -> Option<Vec<String>> {
    let nested = !file.ends_with(".groovy") && !file.ends_with(".gvy");
    let text = text.trim_start_matches('\u{feff}');
    let mut packages = Vec::new();
    for (at, _) in std::iter::once((0, "")).chain(text.match_indices('\n')) {
        if let Some(after) = trivia(&text[at..], nested)?.strip_prefix("package") {
            packages.push(path(after, nested)?);
        }
    }
    Some(packages)
}

/// The dotted path at the start of `text`, past block comments, line breaks and
/// Kotlin's backquotes. One cut short is still a prefix of the package.
pub(super) fn path(text: &str, nested: bool) -> Option<String> {
    let mut parts = Vec::new();
    let mut rest = trivia(text, nested)?;
    loop {
        let quoted = rest.strip_prefix('`').and_then(|q| q.split_once('`'));
        let (part, after) = quoted.unwrap_or_else(|| {
            rest.split_at(
                rest.find(|c: char| !(c.is_alphanumeric() || "_$".contains(c)))
                    .unwrap_or(rest.len()),
            )
        });
        if part.is_empty() {
            break;
        }
        parts.push(part);
        match trivia(after, nested)?.strip_prefix('.') {
            Some(next) => rest = trivia(next, nested)?,
            None => break,
        }
    }
    (!parts.is_empty()).then(|| parts.join("."))
}

/// `text` past spaces, line breaks and block comments, which nest in Kotlin
/// and Scala but not in Groovy and Java. None inside an unterminated comment.
fn trivia(mut text: &str, nested: bool) -> Option<&str> {
    loop {
        text = text.trim_start();
        if text.starts_with("/*") {
            let (mut depth, mut at) = (0, 0);
            loop {
                match text.as_bytes().get(at..at + 2)? {
                    b"/*" if nested || depth == 0 => (depth, at) = (depth + 1, at + 2),
                    b"*/" if depth == 1 => break,
                    b"*/" => (depth, at) = (depth - 1, at + 2),
                    _ => at += 1,
                }
            }
            text = &text[at + 2..];
        } else {
            return Some(text);
        }
    }
}
