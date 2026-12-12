//! The boundary between the generic review store and code snapshots.
use super::*;
use rvw_core::{
    self as core, Anchor, Choice, Id, Item, ItemChanges, ItemSource, Kind, OptionSets, Prepare,
    Prepared, Revision, Schemas,
};
use serde_json::{Value, json};

mod items;

/// Provided by the language index. Resolve against the supplied immutable
/// bytes and return a single, one-based inclusive definition range.
pub trait SymbolResolver: Send + Sync {
    fn resolve(
        &self,
        path: &str,
        contents: &[u8],
        symbol: &str,
        deadline: Instant,
    ) -> Result<[usize; 2]>;
}

pub struct Code {
    symbols: Option<Arc<dyn SymbolResolver>>,
    store: Arc<dyn SnapshotStore>,
}
impl Code {
    pub fn new(store: Arc<dyn SnapshotStore>) -> Self {
        Self {
            store,
            symbols: None,
        }
    }
    pub fn with_symbols(mut self, symbols: Arc<dyn SymbolResolver>) -> Self {
        self.symbols = Some(symbols);
        self
    }
    fn reader(&self, scope: &str) -> Result<Reader> {
        Reader::new(scope, self.store.clone())
    }
    pub fn snapshots(
        &self,
        scope: &str,
        revision: &Revision,
    ) -> Result<(Snapshot, Option<Snapshot>)> {
        let reader = self.reader(scope)?;
        reader.operation().snapshots(revision)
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
    core::Error::Invalid(diagnostic(&format!("{e:#}")))
}

impl Operation<'_> {
    fn save(&mut self, snapshot: &Snapshot, requested: &str) -> Result<Value> {
        let bytes = serde_json::to_vec(snapshot)?;
        self.charge(bytes.len())?;
        let key = hash(&bytes, gix_hash::Kind::Sha256)?;
        self.reader.store.put(&key, &bytes)?;
        self.check()?;
        let mut value = json!({"requested":requested,"commit":snapshot.commit,"tree":(!snapshot.tree.is_empty()).then_some(&snapshot.tree),"manifest":key});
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
        let bytes = self.reader.store.get(key, MAX_OUTPUT)?;
        self.charge(bytes.len())?;
        ensure!(
            hash(&bytes, gix_hash::Kind::Sha256)? == key,
            "corrupt snapshot manifest"
        );
        let result = serde_json::from_slice(&bytes)?;
        self.check()?;
        Ok(result)
    }
    fn snapshots(&mut self, revision: &Revision) -> Result<(Snapshot, Option<Snapshot>)> {
        let head = self.read(&revision.payload["head"])?;
        let base = &revision.payload["base"];
        Ok((
            head,
            (!base.is_null()).then(|| self.read(base)).transpose()?,
        ))
    }
    fn prepare(&mut self, payload: Value) -> Result<Prepared> {
        let req: Request = serde_json::from_value(payload)?;
        let head = if req.head == "WORKTREE" {
            self.worktree()?
        } else {
            let id = self.resolve(&req.head)?;
            self.commit(&id)?
        };
        let mut base = Value::Null;
        if let Some(name) = req.base {
            let requested = self.resolve(&name)?;
            let effective = if req.compare == Compare::Direct {
                requested.clone()
            } else {
                let tip = head
                    .commit()
                    .or(head.checkout())
                    .context("missing local commit HEAD")?;
                self.merge_base(&requested, tip)?
            };
            let before = self.commit(&effective)?;
            ensure!(before.files != head.files, "no changes between snapshots");
            base = self.save(&before, &name)?;
            base["requested_commit"] = json!(requested);
            base["compare"] = json!(req.compare);
        }
        let mut after = self.save(&head, &req.head)?;
        if head.commit.is_none() {
            after["untracked"] = json!(head.untracked);
            after["checkout"] = json!(head.checkout);
            if !head.changing.is_empty() {
                after["changing_count"] = json!(head.changing.len());
                after["changing"] = json!(head.changing.iter().take(32).collect::<Vec<_>>());
            }
        }
        Ok(Prepared {
            identity: (head.omitted_count == 0
                && !head.tree.is_empty()
                && head.raw_filters.is_empty())
            .then_some(head.tree),
            payload: json!({"head":after,"base":base}),
            ..Default::default()
        })
    }
}

impl Kind for Code {
    fn name(&self) -> &str {
        "code"
    }
    fn schemas(&self) -> Schemas {
        let ranges = json!({"type":"array","items":{"type":"array","minItems":2,"maxItems":2,"items":{"type":"integer","minimum":1}}});
        let target = json!({"type":"object","required":["path"],"properties":{"path":{"type":"string"},"lines":ranges,"base_lines":ranges,"symbol":{"type":"string"},"missing":{"type":"boolean","readOnly":true}}});
        Schemas {
            payload: json!({"type":"object","required":["head"],"properties":{"head":{"type":"string"},"base":{"type":["string","null"]},"compare":{"enum":["merge_base","direct"]}}}),
            anchor: json!({"type":["object","null"],"properties":{"path":{"type":"string"},"side":{"enum":["head","base"]},"lines":ranges["items"],"columns":ranges["items"]}}),
            target,
            response: json!({"type":"null"}),
        }
    }
    fn options(&self, _: &str) -> OptionSets {
        let choice = |id: &str, label: &str, go_ahead| Choice {
            id: id.into(),
            label: label.into(),
            detail: None,
            go_ahead,
        };
        OptionSets {
            blocking: "approve_or_reject".into(),
            non_blocking: "seen".into(),
            sets: BTreeMap::from([
                (
                    "approve_or_reject".into(),
                    vec![
                        choice("approve", "Approve", true),
                        choice("reject", "Request changes", false),
                    ],
                ),
                ("seen".into(), vec![choice("seen", "Seen", false)]),
            ]),
        }
    }
    fn prepare(&self, request: Prepare<'_>) -> core::Result<Prepared> {
        self.reader(request.scope)
            .and_then(|reader| reader.operation().prepare(request.payload))
            .map_err(invalid)
    }
    fn prepare_items(
        &self,
        scope: &str,
        revision: Option<&Revision>,
        source: ItemSource<'_>,
        items: &mut [Item],
    ) -> core::Result<ItemChanges> {
        self.reader(scope)
            .and_then(|reader| {
                reader
                    .operation()
                    .items(revision, source, items, self.symbols.as_deref())
            })
            .map_err(invalid)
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
        self.reader(scope)
            .and_then(|reader| {
                items::history(reader.operation().remap(from, to, original)).map(Option::flatten)
            })
            .map_err(invalid)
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
        if !(root.join(".git").try_exists()?
            || root.join("HEAD").try_exists()? && root.join("objects").try_exists()?)
        {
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
