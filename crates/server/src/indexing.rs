//! Indexers fetched on request and the builds that run them. Each language is
//! a recipe: where its indexer comes from, how to run it, what it needs from
//! the machine and how its failures read. Review Master fetches indexers only,
//! never a language's toolchain.
mod build;
pub(crate) mod cargo;
mod copy;
mod csharp;
mod current;
mod install;
mod java;
mod kept;
mod languages;
mod projects;
mod python;
mod reads;
mod resolution;
pub(crate) use projects::{Configs, inside, parent, spelled};
pub(crate) use resolution::{Resolution, Seen};
#[cfg(test)]
mod tests;

pub(crate) use build::{Builds, once};
pub(crate) use current::{BUILD, GAVE_UP, HELD, Watches};
pub(crate) use install::{Transfer, install, installed, remove};
use projects::{Project, answered, projects};
use reads::Reads;
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    path::{Path, PathBuf},
    time::Duration,
};

pub(crate) const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(600);

// A dropped request must not leave its blocking worker free to publish.
struct ExplicitInstall(std::sync::Arc<Transfer>);
impl Drop for ExplicitInstall {
    fn drop(&mut self) {
        self.0.cancel();
    }
}

/// What a build takes from the caller's environment: where toolchains live
/// and how to reach the network for dependencies.
pub const ENVIRONMENT: &[&str] = &[
    "PATH",
    "RUSTUP_HOME",
    "CARGO_HOME",
    "GOARCH",
    "GOOS",
    "GOFLAGS",
    "GOPROXY",
    "GOPRIVATE",
    "GONOPROXY",
    "GONOSUMDB",
    "GOSUMDB",
    "GOINSECURE",
    "GOTOOLCHAIN",
    "GOWORK",
    "GOENV",
    "CGO_ENABLED",
    "GOPATH",
    "GOMODCACHE",
    "GOROOT",
    "GOCACHE",
    "VIRTUAL_ENV",
    "RUSTUP_TOOLCHAIN",
    "JAVA_HOME",
    "JAVA_TOOL_OPTIONS",
    "JDK_JAVA_OPTIONS",
    "MAVEN_ARGS",
    "MAVEN_OPTS",
    "MAVEN_USER_HOME",
    "GRADLE_OPTS",
    "GRADLE_USER_HOME",
    "ANDROID_HOME",
    "ANDROID_SDK_ROOT",
    "XDG_CACHE_HOME",
    "DOTNET_ROOT",
    "DOTNET_CLI_HOME",
    "NUGET_PACKAGES",
    "NUGET_HTTP_CACHE_PATH",
    "VSS_NUGET_EXTERNAL_FEED_ENDPOINTS",
    "HTTP_PROXY",
    "HTTPS_PROXY",
    "NO_PROXY",
    "http_proxy",
    "https_proxy",
    "no_proxy",
    "SSL_CERT_FILE",
    "SSL_CERT_DIR",
];

pub(crate) enum Format {
    /// One gzip-compressed executable.
    Gzip,
    /// A gzip-compressed tar archive holding the executable at `program`.
    TarGz,
    /// The executable itself.
    File,
    /// A NuGet package with the tool at `program`.
    Zip,
    Node(&'static str),
}

/// A program the indexer runs that Review Master does not provide.
pub(crate) struct Need {
    pub program: &'static str,
    /// Directories under the home directory where its installer puts it,
    /// for a daemon started without them on PATH.
    pub homes: &'static [&'static str],
    pub missing: &'static str,
    /// Also reported when a project opens, before anyone has asked for a
    /// build, so it states the need and asks for nothing.
    pub supply: &'static str,
}

/// Text in the indexer's output that names a cause it cannot fix itself.
/// A `*` in it stands for anything in between.
pub(crate) struct Cause {
    pub text: &'static str,
    pub missing: &'static str,
    pub supply: &'static str,
}

pub(crate) struct Recipe {
    pub language: &'static str,
    pub indexer: &'static str,
    /// Any of these in a directory marks a project of this language. One that
    /// begins with a star is the end of a name.
    pub markers: &'static [&'static str],
    pub program: &'static str,
    pub format: Format,
    /// Its build writes beside the sources, so it gets a copy of them.
    pub copy: bool,
    /// Platform names in the release, by Rust's OS and architecture names.
    pub platforms: &'static [(&'static str, &'static str, &'static str)],
    pub args: fn(root: &Path, output: &Path) -> Vec<std::ffi::OsString>,
    /// Output lines that start with one of these report progress.
    pub progress: &'static [&'static str],
    pub needs: &'static [Need],
    /// Checked in order against the indexer's output when it fails.
    pub causes: &'static [Cause],
    /// Output that leaves a usable index with gaps.
    pub warnings: &'static [Cause],
    pub version: &'static str,
    pub url: &'static str,
    pub sha256: &'static [(&'static str, &'static str)],
}

pub(crate) static RECIPES: &[Recipe] = &[
    RUST,
    languages::TYPESCRIPT,
    languages::PYTHON,
    languages::GO,
    java::JAVA,
    csharp::CSHARP,
];

const RUST: Recipe = Recipe {
    language: "rust",
    indexer: "rust-analyzer",
    markers: &["Cargo.toml", "rust-project.json"],
    program: "rust-analyzer",
    format: Format::Gzip,
    copy: false,
    platforms: &[
        ("linux", "x86_64", "x86_64-unknown-linux-gnu"),
        ("linux", "aarch64", "aarch64-unknown-linux-gnu"),
        ("macos", "x86_64", "x86_64-apple-darwin"),
        ("macos", "aarch64", "aarch64-apple-darwin"),
    ],
    args: |root, output| vec!["scip".into(), root.into(), "--output".into(), output.into()],
    progress: &["rust-analyzer: ", "Generating SCIP"],
    needs: &[Need {
        program: "cargo",
        homes: &[".cargo/bin"],
        missing: "cargo, from a Rust toolchain",
        supply: "An index needs cargo, which rustup installs (https://rustup.rs).",
    }],
    causes: &[
        Cause {
            text: "no default is configured",
            missing: "a default Rust toolchain",
            supply: "Run rustup default stable, then build again.",
        },
        Cause {
            text: "is not installed",
            missing: "the Rust toolchain this project pins (rust-toolchain.toml)",
            supply: "Run rustup toolchain install in the repository, then build again.",
        },
        Cause {
            text: "as a dependency of package",
            missing: "the project's dependencies, which cargo could not fetch",
            supply: "Run cargo fetch in the repository with network access, then build again.",
        },
        Cause {
            text: "failed to parse manifest",
            missing: "a Cargo.toml that cargo can read",
            supply: "Fix the manifest error cargo reports, then build again.",
        },
        Cause {
            text: "failed to find any projects",
            missing: "a Cargo workspace at the repository root",
            supply: "Build the index from the directory that holds Cargo.toml.",
        },
    ],
    warnings: &[Cause {
        text: "rust-src",
        missing: "the rust-src component, for definitions in the standard library",
        supply: "Run rustup component add rust-src, then build again.",
    }],
    version: "2026-12-14",
    url: "https://github.com/rust-lang/rust-analyzer/releases/download/{version}/rust-analyzer-{platform}.gz",
    sha256: &[
        (
            "x86_64-unknown-linux-gnu",
            "44c2436c03cc11c5d937bcb6724f7af28ee82912bc8dfd40d93d552b4f683584",
        ),
        (
            "aarch64-unknown-linux-gnu",
            "f09f3e77c07f928b9dc8d56589fb33104f8fe0a4c2a7ea8cf3984d33f3f34058",
        ),
        (
            "x86_64-apple-darwin",
            "558f50537c3852ca9f911c08fbc9252def05aedfa45f9c0ad641e93b4eab04db",
        ),
        (
            "aarch64-apple-darwin",
            "ee92f8dc78d46b0e8929d18da8184f40f6e839c009a7bc1b64a3d4ad00ee9e4f",
        ),
    ],
};

pub(crate) fn recipe(language: &str) -> Option<&'static Recipe> {
    let language = if language == "javascript" {
        "typescript"
    } else {
        language
    };
    RECIPES.iter().find(|r| r.language == language)
}

/// The toolchain that this language needs and that is in none of its usual places,
/// as far as the files on disk show without running one.
fn toolchain(
    language: &str,
    get: impl Fn(&str) -> Option<std::ffi::OsString>,
) -> Option<(&'static str, &'static str)> {
    match language {
        "java" => java::lacks_jdk(get).then_some(java::JDK),
        "csharp" => csharp::dotnets(get).is_empty().then_some(csharp::DOTNET),
        _ => None,
    }
}

/// The language of an index from a producer that is not known.
pub(crate) const PREBUILT: &str = "prebuilt";

/// The language an index is attached under, as replies name it.
pub(crate) fn slot(language: &str) -> rvw_core::Result<&'static str> {
    if language == PREBUILT {
        return Ok(PREBUILT);
    }
    recipe(language)
        .map(|r| r.language)
        .ok_or_else(|| rvw_core::Error::Invalid("Unknown language".into()))
}

impl Recipe {
    pub(crate) fn setting(&self) -> String {
        format!("index.{}", self.language)
    }
    /// The release the settings registry starts from.
    pub(crate) fn release(&self) -> Value {
        let sha256: serde_json::Map<_, _> = self
            .sha256
            .iter()
            .map(|(platform, hash)| (platform.to_string(), json!(hash)))
            .collect();
        let mut release = json!({"version":self.version,"url":self.url,"sha256":sha256});
        if matches!(self.format, Format::Node(_)) {
            release["node"] = languages::node();
            release["packages"] = if self.language == "typescript" {
                serde_json::from_str(include_str!("indexing/typescript.json")).unwrap()
            } else {
                json!({})
            };
        }
        release
    }
    pub(crate) fn platform(&self) -> Option<&'static str> {
        let os = std::env::consts::OS;
        let arch = std::env::consts::ARCH;
        self.platforms
            .iter()
            .find(|(o, a, _)| *o == os && *a == arch)
            .map(|(_, _, name)| *name)
    }
    /// Where each version is unpacked, under the daemon's data directory.
    pub(crate) fn home(&self, data: &Path) -> PathBuf {
        data.join("indexers").join(self.language)
    }
}

/// A setting's release, checked by the registry before it is saved.
pub(crate) fn valid_release(language: &str, v: &Value) -> bool {
    if recipe(language).is_some_and(|r| matches!(r.format, Format::Node(_))) {
        let mut release = v.clone();
        let Some(o) = release.as_object_mut() else {
            return false;
        };
        let Some(node) = o.remove("node") else {
            return false;
        };
        let Some(Value::Object(packages)) = o.remove("packages") else {
            return false;
        };
        return valid_pin(&release)
            && valid_pin(&node)
            && packages.iter().all(|(name, pin)| {
                let part = |s: &str| {
                    !matches!(s, "" | "." | "..")
                        && s.bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b"_-.".contains(&b))
                };
                let safe = match name.split_once('/') {
                    Some((scope, leaf)) => scope.strip_prefix('@').is_some_and(part) && part(leaf),
                    None => part(name),
                };
                safe && valid_pin(pin) && pin["sha256"]["any"].is_string()
            });
    }
    valid_pin(v)
}
fn valid_pin(v: &Value) -> bool {
    let Some(o) = v.as_object() else {
        return false;
    };
    let text = |k: &str| o.get(k).and_then(Value::as_str);
    o.keys()
        .all(|k| matches!(k.as_str(), "version" | "url" | "sha256"))
        && text("version").is_some_and(|s| {
            !s.is_empty()
                && s.len() <= 64
                && s.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
        })
        && text("url").is_some_and(|s| s.starts_with("https://") || s.starts_with("http://"))
        && o.get("sha256").and_then(Value::as_object).is_some_and(|m| {
            m.values().all(|h| {
                h.as_str()
                    .is_some_and(|h| h.len() == 64 && h.bytes().all(|b| b.is_ascii_hexdigit()))
            })
        })
}

/// One entry of list_indexers.
pub(crate) fn describe(recipe: &Recipe, release: &Value, data: &Path) -> Value {
    let version = release["version"].as_str().unwrap_or_default();
    json!({
        "language": recipe.language,
        "indexer": recipe.indexer,
        "version": version,
        "installed": installed(recipe, data, release).is_some(),
        "available": recipe.platform().is_some_and(|p| match recipe.format {
            Format::Node(_) => release["node"]["sha256"][p].is_string() && release["sha256"]["any"].is_string(),
            _=>release["sha256"][p].is_string()
        }),
    })
}

/// The code of a snapshot for each language, to know a later one with the
/// same. Source of the others does not count, and a Rust build may add the
/// lock file itself.
fn codes(snapshot: &rvw_git::Snapshot) -> HashMap<&'static str, String> {
    let hashes = RECIPES.iter().map(|r| (r.language, blake3::Hasher::new()));
    let mut hashes: Vec<_> = hashes.collect();
    for (path, entry) in snapshot.files() {
        if path.ends_with("Cargo.lock") {
            continue;
        }
        let line = format!("{path}\0{} {}\0", entry.mode, entry.id);
        let of = RECIPES
            .iter()
            .find(|r| projects::is_source(r.language, path));
        for (language, hash) in &mut hashes {
            if of.is_none_or(|r| r.language == *language) {
                hash.update(line.as_bytes());
            }
        }
    }
    let hashes = hashes.iter();
    hashes
        .map(|(l, h)| (*l, h.finalize().to_string()))
        .collect()
}

/// The state of a project without a current index while nothing is built, and
/// the reason. An attempt counts for the code that it ran on.
fn standing<'a>(
    row: &'a Value,
    builds: &'a [build::Build],
    earlier: &[(String, String)],
    codes: &HashMap<&str, String>,
) -> (&'static str, Option<&'a str>) {
    let same = |l: &str, p: &str| row["language"] == l && row["project"] == p;
    let mut tried = builds.iter().filter(|b| codes[b.language] == b.code);
    match tried.find(|b| same(b.language, &b.project)) {
        // It says to build again, so this is no reason to wait for a change.
        Some(b)
            if matches!(b.state, "failed" | "cancelled")
                && !b.error.iter().any(|e| e.starts_with(crate::scip::CHANGED)) =>
        {
            (b.state, b.error.as_deref())
        }
        _ if row["state"] == "stale" => ("stale", row["error"].as_str()),
        _ if earlier.iter().any(|(l, p)| same(l, p)) => (
            "stale",
            Some("Index out of date. It was built for another state of the code."),
        ),
        _ => ("not_built", None),
    }
}

/// The languages with source here that an indexer reads.
pub(crate) fn sources(snapshot: &rvw_git::Snapshot) -> Vec<&'static str> {
    let has = |r: &&Recipe| {
        let mut files = snapshot.files().keys();
        files.any(|path| projects::is_source(r.language, path))
    };
    RECIPES.iter().filter(has).map(|r| r.language).collect()
}

/// What navigation_status says where a build can help.
const BUILDABLE: [&str; 4] = ["not_built", "stale", "failed", "cancelled"];

/// What the projects without an index lack for a build with these variables.
/// The CLI and MCP server have the caller's toolchain path and Python
/// environment, which may differ from the daemon's. Use the same checks as
/// the build. With `lacks`, the text for a missing program, this also takes
/// the place of the guidance and leaves out what an entry before it says.
pub fn navigation_requirements(
    status: &mut Value,
    repo: &str,
    lacks: Option<&str>,
    get: impl Fn(&str) -> Option<std::ffi::OsString>,
) {
    let mut reads = Reads::default();
    let path = get("PATH").unwrap_or_default();
    let virtual_env = get("VIRTUAL_ENV").filter(|v| !v.is_empty());
    let virtual_env = virtual_env.map(PathBuf::from);
    let mut said = HashSet::new();
    for entry in status.as_array_mut().into_iter().flatten() {
        let buildable = match lacks {
            Some(_) => BUILDABLE.iter().any(|s| entry["state"] == *s),
            None => true,
        };
        if buildable
            && let Some(language) = entry["language"].as_str()
            && let Some(project) = entry["project"].as_str()
        {
            let repo = Path::new(entry["repo"].as_str().unwrap_or(repo));
            let root = repo.join(project);
            // The same words as the warning on the finished index.
            let own = virtual_env.clone();
            let own = own.or_else(|| python::nearby(&mut reads, &root, repo));
            let own = own.as_ref().map(|v| v.to_string_lossy());
            if let Some(warning) =
                languages::lacking(&mut reads, language, &root, repo, own.as_deref())
            {
                // Another can be there about the projects inside it.
                let inside = entry["warnings"].take();
                let inside = inside.as_array().into_iter().flatten().cloned();
                entry["warnings"] = [json!(warning)].into_iter().chain(inside).collect();
            }
        }
        if buildable
            && let Some(recipe) = entry["language"].as_str().and_then(recipe)
            && let Some((missing, supply)) = recipe
                .needs
                .iter()
                .find(|n| build::find(n.program, n.homes, &path).is_none())
                .map(|n| (n.missing, n.supply))
                .or_else(|| toolchain(recipe.language, &get))
        {
            if let Some(text) = lacks {
                let text = text.replace("{missing}", missing);
                entry["guidance"] = json!(text.replace("{supply}", supply).trim());
            } else {
                entry["missing"] = json!(missing);
                entry["supply"] = json!(supply);
            }
        }
        let text = entry["guidance"].as_str().map(str::to_owned);
        if text.is_some_and(|t| t.is_empty() || !said.insert(t)) {
            entry.as_object_mut().unwrap().remove("guidance");
        }
    }
    say_once(status.as_array_mut().into_iter().flatten().collect());
}

/// A project's directory in a sentence.
fn place(project: &str) -> &str {
    match project {
        "." => "the repository root",
        directory => directory,
    }
}

/// A warning about several projects goes with the first and names the others.
fn say_once(mut entries: Vec<&mut Value>) {
    let mut first: HashMap<_, (usize, usize)> = HashMap::new();
    let mut others: HashMap<_, Vec<String>> = HashMap::new();
    for (i, entry) in entries.iter_mut().enumerate() {
        let repo = entry["repo"].clone().to_string();
        let project = place(entry["project"].as_str().unwrap_or_default()).to_owned();
        let Some(warnings) = entry.get_mut("warnings").and_then(Value::as_array_mut) else {
            continue;
        };
        let mut place = 0;
        warnings.retain(|warning| {
            let said = (repo.clone(), warning.to_string());
            if first.contains_key(&said) {
                others.entry(said).or_default().push(project.clone());
                return false;
            }
            first.insert(said, (i, place));
            place += 1;
            true
        });
        if warnings.is_empty() {
            entry.as_object_mut().unwrap().remove("warnings");
        }
    }
    for (said, projects) in others {
        let (i, place) = first[&said];
        let warning = &mut entries[i]["warnings"][place];
        let text = warning.as_str().unwrap_or_default();
        *warning = json!(format!("{text} The same for {}.", projects.join(", ")));
    }
}

/// A file that an installed package brought.
pub(crate) fn manifest(path: &Path) -> Option<Vec<u8>> {
    Reads::default().read(path, reads::INSTALLED)
}

fn python_environment(environment: &[(String, String)]) -> Option<&str> {
    let mut given = environment.iter();
    let active = given.find(|(k, v)| k == "VIRTUAL_ENV" && !v.is_empty());
    active.map(|(_, v)| v.as_str())
}

fn lacking(
    reads: &mut Reads,
    language: &str,
    root: &Path,
    repo: &Path,
    env: &[(String, String)],
) -> Option<String> {
    languages::lacking(reads, language, root, repo, python_environment(env))
}

/// One line for the projects inside this one that lack packages. They can get
/// indexes of their own. Where the outer project has no packages at all, the
/// warning about it is enough for all, as is the one about the Python
/// environment, which they share.
fn lacking_inside(
    reads: &mut Reads,
    repo: &str,
    outer: &Project,
    inside: &[&Project],
) -> Option<String> {
    let repo = Path::new(repo);
    if inside.is_empty() {
        return None;
    }
    let bare = !languages::installed(reads, &repo.join(&outer.directory));
    let mut lacks = |p: &Project| {
        let root = repo.join(&p.directory);
        reads.over = None;
        let lacks = p.recipe.language != "python"
            && languages::packages(reads, p.recipe.language, &root, repo, None).is_some();
        reads.over.take().map_or(Ok(lacks), Err)
    };
    if bare && lacks(outer) == Ok(true) {
        return None;
    }
    let mut names = vec![];
    let mut unread = None;
    for p in inside {
        match lacks(p) {
            Ok(true) => names.push(p.directory.as_str()),
            Ok(false) => {}
            Err(file) => unread = unread.or(Some(file)),
        }
    }
    let unread = unread.map(|file| languages::unread(reads, &file));
    let more = match names.len() {
        0 => return unread,
        n @ 1..=3 => format!("{n}: {}", names.join(", ")),
        n => format!("{n}: {} and {} more", names[..3].join(", "), n - 3),
    };
    let unread = unread.map(|u| format!(" {u}")).unwrap_or_default();
    Some(format!(
        "Projects inside this one with packages that are not installed, {more}. Names from those may be missing there. Install their dependencies with the project's package manager, then build the index.{unread}"
    ))
}

/// A language and a directory name one index of a snapshot.
type Key = (&'static str, String);

struct Request {
    scope: String,
    named: Option<&'static Recipe>,
    project: Option<String>,
    /// From the caller, or else from the last one in this run.
    environment: Vec<(String, String)>,
    /// If it has no caller, the last builds here, for what they were given.
    last: Option<Vec<crate::scip::Built>>,
    owner: String,
    /// Nobody asks now. Only these are built again.
    again: Option<current::Again>,
    settings: crate::settings::Snapshot,
}

impl Request {
    /// The build before this one, if nobody gives an environment now.
    fn before(&self, key: &Key) -> Option<&crate::scip::Built> {
        let mut last = self.last.iter().flatten();
        last.find(|b| b.language == key.0 && b.project == key.1)
    }
    /// What the project in this directory is built with.
    fn given(&self, key: &Key, root: &Path) -> kept::Given {
        if self.last.is_none() {
            return kept::Given {
                environment: self.environment.clone(),
                kept: kept::of(&self.environment),
                gone: vec![],
            };
        }
        let own = self.before(key).filter(|b| !b.owner.is_empty());
        kept::given(own.map(|b| &b.given[..]), &self.environment, root)
    }
}

/// What to build now, and what the limit leaves for another request.
struct Chosen {
    builds: Vec<build::Build>,
    left_out: Vec<Value>,
    /// Projects expected to come with the index of one of these.
    inside: usize,
    budget: usize,
}

fn index_of<'a>(
    all: &'a [crate::scip::Database],
    project: &Project,
) -> Option<&'a crate::scip::Database> {
    all.iter()
        .find(|db| db.language == project.recipe.language && db.project() == project.directory)
}

/// Whether an enclosing project answers for this one: its index holds most
/// of the files here, or it has yet to be tried.
fn covered(
    project: &Project,
    found: &[Project],
    current: &[Option<&crate::scip::Database>],
    failed: &HashMap<Key, u64>,
) -> bool {
    found.iter().zip(current).any(|(outer, db)| {
        outer.covers(project)
            && match db {
                // It holds something of each member of its workspace.
                Some(db) => match db.holds(&project.directory) {
                    0 => false,
                    held => held * 2 >= project.sources || outer.owns(project),
                },
                None => !failed.contains_key(&outer.key()) || outer.owns(project),
            }
    })
}

/// Projects this index answers for, but that an index of their own could
/// answer for in at least a tenth more of their files.
fn partly_covered(
    repo: &str,
    snapshot: &rvw_git::Snapshot,
    outer: &Project,
    db: &crate::scip::Database,
    found: &[Project],
    current: &[Option<&crate::scip::Database>],
) -> Vec<Value> {
    let configs = Configs::new(snapshot);
    let without = found.iter().zip(current).filter(|(_, db)| db.is_none());
    without
        .filter(|(p, _)| outer.covers(p) && !outer.owns(p))
        .map(|(p, _)| (p, db.holds(&p.directory)))
        .filter(|(p, held)| held * 2 >= p.sources && held * 10 < p.sources * 9)
        .map(|(p, held)| (p, held, held + p.missing(repo, snapshot, &configs, db)))
        .filter(|(_, held, all)| held * 10 < all * 9)
        .map(|(p, held, all)| json!({"project":p.directory,"files":held,"of":all}))
        .collect()
}

/// For each index, how many files of its project no index answers for, of how
/// many, and where those are. Installed and vendored code does not count. A
/// file belongs to the closest project listed. The `members` of a Cargo workspace
/// that are mostly data for tests do not count either.
fn unanswered(
    snapshot: &rvw_git::Snapshot,
    entries: &[Value],
    usable: &[&crate::scip::Database],
    members: &HashSet<&str>,
) -> Vec<Option<(usize, usize, String)>> {
    let key = |e: &Value| {
        Some((
            recipe(e["language"].as_str()?)?.language,
            e["project"].as_str()?.to_owned(),
        ))
    };
    let rows: HashMap<_, _> = entries
        .iter()
        .enumerate()
        .filter_map(|(i, e)| Some((key(e)?, i)))
        .collect();
    let mut left = vec![vec![]; entries.len()];
    // By project and directory: its source files, and those left out.
    let mut within: HashMap<(usize, &str), [usize; 2]> = HashMap::new();
    for (path, entry) in snapshot.files() {
        let of = RECIPES
            .iter()
            .find(|r| projects::is_source(r.language, path));
        // Nobody expects an index of what is only kept here.
        let own = matches!(entry.mode, 0o100644 | 0o100755) && !projects::copied(path);
        let Some(of) = of.filter(|_| own) else {
            continue;
        };
        let above = || std::iter::successors(parent(path), |d| parent(d));
        let row = above().find_map(|d| Some((d, *rows.get(&(of.language, d.to_owned()))?)));
        let Some((project, row)) = row.filter(|(_, row)| entries[*row]["state"] == "attached")
        else {
            continue;
        };
        let mut inner = above().take_while(|d| *d != project);
        if of.language == "rust" && inner.any(|d| members.contains(d)) {
            continue;
        }
        let out = crate::scip::owner(usable, path).is_none();
        if out {
            left[row].push(path);
        }
        for directory in above() {
            let count = within.entry((row, directory)).or_default();
            count[0] += 1;
            count[1] += usize::from(out);
            if directory == project {
                break;
            }
        }
    }
    let describe = |(row, files): (usize, Vec<&String>)| {
        let project = entries[row]["project"].as_str()?;
        let all = within.get(&(row, project))?[0];
        let mut places: HashMap<&str, usize> = HashMap::new();
        for file in &files {
            let above = std::iter::successors(parent(file), |d| parent(d));
            let whole = above.map_while(|d| Some((d, within.get(&(row, d))?)));
            let whole = whole.filter(|(_, [all, out])| all == out).map(|(d, _)| d);
            *places.entry(whole.last().unwrap_or(file)).or_default() += 1;
        }
        let mut places: Vec<_> = places.into_iter().collect();
        places.sort_by_key(|(place, count)| (std::cmp::Reverse(*count), *place));
        let more: usize = places.iter().skip(3).map(|(_, count)| count).sum();
        let named = places.iter().take(3).map(|(place, count)| match count {
            1 => (*place).to_owned(),
            n => format!("{place} ({n})"),
        });
        let mut named = named.collect::<Vec<_>>().join(", ");
        if more > 0 {
            named.push_str(&format!(" and {more} more files"));
        }
        if files.len() < all {
            named.insert_str(0, ": ");
        } else {
            named.clear();
        }
        // The import says why it left a file out, for the first ones.
        let skipped = entries[row]["attached"]["skipped_files"].as_array();
        let skipped = skipped.into_iter().flatten().filter_map(Value::as_str);
        let mut own = skipped.filter(|s| {
            files.iter().any(|f| {
                s.strip_prefix(f.as_str())
                    .is_some_and(|s| s.starts_with(": "))
            })
        });
        let first = own
            .next()
            .map(|s| (s.trim_end_matches('.'), own.count() + 1));
        let config = "The indexer or the project's configuration";
        let why = match first {
            None => format!("{config} leaves them out."),
            Some((first, n)) => {
                let rest = if n < files.len() {
                    format!(" {config} can leave out the rest.")
                } else {
                    String::new()
                };
                format!("Review Master leaves out {n} of them, such as {first}.{rest}")
            }
        };
        (!files.is_empty()).then(|| {
            (
                files.len(),
                all,
                format!(
                    "Source files without precise answers, {} of {all}{named}. {why}",
                    files.len()
                ),
            )
        })
    };
    left.into_iter().enumerate().map(describe).collect()
}

/// Projects without an index that wait for this one's to hold them.
fn waiting_inside<'a>(
    outer: &Project,
    found: &'a [Project],
    current: &[Option<&crate::scip::Database>],
    failed: &HashMap<Key, u64>,
) -> Vec<&'a Project> {
    let missing = || found.iter().zip(current).filter(|(_, db)| db.is_none());
    if failed.contains_key(&outer.key()) || !missing().any(|(p, _)| p.key() == outer.key()) {
        return vec![];
    }
    let missing = missing().map(|(p, _)| p);
    missing.filter(|p| outer.covers(p)).collect()
}

impl crate::Api {
    // Match the snapshot the reader sees, even when the checkout has moved.
    // One that is `fresh` was just captured from the working tree.
    pub(crate) fn navigation_status(
        &self,
        reader: &rvw_git::Reader,
        repo: &str,
        payload: &Value,
        fresh: bool,
    ) -> Value {
        let revision = rvw_core::Revision {
            payload: payload.clone(),
            ..Default::default()
        };
        let Ok((head, base)) = reader.saved(&revision) else {
            return json!([]);
        };
        let mut rows = self.indexes(repo, &head);
        let base = base.filter(|b| b.tree() != head.tree());
        let base = base.map(|b| (self.snapshot_indexes(repo, &b), projects(&b, None)));
        // Whether the base has an index for a project. None if it has no such
        // project. One that is not listed there comes with one around it.
        let there = |row: &Value| {
            let (rows, found) = base.as_ref()?;
            let state = |project: &Value| {
                let same =
                    |r: &&Value| r["language"] == row["language"] && r["project"] == *project;
                let row = rows.iter().find(same)?;
                Some(row["state"] == "attached" || row["answered"] == true)
            };
            state(&row["project"]).or_else(|| {
                let same = |p: &&Project| {
                    row["language"] == p.recipe.language && row["project"] == p.directory
                };
                let own = found.iter().find(same)?;
                let mut around = found.iter().filter(|p| p.covers(own));
                Some(around.any(|p| state(&json!(p.directory)) == Some(true)))
            })
        };
        // Files of the others have precise answers from an index listed here.
        rows.retain(|row| row["answered"] != true);
        let git = reader.is_worktree_root().unwrap_or(false);
        // A build covers the working tree, which can differ from what is shown.
        let shown = fresh || rows.iter().all(|row| row["state"] == "attached") || {
            let now = reader.clone().unsaved().snapshot("WORKTREE");
            now.map_or(true, |now| now.tree() == head.tree())
        };
        let mut builds = self.builds.list(Some(repo)).unwrap_or_default();
        let earlier = crate::scip::built(&self.directory, repo);
        let codes = codes(&head);
        builds.retain(|b| !b.finished() || b.code == codes[b.language]);
        once(&mut builds);
        let indexers = self.indexers();
        let settings = self.settings();
        // One request builds all of them, so all say the same about it.
        let fetches = |i: &Value| {
            i["installed"] != true
                && rows
                    .iter()
                    .any(|r| r["state"] != "attached" && r["language"] == i["language"])
        };
        let [keeps, all] = self.keeps(reader, repo);
        let declined = self.declined(reader);
        let download = match indexers.iter().any(fetches) {
            true => settings.text("guidance.index.download"),
            false => String::new(),
        };
        let entry = |row: &Value| {
            let tool = indexers.iter().find(|i| i["language"] == row["language"]);
            let (state, reason) = match row["state"].as_str() {
                Some("attached") => ("attached", None),
                _ if !git => ("no_git", None),
                _ if !shown => ("other_code", None),
                _ if tool.is_some_and(|t| t["available"] != true) => ("unavailable", None),
                _ if builds.iter().any(|b| !b.finished()) => ("building", None),
                _ => standing(row, &builds, &earlier, &codes),
            };
            // The person's answer decides what there is to say about a build.
            let state = match declined && BUILDABLE.contains(&state) {
                true => "declined",
                false => state,
            };
            let kept = all && state == "not_built" || keeps && state == "stale";
            let kept = kept
                && !self.watches.detached(&self.directory, repo, row)
                && !self.watches.held(repo, row);
            let mut entry = json!({"language":row["language"],"project":row["project"],"tree":head.tree(),"attached":state == "attached","state":state,"settings":row["settings"]});
            let key = match state {
                _ if kept => "guidance.index.kept".into(),
                "not_built" => "guidance.navigation".into(),
                state => format!("guidance.index.{state}"),
            };
            // It can hold all that an indexer printed, with the cause at its end.
            let reason = reason.unwrap_or_default();
            let known = reason.find(" The indexer said: ");
            let start = known.map_or(100, |at| reason[..at].chars().count());
            let mut reason: Vec<char> = reason.chars().collect();
            if reason.len() > start + 300 {
                reason.splice(start..reason.len() - 300, " … ".chars());
            }
            let reason = String::from_iter(reason);
            let text = settings.text(&key).replace("{download}", &download);
            let text = text.replace("{reason}", &reason);
            let mut warnings = vec![];
            if BUILDABLE.contains(&state) && row["inside_warning"].is_string() {
                warnings.push(row["inside_warning"].clone());
            }
            // A few that a project leaves out, such as its settings, are normal.
            let count = |k: &str| row["unanswered"][k].as_u64().unwrap_or(0);
            let files = count("files");
            if files >= 10 && files * 10 >= count("of") {
                warnings.extend(row["warnings"].as_array().and_then(|w| w.last()).cloned());
            }
            if let Some(there) = there(row).filter(|there| *there != (state == "attached")) {
                warnings.push(json!(if there {
                    "This is about the head of the comparison. Its base has an index, so answers are exact there."
                } else {
                    "Only the head of the comparison has this index. Answers in its base are approximate."
                }));
            }
            if !warnings.is_empty() {
                entry["warnings"] = json!(warnings);
            }
            // Another one that failed for the same says it.
            let same =
                |b: &&build::Build| row["language"] == b.language && row["project"] == b.project;
            let own = builds.iter().find(same).filter(|_| state == "failed");
            if !own.is_some_and(|b| b.missing.is_some() && b.supply.is_none()) {
                entry["guidance"] = json!(text.trim());
            }
            entry
        };
        rows.iter().map(entry).collect()
    }

    pub(crate) async fn indexing(
        &self,
        action: crate::operations::Action,
        scope: String,
        v: Value,
    ) -> rvw_core::Result<Value> {
        use crate::operations::Action::*;
        use rvw_core::Error;
        let invalid = |m: String| Error::Invalid(m);
        let settings = self.settings();
        let data = self.directory.clone();
        let named = v["language"].as_str().and_then(recipe);
        let release = |r: &Recipe| settings.value(&r.setting());
        let environment: Vec<_> = v["environment"]
            .as_object()
            .into_iter()
            .flatten()
            .filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_owned())))
            .collect();
        Ok(match action {
            ListIndexers => {
                let repo = (!scope.is_empty()).then_some(scope.as_str());
                let wait = v["wait"].as_u64().or((v["wait"] == true).then_some(60));
                if let Some(seconds) = wait {
                    let limit = Duration::from_secs(seconds.min(60));
                    self.builds.settle(repo, limit).await;
                }
                let indexers = self.indexers();
                let api = self.clone();
                let (builds, parser) = tokio::task::spawn_blocking(move || {
                    let filter = (!scope.is_empty()).then_some(scope.as_str());
                    let mut tried = api.builds.list(filter)?;
                    once(&mut tried);
                    let mut entries: Vec<_> = tried.iter().map(|b| json!(b)).collect();
                    let repos = match filter {
                        Some(repo) => [repo.to_owned()].into(),
                        None => crate::scip::repositories(&data),
                    };
                    let builds = entries.len();
                    let mut parser = vec![];
                    for repo in repos {
                        let path = Path::new(&repo);
                        if path.canonicalize().ok().as_deref() != Some(path) {
                            continue;
                        }
                        let Ok(reader) = api.code.reader(&repo) else {
                            continue;
                        };
                        let Ok(snapshot) = reader.unsaved().snapshot("WORKTREE") else {
                            continue;
                        };
                        let earlier = crate::scip::built(&data, &repo);
                        let codes = codes(&snapshot);
                        let here = tried.iter().filter(|b| b.repo == repo).cloned();
                        let here: Vec<_> = here.collect();
                        for mut row in api.indexes(&repo, &snapshot) {
                            if row["state"] != "attached" {
                                let mut entry = json!({"repo":repo,"language":row["language"],"project":row["project"]});
                                let running = here.iter().find(|b| {
                                    !b.finished()
                                        && row["language"] == b.language
                                        && row["project"] == b.project
                                });
                                entry["state"] = json!(running.map_or_else(
                                    || standing(&row, &here, &earlier, &codes).0,
                                    |b| b.state,
                                ));
                                if row["projects_inside"].is_number() {
                                    entry["projects_inside"] = row["projects_inside"].clone();
                                }
                                if row["inside_warning"].is_string() {
                                    entry["warnings"] = json!([row["inside_warning"]]);
                                }
                                parser.push(entry);
                                // Said there about what a build would do.
                                for key in ["projects_inside", "inside_warning"] {
                                    row.as_object_mut().unwrap().remove(key);
                                }
                            }
                            // A build keeps running after it attaches its index,
                            // until what follows from it is chosen.
                            if row["state"] != "parser"
                                && !entries[..builds].iter().any(|b| b["id"] == row["id"])
                            {
                                entries.push(row)
                            }
                        }
                    }
                    let mut parser = json!(parser);
                    navigation_requirements(&mut parser, "", None, |name| {
                        let given = environment.iter().find(|(k, _)| k == name);
                        // As in a build, all but this can be the daemon's.
                        given.map(|(_, v)| v.into()).or_else(|| {
                            let own = || std::env::var_os(name);
                            (name != "VIRTUAL_ENV").then(own).flatten()
                        })
                    });
                    say_once(entries.iter_mut().collect());
                    Ok::<_, Error>((entries, parser))
                })
                .await
                .map_err(|_| Error::Panic)??;
                json!({"indexers":indexers,"builds":builds,"parser":parser})
            }
            InstallIndexer => {
                let recipe = named.ok_or_else(|| invalid("Unknown language".into()))?;
                let release = release(recipe);
                let request = ExplicitInstall(self.builds.transfer()?);
                let transfer = request.0.clone();
                let program = {
                    let (release, data) = (release.clone(), data.clone());
                    tokio::task::spawn_blocking(move || {
                        install(&transfer, recipe, &release, &data, &environment)
                    })
                    .await
                    .map_err(|_| Error::Panic)?
                    .map_err(|e| invalid(format!("{e:#}")))?
                };
                debug_assert!(program.is_file());
                json!({"indexer":describe(recipe, &release, &data)})
            }
            RemoveIndexer => {
                let recipe = named.ok_or_else(|| invalid("Unknown language".into()))?;
                let removed = remove(recipe, &data).map_err(|e| invalid(format!("{e:#}")))?;
                json!({"language":recipe.language,"removed":removed})
            }
            CancelBuild => match self.builds.cancel(&scope)? {
                Some(build) => {
                    self.watches.stop(&scope);
                    json!({"build":build})
                }
                None => {
                    return Err(invalid(
                        "No index build is running for this repository. rvw index list, or list_indexers, shows one that finished.".into(),
                    ));
                }
            },
            BuildIndex => {
                let project = v["project"].as_str().map(spelled).transpose()?;
                let owner = self.settings_owner(&scope).await.unwrap_or_default();
                self.watches.asked(&scope, &environment);
                let (last, environment) = match environment.is_empty() {
                    true => (
                        Some(self.built(&scope, &owner)),
                        self.watches.environment(&scope),
                    ),
                    false => (None, environment),
                };
                let request = Request {
                    scope: scope.clone(),
                    named,
                    project,
                    environment,
                    last,
                    owner,
                    again: None,
                    settings,
                };
                let (builds, left_out, inside, _) = self.build(request).await?;
                let mut builds: Vec<_> = builds.iter().map(|b| json!(b)).collect();
                say_once(builds.iter_mut().collect());
                let mut answer = json!({"build":builds[0],"builds":builds,"left_out":left_out});
                if inside > 0 {
                    answer["note"] = json!(format!(
                        "Projects inside these and not named here: {inside}. The outer index normally holds them too. Those it leaves out are built next, within index.max_projects. After that, parser names every project still without an index in rvw index list --repo {}, or list_indexers with that repo.",
                        quoted(&scope)
                    ));
                }
                answer
            }
            _ => unreachable!(),
        })
    }

    pub(crate) fn indexers(&self) -> Vec<Value> {
        let settings = self.settings();
        RECIPES
            .iter()
            .map(|r| describe(r, &settings.value(&r.setting()), &self.directory))
            .collect()
    }

    fn indexes(&self, repo: &str, snapshot: &rvw_git::Snapshot) -> Vec<Value> {
        let entries = self.snapshot_indexes(repo, snapshot);
        if entries.iter().any(|e| e["state"] == "stale") {
            self.viewer.index_changed(repo);
        }
        entries
    }

    fn workspaces(&self, repo: &str, snapshot: &rvw_git::Snapshot, found: &mut [Project]) {
        projects::workspaces(found, |names| {
            let names: Vec<_> = names.iter().map(String::as_str).collect();
            let reader = self.code.reader(repo).ok();
            let saved = reader.and_then(|r| r.contents(snapshot, &names).ok());
            let saved = saved.unwrap_or_else(|| vec![None; names.len()]);
            // A list of indexes keeps no copy of what is not committed.
            let own = |name: &str| std::fs::read(Path::new(repo).join(name)).ok();
            let texts = saved.into_iter().zip(names);
            texts
                .map(|(text, name)| text.map(|t| t.to_vec()).or_else(|| own(name)))
                .collect()
        });
    }

    // The window also reads this in response to an index change. Don't
    // announce stale entries back to the same listener on every read.
    pub(crate) fn snapshot_indexes(&self, repo: &str, snapshot: &rvw_git::Snapshot) -> Vec<Value> {
        let all = crate::scip::Database::all(&self.directory, repo, snapshot, None);
        let mut found = projects(snapshot, None);
        self.workspaces(repo, snapshot, &mut found);
        let failed = self.builds.failed(repo);
        let seen = &mut Seen::default();
        let stale: Vec<_> = all.iter().map(|db| db.changed(repo, seen)).collect();
        let current: Vec<_> = found
            .iter()
            .map(|p| index_of(&all, p).filter(|db| db.changed(repo, seen).is_none()))
            .collect();
        let mut entries: Vec<_> = found
            .iter()
            .filter(|p| index_of(&all, p).is_none() && !covered(p, &found, &current, &failed))
            .map(|p| json!({"language":p.recipe.language,"project":p.directory,"state":"parser"}))
            .collect();
        let usable: Vec<_> = all
            .iter()
            .zip(&stale)
            .filter_map(|(db, stale)| stale.is_none().then_some(db))
            .collect();
        let answered: Vec<_> = found
            .iter()
            .zip(&current)
            .filter(|(p, db)| db.is_none() && answered(p, &found, snapshot, &usable))
            .map(|(p, _)| p.key())
            .collect();
        let partly: Vec<_> = found
            .iter()
            .zip(&current)
            .filter_map(|(p, db)| {
                Some((
                    p.key(),
                    partly_covered(repo, snapshot, p, (*db)?, &found, &current),
                ))
            })
            .filter(|(_, projects)| !projects.is_empty())
            .collect();
        let mut waiting = vec![];
        let mut reads = Reads::default();
        for p in &found {
            if index_of(&all, p).is_none() && covered(p, &found, &current, &failed) {
                continue;
            }
            let inside = waiting_inside(p, &found, &current, &failed);
            if !inside.is_empty() {
                waiting.push((
                    p.key(),
                    inside.len(),
                    lacking_inside(&mut reads, repo, p, &inside),
                ));
            }
        }
        entries.extend(
            all.iter()
                .zip(stale)
                .map(|(db, stale)| self.describe_index(repo, snapshot, db, stale)),
        );
        for entry in &mut entries {
            let same = |(language, project): &Key| {
                entry["language"] == *language && entry["project"] == *project
            };
            let partly = partly.iter().find(|(key, _)| same(key));
            let waiting = waiting.iter().find(|(key, ..)| same(key));
            if answered.iter().any(same) {
                entry["answered"] = json!(true);
            }
            if let Some((_, projects)) = partly {
                entry["partly_covered"] = json!(projects);
            }
            if let Some((_, count, warning)) = waiting {
                entry["projects_inside"] = json!(count);
                if let Some(warning) = warning {
                    entry["inside_warning"] = json!(warning);
                }
            }
        }
        let mostly_data = |p: &&Project| {
            let mut outer = found.iter().zip(&current);
            outer.any(|(outer, db)| {
                outer.owns(p) && db.is_some_and(|db| db.holds(&p.directory) * 2 < p.sources)
            })
        };
        let members = found.iter().filter(mostly_data);
        let members = members.map(|p| p.directory.as_str()).collect();
        let without = unanswered(snapshot, &entries, &usable, &members);
        for (entry, without) in entries.iter_mut().zip(without) {
            if let Some((files, of, text)) = without {
                entry["unanswered"] = json!({"files":files,"of":of});
                let mut warnings = entry["warnings"].take();
                match warnings.as_array_mut() {
                    Some(all) => all.push(json!(text)),
                    None => warnings = json!([text]),
                }
                entry["warnings"] = warnings;
            }
        }
        entries.sort_by_cached_key(|e| {
            let language = RECIPES.iter().position(|r| e["language"] == r.language);
            let project = e["project"].as_str().unwrap_or_default().to_owned();
            (language.unwrap_or(RECIPES.len()), project)
        });
        entries
    }

    fn describe_index(
        &self,
        repo: &str,
        snapshot: &rvw_git::Snapshot,
        db: &crate::scip::Database,
        stale: Option<String>,
    ) -> Value {
        let project = db.project().to_owned();
        let report = db
            .report()
            .unwrap_or_else(|| json!({"commit":"WORKTREE","tree":snapshot.tree()}));
        let Some((built, r)) = db.built.as_ref().zip(recipe(&db.language)) else {
            return json!({"repo":repo, "language":db.language,"project":project,"state":"attached", "indexer":report["tool"], "attached":report});
        };
        let mut b = build::Build::new(repo.into(), r, built.version.clone());
        b.project = project;
        b.id = built.id;
        b.seconds = built.seconds;
        b.resolution = built.resolution.clone();
        b.warnings = built.warnings.clone();
        b.attached = Some(report);
        if let Some(reason) = stale {
            b.state = "stale";
            b.error = Some(reason);
        } else {
            b.state = "attached";
        }
        json!(b)
    }

    /// Projects whose last build request reused an index that still answers
    /// for the working tree. The others are forgotten.
    pub(crate) fn reused(
        &self,
        reader: &rvw_git::Reader,
        repo: &str,
    ) -> rvw_core::Result<Vec<Key>> {
        // Read these before the tree. A build can change it and then reuse.
        let results = self.builds.reused(repo)?;
        if results.is_empty() {
            return Ok(vec![]);
        }
        let Ok(snapshot) = reader.clone().unsaved().snapshot("WORKTREE") else {
            return Ok(vec![]);
        };
        let all = crate::scip::Database::all(&self.directory, repo, &snapshot, None);
        let seen = &mut Seen::default();
        let (current, obsolete): (Vec<_>, Vec<_>) = results.into_iter().partition(|b| {
            all.iter().any(|db| {
                db.built.as_ref().map(|built| built.id) == b.reuses
                    && db.changed(repo, seen).is_none()
            })
        });
        self.builds.retire(&obsolete);
        Ok(current.iter().map(build::Build::key).collect())
    }

    /// Choose from the working tree as it is now. Projects a request has
    /// settled are not tried again. The first choice has settled none.
    fn choose(
        &self,
        reader: &rvw_git::Reader,
        request: &Request,
        mut budget: usize,
        settled: Option<&HashSet<Key>>,
    ) -> anyhow::Result<Chosen> {
        let Request { scope, named, .. } = request;
        let snapshot = reader.snapshot("WORKTREE")?;
        let selected = request.project.as_deref();
        if let Some(directory) = selected.filter(|p| *p != ".") {
            let prefix = format!("{directory}/");
            anyhow::ensure!(
                snapshot.files().keys().any(|f| f.starts_with(&prefix)),
                "{} is not a directory in the saved tree. Give a path relative to the repository.",
                rvw_core::quoted(directory)
            );
        }
        let mut found = projects(&snapshot, selected);
        self.workspaces(scope, &snapshot, &mut found);
        found.retain(|p| named.is_none_or(|r| r.language == p.recipe.language));
        if let Some(recipe) = named.filter(|_| found.is_empty()) {
            found.push(Project::new(recipe, selected.unwrap_or(".")));
        }
        // Rust may create Cargo.lock, so it goes before the others. What
        // failed goes after what has not had its turn, longest ago first,
        // unless it lacked something that the person may have supplied.
        let mut failed = self.builds.failed(scope);
        let first = self.builds.first(scope);
        found.sort_by_cached_key(|p| {
            let key = p.key();
            let turn = failed.get(&key).copied();
            (!first.contains(&key), turn, p.recipe.language != "rust")
        });
        // What is inside those that go first waits for them, as if they had not failed.
        if request.again.is_none() {
            failed.retain(|key, _| !first.contains(key));
        }
        // The last job of a request is settled before its failure is listed.
        failed.extend(settled.into_iter().flatten().map(|k| (k.clone(), 0)));
        let all = crate::scip::Database::all(&self.directory, scope, &snapshot, None);
        let seen = &mut Seen::default();
        let current: Vec<_> = found
            .iter()
            .map(|p| index_of(&all, p).filter(|db| db.changed(scope, seen).is_none()))
            .collect();
        let codes = codes(&snapshot);
        let mut builds = vec![];
        let mut left_out = vec![];
        let mut inside = 0;
        let mut reads = Reads::default();
        // Decide reuse on the tree a Rust build leaves behind.
        let mut defer = false;
        for (p, db) in found.iter().zip(&current) {
            let mut around = found.iter().zip(&current);
            if around.any(|(outer, db)| db.is_some() && outer.covers(p))
                && covered(p, &found, &current, &failed)
            {
                self.builds.repaired(scope, &p.key());
            }
            if settled.is_some_and(|s| {
                db.is_some() || s.contains(&p.key()) || self.builds.detached(scope, &p.key())
            }) || request.again.as_ref().is_some_and(|a| a.skips(&p.key()))
                || covered(p, &found, &current, &failed)
            {
                continue;
            }
            // What was built before does not count again.
            let before = request.again.as_ref();
            let before = before.is_some_and(|a| a.built.contains(&p.key()));
            let within = waiting_inside(p, &found, &current, &failed);
            inside += within.len();
            let release = request.settings.value(&p.recipe.setting());
            let version = release["version"].as_str().unwrap_or_default().into();
            let mut b = build::Build::new(scope.clone(), p.recipe, version);
            b.project.clone_from(&p.directory);
            b.automatic = selected.is_none() && found.iter().any(|outer| outer.covers(p));
            b.code.clone_from(&codes[b.language]);
            b.unasked = request.again.is_some();
            let root = Path::new(scope).join(&p.directory);
            let mut given = request.given(&p.key(), &root);
            let own = &given.environment;
            let env = python::chosen(&mut reads, p.recipe, own, &root, Path::new(scope));
            if python_environment(&env).is_some() {
                given.replaced("VIRTUAL_ENV");
            }
            if request.again.is_some() {
                // It answers for this code, whatever it was built with.
                if db.is_some() {
                    continue;
                }
                if request.before(&p.key()).is_some_and(|b| lost(b, &env)) {
                    self.watches.hold(scope, p.key());
                    continue;
                }
            }
            b.without = given.without(b.language);
            b.given = given.kept;
            b.lacks = lacking(&mut reads, b.language, &root, Path::new(scope), &env);
            if request.again.as_ref().is_some_and(|a| a.vain(&b)) {
                continue;
            }
            b.warnings.extend(b.lacks.clone());
            b.warnings.extend(b.without.clone());
            b.warnings
                .extend(lacking_inside(&mut reads, scope, p, &within));
            let reuse =
                db.and_then(|db| reusable(db, scope, &snapshot, &env, selected.is_some(), false));
            if let Some(built) = reuse.filter(|_| !defer) {
                b.id = built.id;
                b.reuses = Some(built.id);
                b.resolution = built.resolution.clone();
                b.version = built.version.clone();
                b.warnings = built.warnings.clone();
                b.state = "attached";
                b.attached = Some(json!({"commit":"WORKTREE","tree":snapshot.tree()}));
            } else if reuse.is_none() {
                if budget == 0 && !before {
                    left_out.push(json!({"language":p.recipe.language,"project":p.directory}));
                    continue;
                }
                budget -= usize::from(!before);
                b.counted = true;
                defer |= p.recipe.language == "rust";
            }
            b.environment = env;
            builds.push(b);
        }
        Ok(Chosen {
            builds,
            left_out,
            inside,
            budget,
        })
    }

    async fn build(
        &self,
        request: Request,
    ) -> rvw_core::Result<(
        Vec<build::Build>,
        Vec<Value>,
        usize,
        tokio::task::JoinHandle<Vec<build::Build>>,
    )> {
        use rvw_core::Error;
        let request = std::sync::Arc::new(request);
        let choose = {
            let (api, request) = (self.clone(), request.clone());
            move |budget, settled: Option<HashSet<Key>>| {
                let (api, request) = (api.clone(), request.clone());
                tokio::task::spawn_blocking(move || {
                    let reader = api.code.reader(&request.scope)?;
                    let chosen = api.choose(&reader, &request, budget, settled.as_ref())?;
                    anyhow::Ok((reader, chosen))
                })
            }
        };
        let unasked = request.again.is_some();
        let limit = match &request.again {
            Some(again) => again.more,
            None => request.settings.number("index.max_projects"),
        };
        let (reader, chosen) = choose(limit, None)
            .await
            .map_err(|_| Error::Panic)?
            .map_err(|e| Error::Invalid(format!("Cannot read the working tree: {e:#}")))?;
        let Chosen {
            mut builds,
            left_out,
            inside,
            mut budget,
        } = chosen;
        if unasked {
            builds.retain(|b| !b.finished());
        } else if builds.is_empty() {
            let markers: Vec<_> = RECIPES
                .iter()
                .map(|r| format!("{} for {}", r.markers[0], r.language))
                .collect();
            return Err(Error::Invalid(format!(
                "No project with an indexer found in {} (looked for {}). Name a language to build without one.",
                request.project.as_deref().unwrap_or("the saved tree"),
                markers.join(", ")
            )));
        }
        let mut jobs = VecDeque::from(self.builds.start(&mut builds)?);
        if !unasked {
            self.watches.allow(&self.directory, builds.iter());
        }
        // Wake open panels even for builds started outside the window.
        if !jobs.is_empty() || !unasked {
            self.viewer.index_changed(&request.scope);
        }
        let api = self.clone();
        let running = tokio::spawn(async move {
            let settings = &request.settings;
            let mut ended = vec![];
            let mut settled = HashSet::new();
            while let Some((b, cancel)) = jobs.pop_front() {
                let recipe = recipe(b.language).unwrap();
                let (counted, recheck) = (b.counted, b.state == "queued");
                let plan = build::Plan {
                    recheck,
                    allowed: counted || unasked || budget > 0,
                    project: b.project.clone(),
                    named: request.project.is_some(),
                    automatic: b.automatic,
                    reader: reader.clone(),
                    recipe,
                    release: settings.value(&recipe.setting()),
                    data: api.directory.clone(),
                    root: request.scope.clone().into(),
                    environment: b.environment.clone(),
                    given: b.given.clone(),
                    without: b.without.clone(),
                    shell: request.last.is_none(),
                    owner: request.owner.clone(),
                    unasked,
                    fetch: !request.environment.is_empty(),
                    memory: (settings.number("index.memory_mb") as u64) << 20,
                    time: Duration::from_secs(settings.number("index.timeout_minutes") as u64 * 60),
                };
                let attach = |file, inputs| async {
                    api.attach_built(b.repo.clone(), file, inputs)
                        .await
                        .map_err(|e| e.to_string())
                };
                api.builds.turn(b.id, &cancel).await;
                if let Some(again) = &request.again
                    && !(api.wanted(&b, again) && api.owned(&request).await)
                {
                    cancel.cancel();
                }
                let Some(done) = api.builds.attempt(b.id, &cancel, plan, attach).await else {
                    return ended;
                };
                ended.push(done.clone());
                // An index to reuse was out of date after an earlier build.
                if !counted && done.state != "reused" {
                    budget = budget.saturating_sub(1);
                }
                if done.state == "failed" {
                    settled.insert(b.key());
                }
                // An enclosing project may have failed or left projects out,
                // and a build that changes the tree detaches earlier ones.
                // Look again before the last job ends, so waiters see no gap.
                let mut more = vec![];
                if jobs.is_empty()
                    && (budget > 0 || unasked)
                    && request.project.is_none()
                    && done.state != "cancelled"
                    && let Ok(Ok((_, next))) = choose(budget, Some(settled.clone())).await
                {
                    more = next.builds;
                    budget = next.budget;
                }
                jobs.extend(api.builds.finish(done, more));
            }
            if !ended.is_empty() {
                if !unasked {
                    // Also those that made room for others, but none that somebody
                    // detached meanwhile.
                    let detached = |b: &&build::Build| api.builds.detached(&b.repo, &b.key());
                    let allowed = ended.iter().filter(|b| !detached(b));
                    api.watches.allow(&api.directory, allowed);
                }
                let news = api.watches.failures(&api.directory, &request.scope, &ended);
                api.builds.tell(&ended, &news);
                api.viewer.index_changed(&request.scope);
            }
            ended
        });
        Ok((builds, left_out, inside, running))
    }
}

/// A path as one shell word.
fn quoted(path: &str) -> String {
    let plain = |c: char| c.is_ascii_alphanumeric() || "/._-+".contains(c);
    if path.chars().all(plain) {
        return path.into();
    }
    format!("'{}'", path.replace('\'', r"'\''"))
}

fn reusable<'a>(
    db: &'a crate::scip::Database,
    scope: &str,
    snapshot: &rvw_git::Snapshot,
    env: &[(String, String)],
    named: bool,
    unasked: bool,
) -> Option<&'a crate::scip::Built> {
    if unasked {
        let current = db.changed(scope, &mut Seen::default()).is_none();
        return db.built.as_ref().filter(|_| current);
    }
    // One asked for by name answers for all its files, not for a rest.
    let built = db.built.as_ref().filter(|b| !named || !b.automatic)?;
    let language = db.language.as_str();
    ((language == "rust" || built.resolution.environment == resolution::identity(language, env))
        && db.reusable(scope, snapshot))
    .then_some(built)
}

/// Whether a build with these variables could have less than this one had. An index
/// that keeps what it was given is built with that, except for what it only names.
fn lost(before: &crate::scip::Built, env: &[(String, String)]) -> bool {
    if !before.owner.is_empty() {
        let mut named = before.named.iter();
        return named.any(|name| !env.iter().any(|(k, _)| k == name));
    }
    let language = before.language.as_str();
    let had = match language {
        "go" | "java" => true,
        "python" => before.resolution.settings["VIRTUAL_ENV"].is_string(),
        _ => false,
    };
    had && before.resolution.environment != resolution::identity(language, env)
}
