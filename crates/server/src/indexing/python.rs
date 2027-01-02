//! What scip-python does not find for itself: an environment that is not
//! active, the packages in one without pip, and the name of a project whose
//! pyproject.toml its TOML 0.5 parser rejects.
use super::*;
use reads::{INSTALLED, MANIFEST, Reads};
use std::{collections::BTreeMap, os::unix::fs::MetadataExt, rc::Rc};

/// What a virtual environment's files say, read without running its Python.
pub(super) struct Environment {
    /// The 13 of Python 3.13.
    minor: u32,
    /// The interpreter's own library.
    library: PathBuf,
    /// Where its packages are, in the order Python looks.
    sites: Vec<PathBuf>,
    /// Each installed distribution by its normal name, as scip-python expects
    /// it in --environment.
    packages: BTreeMap<String, Value>,
    /// Why the packages may not be all that Python would show, and what to do.
    partial: Option<(&'static str, &'static str)>,
}

const ACTIVATE: &str = "Activate it, then build the index";

fn environment(reads: &mut Reads, directory: &Path) -> Option<Rc<Environment>> {
    if let Some(known) = reads.environments.get(directory) {
        return known.clone();
    }
    reads.over = None;
    let mut found = layout(reads, directory);
    if let Some(environment) = &mut found {
        environment.packages = packages(reads, &environment.sites);
        if reads.over.take().is_some() {
            environment.partial = Some(if reads.slow() {
                (
                    "reading its files took too long, as on a slow disk",
                    "Build the index again",
                )
            } else {
                (
                    "its files are more or larger than Review Master reads, or some cannot be read as files",
                    ACTIVATE,
                )
            });
        }
    }
    let found = found.map(Rc::new);
    // Not read is not the same as not there.
    if found.is_some() || reads.over.is_none() {
        let known = &mut reads.environments;
        known.insert(directory.into(), found.clone());
    }
    found
}

fn layout(reads: &mut Reads, environment: &Path) -> Option<Environment> {
    let config = reads.text(&environment.join("pyvenv.cfg"), MANIFEST);
    if config.is_none() && reads.over.is_none() {
        return None;
    }
    let config = config.unwrap_or_default();
    let setting = |name: &str| {
        let mut lines = config.lines().filter_map(|l| l.split_once('='));
        lines.find(|(k, _)| k.trim() == name).map(|(_, v)| v.trim())
    };
    let version = setting("version").or_else(|| setting("version_info"));
    let version: Option<Vec<_>> = version.map(|v| v.split('.').take(2).collect());
    let pythons = reads.list(&environment.join("lib"));
    let mut found: Vec<_> = pythons
        .iter()
        .filter_map(|p| Some((p, p.file_name()?.to_str()?.strip_prefix("python")?)))
        .collect();
    if found.len() > 8 {
        // Each is an input of the index.
        reads.over = Some(environment.into());
        found.truncate(8);
    }
    let mut found: Vec<_> = found
        .into_iter()
        .filter(|(p, _)| {
            let site = reads.metadata(&p.join("site-packages"));
            site.is_some_and(|m| m.is_dir())
        })
        .filter_map(|(p, name)| {
            let minor = name.strip_prefix("3.")?.trim_end_matches('t');
            Some((minor.parse::<u32>().ok()?, p))
        })
        .collect();
    found.sort();
    let own = |(minor, _): &&(u32, &PathBuf)| version == Some(vec!["3", &minor.to_string()]);
    let (minor, python) = found.iter().find(own).or(found.last())?;
    let home = Path::new(setting("home").unwrap_or_default());
    // Homebrew keeps only a link to the interpreter there.
    let interpreter = home.join(format!("python3.{minor}"));
    let interpreter = reads.ask(&interpreter, || interpreter.canonicalize().ok());
    let home = interpreter.as_ref().and_then(|p| p.parent());
    let prefix = home.and_then(Path::parent).unwrap_or(environment);
    let name = python.file_name()?;
    let [first, second] = ["lib", "lib64"].map(|lib| prefix.join(lib).join(name));
    let site = python.join("site-packages");
    let system = setting("include-system-site-packages").is_some_and(|v| v == "true");
    let more = (
        "it shows packages of its interpreter or zipped ones, and only its own Python can list those",
        ACTIVATE,
    );
    let mut layout = Environment {
        minor: *minor,
        library: if reads.metadata(&first.join("os.py")).is_some() {
            first
        } else {
            second
        },
        sites: vec![site.clone()],
        packages: BTreeMap::new(),
        partial: system.then_some(more),
    };
    let mut links = reads.list(&site);
    links.retain(|p| p.extension().is_some_and(|e| e == "pth"));
    // By what they are, as one has many names.
    let place = |m: std::fs::Metadata| (m.dev(), m.ino());
    let mut places: HashSet<_> = reads.metadata(&site).map(place).into_iter().collect();
    for link in links {
        for line in reads.text(&link, MANIFEST).unwrap_or_default().lines() {
            let line = line.trim();
            // Python runs a line that imports. As a path it leads nowhere, like
            // a comment.
            let path = site.join(line);
            let Some(found) = reads.metadata(&path) else {
                continue;
            };
            if !found.is_dir() {
                layout.partial = Some(more);
            } else if places.insert(place(found)) {
                layout.sites.push(path);
            }
            if layout.sites.len() > 1000 {
                reads.over = Some(link);
                return Some(layout);
            }
        }
    }
    Some(layout)
}

/// The project's own environment, where uv, Poetry and python -m venv put it.
fn own(reads: &mut Reads, root: &Path, repo: &Path) -> Option<(PathBuf, Rc<Environment>)> {
    // The root's own project is "."
    let root: PathBuf = root.components().collect();
    root.ancestors()
        .take_while(|d| d.starts_with(repo))
        .map(|d| d.join(".venv"))
        .find_map(|d| environment(reads, &d).map(|e| (d, e)))
}

/// The same, if its files say all about it.
pub(super) fn nearby(reads: &mut Reads, root: &Path, repo: &Path) -> Option<PathBuf> {
    let (directory, environment) = own(reads, root, repo)?;
    environment.partial.is_none().then_some(directory)
}

/// Names an environment that nobody made active. It can have come with the
/// repository, so nothing in it is run.
pub(super) const READ_ONLY: &str = "RVW_PYTHON";

/// The caller's variables, with the project's environment unless another one
/// is active.
pub(super) fn chosen(
    reads: &mut Reads,
    recipe: &Recipe,
    env: &[(String, String)],
    root: &Path,
    repo: &Path,
) -> Vec<(String, String)> {
    let mut env = env.to_vec();
    if recipe.language == "python"
        && python_environment(&env).is_none()
        && let Some(own) = nearby(reads, root, repo)
    {
        env.retain(|(k, _)| k != "VIRTUAL_ENV");
        for name in ["VIRTUAL_ENV", READ_ONLY] {
            env.push((name.into(), own.to_string_lossy().into_owned()));
        }
    }
    env
}

/// What python.cjs answers where Pyright would run the environment's Python,
/// and the packages. None if only that Python can list them all.
pub(super) fn answer(directory: &Path) -> Option<(Value, Vec<Value>)> {
    let environment = environment(&mut Reads::default(), directory)?;
    if environment.partial.is_some() {
        return None;
    }
    let given = std::env::var_os("PYTHONPATH").unwrap_or_default();
    let mut path: Vec<_> = std::env::split_paths(&given)
        .filter(|p| p.is_absolute())
        .collect();
    path.extend([
        environment.library.clone(),
        environment.library.join("lib-dynload"),
    ]);
    path.extend(environment.sites.iter().cloned());
    let answer = json!({"path":path,"prefix":directory,"major":3,"minor":environment.minor});
    Some((answer, environment.packages.values().cloned().collect()))
}

/// Names compare without case and with any run of these as one dash.
fn normal(name: &str) -> String {
    let parts = name.split(['-', '_', '.']).filter(|p| !p.is_empty());
    parts.collect::<Vec<_>>().join("-").to_lowercase()
}

/// Which package this is and its version. The metadata can be a link to any
/// file, and both get into the index. So it may only repeat what the
/// directory is called, as in typing_extensions-4.1.dist-info. The version
/// is missing there for a package that setup.py develop installed.
fn identified(path: &Path, metadata: &str) -> Option<(String, String)> {
    let of = |key| metadata.lines().find_map(|l| l.strip_prefix(key));
    let (name, version) = (of("Name: ")?, of("Version: ")?);
    let egg = path.file_name().is_some_and(|n| n == "EGG-INFO");
    let called = if egg { path.parent()? } else { path };
    let called = called.file_stem()?.to_str()?;
    let called = called.split_once("-py3").map_or(called, |(c, _)| c);
    let digit = |v: &str| v.starts_with(|c: char| c.is_ascii_digit());
    let same = |a: &str, b: &str| {
        a.replace(|c: char| !c.is_alphanumeric(), "_")
            == b.replace(|c: char| !c.is_alphanumeric(), "_")
    };
    let (called, version) = match called.rsplit_once('-').filter(|(_, v)| digit(v)) {
        Some((called, own)) => (called, if same(own, version) { version } else { own }),
        None => {
            let written = |c: char| c.is_ascii_alphanumeric() || ".+!-_".contains(c);
            (
                called,
                Some(version).filter(|v| digit(v) && v.chars().all(written))?,
            )
        }
    };
    let name = if normal(name) == normal(called) {
        name
    } else {
        called
    };
    Some((name.into(), version.into()))
}

fn packages(reads: &mut Reads, sites: &[PathBuf]) -> BTreeMap<String, Value> {
    let mut found = BTreeMap::new();
    for path in sites
        .iter()
        .flat_map(|site| reads.list(site))
        .collect::<Vec<_>>()
    {
        // The older two come from setup.py, the last one in an .egg.
        let kind = path.extension().or(path.file_name());
        if !kind.is_some_and(|k| k == "dist-info" || k == "egg-info" || k == "EGG-INFO") {
            continue;
        }
        let mut read = |names: &[&'static str]| {
            let mut names = names.iter().map(|n| (*n, path.join(n)));
            names.find_map(|(n, p)| Some((n, reads.text(&p, INSTALLED)?)))
        };
        let metadata = read(&["METADATA", "PKG-INFO"]);
        let list = read(&["RECORD", "installed-files.txt", "SOURCES.txt"]);
        let metadata = metadata
            .map(|(_, m)| m)
            .or_else(|| reads.text(&path, INSTALLED));
        let Some((name, version)) = metadata.and_then(|m| identified(&path, &m)) else {
            continue;
        };
        // One installed for editing is listed again beside its source.
        let known = found
            .entry(normal(&name))
            .or_insert_with(|| json!({"name":name,"version":version,"files":[]}));
        let known = known["files"].as_array_mut().unwrap();
        let (list, files) = list.unwrap_or_default();
        for file in files.lines().filter_map(|l| l.split(',').next()) {
            // This one starts from its own directory.
            let file = match file.strip_prefix("../") {
                Some(beside) if list == "installed-files.txt" => beside,
                _ => file,
            };
            if (file.ends_with(".py") || file.ends_with(".pyi")) && !file.starts_with("..") {
                if !reads.spend(&path, 64) {
                    return found;
                }
                known.push(file.into());
            }
        }
    }
    found
}

/// The closest pyproject.toml, if it is valid TOML.
fn pyproject(reads: &mut Reads, root: &Path, repo: &Path) -> Option<toml::Table> {
    let mut above = root.ancestors().take_while(|d| d.starts_with(repo));
    let text = above.find_map(|d| reads.text(&d.join("pyproject.toml"), MANIFEST))?;
    text.parse().ok()
}

/// The project's name and version for its symbols.
pub(super) fn identity(root: &Path, repo: &Path) -> Vec<String> {
    let table = pyproject(&mut Reads::default(), root, repo).unwrap_or_default();
    let mut args = vec![];
    for (flag, key) in [("--project-name", "name"), ("--project-version", "version")] {
        if let Some(value) = named(&table, key) {
            args.push(format!("{flag}={value}"));
        }
    }
    args
}

fn named(pyproject: &toml::Table, key: &str) -> Option<String> {
    let poetry = pyproject.get("tool").and_then(|t| t.get("poetry"));
    let of = |t: Option<&toml::Value>| Some(t?.get(key)?.as_str()?.to_owned());
    of(pyproject.get("project")).or_else(|| of(poetry))
}

/// What the indexer missed when it could not parse pyproject.toml. Usually
/// that is nothing: the file is fine and has no settings for it.
pub(super) fn unread(root: &Path, repo: &Path, cause: &Cause) -> Option<String> {
    let Some(table) = pyproject(&mut Reads::default(), root, repo) else {
        return Some(format!("Missing {}. {}", cause.missing, cause.supply));
    };
    let tool = table.get("tool")?;
    tool.get("pyright").or_else(|| tool.get("scip"))?;
    Some("scip-python cannot read this pyproject.toml, although it is valid, and did not use its [tool.pyright]. If names are missing because of that, put those settings in pyrightconfig.json and build again.".into())
}

/// The package that a requirement names. Options, paths, addresses and
/// archives name none.
fn required(line: &str) -> Option<&str> {
    let line = line.trim();
    let end = line.find(|c: char| !c.is_ascii_alphanumeric() && !"-_.".contains(c));
    let (name, rest) = line.split_at(end.unwrap_or(line.len()));
    let archive = [".whl", ".zip", ".gz"].iter().any(|e| name.ends_with(e));
    let written = rest.trim_start();
    let named = written.is_empty() || written.starts_with(|c| "[(<>=!~;@\\".contains(c));
    (name.starts_with(|c: char| c.is_ascii_alphanumeric()) && named && !archive).then_some(name)
}

/// How many packages the project names, and how many of them its environment
/// lacks. One with a condition may not be meant for this machine.
fn uninstalled(
    reads: &mut Reads,
    root: &Path,
    repo: &Path,
    directory: &Path,
) -> Option<(usize, usize)> {
    let environment = environment(reads, directory).filter(|e| e.partial.is_none())?;
    let table = pyproject(reads, root, repo).unwrap_or_default();
    // It can name itself to add its own extras.
    let own = named(&table, "name").map(|n| normal(&n));
    let listed = table.get("project").and_then(|p| p.get("dependencies"));
    let named: Vec<String> = match listed.and_then(|d| d.as_array()) {
        Some(list) => list
            .iter()
            .filter_map(|d| Some(d.as_str()?.to_owned()))
            .collect(),
        None => reads
            .text(&root.join("requirements.txt"), MANIFEST)
            .unwrap_or_default()
            .replace('\t', " ")
            .lines()
            .map(|l| l.split(" #").next().unwrap_or_default().to_owned())
            .collect(),
    };
    let named: HashSet<_> = named
        .iter()
        .filter(|d| !d.contains(';'))
        .filter_map(|d| required(d))
        .map(normal)
        .filter(|n| own.as_ref() != Some(n))
        .collect();
    let missing = named
        .iter()
        .filter(|n| !environment.packages.contains_key(*n))
        .count();
    (missing > 0).then_some((missing, named.len()))
}

/// What the project's files say about its packages, and where the build looks
/// for those. No command: which environment one changes depends on more than
/// can be seen here.
fn install(reads: &mut Reads, root: &Path, repo: &Path, active: bool) -> String {
    // Names from the project, so within a limit and without a way to be read
    // as something else.
    let listed = |names: Vec<&str>| {
        let plain = |c: char| c.is_ascii_alphanumeric() || "._-".contains(c);
        let plain = names
            .iter()
            .filter(|n| n.len() < 40 && n.chars().all(plain));
        let mut some: Vec<_> = plain.take(8).copied().collect();
        if names.len() > some.len() && !some.is_empty() {
            some.push("more");
        }
        let last = some.pop()?;
        let rest = some.join(", ");
        Some(if rest.is_empty() {
            last.into()
        } else {
            format!("{rest} and {last}")
        })
    };
    // One further up says nothing about this directory.
    let own = pyproject(reads, root, root);
    let mut has = |path: PathBuf| reads.metadata(&path).is_some();
    let locks = [
        ("uv.lock", "uv"),
        ("poetry.lock", "Poetry"),
        ("pdm.lock", "PDM"),
        ("Pipfile.lock", "Pipenv"),
    ];
    let mut found = locks
        .iter()
        .find(|(lock, _)| has(root.join(lock)))
        .map(|(lock, tool)| (format!("a {lock}"), format!(" with {tool}")));
    // The members of a workspace share the one at its top.
    let mut above = root.ancestors().take_while(|d| d.starts_with(repo));
    if found.is_none() && own.is_some() && above.any(|d| has(d.join("uv.lock"))) {
        found = Some(("a uv.lock further up".into(), " with uv".into()));
    }
    let table = own.unwrap_or_default();
    let (files, tool) = found.unwrap_or_else(|| {
        let mut files = reads.list(root);
        files.retain(|p| match p.file_name().and_then(|n| n.to_str()) {
            Some("pyproject.toml") => ["project", "build-system"]
                .iter()
                .any(|k| table.contains_key(*k)),
            Some(name) => {
                name == "setup.py" || name.starts_with("requirements") && name.ends_with(".txt")
            }
            None => false,
        });
        let names = files.iter().filter_map(|p| p.file_name()?.to_str());
        (listed(names.collect()).unwrap_or_default(), String::new())
    });
    let groups = table.get("dependency-groups").and_then(|g| g.as_table());
    let groups = groups.map(|g| g.keys().map(|k| k.as_str()).collect());
    let groups = groups.and_then(listed);
    let groups = groups.map(|g| format!(" with the dependency groups {g}"));
    let says = if files.is_empty() {
        String::new()
    } else {
        format!("The project has {files}{}. ", groups.unwrap_or_default())
    };
    let first = if active {
        "the active environment if that is meant for this project, or else into "
    } else {
        ""
    };
    format!(
        "{says}Install its packages{tool} into {first}its own .venv, which counts once no other environment is active, then build the index."
    )
}

/// What an index of this project would lack.
pub(super) fn lacking(
    reads: &mut Reads,
    root: &Path,
    repo: &Path,
    active: Option<&str>,
) -> Option<String> {
    let Some(environment) = active.map(|e| root.join(e)) else {
        if let Some((directory, environment)) = own(reads, root, repo)
            && let Some((why, supply)) = environment.partial
        {
            return Some(format!(
                "{} is not used, because {why}. Names from external packages may be missing. {supply}.",
                directory.display()
            ));
        }
        let supply = install(reads, root, repo, false);
        return Some(format!(
            "No active Python virtual environment, and no .venv in the project. Names from external packages may be missing. {supply}"
        ));
    };
    let (missing, all) = uninstalled(reads, root, repo, &environment)?;
    let active = own(reads, root, repo).is_none_or(|(own, _)| own != environment);
    let supply = install(reads, root, repo, active);
    Some(format!(
        "Packages the project names that are not installed in {}: {missing} of {all}. Names from them may be missing. {supply}",
        environment.display()
    ))
}
