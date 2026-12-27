//! What scip-python does not find for itself: an environment that is not
//! active, the packages in one without pip, and the name of a project whose
//! pyproject.toml its TOML 0.5 parser rejects.
use super::*;
use std::{collections::BTreeMap, fs};

/// What a virtual environment's files say, read without running its Python.
struct Layout {
    /// The 13 of Python 3.13.
    minor: u32,
    /// The interpreter's own library.
    library: PathBuf,
    /// Where its packages are, in the order Python looks.
    sites: Vec<PathBuf>,
    /// Python would show more than that: the packages of the interpreter, or
    /// one that is a zip file.
    more: bool,
}

fn text(path: &Path) -> Option<String> {
    let bytes = path.is_file().then(|| fs::read(path).ok())??;
    // The metadata of older packages can have another encoding.
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

fn layout(environment: &Path) -> Option<Layout> {
    let config = text(&environment.join("pyvenv.cfg"))?;
    let setting = |name: &str| {
        let mut lines = config.lines().filter_map(|l| l.split_once('='));
        lines.find(|(k, _)| k.trim() == name).map(|(_, v)| v.trim())
    };
    let version = setting("version").or_else(|| setting("version_info"));
    let version: Option<Vec<_>> = version.map(|v| v.split('.').take(2).collect());
    let mut found: Vec<_> = fs::read_dir(environment.join("lib"))
        .ok()?
        .flatten()
        .filter(|e| e.path().join("site-packages").is_dir())
        .filter_map(|e| {
            let name = e.file_name().into_string().ok()?;
            let minor = name.strip_prefix("python3.")?.trim_end_matches('t');
            Some((minor.parse::<u32>().ok()?, name))
        })
        .collect();
    found.sort();
    let own = |(minor, _): &&(u32, String)| version == Some(vec!["3", &minor.to_string()]);
    let (minor, name) = found.iter().find(own).or(found.last())?;
    let home = Path::new(setting("home").unwrap_or_default());
    // Homebrew keeps only a link to the interpreter there.
    let interpreter = home.join(format!("python3.{minor}")).canonicalize();
    let home = interpreter.as_ref().ok().and_then(|p| p.parent());
    let prefix = home.and_then(Path::parent).unwrap_or(environment);
    let library = ["lib", "lib64"].map(|lib| prefix.join(lib).join(name));
    let [first, second] = library;
    let site = environment.join("lib").join(name).join("site-packages");
    let mut layout = Layout {
        minor: *minor,
        library: if first.join("os.py").exists() {
            first
        } else {
            second
        },
        sites: vec![site.clone()],
        more: setting("include-system-site-packages").is_some_and(|v| v == "true"),
    };
    let mut links: Vec<_> = fs::read_dir(&site)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .collect();
    links.retain(|p| p.extension().is_some_and(|e| e == "pth"));
    links.sort();
    for line in links
        .iter()
        .filter_map(|p| text(p))
        .flat_map(|t| t.lines().map(|l| l.trim().to_owned()).collect::<Vec<_>>())
    {
        // Python runs the ones that import. They add no directory.
        if line.is_empty() || line.starts_with('#') || line.starts_with("import ") {
            continue;
        }
        let path = site.join(line);
        layout.more |= path.is_file();
        if path.is_dir() && !layout.sites.contains(&path) {
            layout.sites.push(path);
        }
    }
    Some(layout)
}

/// The project's own environment, where uv, Poetry and python -m venv put it,
/// and whether its files say all about it.
fn own(root: &Path, repo: &Path) -> Option<(PathBuf, bool)> {
    // The root's own project is "."
    let root: PathBuf = root.components().collect();
    root.ancestors()
        .take_while(|d| d.starts_with(repo))
        .map(|d| d.join(".venv"))
        .find_map(|d| layout(&d).map(|l| (d, !l.more)))
}

pub(super) fn nearby(root: &Path, repo: &Path) -> Option<PathBuf> {
    own(root, repo).and_then(|(dir, all)| all.then_some(dir))
}

/// Names an environment that nobody made active. It can have come with the
/// repository, so nothing in it is run.
pub(super) const READ_ONLY: &str = "RVW_PYTHON";

/// The caller's variables, with the project's environment unless another one
/// is active.
pub(super) fn chosen(
    recipe: &Recipe,
    env: &[(String, String)],
    root: &Path,
    repo: &Path,
) -> Vec<(String, String)> {
    let mut env = env.to_vec();
    if recipe.language == "python"
        && python_environment(&env).is_none()
        && let Some(own) = nearby(root, repo)
    {
        env.retain(|(k, _)| k != "VIRTUAL_ENV");
        for name in ["VIRTUAL_ENV", READ_ONLY] {
            env.push((name.into(), own.to_string_lossy().into_owned()));
        }
    }
    env
}

/// What python.cjs answers where Pyright would run the environment's Python.
pub(super) fn answer(environment: &Path) -> Option<Value> {
    let layout = layout(environment)?;
    let given = std::env::var_os("PYTHONPATH").unwrap_or_default();
    let mut path: Vec<_> = std::env::split_paths(&given)
        .filter(|p| p.is_absolute())
        .collect();
    let dynload = layout.library.join("lib-dynload");
    path.extend([layout.library, dynload]);
    path.extend(layout.sites);
    Some(json!({"path":path,"prefix":environment,"major":3,"minor":layout.minor}))
}

/// Names compare without case and with any run of these as one dash.
fn normal(name: &str) -> String {
    let parts = name.split(['-', '_', '.']).filter(|p| !p.is_empty());
    parts.collect::<Vec<_>>().join("-").to_lowercase()
}

/// Each installed distribution by its normal name, as scip-python expects it
/// in --environment. None if only its own Python can list them all.
pub(super) fn packages(environment: &Path) -> Option<BTreeMap<String, Value>> {
    let layout = layout(environment).filter(|l| !l.more)?;
    let mut found = BTreeMap::new();
    for site in &layout.sites {
        let entries = fs::read_dir(site).into_iter().flatten().flatten();
        let mut entries: Vec<_> = entries.map(|e| e.path()).collect();
        entries.sort();
        for path in entries {
            // The older two come from setup.py, the last one in an .egg.
            let kind = path.extension().or(path.file_name());
            if !kind.is_some_and(|k| k == "dist-info" || k == "egg-info" || k == "EGG-INFO") {
                continue;
            }
            let read = |names: &[&str]| names.iter().find_map(|n| text(&path.join(n)));
            let metadata = read(&["METADATA", "PKG-INFO"]).or_else(|| text(&path));
            let metadata = metadata.unwrap_or_default();
            let field = |name| metadata.lines().find_map(|l| l.strip_prefix(name));
            let (Some(name), Some(version)) = (field("Name: "), field("Version: ")) else {
                continue;
            };
            let list = read(&["RECORD", "installed-files.txt", "SOURCES.txt"]).unwrap_or_default();
            let files = list
                .lines()
                .filter_map(|l| l.split(',').next())
                // installed-files.txt starts from its own directory.
                .map(|f| match f.strip_prefix("../") {
                    Some(beside) if path.join(f).is_file() => beside,
                    _ => f,
                })
                .filter(|f| f.ends_with(".py") || f.ends_with(".pyi"))
                .filter(|f| !f.starts_with(".."));
            // One installed for editing is listed again beside its source.
            let known = found
                .entry(normal(name))
                .or_insert_with(|| json!({"name":name,"version":version,"files":[]}));
            known["files"]
                .as_array_mut()
                .unwrap()
                .extend(files.map(Value::from));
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
        if let Some((dir, false)) = own(root, repo) {
            return Some(format!(
                "{} is not used, because it shows packages of its interpreter or zipped ones, and only its own Python can list those. Names from external packages may be missing. Activate it, then build the index.",
                dir.display()
            ));
        }
        return Some("No active Python virtual environment, and no .venv in the project. Names from external packages may be missing. Install the project's dependencies in a Python 3.10+ environment, activate it or keep it in .venv, then build the index.".into());
    };
    let (missing, all) = uninstalled(root, repo, &environment)?;
    Some(format!(
        "Packages the project names that are not installed in {}: {missing} of {all}. Names from them may be missing. Install the project's dependencies there, then build the index.",
        environment.display()
    ))
}
