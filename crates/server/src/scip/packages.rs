//! A global symbol names a package, not its location in the repository.
//! Count manifests by path, even if Git stored the same blob twice or the
//! producer omitted one package entirely.
use super::*;
use std::path::Component;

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
    each(reader, snapshot, manifests, |path, bytes| {
        if let Some((key, version)) = identity(path, bytes) {
            found(path, key, version);
        }
    })
}

/// Pass on the path and text of every manifest saved here.
fn each(
    reader: &Reader,
    snapshot: &Snapshot,
    manifests: &[&str],
    mut found: impl FnMut(&str, &[u8]),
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
            found(path, &bytes);
        }
    }
    Ok(())
}

/// scip-typescript names a file from the closest package.json with a name.
/// These are the directories of those. Where two have one identity, no index
/// answers for their names.
pub(super) struct Directories(HashMap<(String, String), Package>);

struct Package {
    directory: String,
    /// Where an import in the project finds this name and version installed,
    /// unless that is a link to the saved package.
    copy: Option<PathBuf>,
}

impl Directories {
    pub(super) fn new(
        reader: &Reader,
        snapshot: &Snapshot,
        root: &Path,
        project: &str,
    ) -> Result<Self> {
        let mut saved = HashMap::new();
        let root = root.canonicalize().unwrap_or_default();
        let project = root.join(project);
        declared(reader, snapshot, &["package.json"], |path, key, version| {
            let directory = path.trim_end_matches("package.json").to_owned();
            // As for an import, the closest going up decides. Files below the
            // project can have others. For those the saved file stays.
            let name = key.strip_prefix("npm ").unwrap_or(&key);
            let mut above = project.ancestors();
            let closest = above.find_map(|d| d.join("node_modules").join(name).canonicalize().ok());
            let key = (key, version);
            let copy = closest.filter(|copy| {
                let manifest = crate::indexing::manifest(&copy.join("package.json"));
                *copy != root.join(&directory)
                    && manifest.is_some_and(|m| identity("package.json", &m).as_ref() == Some(&key))
            });
            saved.insert(key, Package { directory, copy });
        })?;
        Ok(Self(saved))
    }

    /// The saved file this symbol was declared in. Namespaces can follow
    /// the file in its descriptor.
    pub(super) fn file(&self, snapshot: &Snapshot, symbol: &str, named: &str) -> Option<String> {
        let (package, version) = display::identity(symbol)?;
        let key = (package.to_owned(), version.to_owned());
        let Package { directory, copy } = self.0.get(&key)?;
        let (file, path) = named.match_indices('/').find_map(|(end, _)| {
            let path = format!("{directory}{}", &named[..end]);
            let entry = snapshot.files().get(&path)?;
            matches!(entry.mode, 0o100644 | 0o100755).then_some((&named[..end], path))
        })?;
        let installed = copy.as_ref().is_some_and(|copy| copy.join(file).is_file());
        (!installed).then_some(path)
    }
}

/// The whole path of each saved Go module, and how it calls itself. scip-go
/// names one by its path if it takes the place of another by a whole path.
pub(super) fn go_modules(
    root: &Path,
    reader: &Reader,
    snapshot: &Snapshot,
) -> Result<HashMap<String, String>> {
    let mut names = HashMap::new();
    declared(reader, snapshot, &["go.mod"], |path, key, _| {
        let directory = root.join(path);
        let directory = directory.parent().and_then(Path::to_str);
        if let (Some(directory), Some(name)) = (directory, key.strip_prefix("gomod ")) {
            names.insert(directory.replace(' ', "  "), name.to_owned());
        }
    })?;
    Ok(names)
}

/// The directory, the manager with the name, and the version of a package.
type Saved = (String, String, String);

fn saved(reader: &Reader, snapshot: &Snapshot) -> Result<Vec<Saved>> {
    let mut all = vec![];
    let manifests = ["package.json", "Cargo.toml", "pyproject.toml", "go.mod"];
    declared(reader, snapshot, &manifests, |path, key, version| {
        all.push((parent(path).unwrap_or(".").to_owned(), key, version));
    })?;
    Ok(all)
}

fn duplicates(saved: &[Saved]) -> Counts {
    let mut counts = Counts::new();
    for (_, key, version) in saved {
        let versions = counts.entry(key.clone()).or_default();
        *versions.entry(version.clone()).or_default() += 1;
    }
    counts.retain(|_, versions| {
        versions.values().any(|&n| n > 1) || versions.len() > 1 && versions.contains_key("")
    });
    counts
}

/// The saved modules that a Go project reads, with their directories. Only
/// go.mod and the go.work it was built with say so: another module can have the
/// same path, such as a release or a directory outside the repository.
fn modules(
    db: &Database,
    scope: &Path,
    reader: &Reader,
    snapshot: &Snapshot,
    saved: &[Saved],
    tag: &str,
) -> Vec<(String, String)> {
    let module = |file: &Path, to: &str| {
        let mut path = file.parent()?.to_owned();
        for part in Path::new(to).components() {
            match part {
                Component::ParentDir => _ = path.pop(),
                Component::CurDir => {}
                part => path.push(part),
            }
        }
        let path = path.strip_prefix(scope).ok()?.to_str()?;
        let path = if path.is_empty() { "." } else { path };
        let mut modules = saved.iter().filter(|s| s.1.starts_with("gomod "));
        let (directory, name, _) = modules.find(|s| s.0 == path)?;
        Some((name.clone(), directory.clone()))
    };
    let own = match db.project() {
        "." => "go.mod".to_owned(),
        project => format!("{project}/go.mod"),
    };
    let texts = reader.text_batch(snapshot, &[&own]).unwrap_or_default();
    let text = texts.into_values().next().unwrap_or_default();
    let work = db.workspace().map(PathBuf::from);
    let work = work.and_then(|file| Some((fs::read_to_string(&file).ok()?, file)));
    let own = (String::from_utf8_lossy(&text).into_owned(), scope.join(own));
    // Another module can raise the version. Then a release is used, and the code
    // here can have its tag.
    let used = |name: &str, version: &str| {
        let mut all = directives(&own.0).into_iter();
        all.any(|(verb, words)| verb == "require" && words == [name, version])
            && (tag == version || !tag.starts_with('v'))
    };
    let mut found = HashMap::new();
    // A replacement in go.work wins over one in go.mod.
    for (text, file) in work.iter().chain([&own]) {
        let mut read = HashMap::new();
        for (verb, words) in directives(text) {
            match words[..] {
                [to] if verb == "use" => {
                    if let Some(module) = module(file, to) {
                        read.insert(module.0.clone(), Some(module));
                    }
                }
                [name, "=>", to, ..] => {
                    let to = to
                        .starts_with(['.', '/'])
                        .then(|| module(file, to))
                        .flatten();
                    read.entry(format!("gomod {name}")).or_insert(to);
                }
                // One for the version that is used wins over one for any.
                [name, version, "=>", to, ..] if used(name, version) => {
                    let to = to
                        .starts_with(['.', '/'])
                        .then(|| module(file, to))
                        .flatten();
                    read.insert(format!("gomod {name}"), to);
                }
                _ => {}
            }
        }
        for (name, to) in read {
            found.entry(name).or_insert(to);
        }
    }
    // scip-go names a module as it calls itself, not as the path it replaces.
    // That path can stand for something else.
    let sure = |to: &&Option<(String, String)>| {
        let name = to.as_ref().map(|(name, _)| name);
        name.is_some_and(|name| found.get(name).is_none_or(|own| own == *to))
    };
    let sure = found.values().filter(sure);
    sure.flatten().cloned().collect()
}

/// The `vendor` directory that a module is in, with the slash.
pub(super) fn vendor(module: &str) -> Option<&str> {
    let start = module.rfind("vendor/")?;
    let whole = start == 0 || module[..start].ends_with('/');
    whole.then(|| &module[..start + "vendor/".len()])
}

/// The name, version and directory of each release that Go takes from the
/// `vendor` directory of a project or of its workspace.
fn vendored(
    db: &Database,
    scope: &Path,
    reader: &Reader,
    snapshot: &Snapshot,
) -> Vec<(String, String, String)> {
    let project = scope.join(db.project());
    let work = db.workspace().map(Path::new).and_then(Path::parent);
    let above = work.unwrap_or(&project).join("vendor");
    let Some(vendor) = above.strip_prefix(scope).ok().and_then(Path::to_str) else {
        return vec![];
    };
    let vendor = vendor.strip_prefix("./").unwrap_or(vendor);
    let list = format!("{vendor}/modules.txt");
    let texts = reader.text_batch(snapshot, &[&list]).unwrap_or_default();
    let text = texts.into_values().next().unwrap_or_default();
    let text = String::from_utf8_lossy(&text);
    let modules = text.lines().filter_map(|line| {
        let words: Vec<_> = line.strip_prefix("# ")?.split_whitespace().collect();
        let (path, name, version) = match words[..] {
            [path, version] => (path, path, version),
            // One release in place of another, under its own name.
            [path, _, "=>", name, version] => (path, name, version),
            _ => return None,
        };
        let name = format!("gomod {name}");
        Some((name, version.to_owned(), format!("{vendor}/{path}")))
    });
    modules.collect()
}

/// The words of a line up to a comment. One in quotes can have spaces.
fn words(mut line: &str) -> Vec<&str> {
    let mut words = vec![];
    loop {
        line = line.trim_start();
        if line.is_empty() || line.starts_with("//") {
            return words;
        }
        let quoted = line.strip_prefix(['"', '`']);
        let (word, rest) = match quoted {
            Some(text) => text.split_once(['"', '`']).unwrap_or((text, "")),
            None => {
                let ends = [line.find(char::is_whitespace), line.find("//")];
                line.split_at(ends.into_iter().flatten().min().unwrap_or(line.len()))
            }
        };
        words.push(word);
        line = rest;
    }
}

/// Each line of a go.mod or go.work as its verb and words.
fn directives(text: &str) -> Vec<(&str, Vec<&str>)> {
    let mut all = vec![];
    let mut block = "";
    for line in text.lines() {
        let words = words(line);
        match words[..] {
            [verb, "("] => block = verb,
            [")"] => block = "",
            [verb, ..] if block.is_empty() => all.push((verb, words[1..].to_vec())),
            _ => all.push((block, words)),
        }
    }
    all
}

/// The saved packages that a Rust project depends on by path, beside those that
/// its index holds. Another package can have the same name and version, such as
/// a release. One that inherits its version has none here, so it equals no name.
fn crates<'a>(
    db: &Database,
    paths: &HashMap<String, Vec<String>>,
    saved: &'a [Saved],
) -> Vec<&'a Saved> {
    let above = |path: &str| {
        let above = std::iter::successors(parent(path).map(str::to_owned), |d| {
            parent(d).map(str::to_owned)
        });
        let mut above = above.map(|d| if d == "." { String::new() } else { d });
        above.find(|d| paths.contains_key(d))
    };
    let mut pending: Vec<_> = db
        .paths
        .iter()
        .filter_map(|(path, ..)| above(path))
        .collect();
    let mut read = HashSet::new();
    while let Some(directory) = pending.pop() {
        if let Some(more) = paths.get(&directory)
            && read.insert(directory)
        {
            pending.extend(more.iter().cloned());
        }
    }
    let saved = saved.iter().filter(|(directory, name, _)| {
        let directory = if directory == "." { "" } else { directory };
        name.starts_with("cargo ") && read.contains(directory)
    });
    saved.collect()
}

// Check each side when its attachments open, including pre-existing indexes.
pub(crate) fn navigation(
    mut all: Vec<Database>,
    scope: &str,
    reader: &Reader,
    snapshot: &Snapshot,
) -> Vec<Database> {
    if !all.is_empty() {
        let saved = match saved(reader, snapshot) {
            Ok(saved) => saved,
            Err(e) => {
                eprintln!("Cannot check saved package manifests. Using the parser: {e:#}");
                return vec![];
            }
        };
        let keys = duplicates(&saved);
        let mut manifests = vec![];
        if all.iter().any(|db| db.language == "rust") {
            let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).into_owned();
            let add = |path: &str, bytes: &[u8]| manifests.push((path.to_owned(), text(bytes)));
            // Without them nothing is known to be from here.
            let _ = each(reader, snapshot, &["Cargo.toml"], add);
        }
        let manifests = manifests.iter().map(|(path, text)| (&**path, &**text));
        let paths = rvw_intelligence::navigation::by_path(manifests);
        all.retain_mut(|db| {
            let mut packages = HashMap::<_, Vec<_>>::new();
            let mut add = |name: &str, version: &str, directory: &str| {
                let package = packages.entry(name.to_owned()).or_default();
                package.push((version.to_owned(), directory.to_owned()));
            };
            if db.language == "go" {
                let version = db
                    .reader
                    .get_mut()
                    .unwrap()
                    .version(db.built.is_some(), "go");
                // scip-go gives "." to the other modules of a go.work.
                let work = db.workspace().map(|_| ".");
                let tag = version.as_deref().unwrap_or_default();
                let scope = Path::new(scope);
                for (name, directory) in modules(db, scope, reader, snapshot, &saved, tag) {
                    for version in version.as_deref().into_iter().chain(work) {
                        add(&name, version, &directory);
                    }
                }
                for (name, version, directory) in vendored(db, scope, reader, snapshot) {
                    add(&name, &version, &directory);
                }
            } else if db.language == "rust" {
                for (directory, name, version) in crates(db, &paths, &saved) {
                    add(name, version, directory);
                }
            }
            let reader = db.reader.get_mut().unwrap();
            reader.packages = packages;
            keys.is_empty() || reader.exclude_packages(&keys).is_ok()
        });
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
