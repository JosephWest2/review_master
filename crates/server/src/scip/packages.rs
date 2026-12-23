//! A global symbol names a package, not its location in the repository.
//! Count manifests by path, even if Git stored the same blob twice or the
//! producer omitted one package entirely.
use super::*;
use std::collections::HashSet;

fn identity(path: &str, bytes: &[u8]) -> Option<String> {
    let text = std::str::from_utf8(bytes).ok()?;
    let (manager, package, default) = match path.rsplit('/').next()? {
        // scip-typescript uses HEAD when only the name is given.
        "package.json" => ("npm", serde_json::from_str::<Value>(text).ok()?, "HEAD"),
        "Cargo.toml" => (
            "cargo",
            toml::from_str::<Value>(text).ok()?["package"].take(),
            ".",
        ),
        "pyproject.toml" => (
            "python",
            toml::from_str::<Value>(text).ok()?["project"].take(),
            ".",
        ),
        "go.mod" => {
            let mut lines = text.lines().map(str::split_whitespace);
            let mut module = lines.find(|line| line.clone().next() == Some("module"))?;
            return Some(format!("gomod {} . ", module.nth(1)?.trim_matches('"')));
        }
        _ => return None,
    };
    let name = package["name"].as_str()?;
    let version = package["version"].as_str().unwrap_or(default);
    let component = |s: &str| {
        if s.is_empty() {
            ".".to_owned()
        } else {
            s.replace(' ', "  ")
        }
    };
    Some(format!(
        "{manager} {} {} ",
        component(name),
        component(version)
    ))
}

fn duplicates(reader: &Reader, snapshot: &Snapshot) -> Result<HashSet<String>> {
    let mut seen = HashSet::new();
    let mut repeated = HashSet::new();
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
            if let Some(key) = identity(path, &bytes)
                && !seen.insert(key.clone())
            {
                repeated.insert(key);
            }
        }
    }
    Ok(repeated)
}

// Check each side when its attachments open, including pre-existing indexes.
pub(crate) fn navigation(
    mut all: Vec<Database>,
    reader: &Reader,
    snapshot: &Snapshot,
) -> Vec<Database> {
    if !all.is_empty() {
        let Ok(keys) = duplicates(reader, snapshot) else {
            return vec![];
        };
        if !keys.is_empty() {
            all.retain_mut(|db| db.reader.get_mut().unwrap().exclude_packages(&keys).is_ok());
        }
    }
    all
}

impl ReaderState {
    fn exclude_packages(&mut self, keys: &HashSet<String>) -> rusqlite::Result<()> {
        if !self.conn.table_exists(None, "globals")? {
            return Ok(());
        }
        let mut query = self.conn.prepare("SELECT id,symbol FROM globals")?;
        let mut rows = query.query([])?;
        while let Some(row) = rows.next()? {
            let symbol = row.get_ref(1)?.as_str()?;
            if let Some(key) = display::identity(symbol)
                && keys.contains(key)
            {
                self.ambiguous.insert(row.get(0)?);
            }
        }
        Ok(())
    }
}
