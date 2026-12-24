//! A global symbol names a package, not its location in the repository.
//! Count manifests by path, even if Git stored the same blob twice or the
//! producer omitted one package entirely.
use super::*;

// Count an inferred version against any version of that manager and name.
// Go and Python can use a Git revision, Cargo can inherit a workspace version.
type Counts = HashMap<String, HashMap<String, usize>>;

fn identity(path: &str, bytes: &[u8]) -> Option<(String, String)> {
    let text = std::str::from_utf8(bytes).ok()?;
    let (manager, package, default) = match path.rsplit('/').next()? {
        "package.json" => ("npm", serde_json::from_str::<Value>(text).ok()?, "HEAD"),
        "Cargo.toml" => {
            let package = toml::from_str::<Value>(text).ok()?["package"].take();
            let inherited = package["version"]["workspace"] == true;
            ("cargo", package, if inherited { "" } else { "0.0.0" })
        }
        "pyproject.toml" => {
            let mut manifest = toml::from_str::<Value>(text).ok()?;
            let table = if manifest["project"]["name"].is_string() {
                "/project"
            } else {
                "/tool/poetry"
            };
            ("python", manifest.pointer_mut(table)?.take(), "")
        }
        "go.mod" => {
            let mut lines = text.lines().map(str::split_whitespace);
            let mut module = lines.find(|line| line.clone().next() == Some("module"))?;
            let name = module.nth(1)?.split("//").next()?.trim_matches('"');
            return Some((format!("gomod {name}"), String::new()));
        }
        _ => return None,
    };
    let name = package["name"].as_str()?.replace(' ', "  ");
    let version = package["version"]
        .as_str()
        .unwrap_or(default)
        .replace(' ', "  ");
    Some((format!("{manager} {name}"), version))
}

/// Pass on the path, name and version of every package saved here.
fn declared(
    reader: &Reader,
    snapshot: &Snapshot,
    manifests: &[&str],
    mut found: impl FnMut(&str, String, String),
) -> Result<()> {
    let mut entries = snapshot
        .files()
        .iter()
        .filter(|(path, _)| manifests.contains(&path.rsplit('/').next().unwrap()))
        .peekable();
    while entries.peek().is_some() {
        let mut paths = Vec::new();
        let mut size = 0;
        while let Some((path, entry)) = entries.peek() {
            if !paths.is_empty() && size + entry.size > reader.budgets().batch_bytes as u64 {
                break;
            }
            size += entry.size;
            paths.push(path.as_str());
            entries.next();
        }
        for (path, bytes) in reader.text_batch(snapshot, &paths)? {
            if let Some((key, version)) = identity(path, &bytes) {
                found(path, key, version);
            }
        }
    }
    Ok(())
}

/// scip-typescript names a file from the closest package.json with a name.
/// These are the directories of those. Where two have one identity, no index
/// answers for their names.
pub(super) struct Directories {
    root: PathBuf,
    /// Where this project's files can have packages installed.
    around: Vec<PathBuf>,
    saved: HashMap<(String, String), Package>,
}

struct Package {
    directory: String,
    /// Installed packages with this name and version that are not a link to
    /// the saved one. An import reads those. Looked up when first needed.
    copies: Option<Vec<PathBuf>>,
}

impl Directories {
    pub(super) fn new(
        reader: &Reader,
        snapshot: &Snapshot,
        root: &Path,
        project: &str,
    ) -> Result<Self> {
        let mut saved = HashMap::new();
        declared(reader, snapshot, &["package.json"], |path, key, version| {
            let directory = path.trim_end_matches("package.json").to_owned();
            let copies = None;
            saved.insert((key, version), Package { directory, copies });
        })?;
        let manifests = snapshot.files().keys();
        let directories = manifests.filter_map(|path| match path.rsplit_once('/') {
            Some((directory, "package.json")) => Some(directory),
            None if path == "package.json" => Some("."),
            _ => None,
        });
        let around = directories.filter(|d| inside(d, project) || inside(project, d));
        Ok(Self {
            root: root.to_owned(),
            around: around.map(|d| root.join(d).join("node_modules")).collect(),
            saved,
        })
    }

    /// The saved file this symbol was declared in. Namespaces can follow
    /// the file in its descriptor.
    pub(super) fn file(
        &mut self,
        snapshot: &Snapshot,
        symbol: &str,
        named: &str,
    ) -> Option<String> {
        let (package, version) = display::identity(symbol)?;
        let key = (package.to_owned(), version.to_owned());
        let Package { directory, copies } = self.saved.get_mut(&key)?;
        let (file, path) = named.match_indices('/').find_map(|(end, _)| {
            let path = format!("{directory}{}", &named[..end]);
            let entry = snapshot.files().get(&path)?;
            matches!(entry.mode, 0o100644 | 0o100755).then_some((&named[..end], path))
        })?;
        let copies = copies.get_or_insert_with(|| {
            let name = package.strip_prefix("npm ").unwrap_or(package);
            let own = self.root.join(&*directory).canonicalize().ok();
            let all = self.around.iter().map(|modules| modules.join(name));
            all.filter(|copy| {
                let manifest = fs::read(copy.join("package.json"));
                manifest.is_ok_and(|m| identity("package.json", &m).as_ref() == Some(&key))
                    && copy.canonicalize().ok() != own
            })
            .collect()
        });
        let installed = copies.iter().any(|copy| copy.join(file).is_file());
        (!installed).then_some(path)
    }
}

fn duplicates(reader: &Reader, snapshot: &Snapshot) -> Result<Counts> {
    let mut counts = Counts::new();
    let manifests = ["package.json", "Cargo.toml", "pyproject.toml", "go.mod"];
    declared(reader, snapshot, &manifests, |_, key, version| {
        *counts.entry(key).or_default().entry(version).or_default() += 1;
    })?;
    counts.retain(|_, versions| {
        versions.values().any(|&n| n > 1) || versions.len() > 1 && versions.contains_key("")
    });
    Ok(counts)
}

// Check each side when its attachments open, including pre-existing indexes.
pub(crate) fn navigation(
    mut all: Vec<Database>,
    reader: &Reader,
    snapshot: &Snapshot,
) -> Vec<Database> {
    if !all.is_empty() {
        let keys = match duplicates(reader, snapshot) {
            Ok(keys) => keys,
            Err(e) => {
                eprintln!("Cannot check saved package manifests. Using the parser: {e:#}");
                return vec![];
            }
        };
        if !keys.is_empty() {
            all.retain_mut(|db| db.reader.get_mut().unwrap().exclude_packages(&keys).is_ok());
        }
    }
    all
}

impl ReaderState {
    fn exclude_packages(&mut self, keys: &Counts) -> rusqlite::Result<()> {
        if !self.conn.table_exists(None, "globals")? {
            return Ok(());
        }
        let mut query = self.conn.prepare("SELECT id,symbol FROM globals")?;
        let mut rows = query.query([])?;
        while let Some(row) = rows.next()? {
            let symbol = row.get_ref(1)?.as_str()?;
            if let Some((key, version)) = display::identity(symbol)
                && let Some(counts) = keys.get(key)
                && counts.get(version).unwrap_or(&0) + counts.get("").unwrap_or(&0) > 1
            {
                self.ambiguous.insert(row.get(0)?);
            }
        }
        Ok(())
    }
}
