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

fn duplicates(reader: &Reader, snapshot: &Snapshot) -> Result<Counts> {
    let mut counts = Counts::new();
    let manifests = ["package.json", "Cargo.toml", "pyproject.toml", "go.mod"];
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
                *counts.entry(key).or_default().entry(version).or_default() += 1;
            }
        }
    }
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
