//! A public type in a different named module also needs a readable module
//! and an exported package. Only a direct dependency proves readability here.
use super::*;

pub(super) struct Descriptor {
    name: String,
    requires: HashSet<String>,
    reexports_dependency: bool,
    // An empty target set exports the package to every reader.
    exports: HashMap<String, HashSet<String>>,
}

impl Descriptor {
    pub(super) fn parse(node: Node<'_>, src: &str) -> Option<Self> {
        let path = |node| package_path(node, src).map(Cow::into_owned);
        let name = path(node.child_by_field_name("name")?)?;
        let body = node.child_by_field_name("body")?;
        let mut requires = HashSet::new();
        let mut reexports_dependency = false;
        let mut exports = HashMap::new();
        for item in body.named_children(&mut body.walk()) {
            match item.kind() {
                "requires_module_directive" => {
                    let dependency = path(item.child_by_field_name("module")?)?;
                    // The caller and owner both implicitly read java.base.
                    if dependency != "java.base" {
                        reexports_dependency |= item
                            .children_by_field_name("modifiers", &mut item.walk())
                            .any(|m| &src[m.byte_range()] == "transitive");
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
            reexports_dependency,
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

    // A descriptor above the source root can belong to a different
    // project. Never walk past the file's declared package looking for one.
    fn module<'a>(&self, files: &'a [File], file: &File) -> Option<&'a Descriptor> {
        let mut dir = resolve::directory(&file.path);
        for part in file.symbols.package.rsplit('.') {
            if part.is_empty() || dir.rsplit('/').next()? != part || self.roots.contains_key(dir) {
                return None;
            }
            dir = resolve::directory(dir);
        }
        let module = descriptor(&files[*self.roots.get(dir)?].symbols)?;
        (self.counts[&module.name] == 1).then_some(module)
    }

    pub(super) fn visible(&self, files: &[File], from: &File, owner: &File) -> bool {
        if self.roots.is_empty() || std::ptr::eq(from, owner) {
            return true;
        }
        let (Some(caller), Some(target)) = (self.module(files, from), self.module(files, owner))
        else {
            return false;
        };
        if caller.name == target.name {
            return true;
        }
        from.symbols.package != owner.symbols.package
            && caller.requires.contains(&target.name)
            // An additional dependency may supply a type at an intermediate
            // package component, even if the whole package is exported.
            && (!owner.symbols.package.contains('.')
                || caller.requires.len() == 1 && !target.reexports_dependency)
            && target
                .exports
                .get(&owner.symbols.package)
                .is_some_and(|to| to.is_empty() || to.contains(&caller.name))
    }
}

fn descriptor(symbols: &Symbols) -> Option<&Descriptor> {
    symbols.java.as_ref()?.module.as_deref()
}
