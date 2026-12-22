//! Indexers fetched on request and the builds that run them. Each language is
//! a recipe: where its indexer comes from, how to run it, what it needs from
//! the machine and how its failures read. Review Master fetches indexers only,
//! never a language's toolchain.
mod build;
mod install;
#[cfg(test)]
mod tests;

pub(crate) use build::Builds;
pub(crate) use install::{Transfer, install, installed, remove};
use serde_json::{Value, json};
use std::{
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
    "RUSTUP_TOOLCHAIN",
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
    #[cfg_attr(not(test), allow(dead_code))]
    TarGz,
}

/// A program the indexer runs that Review Master does not provide.
pub(crate) struct Need {
    pub program: &'static str,
    /// Directories under the home directory where its installer puts it,
    /// for a daemon started without them on PATH.
    pub homes: &'static [&'static str],
    pub missing: &'static str,
    pub supply: &'static str,
}

/// Text in the indexer's output that names a cause it cannot fix itself.
pub(crate) struct Cause {
    pub text: &'static str,
    pub missing: &'static str,
    pub supply: &'static str,
}

pub(crate) struct Recipe {
    pub language: &'static str,
    pub indexer: &'static str,
    /// Any of these at the repository root marks the language as present.
    pub markers: &'static [&'static str],
    pub program: &'static str,
    pub format: Format,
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

const RUSTUP: &str = "Install Rust with rustup (https://rustup.rs), then build again.";

pub(crate) static RECIPES: &[Recipe] = &[Recipe {
    language: "rust",
    indexer: "rust-analyzer",
    markers: &["Cargo.toml", "rust-project.json"],
    program: "rust-analyzer",
    format: Format::Gzip,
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
        supply: RUSTUP,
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
}];

pub(crate) fn recipe(language: &str) -> Option<&'static Recipe> {
    RECIPES.iter().find(|r| r.language == language)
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
        json!({"version":self.version,"url":self.url,"sha256":sha256})
    }
    pub(crate) fn platform(&self) -> Option<&'static str> {
        let os = std::env::consts::OS;
        let arch = std::env::consts::ARCH;
        self.platforms
            .iter()
            .find(|(o, a, _)| *o == os && *a == arch)
            .map(|(_, _, name)| *name)
    }
    pub(crate) fn present(&self, root: &Path) -> bool {
        self.markers.iter().any(|m| root.join(m).exists())
    }
    /// Where each version is unpacked, under the daemon's data directory.
    pub(crate) fn home(&self, data: &Path) -> PathBuf {
        data.join("indexers").join(self.language)
    }
}

/// A setting's release, checked by the registry before it is saved.
pub(crate) fn valid_release(v: &Value) -> bool {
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
        "available": recipe.platform().is_some_and(|p| release["sha256"].get(p).is_some()),
    })
}

/// The CLI and MCP server have the caller's toolchain path, which may
/// differ from the daemon's. Use the same lookup as the build.
pub fn navigation_requirements(status: &mut Value) {
    let path = std::env::var_os("PATH").unwrap_or_default();
    for entry in status.as_array_mut().into_iter().flatten() {
        if entry["attached"] == false
            && let Some(recipe) = entry["language"].as_str().and_then(recipe)
            && let Some(need) = recipe
                .needs
                .iter()
                .find(|n| build::find(n.program, n.homes, &path).is_none())
        {
            entry["missing"] = json!(need.missing);
            entry["supply"] = json!(need.supply);
        }
    }
}

impl crate::Api {
    // Match the snapshot the reader sees, even when the checkout has moved.
    pub(crate) fn navigation_status(
        &self,
        reader: &rvw_git::Reader,
        repo: &str,
        payload: &Value,
    ) -> Value {
        let mut status = vec![];
        let revision = rvw_core::Revision {
            payload: payload.clone(),
            ..Default::default()
        };
        if let Ok((head, _)) = reader.saved(&revision) {
            for r in RECIPES.iter().filter(|r| {
                r.markers.iter().any(|m| head.files().contains_key(*m))
                    || (payload["head"]["live"] == true && r.present(Path::new(repo)))
            }) {
                let attached = crate::scip::Database::open(&self.directory, repo, &head, None)
                    .is_some_and(|db| db.current(repo));
                let mut entry = json!({"language":r.language,"attached":attached});
                if !attached {
                    entry["guidance"] = self.settings().value("guidance.navigation");
                }
                status.push(entry);
            }
        }
        json!(status)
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
                if v["wait"] == true {
                    self.builds.settle(repo, Duration::from_secs(60)).await;
                }
                let indexers: Vec<_> = RECIPES
                    .iter()
                    .map(|r| describe(r, &release(r), &data))
                    .collect();
                json!({"indexers":indexers,"builds":self.builds.list(repo)?})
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
                Some(build) => json!({"build":build}),
                None => {
                    return Err(invalid(
                        "No index build is running for this repository".into(),
                    ));
                }
            },
            BuildIndex => {
                json!({"build":self.build(scope, named, environment).await?})
            }
            _ => unreachable!(),
        })
    }

    async fn build(
        &self,
        scope: String,
        named: Option<&'static Recipe>,
        environment: Vec<(String, String)>,
    ) -> rvw_core::Result<build::Build> {
        use rvw_core::Error;
        let root = PathBuf::from(&scope);
        let recipe = match named {
            Some(recipe) => recipe,
            None => RECIPES.iter().find(|r| r.present(&root)).ok_or_else(|| {
                let markers: Vec<_> = RECIPES
                    .iter()
                    .map(|r| format!("{} for {}", r.markers[0], r.language))
                    .collect();
                Error::Invalid(format!(
                    "No language with an indexer found at the repository root (looked for {})",
                    markers.join(", ")
                ))
            })?,
        };
        let settings = self.settings();
        let release = settings.value(&recipe.setting());
        let version = release["version"].as_str().unwrap_or_default().to_owned();
        // An index attaches to the working tree as it is when the build ends,
        // since building can add files such as Cargo.lock. One already
        // attached to the tree as it is now is kept.
        let (reader, attached) = {
            let (code, directory, scope) =
                (self.code.clone(), self.directory.clone(), scope.clone());
            tokio::task::spawn_blocking(move || {
                let reader = code.reader(&scope)?;
                let snapshot = reader.snapshot("WORKTREE")?;
                let attached = crate::scip::Database::open(&directory, &scope, &snapshot, None)
                    .filter(|db| db.reusable(&scope))
                    .map(|_| json!({"commit":"WORKTREE","tree":snapshot.tree()}));
                anyhow::Ok((reader, attached))
            })
            .await
            .map_err(|_| Error::Panic)?
            .map_err(|e| Error::Invalid(format!("Cannot read the working tree: {e:#}")))?
        };
        let mut build = build::Build::new(scope.clone(), recipe, version);
        if let Some(attached) = attached {
            build.state = "attached";
            build.progress = "An index is already attached to the working tree as it is".into();
            build.attached = Some(attached);
            self.builds.record(&build)?;
            return Ok(build);
        }
        let (build, cancel) = self.builds.start(build)?;
        let Some(cancel) = cancel else {
            return Ok(build);
        };
        let plan = build::Plan {
            reader,
            recipe,
            release,
            data: self.directory.clone(),
            root,
            environment,
            memory: (settings.number("index.memory_mb") as u64) << 20,
            time: Duration::from_secs(settings.number("index.timeout_minutes") as u64 * 60),
        };
        let api = self.clone();
        let id = build.id;
        tokio::spawn(
            self.builds
                .clone()
                .run(id, cancel, plan, move |file, inputs| async move {
                    api.attach_built(scope, file, inputs)
                        .await
                        .map_err(|e| e.to_string())
                }),
        );
        Ok(build)
    }
}
