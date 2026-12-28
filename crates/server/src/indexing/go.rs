//! Whether the modules that go.mod names are downloaded. The build fetches
//! nothing, so this says it before one fails.
use super::reads::{MANIFEST, Reads};
use std::{
    ffi::OsString,
    path::{Path, PathBuf},
};

/// Where the go command with these variables keeps modules.
pub(super) fn cache(get: impl Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    let get = |name: &str| get(name).filter(|v| !v.is_empty());
    let home = get("HOME").map(PathBuf::from);
    let config = get("XDG_CONFIG_HOME").map(PathBuf::from);
    let config = home.as_ref().map(|home| match std::env::consts::OS {
        "macos" => home.join("Library/Application Support"),
        _ => config.unwrap_or_else(|| home.join(".config")),
    });
    let file = get("GOENV").map(PathBuf::from);
    let file = file.or_else(|| Some(config?.join("go/env")));
    let saved = file.and_then(|f| Reads::default().text(&f, MANIFEST));
    let saved = saved.unwrap_or_default();
    // go env -w writes there what the environment does not say.
    let setting = |name: &str| {
        let mut lines = saved.lines().filter_map(|l| l.split_once('='));
        get(name).or_else(|| Some(lines.find(|(k, _)| *k == name)?.1.into()))
    };
    setting("GOMODCACHE").map(PathBuf::from).or_else(|| {
        let path = setting("GOPATH");
        let first = path.and_then(|p| std::env::split_paths(&p).next());
        Some(first.or_else(|| Some(home?.join("go")))?.join("pkg/mod"))
    })
}

/// A go.work or a vendor directory brings modules from elsewhere, and an old
/// go.mod can name another version than Go takes. Nothing is said about those.
pub(super) fn lacking(reads: &mut Reads, root: &Path, repo: &Path, cache: &Path) -> Option<String> {
    let mut above = root.ancestors().take_while(|d| d.starts_with(repo));
    if reads.metadata(&root.join("vendor")).is_some()
        || above.any(|d| reads.metadata(&d.join("go.work")).is_some())
    {
        return None;
    }
    let text = reads.text(&root.join("go.mod"), MANIFEST)?;
    let (mut block, mut minor) = ("", 0);
    let (mut required, mut replaced) = (vec![], vec![]);
    for line in text.lines() {
        // One that no package here imports itself may never be needed.
        let (line, note) = line.split_once("//").unwrap_or((line, ""));
        let mut words: Vec<_> = line.split_whitespace().collect();
        if words == [")"] {
            block = "";
            continue;
        }
        // A line on its own starts with the word that a block has above it.
        let mut kind = block;
        if block.is_empty() && !words.is_empty() {
            kind = words.remove(0);
            if words == ["("] {
                block = kind;
                continue;
            }
        }
        match (kind, &words[..]) {
            ("go", [version]) => {
                let minor_of = version.split('.').nth(1);
                minor = minor_of.map_or(0, |v| v.parse().unwrap_or(0));
            }
            ("require", [name, version]) if note.trim() != "indirect" => {
                required.push((*name, *version));
            }
            ("replace", [name, ..]) => replaced.push(*name),
            _ => {}
        }
    }
    required.retain(|(name, _)| !replaced.contains(name));
    let mut missing = false;
    for (name, version) in required {
        // Capitals would be the same file as others on some disks.
        let written = |c: char| match c.is_ascii_uppercase() {
            true => format!("!{}", c.to_ascii_lowercase()),
            false => c.into(),
        };
        let path: String = format!("{name}@{version}").chars().map(written).collect();
        missing |= reads.metadata(&cache.join(path)).is_none();
    }
    (missing && minor >= 17 && reads.over.is_none()).then(|| {
        "go.mod names modules that are not downloaded, and the build fails without the packages it needs from them. Run go mod download in the module's directory, then build the index.".into()
    })
}
