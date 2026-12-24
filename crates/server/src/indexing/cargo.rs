//! Which packages in the repository Cargo builds a project from.
use serde_json::Value;
use std::{
    collections::{BTreeSet, HashSet},
    path::{Path, PathBuf},
    process::Stdio,
};
use tokio::process::Command;

#[derive(Clone, Default)]
pub(crate) struct Packages {
    /// Git ignores a manifest here, so there is something to find out.
    pub asked: bool,
    /// Directories of the workspace, its members and the packages that path
    /// dependencies lead to.
    pub directories: BTreeSet<PathBuf>,
    /// Cargo reads no manifest of another package in the repository. False
    /// if there can be one, or if that could not be found out.
    pub complete: bool,
}

/// Ask Cargo, without network access and without writing a lock file.
///
/// `cargo metadata` can name every package only once those for all platforms
/// are downloaded, so take the packages in the repository from their
/// manifests and check them against the lock file, which has all of them.
pub(crate) async fn packages(cargo: impl Fn() -> Command) -> Packages {
    let run = async |args: &[&str]| {
        let mut command = cargo();
        // The first keeps rustup from fetching a toolchain. The other allows
        // a stable Cargo to print its configuration.
        command
            .env("RUSTUP_AUTO_INSTALL", "0")
            .env("RUSTC_BOOTSTRAP", "1")
            .args(args)
            .stdin(Stdio::null())
            .kill_on_drop(true);
        let output = command.output().await.ok()?;
        let text = String::from_utf8(output.stdout).ok()?;
        output.status.success().then_some(text)
    };
    let mut found = Packages::default();
    let list = [
        "metadata",
        "--no-deps",
        "--offline",
        "--format-version",
        "1",
    ];
    let json = |text: Option<String>| serde_json::from_str::<Value>(&text?).ok();
    let Some(own) = json(run(&list).await) else {
        return found;
    };
    let root = PathBuf::from(own["workspace_root"].as_str().unwrap_or_default());
    let mut names = HashSet::new();
    let mut complete = true;
    let mut pending = vec![(own, None)];
    while let Some((workspace, only)) = pending.pop() {
        let root = workspace["workspace_root"].as_str().map(real);
        found.directories.extend(root);
        let mut dependencies = vec![];
        for package in workspace["packages"].as_array().into_iter().flatten() {
            let manifest = package["manifest_path"].as_str().unwrap_or_default();
            let directory = real(manifest.trim_end_matches("Cargo.toml"));
            if only.as_ref().is_some_and(|only| *only != directory) {
                continue;
            }
            found.directories.insert(directory);
            names.insert(["name", "version"].map(|k| package[k].to_string()));
            let all = package["dependencies"].as_array().into_iter().flatten();
            dependencies.extend(all.filter_map(|d| d["path"].as_str().map(str::to_owned)));
        }
        for path in dependencies {
            let directory = real(&path);
            if !found.directories.insert(directory.clone()) {
                continue;
            }
            let manifest = format!("{path}/Cargo.toml");
            let list = [&list[..], &["--manifest-path", &manifest]].concat();
            match json(run(&list).await) {
                Some(workspace) => pending.push((workspace, Some(directory))),
                None => complete = false,
            }
        }
    }
    // Configuration can put a directory in the place of any dependency. It
    // can be in files far from here, and only Cargo knows all of those.
    let config = [
        "-Zunstable-options",
        "config",
        "get",
        "--format",
        "json-value",
    ];
    complete &= json(run(&config).await).is_some_and(|config| {
        ["patch", "paths", "source"]
            .iter()
            .all(|k| config[k].is_null())
            && config["resolver"]["lockfile-path"].is_null()
    });
    // This fails if the lock file is missing or would change.
    let current = ["update", "--workspace", "--offline", "--locked"];
    complete &= run(&current).await.is_some();
    let read = |file: &str| {
        let text = std::fs::read_to_string(root.join(file)).ok()?;
        toml::from_str::<Value>(&text).ok()
    };
    // Cargo takes these two from the root alone. The lock file does not say
    // where the replacement is.
    complete &= read("Cargo.toml")
        .is_some_and(|manifest| ["patch", "replace"].iter().all(|k| manifest[k].is_null()));
    // Packages from a directory have no source.
    complete &= read("Cargo.lock").is_some_and(|lock| {
        let mut all = lock["package"].as_array().into_iter().flatten();
        all.all(|p| {
            !p["source"].is_null() || names.contains(&["name", "version"].map(|k| p[k].to_string()))
        })
    });
    // Cargo reads what a link leads to, which can be in any other directory.
    // It also looks for a workspace in the directories above a package.
    let mut read = found.directories.iter().flat_map(|d| d.ancestors());
    complete &= !read.any(|directory| {
        let files = ["Cargo.toml", "Cargo.lock"].map(|file| directory.join(file));
        files.iter().any(|file| file.is_symlink())
    });
    found.complete = complete;
    found
}

fn real(path: &str) -> PathBuf {
    Path::new(path)
        .canonicalize()
        .unwrap_or_else(|_| path.into())
}
