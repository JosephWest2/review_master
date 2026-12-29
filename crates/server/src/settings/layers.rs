use super::*;
use rvw_core::{Mode, OptionSets};
use rvw_git::{Policy, Reader};
use std::{
    fs,
    io::Read,
    os::unix::fs::{MetadataExt, OpenOptionsExt},
    path::Path,
};

pub type Values = BTreeMap<String, Value>;
pub(super) type Rejected = BTreeMap<String, Vec<Value>>;
#[derive(Default, Clone, PartialEq)]
pub struct User(pub BTreeMap<String, Values>);

pub(super) fn read(path: &Path) -> Result<String> {
    load(path).map_err(|e| unreadable(path, e))
}

fn unreadable(path: &Path, error: Error) -> Error {
    match error {
        Error::Io(e) => Error::file("read", path, &e),
        error => error,
    }
}

fn load(path: &Path) -> Result<String> {
    let mut content = String::new();
    let file = fs::File::options()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)?;
    let meta = file.metadata()?;
    if meta.is_dir() {
        return Err(std::io::Error::from(std::io::ErrorKind::IsADirectory).into());
    }
    if !meta.is_file() {
        return Err(invalid(format!("{} is not a regular file", path.display())));
    }
    if meta.len() > 2 << 20 {
        return Err(invalid(format!("{} exceeds 2 MiB", path.display())));
    }
    file.take(2 << 20).read_to_string(&mut content)?;
    Ok(content)
}

pub(super) const CONFIG_FILE: &str = "config.toml";
pub(super) const STYLESHEET_FILE: &str = "style.css";

// An empty file is the same as none, so a reset empties it.
pub(super) fn stylesheet(dir: &Path) -> Result<Value> {
    let text = source(dir, STYLESHEET_FILE)?.unwrap_or_default();
    if text.is_empty() {
        return Ok(Value::Null);
    }
    let text = json!(text);
    declaration(STYLESHEET)?.check(&text)?;
    Ok(text)
}

fn table(text: &str) -> Result<Values> {
    toml::from_str(text).map_err(|e: toml::de::Error| {
        // Its message can quote the text.
        let at = e.span().map_or(0, |span| span.start);
        let line = text.as_bytes()[..at]
            .iter()
            .filter(|b| **b == b'\n')
            .count()
            + 1;
        invalid(if e.message().starts_with("duplicate key") {
            format!("line {line} sets a key or table that the file already has")
        } else {
            format!("line {line} is not valid TOML")
        })
    })
}

// A name from the file, on one line and of a bounded length.
fn shown(name: &str) -> String {
    name.chars()
        .take(128)
        .collect::<String>()
        .escape_debug()
        .to_string()
}

// The section of the file that holds the settings of a repository.
fn place(scope: &str) -> String {
    if scope.is_empty() {
        String::new()
    } else {
        format!("[repo.\"{}\"] ", shown(scope))
    }
}

// Both problems, one on each line.
fn both(first: Result<()>, second: Result<()>) -> Result<()> {
    match (first, second) {
        (Err(Error::Invalid(a)), Err(Error::Invalid(b))) => Err(invalid(format!("{a}\n{b}"))),
        (first, second) => first.and(second),
    }
}

/// What is wrong with config.toml and what to do, for the person.
pub(super) fn refused(dir: &Path, error: Error) -> Error {
    let Error::Invalid(problems) = error else {
        return error;
    };
    let mut lines: Vec<_> = problems.lines().map(|l| l.trim_end_matches('.')).collect();
    let more = lines.len().saturating_sub(5);
    lines.truncate(5);
    let more = if more == 0 {
        String::new()
    } else {
        format!("; and {more} more")
    };
    invalid(format!(
        "Cannot use {}: {}{more}. Correct the file. Until then the last valid settings, or the defaults, stay in effect.",
        dir.join(CONFIG_FILE).display(),
        lines.join("; ")
    ))
}

/// The same for the log. A credential pasted as the name of a setting, a key or
/// a file is part of `error`, so this has only the names of declared settings.
pub(super) fn logged(dir: &Path, error: &str, rejected: &Rejected) -> String {
    fn quotes(reason: &str, value: &Value) -> bool {
        match value {
            Value::String(s) => reason.contains(s.as_str()),
            Value::Array(a) => a.iter().any(|v| quotes(reason, v)),
            Value::Object(o) => o.values().any(|v| quotes(reason, v)),
            _ => false,
        }
    }
    let file = format!("Cannot use {}", dir.join(CONFIG_FILE).display());
    if !error.starts_with(&file) {
        return error.to_owned();
    }
    let mut problems = vec![];
    for (key, all) in rejected {
        for r in all {
            let reason = r["reason"].as_str().unwrap_or_default();
            problems.push(if !REGISTRY.contains_key(key) {
                "an option set".to_owned()
            } else if quotes(reason, &r["value"]) {
                key.clone()
            } else if reason.starts_with(key) {
                reason.to_owned()
            } else {
                format!("{key}: {reason}")
            });
        }
    }
    let colon = if problems.is_empty() { "" } else { ": " };
    let problems = problems.join("; ");
    format!("{file}{colon}{problems}. Settings and rvw config search say all that is wrong.")
}

// The value a file entry stands for, with its Markdown file read.
fn accept(d: &Declaration, dir: &Path, mut v: Value) -> Result<Value> {
    if d.key.starts_with("guidance.")
        && let Some(file) = v["markdown"].as_str()
    {
        if !file.ends_with(".md") || file.contains('/') || v.as_object().unwrap().len() != 1 {
            return Err(invalid(
                "Expected a markdown file in the settings directory",
            ));
        }
        // The read refuses a link.
        let text = read(&dir.join(file)).map_err(|e| invalid(e.to_string()))?;
        v = json!(text);
    }
    rvw_core::normalize_saved_option_set(&d.key, &mut v);
    shortcuts::tidy(&d.key, &mut v)?;
    d.check(&v)?;
    Ok(v)
}

fn flatten(
    prefix: &str,
    raw: Values,
    values: &mut Values,
    dir: &Path,
    scope: &str,
    rejected: &mut Rejected,
    retired: &mut BTreeSet<String>,
) -> Result<()> {
    let place = place(scope);
    let mut visit = |name: String, v: Value| {
        let key = if prefix.is_empty() {
            name
        } else {
            format!("{prefix}.{name}")
        };
        if RETIRED.contains(&key.as_str()) {
            if key == PEEK && scope.is_empty() {
                values.insert(key.clone(), v);
            }
            retired.insert(key);
            return Ok(());
        }
        if let Ok(d) = declaration(&key) {
            if d.secret {
                return Err(invalid(format!(
                    "{place}{key} is not allowed in this file. Remove it and set it in Settings"
                )));
            }
            let checked = if key == STYLESHEET {
                Err(invalid("Put the CSS in style.css beside config.toml"))
            } else if !scope.is_empty() && d.scope == "global" {
                Err(invalid(format!("{key} cannot be set for one repository")))
            } else if values.contains_key(&key) {
                Err(invalid(format!("{key} is set twice")))
            } else {
                accept(&d, dir, v.clone())
            };
            let v = match checked {
                Ok(v) => v,
                Err(error) => {
                    rejected
                        .entry(key.clone())
                        .or_default()
                        .push(json!({"scope":scope, "value":v, "reason":error.to_string()}));
                    let reason = error.to_string();
                    return Err(invalid(if reason.starts_with(&key) {
                        format!("{place}{reason}")
                    } else {
                        format!("{place}{key}: {reason}")
                    }));
                }
            };
            values.insert(key, v);
        } else if v.is_object()
            // How the parser gives a date.
            && v.get("$__toml_private_datetime").is_none()
            && (!v.as_object().unwrap().is_empty()
                || REGISTRY
                    .keys()
                    .any(|name| name.starts_with(&format!("{key}."))))
        {
            flatten(
                &key,
                serde_json::from_value(v)?,
                values,
                dir,
                scope,
                rejected,
                retired,
            )?;
        } else {
            return Err(invalid(format!(
                "{place}{} is not a setting. Look for it with rvw config search",
                shown(&key)
            )));
        }
        Ok(())
    };
    let mut result = Ok(());
    for (name, v) in raw {
        result = both(result, visit(name, v));
    }
    result
}

pub(super) fn saved_value(dir: &Path, key: &str, value: &str) -> Result<Value> {
    let mut values = Values::new();
    flatten(
        "",
        table(&format!("{key} = {value}"))?,
        &mut values,
        dir,
        "",
        &mut Rejected::new(),
        &mut BTreeSet::new(),
    )?;
    values
        .remove(key)
        .ok_or_else(|| invalid("Cannot restore setting"))
}

impl User {
    pub fn read(dir: &Path) -> Result<Self> {
        Self::read_noting_retired(dir).map(|(user, _)| user)
    }
    /// Also names the retired settings the file still holds.
    pub fn read_noting_retired(dir: &Path) -> Result<(Self, BTreeSet<String>)> {
        Self::parse(dir, &source(dir, CONFIG_FILE)?.unwrap_or_default())
    }
    pub fn parse(dir: &Path, text: &str) -> Result<(Self, BTreeSet<String>)> {
        Self::parse_noting(dir, text, &mut Rejected::new())
    }
    pub(super) fn parse_noting(
        dir: &Path,
        text: &str,
        rejected: &mut Rejected,
    ) -> Result<(Self, BTreeSet<String>)> {
        let mut retired = BTreeSet::new();
        let mut raw = table(text)?;
        let mut user = Self::default();
        // Collect rejected values across scopes, but still apply the file atomically.
        let repos = raw.remove("repo");
        let mut result = flatten(
            "",
            raw,
            user.0.entry(String::new()).or_default(),
            dir,
            "",
            rejected,
            &mut retired,
        );
        let global = user.0.entry(String::new()).or_default();
        if let Some(keys) = global.remove(PEEK)
            && !global.contains_key(SECOND_PANE)
            && let Ok(keys) = accept(&declaration(SECOND_PANE)?, dir, keys)
        {
            global.insert(SECOND_PANE.into(), keys);
        }
        if let Some(repos) = repos {
            let mut tables = |v| {
                serde_json::from_value(v).unwrap_or_else(|_| {
                    let mut first = Ok(());
                    std::mem::swap(&mut first, &mut result);
                    result = both(
                        first,
                        Err(invalid("repo needs a table for each repository path")),
                    );
                    Values::new()
                })
            };
            let repos: Vec<_> = tables(repos)
                .into_iter()
                .map(|(scope, v)| (scope, tables(v)))
                .collect();
            for (scope, values) in repos {
                if !Path::new(&scope).is_absolute() {
                    let problem = format!(
                        "[repo.\"{}\"] needs the absolute path of the main worktree or bare repository",
                        shown(&scope)
                    );
                    result = both(result, Err(invalid(problem)));
                }
                let next = flatten(
                    "",
                    values,
                    user.0.entry(scope.clone()).or_default(),
                    dir,
                    &scope,
                    rejected,
                    &mut retired,
                );
                result = both(result, next);
            }
        }
        user.0.retain(|_, values| !values.is_empty());
        result.and(user.validate_noting(rejected))?;
        Ok((user, retired))
    }
    pub fn validate(&self) -> Result<()> {
        self.validate_noting(&mut Rejected::new())
    }
    fn validate_noting(&self, rejected: &mut Rejected) -> Result<()> {
        let mut problems: Vec<String> = vec![];
        for scope in self.0.keys() {
            let mut own = Rejected::new();
            if let Err(error) = View::new(self, scope).options_noting(&mut own) {
                for line in error.to_string().lines() {
                    // Every section also has the mistakes outside all of them.
                    let here = own.values().flatten().any(|r| r["reason"] == line);
                    let place = if here { place(scope) } else { String::new() };
                    let problem = format!("{place}{line}");
                    if !problems.contains(&problem) {
                        problems.push(problem);
                    }
                }
            }
            for (key, rows) in own {
                rejected.entry(key).or_default().extend(rows);
            }
        }
        if problems.is_empty() {
            Ok(())
        } else {
            Err(invalid(problems.join("\n")))
        }
    }
}

pub(super) fn target(dir: &Path, name: &str) -> Result<PathBuf> {
    let path = dir.join(name);
    // A link of either name to the other, or two links to one file.
    let file = |name| fs::metadata(dir.join(name)).map(|m| (m.dev(), m.ino()));
    if name == STYLESHEET_FILE
        && let (Ok(css), Ok(config)) = (file(name), file(CONFIG_FILE))
        && css == config
    {
        return Err(Error::SettingsConflict(format!(
            "{name} and {CONFIG_FILE} are the same file. Give the CSS a file of its own."
        )));
    }
    if !path.is_symlink() {
        return Ok(path);
    }
    path.canonicalize()
        .ok()
        .filter(|p| p.is_file())
        .ok_or_else(|| {
            Error::SettingsConflict(format!(
                "Fix the {name} link so it points to an existing regular file."
            ))
        })
}

pub(super) fn source(dir: &Path, name: &str) -> Result<Option<String>> {
    let path = target(dir, name)?;
    match load(&path) {
        Err(Error::Io(e)) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        other => other.map(Some).map_err(|e| unreadable(&path, e)),
    }
}

#[derive(Default, Clone)]
pub struct Project {
    pub scope: String,
    pub values: Values,
    pub warnings: Vec<Value>,
    pub(super) history_unavailable: bool,
    branch: Option<String>,
    commit: Option<String>,
    pub(super) requested: String,
    config: Option<bool>,
}

impl Project {
    // A file can still name a checkout that has been moved or become unreadable.
    // Its policy cannot be used, but other settings must remain editable.
    pub(super) fn unavailable(scope: String) -> Self {
        let mut project = Self {
            scope,
            ..Self::default()
        };
        project.warn(
            ".review-master",
            "Cannot open repository to read its settings",
        );
        project
    }

    pub fn load(reader: &Reader, user: &User) -> Result<Self> {
        let scope = reader
            .settings_scope()
            .map_err(|e| {
                if rvw_git::exhausted(&e) {
                    Error::Descriptors
                } else {
                    invalid("Cannot identify repository")
                }
            })?
            .into_os_string()
            .into_string()
            .map_err(|_| invalid("Expected a UTF-8 repository path"))?;
        let branch = View::new(user, &scope).value(BRANCH);
        Self::read(reader, scope, branch.as_str().unwrap(), user)
    }

    pub(super) fn read(reader: &Reader, scope: String, branch: &str, user: &User) -> Result<Self> {
        let files = match reader.project_files(branch) {
            Ok(f) => f,
            Err(e) if rvw_git::exhausted(&e) => return Err(Error::Descriptors),
            Err(_) => {
                let mut p = Project {
                    scope,
                    requested: branch.into(),
                    ..Self::default()
                };
                p.warn(".review-master", "Git could not read the settings tree");
                return Ok(p);
            }
        };
        Self::from_files(scope, branch, user, files)
    }

    pub(super) fn historical(
        reader: &Reader,
        scope: &str,
        user: &User,
        revision: &ProjectRevision,
    ) -> Result<Self> {
        let branch = View::new(user, scope).value(BRANCH);
        let branch = branch.as_str().unwrap();
        match reader.recorded_project_files(branch, revision) {
            Ok(files) if !files.unavailable => Self::from_files(scope.into(), branch, user, files),
            Err(e) if rvw_git::exhausted(&e) => Err(Error::Descriptors),
            _ => {
                let mut p = Project {
                    scope: scope.into(),
                    history_unavailable: true,
                    ..Self::default()
                };
                p.warn(
                    ".review-master",
                    "Historical repository settings are unavailable",
                );
                Ok(p)
            }
        }
    }

    pub(super) fn from_files(
        scope: String,
        branch: &str,
        user: &User,
        files: rvw_git::ProjectFiles,
    ) -> Result<Self> {
        let mut p = Project {
            scope,
            requested: branch.into(),
            ..Self::default()
        };
        p.branch = files.branch;
        p.commit = files.commit;
        p.config = files.config;
        for (path, reason) in files.errors {
            p.warn(path, reason);
        }
        if let Some(config) = files.contents.get(".review-master/config.toml") {
            match table(config) {
                Ok(raw) => p.entries("", raw),
                Err(_) => p.warn(".review-master/config.toml", "invalid TOML"),
            }
        }
        for (file, key) in [
            (".review-master/guidance.md", GUIDELINES),
            (".review-master/rubric.md", RUBRIC),
        ] {
            if let Some(text) = files.contents.get(file) {
                p.values.insert(key.into(), json!(text));
            }
        }
        for key in ["options.default.blocking", "options.default.non_blocking"] {
            if let Some(name) = p.values.get(key).and_then(Value::as_str) {
                let set = format!("{SET}{name}");
                if !p.values.contains_key(&set) && View::new(user, &p.scope).value(&set).is_null() {
                    p.warn(key, "needs an available option set");
                    p.values.remove(key);
                }
            }
        }
        Ok(p)
    }

    fn warn(&mut self, key: &str, reason: &str) {
        // Unrecognized names are arbitrary repository text too.
        let mut warning = json!({"code":"repository_settings","message":reason,
            "repository":{"source":"repository","key":key}});
        if REGISTRY.contains_key(key)
            || matches!(
                key,
                ".review-master"
                    | ".review-master/config.toml"
                    | ".review-master/guidance.md"
                    | ".review-master/rubric.md"
            )
        {
            warning["message"] = json!(format!("{key}: {reason}"));
        } else {
            warning["repository"]["message"] = json!(format!("{key}: {reason}"));
        }
        self.warnings.push(warning);
    }

    fn entries(&mut self, prefix: &str, raw: impl IntoIterator<Item = (String, Value)>) {
        for (name, mut value) in raw {
            let key = if prefix.is_empty() {
                name
            } else {
                format!("{prefix}.{name}")
            };
            rvw_core::normalize_saved_option_set(&key, &mut value);
            match declaration(&key) {
                Ok(d) if !d.repository_file => {
                    self.warn(&key, "not allowed in repository settings")
                }
                Ok(d) if d.check(&value).is_err() => {
                    self.warn(&key, &format!("expected {} ({})", d.kind, d.accepted))
                }
                Ok(_) if self.values.contains_key(&key) => self.warn(&key, "duplicate setting"),
                Ok(_) => {
                    self.values.insert(key, value);
                }
                Err(_) => match value {
                    Value::Object(map) if !map.is_empty() => self.entries(&key, map),
                    _ => self.warn(&key, "unknown setting"),
                },
            }
        }
    }

    fn source(&self) -> Value {
        json!({"branch":self.branch, "commit":self.commit,"config":self.config,
            "override": !self.requested.is_empty(), "requested":self.requested})
    }

    pub fn policy(&self, reader: &Reader, snapshot: &Snapshot) -> Result<Policy> {
        let current = View::project(&snapshot.0, self);
        let sets = current.options()?;
        let empty = User::default();
        let natural;
        let original = if self.requested.is_empty() {
            self
        } else {
            natural = Self::read(reader, self.scope.clone(), "", &empty)?;
            &natural
        };
        let baseline = View::project(&empty, original);
        let mut differences = Values::new();
        let mut warnings = self.warnings.clone();
        if !self.requested.is_empty()
            && (original.branch != self.branch
                || original.commit != self.commit
                || original.warnings != self.warnings)
        {
            for mut warning in original.warnings.clone() {
                let source = &mut warning["repository"];
                source["original"] = json!(true);
                source["branch"] = json!(original.branch);
                source["commit"] = json!(original.commit);
                warnings.push(warning);
            }
        }
        for key in current.keys().union(&baseline.keys()).copied() {
            if !(matches!(
                key,
                BRANCH
                    | RUBRIC
                    | "review.default_mode"
                    | "review.require_blocking"
                    | "review.require_read"
                    | "review.blocking_paths"
            ) || key.starts_with("options."))
            {
                continue;
            }
            let (value, source) = current.resolve(key);
            let default = declaration(key)?.default;
            let repository = baseline.value(key);
            let local = current.local(key);
            // An explicit setting still has a source when it equals the built-in value.
            if source != "default" || value != repository {
                let change = local.and_then(|(_, layer)| {
                    let scope = if layer == "user" { "" } else { &self.scope };
                    snapshot.1.get(scope)?.get(key)
                });
                differences.insert(
                    key.into(),
                    json!({"value":value,"source":source,
                    "default":default,"repository":repository,"change_id":change}),
                );
            }
        }
        let paths = current.value(PATHS);
        let policy = json!({"default_mode":current.value("review.default_mode"),
            "require_blocking":current.value("review.require_blocking"),
            "require_read":current.value("review.require_read"),"blocking_paths":paths,
            "default_options":{"blocking":sets.blocking,"non_blocking":sets.non_blocking}});
        Ok(Policy {
            sets,
            default_mode: serde_json::from_value::<Mode>(policy["default_mode"].clone())?,
            require_blocking: policy["require_blocking"] == true,
            require_read: policy["require_read"] == true,
            blocking_paths: serde_json::from_value(paths)?,
            warnings,
            rules: json!({"policy":policy,"rubric":current.value(RUBRIC),
                "repository_rubric":self.values.get(RUBRIC), "repository":self.source(),
                "original_repository":original.source(),"differences":differences,
                "records_explicit_defaults":true}),
        })
    }
}

/// Give agents the recorded review rules, without looking up current settings.
/// Project text stays in a marked section, as it does in guidelines.
pub(crate) fn agent_rules(saved: &Value) -> Value {
    let policy = &saved["policy"];
    if !policy.is_object() {
        return Value::Null;
    }
    let fields = |record: &Value, names: &[&str]| {
        let mut result = json!({});
        for &name in names {
            result[name] = record[name].clone();
        }
        result
    };
    let origin = &["branch", "commit", "config", "override", "requested"];
    let mut repository = fields(&saved["repository"], origin);
    repository["source"] = json!("repository");
    repository["original"] = fields(&saved["original_repository"], origin);
    repository["rubric"] = saved["repository_rubric"].clone();
    let mut rules = json!({
        "policy":{"default_mode":policy["default_mode"],"require_blocking":policy["require_blocking"],
                  "require_read":policy["require_read"],"blocking_paths":policy["blocking_paths"],
                  "default_options":{}},
        "rubric":saved["rubric"],"differences":{}
    });
    let differences = &saved["differences"];
    let from_project = |key: &str| {
        matches!(
            differences[key]["source"].as_str(),
            Some("repository" | "combined")
        )
    };
    // Older snapshots omitted project settings equal to the built-in value.
    // With a config file present, absence alone cannot identify the source.
    let ambiguous = |key: &str| {
        saved["records_explicit_defaults"] != true
            && saved["repository"]["config"] == true
            && differences[key].is_null()
    };
    if from_project(RUBRIC)
        || (differences[RUBRIC].is_null()
            && !saved["repository_rubric"].is_null()
            && saved["rubric"] == saved["repository_rubric"])
    {
        rules["rubric"] = Value::Null;
    }
    if from_project(PATHS) {
        // A combined list was saved as a union. Keep it together.
        repository["blocking_paths"] = rules["policy"]["blocking_paths"].take();
    } else if ambiguous(PATHS)
        && policy["blocking_paths"]
            .as_array()
            .is_some_and(Vec::is_empty)
    {
        rules["unattributed"][PATHS] = rules["policy"]["blocking_paths"].take();
    }
    for mode in ["blocking", "non_blocking"] {
        let key = format!("options.default.{mode}");
        let name = &policy["default_options"][mode];
        if from_project(&key) || name.as_str().is_some_and(|s| s.starts_with("repository:")) {
            repository["default_options"][mode] = name.clone();
            rules["policy"]["default_options"][mode] = Value::Null;
        } else if ambiguous(&key) && name.is_string() {
            rules["unattributed"][&key] = name.clone();
            rules["policy"]["default_options"][mode] = Value::Null;
        } else {
            rules["policy"]["default_options"][mode] = name.clone();
        }
    }
    // The saved differences can also include definitions of option sets
    // that were never offered. Only return comparisons for these rules.
    if let Some(changes) = differences.as_object() {
        for (key, change) in changes {
            let target = match key.as_str() {
                BRANCH
                | "review.default_mode"
                | "review.require_blocking"
                | "review.require_read" => &mut rules,
                PATHS | RUBRIC | "options.default.blocking" | "options.default.non_blocking" => {
                    // A local override can still be compared with repository text.
                    if from_project(key) || change["repository"] != change["default"] {
                        &mut repository
                    } else {
                        &mut rules
                    }
                }
                _ => continue,
            };
            target["differences"][key] = fields(
                change,
                &["value", "source", "default", "repository", "change_id"],
            );
        }
    }
    rules["repository"] = repository;
    rules
}

/// What to say beside a null value that holds the repository's own text, and
/// would otherwise read as unset.
pub(super) fn withheld(key: &str, source: &str) -> Option<&'static str> {
    match source {
        "combined" => Some(
            "The repository's own file adds to the saved value. Read both with get_guidelines (rvw guidelines).",
        ),
        "repository"
            if matches!(key, GUIDELINES | RUBRIC | PATHS) || key.starts_with("options.") =>
        {
            Some(
                "The repository's own file sets this. Read it with get_guidelines (rvw guidelines).",
            )
        }
        _ => None,
    }
}

pub struct View<'a> {
    user: &'a User,
    scope: &'a str,
    project: Option<&'a Project>,
}
impl<'a> View<'a> {
    pub fn new(user: &'a User, scope: &'a str) -> Self {
        Self {
            user,
            scope,
            project: None,
        }
    }
    pub fn project(user: &'a User, project: &'a Project) -> Self {
        Self {
            user,
            scope: &project.scope,
            project: Some(project),
        }
    }
    fn local(&self, key: &str) -> Option<(&Value, &'static str)> {
        let lookup = |scope: &str| self.user.0.get(scope)?.get(key);
        if !self.scope.is_empty()
            && let Some(v) = lookup(self.scope)
        {
            return Some((v, "repository_override"));
        }
        lookup("").map(|v| (v, "user"))
    }
    pub fn resolve(&self, key: &str) -> (Value, &'static str) {
        let own = self.local(key);
        let project = self.project.and_then(|p| p.values.get(key));
        if let Some(p) = project {
            if matches!(key, "review.require_blocking" | "review.require_read") && p == true {
                return (p.clone(), "repository");
            }
            if key == "review.blocking_paths"
                && let Some((v, _)) = own
            {
                let paths = p
                    .as_array()
                    .unwrap()
                    .iter()
                    .chain(v.as_array().unwrap())
                    .collect::<Vec<_>>();
                return (json!(paths), "combined");
            }
            if own.is_none() {
                return (p.clone(), "repository");
            }
        }
        own.map(|(v, s)| (v.clone(), s)).unwrap_or_else(|| {
            (
                REGISTRY
                    .get(key)
                    .map(|d| d.default.clone())
                    .unwrap_or_default(),
                "default",
            )
        })
    }

    // An absent historical value differs from a known but withheld value.
    pub(super) fn history_value(&self, key: &str) -> Option<Value> {
        if self.project.is_some_and(|p| p.history_unavailable)
            && declaration(key).is_ok_and(|d| d.repository_file)
        {
            let (local, _) = self.local(key)?;
            if key == PATHS
                || (matches!(key, "review.require_blocking" | "review.require_read")
                    && local != true)
            {
                return None;
            }
        }
        Some(self.public_value(key).0)
    }

    // This is also the boundary for before/after values in durable history.
    pub fn public_value(&self, key: &str) -> (Value, &'static str) {
        let (value, source) = self.resolve(key);
        if withheld(key, source).is_some() {
            (Value::Null, source)
        } else {
            (value, source)
        }
    }
    pub fn value(&self, key: &str) -> Value {
        self.resolve(key).0
    }
    pub fn number(&self, key: &str) -> usize {
        self.value(key).as_u64().unwrap() as usize
    }
    fn keys(&self) -> BTreeSet<&str> {
        let mut keys = REGISTRY.keys().map(String::as_str).collect::<BTreeSet<_>>();
        for scope in ["", self.scope] {
            if let Some(map) = self.user.0.get(scope) {
                keys.extend(map.keys().map(String::as_str))
            }
        }
        if let Some(p) = self.project {
            keys.extend(p.values.keys().map(String::as_str))
        }
        keys
    }
    pub fn searchable_keys(&self) -> BTreeSet<&str> {
        self.keys()
            .into_iter()
            .filter(|key| {
                !key.starts_with(SET) || REGISTRY.contains_key(*key) || self.local(key).is_some()
            })
            .collect()
    }
    fn sets(&self) -> (Values, Values) {
        let mut own = Values::new();
        let mut project = Values::new();
        for key in self.keys() {
            if let Some(name) = key.strip_prefix(SET) {
                let local = View::new(self.user, self.scope).value(key);
                if !local.is_null() {
                    own.insert(name.into(), local);
                }
                if let Some(v) = self.project.and_then(|p| p.values.get(key)) {
                    project.insert(format!("repository:{name}"), v.clone());
                }
            }
        }
        (own, project)
    }
    fn options(&self) -> Result<OptionSets> {
        self.options_noting(&mut Rejected::new())
    }
    fn options_noting(&self, rejected: &mut Rejected) -> Result<OptionSets> {
        let (own, project) = self.sets();
        let mut default = |key: &str| {
            let (name, layer) = self.resolve(key);
            let name = name.as_str().unwrap();
            let qualified = format!("repository:{name}");
            if layer == "repository" && project.contains_key(&qualified) {
                Ok(qualified)
            } else if own.contains_key(name) {
                Ok(name.to_owned())
            } else {
                let reason = format!("{key} needs an available option set");
                if self.scope.is_empty() || layer == "repository_override" {
                    rejected
                        .entry(key.into())
                        .or_default()
                        .push(json!({"scope":self.scope,"value":name,"reason":reason}));
                }
                Err(invalid(reason))
            }
        };
        let blocking = default("options.default.blocking");
        let non_blocking = default("options.default.non_blocking");
        let (blocking, non_blocking) = match (blocking, non_blocking) {
            (Ok(blocking), Ok(non_blocking)) => (blocking, non_blocking),
            (a, b) => return Err(both(a.map(drop), b.map(drop)).unwrap_err()),
        };
        let sets = own
            .into_iter()
            .chain(project)
            .map(|(k, v)| Ok((k, serde_json::from_value(v["options"].clone())?)))
            .collect::<Result<_>>()?;
        Ok(OptionSets {
            blocking,
            non_blocking,
            sets,
        })
    }
    pub fn guidelines(&self) -> Result<Value> {
        let options = self.options()?;
        let (own, project) = self.sets();
        let local = View::new(self.user, self.scope);
        let mut result = json!({"guidance":local.value(GUIDELINES),"rubric":local.value(RUBRIC),
            "suggested_note_words":self.value("review.suggested_note_words"),
            "option_sets":options.sets.iter().filter(|(k,_)|!k.starts_with("repository:")).collect::<BTreeMap<_,_>>(),
            "descriptions":own.iter().filter_map(|(k,v)|Some((k,v.get("description")?))).collect::<BTreeMap<_,_>>(),
            "policy":{"default_mode":self.value("review.default_mode"),"require_blocking":self.value("review.require_blocking"),
                "require_read":self.value("review.require_read"),"blocking_paths":local.value(PATHS),
                "default_options":{}}});
        if let Some(p) = self.project
            && !p.values.is_empty()
        {
            let mut section = json!({"source":"repository","repo":p.scope,"option_sets":project});
            for (key, field) in [
                (GUIDELINES, "guidance"),
                (RUBRIC, "rubric"),
                (PATHS, "blocking_paths"),
            ] {
                if let Some(v) = p.values.get(key)
                    && (key != RUBRIC || self.local(key).is_none())
                {
                    section[field] = v.clone();
                }
            }
            result["repository"] = section;
        }
        for (mode, name) in [
            ("blocking", options.blocking),
            ("non_blocking", options.non_blocking),
        ] {
            if self.resolve(&format!("options.default.{mode}")).1 == "repository" {
                result["repository"]["default_options"][mode] = json!(name);
                result["policy"]["default_options"][mode] = Value::Null;
            } else {
                result["policy"]["default_options"][mode] = json!(name);
            }
        }
        if let Some(p) = self.project
            && !p.warnings.is_empty()
        {
            result["warnings"] = json!(p.warnings);
        }
        Ok(result)
    }
}
