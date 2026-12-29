//! Readable names from the descriptor grammar in scip.proto. Lookup always
//! uses the original symbol, including package version and disambiguators.
use super::wire;

#[derive(Default)]
pub(super) struct Name {
    pub qualified: bool,
    pub origin: String,
    pub owner: Option<String>,
    pub terminal: String,
    pub file: String,
}

/// Whether this symbol is a module that is defined by its whole file.
pub(super) fn module(symbol: &str) -> bool {
    symbol.starts_with("rust-analyzer ") && symbol.ends_with('/')
        || symbol.starts_with("scip-python ") && symbol.ends_with("/__init__:")
}

/// The Python module around this one that has no `rest` in its name: "a" for
/// "a.b" and "b".
pub(super) fn outer_module(symbol: &str, rest: &str) -> Option<String> {
    let (package, name) = symbol.strip_suffix("`/__init__:")?.split_once('`')?;
    let name = name.strip_suffix(rest)?.strip_suffix('.')?;
    let quote = if name.bytes().all(simple) { "" } else { "`" };
    Some(format!("{package}{quote}{name}{quote}/__init__:"))
}

// Spaces in a package component are doubled. Descriptor names use backticks.
fn component<'a>(input: &mut &'a str) -> Option<&'a str> {
    let mut skip = false;
    let i = input.as_bytes().iter().enumerate().find_map(|(i, &b)| {
        if skip {
            skip = false;
        } else if b == b' ' {
            skip = input.as_bytes().get(i + 1) == Some(&b' ');
            if !skip {
                return Some(i);
            }
        }
        None
    })?;
    let part = &input[..i];
    *input = &input[i + 1..];
    Some(part)
}

// Group packages by scheme and manager. The presentation in origin
// cannot distinguish package versions or escaped components.
pub(super) fn package(symbol: &str) -> Option<(&str, &str)> {
    let mut rest = symbol;
    component(&mut rest)?;
    component(&mut rest)?;
    let start = symbol.len() - rest.len();
    component(&mut rest)?;
    component(&mut rest)?;
    Some((&symbol[..start], &symbol[start..symbol.len() - rest.len()]))
}

// Manifests identify a package independently of the producer's scheme.
pub(super) fn identity(mut symbol: &str) -> Option<(&str, &str)> {
    component(&mut symbol)?;
    let start = symbol;
    component(&mut symbol)?;
    component(&mut symbol)?;
    let name = &start[..start.len() - symbol.len() - 1];
    Some((name, component(&mut symbol)?))
}

/// scip-python writes the whole signature, one parameter to a line, before the
/// documentation. The card shows it as the declaration, and not once more below.
/// Decorators stay where they are, except `@overload`: the answer is whether it is there.
pub(super) fn python_signature(info: &mut wire::Symbol) -> bool {
    let Some(first) = info.documentation.first_mut() else {
        return false;
    };
    let Some((block, tail)) = first
        .strip_prefix("```python\n")
        .and_then(|text| text.split_once("\n```"))
    else {
        return false;
    };
    let starts = |line: &str| {
        ["def ", "async def ", "class "]
            .iter()
            .any(|k| line.starts_with(k))
    };
    let mut lines = block.lines();
    let mut decorators: Vec<_> = lines.by_ref().take_while(|line| !starts(line)).collect();
    let Some(line) = block.lines().nth(decorators.len()) else {
        return false;
    };
    let text = lines.map(str::trim).fold(line.to_owned(), |text, line| {
        let tight = text.ends_with('(') || line.starts_with(')');
        text + if tight { "" } else { " " } + line
    });
    info.signature = Some(wire::Signature { text });
    let all = decorators.len();
    decorators.retain(|line| *line != "@overload" && !line.ends_with(".overload"));
    let overload = decorators.len() < all;
    *first = match decorators.is_empty() {
        true => tail.trim_start().to_owned(),
        false => format!("```python\n{}\n```{tail}", decorators.join("\n")),
    };
    if first.is_empty() {
        info.documentation.remove(0);
    }
    overload
}

/// The same name with another version of its package.
pub(super) fn with_version(symbol: &str, version: &str) -> Option<String> {
    let (_, old) = identity(symbol)?;
    let at = old.as_ptr() as usize - symbol.as_ptr() as usize;
    let rest = &symbol[at + old.len()..];
    Some(format!("{}{version}{rest}", &symbol[..at]))
}

/// A name from rust-analyzer up to its package, and what follows the crate in
/// that package: lib/, or test/ and others with the name of the crate.
pub(super) fn rust_crate(symbol: &str) -> Option<(&str, &str)> {
    let (package, version) = package(symbol)?;
    let start = package.len() + version.len();
    if package != "rust-analyzer cargo " {
        return None;
    }
    let (kind, rest) = symbol[start..].split_once('/')?;
    let code = match kind {
        "lib" => rest,
        "bin" | "test" | "example" | "bench" => rest.split_once('/')?.1,
        _ => return None,
    };
    (!code.is_empty()).then_some((&symbol[..start], code))
}

/// The module and the type of a method in an impl block that names no trait.
pub(super) fn inherent(symbol: &str) -> Option<(&str, String)> {
    let (scope, mut rest) = symbol.rsplit_once("impl#[")?;
    let of = identifier(&mut rest)?;
    let plain = |c: char| c.is_alphanumeric() || c == '_';
    let end = of.find(|c| !plain(c)).unwrap_or(of.len());
    let whole = end > 0 && (end == of.len() || of[end..].starts_with('<'));
    let method = rest.strip_prefix(']').is_some_and(|m| !m.starts_with('['));
    (whole && method && scope.ends_with('/')).then(|| (scope, of[..end].to_owned()))
}

/// Whether two crates of a package were built from the same declaration, as
/// from a tests/common/mod.rs, if both names are found in one place.
pub(super) fn same_code(a: &str, b: &str) -> bool {
    let a = rust_crate(a);
    a.is_some() && a == rust_crate(b)
}

fn simple(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b"_$+-".contains(&b)
}

fn identifier(input: &mut &str) -> Option<String> {
    if let Some(s) = input.strip_prefix('`') {
        let mut result = String::new();
        let mut rest = s;
        loop {
            let (name, tail) = rest.split_once('`')?;
            result.push_str(name);
            let Some(next) = tail.strip_prefix('`') else {
                *input = tail;
                return Some(result);
            };
            result.push('`');
            rest = next;
        }
    }
    let n = input.bytes().take_while(|&b| simple(b)).count();
    if n == 0 {
        return None;
    }
    let name = input[..n].to_owned();
    *input = &input[n..];
    Some(name)
}

pub(super) fn name(mut key: &str) -> Option<Name> {
    let scheme = component(&mut key)?;
    let typescript = scheme == "scip-typescript";
    let manager = component(&mut key)?;
    let package = component(&mut key)?.replace("  ", " ");
    component(&mut key)?;
    let mut qualified = !scheme.starts_with("local")
        && [scheme, manager, &package]
            .iter()
            .all(|s| !matches!(s.trim(), "" | "."))
        && !key.is_empty();
    let mut origin = if package == "." {
        String::new()
    } else {
        package
    };
    let mut owner = None;
    let mut previous = None;
    let mut terminal = String::new();
    let mut file = String::new();
    while !key.is_empty() {
        let prefix = key.as_bytes()[0];
        let parameter = matches!(prefix, b'[' | b'(');
        if parameter {
            key = &key[1..];
        }
        let escaped = key.starts_with('`');
        let mut part = identifier(&mut key)?;
        qualified &= !escaped || !part.bytes().all(simple);
        let suffix = *key.as_bytes().first()?;
        key = key.get(1..)?;
        match (prefix, suffix) {
            (b'[', b']') | (b'(', b')') => {}
            (_, b'(') => {
                let (id, rest) = key.split_once(").")?;
                qualified &= !parameter && id.bytes().all(simple);
                key = rest;
            }
            (_, b'/' | b'#' | b'.' | b':' | b'!') => qualified &= !parameter,
            _ => return None,
        }
        // rust-analyzer represents an impl as impl#[Type]method().
        if part == "impl" && suffix == b'#' && key.starts_with('[') {
            continue;
        }
        let root = part == "crate" || scheme == "rust-analyzer" && part == "lib";
        if root && terminal.is_empty() && key.is_empty() && !origin.is_empty() {
            terminal = origin.replace('-', "_");
            break;
        }
        // A Python module, which the descriptor before this one names.
        if part == "__init__" && suffix == b':' && !terminal.is_empty() {
            break;
        }
        if typescript && key.is_empty() {
            // Accessor descriptors carry a prefix, even on a field read.
            let name = part
                .strip_prefix("<get>")
                .or_else(|| part.strip_prefix("<set>"))
                .unwrap_or(&part);
            let name = name.trim_matches(['\'', '"']);
            if name.len() != part.len() {
                part = name.to_owned();
            }
        }
        if typescript && suffix == b'/' {
            file.push_str(&part);
            file.push('/');
        }
        if !origin.is_empty() {
            origin.push_str("::");
        }
        origin.push_str(&part);
        if suffix == b'!' {
            origin.push('!');
        }
        owner = previous;
        previous = matches!(suffix, b'#' | b']').then(|| part.clone());
        terminal = part;
    }
    if origin.len() > 512 {
        origin.truncate(origin.floor_char_boundary(512));
    }
    Some(Name {
        qualified,
        origin,
        owner: owner.filter(|s| s.len() <= 128),
        terminal,
        file,
    })
}

/// scip-dotnet writes the declaration as code and then its comment as XML. Whether
/// the declaration has type parameters, and whether a call of it can lack the
/// number of its overload: with inferred type arguments, or as an extension.
pub(super) fn dotnet_signature(info: &mut wire::Symbol) -> [bool; 2] {
    let Some(own) = name(&info.symbol) else {
        return [false; 2];
    };
    let mut form = String::new();
    info.documentation.retain_mut(|text| {
        let code = text.strip_prefix("```cs\n");
        if let Some(code) = code.and_then(|t| t.strip_suffix("\n```")) {
            form = code.to_owned();
            return false;
        }
        if text.starts_with("<member") || text.starts_with("<doc") {
            *text = xml_comment(text);
        }
        !text.is_empty()
    });
    let generic = form.contains(&format!("{}<", own.terminal));
    let method = info.symbol.ends_with(").");
    // An extension is shown on what it extends: "int int.Twice()".
    let start = form.find(&format!(".{}", own.terminal));
    let extension = method
        && start.is_some_and(|at| {
            let mut depth = 0;
            // Without its type arguments, which can have others inside.
            let on = form[..at].trim_end_matches(|c| {
                depth += i32::from(c == '>') - i32::from(c == '<');
                depth > 0 || c == '<'
            });
            let on = on.rsplit([' ', '.']).next();
            on != own.owner.as_deref() && !form.contains(" static ")
        });
    // That is not how it is declared.
    if !form.is_empty() && !extension {
        info.signature = Some(wire::Signature { text: form });
    }
    [generic, method && (generic || extension)]
}

/// The text of a C# comment as Markdown.
fn xml_comment(xml: &str) -> String {
    let mut text = String::new();
    let mut rest = xml;
    let mut code = false;
    while let Some((before, tag)) = rest.split_once('<') {
        let Some((tag, after)) = tag.split_once('>') else {
            break;
        };
        rest = after;
        push_text(&mut text, before, code);
        let quoted = |key: &str| {
            let value = tag.split_once(&format!("{key}=\""))?.1;
            Some(value.split('"').next().unwrap_or_default())
        };
        let word = tag.trim_start_matches('/');
        match word.split([' ', '/']).next().unwrap_or_default() {
            "c" => text.push('`'),
            "code" => {
                code = !tag.starts_with('/');
                text.push_str(if code { "\n\n```cs\n" } else { "\n```\n\n" });
            }
            "see" | "seealso" | "paramref" | "typeparamref" if !tag.starts_with('/') => {
                let to = ["cref", "name", "langword", "href"]
                    .iter()
                    .find_map(|k| quoted(k));
                // As in "M:App.Box`1.Get(System.Int32)".
                let to = to.unwrap_or_default().split('(').next().unwrap_or_default();
                let to = if to.contains("://") {
                    to
                } else {
                    to.rsplit('.').next().unwrap_or(to)
                };
                let to = to.split('`').next().unwrap_or_default();
                let to = to
                    .rsplit(':')
                    .next()
                    .filter(|_| !to.contains("://"))
                    .unwrap_or(to);
                // Text of its own follows and says more.
                if !to.is_empty() && (tag.ends_with('/') || after.starts_with("</")) {
                    text.push_str(&format!("`{to}`"));
                }
            }
            "param" | "typeparam" | "exception" if !tag.starts_with('/') => {
                let name = quoted("name")
                    .or_else(|| quoted("cref"))
                    .unwrap_or_default();
                let name = name.rsplit(['.', ':']).next().unwrap_or(name);
                text.push_str(&format!("\n\n`{name}`: "));
            }
            "returns" if !tag.starts_with('/') => text.push_str("\n\nReturns: "),
            "para" | "summary" | "remarks" | "item" | "value" | "example" => text.push_str("\n\n"),
            _ => {}
        }
    }
    push_text(&mut text, rest, code);
    let mut lines = String::new();
    for part in text.split("\n\n").map(str::trim).filter(|p| !p.is_empty()) {
        if !lines.is_empty() {
            lines.push_str("\n\n");
        }
        lines.push_str(part);
    }
    lines
}

/// Adds text between tags. A line break in it is a space, except in code.
fn push_text(to: &mut String, text: &str, code: bool) {
    let mut text = text.to_owned();
    for (name, c) in [
        ("&lt;", "<"),
        ("&gt;", ">"),
        ("&quot;", "\""),
        ("&apos;", "'"),
        ("&amp;", "&"),
    ] {
        text = text.replace(name, c);
    }
    if code {
        return to.push_str(text.trim_matches('\n'));
    }
    let words = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if text.starts_with(char::is_whitespace) && !to.ends_with(char::is_whitespace) {
        to.push(' ');
    }
    to.push_str(&words);
    if !words.is_empty() && text.ends_with(char::is_whitespace) {
        to.push(' ');
    }
}

// scip-typescript puts the type inferred by the checker in the first
// documentation block. Keep subsequent prose and examples intact.
pub(super) fn typescript_signature(info: &mut wire::Symbol) {
    if info.signature.is_some() {
        return;
    }
    let Some(first) = info.documentation.first_mut() else {
        return;
    };
    let Some((fence, rest)) = first.split_once('\n') else {
        return;
    };
    if !matches!(
        fence.trim_end(),
        "```ts" | "```typescript" | "```js" | "```javascript"
    ) {
        return;
    }
    let Some((text, tail)) = rest.split_once("\n```") else {
        return;
    };
    if text.trim().is_empty() {
        return;
    }
    info.signature = Some(wire::Signature {
        text: text.trim().to_owned(),
    });
    *first = tail.trim_start().to_owned();
    if first.is_empty() {
        info.documentation.remove(0);
    }
}
