//! Find what to index in a saved tree: a directory with a project file and
//! source of that language. Links, ignored files and submodules are not
//! regular saved files, so they never count.
use super::{RECIPES, Recipe};
use rvw_git::Snapshot;
use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};
use std::path::Path;

/// Directories whose projects support other code or are copies of it.
/// Naming one in a build request still builds it.
const SKIPPED: &[&str] = &[
    "node_modules",
    "vendor",
    "third_party",
    "dist",
    "test",
    "tests",
    "__tests__",
    "testdata",
    "fixtures",
    "example",
    "examples",
    "templates",
];

pub(crate) struct Project {
    pub recipe: &'static Recipe,
    /// Relative to the repository, "." for its root.
    pub directory: String,
    /// Saved source files an index of this project should hold.
    pub sources: usize,
    /// The directory whose TypeScript configuration it falls under. A
    /// package.json has none of its own.
    config: Option<String>,
    /// The directory of the Cargo workspace that a package belongs to.
    workspace: Option<String>,
}

/// Whether a file or directory is this directory or below it.
pub(crate) fn inside(path: &str, directory: &str) -> bool {
    directory == "."
        || path
            .strip_prefix(directory)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

/// The name indexes are stored under, however a caller wrote it.
pub(crate) fn spelled(project: &str) -> rvw_core::Result<String> {
    let parts = project.split('/').filter(|p| !matches!(*p, "" | "."));
    let parts: Vec<_> = parts.collect();
    if project.starts_with('/') || parts.contains(&"..") {
        return Err(rvw_core::Error::Invalid(format!(
            "{project:?} is an absolute path or contains \"..\". Give the project's path relative to the repository, or . for its root."
        )));
    }
    Ok(if parts.is_empty() {
        ".".into()
    } else {
        parts.join("/")
    })
}

pub(crate) fn parent(path: &str) -> Option<&str> {
    (path != ".").then(|| path.rsplit_once('/').map_or(".", |(dir, _)| dir))
}

/// Directories with a TypeScript configuration of their own.
pub(crate) struct Configs<'a>(HashSet<&'a str>);

impl<'a> Configs<'a> {
    pub(crate) fn new(snapshot: &'a Snapshot) -> Self {
        let configs = snapshot.files().keys().filter_map(|path| {
            let (dir, name) = path.rsplit_once('/').unwrap_or((".", path));
            matches!(name, "tsconfig.json" | "jsconfig.json").then_some(dir)
        });
        Self(configs.collect())
    }
    /// The one that applies to this directory.
    pub(crate) fn nearest(&self, directory: &str) -> Option<&'a str> {
        std::iter::successors(Some(directory), |d| parent(d)).find_map(|d| self.0.get(d).copied())
    }
}

impl Project {
    pub(crate) fn new(recipe: &'static Recipe, directory: &str) -> Self {
        Self {
            recipe,
            directory: directory.into(),
            sources: 0,
            config: None,
            workspace: None,
        }
    }
    pub(crate) fn key(&self) -> super::Key {
        (self.recipe.language, self.directory.clone())
    }
    /// Whether an index of this project normally holds the other one too.
    /// Go leaves nested modules out. Default TypeScript options would be
    /// wrong for a project with its own.
    pub(crate) fn covers(&self, other: &Self) -> bool {
        self.recipe.language == other.recipe.language
            && self.directory != other.directory
            && inside(&other.directory, &self.directory)
            && match self.recipe.language {
                "go" => false,
                "typescript" => {
                    self.config == other.config || self.config.as_ref() == Some(&self.directory)
                }
                _ => true,
            }
    }
    /// Whether Cargo builds the other one with this workspace only. An index of
    /// its own adds nothing then, whatever else is in its directory.
    pub(crate) fn owns(&self, other: &Self) -> bool {
        self.covers(other) && other.workspace.as_ref() == Some(&self.directory)
    }
    /// Saved source files that this index leaves to the parser and one of the
    /// project's own could hold. That one has the project's configuration, so
    /// it would leave out tests that this excludes or that have another.
    pub(crate) fn missing(
        &self,
        repo: &str,
        snapshot: &Snapshot,
        configs: &Configs,
        index: &crate::scip::Database,
    ) -> usize {
        let excluded = index.built.as_ref().map(|b| &b.resolution.elsewhere);
        let own = |path: &str| {
            self.recipe.language != "typescript"
                || configs.nearest(parent(path).unwrap_or(".")) == self.config.as_deref()
                    && excluded.is_none_or(|e| !e.contains(&Path::new(repo).join(path)))
        };
        let files = snapshot.files().iter();
        files
            .filter(|(path, e)| {
                matches!(e.mode, 0o100644 | 0o100755) && inside(path, &self.directory)
            })
            .filter(|(path, _)| is_source(self.recipe.language, path) && !index.covers(path))
            .filter(|(path, _)| own(path))
            .count()
    }
}

/// Finds the workspace of each Rust package as Cargo does: the closest manifest
/// above that has one and does not exclude it. A package that is not among the
/// members of that is refused, so it has no index either way.
pub(crate) fn workspaces(found: &mut [Project], read: impl Fn(&[String]) -> Vec<Option<Vec<u8>>>) {
    let rust = |p: &&Project| p.recipe.language == "rust";
    let directories: Vec<_> = found.iter().filter(rust).map(|p| &p.directory).collect();
    if directories.len() < 2 {
        return;
    }
    let name = |d: &&String| match d.as_str() {
        "." => "Cargo.toml".into(),
        d => format!("{d}/Cargo.toml"),
    };
    let texts = read(&directories.iter().map(name).collect::<Vec<_>>());
    let manifests: HashMap<_, _> = directories
        .into_iter()
        .zip(texts)
        .filter_map(|(d, text)| {
            let text = String::from_utf8(text?).ok()?;
            Some((d.clone(), toml::from_str::<serde_json::Value>(&text).ok()?))
        })
        .collect();
    for p in found.iter_mut().filter(|p| p.recipe.language == "rust") {
        let Some(own) = manifests.get(&p.directory) else {
            continue;
        };
        if own["workspace"].is_object() || !own["package"]["workspace"].is_null() {
            continue;
        }
        let around = std::iter::successors(parent(&p.directory), |d| parent(d));
        let mut around = around.filter_map(|d| Some((d, &manifests.get(d)?["workspace"])));
        let named = |(directory, workspace): &(&str, &serde_json::Value)| {
            let excluded = workspace["exclude"].as_array().into_iter().flatten();
            let mut excluded = excluded.filter_map(|e| spelled(e.as_str()?).ok());
            let base = if *directory == "." { "" } else { directory };
            workspace.is_object()
                && !excluded
                    .any(|e| inside(&p.directory, format!("{base}/{e}").trim_start_matches('/')))
        };
        p.workspace = around.find(named).map(|(d, _)| d.to_owned());
    }
}

/// Whether indexes answer for at least half of a project's source, whatever
/// language and directory they are stored under.
pub(crate) fn answered(
    project: &Project,
    found: &[Project],
    snapshot: &Snapshot,
    indexes: &[&crate::scip::Database],
) -> bool {
    if indexes.is_empty() {
        return false;
    }
    let language = project.recipe.language;
    let apart: Vec<_> = found
        .iter()
        .filter(|p| p.recipe.language == language && p.directory != project.directory)
        .filter(|p| inside(&p.directory, &project.directory) && !project.covers(p))
        .collect();
    let prefix = match project.directory.as_str() {
        "." => String::new(),
        directory => format!("{directory}/"),
    };
    let held = snapshot
        .files()
        .range(prefix.clone()..)
        .map(|(path, _)| path)
        .take_while(|path| path.starts_with(&prefix))
        .filter(|path| is_source(language, path))
        .filter(|path| !apart.iter().any(|p| inside(path, &p.directory)))
        .filter(|path| crate::scip::owner(indexes, path).is_some())
        .count();
    held > 0 && held * 2 >= project.sources
}

/// Whether a path is in a directory for code of others or for build output.
pub(super) fn copied(path: &str) -> bool {
    let mut parts = path.split('/');
    parts.any(|p| matches!(p, "node_modules" | "vendor" | "third_party" | "dist"))
}

/// The saved source files of a project, from its directory.
pub(super) fn sources(snapshot: &Snapshot, language: &str, directory: &str) -> Vec<String> {
    let files = snapshot.files().iter();
    files
        .filter(|(path, e)| matches!(e.mode, 0o100644 | 0o100755) && is_source(language, path))
        .filter_map(|(path, _)| match directory {
            "." => Some(path.clone()),
            _ => Some(path.strip_prefix(directory)?.strip_prefix('/')?.into()),
        })
        .collect()
}

fn marks(recipe: &Recipe, name: &str) -> bool {
    let mut markers = recipe.markers.iter();
    markers.any(|m| {
        m.strip_prefix('*')
            .map_or(name == *m, |end| name.ends_with(end))
    })
}

pub(super) fn is_source(language: &str, name: &str) -> bool {
    let Some((_, ext)) = name.rsplit_once('.') else {
        return false;
    };
    match language {
        "rust" => ext == "rs",
        "go" => ext == "go",
        "python" => matches!(ext, "py" | "pyi"),
        "java" => ext == "java",
        "csharp" => ext == "cs",
        _ => matches!(
            ext,
            "js" | "jsx" | "mjs" | "cjs" | "ts" | "tsx" | "mts" | "cts"
        ),
    }
}

/// TypeScript projects below this one that its own index leaves to them.
pub(crate) fn separate(snapshot: &Snapshot, directory: &str) -> Vec<String> {
    let mut found = projects(snapshot, None);
    found.retain(|p| p.recipe.language == "typescript" && inside(&p.directory, directory));
    let outer = Project::new(&super::languages::TYPESCRIPT, directory);
    let outer = found
        .iter()
        .find(|p| p.directory == directory)
        .unwrap_or(&outer);
    found
        .iter()
        .filter(|p| p.directory != directory && !outer.covers(p))
        .map(|p| p.directory.clone())
        .collect()
}

/// Every project with source, largest first. A selected directory counts
/// even if it is skipped otherwise or holds no source.
pub(crate) fn projects(snapshot: &Snapshot, selected: Option<&str>) -> Vec<Project> {
    let mut found: Vec<Project> = vec![];
    let mut at = HashMap::new();
    let files = || {
        let saved = snapshot.files().iter();
        saved.filter(|(_, e)| matches!(e.mode, 0o100644 | 0o100755) && !e.unavailable())
    };
    for (path, _) in files() {
        let name = path.rsplit('/').next().unwrap_or(path);
        let Some(i) = RECIPES.iter().position(|r| marks(r, name)) else {
            continue;
        };
        let directory = parent(path).unwrap_or(".");
        let skipped = |s: &str| s.starts_with('.') || SKIPPED.contains(&s);
        if selected.map_or_else(
            || directory != "." && directory.split('/').any(skipped),
            |s| s != directory,
        ) {
            continue;
        }
        at.entry((i, directory)).or_insert_with(|| {
            found.push(Project::new(&RECIPES[i], directory));
            found.len() - 1
        });
    }
    let configs = Configs::new(snapshot);
    for p in &mut found {
        if p.recipe.language == "typescript" {
            p.config = configs.nearest(&p.directory).map(str::to_owned);
        }
    }
    for (path, _) in files() {
        let Some(i) = RECIPES.iter().position(|r| is_source(r.language, path)) else {
            continue;
        };
        let mut nearest = None;
        let mut directory = path.as_str();
        while let Some(up) = parent(directory) {
            directory = up;
            if let Some(&index) = at.get(&(i, directory)) {
                let nearest = *nearest.get_or_insert(index);
                if nearest == index || found[index].covers(&found[nearest]) {
                    found[index].sources += 1;
                }
            }
        }
    }
    found.retain(|p| p.sources > 0 || selected.is_some());
    let order = |p: &Project| RECIPES.iter().position(|r| r.language == p.recipe.language);
    found.sort_by_cached_key(|p| (Reverse(p.sources), p.directory.clone(), order(p)));
    found
}
