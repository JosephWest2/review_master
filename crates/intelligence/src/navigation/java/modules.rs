//! A public type in a different named module also needs a readable module
//! and an exported package. Only a direct dependency proves readability here.
use super::*;

pub(super) struct Descriptor {
    name: String,
    requires: HashSet<String>,
    // An empty target set exports the package to every reader.
    exports: HashMap<String, HashSet<String>>,
}

impl Descriptor {
    pub(super) fn parse(node: Node<'_>, src: &str) -> Option<Self> {
        let path = |node| package_path(node, src).map(Cow::into_owned);
        let name = path(node.child_by_field_name("name")?)?;
        let body = node.child_by_field_name("body")?;
        let mut requires = HashSet::new();
        let mut exports = HashMap::new();
        for item in body.named_children(&mut body.walk()) {
            match item.kind() {
                "requires_module_directive" => {
                    let dependency = path(item.child_by_field_name("module")?)?;
                    // The caller and owner both implicitly read java.base.
                    if dependency != "java.base" {
                        requires.insert(dependency);
                    }
                }
                "exports_module_directive" => {
                    let package = path(item.child_by_field_name("package")?)?;
                    let targets = item
                        .children_by_field_name("modules", &mut item.walk())
                        .map(path)
                        .collect::<Option<_>>()?;
                    if exports.insert(package, targets).is_some() {
                        return None;
                    }
                }
                _ => {}
            }
        }
        Some(Self {
            name,
            requires,
            exports,
        })
    }

    pub(super) fn estimated_bytes(&self) -> usize {
        let names = |names: &HashSet<String>| {
            names.capacity() * size_of::<String>() + names.iter().map(String::len).sum::<usize>()
        };
        size_of::<Self>()
            + self.name.len() * 2
            + names(&self.requires)
            + self.exports.capacity() * size_of::<(String, HashSet<String>)>()
            + self
                .exports
                .iter()
                .map(|(pkg, to)| pkg.len() + names(to))
                .sum::<usize>()
    }
}

// Attach a descriptor to its directory on the snapshot side, never to
// cached symbols. Descendants can be indexed before their module-info.java.
#[derive(Default)]
pub(super) struct Modules {
    roots: HashMap<String, usize>,
    counts: HashMap<String, usize>,
}

impl Modules {
    pub(super) fn insert(&mut self, id: usize, path: &str, symbols: &Symbols) {
        if path.rsplit('/').next() != Some("module-info.java") {
            return;
        }
        self.roots.insert(resolve::directory(path).into(), id);
        if let Some(module) = descriptor(symbols) {
            *self.counts.entry(module.name.clone()).or_default() += 1;
        }
    }

    fn enclosing(&self, file: &File) -> Option<usize> {
        let mut dir = resolve::directory(&file.path);
        loop {
            if let Some(&id) = self.roots.get(dir) {
                return Some(id);
            }
            if dir.is_empty() {
                return None;
            }
            dir = resolve::directory(dir);
        }
    }

    pub(super) fn visible(&self, files: &[File], from: &File, owner: &File) -> bool {
        if self.roots.is_empty() || std::ptr::eq(from, owner) {
            return true;
        }
        let (caller, target) = (self.enclosing(from), self.enclosing(owner));
        if caller == target {
            // Descriptors can live in separate source roots. Two missing
            // descriptors don't establish that the files share a module.
            return caller.is_some();
        }
        let module = |id: usize| descriptor(&files[id].symbols);
        let (Some(caller), Some(target)) = (caller.and_then(module), target.and_then(module))
        else {
            return false;
        };
        self.counts[&caller.name] == 1
            && self.counts[&target.name] == 1
            && from.symbols.package != owner.symbols.package
            && caller.requires.contains(&target.name)
            // An additional dependency may supply a type at an intermediate
            // package component, even if the whole package is exported.
            && (!owner.symbols.package.contains('.') || caller.requires.len() == 1)
            && target
                .exports
                .get(&owner.symbols.package)
                .is_some_and(|to| to.is_empty() || to.contains(&caller.name))
    }
}

fn descriptor(symbols: &Symbols) -> Option<&Descriptor> {
    symbols.java.as_ref()?.module.as_deref()
}
