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
    if n.receiver.is_some()
        || n.kind != OccurrenceKind::Reference
        || matches!(n.role, Role::Label | Role::Macro)
    {
        return None;
    }
    let symbols = &f.symbols;
    let key = BUILTINS.get(&family(symbols.grammar))?.get(&*n.name)?;
    // Some imports have no target to return (a module, relative import,
    // glob or ambiguous binding). They still preclude a built-in.
    if symbols.uncertain_bindings
        || symbols.uncertain_names.contains(&n.name)
        || symbols.imports.iter().any(|i| {
            i.visible_at(n)
                && (i.alias == *n.name
                    || i.alias == "*"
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
    pub(super) fn statistics(&self, f: &File, n: &Occurrence, i: &Import) -> Option<&'static str> {
        if f.symbols.grammar != Grammar::Python
            || i.module != "statistics"
            || i.conditional
            || n.kind != OccurrenceKind::Reference
            || self.local_statistics
            || f.symbols.uncertain_bindings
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
