//! Small resolution inputs outside the indexer's exported documents.
use super::*;
use sha2::{Digest, Sha256};
use std::io::{Error, Result};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::Read,
    os::unix::fs::OpenOptionsExt,
};

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub(crate) struct Resolution {
    pub files: BTreeMap<PathBuf, String>,
    pub environment: String,
    #[serde(default)]
    pub settings: Value,
    /// Directories whose own TypeScript configuration was used. Missing in
    /// indexes from before this was recorded.
    #[serde(default)]
    pub configured: Option<BTreeSet<PathBuf>>,
    /// Files in those directories that another configuration was used for.
    #[serde(default)]
    pub elsewhere: BTreeSet<PathBuf>,
    /// Other worktrees in the repository that the indexer read code from.
    #[serde(default)]
    pub worktrees: BTreeSet<String>,
    /// When rust-analyzer had run the build scripts, or else when it started.
    #[serde(skip)]
    pub cargo: cargo::Packages,
    #[serde(skip)]
    pub loaded: Option<std::time::SystemTime>,
}

/// What configs.cjs reports.
#[derive(Default, serde::Deserialize)]
#[serde(default)]
pub(crate) struct Configured {
    pub files: BTreeMap<PathBuf, String>,
    pub configured: BTreeSet<PathBuf>,
    pub elsewhere: BTreeSet<PathBuf>,
}

fn fingerprint(path: &Path) -> Result<String> {
    read_input(path).map_err(|e| Error::other(format!("Invalid resolution input {path:?}. {e}")))
}

fn read_input(path: &Path) -> Result<String> {
    if !path.try_exists()? {
        return Ok(String::new());
    }
    let mut hash = Sha256::new();
    match path.file_name().and_then(|n| n.to_str()) {
        Some("go" | "python" | "python3") => {
            let m = path.metadata()?;
            let real = path.canonicalize()?;
            return Ok(format!("{real:?} {} {:?}", m.len(), m.modified()?));
        }
        Some("node_modules") => {
            // Tools keep a cache there before anything is installed.
            let names = fs::read_dir(path)?.take(2);
            let names = names.map(|e| Ok(e?.file_name()));
            if names.collect::<Result<Vec<_>>>()? == [".cache"] {
                return Ok(String::new());
            }
            hash.update("packages");
        }
        Some("site-packages") => {
            // Distribution directory names include the installed versions.
            let mut entries = fs::read_dir(path)?.collect::<Result<Vec<_>>>()?;
            entries.sort_by_cached_key(|e| e.file_name());
            for entry in entries {
                // Importing a module that is a single file creates this.
                if entry.file_name() == "__pycache__" {
                    continue;
                }
                hash.update(entry.file_name().as_encoded_bytes());
                hash.update([0]);
                if entry.path().extension().is_some_and(|e| e == "pth") {
                    hash.update(fingerprint(&entry.path())?);
                }
            }
        }
        _ => {
            let file = fs::File::options()
                .read(true)
                .custom_flags(libc::O_NONBLOCK)
                .open(path)?;
            if !file.metadata()?.is_file() {
                return Err(Error::other("Expected a file"));
            }
            let n = std::io::copy(&mut file.take((128 << 20) + 1), &mut hash)?;
            if n > 128 << 20 {
                return Err(Error::other("Index input too large"));
            }
        }
    }
    Ok(format!("{:x}", hash.finalize()))
}

/// Fingerprints taken in one pass over the attachments. Projects share
/// lock files, which can be large.
pub(crate) type Seen = BTreeMap<PathBuf, Option<String>>;

type Env = [(String, String)];
/// Whether an index of this language depends on this variable.
fn matters(language: &str, name: &str) -> bool {
    match language {
        // Where modules come from does not change what they are.
        "go" => kept::is(name) && (name.starts_with("GO") || name == "CGO_ENABLED"),
        "python" => name == "VIRTUAL_ENV",
        "java" => ["JAVA", "JDK", "MAVEN", "GRADLE", "ANDROID"]
            .iter()
            .any(|p| name.starts_with(p)),
        "csharp" => matches!(name, "DOTNET_ROOT" | "NUGET_PACKAGES"),
        _ => false,
    }
}

/// Those that it depends on and does not keep.
pub(super) fn unkept(language: &str, env: &Env) -> Vec<String> {
    let given = env.iter().filter(|(_, v)| !v.is_empty());
    let names = given.map(|(k, _)| k);
    names
        .filter(|k| matters(language, k) && !kept::is(k))
        .cloned()
        .collect()
}

pub(super) fn identity(language: &str, env: &Env) -> String {
    let mut vars: Vec<_> = env.iter().filter(|(k, _)| matters(language, k)).collect();
    vars.sort();
    let tool = match language {
        "go" => Some(tool(env)),
        "java" => {
            let found = java::jdks(from(env)).into_iter();
            Some(found.map(|j| j.home).next())
        }
        "csharp" => {
            let found = csharp::dotnets(from(env)).into_iter();
            Some(found.map(|d| d.root).next())
        }
        _ => None,
    };
    blake3::hash(format!("{vars:?}{tool:?}").as_bytes()).to_string()
}

/// The caller's value, or the daemon's where the caller gave none.
pub(super) fn from(env: &Env) -> impl Fn(&str) -> Option<std::ffi::OsString> {
    |name| {
        let given = env.iter().find(|(k, _)| k == name);
        given.map_or_else(|| std::env::var_os(name), |(_, v)| Some(v.into()))
    }
}

fn tool(env: &Env) -> Option<PathBuf> {
    let (_, path) = env.iter().find(|(k, _)| k == "PATH")?;
    build::find("go", &[], path.as_ref())
}

impl Resolution {
    pub(crate) fn record(&mut self, path: PathBuf) -> Result<()> {
        self.files.insert(path.clone(), fingerprint(&path)?);
        Ok(())
    }

    pub(crate) fn capture(
        &mut self,
        repo: &Path,
        root: &Path,
        lang: &str,
        env: &Env,
    ) -> Result<()> {
        self.environment = identity(lang, env);
        let get = |key: &str| env.iter().find(|(k, _)| k == key).map(|(_, v)| v);
        let names = match lang {
            "typescript" => {
                // Bun leaves no marker when it installs the packages later.
                if !languages::installed(&mut Reads::default(), root) {
                    let above = root.ancestors().take_while(|d| d.starts_with(repo));
                    for dir in above {
                        self.record(dir.join("node_modules"))?;
                    }
                }
                "tsconfig.json jsconfig.json package.json package-lock.json npm-shrinkwrap.json
                yarn.lock pnpm-lock.yaml pnpm-workspace.yaml node_modules/.package-lock.json node_modules/.yarn-integrity
                node_modules/.yarn-state.yml node_modules/.modules.yaml .yarn/install-state.gz"
            }
            "python" => {
                self.settings = json!({"VIRTUAL_ENV":get("VIRTUAL_ENV")});
                if let Some(dir) = get("VIRTUAL_ENV").filter(|d| !d.is_empty()) {
                    let dir = root.join(dir);
                    for file in ["pyvenv.cfg", "bin/python", "bin/python3"] {
                        self.record(dir.join(file))?;
                    }
                    for entry in fs::read_dir(dir.join("lib")).and_then(|entries| entries.collect::<Result<Vec<_>>>()).map_err(|e| {
                        Error::other(format!("Cannot read the Python environment at {}. Activate or recreate the project's virtual environment. {e}", dir.display()))
                    })? {
                        if entry.file_name().to_string_lossy().starts_with("python") {
                            self.record(entry.path().join("site-packages"))?;
                        }
                    }
                } else {
                    // Packages that come later make the index out of date.
                    let above = root.ancestors().take_while(|d| d.starts_with(repo));
                    for dir in above {
                        self.record(dir.join(".venv/pyvenv.cfg"))?;
                    }
                }
                "pyproject.toml pyrightconfig.json"
            }
            "go" => {
                if let Some(dir) = tool(env) {
                    self.record(dir.join("go"))?;
                }
                for file in root.ancestors().map(|dir| dir.join("go.work")) {
                    self.record(file.clone())?;
                    if file.exists() {
                        break;
                    }
                }
                "go.mod go.sum vendor/modules.txt"
            }
            "java" => {
                for file in java::settings(from(env)) {
                    self.record(file)?;
                }
                ""
            }
            _ => "",
        };
        // A TypeScript workspace can keep its packages and options above
        // the project.
        let above = if lang == "typescript" { usize::MAX } else { 1 };
        for dir in root
            .ancestors()
            .take(above)
            .take_while(|d| d.starts_with(repo))
        {
            for name in names.split_whitespace() {
                self.record(dir.join(name))?;
            }
        }
        Ok(())
    }

    pub(crate) fn include(&mut self, report: Configured) {
        for (path, hash) in report.files {
            self.files.entry(path).or_insert(hash);
        }
        self.configured = Some(report.configured);
        self.elsewhere = report.elsewhere;
    }

    pub(crate) fn changed(&self, seen: &mut Seen) -> Option<String> {
        self.files
            .iter()
            .find(|(p, h)| {
                if !seen.contains_key(*p) {
                    seen.insert(p.to_path_buf(), fingerprint(p).ok());
                }
                seen[*p].as_ref() != Some(*h)
            })
            .map(|(p, _)| format!("Index out of date. {} changed.", p.display()))
    }
}
