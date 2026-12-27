//! Only the resolver can attach a reference. The reader receives a stable
//! catalog key, never a guess based on the spelling or the import preview.
use super::*;
use std::sync::LazyLock;

const CATALOG: &str = include_str!("../../../../../client/src/reference/catalog.txt");
type Entries = HashMap<&'static str, &'static str>;
static BUILTINS: LazyLock<HashMap<Grammar, Entries>> = LazyLock::new(|| {
    let mut result: HashMap<_, Entries> = HashMap::new();
    for line in CATALOG.lines() {
        let (key, _) = line.split_once('|').unwrap();
        let (language, name) = key.split_once('.').unwrap();
        let grammar = match language {
            "go" => Grammar::Go,
            "rust" => Grammar::Rust,
            "js" => Grammar::Typescript,
            "python" => Grammar::Python,
            "statistics" => continue,
            _ => unreachable!("unknown catalog language"),
        };
        result.entry(grammar).or_default().insert(name, key);
    }
    result
});

pub(super) fn builtin(f: &File, n: &Occurrence) -> Option<&'static str> {
    if n.receiver.is_some() && n.role != Role::Key
        || n.kind != OccurrenceKind::Reference
        || matches!(
            n.role,
            Role::Label | Role::Lifetime | Role::Macro | Role::Member
        )
    {
        return None;
    }
    let symbols = &f.symbols;
    let key = BUILTINS.get(&family(symbols.grammar))?.get(&*n.name)?;
    // Some imports have no target to return (a module, relative import,
    // glob or ambiguous binding). They still preclude a built-in.
    let rust = symbols.grammar == Grammar::Rust;
    if symbols.uncertain_bindings
        || symbols.uncertain_names.contains(&n.name)
        || symbols.imports.iter().any(|i| {
            i.visible_at(n)
                && (i.alias == *n.name
                    || i.alias == "*" && !rust
                    || symbols.grammar == Grammar::Python && python::binding(&i.alias) == &*n.name)
        })
        || f.named(&n.name)
            .any(|d| !d.js_member && d.scope.contains(&n.byte) && d.class.is_none())
    {
        return None;
    }
    Some(key)
}

impl Index {
    /// Whether a glob visible at `n` in `f` may supply the type `name`.
    fn rust_glob_may<'a>(
        &'a self,
        f: &'a File,
        n: &Occurrence,
        name: &'static str,
        expand: &mut Expansion<'a, '_>,
    ) -> bool {
        let mut unread = f.symbols.rust_unread.iter();
        unread.any(|(r, w)| &**w == "*" && r.contains(&n.byte))
            || !(self.rust_globs(f, n, name, expand)).is_some_and(|e| e.lacks(rust_modules::TYPES))
    }

    /// The card of a method, shown unless the file or a declaration on this
    /// side can give the call another meaning.
    pub(super) fn rust_method<'a>(
        &'a self,
        f: &'a File,
        n: &'a Occurrence,
        expand: &mut Expansion<'a, '_>,
    ) -> Option<&'static str> {
        let symbols = &f.symbols;
        let receiver = symbols.rust_calls.get(&n.byte)?;
        // A use path itself contributes its root to uncertain_names. Look
        // for independent declarations, including in other files on this side.
        let shadowed = |name: &str, site: &Occurrence| {
            symbols.uncertain_names.contains(name)
                || f.named(name).any(|d| d.visible_at(site))
                || self.unsure(Grammar::Rust, name)
                || self
                    .definitions
                    .get(&Grammar::Rust)
                    .is_some_and(|defs| defs.contains_key(name))
        };
        if symbols.uncertain_bindings || shadowed(&n.name, n) {
            return None;
        }
        match *receiver {
            RustReceiver::Literal => {}
            RustReceiver::Name { pos, item } => {
                let site = &symbols.names[pos as usize];
                // The same binding can be spelled with or without r#.
                let raw = format!("r#{}", site.name);
                if symbols.uncertain_names.contains(&site.name) || f.named(&raw).next().is_some() {
                    return None;
                }
                // Reuse lexical lookup for sequential lets, patterns and closures.
                let Answer::Jump {
                    badge: Badge::Scoped,
                    target,
                } = self.resolve(f, site, Expansion::Names)
                else {
                    return None;
                };
                let binding = f.named(&site.name).find(|d| {
                    let at = &symbols.names[d.pos as usize];
                    at.byte >= item
                        && at.span.line == target.span.line
                        && at.span.columns == target.span.columns
                })?;
                let at = &symbols.names[binding.pos as usize];
                let name = match binding.rust_string? {
                    RustString::Literal => return Some("rust.str::chars"),
                    RustString::Slice => "str",
                    RustString::Owned => "String",
                };
                if shadowed(name, at) || self.rust_glob_may(f, at, name, expand) {
                    return None;
                }
            }
            RustReceiver::Chars(pos) => {
                let chars = &symbols.names[pos as usize];
                return (!shadowed("Iterator", n)
                    && matches!(
                        self.resolve(f, chars, Expansion::Names),
                        Answer::Outside {
                            reference: Some("rust.str::chars"),
                            ..
                        }
                    ))
                .then_some("rust.Iterator::count");
            }
        }
        Some("rust.str::chars")
    }

    pub(super) fn statistics(&self, f: &File, n: &Occurrence, i: &Import) -> Option<&'static str> {
        if f.symbols.grammar != Grammar::Python
            || i.module != "statistics"
            || i.conditional
            || n.kind != OccurrenceKind::Reference
            || self.local_statistics
            || f.symbols.uncertain_bindings
            || !f.symbols.python_stars.is_empty()
            || n.byte < i.byte
        {
            return None;
        }
        let name = match n.receiver.as_deref() {
            Some(receiver) if receiver == i.alias && i.name == "*" => &*n.name,
            None if i.alias == *n.name => &i.name,
            _ => return None,
        };
        if f.symbols.uncertain_names.contains(name)
            || f.symbols.uncertain_names.contains(i.alias.as_str())
            || f.symbols.imports.iter().any(|other| {
                // A submodule implies a package, even under another alias.
                other.module.starts_with("statistics.")
                    || !std::ptr::eq(other, i)
                        && python::binding(&other.alias) == i.alias
                        && other.scope == i.scope
            })
        {
            return None;
        }
        match name {
            "mean" => Some("statistics.mean"),
            "median" => Some("statistics.median"),
            _ => None,
        }
    }
}
