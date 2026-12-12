use super::*;
use rvw_core::{Mode, OptionSets};
use rvw_git::{Policy, Reader};
use std::{fs, io::Read, path::Path};

pub type Values = BTreeMap<String, Value>;
#[derive(Default, Clone, PartialEq)]
pub struct User(pub BTreeMap<String, Values>);

fn read(path: &Path) -> Result<String> {
    let mut content = String::new();
    fs::File::open(path)?
        .take((2 << 20) + 1)
        .read_to_string(&mut content)?;
    if content.len() > 2 << 20 {
        return Err(invalid("Settings file exceeds 2 MiB"));
    }
    Ok(content)
}

fn table(text: &str) -> Result<Values> {
    toml::from_str(text).map_err(|_| invalid("Invalid settings TOML"))
}

fn flatten(
    prefix: &str,
    raw: Values,
    values: &mut Values,
    dir: Option<&Path>,
    scoped: bool,
) -> Result<()> {
    for (name, mut v) in raw {
        let key = if prefix.is_empty() {
            name
        } else {
            format!("{prefix}.{name}")
        };
        if let Ok(d) = declaration(&key) {
            if d.secret || (dir.is_none() && !d.repository_file) || (scoped && d.scope == "global")
            {
                return Err(invalid(format!(
                    "{key} is not allowed in this file or scope"
                )));
            }
            if let Some(dir) = dir
                && key.starts_with("guidance.")
                && let Some(file) = v["markdown"].as_str()
            {
                if !file.ends_with(".md")
                    || file.contains('/')
                    || v.as_object().unwrap().len() != 1
                    || fs::symlink_metadata(dir.join(file))?
                        .file_type()
                        .is_symlink()
                {
                    return Err(invalid(
                        "Expected a markdown file in the settings directory",
                    ));
                }
                v = json!(read(&dir.join(file))?);
            }
            d.check(&v)?;
            if values.insert(key, v).is_some() {
                return Err(invalid("Duplicate setting"));
            }
        } else if v.is_object() && !v.as_object().unwrap().is_empty() {
            flatten(&key, serde_json::from_value(v)?, values, dir, scoped)?;
        } else {
            return Err(invalid("Unknown setting. See config schema."));
        }
    }
    Ok(())
}

impl User {
    pub fn read(dir: &Path) -> Result<Self> {
        let path = dir.join("config.toml");
        if !path.try_exists()? {
            return Ok(Self::default());
        }
        let mut raw = table(&read(&path)?)?;
        let mut user = Self::default();
        if let Some(repos) = raw.remove("repo") {
            let repos: BTreeMap<String, Values> =
                serde_json::from_value(repos).map_err(|_| invalid("Expected repository tables"))?;
            for (scope, values) in repos {
                if !Path::new(&scope).is_absolute() {
                    return Err(invalid("Use the absolute main worktree path"));
                }
                flatten(
                    "",
                    values,
                    user.0.entry(scope).or_default(),
                    Some(dir),
                    true,
                )?;
            }
        }
        flatten(
            "",
            raw,
            user.0.entry(String::new()).or_default(),
            Some(dir),
            false,
        )?;
        user.0.retain(|_, values| !values.is_empty());
        user.validate()?;
        Ok(user)
    }
    pub fn validate(&self) -> Result<()> {
        for scope in self.0.keys().map(String::as_str).chain([""]) {
            let view = View::new(self, scope);
            view.options()?;
        }
        Ok(())
    }
    pub fn write(&self, dir: &Path) -> Result<()> {
        use std::io::Write;
        fs::create_dir_all(dir)?;
        let mut root = json!({});
        for (scope, values) in &self.0 {
            for (key, value) in values {
                if key == SECRET {
                    continue;
                }
                let mut dest = if scope.is_empty() {
                    &mut root
                } else {
                    &mut root["repo"][scope]
                };
                for k in key.split('.') {
                    dest = &mut dest[k]
                }
                *dest = if key.starts_with("guidance.")
                    && value
                        .as_str()
                        .is_some_and(|s| s.len() > 512 || s.contains('\n'))
                {
                    let text = value.as_str().unwrap();
                    let name = format!(
                        "{key}-{}.md",
                        blake3::hash(format!("{scope}\0{text}").as_bytes())
                    );
                    let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
                    tmp.write_all(text.as_bytes())?;
                    tmp.persist(dir.join(&name)).map_err(|e| e.error)?;
                    json!({"markdown":name})
                } else {
                    value.clone()
                };
            }
        }
        let text = toml::to_string_pretty(&root)
            .map_err(|_| invalid("Cannot store these settings in TOML"))?;
        if text.len() > 2 << 20 {
            return Err(invalid("Settings file exceeds 2 MiB"));
        }
        let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
        tmp.write_all(text.as_bytes())?;
        tmp.as_file().sync_all()?;
        tmp.persist(dir.join("config.toml")).map_err(|e| e.error)?;
        Ok(())
    }
}

#[derive(Default, Clone)]
pub struct Project {
    pub scope: String,
    pub values: Values,
    rubric: Option<String>,
}

fn repo_error(e: anyhow::Error) -> Error {
    if rvw_git::exhausted(&e) {
        Error::Descriptors
    } else {
        invalid("Cannot read settings from the default branch")
    }
}

impl Project {
    pub fn load(reader: &Reader, user: &User) -> Result<Self> {
        let scope = reader
            .main_worktree()
            .map_err(repo_error)?
            .into_os_string()
            .into_string()
            .map_err(|_| invalid("Expected a UTF-8 repository path"))?;
        let branch = View::new(user, &scope).value("repository.default_branch");
        let mut files = reader
            .project_files(branch.as_str().unwrap())
            .map_err(repo_error)?;
        let mut values = Values::new();
        if let Some(config) = files.remove(".review-master/config.toml") {
            flatten("", table(&config)?, &mut values, None, true)?;
        }
        if let Some(text) = files.remove(".review-master/guidance.md") {
            values.insert(GUIDELINES.into(), json!(text));
        }
        let project = Project {
            scope,
            values,
            rubric: files.remove(".review-master/rubric.md"),
        };
        View::project(user, &project).options()?;
        Ok(project)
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
        if key == RUBRIC
            && own.is_none()
            && let Some(v) = self.project.and_then(|p| p.rubric.as_ref())
        {
            return (json!(v), "repository");
        }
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
    pub fn value(&self, key: &str) -> Value {
        self.resolve(key).0
    }
    pub fn number(&self, key: &str) -> usize {
        self.value(key).as_u64().unwrap() as usize
    }
    pub fn keys(&self) -> BTreeSet<&str> {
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
                "require_read":self.value("review.require_read"),"blocking_paths":self.value("review.blocking_paths"),
                "default_options":{"blocking":options.blocking,"non_blocking":options.non_blocking}}});
        if let Some(p) = self.project
            && (!p.values.is_empty() || p.rubric.is_some())
        {
            let mut section = json!({"source":"repository","repo":p.scope,"option_sets":project});
            if let Some(v) = p.values.get(GUIDELINES) {
                section["guidance"] = v.clone()
            }
            if self.local(RUBRIC).is_none() {
                if let Some(v) = &p.rubric {
                    section["rubric"] = json!(v)
                } else if let Some(v) = p.values.get(RUBRIC) {
                    section["rubric"] = v.clone()
                }
            }
            result["repository"] = section;
        }
        Ok(result)
    }
    pub fn policy(&self) -> Result<Policy> {
        let g = self.guidelines()?;
        let policy = &g["policy"];
        Ok(Policy {
            sets: self.options()?,
            default_mode: serde_json::from_value::<Mode>(policy["default_mode"].clone())?,
            require_blocking: policy["require_blocking"] == true,
            require_read: policy["require_read"] == true,
            blocking_paths: serde_json::from_value(policy["blocking_paths"].clone())?,
            rules: json!({"policy":policy,"rubric":g["rubric"],"repository_rubric":g["repository"]["rubric"]}),
        })
    }
}
