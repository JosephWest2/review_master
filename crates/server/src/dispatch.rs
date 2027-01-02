//! Translate the public, flat code fields at the boundary of the generic store.
use crate::{
    Api,
    operations::{self, Action, Operation},
    turns::Turn,
};
use rvw_core::{self as core, Error, Id, Result, Target};

use serde::de::DeserializeOwned;
use serde_json::{Map, Value, json};
use std::path::PathBuf;

fn invalid(message: impl Into<String>) -> Error {
    Error::Invalid(message.into())
}
fn decode<T: DeserializeOwned>(v: Value) -> Result<T> {
    serde_json::from_value(v).map_err(|e| invalid(rvw_core::misfit(&e)))
}
/// One of the choices that a page sends together when it goes away.
#[derive(serde::Deserialize)]
struct Choice {
    action: String,
    input: Map<String, Value>,
}
/// Whether a page's request ticks an entry off or marks a file as read.
fn chooses(action: &str, v: &Value) -> bool {
    matches!(action, "check_item" | "check_range") || action == "read_files" && !v["mark"].is_null()
}
/// What its turn is about: a list, or the marks in a comparison.
pub(crate) fn line_of(action: &str, v: &Value) -> String {
    let marks = action == "read_files";
    let version = marks.then(|| &v["exploration_id"]);
    json!([marks, v["repo"], v["list_id"], v["review_id"], version]).to_string()
}
pub(super) fn review(v: &Value) -> Result<Id> {
    core::review_id::parse::<serde_json::Error>(v.as_str().unwrap_or_default())
        .map_err(|_| invalid("Expected a review id such as rv_1"))
}
fn thread(v: &Value) -> Result<Id> {
    core::thread_id::parse::<serde_json::Error>(v.as_str().unwrap_or_default())
        .map_err(|_| invalid("Expected a thread id such as th_1"))
}

fn validate(op: &Operation, v: &Value) -> Result<()> {
    let obj = v
        .as_object()
        .ok_or_else(|| invalid("Expected a JSON object"))?;
    for &name in op.required {
        if !obj.contains_key(name) {
            return Err(invalid(format!("Missing {name}")));
        }
    }
    let schema = op.input();
    for (name, value) in obj {
        let rule = &schema["properties"][name];
        if rule.is_null() {
            if op.action == Action::Show && name == "tour" {
                return Err(invalid(crate::operations::TOUR));
            }
            return Err(invalid(format!(
                "Unknown field {} for {}",
                core::quoted(name),
                op.name
            )));
        }
        let valid = if let Some(values) = rule["enum"].as_array() {
            values.contains(value)
        } else {
            match rule["type"].as_str() {
                Some("integer") => value.as_u64().is_some_and(|n| {
                    n > 0
                        && if name == "id" {
                            i64::try_from(n).is_ok()
                        } else {
                            u32::try_from(n).is_ok()
                        }
                }),
                Some("array") => value.is_array(),
                Some("object") => value.as_object().is_some_and(|fields| {
                    name != "environment" || fields.values().all(Value::is_string)
                }),
                Some("boolean") => value.is_boolean(),
                _ if name == "wait" => value.is_boolean() || value.is_u64(),
                _ => {
                    value.is_string()
                        || (op.action == Action::Show
                            && name == "files"
                            && (value.is_object() || value.is_null()))
                        || (op.action == Action::Show && name == "compare" && value.is_u64())
                        || (matches!(name.as_str(), "base" | "cursor") && value.is_null())
                        || (name == "options" && value.is_array())
                }
            }
        };
        if !valid {
            let mut message = format!("Invalid {name} for {}", op.name);
            if let Some(values) = rule["enum"].as_array() {
                let values: Vec<_> = values.iter().filter_map(Value::as_str).collect();
                message += &format!(". Expected one of {}.", values.join(", "));
            } else if name == "environment" {
                message += r#". Expected an object of texts, such as {"PATH":"/usr/bin"}."#;
            }
            return Err(invalid(message));
        }
    }
    if op.action == Action::List && obj.contains_key("repo") == (v["all_repositories"] == true) {
        return Err(invalid("Give either repo or all_repositories: true"));
    }
    if op.action == Action::Add
        && !matches!(
            (
                obj.contains_key("repo"),
                obj.contains_key("review_id"),
                obj.contains_key("revision")
            ),
            (true, false, false) | (_, true, true)
        )
    {
        return Err(invalid("Give repo or both review_id and revision"));
    }
    if op.action == Action::Add
        && obj.contains_key("review_id")
        && let Some(name) = ["quiet", "list_id"].iter().find(|k| obj.contains_key(**k))
    {
        return Err(invalid(format!("{name} is for a repository's list")));
    }
    if op.action == Action::Wait
        && !matches!(
            (
                obj.contains_key("reviews"),
                obj.contains_key("session"),
                obj.contains_key("repo")
            ),
            (true, false, _) | (false, true, false) | (false, false, true)
        )
    {
        return Err(invalid("Watch one of reviews, session or repo"));
    }
    Ok(())
}

pub(super) fn valid_item_id(id: &str) -> bool {
    !id.is_empty()
        && id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-'))
}

// Only the store supplies authors. Remaining fields are checked by the code kind.
fn unpack_items(input: &mut Value) -> Result<()> {
    if let Some(items) = input.get_mut("items").and_then(Value::as_array_mut) {
        for item in items {
            let mut target = item.take();
            let fields = target
                .as_object_mut()
                .ok_or_else(|| invalid("Expected a reading list item"))?;
            let id = fields.remove("id").unwrap_or(json!(""));
            if !id
                .as_str()
                .is_some_and(|s| s.is_empty() || valid_item_id(s))
            {
                return Err(invalid(
                    "Use letters, digits, underscores or dashes in an item id",
                ));
            }
            for name in ["lines", "base_lines"] {
                let ranges = fields.get(name).and_then(Value::as_array);
                if ranges.is_some_and(|all| all.iter().any(Value::is_number)) {
                    return Err(invalid(format!(
                        "Give {name} as a list of ranges, such as [[12,30]]"
                    )));
                }
            }
            let section = match (fields.remove("section"), fields.remove("priority")) {
                (Some(_), Some(_)) => return Err(invalid("Give only one section title")),
                (Some(Value::String(s)), None) | (None, Some(Value::String(s))) => Some(s),
                (None, None) => None,
                _ => return Err(invalid("Expected a section title")),
            };
            let note = fields.remove("note").unwrap_or(json!(""));
            *item = json!({"id":id,"section":section,"note":note,"target":target});
        }
    }
    Ok(())
}

fn items(values: &[core::Item], url: Option<&str>) -> Value {
    Value::Array(
        values
            .iter()
            .map(|item| {
                let mut result = item.target.clone();
                result["id"] = json!(item.id);
                if let Some(section) = &item.section {
                    result["section"] = json!(section);
                }
                result["note"] = json!(item.note);
                result["added_by"] = json!(item.added_by);
                if let Some(url) = url {
                    result["url"] = json!(format!("{url}/{}", item.id));
                }
                result
            })
            .collect(),
    )
}
// What the reader has ticked in an item with several ranges. Agents read it,
// and only the reader writes it.
fn add_progress(
    result: &mut Value,
    items: &[core::Item],
    checks: &std::collections::BTreeMap<String, core::CheckOff>,
    partial: &core::Partial,
) {
    for (result, item) in result.as_array_mut().into_iter().flatten().zip(items) {
        let read = checks.contains_key(&item.id);
        let ticks = partial.get(&item.id);
        let ranges = item.ranges();
        if ranges.len() < 2 {
            continue;
        }
        let ranges: Vec<_> = ranges
            .into_iter()
            .map(|(range, lines)| {
                let read = read || ticks.is_some_and(|t| t.contains(&range));
                json!({"side":range.side,"index":range.index,"lines":lines,"read":read})
            })
            .collect();
        result["progress"] = json!({"read":read,"ranges":ranges});
    }
}
fn list(value: core::ReadingList) -> Value {
    json!({"list_id":core::list_id::format(value.id),"repo":value.scope,"title":value.title,
        "items":items(&value.items,None)})
}
/// The list with the id in the call, or the one that the store takes without it.
pub(crate) fn list_target(scope: String, id: Option<&Value>) -> Result<Target> {
    let kind = "code".into();
    let Some(id) = id else {
        return Ok(Target::Scope { scope, kind });
    };
    let list = core::list_id::parse::<serde_json::Error>(id.as_str().unwrap_or_default())
        .map_err(|_| invalid("Expected a list id such as rl_1"))?;
    Ok(Target::List { scope, list })
}
fn revision(r: &core::Revision, url: Option<&str>) -> Value {
    let mut result = r.payload.clone();
    for name in ["head", "base"] {
        if let Some(side) = result[name].as_object_mut() {
            side.remove("manifest");
        }
    }
    result["revision"] = json!(r.number);
    result["items"] = items(&r.items, url);
    if r.repository_options {
        result["options"] = json!([]);
        result["repository"] = json!({"source":"repository", "options":r.options});
    } else {
        result["options"] = json!(r.options);
    }
    result["warnings"] = json!(r.warnings);
    result
}

// Keep the same attribution on a delivered answer, including in wait events.
fn attribute_answer(answer: &mut Value) {
    if answer["repository_options"] == true
        && let Some(option) = answer
            .as_object_mut()
            .and_then(|fields| fields.remove("option"))
    {
        answer["repository"] = json!({"source":"repository","option":option});
    }
}

impl Api {
    pub(super) async fn command_line(&self, op: &Operation, input: Value) -> Result<Value> {
        validate(op, &input)?;
        if !op.settings() || input.get("caller").is_some() {
            return Err(invalid("Supply a caller session"));
        }
        self.settings_operation(op, "command_line".into(), input)
            .await
    }

    fn url(&self, id: Id) -> String {
        format!("{}/r/{}", self.origin, core::review_id::format(id))
    }
    fn receipt(&self, receipt: core::Receipt) -> Value {
        let url = self.url(receipt.review);
        let mut result = revision(&receipt.revision, Some(&url));
        if let Some(warnings) = result["warnings"].as_array_mut() {
            let settings = self.settings.snapshot();
            warnings.retain_mut(|warning| {
                let Some(code) = warning["code"].as_str() else {
                    return true;
                };
                let message = settings.text(&format!("guidance.warnings.{code}"));
                if message.is_empty() {
                    // Omitted files and retention failures describe the snapshot itself.
                    return !matches!(code, "unlisted_changes" | "range_outside_change");
                }
                warning["message"] = json!(message);
                true
            });
        }
        result["url"] = json!(url);
        result["review_id"] = json!(core::review_id::format(receipt.review));
        result["mode"] = json!(receipt.mode);
        result["carried"] = json!(receipt.carried);
        result
    }

    pub(crate) async fn scope(&self, path: &str, action: Action) -> Result<String> {
        let name = self.resolve_scope(path, action).await?;
        if !matches!(
            action,
            Action::Gate
                | Action::AttachIndex
                | Action::DetachIndex
                | Action::BuildIndex
                | Action::CancelBuild
                | Action::ListIndexers
        ) {
            self.store.register_scope(name.clone()).await?;
        }
        Ok(name)
    }

    /// The last used first, and those whose folder is gone at the end. A disk that does
    /// not answer holds up one thread, and the list only for a moment.
    pub(crate) async fn repositories(&self) -> Result<Vec<String>> {
        let all = self.store.repositories().await?;
        let mut sorted = all.clone();
        let turn = self.folders.clone();
        let sort = async {
            let turn = turn.lock_owned().await;
            tokio::task::spawn_blocking(move || {
                let _turn = turn;
                sorted.sort_by_cached_key(|path| !std::path::Path::new(path).is_dir());
                sorted
            })
            .await
        };
        Ok(
            tokio::time::timeout(std::time::Duration::from_millis(250), sort)
                .await
                .map_or(all, |sorted| sorted.unwrap_or_default()),
        )
    }

    /// The repository of a path, without adding it to the reader's list.
    async fn resolve_scope(&self, path: &str, action: Action) -> Result<String> {
        let path = PathBuf::from(path);
        if !path.is_absolute() {
            return Err(invalid("Send an absolute repository path to the daemon"));
        }
        let code = self.code.clone();
        tokio::task::spawn_blocking(move || {
            let path = path
                .canonicalize()
                .map_err(|_| invalid("Repository path does not exist or is inaccessible"))?;
            if !path.is_dir() {
                return Err(invalid("Expected a directory"));
            }
            let home = std::env::home_dir().and_then(|p| p.canonicalize().ok());
            let forbidden =
                |p: &std::path::Path| p.parent().is_none() || Some(p) == home.as_deref();
            if forbidden(&path) {
                return Err(invalid(
                    "The home directory and the filesystem root cannot be opened, nor a file directly in them. Choose a directory further in",
                ));
            }
            let works_without_tree = matches!(
                action,
                Action::Add | Action::GetList | Action::SetList | Action::RemoveList | Action::Wait
            );
            for root in path.ancestors() {
                if root.file_name().is_some_and(|n| n == ".git") {
                    return Err(invalid("Choose a working directory outside Git metadata"));
                }
                let found = rvw_git::repository_at(root)
                    .map_err(|e| rvw_git::unreadable(&e.into(), "Cannot inspect the repository path"))?;
                let Some(found) = found else {
                    continue;
                };
                if forbidden(root) {
                    return Err(invalid("Expected a Git working tree"));
                }
                let bare = found == rvw_git::Repository::Bare;
                if bare && (root != path || root.ancestors().any(|p| p.ends_with(".git"))) {
                    return Err(invalid("Choose a working directory outside Git metadata"));
                }
                let failed = |e| rvw_git::unreadable(&e, "Git failed to check the working tree");
                let reader = code
                    .reader(
                        root.to_str()
                            .ok_or_else(|| invalid("Expected a UTF-8 path"))?,
                    )
                    .map_err(failed)?;
                let checkout = reader.is_worktree_root().map_err(failed)?;
                if bare {
                    if works_without_tree {
                        break;
                    }
                    return Err(invalid(format!(
                        "{} is a bare repository, which has no working tree. Use a checkout of it.",
                        root.display()
                    )));
                }
                if !checkout {
                    return Err(invalid("Expected a Git working tree"));
                }
                if reader.in_empty_submodule(&path).map_err(failed)? {
                    return Err(invalid(format!(
                        "{} is in a submodule that is not checked out. Run git submodule update --init, or choose a directory of {}.",
                        path.display(),
                        root.display()
                    )));
                }
                return root
                    .to_str()
                    .map(String::from)
                    .ok_or_else(|| invalid("Expected a UTF-8 path"));
            }
            if !works_without_tree {
                return Err(invalid("This operation needs a Git working tree"));
            }
            path.into_os_string()
                .into_string()
                .map_err(|_| invalid("Expected a UTF-8 path"))
        })
        .await
        .map_err(|_| Error::Panic)?
    }

    pub(super) async fn dispatch(
        &self,
        op: &Operation,
        caller: core::AgentSession,
        mut v: Value,
    ) -> Result<Value> {
        use Action::*;
        validate(op, &v)?;
        let session = caller.into_name();
        if v.get("caller").is_some_and(|s| s != &session)
            || op.action == Submit && v.get("session").is_some_and(|s| s != &session)
        {
            return Err(invalid("Use the caller session for this request"));
        }
        self.check_repo(op, &mut v).await?;
        if op.viewer() {
            self.store.heartbeat(session.clone()).await?;
            return self.viewer_action(op.action, session, v).await;
        }
        if op.settings() || op.action == Guidelines {
            self.store.heartbeat(session.clone()).await?;
            return self
                .settings_operation(op, format!("agent:{session}"), v)
                .await;
        }
        if matches!(op.action, Submit | Revise) {
            let _ = self.settings.reload().await;
        }
        unpack_items(&mut v)?;
        let db = &self.store;
        let key = decode(v["key"].clone())?;
        let scope = match v["repo"].as_str() {
            Some(path) if op.action == List && v["open_threads"] == true => {
                self.scope(path, GetList).await?
            }
            Some(path) => self.scope(path, op.action).await?,
            None => String::new(),
        };
        if matches!(op.action, List | GetList) {
            db.heartbeat(session.clone()).await?;
        }
        let kind = "code".to_owned();
        Ok(match op.action {
            AttachIndex | DetachIndex => {
                let file = if op.action == AttachIndex {
                    Some(decode(v["file"].take())?)
                } else {
                    None
                };
                let language = v["language"].as_str();
                let language = language.map(crate::indexing::slot).transpose()?;
                let project = v["project"].as_str();
                let project = project.map(crate::indexing::spelled).transpose()?;
                self.change_index(
                    scope,
                    decode(v["commit"].take())?,
                    file,
                    (language, project),
                )
                .await?
            }
            BuildIndex | ListIndexers | CancelBuild | InstallIndexer | RemoveIndexer => {
                let whole = v.get("language").is_none() && v.get("project").is_none();
                let result = self.indexing(op.action, scope.clone(), v).await?;
                if op.action == BuildIndex {
                    self.agreed(&scope, format!("agent:{session}"), whole, false)
                        .await;
                }
                result
            }
            Guidelines | Find | Change | GetSetting | SettingsList | Unset | Log | Undo
            | Schema | Guidance | Context | Show | Annotate => unreachable!(),
            Submit | Revise => {
                let mut payload = json!({});
                for k in ["head", "base", "compare"] {
                    if let Some(value) = v.as_object_mut().unwrap().remove(k) {
                        payload[k] = value;
                    }
                }
                v["payload"] = payload;
                if op.action == Submit {
                    v["kind"] = json!(kind);
                    v["scope"] = json!(scope);
                    let use_default = v.get("mode").is_none();
                    for (k, default) in [
                        ("title", json!(v["payload"]["head"])),
                        ("agent", json!(session)),
                        ("mode", crate::settings::Snapshot::builtin_mode()),
                        ("items", json!([])),
                        ("summary", json!("")),
                    ] {
                        v.as_object_mut().unwrap().entry(k).or_insert(default);
                    }
                    self.receipt(
                        db.submit_with_mode(session, key, decode(v)?, use_default)
                            .await?,
                    )
                } else {
                    v.as_object_mut()
                        .unwrap()
                        .entry("notes")
                        .or_insert(json!(""));
                    self.receipt(db.revise(session, key, decode(v)?).await?)
                }
            }
            Amend => {
                let fields = v.as_object_mut().unwrap();
                let mut take = |names: &[&str]| {
                    names
                        .iter()
                        .filter_map(|k| Some(((*k).to_owned(), fields.remove(*k)?)))
                        .collect::<serde_json::Map<_, _>>()
                };
                let payload = take(&["head", "base", "compare"]);
                let mut submitted = take(&["agent", "session", "follows", "options"]);
                if !payload.is_empty() {
                    submitted.insert("payload".into(), payload.into());
                }
                let submitted = (!submitted.is_empty())
                    .then(|| decode(submitted.into()))
                    .transpose()?;
                let receipt = db.amend_with(session, key, decode(v)?, submitted).await?;
                // Show which of the two reasons the call set.
                let reasons =
                    [&receipt.revision.why, &receipt.revision.notes_why].map(|r| json!(r));
                let mut result = self.receipt(receipt);
                [result["why"], result["notes_why"]] = reasons;
                result
            }
            Add => {
                let (target, url) = if scope.is_empty() {
                    let id = review(&v["review_id"])?;
                    (
                        Target::Review {
                            review: id,
                            revision: decode(v["revision"].take())?,
                        },
                        Some(self.url(id)),
                    )
                } else {
                    (list_target(scope.clone(), v.get("list_id"))?, None)
                };
                let added = db
                    .add_items(
                        session.clone(),
                        key,
                        target.clone(),
                        decode(v["items"].take())?,
                    )
                    .await?;
                let mut result = json!({"items":items(&added,url.as_deref())});
                // A retry can come after the list was removed.
                if url.is_none()
                    && let Ok(view) = db.list_view_for(Some(session.clone()), target).await
                    && added
                        .first()
                        .is_some_and(|new| view.list.items.iter().any(|i| i.id == new.id))
                {
                    result["list_id"] = json!(core::list_id::format(view.list.id));
                    result["title"] = json!(view.list.title);
                    if v["quiet"] != true {
                        self.show_list(session, &view.list, added.first(), &mut result)
                            .await;
                    }
                }
                result
            }
            SetList => {
                let id = match list_target(String::new(), v.get("list_id"))? {
                    Target::List { list, .. } => list,
                    _ => 0,
                };
                let input = core::ReadingList {
                    id,
                    scope,
                    kind,
                    title: decode(v["title"].take())?,
                    items: decode(v["items"].take())?,
                };
                let shows = v["quiet"] != true && !input.items.is_empty();
                let saved = db.set_reading_list(session.clone(), key, input).await?;
                let saved = self.items_now(saved).await?;
                let mut result = list(saved.clone());
                if shows {
                    self.show_list(session, &saved, saved.items.first(), &mut result)
                        .await;
                }
                result
            }
            GetList => {
                let target = list_target(scope.clone(), v.get("list_id"))?;
                let mut view = db.list_view_for(Some(session), target).await?;
                view.list = self.items_now(view.list).await?;
                let (id, items) = (view.list.id, view.list.items.clone());
                let mut result = list(view.list);
                add_progress(&mut result["items"], &items, &view.checks, &view.partial);
                let mut others = db.reading_lists(Some(scope)).await?;
                others.retain(|list| list.id != id);
                if !others.is_empty() {
                    result["lists"] = json!(others);
                }
                result
            }
            RemoveList => {
                let target = list_target(scope, v.get("list_id"))?;
                db.remove_reading_list(session, key, target).await?;
                json!({"removed":true})
            }
            EditHeld => {
                let body: Option<String> = decode(v["body"].take())?;
                if body.is_some() == (v["discard"] == true) {
                    return Err(invalid("Give the new body, or discard"));
                }
                let discarded = body.is_none();
                let thread = v.get("thread_id").map(thread).transpose()?;
                let text = decode(v["comment"].take())?;
                db.edit_held(review(&v["review_id"])?, thread, text, body)
                    .await?;
                json!({"discarded":discarded})
            }
            Withdraw => {
                db.withdraw(session, key, review(&v["review_id"])?).await?;
                json!({"withdrawn":true})
            }
            Decide => {
                let mut summary = json!(db.record_decision(session, key, decode(v)?).await?);
                attribute_answer(&mut summary["response"]);
                json!({"review":summary})
            }
            StartThread => {
                let (target, snapshot) = match (
                    v.get("review_id"),
                    v.get("revision"),
                    v.get("exploration_id"),
                ) {
                    (Some(id), Some(n), None) => (
                        Target::Review {
                            review: review(id)?,
                            revision: decode(n.clone())?,
                        },
                        None,
                    ),
                    (None, None, Some(id)) => {
                        let id: String = decode(id.clone())?;
                        let (id, shot) = self.exploration(&id).await?;
                        let (target, revision) = shot.thread_target(id);
                        (target, Some(revision))
                    }
                    _ => {
                        return Err(invalid(
                            "Give review_id and revision together, or exploration_id alone",
                        ));
                    }
                };
                let anchor = v["anchor"].take();
                if anchor
                    .as_object()
                    .is_some_and(|fields| fields.values().any(Value::is_null))
                {
                    return Err(invalid(
                        "Omit unused anchor fields instead of setting them to null",
                    ));
                }
                let id = db
                    .start_thread(
                        session,
                        key,
                        target,
                        anchor,
                        decode(v["body"].take())?,
                        snapshot,
                    )
                    .await?;
                json!({"thread_id":core::thread_id::format(id)})
            }
            Reply => json!({"thread":db.reply(session,key,decode(v)?).await?}),
            Status => {
                let id = review(&v["review_id"])?;
                let state = db.get_review_at(id, decode(v["revision"].take())?).await?;
                let url = self.url(id);
                // Item links always open the latest list, where an id can mean something else.
                let latest = state.revision.number == state.review.latest_revision;
                let mut rev = revision(&state.revision, latest.then_some(&url));
                add_progress(
                    &mut rev["items"],
                    &state.revision.items,
                    &state.checks,
                    &state.partial,
                );
                rev["title"] = json!(state.revision.title);
                rev["notes"] = json!(state.revision.notes);
                rev["summary"] = json!(state.revision.summary);
                rev["why"] = json!(state.revision.why);
                rev["notes_why"] = json!(state.revision.notes_why);
                rev["rules"] = crate::settings::agent_rules(&state.revision.rules);
                rev["response"] = json!(state.response);
                attribute_answer(&mut rev["response"]);
                let mut summary = json!(state.review);
                attribute_answer(&mut summary["response"]);
                json!({"review":summary,"revision":rev,"url":url,"threads":state.threads,
                       "thread_state":"current","pin_pending":state.pin_pending})
            }
            List if v["all_repositories"] == true => {
                let open_for = (v["open_threads"] == true).then_some(session);
                let mut reviews = db.inbox_summaries(open_for).await?;
                if let Some(status) = v.get("status") {
                    reviews.retain(|r| json!(r.status) == *status);
                }
                json!({"reviews":reviews,"threads":[]})
            }
            List => {
                let (mut reviews, threads) = if v["open_threads"] == true {
                    db.list_open(scope, session).await?
                } else {
                    (db.list(scope).await?, vec![])
                };
                if let Some(status) = v.get("status") {
                    reviews.retain(|r| json!(r.status) == *status);
                }
                let mut result = json!({"reviews":reviews,"threads":threads});
                for review in result["reviews"].as_array_mut().unwrap() {
                    attribute_answer(&mut review["response"]);
                }
                result
            }
            Wait => {
                let watch = if let Some(ids) = v["reviews"].as_array() {
                    if ids.is_empty() {
                        return Err(invalid("Give at least one review id"));
                    }
                    core::Watch::Reviews(ids.iter().map(review).collect::<Result<_>>()?)
                } else if let Some(name) = v["session"].as_str() {
                    if name.trim().is_empty() {
                        return Err(invalid("Give a session name to watch"));
                    }
                    core::Watch::Session(name.into())
                } else {
                    core::Watch::Scope(scope)
                };
                let until = match v["until"].as_str() {
                    Some("push") => core::Until::Push,
                    Some("response") => core::Until::Response,
                    Some("any") => core::Until::Any,
                    _ => core::Until::Actionable,
                };
                let settings = self.settings.snapshot();
                let limit = self.wait_limit.unwrap_or_else(|| {
                    std::time::Duration::from_millis(settings.number("server.wait_ms") as u64)
                });
                let mut result = json!(
                    db.wait(session, watch, decode(v["cursor"].take())?, until, limit)
                        .await?
                );
                for review in result["reviews"].as_object_mut().unwrap().values_mut() {
                    attribute_answer(&mut review["response"]);
                }
                for event in result["events"].as_array_mut().unwrap() {
                    if event["type"] == "response.set" {
                        attribute_answer(event);
                    }
                }
                if limit.is_zero() && result["timed_out"] == true {
                    result["retry_after_ms"] = json!(settings.number("server.retry_ms"));
                }
                result
            }
            Gate => {
                let commit: String = decode(v["commit"].take())?;
                let id = review(&v["review_id"])?;
                let revision: std::num::NonZeroU32 = decode(v["revision"].take())?;
                let option: String = decode(v["option"].take())?;
                if option.trim().is_empty() {
                    return Err(invalid("Give an option id to match"));
                }
                if commit == "WORKTREE" {
                    return Err(invalid("Give a commit to check"));
                }
                let root = scope.clone();
                let code = self.code.clone();
                let tree = tokio::task::spawn_blocking(move || {
                    code.reader(&root)?
                        .snapshot(&commit)
                        .map(|s| s.tree().to_owned())
                })
                .await
                .map_err(|_| Error::Panic)?
                .map_err(|e| {
                    if rvw_git::exhausted(&e) {
                        Error::Descriptors
                    } else {
                        invalid("Cannot resolve that commit locally")
                    }
                })?;
                let allowed = !tree.is_empty()
                    && db
                        .gate(scope.clone(), tree.clone(), id, revision.get(), option)
                        .await?;
                let mut result = json!({"allowed":allowed,"tree":tree});
                if !allowed
                    && let Ok(review) = db.get(id).await
                    && review.scope == scope
                    && let Some(response) = review.response
                    && response.revision == revision.get()
                    && response.option.is_none()
                {
                    result["reason"] = json!(format!(
                        "The reader finished revision {revision} without choosing an answer, which approves nothing."
                    ));
                }
                result
            }
        })
    }

    /// With a review, thread or exploration, repo only says where it should be.
    async fn check_repo(&self, op: &Operation, v: &mut Value) -> Result<()> {
        if !op.checks_repo() || v.get("repo").is_none() {
            return Ok(());
        }
        let mut subjects = vec![];
        for id in v["reviews"]
            .as_array()
            .into_iter()
            .flatten()
            .chain(v.get("review_id"))
        {
            let scope = self.store.get(review(id)?).await?.scope;
            subjects.push((id.as_str().unwrap_or_default().to_owned(), scope));
        }
        if let Some(id) = v.get("thread_id") {
            let thread =
                core::thread_id::parse::<serde_json::Error>(id.as_str().unwrap_or_default())
                    .map_err(|_| invalid("Expected a thread id such as th_1"))?;
            let scope = self.store.thread_scope(thread).await?;
            subjects.push((id.as_str().unwrap_or_default().to_owned(), scope));
        }
        if let Some(id) = v.get("exploration_id") {
            let id: String = decode(id.clone())?;
            let shot = self.saved_exploration(&id).await?;
            subjects.push(("The exploration".into(), shot.repo));
        }
        if subjects.is_empty() {
            return Ok(());
        }
        let path: String = decode(v.as_object_mut().unwrap().remove("repo").unwrap())?;
        let repo = self.resolve_scope(&path, Action::GetList).await?;
        match subjects.iter().find(|(_, scope)| *scope != repo) {
            Some((name, scope)) => Err(invalid(format!("{name} belongs to {scope}, not {repo}"))),
            None => Ok(()),
        }
    }

    async fn settings_operation(
        &self,
        op: &Operation,
        actor: String,
        input: Value,
    ) -> Result<Value> {
        if op.action == Action::Change
            && let Some(port) = input["changes"]
                .as_array()
                .into_iter()
                .flatten()
                .find(|c| c["key"] == "server.port")
                .and_then(|c| c["value"].as_u64())
                .and_then(|n| u16::try_from(n).ok())
            && port != 0
            && self.origin != format!("http://{}", crate::address(port))
        {
            crate::bind(port).await.map_err(|_| invalid(format!("Cannot listen on port {port}. Choose a free port with rvw config set server.port=<port>.")))?;
        }
        let reader = if let Some(path) = input["repo"].as_str() {
            let scope = self.scope(path, op.action).await?;
            let code = self.code.clone();
            // Opening a submodule waits for Git.
            let reader = tokio::task::spawn_blocking(move || code.reader(&scope))
                .await
                .map_err(|_| Error::Panic)?;
            Some(reader.map_err(|e| rvw_git::unreadable(&e, "Cannot open repository"))?)
        } else {
            None
        };
        self.settings.execute(op.action, actor, reader, input).await
    }

    pub(super) async fn owner(
        &self,
        browser: core::Browser,
        action: &str,
        v: Value,
    ) -> Result<Value> {
        // What a person saves while all files are being listed waits for them. It is saved
        // also when the page that sent it is gone by then.
        let saves = matches!(action, "comment" | "add_items" | "choices") || chooses(action, &v);
        if !saves {
            return self.answer_owner(browser, action, v).await;
        }
        let (api, action) = (self.clone(), action.to_owned());
        tokio::spawn(async move { api.answer_owner(browser, &action, v).await })
            .await
            .map_err(|_| Error::Panic)?
    }

    /// The list that a page names.
    async fn list_of(&self, v: &mut Value) -> Result<Target> {
        let Some(repo) = v.get("repo") else {
            return Ok(Target::Review {
                review: review(&v["review_id"])?,
                revision: decode(v["revision"].take())?,
            });
        };
        if v.get("review_id").is_some() || v.get("revision").is_some() {
            return Err(invalid("Give repo or both review_id and revision"));
        }
        let path = repo
            .as_str()
            .ok_or_else(|| invalid("Expected a repository path"))?;
        let id = v.get("list_id").filter(|id| !id.is_null());
        list_target(self.scope(path, Action::GetList).await?, id)
    }

    /// A tick or a mark. It has its turn before anything is asked of Git, which can take
    /// longer for it than for the one after it.
    pub(crate) async fn take_choice(&self, action: &str, mut v: Value) -> Result<Value> {
        let mut field = |name| v.as_object_mut().and_then(|fields| fields.remove(name));
        let turn: Option<Turn> = field("turn")
            .map(|n| decode(json!({"n":n,"page":field("page")})))
            .transpose()?;
        let mut line = self.turns.line(line_of(action, &v)).await;
        let marks = action == "read_files";
        match line.outcome(turn.as_ref()) {
            Some(Err(why)) => return Err(invalid(why)),
            Some(Ok(())) if marks => {
                v["mark"].take();
                return self.read_files(v).await;
            }
            Some(Ok(())) => return Ok(json!({"received":true})),
            None => {}
        }
        let done = if marks {
            self.read_files(v).await
        } else {
            let ticked = self.tick(action, v).await;
            ticked.map(|()| json!({"received":true}))
        };
        line.note(turn, done.as_ref().err().map(ToString::to_string));
        done
    }

    async fn tick(&self, action: &str, mut v: Value) -> Result<()> {
        let target = self.list_of(&mut v).await?;
        // A range has its own action, so a daemon from before it refuses the
        // call instead of checking the whole item.
        let range = (action == "check_range")
            .then(|| decode(v["range"].take()))
            .transpose()?;
        let item: String = decode(v["item"].take())?;
        let read = decode(v["read"].take())?;
        let mut expected = v["target"].take();
        if !expected.is_object() {
            return Err(invalid("Include the item's target from the owner view"));
        }
        if matches!(target, Target::Scope { .. }) {
            // A page from before there were several. Its entry can be on another one too.
            return Err(invalid("Reload the page to check this off"));
        }
        if matches!(target, Target::List { .. }) {
            let shown = decode(v["exploration_id"].take())?;
            let target = target.clone();
            expected = self.stored_target(target, shown, &item, expected).await?;
        }
        self.store
            .check_item(target, item, expected, range, read)
            .await
    }

    async fn answer_owner(
        &self,
        browser: core::Browser,
        action: &str,
        mut v: Value,
    ) -> Result<Value> {
        use Action::{
            BuildIndex, CancelBuild, DetachIndex, InstallIndexer, ListIndexers, RemoveIndexer,
        };
        if action == "choices" {
            // All that a page still waited for when it went away. One that is refused does
            // not hold up those after it.
            let mut answers = vec![];
            // What is alike in all of them comes once.
            let shared: Option<Map<_, _>> = decode(v["shared"].take())?;
            for Choice { action, input } in decode::<Vec<Choice>>(v["choices"].take())? {
                let mut all = shared.clone().unwrap_or_default();
                all.extend(input);
                let input = Value::Object(all);
                if !chooses(&action, &input) {
                    return Err(invalid("Expected ticks or marks of files"));
                }
                answers.push(match self.take_choice(&action, input).await {
                    Ok(answer) => json!({"answer":answer}),
                    Err(error) => json!({"error":error.to_string()}),
                });
            }
            return Ok(json!(answers));
        }
        if chooses(action, &v) {
            return self.take_choice(action, v).await;
        }
        let operation = operations::OPERATIONS.iter().find(|o| o.name == action);
        if let Some(op) = operation.filter(|o| {
            matches!(
                o.action,
                ListIndexers
                    | DetachIndex
                    | BuildIndex
                    | CancelBuild
                    | InstallIndexer
                    | RemoveIndexer
            )
        }) {
            let fields = v
                .as_object_mut()
                .ok_or_else(|| invalid("Expected a JSON object"))?;
            let (repo, revision) = self.viewer_subject(fields).await?;
            if matches!(op.action, ListIndexers | DetachIndex) {
                return self.window_indexes(op.action, repo, revision, v).await;
            }

            // Derive the working tree from the viewer. The window supplies no shell environment.
            let mut args = json!({});
            // The answer to an offer is for the repository that it named.
            if fields.remove("repo").is_some_and(|named| named != repo) {
                return Err(invalid("The window shows another repository now"));
            }
            if matches!(op.action, BuildIndex | CancelBuild) {
                if self.scope(&repo, op.action).await? != repo {
                    return Err(invalid("Reopen the repository before indexing"));
                }
                args["repo"] = json!(repo);
            }
            for key in ["language", "project"] {
                if let Some(value) = fields.remove(key) {
                    args[key] = value;
                }
            }
            validate(op, &args)?;
            let whole = args.get("language").is_none() && args.get("project").is_none();
            let result = self.indexing(op.action, repo.clone(), args).await?;
            if op.action == BuildIndex {
                let by = format!("browser:{}", browser.id());
                self.agreed(&repo, by, whole, true).await;
            }
            return Ok(result);
        }
        if let Some(op) = operation.filter(|o| o.settings() || o.action == Action::Amend) {
            validate(op, &v)?;
            if v.get("caller").is_some() {
                return Err(invalid("The browser session identifies this request"));
            }
            if op.action == Action::Amend {
                if v.as_object()
                    .unwrap()
                    .keys()
                    .any(|k| !matches!(k.as_str(), "review_id" | "revision" | "mode" | "key"))
                {
                    return Err(invalid("The reader can amend only the review mode"));
                }
                self.store
                    .mode(
                        Some(browser),
                        decode(v["key"].take())?,
                        review(&v["review_id"])?,
                        decode(v["revision"].take())?,
                        decode(v["mode"].take())?,
                    )
                    .await?;
                return Ok(json!({"received":true}));
            }
            return self
                .settings_operation(op, format!("browser:{}", browser.id()), v)
                .await;
        }
        if action == "comment" && v.get("exploration_id").is_some() {
            return self.exploration_comment(v).await;
        }
        if matches!(
            action,
            "viewer_start"
                | "viewer_state"
                | "viewer_notes"
                | "viewer_offer"
                | "viewer_offered"
                | "viewer_open"
                | "viewer_close"
        ) {
            return self.viewer_owner(browser.id(), action, v).await;
        }
        if action == "explore" {
            return self.explore(v).await;
        }
        if action == "get_exploration" {
            let id: String = decode(v["exploration_id"].take())?;
            return self.get_exploration(&id, v.get("list_id")).await;
        }
        if action == "place_drafts" {
            return self.place_drafts(v).await;
        }
        if action == "refs" {
            let details = v["details"] == true;
            let (repo, revision) = self.viewer_subject(v.as_object_mut().unwrap()).await?;
            let code = self.code.clone();
            return tokio::task::spawn_blocking(move || {
                let reader = code
                    .reader(&repo)
                    .map_err(|_| invalid("Cannot open repository"))?;
                if details {
                    return Ok(reader.comparison_details(&revision.payload));
                }
                Ok(json!(reader.refs()?))
            })
            .await
            .map_err(|_| Error::Panic)?;
        }
        if action == "inbox" {
            let (queue, history) = self.store.inbox().await?;
            return Ok(
                json!({"queue":queue,"history":history,"repositories":self.repositories().await?,
                    "lists":self.store.reading_lists(None).await?}),
            );
        }
        if action == "events" {
            return self.viewer_events(browser.id(), v).await;
        }
        if action == "read_files" {
            return self.read_files(v).await;
        }
        if matches!(
            action,
            "add_items" | "remove_own_item" | "get_reading_list" | "remove_list" | "restore_list"
        ) {
            let target = self.list_of(&mut v).await?;
            if action == "remove_list" && matches!(target, Target::List { .. }) {
                self.store.remove_own_reading_list(None, target).await?;
                return Ok(json!({"received":true}));
            }
            if action == "restore_list"
                && let Target::List { scope, list } = target
            {
                self.store.restore_reading_list(scope, list).await?;
                return Ok(json!({"received":true}));
            }
            if action == "get_reading_list" && !matches!(target, Target::Review { .. }) {
                return Ok(json!(self.store.list_view(target).await?));
            }
            if action == "add_items" {
                unpack_items(&mut v)?;
                if let Some(value) = v.get("exploration_id") {
                    let (_, shot) = self.exploration(&decode::<String>(value.clone())?).await?;
                    if !matches!(&target, Target::Scope { scope, .. } | Target::List { scope, .. } if *scope == shot.repo)
                    {
                        return Err(invalid("Choose this repository's reading list"));
                    }
                    let revision = core::Revision {
                        payload: shot.payload,
                        ..Default::default()
                    };
                    let mut items = self
                        .store
                        .add_exploration_items(
                            decode(v["key"].take())?,
                            target,
                            decode(v["items"].take())?,
                            revision,
                        )
                        .await?;
                    items.iter_mut().for_each(|i| i.origin = None);
                    return Ok(json!({"items":items}));
                }
                let mut added = self
                    .store
                    .add_own_items(decode(v["key"].take())?, target, decode(v["items"].take())?)
                    .await?;
                added.iter_mut().for_each(|i| i.origin = None);
                return Ok(json!({"items":added}));
            }
            if action == "remove_own_item" {
                self.store
                    .remove_own_item(decode(v["key"].take())?, target, decode(v["item"].take())?)
                    .await?;
                return Ok(json!({"received":true}));
            }
            return Err(invalid("Supply a repository path"));
        }
        if matches!(action, "human_reply" | "resolve") {
            let thread = thread(&v["thread_id"])?;
            if action == "human_reply" {
                self.store
                    .human_reply(thread, decode(v["body"].take())?, false)
                    .await?;
            } else {
                self.store
                    .resolve(thread, decode(v["resolved"].take())?)
                    .await?;
            }
            return Ok(json!({"received":true}));
        }
        let id = review(&v["review_id"])?;
        if action == "edit_held_comment" {
            let thread = thread(&v["thread_id"])?;
            let text = decode(v["comment"].take())?;
            self.store
                .edit_held(id, Some(thread), text, decode(v["body"].take())?)
                .await?;
            return Ok(json!({"received":true}));
        }
        if matches!(
            action,
            "opened" | "set_flag" | "close_review" | "undo_response" | "hold_comments" | "publish"
        ) {
            match action {
                "opened" => {
                    self.store.opened(id, decode(v["revision"].take())?).await?;
                    if v["agent"] != true {
                        let entry = self.store.get_review(id).await?;
                        self.store.use_scope(entry.review.scope);
                    }
                }
                "set_flag" => {
                    self.store
                        .set_flag(id, decode(v["flagged"].take())?)
                        .await?
                }
                "close_review" => self.store.close(id).await?,
                "hold_comments" => {
                    self.store
                        .hold_comments(id, decode(v["hold"].take())?)
                        .await?
                }
                "publish" => self.store.publish(id).await?,
                _ => self.store.undo(id).await?,
            }
            return Ok(json!({"received":true}));
        }
        if action == "get_review" {
            let mut view = self.store.view(id, decode(v["revision"].take())?).await?;
            if let Some(value) = v.get("exploration_id") {
                let (_, shot) = self.exploration(&decode::<String>(value.clone())?).await?;
                if shot.repo != view.entry.review.scope {
                    return Err(invalid("Choose this review's repository"));
                }
                let to = core::Revision {
                    payload: shot.payload,
                    ..Default::default()
                };
                view.threads = self
                    .mapped_threads(&shot.repo, &to, view.threads, Some(&view.revision))
                    .await?;
            }
            let scope = &view.entry.review.scope;
            let repository = crate::viewer::repository_name(scope).await?;
            let mut view = json!(view);
            view["repository"] = json!(repository);
            crate::viewer::note_events(&mut view["revision"]["items"]);
            return Ok(view);
        }
        let revision = decode(v["revision"].take())?;
        match action {
            "comment" => {
                let thread = self
                    .store
                    .comment(
                        Target::Review {
                            review: id,
                            revision,
                        },
                        v["anchor"].take(),
                        decode(v["body"].take())?,
                        false,
                        decode::<Option<bool>>(v["push"].take())?.unwrap_or(false),
                    )
                    .await?;
                Ok(json!({"thread_id":core::thread_id::format(thread)}))
            }
            "respond" => {
                self.store
                    .respond_from(Some(browser), id, revision, decode(v)?, Value::Null)
                    .await?;
                Ok(json!({"received":true}))
            }
            _ => Err(invalid("Unknown browser operation")),
        }
    }
}
