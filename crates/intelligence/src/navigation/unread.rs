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
    /// Go: the names of unread files by directory, which is the package.
    packages: HashMap<Box<str>, HashSet<Box<str>>>,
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
        };
        if let Some(text) = text {
            file.read(text, |_| true, cancel);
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
        let Some(names) = file.names.filter(|_| total < MAX_NAMES) else {
            unread.whole = true;
            return;
        };
        if family == Grammar::Go {
            let dir = resolve::directory(&file.path);
            // A vendored package is imported without its prefix.
            if let Some(module) = dir.strip_prefix("vendor/") {
                unread.packages.entry(module.into()).or_default();
            }
            unread
                .packages
                .entry(dir.into())
                .or_default()
                .extend(names.iter().cloned());
        }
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
    // directory. A conflicting clause can change its inferred name.
    pub(super) fn go_unread(&self, module: &str, dir: Option<&str>) {
        if let Some(u) = self.unread.get(&Grammar::Go) {
            self.note(u.whole || u.packages.contains_key(dir.unwrap_or(module)));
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
                    u.whole
                        || u.non_ascii && !name.is_ascii()
                        || u.packages.get(dir).is_some_and(|p| p.contains(name))
                }),
        )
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
    /// files (`noting`).
    pub(super) fn unsure_spelled(&self, f: &File, name: &str) -> bool {
        let g = f.symbols.grammar;
        self.incomplete
            || self.unread.contains_key(&resolve::family(g))
                && (self.unsure(g, name)
                    || (f.symbols.imports.iter())
                        .any(|i| *i.alias == *name && self.unsure_import(g, name, i)))
    }

    /// Whether some unread file of this family exists.
    pub(super) fn unread_family(&self, g: Grammar) -> bool {
        noted(self.incomplete || self.unread.contains_key(&resolve::family(g)))
    }
}
