//! A skipped file can supply a declaration or a relationship used on the
//! way to it. Record each dependency at the index lookup that reads it.
use super::{File, Import, Index, Symbols, resolve};
use crate::Grammar;
use std::{
    cell::Cell,
    collections::{HashMap, HashSet},
};
use unicode_normalization::UnicodeNormalization;

/// Past this many distinct names on one side, or in its stylesheets, a
/// family's unread files are treated as able to declare anything.
const MAX_NAMES: usize = 1 << 18;

#[derive(Default)]
pub(super) struct Unread {
    /// A file whose text was not read: any name may be declared.
    whole: bool,
    /// A file was read with replacement characters. A non-ASCII name could
    /// have been spelled with the replaced bytes.
    non_ascii: bool,
    names: HashSet<Box<str>>,
    /// Go: what unread files may declare by directory, which is the package.
    packages: HashMap<Box<str>, GoUnread>,
}

#[derive(Default)]
struct GoUnread {
    /// Any name, because a file's text was not read.
    whole: bool,
    /// The names it can declare for the package.
    names: HashSet<Box<str>>,
    /// A file whose `package` clause is not known.
    unnamed: bool,
}

/// The name in the `package` clause that starts a Go file.
fn go_package(text: &str) -> Option<&str> {
    let mut text = text.trim_start_matches('\u{feff}').trim_start();
    while text.starts_with('/') {
        let end = if text.starts_with("//") { "\n" } else { "*/" };
        text = text.split_once(end)?.1.trim_start();
    }
    let text = text.strip_prefix("package")?;
    go_name(text.strip_prefix([' ', '\t'])?.trim_start())
}

fn go_name(text: &str) -> Option<&str> {
    let end = text.find(|c| !unicode_ident::is_xid_continue(c));
    Some(&text[..end.unwrap_or(text.len())]).filter(|name| !name.is_empty())
}

/// The names a Go file declares for its package. The file may be one that does
/// not parse, so a keyword that starts a line also starts a declaration.
fn go_declared(text: &str) -> HashSet<Box<str>> {
    let mut names = HashSet::new();
    // How deep in brackets, whether those are of `var (`, and whether a
    // declared name comes next, or came last.
    let (mut depth, mut group, mut next, mut last) = (0u32, false, false, false);
    let mut keyword = "";
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        let mut taken = c.len_utf8();
        if let Some(word) = go_name(rest) {
            taken = word.len();
            let starts =
                rest.len() == text.len() || text[..text.len() - rest.len()].ends_with('\n');
            let key = matches!(word, "type" | "func" | "var" | "const");
            last = false;
            if key && (starts || depth == 0) {
                (depth, group, next, keyword) = (0, false, true, word);
            } else if next {
                names.insert(word.into());
                (next, last) = (false, true);
            }
        } else if rest.starts_with("//") {
            taken = rest.find('\n').unwrap_or(rest.len());
        } else if let Some(comment) = rest.strip_prefix("/*") {
            taken = comment.find("*/").map_or(rest.len(), |end| end + 4);
        } else {
            match c {
                '`' => taken = rest[1..].find('`').map_or(rest.len(), |end| end + 2),
                '"' | '\'' => {
                    let mut escaped = false;
                    let end = rest[1..].find(|d| {
                        let ends = d == '\n' || d == c && !escaped;
                        escaped = d == '\\' && !escaped;
                        ends
                    });
                    taken = end.map_or(rest.len(), |end| {
                        end + 1 + usize::from(rest[end + 1..].starts_with(c))
                    });
                }
                '(' | '[' | '{' => {
                    // A method is no name of the package.
                    group |= next && depth == 0 && keyword != "func";
                    next &= group;
                    depth += 1;
                }
                ')' | ']' | '}' => {
                    depth = depth.saturating_sub(1);
                    group &= depth > 0;
                    next &= group;
                }
                '\n' | ';' => next |= group && depth == 1,
                ',' => next |= last,
                _ => {}
            }
            last &= c.is_whitespace();
        }
        rest = &rest[taken..];
    }
    names
}

thread_local! {
    static UNSURE: Cell<bool> = const { Cell::new(false) };
}

/// Runs `f` and says whether a check on unread files was true meanwhile, so
/// that an answer that depended on one is marked.
pub(super) fn noting<T>(f: impl FnOnce() -> T) -> (T, bool) {
    let before = UNSURE.replace(false);
    let value = f();
    (value, UNSURE.replace(before))
}

fn noted(unsure: bool) -> bool {
    if unsure {
        UNSURE.set(true);
    }
    unsure
}

fn identifier(c: u8, grammar: Grammar) -> bool {
    c == b'-' && grammar == Grammar::Css
        || c.is_ascii_alphanumeric()
        || matches!(c, b'_' | b'$')
        || c >= 0x80
}

/// Whether the file at `path` can be Python's `statistics`, or a package that
/// replaces it.
pub(super) fn names_statistics(path: &str) -> bool {
    path.split('/')
        .any(|part| matches!(part, "statistics" | "statistics.py" | "statistics.pyi"))
}

/// What a source file the index could not use may still declare. Reading it
/// takes time that grows with the file, so do it before locking the index.
pub struct UnreadFile {
    path: Box<str>,
    grammar: Grammar,
    /// The index holds the rest of the file. Only some lines went unread.
    partial: bool,
    non_ascii: bool,
    /// None: any name may be declared.
    names: Option<HashSet<Box<str>>>,
    /// Go: the names the file may declare for its package, and that package.
    declared: HashSet<Box<str>>,
    package: Option<Box<str>>,
}

impl UnreadFile {
    /// A navigable source file the index skipped, with its bytes when they
    /// were read. `cancel` is asked again and again while reading them.
    pub fn skipped(
        path: &str,
        grammar: Grammar,
        text: Option<&[u8]>,
        cancel: impl Fn() -> bool,
    ) -> Self {
        let mut file = Self {
            path: path.into(),
            grammar,
            partial: false,
            non_ascii: false,
            names: None,
            declared: HashSet::new(),
            package: None,
        };
        if let Some(text) = text {
            file.read(text, |_| true, cancel);
            if grammar == Grammar::Go {
                let text = String::from_utf8_lossy(text).replace('\0', "");
                file.package = go_package(&text).map(Into::into);
                file.declared = go_declared(&text);
            }
        }
        file
    }

    /// A file indexed after replacing bytes that are not UTF-8. Only the
    /// lines holding them may spell a name the index did not see, unless the
    /// text can be Shift-JIS, GBK or Big5. There the second byte of a
    /// character can be ASCII: a backslash that leaves a string open, or a
    /// brace or backquote. The parser then misreads lines anywhere, so the
    /// file counts as unread too. So it does where `misread` is set.
    pub fn replaced(path: &str, symbols: &Symbols, text: &[u8], cancel: impl Fn() -> bool) -> Self {
        let mut file = Self::skipped(path, symbols.grammar, None, || false);
        let second = |b: u8| matches!(b, b'@' | b'['..=b'`' | b'{'..=b'~');
        if symbols.misread || text.windows(2).any(|w| w[0] >= 0x80 && second(w[1])) {
            // The index can hold names the text does not spell: `\tTotal`
            // outside its string reads as `Total`.
            let mut text = text.to_vec();
            for n in &symbols.names {
                text.push(b'\n');
                text.extend(n.name.bytes());
            }
            file.read(&text, |_| true, cancel);
        } else {
            file.partial = true;
            file.read(text, |line| std::str::from_utf8(line).is_err(), cancel);
        }
        // The index has the package clause.
        file.package = Some("".into());
        file.declared = file.names.clone().unwrap_or_default();
        file.non_ascii = true;
        file
    }

    fn read(&mut self, text: &[u8], keep: impl Fn(&[u8]) -> bool, cancel: impl Fn() -> bool) {
        let php = resolve::family(self.grammar) == Grammar::Php;
        let grammar = self.grammar;
        let mut text = text;
        // UTF-16 spells ASCII names with a NUL after or before each letter.
        let joined: Vec<u8>;
        if text.contains(&0) {
            joined = text.iter().copied().filter(|&c| c != 0).collect();
            text = &joined;
            self.non_ascii = true;
        }
        // A module can be named by its file or directory rather than its
        // text, and file systems can ignore case. So can PHP names.
        let segments = self
            .path
            .split('/')
            .flat_map(|s| [s, s.split('.').next().unwrap()])
            .map(|s| (s, true));
        let cancelled = Cell::new(false);
        let words = text
            .split(|&c| c == b'\n')
            .filter(|line| keep(line))
            .flat_map(|line| line.split(|&c| !identifier(c, grammar)))
            .enumerate()
            .take_while(|(i, _)| {
                cancelled.set(i % 4096 == 0 && cancel());
                !cancelled.get()
            })
            // Keep the ASCII parts too: a replaced byte splits a name.
            .flat_map(|(_, t)| std::iter::once(t).chain(t.split(|&c| c >= 0x80)))
            .filter_map(|t| std::str::from_utf8(t).ok())
            // Keep the original spelling too. PHP accepts high bytes and
            // JS accepts $ where other grammars split an identifier.
            .flat_map(|t| {
                let parts = t.split(|c| {
                    !unicode_ident::is_xid_continue(c)
                        && c != '$'
                        && c != '\u{200c}'
                        && c != '\u{200d}'
                });
                std::iter::once(t).chain(parts.filter(move |s| s.len() != t.len()))
            })
            .filter(|t| !t.is_empty() && t.len() <= 1024)
            .map(|t| (t, php));
        let mut names = HashSet::<Box<str>>::new();
        let mut add = |form: &str| {
            if !names.contains(form) {
                names.insert(form.into());
            }
            names.len() <= MAX_NAMES
        };
        for (word, fold) in segments.chain(words) {
            let word = word.strip_prefix('$').unwrap_or(word);
            let mut room = add(word);
            if fold && word.chars().any(char::is_uppercase) {
                room = add(&word.to_lowercase());
            }
            if !word.is_ascii() {
                room = add(&word.nfc().collect::<String>());
            }
            if !room {
                return;
            }
        }
        self.names = (!cancelled.get()).then_some(names);
    }
}

impl Index {
    /// Records a file that was read before. This only merges its names.
    pub fn add_unread(&mut self, file: UnreadFile) {
        let family = resolve::family(file.grammar);
        if !file.partial {
            // Manifests and Kotlin files come here too, and are never indexed.
            self.local_statistics |= names_statistics(&file.path)
                && Grammar::detect(&file.path, "").is_some_and(Grammar::navigable);
            if family == Grammar::C {
                for file in &mut self.files {
                    file.included.take();
                }
            }
            if family == Grammar::Go {
                let dir = resolve::directory(&file.path);
                self.go_directories.entry(dir.into()).or_default();
                if let Some(name) = &file.package {
                    self.add_go_package(&file.path, name);
                }
            }
            // Only modules are looked up by path, never a style sheet.
            if family != Grammar::Css {
                self.unread_paths.insert(file.path.clone());
            }
        }
        // Kept lookups carry what unread files may change.
        self.js_exports.get_mut().unwrap().clear();
        self.forwarded.get_mut().unwrap().clear();
        *self
            .python_exports
            .get_mut()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Default::default();
        *self
            .cs_cache
            .get_mut()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Default::default();
        // Stylesheets count apart, so that they never use up what another
        // language needs.
        let style = |g: Grammar| g == Grammar::Css;
        let counted = self
            .unread
            .iter()
            .filter(|(g, _)| style(**g) == style(family));
        let total = counted.map(|(_, u)| u.names.len()).sum::<usize>();
        let unread = self.unread.entry(family).or_default();
        unread.non_ascii |= file.non_ascii;
        let read = file.names.is_some();
        if family == Grammar::Go {
            let dir = resolve::directory(&file.path);
            let source = file.path.ends_with(".go") && !file.path.ends_with("_test.go");
            let unnamed = source && file.package.is_none();
            // A vendored package is imported without its prefix.
            if let Some(module) = dir.strip_prefix("vendor/") {
                unread.packages.entry(module.into()).or_default().unnamed |= unnamed;
            }
            let package = unread.packages.entry(dir.into()).or_default();
            package.unnamed |= unnamed;
            package.whole |= !read;
            package.names.extend(file.declared);
        }
        let Some(names) = file.names.filter(|_| total < MAX_NAMES) else {
            unread.whole = true;
            return;
        };
        let before = unread.names.len();
        unread.names.extend(names);
        unread.whole |= total + unread.names.len() - before > MAX_NAMES;
    }

    /// A source file the index skipped, and the limit that skipped it.
    pub fn leave_out(&mut self, file: UnreadFile, reason: &'static str) {
        self.left_out.insert(file.path.clone(), reason);
        self.add_unread(file);
    }

    /// A qualified lookup may drop an intermediate module or type even
    /// when the file declaring the last component was indexed.
    pub(super) fn depends_on(&self, g: Grammar, path: &str) -> bool {
        path.split(['.', ':', '/', '\\'])
            .filter(|s| !s.is_empty())
            .any(|s| self.unsure(g, s))
    }

    // Implicit imports depend on the set of package clauses in a
    // directory. One that is not known can change its inferred name.
    pub(super) fn go_unread(&self, module: &str, dir: Option<&str>) {
        if let Some(u) = self.unread.get(&Grammar::Go) {
            let package = u.packages.get(dir.unwrap_or(module));
            self.note(package.is_some_and(|p| p.unnamed));
        }
    }

    /// Whether a Go file, read or not, is in a directory below `prefix`.
    pub(super) fn go_below(&self, prefix: &str) -> bool {
        (self.go_directories.range(prefix.to_owned()..))
            .next()
            .is_some_and(|(dir, _)| dir.starts_with(prefix))
    }

    /// The indexed file at `path`. An unread one there marks the answer.
    pub(super) fn file_at(&self, path: &str) -> Option<usize> {
        noted(self.unread_paths.contains(path));
        self.paths.get(path).copied()
    }

    /// Whether files of this family that the index could not read might
    /// declare `name`. PHP names are compared without case.
    pub(super) fn unsure(&self, g: Grammar, name: &str) -> bool {
        noted(self.incomplete || self.spelled_unread(g, name))
    }

    /// Whether unread files may spell `name`, without the whole side's flag
    /// and without marking the answer being resolved: for a check kept for
    /// later lookups, which mark it with `note`.
    pub(super) fn spelled_unread(&self, g: Grammar, name: &str) -> bool {
        self.unread.get(&resolve::family(g)).is_some_and(|u| {
            let name = name.strip_prefix(['$', '#']).unwrap_or(name);
            u.whole
                || u.non_ascii && !name.is_ascii()
                || u.names.contains(name)
                || g == Grammar::Php
                    && name.chars().any(char::is_uppercase)
                    && u.names.contains(name.to_lowercase().as_str())
        })
    }

    /// Whether unread files may spell every name in `path`, as one that
    /// declares that package or module does.
    pub(super) fn spells_all(&self, g: Grammar, path: &str) -> bool {
        let mut names = path
            .split(|c: char| !unicode_ident::is_xid_continue(c) && c != '$')
            .filter(|s| !s.is_empty())
            .peekable();
        self.note(names.peek().is_some() && names.all(|s| self.spelled_unread(g, s)))
    }

    /// Marks the answer being resolved when a kept check was true.
    pub(super) fn note(&self, unsure: bool) -> bool {
        noted(unsure)
    }

    /// Like `unsure`, for a Go name that only the package in `dir` declares.
    pub(super) fn unsure_in_package(&self, dir: &str, name: &str) -> bool {
        noted(
            self.incomplete
                || self.unread.get(&Grammar::Go).is_some_and(|u| {
                    (u.packages.get(dir)).is_some_and(|p| {
                        p.whole || p.names.contains(name) || u.non_ascii && !name.is_ascii()
                    })
                }),
        )
    }

    /// Whether an unread file may declare a name that `f` uses by itself.
    pub(super) fn unsure_unqualified(&self, f: &File, name: &str) -> bool {
        match f.symbols.grammar {
            Grammar::Go => self.unsure_in_package(resolve::directory(&f.path), name),
            g => self.unsure(g, name),
        }
    }

    /// A name reached through an import also depends on the name it
    /// imports and on the module, which an unread file may be.
    pub(super) fn unsure_import(&self, g: Grammar, name: &str, i: &Import) -> bool {
        let module = i.module.trim_matches(|c| c == '"' || c == '\'');
        let last = module
            .rsplit(['/', '.', ':', '\\'])
            .find(|s| !s.is_empty())
            .unwrap_or("");
        self.unsure(g, name)
            || self.unsure(g, &i.name)
            || matches!(
                g,
                Grammar::Java | Grammar::Python | Grammar::Php | Grammar::Rust
            ) && self.depends_on(g, module)
            || self.unsure(g, last)
            || self.unsure(g, &last.to_lowercase())
    }

    /// Whether an unread file could add a declaration of a name
    /// spelled in `f`: it may spell it too, or be the module an import alias
    /// names. An answer is also marked when its resolution consulted unread
    /// files (`noting`), which says all there is to say for a Go name.
    pub(super) fn unsure_spelled(&self, f: &File, name: &str) -> bool {
        let g = f.symbols.grammar;
        self.incomplete
            || g != Grammar::Go
                && self.unread.contains_key(&resolve::family(g))
                && (self.unsure(g, name)
                    || (f.symbols.imports.iter())
                        .any(|i| *i.alias == *name && self.unsure_import(g, name, i)))
    }

    /// Whether some unread file of this family exists.
    pub(super) fn unread_family(&self, g: Grammar) -> bool {
        noted(self.incomplete || self.unread.contains_key(&resolve::family(g)))
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_skipped_go_file_declares_what_it_has_at_package_level() {
        let text = "// Copyright\npackage a\n\nimport \"os\"\n\n\
            var A, B = `\nvar no(` + \"}\\\"{\", '{' // no(\n\
            var (\n\tC, /* no */ D string = \"(\", \"\"\n\tE = func(no int) {\n\t\tno()\n\t}\n)\n\
            const (\n\tF = iota\n\tG\n)\n\
            type H[no any] struct {\n\tno int\n}\n\
            type (\n\tI = int; J struct{ no int }\n)\n\
            func (no H) no() { no := nil; var no int }\n\
            func K(no int) (no int) { return }\n\
            func broken() {{\n\
            func L() {}\n";
        let mut names: Vec<_> = super::go_declared(text).into_iter().collect();
        names.sort();
        let names: Vec<_> = names.iter().map(|n| &**n).collect();
        let all = ["A", "B", "C", "D", "E", "F", "G", "H", "I", "J", "K", "L"];
        assert_eq!(names, [&all[..], &["broken"]].concat());
        assert_eq!(super::go_package(text), Some("a"));
    }
}
