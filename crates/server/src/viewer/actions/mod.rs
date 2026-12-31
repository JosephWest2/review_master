//! Browser reports describe the last displayed snapshot. Shows are queued per
//! window until acknowledged. Only annotations survive the daemon.
mod locations;
mod windows;

use super::*;
use crate::{dispatch::review, operations::Action};
use locations::{Place, places};
use serde_json::json;
use std::{collections::BTreeMap, io::Write, path::PathBuf};
use windows::Window;
pub(super) use windows::{Shot, Windows, shot};

fn filters(previous: &Value, patch: Option<&Value>) -> Result<Value> {
    let mut next = previous.clone();
    let Some(patch) = patch else { return Ok(next) };
    if patch.is_null() {
        return Ok(json!({}));
    }
    for (key, value) in patch
        .as_object()
        .ok_or_else(|| invalid("Expected file filters or null"))?
    {
        match key.as_str() {
            "include" | "exclude" if value.is_string() || value.is_array() => {
                tree::pattern(key, &decode(value.clone())?)?;
            }
            "contains" | "lacks" if value.as_str().is_some_and(|s| s.len() <= 4096) => {}
            "changed" if value.is_boolean() => {}
            "include" | "exclude" | "contains" | "lacks" | "changed" if value.is_null() => {}
            _ => {
                return Err(invalid(
                    "Expected include and exclude patterns, contains or lacks text, or a changed flag",
                ));
            }
        }
    }
    apply_filters(&mut next, patch);
    Ok(next)
}

// Queued patches have already passed validation, including pattern compilation.
fn apply_filters(next: &mut Value, patch: &Value) {
    let Some(fields) = patch.as_object() else {
        *next = json!({});
        return;
    };
    for (key, value) in fields {
        if value.is_null() || value == false || value == "" || *value == json!([]) {
            next.as_object_mut().unwrap().remove(key);
        } else {
            next[key] = value.clone();
        }
    }
}

/// What a show leaves on screen, as the window reports it.
fn arrives(context: &Value, input: &Value, checked: &[Value]) -> Option<Value> {
    let mut next = json!({"visible":null,"selection":null,"target":null});
    if let Some(item) = input.get("item") {
        next["file"] = item["path"].clone();
        next["note"] = item["note"].clone();
        next["entry"] = item.clone();
        next["entry"]["sides"] = json!(["head", "base"]);
        let entry = next["entry"].as_object_mut()?;
        entry.retain(|name, value| name != "note" && !value.is_null());
        return Some(next);
    }
    // Several places, or one with a title, only come up as a list.
    let [place] = checked else { return None };
    if place["status"] == "unverified" || input["title"].as_str().is_some_and(|t| !t.is_empty()) {
        return None;
    }
    next["file"] = place["path"].clone();
    let entry = &context["entry"];
    let ranges = |side: &str| entry[side].as_array().into_iter().flatten();
    let (side, own) = if place["side"] == "base" {
        ("base", "base_lines")
    } else {
        ("head", "lines")
    };
    // In a review its lines can be from another version than the one on screen.
    let sides = entry["sides"].as_array();
    let here = sides.is_some_and(|sides| sides.contains(&json!(side)));
    let [first, last] = [0, 1].map(|i| place["lines"][i].as_u64());
    let inside = |r: &Value| r[0].as_u64() <= first && last <= r[1].as_u64();
    let whole = ranges("lines").chain(ranges("base_lines")).next().is_none();
    // The window keeps the entry open then, with its note.
    if entry["path"] != place["path"] || !here || !(whole || ranges(own).any(inside)) {
        next["note"] = Value::Null;
        next["entry"] = Value::Null;
    }
    Some(next)
}

fn put(context: &mut Value, fields: &Value) {
    for (key, value) in fields.as_object().into_iter().flatten() {
        context[key] = value.clone();
    }
}

fn reference(value: &Value) -> Value {
    if value == "working-tree" {
        json!("WORKTREE")
    } else {
        value.clone()
    }
}
fn name(side: &Value) -> Value {
    if side.is_null() {
        json!("none")
    } else if side["requested"] == "WORKTREE" {
        json!("working-tree")
    } else {
        side["requested"].clone()
    }
}

#[derive(Deserialize, Serialize)]
struct Set {
    agent: String,
    session: String,
    snapshot: Value,
    notes: Vec<Place>,
}
type Sets = BTreeMap<String, Set>;

fn read_sets(path: &PathBuf) -> Result<Sets> {
    match std::fs::read(path) {
        Ok(bytes) => {
            serde_json::from_slice(&bytes).map_err(|_| invalid("Cannot read annotation sets"))
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Sets::new()),
        Err(e) => Err(e.into()),
    }
}

impl Api {
    fn sets_path(&self, repo: &str, shot: &Value) -> PathBuf {
        let id = blake3::hash(json!([repo, shot["review_id"]]).to_string().as_bytes());
        self.directory
            .join("annotations")
            .join(id.to_hex().as_str())
    }
    async fn update_set(
        &self,
        path: PathBuf,
        key: String,
        session: String,
        set: Option<Set>,
    ) -> Result<()> {
        tokio::task::spawn_blocking(move || {
            let mut sets = read_sets(&path)?;
            if sets
                .get(&key)
                .is_some_and(|existing| existing.session != session)
            {
                return Err(invalid("Choose a set name belonging to this session"));
            }
            if let Some(set) = set {
                sets.insert(key, set);
            } else {
                sets.remove(&key);
            }
            let directory = path.parent().unwrap();
            std::fs::create_dir_all(directory)?;
            let mut file = tempfile::NamedTempFile::new_in(directory)?;
            file.write_all(&json(sets)?)?;
            file.as_file().sync_all()?;
            file.persist(path).map_err(|e| Error::Io(e.error))?;
            Ok(())
        })
        .await
        .map_err(|_| Error::Panic)?
    }
    async fn checked_sets(&self, shot: Value) -> Result<Value> {
        let (repo, rev) = self.subject(&shot).await?;
        let path = self.sets_path(&repo, &shot);
        let sets = tokio::task::spawn_blocking(move || read_sets(&path))
            .await
            .map_err(|_| Error::Panic)??;
        let mut groups = vec![];
        let mut places = vec![];
        for (key, set) in sets {
            let len = set.notes.len();
            places.extend(set.notes);
            groups.push((
                len,
                json!({"set":key,"agent":set.agent,"session":set.session,"snapshot":set.snapshot}),
            ));
        }
        let mut notes = self.check_places(repo, rev, places).await?.into_iter();
        let mut result = vec![];
        for (len, mut set) in groups {
            set["notes"] = Value::Array(notes.by_ref().take(len).collect());
            result.push(set);
        }
        Ok(Value::Array(result))
    }
    async fn subject(&self, shot: &Value) -> Result<(String, Revision)> {
        let mut fields = shot
            .as_object()
            .ok_or_else(|| invalid("Expected a displayed snapshot"))?
            .clone();
        self.viewer_subject(&mut fields).await
    }

    async fn pick(&self, from: &Value, input: &Value) -> Result<Value> {
        if input.get("at").is_none() && input.get("compare").is_none() {
            return Ok(from.clone());
        }
        let mut capture = json!({"from":from});
        if let Some(at) = input.get("at") {
            capture["at"] = reference(at);
        }
        // The selector identifies the revision for comments. Keep the saved
        // head itself unchanged so the viewer can verify the comparison.
        let mut base_revision = from["base_revision"].as_u64();
        if let Some(compare) = input.get("compare") {
            base_revision = None;
            let n = compare.as_u64().or_else(|| compare.as_str()?.parse().ok());
            if compare == "none" {
                capture["compare"] = Value::Null;
            } else if !from["review_id"].is_null() && (compare == "base" || n.is_some()) {
                let mut restore =
                    json!({"review_id":from["review_id"],"revision":from["revision"]});
                if let Some(n) = n {
                    if n == 0 || n >= from["revision"].as_u64().unwrap_or(0) {
                        return Err(invalid("Choose an earlier review revision"));
                    }
                    restore["base_revision"] = json!(n);
                    base_revision = Some(n);
                }
                capture["restore"] = restore;
            } else if compare.is_string() {
                capture["compare"] = reference(compare);
            } else {
                return Err(invalid("Choose a comparison"));
            }
        }
        let mut result = self.explore(capture).await?;
        result.as_object_mut().unwrap().remove("changed");
        if !from["review_id"].is_null() {
            result["review_id"] = from["review_id"].clone();
            result["revision"] = from["revision"].clone();
            if let Some(n) = base_revision {
                result["base_revision"] = json!(n);
            }
        }
        Ok(result)
    }

    /// Puts a repository's list on screen, opened at one of its entries. The list is
    /// saved by then, so a failure is part of the result.
    pub(crate) async fn show_list(
        &self,
        session: String,
        list: &rvw_core::ReadingList,
        item: Option<&rvw_core::Item>,
        result: &mut Value,
    ) {
        let Some(item) = item else { return };
        let input = json!({"repo":list.scope,"title":list.title,
            "item":{"id":item.id,"list_id":rvw_core::list_id::format(list.id),"path":item.target["path"],"note":item.note,
                "lines":item.target["lines"],"base_lines":item.target["base_lines"]}});
        match self.viewer_action(Action::Show, session, input).await {
            Ok(shown) => {
                for key in ["view", "opening", "offered"] {
                    if let Some(value) = shown.get(key) {
                        result[key] = value.clone();
                    }
                }
            }
            Err(error) => result["not_shown"] = json!(error.to_string()),
        }
    }

    /// `item` is not part of the public contract. It comes from `show_list`.
    pub(crate) async fn viewer_action(
        &self,
        action: Action,
        session: String,
        v: Value,
    ) -> Result<Value> {
        let review_id = &v["review_id"];
        let (repo, latest) = match (v["repo"].as_str(), v.get("review_id")) {
            (Some(path), None) => (self.scope(path, Action::GetList).await?, None),
            (None, Some(id)) => {
                let review = self.store.get_review(review(id)?).await?.review;
                (review.scope, Some(review.latest_revision))
            }
            _ => return Err(invalid("Give either repo or review_id")),
        };
        let windows = &self.viewer.actions;
        // Serialize producers so successive picker/filter patches compose
        // even before a renderer has acknowledged the first one.
        // What an agent shows goes to the app. Context can also be about a browser that the
        // person reads in.
        let browsers = action == Action::Context || self.settings().in_browser();
        let (write, existing) = windows
            .reserve(&repo, review_id, v["view"].as_str(), browsers)
            .await?;
        let opening = existing.is_none();
        let mut window = if let Some(w) = existing {
            w
        } else {
            let shot = if let Some(revision) = latest {
                json!({"review_id":v["review_id"],"revision":revision})
            } else {
                let mut input = json!({"repo":repo,"agent":true});
                if let Some(at) = v.get("at") {
                    input["at"] = reference(at);
                }
                if let Some(compare) = v.get("compare") {
                    input["compare"] = if compare == "none" {
                        Value::Null
                    } else {
                        reference(compare)
                    };
                }
                // Those come first. Filters are for all files.
                if action == Action::Show && v.get("files").is_none() {
                    let shown = v["locations"].as_array().into_iter().flatten();
                    let shown = shown.chain(v.get("item"));
                    let paths = shown.filter_map(|p| p["path"].as_str()).collect::<Vec<_>>();
                    input["files"] = json!(paths);
                }
                let capture = self.explore(input).await?;
                json!({"exploration_id":capture["exploration_id"]})
            };
            Window::new(repo.clone(), shot)?
        };
        let from = &window.context["snapshot"];
        // A review has a list of its own, so the repository's is outside it.
        let leaves = v.get("item").is_some() && !from["review_id"].is_null();
        let shot = if opening && latest.is_none() {
            from.clone()
        } else if leaves {
            let input = json!({"repo":repo,"agent":true,"files":[v["item"]["path"]]});
            json!({"exploration_id":self.explore(input).await?["exploration_id"]})
        } else {
            self.pick(from, &v).await?
        };
        let (scope, rev) = if opening || leaves {
            let mut fields = shot.as_object().cloned().unwrap_or_default();
            self.shown_subject(&mut fields, true).await?
        } else {
            self.subject(&shot).await?
        };
        if scope != repo {
            return Err(invalid("The window has switched repository"));
        }
        let files = filters(&window.context["files"], v.get("files"))?;
        let mut result = window.context.clone();
        windows::update_context(&mut result, shot.clone(), files.clone());
        result["view"] = json!(window.id);
        result["opening"] = json!(opening);
        if window.waits() || leaves {
            result["offered"] = json!(true);
        }
        result["repo"] = json!(repo);
        result["at"] = name(&rev.payload["head"]);
        result["compare"] = shot["base_revision"]
            .as_u64()
            .map_or_else(|| name(&rev.payload["base"]), Value::from);
        result["head_commit"] = rev.payload["head"]["commit"].clone();
        result["base_commit"] = rev.payload["base"]["commit"].clone();
        let api = self.clone();
        let scope = repo.clone();
        let payload = rev.payload.clone();
        // The next answer has it, when all files are known.
        if !exploration::partial(&payload) {
            result["navigation"] = tokio::task::spawn_blocking(move || {
                let reader = api.code.reader(&scope).map_err(read_error)?;
                Ok::<_, Error>(api.navigation_status(&reader, &scope, &payload, false))
            })
            .await
            .map_err(|_| Error::Panic)??;
        }
        let mut command = None;
        let mut arriving = None;
        let mut keeps = Value::Null;
        let agent = v["agent"].as_str().unwrap_or(&session).to_owned();
        if agent.trim().is_empty() {
            return Err(invalid("Give an agent name or omit it to use the session"));
        }
        window.agent.clone_from(&agent);
        if action == Action::Show {
            // It is about the one before.
            result.as_object_mut().unwrap().remove("not_shown");
            let list = if let Some(input) = v.get("locations") {
                places(input, false)?
            } else if ["repo", "at", "compare", "files"]
                .iter()
                .any(|k| v.get(*k).is_some())
            {
                vec![]
            } else {
                return Err(invalid("Give locations or change the snapshot or filters"));
            };
            let moves = !list.is_empty()
                || v.get("item").is_some()
                || v.get("files").is_some()
                || shot != *from;
            if window.writing && moves {
                result["offered"] = json!(true);
            }
            let checked = self.check_places(repo.clone(), rev, list).await?;
            if result["offered"] != true {
                arriving = arrives(&result, &v, &checked);
                put(&mut result, arriving.as_ref().unwrap_or(&Value::Null));
                if v.get("item").is_none() && arriving.is_some() {
                    keeps = result["entry"]["id"].clone();
                }
            }
            result["locations"] = json!(checked);
            // viewer_start opens the first command's source. Start on the
            // checked comparison so cancelling just the jump leaves the
            // reader and subsequent queued commands on the same snapshot.
            let from = if opening { &shot } else { from };
            // The list of the entry to open, or of the one that stays open.
            let list_id = match v.get("item") {
                Some(item) => &item["list_id"],
                None => &result["entry"]["list_id"],
            };
            let mut message = json!({"repo":repo,"agent":agent,"session":session,"title":v["title"],"item":v["item"]["id"],"list":list_id,
                "locations":checked,"from":from,"snapshot":shot,"files":v.get("files"),"filter":v.get("files").is_some(),
                "compare":v.get("compare").is_some(),"keeps":keeps});
            // Make the first screen one delivery. Later rows use the same
            // Markdown renderer on demand when the list scrolls.
            command = Some(
                tokio::task::spawn_blocking(move || {
                    if let Some(title) = message["title"].as_str() {
                        message["title_events"] = Value::Array(markdown::events(title)?);
                    }
                    for place in message["locations"]
                        .as_array_mut()
                        .unwrap()
                        .iter_mut()
                        .take(48)
                    {
                        if let Some(reason) = place["reason"].as_str() {
                            place["events"] = Value::Array(markdown::events(reason)?);
                        }
                    }
                    Ok::<_, Error>(message)
                })
                .await
                .map_err(|_| Error::Panic)??,
            );
        } else if action == Action::Annotate {
            let key = v["set"].as_str().unwrap();
            if key.trim().is_empty() || (v["clear"] == true) == v.get("notes").is_some() {
                return Err(invalid("Name the set and give notes or clear:true"));
            }
            let set = if v["clear"] == true {
                result["notes"] = json!([]);
                None
            } else {
                let notes = places(&v["notes"], true)?;
                result["notes"] = json!(self.check_places(repo.clone(), rev, notes.clone()).await?);
                let mut saved = shot.clone();
                if let Some(id) = shot["exploration_id"].as_str() {
                    saved["exploration_id"] = json!(self.exploration(id).await?.0);
                }
                Some(Set {
                    agent,
                    session: session.clone(),
                    snapshot: saved,
                    notes,
                })
            };
            self.update_set(self.sets_path(&repo, &shot), key.into(), session, set)
                .await?;
            result["set"] = json!(key);
            windows.notes_changed();
        }
        let id = window.id.clone();
        result["files"] =
            windows.publish(window, opening, command.zip(Some(arriving)), shot, files)?;
        drop(write);
        // The person can have left the entry since. Nothing has to load here, so the
        // window says at once what became of it.
        if !keeps.is_null()
            && let Some(mut now) = windows.after_last(&id, &repo).await
        {
            for key in [
                "snapshot",
                "file",
                "note",
                "entry",
                "visible",
                "selection",
                "target",
                "not_shown",
            ] {
                result[key] = now[key].take();
            }
        }
        Ok(result)
    }
}
