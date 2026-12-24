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

pub(super) fn builtin(index: &Index, f: &File, n: &Occurrence) -> Option<&'static str> {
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
    let scope = f.rust_at(n.byte);
    let rust = symbols.grammar == Grammar::Rust;
    // A missing source can change the prelude for its entire crate,
    // independently of the names that source spells.
    if scope.prelude_overridden {
        index.unread_family(Grammar::Rust);
        return None;
    }
    if scope.slice_shadowed && &*n.name == "str"
        || symbols.uncertain_bindings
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
    /// Whether a glob visible at `n` in `f` may supply the type `name`. One in
    /// a file that includes `f` is not followed, so it may.
    fn rust_glob_may<'a>(
        &'a self,
        f: &'a File,
        n: &Occurrence,
        name: &'static str,
        expand: &mut Expansion<'a, '_>,
    ) -> bool {
        let s = &f.symbols;
        let own = s.imports.iter().any(|i| i.alias == "*" && i.visible_at(n));
        let unread = s
            .rust_unread
            .iter()
            .any(|(r, w)| &**w == "*" && r.contains(&n.byte));
        unread
            || f.rust_at(n.byte).glob && !own
            || !(self.rust_globs(f, n, name, expand)).is_some_and(|e| e.lacks(rust_modules::TYPES))
    }

    pub(super) fn rust_method<'a>(
        &'a self,
        f: &'a File,
        n: &'a Occurrence,
        expand: &mut Expansion<'a, '_>,
    ) -> Option<&'static str> {
        let symbols = &f.symbols;
        let methods = symbols.rust_methods.as_ref()?;
        let receiver = methods.calls.get(&n.byte)?;
        let uncertain =
            |name: &str| symbols.uncertain_names.contains(name) || methods.uncertain.contains(name);
        let declared = |name: &str, site: &Occurrence| {
            self.unsure(Grammar::Rust, name)
                || methods.uncertain.contains(name)
                || f.named(name).any(|d| d.visible_at(site))
                || self
                    .definitions
                    .get(&Grammar::Rust)
                    .is_some_and(|defs| defs.contains_key(name))
        };
        let shadowed = |name: &str, site: &Occurrence| {
            symbols.uncertain_names.contains(name) || declared(name, site)
        };
        if symbols.uncertain_bindings || shadowed(&n.name, n) {
            return None;
        }
        // A use path itself contributes its root to uncertain_names. Look
        // for independent declarations, including in other files on this side.
        let scope = f.rust_at(n.byte);
        let extension = scope.extension
            // An included file can bring in a library's trait, unless an
            // unread file declares something with the library's name.
            || (scope.imports.iter().zip(RUST_LIBRARIES))
                .any(|(&import, root)| import && self.unsure(Grammar::Rust, root))
            || methods.trait_imports.iter().any(|import| {
                import.scope.contains(&n.byte)
                    && import.library_root.is_none_or(|i| {
                        let root = RUST_LIBRARIES[i];
                        scope.roots[i].is_some()
                            || self.rust_library_overridden(&f.path, root)
                            || declared(root, n)
                    })
            });
        match *receiver {
            RustReceiver::Literal => {}
            RustReceiver::Name { pos, item } => {
                let site = &symbols.names[pos as usize];
                if uncertain(&site.name) {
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
                let binding_scope = f.rust_at(at.byte);
                match binding.rust_string? {
                    // A replacement prelude can export its own str or
                    // String. A literal has a known type regardless.
                    RustString::Slice { .. } | RustString::Owned
                        if binding_scope.prelude_overridden =>
                    {
                        return None;
                    }
                    RustString::Slice { .. } if self.rust_glob_may(f, at, "str", expand) => {
                        return None;
                    }
                    // A trait on String or &mut str can win before the
                    // receiver is dereferenced or reborrowed as &str.
                    RustString::Slice { mutable }
                        if binding_scope.slice_shadowed
                            || shadowed("str", at)
                            || mutable && extension =>
                    {
                        return None;
                    }
                    RustString::Owned
                        if binding_scope.owned_shadowed || shadowed("String", at) || extension =>
                    {
                        return None;
                    }
                    _ => {}
                }
            }
            RustReceiver::Chars(pos) => {
                let chars = &symbols.names[pos as usize];
                return (!scope.prelude_overridden
                    && !extension
                    && !shadowed("Iterator", n)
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
