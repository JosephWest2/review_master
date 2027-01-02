use super::*;
use rvw_core::{Mode, OptionSets};
use rvw_git::{Policy, Reader};
use std::{
    fs,
    io::Read,
    os::unix::fs::{MetadataExt, OpenOptionsExt},
    path::Path,
};
use toml_edit::{Document, TableLike};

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
            let instead = beside(text, line).unwrap_or_default();
            format!("line {line} sets a key or table that the file already has{instead}")
        } else {
            format!("line {line} is not valid TOML")
        })
    })
}

// A table cannot add to keys such as `viewer.tab_width = 4`, which this app writes. What
// to write in place of the first line in it. The text of a value can be private.
fn beside(text: &str, line: usize) -> Option<String> {
    let lines: Vec<_> = text.lines().map(str::trim).collect();
    let (above, from) = lines.split_at(line - 1);
    let header = |line: &&&str| line.starts_with('[');
    let name = from.first()?.strip_prefix('[')?.split_once(']')?.0.trim();
    let prefix = format!("{name}.");
    let root = above.iter().take_while(|l| !header(l));
    let root = root.filter_map(|l| l.strip_prefix(&prefix)?.split('=').next());
    let root: Vec<_> = root.map(str::trim).collect();
    let own = from[1..].iter().take_while(|l| !header(l));
    let own = own.filter(|l| !l.is_empty() && !l.starts_with('#'));
    let own: Vec<_> = own.filter_map(|l| l.split_once('=')).collect();
    // A key that is there too would be the next one that the file already has.
    if root.is_empty() || own.iter().any(|(key, _)| root.contains(&key.trim())) {
        return None;
    }
    let (key, value) = own.first().copied().unwrap_or(("…", ""));
    let value = value.split('#').next().unwrap_or_default().trim();
    let plain = value.parse::<bool>().is_ok() || value.parse::<i64>().is_ok();
    Some(format!(
        ". Instead of [{}], write its lines beside those above, with the whole name: {}.{} = {}",
        shown(name),
        shown(name),
        shown(key.trim()),
        if plain { value } else { "…" }
    ))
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

/// Why config.toml cannot be read as TOML and what to do, for the person.
pub(super) fn refused(dir: &Path, error: Error) -> Error {
    let Error::Invalid(problem) = error else {
        return error;
    };
    invalid(format!(
        "Cannot use {}: {problem}. Correct the file. Until then the last valid settings, or the defaults, stay in effect.",
        dir.join(CONFIG_FILE).display(),
    ))
}

/// An entry of config.toml that has no effect. The other entries have theirs.
#[derive(Clone, PartialEq)]
pub(super) struct Problem {
    pub scope: String,
    pub key: String,
    // While the file is read, the position in it.
    line: usize,
    reason: String,
    // Only of a declared setting that is not secret.
    pub value: Option<Value>,
    unknown: bool,
}

impl Problem {
    fn message(&self) -> String {
        let Self { key, reason, .. } = self;
        let named = if self.value.is_none() || reason.starts_with(key) {
            reason.clone()
        } else {
            format!("{key}: {reason}")
        };
        let hint = match nearest(&self.scope, key) {
            _ if !self.unknown => String::new(),
            Some(known) => format!(" Did you mean {known}?"),
            None => " Look for it with rvw config search.".into(),
        };
        format!(
            "{CONFIG_FILE} line {}: {}{}. The line has no effect.{hint}",
            self.line,
            place(&self.scope),
            named.trim_end_matches('.')
        )
    }
}

// How many typos apart two keys are, unless that is too many for a typo.
fn distance(name: &str, key: &str) -> Option<usize> {
    let most = 1 + key.len() / 8;
    (name.len().abs_diff(key.len()) <= most)
        .then(|| strsim::damerau_levenshtein(name, key))
        .filter(|n| *n <= most)
}

// The setting a mistyped key most likely stands for, of those that this place
// in the file can hold.
fn nearest(scope: &str, name: &str) -> Option<&'static str> {
    REGISTRY
        .values()
        .filter(|d| !d.secret && d.key != STYLESHEET && (scope.is_empty() || d.scope != "global"))
        .filter_map(|d| Some((distance(name, &d.key)?, d.key.as_str())))
        .min()
        .map(|(_, key)| key)
}

// A file for something else altogether should not fill every answer.
const SHOWN: usize = 20;

/// The entries without effect, for the person and agents.
pub(super) fn warnings(problems: &[Problem]) -> Vec<Value> {
    let mut messages: Vec<_> = problems.iter().take(SHOWN).map(Problem::message).collect();
    if problems.len() > SHOWN {
        messages.push(format!(
            "{CONFIG_FILE}: {} more lines have no effect.",
            problems.len() - SHOWN
        ));
    }
    messages
        .into_iter()
        .map(|message| json!({"code":"user_settings","message":message}))
        .collect()
}

/// Why a key cannot be saved for an address that is only kept.
pub(super) fn address_missing(problems: &[Problem]) -> Error {
    let lines: Vec<_> = problems
        .iter()
        .take(SHOWN)
        .map(|p| format!("line {} ({})", p.line, shown(&p.key)))
        .collect();
    invalid(format!(
        "The key was not saved, because {CONFIG_FILE} does not say its address. Correct {}, or set {ADDRESS} with the key.",
        lines.join(" or ")
    ))
}

/// The values that were refused, by setting.
pub(super) fn rejected(problems: &[Problem]) -> Rejected {
    let mut rows = Rejected::new();
    for p in problems {
        if let Some(value) = &p.value {
            rows.entry(p.key.clone())
                .or_default()
                .push(json!({"scope":p.scope, "value":value, "reason":p.reason}));
        }
    }
    rows
}

/// The same for the log. A credential can be pasted as the name of a setting, a
/// key or a file, so this has only the names of declared settings.
pub(super) fn logged(dir: &Path, problems: &[Problem]) -> String {
    let lines: Vec<_> = problems
        .iter()
        .take(SHOWN)
        .map(|p| {
            let name = if REGISTRY.contains_key(&p.key) || RETIRED.contains(&p.key.as_str()) {
                &p.key
            } else if p.unknown {
                "not a setting"
            } else if p.key.starts_with(SET) {
                "an option set"
            } else {
                "a repository"
            };
            format!("line {} ({name})", p.line)
        })
        .collect();
    let more = if problems.len() > SHOWN {
        " and more"
    } else {
        ""
    };
    format!(
        "Without effect in {}: {}{more}. Settings and rvw config search say why.",
        dir.join(CONFIG_FILE).display(),
        lines.join(", ")
    )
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

// Reads one section of the file. An entry without effect becomes a problem.
struct Section<'a> {
    dir: &'a Path,
    scope: &'a str,
    values: Values,
    // Where each value is in the file.
    places: BTreeMap<String, usize>,
    problems: &'a mut Vec<Problem>,
}

impl Section<'_> {
    fn problem(&mut self, key: String, at: usize, reason: String, value: Option<Value>) {
        self.problems.push(Problem {
            scope: self.scope.into(),
            key,
            line: at,
            reason,
            value,
            unknown: false,
        });
    }

    fn flatten(&mut self, prefix: &str, raw: Values, source: Option<&dyn TableLike>) {
        for (name, v) in raw {
            let at = position(source, &name);
            let key = if prefix.is_empty() {
                name.clone()
            } else {
                format!("{prefix}.{name}")
            };
            if RETIRED.contains(&key.as_str()) {
                let reason = format!("{key} is no longer a setting");
                self.problem(key, at, reason, None);
            } else if let Ok(d) = declaration(&key) {
                if d.secret {
                    let reason = format!(
                        "{key} is not allowed in this file. Remove it and set it in Settings"
                    );
                    self.problem(key, at, reason, None);
                    continue;
                }
                let checked = if key == STYLESHEET {
                    Err(invalid("Put the CSS in style.css beside config.toml"))
                } else if !self.scope.is_empty() && d.scope == "global" {
                    Err(invalid(format!("{key} cannot be set for one repository")))
                } else if self.values.contains_key(&key) {
                    Err(invalid(format!("{key} is set twice")))
                } else {
                    accept(&d, self.dir, v.clone())
                };
                match checked {
                    Ok(v) => {
                        self.places.insert(key.clone(), at);
                        self.values.insert(key, v);
                    }
                    Err(error) => self.problem(key, at, error.to_string(), Some(v)),
                }
            } else {
                match v {
                    Value::Object(map)
                        // How the parser gives a date.
                        if !map.contains_key("$__toml_private_datetime")
                            && (!map.is_empty()
                                || REGISTRY
                                    .keys()
                                    .any(|name| name.starts_with(&format!("{key}.")))) =>
                    {
                        let inner = source.and_then(|t| t.get(&name)?.as_table_like());
                        self.flatten(&key, map.into_iter().collect(), inner);
                    }
                    _ => {
                        let reason = format!("{} is not a setting", shown(&key));
                        self.problem(key, at, reason, None);
                        self.problems.last_mut().unwrap().unknown = true;
                    }
                }
            }
        }
    }
}

fn position(source: Option<&dyn TableLike>, name: &str) -> usize {
    source
        .and_then(|t| Some(t.key(name)?.span()?.start))
        .unwrap_or_default()
}

/// A value as Undo restores it. Null for one that has no effect.
pub(super) fn saved_value(dir: &Path, key: &str, value: &str) -> Result<Value> {
    let mut section = Section {
        dir,
        scope: "",
        values: Values::new(),
        places: BTreeMap::new(),
        problems: &mut vec![],
    };
    section.flatten("", table(&format!("{key} = {value}"))?, None);
    Ok(section.values.remove(key).unwrap_or_default())
}

/// What config.toml sets, and its entries that set nothing.
pub(super) struct Parsed {
    pub user: User,
    pub problems: Vec<Problem>,
}

impl User {
    pub fn read(dir: &Path) -> Result<Self> {
        let text = source(dir, CONFIG_FILE)?.unwrap_or_default();
        Ok(Self::parse(dir, &text)?.user)
    }
    /// Refuses only what is not TOML.
    pub(super) fn parse(dir: &Path, text: &str) -> Result<Parsed> {
        let mut raw = table(text)?;
        let doc = Document::parse(text).map_err(|_| invalid("Invalid settings TOML"))?;
        let doc: &dyn TableLike = doc.as_table();
        let mut user = Self::default();
        let mut problems = vec![];
        let mut places = BTreeMap::new();
        let repos = raw.remove("repo");
        let mut read = |scope: &str, raw, source| {
            let mut section = Section {
                dir,
                scope,
                values: Values::new(),
                places: BTreeMap::new(),
                problems: &mut problems,
            };
            section.flatten("", raw, source);
            if !section.values.is_empty() {
                user.0.insert(scope.into(), section.values);
                places.insert(scope.to_owned(), section.places);
            }
        };
        read("", raw, Some(doc));
        let mut wrong = vec![];
        let sections = doc.get("repo").and_then(|item| item.as_table_like());
        match repos {
            Some(Value::Object(repos)) => {
                for (scope, v) in repos {
                    let at = position(sections, &scope);
                    if !Path::new(&scope).is_absolute() {
                        wrong.push((at, format!(
                            "[repo.\"{}\"] needs the absolute path of the main worktree or bare repository",
                            shown(&scope)
                        )));
                    } else if let Value::Object(v) = v {
                        let source = sections.and_then(|t| t.get(&scope)?.as_table_like());
                        read(&scope, v.into_iter().collect(), source);
                    } else {
                        wrong.push((at, NO_TABLE.into()));
                    }
                }
            }
            Some(_) => wrong.push((position(Some(doc), "repo"), NO_TABLE.into())),
            None => {}
        }
        problems.extend(wrong.into_iter().map(|(line, reason)| Problem {
            scope: String::new(),
            key: "repo".into(),
            line,
            reason,
            value: None,
            unknown: false,
        }));
        for (scope, key, reason) in user.unavailable() {
            let value = at(&user, &scope, key).clone();
            put(&mut user, &scope, key, Value::Null);
            problems.push(Problem {
                line: places[&scope][key],
                scope,
                key: key.into(),
                reason,
                value: Some(value),
                unknown: false,
            });
        }
        problems.sort_by_key(|p| p.line);
        let (mut from, mut line) = (0, 1);
        for p in &mut problems {
            line += text[from..p.line].matches('\n').count();
            from = p.line;
            p.line = line;
        }
        Ok(Parsed { user, problems })
    }
    // The defaults that name an option set that is not there. A repository's own
    // section can use the sets outside it.
    fn unavailable(&self) -> Vec<(String, &'static str, String)> {
        let mut found = vec![];
        for scope in self.0.keys() {
            let view = View::new(self, scope);
            for key in ["options.default.blocking", "options.default.non_blocking"] {
                if let Some(name) = at(self, scope, key).as_str()
                    && view.value(&format!("{SET}{name}")).is_null()
                {
                    let reason = format!("{key} needs an available option set");
                    found.push((scope.clone(), key, reason));
                }
            }
        }
        found
    }
    pub fn validate(&self) -> Result<()> {
        let problems: Vec<_> = self
            .unavailable()
            .into_iter()
            .map(|(scope, _, reason)| format!("{}{reason}", place(&scope)))
            .collect();
        if problems.is_empty() {
            Ok(())
        } else {
            Err(invalid(problems.join("\n")))
        }
    }
}

const NO_TABLE: &str = "repo needs a table for each repository path";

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
        let (own, project) = self.sets();
        let default = |key: &str| {
            let (name, layer) = self.resolve(key);
            let name = name.as_str().unwrap();
            let qualified = format!("repository:{name}");
            if layer == "repository" && project.contains_key(&qualified) {
                Ok(qualified)
            } else if own.contains_key(name) {
                Ok(name.to_owned())
            } else {
                Err(invalid(format!("{key} needs an available option set")))
            }
        };
        let blocking = default("options.default.blocking")?;
        let non_blocking = default("options.default.non_blocking")?;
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
