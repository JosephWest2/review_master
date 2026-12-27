//! What scip-python does not find for itself: an environment that is not
//! active, its packages without pip, and the name of a project whose
//! pyproject.toml its TOML 0.5 parser rejects.
use super::*;
use std::{collections::BTreeMap, fs};

/// The project's own environment, where uv, Poetry and python -m venv put it.
pub(super) fn nearby(root: &Path, repo: &Path) -> Option<PathBuf> {
    // The root's own project is "."
    let root: PathBuf = root.components().collect();
    root.ancestors()
        .take_while(|d| d.starts_with(repo))
        .map(|d| d.join(".venv"))
        .find(|d| d.join("pyvenv.cfg").is_file() && d.join("bin/python").exists())
}

/// The caller's variables, with the project's environment active unless
/// another one is. The indexer runs its Python, so one that came with the
/// repository's files is not used.
pub(super) fn activated(
    recipe: &Recipe,
    env: &[(String, String)],
    root: &Path,
    repo: &Path,
    snapshot: &rvw_git::Snapshot,
) -> Vec<(String, String)> {
    let mut env = env.to_vec();
    if recipe.language != "python" || python_environment(&env).is_some() {
        return env;
    }
    let Some(own) = nearby(root, repo).filter(|own| {
        let own = own.strip_prefix(repo).unwrap_or(own);
        !snapshot
            .files()
            .keys()
            .any(|f| Path::new(f).starts_with(own))
    }) else {
        return env;
    };
    let given = env.iter().find(|(k, _)| k == "PATH");
    let path = given.map_or_else(
        || std::env::var("PATH").unwrap_or_default(),
        |(_, v)| v.clone(),
    );
    env.retain(|(k, _)| k != "PATH" && k != "VIRTUAL_ENV");
    let bin = own.join("bin");
    env.push(("PATH".into(), format!("{}:{path}", bin.display())));
    env.push(("VIRTUAL_ENV".into(), own.to_string_lossy().into_owned()));
    env
}

/// Names compare without case and with any run of these as one dash.
fn normal(name: &str) -> String {
    let parts = name.split(['-', '_', '.']).filter(|p| !p.is_empty());
    parts.collect::<Vec<_>>().join("-").to_lowercase()
}

/// Each installed distribution by its normal name, as scip-python expects it
/// in --environment. None if pip has to say, such as for packages of the
/// interpreter that the environment also shows.
pub(super) fn packages(environment: &Path) -> Option<BTreeMap<String, Value>> {
    let config = fs::read_to_string(environment.join("pyvenv.cfg")).ok()?;
    let system = |l: &str| l.replace(' ', "") == "include-system-site-packages=true";
    if config.lines().any(system) {
        return None;
    }
    let mut found = BTreeMap::new();
    for lib in fs::read_dir(environment.join("lib")).ok()?.flatten() {
        let site = fs::read_dir(lib.path().join("site-packages"));
        for entry in site.into_iter().flatten().flatten() {
            let path = entry.path();
            if path.extension().is_none_or(|e| e != "dist-info") {
                continue;
            }
            let read = |name| fs::read_to_string(path.join(name)).unwrap_or_default();
            let metadata = read("METADATA");
            let field = |name| metadata.lines().find_map(|l| l.strip_prefix(name));
            let (Some(name), Some(version)) = (field("Name: "), field("Version: ")) else {
                continue;
            };
            let record = read("RECORD");
            let files = record.lines().filter_map(|l| l.split(',').next());
            let files = files
                .filter(|f| (f.ends_with(".py") || f.ends_with(".pyi")) && !f.starts_with(".."));
            found.insert(
                normal(name),
                json!({"name":name,"version":version,"files":files.collect::<Vec<_>>()}),
            );
        }
    }
    Some(found)
}

/// The closest pyproject.toml, if it is valid TOML.
fn pyproject(root: &Path, repo: &Path) -> Option<toml::Table> {
    let mut above = root.ancestors().take_while(|d| d.starts_with(repo));
    let text = above.find_map(|d| fs::read_to_string(d.join("pyproject.toml")).ok())?;
    text.parse().ok()
}

/// The project's name and version for its symbols.
pub(super) fn identity(root: &Path, repo: &Path) -> Vec<String> {
    let table = pyproject(root, repo).unwrap_or_default();
    let poetry = table.get("tool").and_then(|t| t.get("poetry"));
    let mut args = vec![];
    for (flag, key) in [("--project-name", "name"), ("--project-version", "version")] {
        let of = |t: Option<&toml::Value>| Some(t?.get(key)?.as_str()?.to_owned());
        if let Some(value) = of(table.get("project")).or_else(|| of(poetry)) {
            args.push(format!("{flag}={value}"));
        }
    }
    args
}

/// What the indexer missed when it could not parse pyproject.toml. Usually
/// that is nothing: the file is fine and has no settings for it.
pub(super) fn unread(root: &Path, repo: &Path, cause: &Cause) -> Option<String> {
    let Some(table) = pyproject(root, repo) else {
        return Some(format!("Missing {}. {}", cause.missing, cause.supply));
    };
    let tool = table.get("tool")?;
    tool.get("pyright").or_else(|| tool.get("scip"))?;
    Some("scip-python cannot read this pyproject.toml, although it is valid, and did not use its [tool.pyright]. If names are missing because of that, put those settings in pyrightconfig.json and build again.".into())
}

/// How many packages the project names, and how many of them its environment
/// lacks. One with a condition may not be meant for this machine.
fn uninstalled(root: &Path, repo: &Path, environment: &Path) -> Option<(usize, usize)> {
    let installed = packages(environment)?;
    let table = pyproject(root, repo).unwrap_or_default();
    let listed = table.get("project").and_then(|p| p.get("dependencies"));
    let named: Vec<String> = match listed.and_then(|d| d.as_array()) {
        Some(list) => list
            .iter()
            .filter_map(|d| Some(d.as_str()?.to_owned()))
            .collect(),
        None => fs::read_to_string(root.join("requirements.txt"))
            .unwrap_or_default()
            .lines()
            .map(|l| l.split(" #").next().unwrap_or_default().trim().to_owned())
            .filter(|l| l.starts_with(|c: char| c.is_ascii_alphanumeric()) && !l.contains("://"))
            .collect(),
    };
    let named: HashSet<_> = named
        .iter()
        .filter(|d| !d.contains(';'))
        .filter_map(|d| {
            d.split(|c: char| !c.is_ascii_alphanumeric() && !"-_.".contains(c))
                .next()
        })
        .map(normal)
        .collect();
    let missing = named.iter().filter(|n| !installed.contains_key(*n)).count();
    (missing > 0).then_some((missing, named.len()))
}

/// What an index of this project would lack.
pub(super) fn lacking(root: &Path, repo: &Path, active: Option<&str>) -> Option<String> {
    let Some(environment) = active.map(|e| root.join(e)) else {
        return Some("No active Python virtual environment, and no .venv in the project that Git ignores. Names from external packages may be missing. Install the project's dependencies in a Python 3.10+ environment, activate it or keep it in .venv, then build the index.".into());
    };
    let (missing, all) = uninstalled(root, repo, &environment)?;
    Some(format!(
        "Packages the project names that are not installed in {}: {missing} of {all}. Names from them may be missing. Install the project's dependencies there, then build the index.",
        environment.display()
    ))
}
