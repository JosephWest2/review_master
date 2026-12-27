//! Which packages in the repository Cargo builds a project from.
use super::reads::{INSTALLED, Reads};
use serde_json::Value;
use std::{
    collections::{BTreeSet, HashSet},
    path::{Path, PathBuf},
    process::Stdio,
};
use tokio::process::Command;

#[derive(Clone, Default)]
pub(crate) struct Packages {
    /// Git ignores a manifest or a source here, and Cargo knows whether a
    /// package that matters has it.
    pub asked: bool,
    /// Directories of the workspace members and the packages that path
    /// dependencies lead to.
    pub directories: BTreeSet<PathBuf>,
    /// Directories of the workspaces around those.
    pub workspaces: BTreeSet<PathBuf>,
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
    let mut pending = vec![own];
    while let Some(workspace) = pending.pop() {
        let root = workspace["workspace_root"].as_str().map(real);
        found.workspaces.extend(root);
        let mut dependencies = vec![];
        for package in workspace["packages"].as_array().into_iter().flatten() {
            let manifest = package["manifest_path"].as_str().unwrap_or_default();
            let directory = real(manifest.trim_end_matches("Cargo.toml"));
            found.directories.insert(directory);
            names.insert(["name", "version"].map(|k| package[k].to_string()));
            let all = package["dependencies"].as_array().into_iter().flatten();
            dependencies.extend(all.filter_map(|d| d["path"].as_str().map(str::to_owned)));
        }
        for path in dependencies {
            if !found.directories.insert(real(&path)) {
                continue;
            }
            // If this fails, the lock file has a package that is not in names.
            let manifest = format!("{path}/Cargo.toml");
            let list = [&list[..], &["--manifest-path", &manifest]].concat();
            pending.extend(json(run(&list).await));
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
    let mut complete = json(run(&config).await).is_some_and(|config| {
        let mut replacing = ["patch", "paths", "source"].iter();
        replacing.all(|key| config[key].is_null()) && config["resolver"]["lockfile-path"].is_null()
    });
    // This fails if the lock file is missing or would change.
    let current = ["update", "--workspace", "--offline", "--locked"];
    complete &= run(&current).await.is_some();
    let read = |file: &str| {
        let text = Reads::default().text(&root.join(file), INSTALLED)?;
        toml::from_str::<Value>(&text).ok()
    };
    // The lock file does not say where the replacement is. Cargo takes this
    // from the root alone.
    complete &= read("Cargo.toml").is_some_and(|manifest| manifest["patch"].is_null());
    // Packages from a directory have no source.
    complete &= read("Cargo.lock").is_some_and(|lock| {
        let mut all = lock["package"].as_array().into_iter().flatten();
        all.all(|p| {
            !p["source"].is_null() || names.contains(&["name", "version"].map(|k| p[k].to_string()))
        })
    });
    // Cargo reads what a link leads to, which can be in any other directory.
    // It also looks for a workspace in the directories above a package.
    let directories = found.directories.iter().chain(&found.workspaces);
    let mut read = directories.flat_map(|d| d.ancestors());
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
