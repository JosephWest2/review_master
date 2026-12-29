//! The boundary between the generic review store and code snapshots.
use super::*;
use rvw_core::{
    self as core, Anchor, Choice, Id, Item, ItemChanges, ItemSource, Kind, OptionSets, Prepare,
    Prepared, Revision, Schemas,
};
use serde_json::{Value, json};

mod items;

/// Reads what is saved and writes nothing, for a capture that is not kept.
struct Unsaved(Arc<dyn SnapshotStore>);

impl SnapshotStore for Unsaved {
    fn put(&self, _: &str, _: &[u8]) -> Result<()> {
        Ok(())
    }
    fn get(&self, id: &str, limit: usize) -> Result<Vec<u8>> {
        self.0.get(id, limit)
    }
    fn start(&self, id: &str, length: usize) -> Result<Vec<u8>> {
        self.0.start(id, length)
    }
    /// Nothing has to be fetched only to be saved.
    fn contains(&self, _: &str) -> bool {
        true
    }
    fn has(&self, id: &str) -> bool {
        self.0.has(id)
    }
    fn verification(&self, root: &Path) -> Option<Vec<u8>> {
        self.0.verification(root)
    }
}

impl Reader {
    /// Snapshots from this reader name the files and the tree. The content of
    /// changed files is not kept, so it cannot be read later.
    pub fn unsaved(mut self) -> Self {
        self.store = Arc::new(Unsaved(self.store));
        self
    }
}

#[derive(Clone)]
pub struct Code {
    config: Option<Arc<dyn Configuration>>,
    policy: Option<Policy>,
    store: Arc<dyn SnapshotStore>,
}
impl Code {
    pub fn new(store: Arc<dyn SnapshotStore>) -> Self {
        Self {
            store,
            config: None,
            policy: None,
        }
    }
    pub fn with_configuration(mut self, config: Arc<dyn Configuration>) -> Self {
        self.config = Some(config);
        self
    }
    pub fn reader(&self, scope: &str) -> Result<Reader> {
        let reader = Reader::new(scope, self.store.clone())?;
        Ok(match &self.config {
            Some(c) => reader.with_budgets(c.budgets()),
            None => reader,
        })
    }
    pub fn snapshots(
        &self,
        scope: &str,
        revision: &Revision,
    ) -> Result<(Snapshot, Option<Snapshot>)> {
        let reader = self.reader(scope)?;
        reader.saved(revision)
    }

    /// An exploration can show either side of the original comparison.
    /// Revision history always keeps a discussion on its original side.
    pub fn remap_exploration(
        &self,
        scope: &str,
        from: &Revision,
        to: &Revision,
        original: &Anchor,
    ) -> core::Result<Option<Anchor>> {
        self.map_anchor(scope, from, to, original, true)
    }

    fn map_anchor(
        &self,
        scope: &str,
        from: &Revision,
        to: &Revision,
        original: &Anchor,
        either_side: bool,
    ) -> core::Result<Option<Anchor>> {
        self.reader(scope)
            .and_then(|reader| {
                items::history(reader.operation().remap(from, to, original, either_side))
                    .map(Option::flatten)
            })
            .map_err(invalid)
    }
}

#[derive(Default, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "snake_case")]
enum Compare {
    #[default]
    MergeBase,
    Direct,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    head: String,
    base: Option<String>,
    #[serde(default)]
    compare: Compare,
}

fn invalid(e: anyhow::Error) -> core::Error {
    let message = e.downcast_ref().map_or_else(|| e.to_string(), core::misfit);
    if command::stopped(&e).is_none() && !message.starts_with("git ") {
        return core::Error::Invalid(diagnostic(&message));
    }
    unreadable(
        &e,
        "Cannot read the local Git repository. Check for bad configuration or missing objects.",
    )
}

impl Operation<'_> {
    fn save(
        &mut self,
        snapshot: &Snapshot,
        requested: &str,
        reference: Option<String>,
    ) -> Result<Value> {
        let mut snapshot = snapshot.clone();
        snapshot.parts = snapshot.files.save(self.reader.store.as_ref())?;
        let bytes = serde_json::to_vec(&snapshot)?;
        self.charge(bytes.len())?;
        let key = hash(&bytes, gix_hash::Kind::Sha256)?;
        self.reader.store.put(&key, &bytes)?;
        self.check()?;
        snapshot.manifest = Some(key.clone());
        kept::keep(&key, &snapshot);
        let mut value = json!({"requested":requested,"commit":snapshot.commit,"tree":(!snapshot.tree.is_empty()).then_some(&snapshot.tree),"manifest":key});
        if let Some(reference) = reference {
            value["requested_ref"] = Value::String(reference);
        }
        if snapshot.omitted_count > 0 || snapshot.commit.is_none() {
            value["omitted"] = json!(snapshot.omitted);
            value["omitted_count"] = json!(snapshot.omitted_count);
        }
        Ok(value)
    }
    fn read(&mut self, value: &Value) -> Result<Snapshot> {
        let key = value["manifest"]
            .as_str()
            .context("missing snapshot manifest")?;
        check_id(key)?;
        let store = &self.reader.store;
        if let Some(snapshot) = kept::snapshot(key).filter(|_| store.has(key)) {
            return Ok(snapshot);
        }
        let bytes = store.get(key, MAX_OUTPUT)?;
        self.charge(bytes.len())?;
        ensure!(
            hash(&bytes, gix_hash::Kind::Sha256)? == key,
            "corrupt snapshot manifest"
        );
        let mut snapshot: Snapshot = serde_json::from_slice(&bytes)?;
        if !snapshot.parts.is_empty() {
            snapshot.files = Files::read(&snapshot.parts, |id| store.get(id, MAX_OUTPUT))?;
        }
        snapshot.manifest = Some(key.into());
        self.check()?;
        kept::keep(key, &snapshot);
        Ok(snapshot)
    }
    pub(super) fn snapshots(
        &mut self,
        revision: &Revision,
    ) -> Result<(Snapshot, Option<Snapshot>)> {
        let head = self.read(&revision.payload["head"])?;
        let base = &revision.payload["base"];
        Ok((
            head,
            (!base.is_null()).then(|| self.read(base)).transpose()?,
        ))
    }
    fn comparison_summary(&self, head: &Snapshot, base: &Snapshot) -> Result<(Value, Value)> {
        // Statistics must not consume the budget for item validation.
        let mut op = self.reader.operation();
        op.deadline = self.deadline;
        let view = Comparison::build(&mut op, head, Some(base))?;
        ensure!(
            !view.changes.is_empty(),
            "no changes between snapshots{}",
            head.doubt()
        );
        // The comparison accounts for worktree fingerprints even when bytes
        // were too large to store. Include both names of a policy rename.
        let paths: BTreeSet<_> = view
            .changes
            .iter()
            .flat_map(|(path, change)| std::iter::once(path).chain(&change.previous))
            .filter(|path| path.starts_with(".review-master/"))
            .collect();
        let notice = if paths.is_empty() {
            Value::Null
        } else {
            json!({"paths":paths})
        };

        // Count lines only when the entire comparison fits a small batch.
        let files = view.changes.len();
        let partial = json!({"files":files,"added":null,"removed":null});
        if files > self.reader.budgets.stats_files {
            return Ok((partial, notice));
        }
        let mut size = 0;
        for path in view.changes.keys() {
            let (a, b) = view.entries(path);
            for entry in a.into_iter().chain(b) {
                if entry.unavailable() || entry.size > self.reader.budgets.diff_bytes as u64 {
                    return Ok((partial, notice));
                }
                size += entry.size;
            }
        }
        if size > self.reader.budgets.batch_bytes as u64 {
            return Ok((partial, notice));
        }
        let mut count = || -> Result<Value> {
            op.load(head, view.changes.keys().filter_map(|p| view.entries(p).1))?;
            op.load(base, view.changes.keys().filter_map(|p| view.entries(p).0))?;
            let (mut added, mut removed) = (0, 0);
            for path in view.changes.keys() {
                for row in view.render(&mut op, path)?.rows {
                    added += usize::from(row.base.is_none());
                    removed += usize::from(row.head.is_none());
                }
            }
            Ok(json!({"files":files,"added":added,"removed":removed}))
        };
        Ok((count().unwrap_or(partial), notice))
    }
    fn head(&mut self, name: &str) -> Result<(Snapshot, Option<String>)> {
        if name == "WORKTREE" {
            return Ok((self.worktree()?, None));
        }
        let (id, reference) = self.resolve(name)?;
        Ok((self.commit(&id)?, reference))
    }

    /// The commit `name` stands for, its ref, and the code compared with `head`.
    fn base(
        &mut self,
        head: &Snapshot,
        name: &str,
        compare: &Compare,
    ) -> Result<(String, Option<String>, Snapshot)> {
        let (requested, reference) = self.resolve(name)?;
        let effective = if *compare == Compare::Direct {
            requested.clone()
        } else {
            let tip = head
                .commit()
                .or(head.checkout())
                .context("missing local commit HEAD")?;
            self.merge_base(&requested, tip)?
        };
        Ok((requested, reference, self.commit(&effective)?))
    }

    /// Resolve the head and base together, as a submission of them would now,
    /// and compare that pair with the one the revision holds.
    fn describes(&mut self, revision: &Revision, payload: Value) -> Result<()> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Named {
            head: Option<String>,
            // An explicit null says there is no comparison.
            #[serde(default, deserialize_with = "present")]
            base: Option<Value>,
            compare: Option<Compare>,
        }
        fn present<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<Value>, D::Error> {
            Value::deserialize(d).map(Some)
        }
        let same = |a: &Snapshot, b: &Snapshot| {
            a.files == b.files
                && a.fingerprints == b.fingerprints
                && a.omitted_count == b.omitted_count
                // A commit and a working tree list them in different orders.
                && a.omitted.iter().collect::<BTreeSet<_>>() == b.omitted.iter().collect()
        };
        let number = revision.number;
        let advice = "which an amendment keeps. Leave it out, or send other code with submit_revision (rvw revise).";
        let named: Named = serde_json::from_value(payload)?;
        let (mut head, base) = self.snapshots(revision)?;
        if let Some(name) = &named.head {
            let now = self.head(name)?.0;
            ensure!(
                same(&now, &head),
                "head {name} is not the code in revision {number}, {advice}"
            );
            ensure!(
                now.uncertain.is_empty(),
                "head {name} may not be the code in revision {number}, {advice}{}",
                now.doubt()
            );
            // Its history can differ, and with it the merge base.
            head = now;
        }
        let Some(base) = base else {
            // Without a base, a submission's compare has no effect either.
            ensure!(
                named.base.is_none_or(|base| base.is_null()),
                "base differs from the comparison in revision {number}, {advice}"
            );
            return Ok(());
        };
        let saved = &revision.payload["base"];
        let kept: Compare = serde_json::from_value(saved["compare"].clone()).unwrap_or_default();
        ensure!(
            named
                .compare
                .as_ref()
                .is_none_or(|compare| *compare == kept),
            "compare differs from the comparison in revision {number}, {advice}"
        );
        // What is left out follows the revision, except that a named base
        // without compare means what it does in a submission.
        let (name, compare) = match &named.base {
            Some(name) => (name, named.compare.unwrap_or_default()),
            None if named.head.is_some() => (&saved["requested_commit"], kept),
            None => return Ok(()),
        };
        let now = match name.as_str() {
            Some(name) => Some(self.base(&head, name, &compare)?.2),
            None => None,
        };
        ensure!(
            now.is_some_and(|now| same(&now, &base)),
            "base {name} does not give the comparison in revision {number}, {advice}"
        );
        Ok(())
    }

    fn prepare(&mut self, payload: Value, policy: Option<&Policy>) -> Result<Prepared> {
        let req: Request = serde_json::from_value(payload)?;
        let (head, head_ref) = self.head(&req.head)?;
        let mut require_blocking = policy.is_some_and(|p| p.blocks(&head, None));
        let mut base = Value::Null;
        let mut stats = Value::Null;
        let mut policy_notice = Value::Null;
        if let Some(name) = req.base {
            let (requested, reference, before) = self.base(&head, &name, &req.compare)?;
            (stats, policy_notice) = self.comparison_summary(&head, &before)?;
            require_blocking = policy.is_some_and(|p| p.blocks(&head, Some(&before)));
            base = self.save(&before, &name, reference)?;
            base["requested_commit"] = json!(requested);
            base["compare"] = json!(req.compare);
        }
        let mut after = self.save(&head, &req.head, head_ref)?;
        if head.commit.is_none() {
            after["untracked"] = json!(head.untracked);
            after["checkout"] = json!(head.checkout);
            if !head.changing.is_empty() {
                after["changing_count"] = json!(head.changing.len());
                after["changing"] = json!(head.changing.iter().take(32).collect::<Vec<_>>());
            }
            if !head.uncertain.is_empty() {
                after["maybe_changed_count"] = json!(head.uncertain.len());
                after["maybe_changed"] = json!(head.uncertain.iter().take(32).collect::<Vec<_>>());
            }
        }
        Ok(Prepared {
            identity: (head.omitted_count == 0
                && !head.tree.is_empty()
                && head.raw_filters.is_empty())
            .then_some(head.tree),
            payload: json!({"head":after,"base":base,"stats":stats,"policy_notice":policy_notice}),
            require_blocking,
            require_read: policy.is_some_and(|p| p.require_read),
            settings_warnings: policy.map(|p| p.warnings.clone()).unwrap_or_default(),
            rules: policy.map(|p| p.rules.clone()).unwrap_or_default(),
        })
    }
}

impl Kind for Code {
    fn name(&self) -> &str {
        "code"
    }
    fn schemas(&self) -> Schemas {
        let ranges = json!({"type":"array","items":{"type":"array","minItems":2,"maxItems":2,"items":{"type":"integer","minimum":1}}});
        let target = json!({"type":"object","required":["path"],"properties":{"path":{"type":"string"},"lines":ranges,"base_lines":ranges,"missing":{"type":"boolean","readOnly":true}}});
        Schemas {
            payload: json!({"type":"object","required":["head"],"properties":{"head":{"type":"string"},"base":{"type":["string","null"]},"compare":{"enum":["merge_base","direct"]}}}),
            anchor: json!({"type":["object","null"],"properties":{"path":{"type":"string"},"side":{"enum":["head","base"]},"lines":ranges["items"],"columns":ranges["items"]}}),
            target,
            response: json!({"type":"null"}),
        }
    }
    fn configured(&self, scope: &str) -> core::Result<Option<Arc<dyn Kind>>> {
        let Some(config) = &self.config else {
            return Ok(None);
        };
        let mut code = self.clone();
        code.policy = Some(config.policy(&self.reader(scope).map_err(invalid)?)?);
        Ok(Some(Arc::new(code)))
    }
    fn default_mode(&self) -> core::Mode {
        self.policy
            .as_ref()
            .map_or(core::Mode::Blocking, |p| p.default_mode)
    }
    fn options(&self, _: &str) -> OptionSets {
        if let Some(p) = &self.policy {
            return p.sets.clone();
        }
        Self::default_options()
    }
    fn prepare(&self, request: Prepare<'_>) -> core::Result<Prepared> {
        let mut payload = request.payload;
        let mut kept = None;
        // Resolve inheritance inside the store's revision plan so a keyed
        // retry has exactly the original input, even after another revision.
        if let Some(previous) = request.previous
            && let Some(fields) = payload.as_object_mut()
            && let Some(base) = previous.payload["base"].as_object()
        {
            fields.entry("base").or_insert_with(|| {
                kept = Some(base);
                base["requested_commit"].clone()
            });
            fields
                .entry("compare")
                .or_insert_with(|| base["compare"].clone());
        }
        let reader = self.reader(request.scope).map_err(invalid)?;
        let mut prepared = reader
            .operation()
            .prepare(payload, self.policy.as_ref())
            .map_err(invalid)?;
        // The commit of the revision before keeps the name that one gave it only
        // while the name still means it. HEAD~1 is another commit after a fix.
        if let Some(base) = kept
            && let Some(name) = base["requested"].as_str()
            && let Ok((id, reference)) = reader.operation().resolve(name)
            && base["requested_commit"] == id
        {
            prepared.payload["base"]["requested"] = json!(name);
            if let Some(reference) = reference {
                prepared.payload["base"]["requested_ref"] = json!(reference);
            }
        }
        Ok(prepared)
    }
    fn describes(&self, scope: &str, revision: &Revision, payload: Value) -> core::Result<()> {
        self.reader(scope)
            .and_then(|reader| reader.unsaved().operation().describes(revision, payload))
            .map_err(invalid)
    }
    fn legacy_requires_blocking(&self, scope: &str, revision: &Revision) -> core::Result<bool> {
        let policy = &revision.rules["policy"];
        if policy["require_blocking"] == true {
            return Ok(true);
        }
        let Some(paths) = policy.get("blocking_paths") else {
            return Ok(false);
        };
        let paths: BTreeSet<String> = serde_json::from_value(paths.clone())?;
        if paths.is_empty() {
            return Ok(false);
        }
        let (head, base) = self.snapshots(scope, revision).map_err(invalid)?;
        Ok(Policy::paths_block(&paths, &head, base.as_ref()))
    }
    fn prepare_items(
        &self,
        scope: &str,
        revision: Option<&Revision>,
        source: ItemSource<'_>,
        items: &mut [Item],
    ) -> core::Result<ItemChanges> {
        self.reader(scope)
            .and_then(|reader| reader.operation().items(revision, source, items))
            .map_err(invalid)
    }
    fn origin(
        &self,
        scope: &str,
        snapshot: Option<&Revision>,
        items: &[Item],
    ) -> core::Result<Option<Value>> {
        self.reader(scope)
            .and_then(|reader| reader.operation().origin(snapshot, items))
            .map_err(invalid)
    }
    fn follow(&self, scope: &str, to: Option<&Revision>, items: &mut [Item]) -> core::Result<()> {
        if items.iter().all(|i| i.origin.is_none()) {
            return Ok(());
        }
        self.reader(scope)
            .and_then(|reader| reader.operation().follow(to, items))
            .map_err(invalid)
    }
    fn has_location(&self, target: &Value) -> bool {
        // Distinct ranges deleted in different revisions can share their last coordinates.
        target["missing"] != true && target["gone"].is_null()
    }
    fn anchor(
        &self,
        scope: &str,
        revision: Option<&Revision>,
        data: Value,
    ) -> core::Result<Anchor> {
        self.reader(scope)
            .and_then(|reader| reader.operation().anchor(revision, data))
            .map_err(invalid)
    }
    fn remap(
        &self,
        scope: &str,
        from: &Revision,
        to: &Revision,
        original: &Anchor,
    ) -> core::Result<Option<Anchor>> {
        self.map_anchor(scope, from, to, original, false)
    }
    fn pin(&self, scope: &str, review: Id, revision: &Revision) -> core::Result<()> {
        let mut refs = vec![];
        let payload = &revision.payload;
        for (role, value) in [
            (
                "head",
                if payload["head"]["commit"].is_null() {
                    &payload["head"]["checkout"]
                } else {
                    &payload["head"]["commit"]
                },
            ),
            ("base", &payload["base"]["commit"]),
            ("requested", &payload["base"]["requested_commit"]),
        ] {
            if let Some(id) = value.as_str()
                && (role != "requested" || value != &payload["base"]["commit"])
            {
                refs.push((role, id.to_owned()));
            }
        }
        if refs.is_empty() {
            return Ok(());
        }
        let root = Path::new(scope);
        if repository_at(root)?.is_none() {
            return Err(core::Error::Permanent("repository no longer exists".into()));
        }
        let reader = self.reader(scope).map_err(|e| {
            // A linked worktree may retain its .git file after the
            // registered administrative directory has disappeared.
            if e.downcast_ref::<std::io::Error>()
                .is_some_and(|io| io.kind() == std::io::ErrorKind::NotFound)
            {
                core::Error::Permanent("repository no longer exists".into())
            } else {
                invalid(e)
            }
        })?;
        let mut op = reader.operation();
        let missing = op.check_pins(&mut refs)?;
        op.update_refs(review, Some((revision.number, refs)))
            .map_err(invalid)?;
        if missing.is_empty() {
            Ok(())
        } else {
            Err(core::Error::Permanent(format!(
                "missing local commit {}",
                missing.join(", ")
            )))
        }
    }
    fn cleanup(&self, scope: &str, review: Id) -> core::Result<()> {
        if !Path::new(scope).try_exists().map_err(core::Error::Io)? {
            return Ok(());
        }
        self.reader(scope)
            .and_then(|r| r.operation().update_refs(review, None))
            .map_err(invalid)
    }
}

impl Code {
    pub fn default_options() -> OptionSets {
        let choice = |id: &str, label: &str| Choice {
            id: id.into(),
            label: label.into(),
            detail: None,
        };
        OptionSets {
            blocking: "approve_or_reject".into(),
            non_blocking: "seen".into(),
            sets: BTreeMap::from([
                (
                    "approve_or_reject".into(),
                    vec![
                        choice("approve", "Approve"),
                        choice("reject", "Request changes"),
                    ],
                ),
                ("seen".into(), vec![choice("seen", "Seen")]),
            ]),
        }
    }
}

impl Reader {
    /// Capture a single side without review policy, pins or a nonempty diff.
    pub fn capture(&self, name: &str) -> core::Result<Value> {
        let mut op = self.operation();
        let (snapshot, reference) = if name == "WORKTREE" {
            (op.worktree().map_err(invalid)?, None)
        } else {
            // Direct comparisons only need the named local commits.
            let (id, reference) = op.resolve(name).map_err(invalid)?;
            (op.commit(&id).map_err(invalid)?, reference)
        };
        self.side(op, name, snapshot, reference)
    }

    /// A version of these files alone, to show while the others are listed. Its `partial`
    /// names them, and it has no tree, so no index belongs to it.
    pub fn capture_first(&self, name: &str, files: &BTreeSet<String>) -> core::Result<Value> {
        let mut op = self.operation();
        let (mut snapshot, reference) = if name == "WORKTREE" {
            (op.some(files).map_err(invalid)?, None)
        } else {
            let (id, reference) = op.resolve(name).map_err(invalid)?;
            let shot = op.commit_paths(&id, Some(files)).map_err(invalid)?;
            (shot, reference)
        };
        snapshot.tree.clear();
        snapshot.partial = true;
        let files: Vec<_> = snapshot.files.keys().cloned().collect();
        let mut side = self.side(op, name, snapshot, reference)?;
        side["partial"] = json!(files);
        Ok(side)
    }

    /// The version with all files that belongs to one of `capture_first`. It has the same
    /// text in those files, also when they changed on disk since.
    pub fn capture_rest(&self, first: &Value) -> core::Result<Value> {
        if let Some(commit) = first["commit"].as_str() {
            // A branch can have moved since.
            let mut side = self.capture(commit)?;
            for name in ["requested", "requested_ref"] {
                if let Some(value) = first.get(name) {
                    side[name] = value.clone();
                }
            }
            return Ok(side);
        }
        let mut op = self.operation();
        let first = op.read(first).map_err(invalid)?;
        op.first = Some(first);
        let snapshot = op.worktree().map_err(invalid)?;
        self.side(op, "WORKTREE", snapshot, None)
    }

    fn side(
        &self,
        mut op: Operation<'_>,
        name: &str,
        snapshot: Snapshot,
        reference: Option<String>,
    ) -> core::Result<Value> {
        // A branch is the same place whether its short or its full name was sent.
        let name = reference.as_deref().unwrap_or(name);
        let mut side = op.save(&snapshot, name, None).map_err(invalid)?;
        if name == "WORKTREE" {
            side["live"] = Value::Bool(true);
            side["checkout"] = json!(snapshot.checkout());
            // There is none in a plain directory, nor while a commit is checked out.
            let branch = op.text(&["symbolic-ref", "-q", "HEAD"]).unwrap_or_default();
            if let Some(name) = branch.strip_prefix("refs/heads/") {
                side["branch"] = json!(name);
            }
        }
        Ok(side)
    }

    pub fn comparison_details(&self, payload: &Value) -> Value {
        let mut op = self.operation();
        let mut details = json!({});
        if self.root.join(".git").exists() {
            details["checkout"] = json!(op.text(&["rev-parse", "--verify", "HEAD"]).ok());
        }
        for side in ["head", "base"] {
            let shot = &payload[side];
            let id = shot["commit"].as_str().or(shot["checkout"].as_str());
            let summary = id.and_then(|id| {
                op.text(&[
                    "show",
                    "-s",
                    "--format=%cs · %s",
                    "--end-of-options",
                    id,
                    "--",
                ])
                .ok()
            });
            details[side] = json!({"id":id,"summary":summary,"requested":shot["requested"]});
        }
        details
    }

    /// The names of branches and tags. When there are too many, only the local
    /// branches, and at the end `refs/tags/..`, which Git allows no ref to be.
    pub fn refs(&self) -> core::Result<Vec<String>> {
        let read = |kinds: &[&str]| {
            let args = [&["for-each-ref", "--format=%(refname)"], kinds].concat();
            self.operation().git(&args, &[], MAX_OUTPUT)
        };
        let all = read(&["refs/heads", "refs/remotes", "refs/tags"]);
        let bytes = match all {
            Err(e) if e.root_cause().to_string() == command::TOO_LONG => {
                read(&["refs/heads"]).map(|names| [&names, b"refs/tags/..".as_slice()].concat())
            }
            all => all,
        }
        .map_err(invalid)?;
        Ok(bytes
            .split(|b| *b == b'\n')
            .filter_map(|line| std::str::from_utf8(line).ok())
            .filter(|s| !s.is_empty())
            .map(String::from)
            .collect())
    }
}
