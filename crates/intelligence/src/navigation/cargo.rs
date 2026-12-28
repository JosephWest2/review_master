//! What navigation reads from `Cargo.toml`: each package's library name and
//! root file, and the crate names its dependency tables give its code. Paths
//! never reach the filesystem. A manifest that does not parse is left out, so
//! its package's imports answer as if no manifest were read.
use super::resolve::directory;
use std::collections::HashMap;

pub(super) struct Manifest {
    library: Option<(String, String)>,
    dependencies: Vec<(String, Dependency)>,
    workspace: Option<HashMap<String, Dependency>>,
}

#[derive(Clone, Default)]
struct Dependency {
    path: Option<String>,
    renamed: bool,
    inherited: bool,
}

/// A package's library (name and root file) and the crates its code can
/// name: the package directory of each, or None for one outside the snapshot.
pub(super) struct Package {
    pub(super) library: Option<(String, String)>,
    pub(super) crates: HashMap<String, Option<String>>,
}

pub(super) fn read(manifest: &str, text: &str) -> Option<Manifest> {
    let table: toml::Table = text.parse().ok()?;
    let dir = directory(manifest);
    fn string(v: Option<&toml::Value>) -> Option<&str> {
        v.and_then(toml::Value::as_str)
    }
    let lib = table.get("lib");
    let library = string(table.get("package").and_then(|p| p.get("name"))).and_then(|name| {
        let path = join(
            dir,
            string(lib.and_then(|l| l.get("path"))).unwrap_or("src/lib.rs"),
        )?;
        let name = string(lib.and_then(|l| l.get("name"))).unwrap_or(name);
        Some((name.replace('-', "_"), path))
    });
    let dependency = |dir: &str, value: &toml::Value| Dependency {
        path: string(value.get("path")).and_then(|p| join(dir, p)),
        renamed: value.get("package").is_some(),
        inherited: value.get("workspace").and_then(toml::Value::as_bool) == Some(true),
    };
    let targets = table.get("target").and_then(toml::Value::as_table);
    let scopes = std::iter::once(&table).chain(
        targets
            .into_iter()
            .flat_map(|t| t.values().filter_map(toml::Value::as_table)),
    );
    let dependencies = scopes
        .flat_map(|scope| {
            ["dependencies", "dev-dependencies", "build-dependencies"]
                .into_iter()
                .filter_map(|key| scope.get(key)?.as_table())
        })
        .flatten()
        .map(|(key, value)| (key.clone(), dependency(dir, value)))
        .collect();
    let workspace = table.get("workspace").map(|w| {
        let deps = w.get("dependencies").and_then(toml::Value::as_table);
        deps.into_iter()
            .flatten()
            .map(|(key, value)| (key.clone(), dependency(dir, value)))
            .collect()
    });
    Some(Manifest {
        library,
        dependencies,
        workspace,
    })
}

/// Name each package's dependencies as its code does: a renamed one by its
/// key, any other by its library's name. A name given to two different
/// crates, or to one outside the snapshot, leads nowhere.
pub(super) fn resolve(manifests: &HashMap<String, Manifest>) -> HashMap<String, Package> {
    let mut packages = HashMap::new();
    for (dir, manifest) in manifests {
        let mut crates = HashMap::new();
        for (key, dependency) in &manifest.dependencies {
            let dependency = if dependency.inherited {
                let mut ancestors = std::iter::successors(Some(dir.as_str()), |d| {
                    (!d.is_empty()).then(|| directory(d))
                });
                let workspace = ancestors.find_map(|d| manifests.get(d)?.workspace.as_ref());
                workspace
                    .and_then(|w| w.get(key))
                    .cloned()
                    .unwrap_or_default()
            } else {
                dependency.clone()
            };
            let target = dependency
                .path
                .filter(|p| manifests.get(p).is_some_and(|m| m.library.is_some()));
            let name = match target.as_ref().and_then(|p| manifests[p].library.as_ref()) {
                Some((name, _)) if !dependency.renamed => name.clone(),
                _ => key.replace('-', "_"),
            };
            let entry = crates.entry(name).or_insert_with(|| target.clone());
            if *entry != target {
                *entry = None;
            }
        }
        let library = manifest.library.clone();
        if library.is_some() || !crates.is_empty() {
            packages.insert(dir.clone(), Package { library, crates });
        }
    }
    packages
}

/// The directories of the packages that each package here depends on by path,
/// from the text of every manifest. "" is the root.
pub fn by_path<'a>(
    manifests: impl Iterator<Item = (&'a str, &'a str)>,
) -> HashMap<String, Vec<String>> {
    let manifests = manifests
        .filter_map(|(path, text)| Some((directory(path).to_owned(), read(path, text)?)))
        .collect();
    let packages = resolve(&manifests).into_iter();
    packages
        .map(|(dir, package)| (dir, package.crates.into_values().flatten().collect()))
        .collect()
}

fn join(dir: &str, path: &str) -> Option<String> {
    let mut parts = dir.split('/').filter(|s| !s.is_empty()).collect::<Vec<_>>();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            s => parts.push(s),
        }
    }
    (!path.starts_with('/')).then(|| parts.join("/"))
}
