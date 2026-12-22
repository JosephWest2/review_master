use super::*;
use prost::{Message, bytes::Bytes};
use rvw_git::DirectoryStore;
use std::sync::Arc;
use tempfile::TempDir;
use wire::{Document, Occurrence, Range, Single};

struct Fixture {
    dir: TempDir,
    reader: Reader,
    snapshot: Snapshot,
}
impl Fixture {
    fn new(files: &[(&str, &str)]) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("source");
        fs::create_dir(&source).unwrap();
        for (path, body) in files {
            fs::write(source.join(path), body).unwrap();
        }
        let reader =
            Reader::new(&source, Arc::new(DirectoryStore::new(dir.path()).unwrap())).unwrap();
        let snapshot = reader.snapshot("WORKTREE").unwrap();
        Self {
            dir,
            reader,
            snapshot,
        }
    }

    fn attach(&self, docs: &[Document]) -> Result<Value> {
        self.export(docs, None)
    }
    fn export(&self, docs: &[Document], tool: Option<&str>) -> Result<Value> {
        let file = self.write_index(docs, tool, &[])?;
        change(
            self.dir.path(),
            "project",
            &self.reader,
            &self.snapshot,
            Some(&file),
            None,
            None,
            &Default::default(),
        )
    }
    fn write_index(
        &self,
        docs: &[Document],
        tool: Option<&str>,
        external: &[&str],
    ) -> Result<PathBuf> {
        let mut input = vec![];
        if let Some(name) = tool {
            let metadata = wire::Metadata {
                tool: Some(wire::Tool { name: name.into() }),
            };
            prost::encoding::message::encode(1, &metadata, &mut input);
        }
        for doc in docs {
            prost::encoding::message::encode(2, doc, &mut input);
        }
        for &key in external {
            let symbol = wire::Symbol {
                symbol: key.into(),
                ..Default::default()
            };
            prost::encoding::message::encode(3, &symbol, &mut input);
        }
        let file = self.dir.path().join("prebuilt.scip");
        fs::write(&file, input)?;
        Ok(file)
    }
    fn open(&self) -> Database {
        Database::open(self.dir.path(), "project", &self.snapshot, None).unwrap()
    }
}
pub(super) fn record(key: &str, definition: bool, range: &[i32]) -> Bytes {
    Occurrence {
        range: range.to_vec(),
        symbol: key.into(),
        roles: i32::from(definition),
        ..Default::default()
    }
    .encode_to_vec()
    .into()
}
pub(super) fn doc(path: &str, occurrences: Vec<Bytes>) -> Document {
    Document {
        relative_path: path.into(),
        occurrences,
        ..Default::default()
    }
}

#[test]
fn position_units_typed_ranges_document_local_names_and_overrides() {
    let f = Fixture::new(&[
        ("a.txt", "🍐 ré\r\nré\r\n"),
        ("b.txt", "🍐 ré\nré"),
        ("c.txt", "🍐 ré\nré"),
    ]);
    let mut docs = vec![];
    for (path, encoding, start, end) in [("a.txt", 1, 5, 8), ("b.txt", 2, 3, 5), ("c.txt", 3, 2, 4)]
    {
        let typed = Occurrence {
            symbol: "local 0".into(),
            roles: 1,
            typed_range: Some(Range::Single(Single {
                line: 0,
                start,
                end,
            })),
            ..Default::default()
        };
        let reference = Occurrence {
            symbol: "local 0".into(),
            range: vec![1, 0, 1, end - start],
            documentation: vec!["Occurrence-specific note.".into()],
            ..Default::default()
        };
        let mut d = doc(
            path,
            vec![
                typed.encode_to_vec().into(),
                reference.encode_to_vec().into(),
            ],
        );
        d.position_encoding = encoding;
        d.symbols.push(wire::Symbol {
            symbol: "local 0".into(),
            display_name: "ré".into(),
            documentation: vec!["Symbol help.".into()],
            ..Default::default()
        });
        docs.push(d);
    }
    assert_eq!(f.attach(&docs).unwrap()["occurrences"], 6);
    let db = f.open();
    for path in ["a.txt", "b.txt", "c.txt"] {
        let file = db.file(path, None).unwrap();
        assert_eq!(file.links().count(), 2);
        let (_, Answer::Jump { target, .. }) = file.lookup(2, 2, false, 0).unwrap() else {
            panic!()
        };
        assert_eq!(target.path, path);
        assert_eq!(target.span.columns, [3, 4]);
        assert_eq!(target.documentation, Some("Occurrence-specific note."));
        assert!(file.lookup(2, 3, false, 0).is_none());
        let (_, Answer::Matches { targets, .. }) = file.lookup(1, 4, true, 0).unwrap() else {
            panic!()
        };
        assert_eq!(targets.len(), 2);
        assert_eq!(targets[0].excerpt.as_deref(), Some("🍐 ré"));
        assert_eq!(targets[0].kind, Some(Kind::Declaration));
        assert!(targets.iter().all(|t| t.path == path));
    }
}

#[test]
fn unstated_encoding_skips_only_columns_after_non_ascii_text() {
    // scip-python states no encoding. A name after "é" could be at UTF-8
    // byte 14 or UTF-16 unit 13; leave it to the parser, keep the rest.
    let f = Fixture::new(&[("a.py", "x = 'é'; y = x\nz = x\n")]);
    let d = doc(
        "a.py",
        vec![
            record("local 0", true, &[0, 0, 1]),
            record("local 0", false, &[0, 13, 14]),
            record("local 0", false, &[0, 12, 13]),
            record("local 0", false, &[1, 4, 5]),
        ],
    );
    assert_eq!(f.attach(&[d]).unwrap()["occurrences"], 2);
    let db = f.open();
    let file = db.file("a.py", None).unwrap();
    assert!(file.lookup(1, 14, false, 0).is_none());
    let (_, Answer::Jump { target, .. }) = file.lookup(2, 5, false, 0).unwrap() else {
        panic!()
    };
    assert_eq!((target.span.line, target.span.columns), (1, [1, 1]));
    // Read as UTF-8, the UTF-16 range of the second x is the first x.
    let f = Fixture::new(&[("b.py", "x = 1\néé x x\n")]);
    let d = doc(
        "b.py",
        vec![
            record("local 0", true, &[0, 0, 1]),
            record("local 0", false, &[1, 5, 6]),
        ],
    );
    assert_eq!(f.attach(&[d]).unwrap()["occurrences"], 1);
    assert!(
        f.open()
            .file("b.py", None)
            .unwrap()
            .lookup(2, 6, false, 0)
            .is_none()
    );
}

#[test]
fn a_document_that_does_not_fit_its_file_leaves_that_file_to_the_parser() {
    // scip-python declares PEP 695 classes at the wrong place. One such
    // line in django must not refuse the other 7,000 files.
    let f = Fixture::new(&[("a.py", "class A[T]: pass\n"), ("b.py", "b = 1\nb\n")]);
    let bad = doc(
        "a.py",
        vec![record("scip-python python x 1 a/A#", true, &[0, 8, 9])],
    );
    let mut bad_symbol = bad.clone();
    bad_symbol.symbols.push(wire::Symbol {
        symbol: "scip-python python x 1 a/A#".into(),
        display_name: "A".into(),
        ..Default::default()
    });
    let good = doc(
        "b.py",
        vec![
            record("local 0", true, &[0, 0, 1]),
            record("local 0", false, &[1, 0, 1]),
        ],
    );
    // scip-dotnet also exports generated sources from the ignored obj/.
    let generated = doc("obj/Usings.g.cs", vec![record("local 0", true, &[0, 0, 1])]);
    let result = f.attach(&[bad_symbol.clone(), good, generated]).unwrap();
    assert_eq!(
        (result["documents"].as_u64(), result["occurrences"].as_u64()),
        (Some(1), Some(2))
    );
    assert_eq!(result["skipped"], 2);
    let skipped = result["skipped_files"].to_string();
    assert!(
        skipped.contains("a.py: line 1: SCIP definition differs"),
        "{skipped}"
    );
    assert!(
        skipped.contains("obj/Usings.g.cs: not a saved source file"),
        "{skipped}"
    );
    let db = f.open();
    assert!(
        db.file("a.py", None).is_err() || db.file("a.py", None).unwrap().links().next().is_none()
    );
    // Files are numbered by position: b.py must keep its own answers.
    let file = db.file("b.py", None).unwrap();
    let (_, Answer::Jump { target, .. }) = file.lookup(2, 1, false, 0).unwrap() else {
        panic!()
    };
    assert_eq!((target.path, target.span.line), ("b.py", 1));
    // An export of another tree matches nothing, and says why.
    let error = f.attach(&[bad_symbol]).unwrap_err().to_string();
    assert!(
        error.contains("No SCIP document matches this snapshot"),
        "{error}"
    );
}

#[test]
fn java_constructors_are_declared_on_the_class_name() {
    // scip-java declares an implicit constructor on the class name, with
    // the display name <init>. It must not make the file look stale.
    let f = Fixture::new(&[("A.java", "class A {}\nclass B { A a = new A(); }\n")]);
    let class = "scip-java maven . . p/A#";
    let init = "scip-java maven . . p/A#`<init>`().";
    let mut d = doc(
        "A.java",
        vec![
            record(class, true, &[0, 6, 7]),
            record(init, true, &[0, 6, 7]),
            record(class, false, &[1, 10, 11]),
            record(init, false, &[1, 20, 21]),
        ],
    );
    for (symbol, name) in [(class, "A"), (init, "<init>")] {
        d.symbols.push(wire::Symbol {
            symbol: symbol.into(),
            display_name: name.into(),
            ..Default::default()
        });
    }
    let result = f.attach(&[d]).unwrap();
    assert_eq!(
        (result["skipped"].as_u64(), result["occurrences"].as_u64()),
        (Some(0), Some(4))
    );
    let db = f.open();
    let file = db.file("A.java", None).unwrap();
    let (_, Answer::Jump { target, .. }) = file.lookup(2, 21, false, 0).unwrap() else {
        panic!()
    };
    assert_eq!((target.span.line, target.span.columns), (1, [7, 7]));
}

#[test]
fn reject_mismatched_source_offsets_and_paths_before_replacing_an_attachment() {
    let f = Fixture::new(&[("a.rs", "🍐 name\n")]);
    let mut valid = doc("a.rs", vec![record("local 0", true, &[0, 5, 9])]);
    valid.position_encoding = 1;
    f.attach(std::slice::from_ref(&valid)).unwrap();
    let before = f.open();
    for path in [
        "../a.rs",
        "/a.rs",
        "sub/../a.rs",
        "sub\\a.rs",
        "untracked.rs",
        "",
    ] {
        let mut bad = valid.clone();
        bad.relative_path = path.into();
        assert!(f.attach(&[bad]).is_err(), "{path}");
    }
    for range in [
        &[0, 2, 9][..],
        &[0, 5, 10],
        &[-1, 0, 1],
        &[0, 6, 5],
        &[1, 0, 3],
        &[0, 1],
    ] {
        let mut bad = valid.clone();
        bad.occurrences.push(record("local 1", false, range));
        assert!(f.attach(&[bad]).is_err(), "{range:?}");
    }
    let mut stale = valid.clone();
    stale.text = "🍐 else\n".into();
    assert!(f.attach(&[stale]).is_err());
    stale = valid.clone();
    stale.symbols.push(wire::Symbol {
        symbol: "local 0".into(),
        display_name: "else".into(),
        ..Default::default()
    });
    assert!(f.attach(&[stale]).is_err());
    assert!(f.attach(&[valid.clone(), valid.clone()]).is_err());
    assert_eq!(before.id, f.open().id);
    f.attach(&[valid]).unwrap();
    let after = f.open();
    assert_ne!(before.id, after.id);
    assert_eq!(after.id, f.open().id);
    assert_eq!(f.open().file("a.rs", None).unwrap().links().count(), 1);
    assert!(Database::open(f.dir.path(), "other", &f.snapshot, None).is_none());
}

#[test]
fn multiple_definitions_are_choices_and_uncertain_ranges_fall_back() {
    let text = "get(name: string)\nget(id: number)\nget\nalias\nget\nget\n";
    let f = Fixture::new(&[("api.ts", text)]);
    let id = "test npm lib 1.0 get().";
    let mut body = doc(
        "api.ts",
        vec![
            record(id, true, &[1, 0, 3]),
            record(id, true, &[0, 0, 3]),
            record(id, false, &[2, 0, 3]),
            record(id, false, &[3, 0, 5]),
            record(id, false, &[4, 0, 3]),
            record("local 4", false, &[4, 0, 3]),
            record(id, true, &[0, 0, 3]),
            record(id, false, &[5, 0, 3]),
        ],
    );
    f.attach(std::slice::from_ref(&body)).unwrap();
    let db = f.open();
    let file = db.file("api.ts", None).unwrap();
    let (
        _,
        Answer::Matches {
            targets,
            badge: Badge::Scip,
            ..
        },
    ) = file.lookup(3, 1, false, 0).unwrap()
    else {
        panic!()
    };
    assert_eq!(
        targets
            .iter()
            .map(|l| (l.span.line, l.signature))
            .collect::<Vec<_>>(),
        [(1, Some("get(name: string)")), (2, Some("get(id: number)"))]
    );
    assert!(file.lookup(4, 1, false, 0).is_none());
    assert!(file.lookup(5, 1, false, 0).is_none());
    assert!(file.lookup(6, 1, false, 0).is_some());
    // Embedded text verifies even an alias without guessing its spelling.
    body.text = text.into();
    f.attach(&[body]).unwrap();
    assert!(
        f.open()
            .file("api.ts", Some(4))
            .unwrap()
            .lookup(4, 4, false, 0)
            .is_some()
    );
    assert!(file.lookup(4, 1, false, 0).is_none());
}

#[test]
fn uses_page_in_symbol_order_across_files_with_a_distinct_same_named_method() {
    let f = Fixture::new(&[
        ("calls.ts", &"get();\n".repeat(70)),
        ("lib.ts", "get\nget\n"),
    ]);
    let id = "test npm lib 1 A#get().";
    let other = "test npm lib 1 B#get().";
    let calls = doc(
        "calls.ts",
        (0..70)
            .map(|i| record(if i == 6 { other } else { id }, false, &[i, 0, 3]))
            .collect(),
    );
    let library = doc(
        "lib.ts",
        vec![
            record(id, true, &[0, 0, 3]),
            record(other, true, &[1, 0, 3]),
        ],
    );
    f.attach(&[calls, library]).unwrap();
    let db = f.open();
    let file = db.file("calls.ts", Some(3)).unwrap();
    let uses = |offset| {
        let (
            _,
            Answer::Matches {
                targets,
                badge: Badge::ScipUses,
                truncated,
            },
        ) = file.lookup(3, 1, true, offset).unwrap()
        else {
            panic!()
        };
        assert_eq!(truncated, offset == 0);
        targets
    };
    // Paging reads only one extra hit to decide whether to offer more.
    assert_eq!(file.page(3, 1, true, 0).unwrap().2, LIMIT + 1);
    let mut hits = uses(0);
    assert_eq!(hits.len(), 64);
    hits.extend(uses(64));
    assert_eq!(hits.len(), 70);
    assert_eq!(hits[0].path, "lib.ts");
    assert_eq!(hits.last().unwrap().span.line, 70);
    assert!(hits.iter().all(|l| l.span.line != 7));
}

#[test]
fn descriptors_preserve_quoted_parts_and_identify_method_owners() {
    for (key, path, owner, name) in [
        (
            "rust-analyzer cargo a 1.0 state/impl#[GlobalState]respond().",
            "a::state::GlobalState::respond",
            Some("GlobalState"),
            "respond",
        ),
        (
            "rust-analyzer cargo core 1.0 option/impl#[`Option<T>`]map().",
            "core::option::Option<T>::map",
            Some("Option<T>"),
            "map",
        ),
        (
            "scip-typescript npm my  package 1.0 `colors.ts`/Palette#get(+1).",
            "my package::colors.ts::Palette::get",
            Some("Palette"),
            "get",
        ),
        (
            "scip-typescript npm . . `a.ts`/`a``b`.",
            "a.ts::a`b",
            None,
            "a`b",
        ),
        (
            "rust-analyzer cargo tracing 1 macros/error!",
            "tracing::macros::error!",
            None,
            "error",
        ),
    ] {
        let result = display::name(key).unwrap();
        assert_eq!(result.origin, path);
        assert_eq!(result.owner.as_deref(), owner);
        assert_eq!(result.terminal, name);
    }
    assert!(display::name("local 2").is_none());
}

#[test]
fn typescript_signature_preserves_type_and_following_examples() {
    let mut info = wire::Symbol {
        documentation: vec![
            "```ts\n(method) get(name: string): string\n```".into(),
            "Finds a color.\n\n```ts\ncolor.get('tea')\n```".into(),
        ],
        ..Default::default()
    };
    display::typescript_signature(&mut info);
    assert_eq!(
        info.signature.unwrap().text,
        "(method) get(name: string): string"
    );
    assert_eq!(
        info.documentation,
        ["Finds a color.\n\n```ts\ncolor.get('tea')\n```"]
    );
}

#[test]
fn typescript_constructor_and_property_descriptors_match_the_source_spelling() {
    let f = Fixture::new(&[(
        "a.ts",
        "constructor() {}\nnew Rows()\nnew Dogs()\nvalue: 1\nobj.value\nget size() {}\nobj.size\n",
    )]);
    let constructor = "scip-typescript npm app 1 `a.ts`/Rows#`<constructor>`().";
    let value = "scip-typescript npm app 1 `a.ts`/value12:";
    let size = "scip-typescript npm app 1 `a.ts`/Rows#`<get>size`().";
    let body = doc(
        "a.ts",
        vec![
            record(constructor, false, &[1, 4, 8]),
            record(constructor, false, &[2, 4, 8]),
            record(constructor, true, &[0, 0, 11]),
            record(value, true, &[3, 0, 5]),
            record(value, false, &[4, 4, 9]),
            record(size, true, &[5, 4, 8]),
            record(size, false, &[6, 4, 8]),
        ],
    );
    assert_eq!(
        f.export(&[body], Some("scip-typescript")).unwrap()["occurrences"],
        6
    );
    let db = f.open();
    let file = db.file("a.ts", None).unwrap();
    for (line, expected) in [(2, 1), (5, 4), (7, 6)] {
        assert!(
            matches!(file.lookup(line,5,false,0), Some((_,Answer::Jump {target, ..})) if target.span.line == expected)
        );
    }
    assert!(file.lookup(3, 5, false, 0).is_none());
}

#[test]
fn a_textless_global_declaration_needs_to_match_the_descriptor_when_there_is_no_display_name() {
    let f = Fixture::new(&[("test.ts", "fetch()\nfetch()\n")]);
    let key = "scip-typescript npm lib 1.0 `test.ts`/store().";
    let wrong = doc(
        "test.ts",
        vec![
            record(key, true, &[0, 0, 5]),
            record(key, false, &[1, 0, 5]),
        ],
    );
    assert!(f.export(&[wrong], Some("scip-typescript")).is_err());
    assert!(Database::open(f.dir.path(), "project", &f.snapshot, None).is_none());
}

#[test]
fn a_bare_local_reference_leaves_both_commands_to_the_parser() {
    let f = Fixture::new(&[("file.ts", "send()\ngo()\n")]);
    let body = doc(
        "file.ts",
        vec![
            record("local 9", false, &[0, 0, 4]),
            record("local 5", true, &[1, 0, 2]),
        ],
    );
    f.attach(&[body]).unwrap();
    let db = f.open();
    let file = db.file("file.ts", None).unwrap();
    assert_eq!(file.links().count(), 1);
    assert!(file.lookup(1, 1, false, 0).is_none());
    assert!(file.lookup(1, 1, true, 0).is_none());
}

#[test]
fn bare_library_symbols_verify_the_name_in_the_saved_source() {
    let f = Fixture::new(&[("src.rs", "map()\nzip()\n")]);
    let id = "rust-analyzer cargo core 1.0 option/impl#[`Option<T>`]map().";
    let doc = doc(
        "src.rs",
        vec![record(id, false, &[0, 0, 3]), record(id, false, &[1, 0, 3])],
    );
    assert_eq!(f.attach(&[doc]).unwrap()["occurrences"], 1);
    let db = f.open();
    let file = db.file("src.rs", None).unwrap();
    assert!(matches!(
        file.lookup(1, 2, false, 0),
        Some((
            _,
            Answer::External {
                origin: "core::option::Option<T>::map",
                ..
            }
        ))
    ));
    assert!(file.lookup(2, 2, false, 0).is_none());
}

struct Navigation {
    api: crate::Api,
    exploration: Value,
    path: String,
}

impl Navigation {
    async fn attach(
        f: &Fixture,
        docs: &[Document],
        base: Option<&str>,
        external: &[&str],
    ) -> Result<Self> {
        let tool = if docs[0].relative_path.ends_with(".rs") {
            "rust-analyzer"
        } else {
            "scip-typescript"
        };
        let index = f.write_index(docs, Some(tool), external)?;
        Self::open(f, index, base, &docs[0].relative_path).await
    }

    async fn open(f: &Fixture, index: PathBuf, base: Option<&str>, path: &str) -> Result<Self> {
        let repo = f.dir.path().canonicalize()?.join("source");
        let api = crate::Api::open(f.dir.path(), 0, "a".repeat(64)).await?;
        for at in ["WORKTREE"].into_iter().chain(base) {
            api.change_index(
                repo.to_str().unwrap().into(),
                at.into(),
                Some(index.clone()),
                None,
            )
            .await?;
        }
        let shot = api.explore(json!({"repo":repo,"compare":base})).await?;
        Ok(Self {
            api,
            exploration: shot["exploration_id"].clone(),
            path: path.to_owned(),
        })
    }

    async fn read(&self, name: &str, mut input: Value) -> Result<Value> {
        input["exploration_id"] = self.exploration.clone();
        input["path"] = json!(self.path);
        let response = self.api.viewer_request(name, input).await?;
        let body = axum::body::to_bytes(response.into_body(), 1 << 20).await?;
        let tail = std::str::from_utf8(&body)?.lines().next_back().unwrap();
        Ok(serde_json::from_str(tail)?)
    }

    async fn point(&self, side: &str, action: &str, line: u32, column: u32) -> Result<Value> {
        self.read(
            "navigation",
            json!({"action":action,"side":side,"line":line,"column":column}),
        )
        .await
    }

    async fn refreshed(&self, side: &str) -> Result<Value> {
        use std::time::{Duration, Instant};
        let start = Instant::now();
        loop {
            let page = self
                .read("navigation", json!({"action":"links","side":side}))
                .await?;
            if page["pending"] == false {
                return Ok(page);
            }
            assert!(start.elapsed() < Duration::from_secs(5));
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }
}

fn link(page: &Value, line: u32, start: u32) -> &Value {
    page["links"]
        .as_array()
        .unwrap()
        .iter()
        .find(|l| l["line"] == line && l["columns"][0] == start)
        .unwrap()
}

#[tokio::test]
async fn partial_index_keeps_local_definitions_and_exact_references_on_each_side() -> Result<()> {
    use std::process::Command;

    // A size-limited export keeps main.ts but omits core.ts and caller.ts.
    // The definition moved between snapshots, while the callers stayed put.
    let f = Fixture::new(&[
        (
            "core.ts",
            "/** Before. */\nexport function calculate() {}\n",
        ),
        (
            "main.ts",
            "import { calculate } from './core';\ncalculate();\ncalculate();\nother.calculate();\n",
        ),
        (
            "caller.ts",
            "import { calculate } from './core';\ncalculate();\n",
        ),
    ]);
    let repo = f.dir.path().canonicalize()?.join("source");
    for args in [
        &["init", "-q"][..],
        &["add", "."],
        &["commit", "-qm", "Base"],
    ] {
        let status = Command::new("git")
            .current_dir(&repo)
            .env_clear()
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .args([
                "-c",
                "user.name=Example",
                "-c",
                "user.email=test@example.invalid",
            ])
            .args(args)
            .status()?;
        assert!(status.success(), "{args:?}");
    }
    fs::write(
        repo.join("core.ts"),
        "\n/** After. */\nexport function calculate() {}\n",
    )?;
    let id = "scip-typescript npm app 1 `core.ts`/calculate().";
    let other = "scip-typescript npm library 1 Service#calculate().";
    let calls = doc(
        "main.ts",
        vec![
            record(id, false, &[0, 9, 18]),
            record(id, false, &[1, 0, 9]),
            record(id, false, &[2, 0, 9]),
            record(other, false, &[3, 6, 15]),
        ],
    );
    let nav = Navigation::attach(&f, &[calls], Some("HEAD"), &[]).await?;
    let open = || nav.read("file_rows", json!({"navigation":true}));
    // A point request can start the parser. A caller that stops refreshing
    // when pending clears must see the local definition.
    let cold = nav.point("base", "definition", 2, 4).await?;
    assert!(
        cold["pending"] == true || cold["answer"]["badge"] == "resolved",
        "{cold}"
    );
    let first = open().await?;
    assert_ne!(first["head"]["attachment"], first["base"]["attachment"]);
    for (side, line, help) in [("head", 3, "After."), ("base", 2, "Before.")] {
        let refreshed = nav.refreshed(side).await?;
        let id = &refreshed["attachment"];
        assert!(id.is_string());
        let local = nav.point(side, "definition", 2, 4).await?;
        assert_eq!(&local["attachment"], id);
        assert_eq!(local["columns"], json!([1, 9]));
        assert_eq!(local["answer"]["badge"], "resolved", "{side}: {local}");
        assert_eq!(local["answer"]["target"]["path"], "core.ts");
        assert_eq!(local["answer"]["target"]["line"], line);
        let external = nav.point(side, "definition", 4, 7).await?;
        assert_eq!(&external["attachment"], id);
        assert_eq!(external["answer"]["origin"], "library::Service::calculate");
        let stream = open().await?;
        for batch in [&first[side], &refreshed, &stream[side]] {
            assert_eq!(&batch["attachment"], id);
            assert_eq!(batch["scip"], true);
            assert_eq!(link(batch, 4, 7)["answer"], external["answer"]);
            if batch["pending"] == false {
                let call = link(batch, 2, 1);
                assert_eq!(call["answer"], local["answer"]);
                assert_eq!(batch["docs"][call["doc"].as_u64().unwrap() as usize], help);
            }
        }
        // The export's uses are exact for main.ts. It omits caller.ts, so
        // the list goes on with the parser's uses there.
        let uses = nav.point(side, "references", 2, 4).await?;
        assert_eq!(&uses["attachment"], id);
        assert_eq!(uses["answer"]["badge"], "scip_uses");
        let hits = uses["answer"]["targets"].as_array().unwrap();
        assert_eq!(
            hits.iter().map(|t| &t["line"]).collect::<Vec<_>>(),
            [1, 2, 3]
        );
        assert_eq!(uses["answer"]["truncated"], true, "{uses}");
        let rest = nav
            .read(
                "navigation",
                json!({"action":"references","side":side,"line":2,"column":4,"offset":3}),
            )
            .await?;
        assert_eq!(rest["answer"]["badge"], "syntactic", "{rest}");
        let rest = rest["answer"]["targets"].as_array().unwrap();
        assert_eq!(
            rest.iter()
                .map(|t| (&t["path"], &t["line"]))
                .collect::<Vec<_>>(),
            [
                (&json!("caller.ts"), &json!(1)),
                (&json!("caller.ts"), &json!(2))
            ]
        );
    }
    nav.api.shutdown().await;
    Ok(())
}

#[tokio::test]
async fn partial_index_respects_scopes_builtins_and_attached_choices() -> Result<()> {
    let source = "\
function run() {}
run();
run();
run();
String(1);
Number(2);
declare function pick(n: number): string;
declare function pick(s: string): string;
pick(1);
run();
run();
";
    let f = Fixture::new(&[
        ("main.ts", source),
        (
            "extra.ts",
            "\
export function run(): number;
export function run(value: string): string;
export function run(value?: string) { return value ?? 0; }
",
        ),
    ]);
    let local = "test npm source 1 run().";
    let exact = "test npm lib 1 A#run().";
    let multiple = "test npm lib 1 B#run().";
    let number = "test npm lib 1 Number().";
    let explicit = "test npm source 1 run(+1).";
    let mut main = doc(
        "main.ts",
        vec![
            record(local, false, &[1, 0, 3]),
            record(exact, false, &[2, 0, 3]),
            record(multiple, false, &[3, 0, 3]),
            record("test npm lib 1 String().", false, &[4, 0, 6]),
            record(number, false, &[5, 0, 6]),
            record("test npm source 1 pick().", false, &[8, 0, 4]),
            // This occurrence includes parentheses outside the name.
            record(local, false, &[9, 0, 5]),
            // Listed explicitly as external, without any documentation.
            record(explicit, false, &[10, 0, 3]),
        ],
    );
    main.text = source.into();
    for id in [local, number] {
        main.symbols.push(wire::Symbol {
            symbol: id.into(),
            documentation: vec!["Attached help.".into()],
            ..Default::default()
        });
    }
    let extra = doc(
        "extra.ts",
        vec![
            record(multiple, true, &[0, 16, 19]),
            record(multiple, true, &[1, 16, 19]),
            record(exact, true, &[2, 16, 19]),
        ],
    );
    let nav = Navigation::attach(&f, &[main, extra], None, &[explicit]).await?;
    let early = nav.point("head", "definition", 3, 2).await?;
    assert_eq!(early["pending"], false);
    let page = nav.refreshed("head").await?;
    let answer = |line| &link(&page, line, 1)["answer"];
    for line in [2, 3, 4, 5, 6, 9, 10, 11] {
        let point = nav.point("head", "definition", line, 2).await?;
        assert_eq!(point["answer"], *answer(line), "{line}");
    }
    assert_eq!(answer(2)["badge"], "scoped");
    assert_eq!(answer(2)["target"]["line"], 1);
    assert_eq!(answer(3)["badge"], "scip");
    assert_eq!(answer(3)["target"]["path"], "extra.ts");
    assert_eq!(answer(4)["badge"], "scip");
    assert_eq!(answer(4)["targets"].as_array().unwrap().len(), 2);
    // Both files are in the export, so its use list is complete.
    let uses = nav.point("head", "references", 4, 2).await?;
    assert_eq!(uses["answer"]["badge"], "scip_uses", "{uses}");
    assert_eq!(uses["answer"]["truncated"], false, "{uses}");
    assert_eq!(answer(5)["reference"], "js.String");
    assert_eq!(answer(6)["kind"], "external");
    assert_eq!(
        page["docs"][link(&page, 6, 1)["doc"].as_u64().unwrap() as usize],
        "Attached help."
    );
    assert_eq!(answer(9)["badge"], "scoped");
    assert_eq!(answer(9)["targets"].as_array().unwrap().len(), 2);
    assert_eq!(answer(10)["kind"], "external");
    assert_eq!(link(&page, 10, 1)["columns"], json!([1, 5]));
    assert_eq!(answer(11)["kind"], "external");
    nav.api.shutdown().await;
    Ok(())
}

#[tokio::test]
async fn external_attributes_do_not_follow_unrelated_scoped_or_imported_names() -> Result<()> {
    let f = Fixture::new(&[
        ("api.ts", "export function marked() {}\n"),
        (
            "main.tsx",
            "\
import { marked } from './api';
const dim = false;
<input marked={marked()} dim={dim} />;
<input marked />;
",
        ),
    ]);
    let attr = "scip-typescript npm ui 1 types/`jsx.d.ts`/Input#marked.";
    let dim = "scip-typescript npm ui 1 types/`jsx.d.ts`/Element#dim.";
    let imported = "scip-typescript npm app 1 `api.ts`/marked().";
    let mut main = doc(
        "main.tsx",
        vec![
            record("local 0", true, &[1, 6, 9]),
            record(attr, false, &[2, 7, 13]),
            record(imported, false, &[2, 15, 21]),
            record(dim, false, &[2, 25, 28]),
            record(attr, false, &[3, 7, 13]),
        ],
    );
    main.symbols.push(wire::Symbol {
        symbol: dim.into(),
        documentation: vec![
            "```ts\n(property) dim: boolean\n```".into(),
            "Attribute help.".into(),
        ],
        ..Default::default()
    });
    let api = doc("api.ts", vec![record(imported, true, &[0, 16, 22])]);
    let nav = Navigation::attach(&f, &[main, api], None, &[]).await?;
    let page = nav.refreshed("head").await?;
    let stream = nav.read("file_rows", json!({"navigation":true})).await?;
    for (column, origin) in [
        (8, "ui::types::jsx.d.ts::Input::marked"),
        (26, "ui::types::jsx.d.ts::Element::dim"),
    ] {
        let point = nav.point("head", "definition", 3, column).await?;
        assert_eq!(point["answer"]["origin"], origin, "{point}");
        for batch in [&page, &stream["head"]] {
            assert_eq!(link(batch, 3, column)["answer"], point["answer"]);
        }
    }
    let prop = link(&page, 3, 26);
    assert_eq!(prop["answer"]["signature"], "(property) dim: boolean");
    assert_eq!(
        page["docs"][prop["doc"].as_u64().unwrap() as usize],
        "Attribute help."
    );
    let uses = nav.point("head", "references", 3, 8).await?;
    assert_eq!(uses["answer"]["badge"], "scip_uses");
    assert_eq!(uses["answer"]["targets"].as_array().unwrap().len(), 2);
    assert_eq!(link(&page, 3, 16)["answer"]["badge"], "scip");
    assert_eq!(link(&page, 3, 31)["answer"]["badge"], "scoped");
    nav.api.shutdown().await;
    Ok(())
}

#[tokio::test]
async fn external_rust_import_and_method_do_not_jump_to_local_namesakes() -> Result<()> {
    let f = Fixture::new(&[(
        "main.rs",
        "\
use std::fmt::{Display as _};
struct Display;
impl Wrapper {
    fn push(&mut self) {
        self.push(1);
    }
}
",
    )]);
    let display = "rust-analyzer cargo core 1 fmt/Display#";
    let push = "rust-analyzer cargo alloc 1 vec/impl#[`Vec<T, A>`]push().";
    let wrapper = "rust-analyzer cargo app 1 impl#[Wrapper]push().";
    for include_declarations in [false, true] {
        let mut main = doc(
            "main.rs",
            vec![
                record(display, false, &[0, 15, 22]),
                record(push, false, &[4, 13, 17]),
            ],
        );
        if include_declarations {
            main.occurrences.extend([
                record("rust-analyzer cargo app 1 Display#", true, &[1, 7, 14]),
                record(wrapper, true, &[3, 7, 11]),
            ]);
        }
        let nav = Navigation::attach(&f, &[main], None, &[]).await?;
        let page = nav.refreshed("head").await?;
        for (line, column, origin) in [
            (1, 16, "core::fmt::Display"),
            (5, 14, "alloc::vec::Vec<T, A>::push"),
        ] {
            let point = nav.point("head", "definition", line, column).await?;
            assert_eq!(point["answer"]["origin"], origin, "{point}");
            assert_eq!(link(&page, line, column)["answer"], point["answer"]);
        }
        nav.api.shutdown().await;
    }
    Ok(())
}

#[tokio::test]
async fn partial_index_checks_the_declaration_behind_an_alias() -> Result<()> {
    let source = "\
import { build as make } from './lib';
export const result = make();
make();
make();
make();
make();
";
    let f = Fixture::new(&[
        ("main.ts", source),
        ("lib.ts", "export function build() {}\n"),
    ]);
    // The export retained a verified alias, but omitted lib.ts entirely.
    // Only the first call agrees on declaration, file, package and owner.
    let result = "scip-typescript npm app 1 `main.ts`/result.";
    let build = "scip-typescript npm app 1 `lib.ts`/build().";
    let mut main = doc(
        "main.ts",
        vec![
            record(result, true, &[1, 13, 19]),
            record(build, false, &[1, 22, 26]),
        ],
    );
    main.text = source.into();
    for (i, key) in [
        "scip-typescript npm app 1 `lib.ts`/different().",
        "scip-typescript npm app 1 `other.ts`/build().",
        "scip-typescript npm app 2 `lib.ts`/build().",
        "scip-typescript npm app 1 `lib.ts`/Service#build().",
    ]
    .into_iter()
    .enumerate()
    {
        main.occurrences
            .push(record(key, false, &[i as i32 + 2, 0, 4]));
    }
    let nav = Navigation::attach(&f, &[main], None, &[]).await?;
    let page = nav.refreshed("head").await?;
    let call = nav.point("head", "definition", 2, 23).await?;
    assert_eq!(call["answer"]["target"]["path"], "lib.ts", "{call}");
    assert_eq!(call["answer"], link(&page, 2, 23)["answer"]);
    for line in 3..=6 {
        let point = nav.point("head", "definition", line, 1).await?;
        assert_eq!(point["answer"]["kind"], "external", "{line}: {point}");
        assert_eq!(point["answer"], link(&page, line, 1)["answer"]);
    }
    nav.api.shutdown().await;
    Ok(())
}

#[tokio::test]
async fn parser_overloads_cannot_borrow_another_symbols_declaration() -> Result<()> {
    let f = Fixture::new(&[(
        "main.ts",
        "\
declare function run(s: string): string;
declare function run(n: number): string;
run(true);
",
    )]);
    // Same package, name and file. Only one parser candidate has an
    // indexed definition, and it has a different SCIP disambiguator.
    let first = "test npm example 1 run(+1).";
    let other = "test npm example 1 run(+2).";
    let main = doc(
        "main.ts",
        vec![
            record(first, true, &[1, 17, 20]),
            record(other, false, &[2, 0, 3]),
        ],
    );
    let nav = Navigation::attach(&f, &[main], None, &[]).await?;
    let page = nav.refreshed("head").await?;
    let point = nav.point("head", "definition", 3, 2).await?;
    assert_eq!(point["answer"]["kind"], "external", "{point}");
    assert_eq!(point["answer"], link(&page, 3, 1)["answer"]);
    nav.api.shutdown().await;
    Ok(())
}

#[tokio::test]
async fn an_index_without_the_declaring_file_keeps_the_parser_best_matches() -> Result<()> {
    // Seen on rust-analyzer: an index for another commit no longer fits
    // change.rs, so that file is skipped and its declarations are absent.
    let f = Fixture::new(&[
        (
            "lib.rs",
            "mod change;\npub use crate::{change::FileChange};\npub use std::fmt::Display;\n",
        ),
        ("change.rs", "pub struct FileChange;\n"),
    ]);
    let mut lib = doc(
        "lib.rs",
        vec![
            record(
                "rust-analyzer cargo app 1 change/FileChange#",
                false,
                &[1, 24, 34],
            ),
            record(
                "rust-analyzer cargo core 1 fmt/Display#",
                false,
                &[2, 18, 25],
            ),
        ],
    );
    // The module's entry marks package app as part of this repository.
    let module = "rust-analyzer cargo app 1 change/";
    lib.occurrences.push(record(module, true, &[0, 4, 10]));
    lib.symbols.push(wire::Symbol {
        symbol: module.into(),
        ..Default::default()
    });
    let nav = Navigation::attach(&f, &[lib], None, &[]).await?;
    let page = nav.refreshed("head").await?;
    let local = nav.point("head", "definition", 2, 25).await?;
    assert_eq!(local["answer"]["kind"], "matches", "{local}");
    assert_eq!(local["answer"]["targets"][0]["path"], "change.rs");
    // The link stream sends a ranked list once and refers to it by id.
    let listed = &link(&page, 2, 25)["answer"];
    assert_eq!(listed["kind"], "candidates", "{listed}");
    let id = listed["id"].as_u64().unwrap() as usize;
    assert_eq!(page["candidates"][id], local["answer"]);
    let external = nav.point("head", "definition", 3, 19).await?;
    assert_eq!(
        external["answer"]["origin"], "core::fmt::Display",
        "{external}"
    );
    nav.api.shutdown().await;
    Ok(())
}

#[tokio::test]
async fn streamed_choice_lists_hold_what_the_card_shows_and_a_point_lookup_holds_all() -> Result<()>
{
    // Every reader receives the stream, index or not. A long list is cut
    // to the card's rows there; pinning it asks for the whole list.
    let mut files = vec![("main.rs", "fn go() { run(); }\n".to_owned())];
    for i in 0..7 {
        files.push((
            [
                "m0.rs", "m1.rs", "m2.rs", "m3.rs", "m4.rs", "m5.rs", "m6.rs",
            ][i],
            "pub fn run() {}\n".into(),
        ));
    }
    let files = files
        .iter()
        .map(|(p, s)| (*p, s.as_str()))
        .collect::<Vec<_>>();
    let f = Fixture::new(&files);
    let main = doc("main.rs", vec![record("local 0", true, &[0, 3, 5])]);
    let nav = Navigation::attach(&f, &[main], None, &[]).await?;
    let page = nav.refreshed("head").await?;
    let listed = &link(&page, 1, 11)["answer"];
    assert_eq!(listed["kind"], "candidates", "{listed}");
    let preview = &page["candidates"][listed["id"].as_u64().unwrap() as usize];
    assert_eq!(preview["targets"].as_array().unwrap().len(), 5, "{preview}");
    assert_eq!(
        (&preview["total"], &preview["preview"]),
        (&json!(7), &json!(true))
    );
    let point = nav.point("head", "definition", 1, 11).await?;
    assert_eq!(
        point["answer"]["targets"].as_array().unwrap().len(),
        7,
        "{point}"
    );
    let all = point["answer"]["targets"].as_array().unwrap();
    assert_eq!(all[..5], preview["targets"].as_array().unwrap()[..]);
    nav.api.shutdown().await;
    Ok(())
}

#[test]
fn built_index_requires_the_original_sources_and_manifests() {
    let f = Fixture::new(&[
        ("a.rs", "use a::pick;\npick();"),
        ("Cargo.toml", "[package]"),
        ("Cargo.lock", "before"),
        (".gitignore", "generated.rs\n"),
        ("generated.rs", "pub use crate::a::pick;"),
    ]);
    let root = f.dir.path().join("source");
    let scope = root.to_str().unwrap();
    let capture =
        || Inputs::capture(&root, f.snapshot.clone(), Default::default(), "rust").unwrap();
    let file = f
        .write_index(
            &[
                doc("a.rs", vec![record("local 1", true, &[1, 0, 4])]),
                doc("generated.rs", vec![]),
            ],
            None,
            &[],
        )
        .unwrap();
    let attach = |snapshot: &Snapshot, inputs: &Inputs| {
        change(
            f.dir.path(),
            scope,
            &f.reader,
            snapshot,
            Some(&file),
            Some(inputs),
            None,
            &Default::default(),
        )
    };
    for (name, body) in [
        ("a.rs", "use b::pick;\npick();"),
        ("a.rs", ""),
        ("Cargo.toml", "[workspace]"),
        ("Cargo.lock", "after"),
        ("generated.rs", "pub use crate::b::pick;"),
    ] {
        let path_on_disk = root.join(name);
        let before = fs::read(&path_on_disk).unwrap();
        let inputs = capture();
        fs::write(&path_on_disk, body).unwrap();
        let after = f.reader.snapshot("WORKTREE").unwrap();
        let error = attach(&after, &inputs).unwrap_err().to_string();
        assert!(error.contains("Build again"), "{name}: {error}");
        assert!(!path(f.dir.path(), scope, &after).exists());
        fs::write(&path_on_disk, before).unwrap();
    }
    attach(&f.snapshot, &capture()).unwrap();
    let open = || Database::open(f.dir.path(), scope, &f.snapshot, None).unwrap();
    let cached = open();
    assert!(cached.reusable(scope, &f.snapshot));
    fs::remove_file(root.join("generated.rs")).unwrap();
    assert!(!cached.current(scope));
    assert!(!open().reusable(scope, &f.snapshot));
}

#[test]
fn a_new_ignored_lock_is_allowed_but_then_part_of_the_index() {
    let f = Fixture::new(&[
        ("a.rs", "pick();"),
        ("Cargo.toml", "[package]"),
        (".gitignore", "Cargo.lock\n"),
    ]);
    let root = f.dir.path().join("source");
    let scope = root.to_str().unwrap();
    let inputs = Inputs::capture(&root, f.snapshot.clone(), Default::default(), "rust").unwrap();
    let file = f
        .write_index(
            &[doc("a.rs", vec![record("local 1", true, &[0, 0, 4])])],
            None,
            &[],
        )
        .unwrap();
    fs::write(root.join("Cargo.lock"), "generated").unwrap();
    let after = f.reader.snapshot("WORKTREE").unwrap();
    change(
        f.dir.path(),
        scope,
        &f.reader,
        &after,
        Some(&file),
        Some(&inputs),
        None,
        &Default::default(),
    )
    .unwrap();
    let db = Database::open(f.dir.path(), scope, &after, None).unwrap();
    assert!(db.reusable(scope, &f.snapshot));
    fs::write(root.join("Cargo.lock"), "updated").unwrap();
    assert!(!db.reusable(scope, &f.snapshot));
}

fn git_at(root: &Path) -> impl Fn(&[&str]) {
    move |args: &[&str]| {
        assert!(
            std::process::Command::new("git")
                .args([
                    "-c",
                    "user.name=Test",
                    "-c",
                    "user.email=test@example.invalid"
                ])
                .args(args)
                .current_dir(root)
                .status()
                .unwrap()
                .success()
        );
    }
}

#[test]
fn changing_the_checkout_rejects_even_an_identical_tree() {
    let f = Fixture::new(&[("a.rs", "fn a() {}")]);
    let root = f.dir.path().join("source");
    let git = git_at(&root);
    git(&["init", "-q", "-b", "main"]);
    git(&["add", "a.rs"]);
    git(&["commit", "-qm", "start"]);
    let before = f.reader.snapshot("WORKTREE").unwrap();
    let inputs = Inputs::capture(&root, before.clone(), Default::default(), "rust").unwrap();
    git(&["switch", "-qc", "second"]);
    git(&["commit", "-q", "--allow-empty", "-m", "another checkout"]);
    let after = f.reader.snapshot("WORKTREE").unwrap();
    assert_eq!(before.tree(), after.tree());
    assert_ne!(before.checkout(), after.checkout());
    assert!(
        inputs
            .check_saved(&after)
            .unwrap_err()
            .to_string()
            .contains("Build again")
    );
}

#[test]
fn checkout_restored_during_indexing() {
    restored_during_indexing(false);
}

#[test]
fn ignored_reexport_restored_during_indexing_matches_by_content() {
    restored_during_indexing(true);
}

fn restored_during_indexing(ignored: bool) {
    let left = "pub use crate::left::pick;";
    let right = "pub use crate::right::pick;";
    let f = Fixture::new(&[
        (".gitignore", if ignored { "exports.rs\n" } else { "" }),
        ("exports.rs", left),
        (
            "main.rs",
            "mod left; mod right; mod exports;\nfn main() { exports::pick(); }",
        ),
        ("left.rs", "pub fn pick() {}"),
        ("right.rs", "pub fn pick() {}"),
    ]);
    let root = f.dir.path().join("source");
    let git = git_at(&root);
    let source = root.join("exports.rs");
    git(&["init", "-q", "-b", "main"]);
    git(&["add", "."]);
    git(&["commit", "-qm", "left"]);
    if !ignored {
        git(&["checkout", "-qb", "other"]);
        fs::write(&source, right).unwrap();
        git(&["commit", "-qam", "right"]);
        git(&["checkout", "-q", "main"]);
    }
    let before = f.reader.snapshot("WORKTREE").unwrap();
    assert_eq!(before.files().contains_key("exports.rs"), !ignored);
    let inputs = Inputs::capture(&root, before.clone(), Default::default(), "rust").unwrap();
    if ignored {
        fs::write(&source, right).unwrap();
    } else {
        git(&["checkout", "-q", "other"]);
    }
    assert_eq!(fs::read_to_string(&source).unwrap(), right);
    let file = f
        .write_index(
            &[
                doc(
                    "main.rs",
                    vec![record("right/pick().", false, &[1, 21, 25])],
                ),
                doc("right.rs", vec![record("right/pick().", true, &[0, 7, 11])]),
                doc("exports.rs", vec![]),
            ],
            None,
            &[],
        )
        .unwrap();
    if ignored {
        fs::write(&source, left).unwrap();
    } else {
        git(&["checkout", "-q", "main"]);
    }
    let after = f.reader.snapshot("WORKTREE").unwrap();
    assert_eq!(before.tree(), after.tree());
    assert_eq!(before.checkout(), after.checkout());
    let scope = root.to_str().unwrap();
    let result = change(
        f.dir.path(),
        scope,
        &f.reader,
        &after,
        Some(&file),
        Some(&inputs),
        None,
        &Default::default(),
    );
    let open = || Database::open(f.dir.path(), scope, &after, None);
    if ignored {
        // A generator can rewrite the same bytes. Only the final content
        // can be checked here, even when the indexer saw another version.
        result.unwrap();
        let db = open().unwrap();
        assert!(db.reusable(scope, &f.snapshot));
        fs::write(source, right).unwrap();
        assert!(!db.reusable(scope, &f.snapshot));
    } else {
        assert!(result.unwrap_err().to_string().contains("Build again"));
        assert!(open().is_none());
    }
}

#[test]
fn changed_ignored_inputs_invalidate_script_and_go_exports() {
    for (language, input) in [
        ("typescript", "node_modules/pkg/a.d.ts"),
        ("python", ".venv/stubs.pyi"),
        ("go", "generated/file.go"),
    ] {
        let f = Fixture::new(&[
            ("a.rs", "pick();"),
            (".gitignore", "node_modules\n.venv\ngenerated\n"),
        ]);
        let root = f.dir.path().join("source");
        let path = root.join(input);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, "before").unwrap();
        let before =
            Inputs::capture(&root, f.snapshot.clone(), Default::default(), language).unwrap();
        fs::write(path, "after").unwrap();
        let file = f
            .write_index(
                &[doc("a.rs", vec![record("local 1", true, &[0, 0, 4])])],
                None,
                &[],
            )
            .unwrap();
        let error = change(
            f.dir.path(),
            root.to_str().unwrap(),
            &f.reader,
            &f.snapshot,
            Some(&file),
            Some(&before),
            None,
            &Default::default(),
        )
        .unwrap_err();
        assert!(error.to_string().contains("Build again"), "{error}");
    }
}

#[tokio::test]
async fn resolution_changes_during_and_after_typescript_indexing() -> Result<()> {
    let f = Fixture::new(&[
        (".gitignore", "node_modules\n"),
        ("main.ts", "import { choose } from 'lib';\nchoose();\n"),
        ("left.ts", "export function choose() {}\n"),
        ("right.ts", "export function choose() {}\n"),
        (
            "tsconfig.json",
            r#"{"extends":"./node_modules/config/base.json","references":[{"path":"../shared"}]}"#,
        ),
    ]);
    let dir = f.dir.path().canonicalize()?;
    let root = dir.join("source");
    let scope = root.to_str().unwrap();
    let base = root.join("node_modules/config/base.json");
    let external = dir.join("base.json");
    let reference = dir.join("shared/tsconfig.json");
    fs::create_dir_all(base.parent().unwrap())?;
    fs::create_dir_all(reference.parent().unwrap())?;
    let mapping = |side: &str| {
        json!({"compilerOptions":{"paths":{"lib":[format!("../../{side}.ts")]}}}).to_string()
    };
    fs::write(&base, mapping("left"))?;
    fs::write(&reference, r#"{"extends":"../base.json"}"#)?;
    fs::write(&external, "{}")?;
    let script = dir.join("script.cjs");
    fs::write(&script, "")?;
    let report = dir.join("inputs");
    // Use the same TypeScript API from make client, without downloading an indexer.
    let server = Path::new(env!("CARGO_MANIFEST_DIR"));
    let capture = || -> Result<Inputs> {
        let mut inputs =
            Inputs::capture(&root, f.snapshot.clone(), Default::default(), "typescript")?;
        inputs.built.resolution.capture(&root, "typescript", &[])?;
        let result = std::process::Command::new("node")
            .current_dir(&root)
            .env("NODE_PATH", server.join("../../client/node_modules"))
            .env("RVW_CONFIGS", &report)
            .arg("--require")
            .arg(server.join("src/indexing/configs.cjs"))
            .arg(&script)
            .output()?;
        ensure!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        inputs.built.resolution.files = serde_json::from_slice(&fs::read(&report)?)?;
        Ok(inputs)
    };
    fs::create_dir(&report)?;
    let blocked = capture().err().unwrap().to_string();
    assert!(
        blocked.contains("TypeScript configuration") && blocked.contains(report.to_str().unwrap()),
        "{blocked}"
    );
    fs::remove_dir(&report)?;
    fs::remove_file(&base)?;
    let missing = capture().err().unwrap().to_string();
    assert!(
        missing.contains("tsconfig.json") && missing.contains("base.json"),
        "{missing}"
    );
    assert!(
        missing.contains("TS5083") || missing.contains("TS6053"),
        "{missing}"
    );
    fs::write(&base, mapping("left"))?;
    let id = "scip-typescript npm . . `left.ts`/choose().";
    let docs = [
        doc("main.ts", vec![record(id, false, &[1, 0, 6])]),
        doc("left.ts", vec![record(id, true, &[0, 16, 22])]),
    ];
    let file = f.write_index(&docs, Some("scip-typescript"), &[])?;
    let api = crate::Api::open(&dir, 0, "a".repeat(64)).await?;
    let before = capture()?;
    fs::write(&external, r#"{"compilerOptions":{"strict":true}}"#)?;
    let err = api
        .attach_built(scope.into(), file.clone(), before)
        .await
        .unwrap_err()
        .to_string();
    assert!(
        err.contains("changed while") && err.contains("base.json"),
        "{err}"
    );
    api.attach_built(scope.into(), file, capture()?).await?;
    let db = Database::open(&dir, scope, &f.snapshot, None).unwrap();
    assert!(db.reusable(scope, &f.snapshot));
    fs::write(&external, "{}")?;
    assert!(!db.reusable(scope, &f.snapshot));
    fs::write(&external, r#"{"compilerOptions":{"strict":true}}"#)?;
    let mut legacy = Database::open(&dir, scope, &f.snapshot, None).unwrap();
    legacy
        .built
        .as_mut()
        .unwrap()
        .resolution
        .environment
        .clear();
    assert!(!legacy.current(scope));
    let shot = api.explore(json!({"repo":root})).await?;
    let nav = Navigation {
        api,
        exploration: shot["exploration_id"].clone(),
        path: "main.ts".into(),
    };
    nav.refreshed("head").await?;
    let first = nav.point("head", "definition", 2, 2).await?;
    assert_eq!(first["answer"]["target"]["path"], "left.ts", "{first}");
    assert_eq!(first["answer"]["badge"], "scip");
    let event = |n| {
        nav.api
            .viewer_events(1, json!({"view":"test","version":0,"after":0,"indexes":n}))
    };
    let version = event(0).await?["indexes"].as_u64().unwrap();
    fs::write(&base, mapping("right"))?;
    let stale = nav.point("head", "definition", 2, 2).await?;
    assert!(stale["attachment"].is_null(), "{stale}");
    assert_eq!(
        stale["answer"]["targets"].as_array().map(Vec::len),
        Some(2),
        "{stale}"
    );
    let changed = event(version).await?;
    assert_eq!(changed["index_repo"], scope);
    assert_eq!(changed["indexes"], version + 1);
    assert!(nav.refreshed("head").await?["attachment"].is_null());
    assert_eq!(event(version + 1).await?["indexes"], version + 1);
    assert!(db.changed(scope).unwrap().contains("base.json"));
    let opened = nav.api.explore(json!({"path":root})).await?;
    assert_eq!(opened["navigation"][0]["attached"], false, "{opened}");
    assert!(
        opened["navigation"][0]["reason"]
            .as_str()
            .unwrap()
            .contains("base.json")
    );
    nav.api.shutdown().await;
    Ok(())
}

#[tokio::test]
async fn reusing_a_go_tree_selects_its_settings_across_restart() -> Result<()> {
    use crate::operations::Action;
    let main = "package main\nfunc main() { choose() }\n";
    let f = Fixture::new(&[
        ("go.mod", "module example.org/demo\n"),
        ("main.go", main),
        (
            "left.go",
            "//go:build !other\n\npackage main\nfunc choose() {}\n",
        ),
        (
            "right.go",
            "//go:build other\n\npackage main\nfunc choose() {}\n",
        ),
    ]);
    let data = f.dir.path().canonicalize()?;
    let root = data.join("source");
    let scope = root.to_str().unwrap();
    let flags = "-tags=other";
    let api = crate::Api::open(&data, 0, "a".repeat(64)).await?;
    let build = async |tag: &str, target: &str| -> Result<_> {
        let saved = f.reader.snapshot("WORKTREE")?;
        let mut inputs = Inputs::capture(&root, saved.clone(), Default::default(), "go")?;
        let resolution = &mut inputs.built.resolution;
        resolution.capture(&root, "go", &[("GOFLAGS".into(), tag.into())])?;
        resolution.settings = json!({"GOFLAGS":tag});
        let symbol = "scip-go gomod example.org/demo v1 choose().";
        let docs = [
            doc("main.go", vec![record(symbol, false, &[1, 14, 20])]),
            doc(target, vec![record(symbol, true, &[3, 5, 11])]),
        ];
        api.attach_built(
            scope.into(),
            f.write_index(&docs, Some("scip-go"), &[])?,
            inputs,
        )
        .await?;
        Ok(saved)
    };
    let a = build(flags, "right.go").await?;
    fs::write(root.join("main.go"), format!("{main}// tree B\n"))?;
    let b = build("", "left.go").await?;
    assert_ne!(a.tree(), b.tree());
    let later = std::time::SystemTime::now() + std::time::Duration::from_secs(60);
    fs::File::open(path(&data, scope, &a))?.set_modified(later)?;
    let active = api
        .indexing(Action::ListIndexers, String::new(), json!({}))
        .await?;
    assert_eq!(active["builds"][0]["attached"]["tree"], b.tree());
    fs::write(root.join("main.go"), main)?;
    let selected = api
        .indexing(
            Action::BuildIndex,
            scope.into(),
            json!({"environment":{"GOFLAGS":flags}}),
        )
        .await?;
    assert_eq!(selected["build"]["state"], "attached", "{selected}");
    assert_eq!(selected["build"]["attached"]["tree"], a.tree());
    let check = async |api: &crate::Api| -> Result<()> {
        let status = api
            .indexing(Action::ListIndexers, scope.into(), json!({}))
            .await?;
        assert_eq!(status["builds"].as_array().unwrap().len(), 1);
        let latest = &status["builds"][0];
        assert_eq!(latest["attached"]["tree"], a.tree(), "{latest}");
        assert_eq!(latest["settings"]["GOFLAGS"], flags);
        let shot = api.explore(json!({"path":root})).await?;
        assert_eq!(shot["navigation"][0]["settings"], latest["settings"]);
        let nav = Navigation {
            api: api.clone(),
            exploration: shot["exploration_id"].clone(),
            path: "main.go".into(),
        };
        nav.refreshed("head").await?;
        let jump = nav.point("head", "definition", 2, 15).await?;
        assert_eq!(jump["answer"]["badge"], "scip", "{jump}");
        assert_eq!(jump["answer"]["target"]["path"], "right.go");
        Ok(())
    };
    check(&api).await?;
    let no_build = async |api: &crate::Api| -> Result<()> {
        for filter in [scope, ""] {
            let status = api
                .indexing(Action::ListIndexers, filter.into(), json!({}))
                .await?;
            assert_eq!(status["builds"], json!([]), "{}", status["builds"]);
        }
        Ok(())
    };
    api.shutdown().await;
    // Older built indexes have their repo in inputs only.
    for tree in [&a, &b] {
        Connection::open(path(&data, scope, tree))?.execute_batch("DROP TABLE publication")?;
    }
    // A copy or restore can make B look newer than the selected file.
    fs::File::open(path(&data, scope, &b))?
        .set_modified(later + std::time::Duration::from_secs(60))?;
    let restarted = crate::Api::open(&data, 0, "b".repeat(64)).await?;
    let global = restarted
        .indexing(Action::ListIndexers, String::new(), json!({}))
        .await?;
    assert_eq!(global["builds"][0]["settings"]["GOFLAGS"], flags);
    check(&restarted).await?;
    // A replacement interrupted at the final publication step leaves A in force.
    let transfer = Arc::new(crate::indexing::Transfer::default());
    let mut replacement = Inputs::capture(&root, a.clone(), transfer.clone(), "go")?;
    replacement.built.resolution.capture(&root, "go", &[])?;
    replacement.built.resolution.settings = json!({"GOFLAGS":""});
    assert!(transfer.cancel());
    let error = restarted
        .attach_built(scope.into(), data.join("prebuilt.scip"), replacement)
        .await
        .unwrap_err();
    assert!(error.to_string().contains("cancelled"), "{error}");
    check(&restarted).await?;
    let detached = restarted
        .change_index(scope.into(), "WORKTREE".into(), None, None)
        .await?;
    assert_eq!(detached["removed"], true);
    no_build(&restarted).await?;
    let shot = restarted.explore(json!({"path":root})).await?;
    assert_eq!(shot["navigation"][0]["attached"], false);
    assert!(path(&data, scope, &b).exists());
    // Reuse B, then replace it with a manual import in the same daemon.
    fs::write(root.join("main.go"), format!("{main}// tree B\n"))?;
    let reused = restarted
        .indexing(
            Action::BuildIndex,
            scope.into(),
            json!({"environment":{"GOFLAGS":""}}),
        )
        .await?;
    assert_eq!(reused["build"]["attached"]["tree"], b.tree());
    restarted
        .change_index(
            scope.into(),
            "WORKTREE".into(),
            Some(data.join("prebuilt.scip")),
            None,
        )
        .await?;
    let manual = restarted
        .indexing(Action::ListIndexers, String::new(), json!({}))
        .await?;
    assert_eq!(manual["builds"].as_array().unwrap().len(), 1);
    assert_eq!(manual["builds"][0]["attached"]["tree"], b.tree());
    assert!(manual["builds"][0]["settings"].is_null());
    restarted.shutdown().await;
    Ok(())
}

#[test]
fn unreadable_index_inputs_name_the_path() -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let f = Fixture::new(&[("tsconfig.json", "{}"), (".gitignore", "node_modules/\n")]);
    let root = f.dir.path().join("source");
    for args in [["init", "-q"], ["add", "."]] {
        assert!(
            std::process::Command::new("git")
                .current_dir(&root)
                .args(args)
                .status()?
                .success()
        );
    }
    let modules = root.join("node_modules");
    fs::create_dir(&modules)?;
    let marker = modules.join(".package-lock.json");
    fs::write(&marker, "{}")?;
    let config = root.join("tsconfig.json");
    for path in [&marker, &modules, &config] {
        let permissions = path.metadata()?.permissions();
        fs::set_permissions(path, fs::Permissions::from_mode(0o000))?;
        let denied = fs::File::open(path).is_err();
        let result = f
            .reader
            .snapshot("WORKTREE")
            .and_then(|saved| Inputs::capture(&root, saved, Default::default(), "typescript"));
        fs::set_permissions(path, permissions)?;
        if denied {
            let error = format!("{:#}", result.err().expect("unreadable input"));
            assert!(
                error.contains(path.file_name().unwrap().to_str().unwrap()),
                "{error}"
            );
        }
    }
    Ok(())
}

#[tokio::test]
async fn mixed_indexes_share_global_uses_and_yield_overlaps_to_the_parser() -> Result<()> {
    let f = Fixture::new(&[
        ("main.ts", "export function find() {}\nfind()\n"),
        ("other.ts", "find()\n"),
        ("extra.ts", "find()\n"),
        ("shared.ts", "find()\n"),
        ("lib.py", "def find(): pass\nfind()\n"),
        ("client.py", &"find()\n".repeat(67)),
    ]);
    let key = "test npm example 1.0 find().";
    let shared = || doc("shared.ts", vec![record(key, false, &[0, 0, 4])]);
    let docs = [
        doc(
            "main.ts",
            vec![
                record(key, true, &[0, 16, 20]),
                record(key, false, &[1, 0, 4]),
            ],
        ),
        shared(),
    ];
    let mut nav = Navigation::attach(&f, &docs, None, &[]).await?;
    let root = f.dir.path().canonicalize()?.join("source");
    let repo = root.to_str().unwrap();
    let before = nav.refreshed("head").await?;
    let other = [
        doc(
            "lib.py",
            vec![
                record("local 0", true, &[0, 4, 8]),
                record("local 0", false, &[1, 0, 4]),
            ],
        ),
        doc(
            "client.py",
            (0..67).map(|i| record(key, false, &[i, 0, 4])).collect(),
        ),
        doc(
            "other.ts",
            vec![record("test npm other 1.0 find().", true, &[0, 0, 4])],
        ),
        shared(),
    ];
    let file = f.write_index(&other, Some("scip-python"), &[])?;
    nav.api
        .change_index(repo.into(), "WORKTREE".into(), Some(file), None)
        .await?;
    let page = nav.refreshed("head").await?;
    assert_ne!(page["attachment"], before["attachment"]);
    assert_eq!(page["scip"], true);
    let exact = nav.point("head", "references", 2, 1).await?;
    assert_eq!(exact["answer"]["badge"], "scip_uses", "{exact}");
    let rows = exact["answer"]["targets"].as_array().unwrap();
    assert_eq!(rows.len(), 64);
    assert_eq!(rows[2]["path"], "client.py");
    let more = async |offset: usize| {
        nav.read(
            "navigation",
            json!({"side":"head","action":"references","line":2,"column":1,"offset":offset}),
        )
        .await
    };
    let tail = more(64).await?;
    assert_eq!(
        tail["answer"]["targets"].as_array().unwrap().len(),
        5,
        "{tail}"
    );
    assert_eq!(tail["answer"]["truncated"], true);
    let rest = more(69).await?;
    assert_eq!(rest["answer"]["badge"], "syntactic", "{rest}");
    assert_eq!(
        rest["answer"]["targets"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v["path"].as_str().unwrap())
            .collect::<Vec<_>>(),
        ["extra.ts", "shared.ts"]
    );
    nav.path = "lib.py".into();
    let def = nav.point("head", "definition", 2, 1).await?;
    assert_eq!(def["answer"]["badge"], "scip", "{def}");
    assert_eq!(def["answer"]["target"]["line"], 1);
    nav.path = "shared.ts".into();
    assert_eq!(nav.refreshed("head").await?["scip"], false);
    assert_ne!(
        nav.point("head", "definition", 1, 1).await?["answer"]["badge"],
        "scip"
    );
    nav.api
        .change_index(repo.into(), "WORKTREE".into(), None, Some("python"))
        .await?;
    assert_eq!(nav.refreshed("head").await?["scip"], true);
    assert_eq!(
        nav.point("head", "definition", 1, 1).await?["answer"]["target"]["path"],
        "main.ts"
    );
    nav.api.shutdown().await;
    Ok(())
}

#[tokio::test]
async fn stale_python_leaves_the_legacy_typescript_file_live() -> Result<()> {
    use crate::operations::Action;
    let f = Fixture::new(&[
        ("a.ts", "let x = 1;\nx\n"),
        ("b.py", "x = 1\nx\n"),
        ("pyproject.toml", ""),
        ("package.json", "{}"),
    ]);
    let symbols = |name: &str, start| {
        doc(
            name,
            vec![
                record("local 0", true, &[0, start, start + 1]),
                record("local 0", false, &[1, 0, 1]),
            ],
        )
    };
    let dir = f.dir.path().canonicalize()?;
    let root = dir.join("source");
    let scope = root.to_str().unwrap();
    let mut nav = Navigation::attach(&f, &[symbols("a.ts", 4)], None, &[]).await?;
    // The publication in #646 knew only the producer.
    Connection::open(path(&dir, scope, &f.snapshot))?.execute_batch(
        "DROP TABLE globals; UPDATE publication SET report=json_remove(report,'$.language')",
    )?;
    let env = dir.join("venv");
    let packages = env.join("lib/python3.12/site-packages");
    fs::create_dir_all(&packages)?;
    let pth = packages.join("library.pth");
    fs::write(&pth, "original")?;
    let mut inputs = Inputs::capture(&root, f.snapshot.clone(), Default::default(), "python")?;
    inputs.built.resolution.capture(
        &root,
        "python",
        &[("VIRTUAL_ENV".into(), env.display().to_string())],
    )?;
    let file = f.write_index(&[symbols("b.py", 0)], Some("scip-python"), &[])?;
    nav.api.attach_built(scope.into(), file, inputs).await?;
    assert_eq!(nav.refreshed("head").await?["scip"], true);
    let open = nav.api.explore(json!({"path":root})).await?;
    for entry in open["navigation"].as_array().unwrap() {
        assert_eq!(entry["tree"], f.snapshot.tree());
        assert_eq!(entry["attached"], true);
    }
    assert_eq!(open["navigation"][1]["settings"]["VIRTUAL_ENV"], json!(env));
    nav.path = "b.py".into();
    assert_eq!(nav.refreshed("head").await?["scip"], true);
    fs::write(&pth, "changed")?;
    assert_eq!(nav.refreshed("head").await?["scip"], false);
    nav.path = "a.ts".into();
    assert_eq!(
        nav.point("head", "definition", 2, 1).await?["answer"]["badge"],
        "scip"
    );
    let list = nav
        .api
        .indexing(Action::ListIndexers, scope.into(), json!({}))
        .await?;
    assert_eq!(list["builds"][0]["language"], "typescript");
    assert_eq!(list["builds"][1]["state"], "stale");
    assert_eq!(list["builds"][1]["attached"]["tree"], f.snapshot.tree());
    assert_eq!(list["parser"], json!([{"repo":scope,"language":"python"}]));
    fs::write(&pth, "original")?;
    nav.path = "b.py".into();
    assert_eq!(nav.refreshed("head").await?["scip"], true);
    nav.api
        .change_index(scope.into(), "WORKTREE".into(), None, None)
        .await?;
    assert!(nav.refreshed("head").await?["attachment"].is_null());
    nav.api.shutdown().await;
    Ok(())
}

#[test]
fn only_qualified_symbols_share_definitions_and_uses_between_indexes() -> Result<()> {
    let f = Fixture::new(&[
        ("lib.ts", "export function find() {}\n"),
        ("main.ts", "find()\n"),
        ("a.py", "def skip(): pass\ndef find(): pass\nfind()\n"),
    ]);
    for (key, shared) in [
        ("find", false),
        ("scip . . . find().", false),
        ("scip . library 1 find().", false),
        ("scip npm . 1 find().", false),
        ("scip npm  1 find().", false),
        ("scip npm library 1 find", false),
        ("scip npm library 1 find().", true),
    ] {
        f.export(
            &[
                doc("lib.ts", vec![record(key, true, &[0, 16, 20])]),
                doc("main.ts", vec![record(key, false, &[0, 0, 4])]),
            ],
            Some("scip-typescript"),
        )?;
        f.export(
            &[doc(
                "a.py",
                vec![
                    // Force find to have a different numeric ID in each export.
                    record("scip pip other 1 skip().", true, &[0, 4, 8]),
                    record(key, true, &[1, 4, 8]),
                    record(key, false, &[2, 0, 4]),
                ],
            )],
            Some("scip-python"),
        )?;
        let indexes = Database::all(f.dir.path(), "project", &f.snapshot, None);
        let indexes: Vec<_> = indexes.iter().collect();
        for (path, line, definition) in [("main.ts", 1, "lib.ts"), ("a.py", 3, "a.py")] {
            let file = File::at(&indexes, path, Some(line)).unwrap();
            match file.lookup(line, 1, false, 0).unwrap().1 {
                Answer::Jump { target, .. } if !shared => assert_eq!(target.path, definition),
                Answer::Matches { targets, .. } if shared => {
                    let mut paths = targets.iter().map(|d| d.path).collect::<Vec<_>>();
                    paths.sort_unstable();
                    assert_eq!(paths, ["a.py", "lib.ts"]);
                }
                answer => panic!("wrong definition for {key} in {path}: {answer:?}"),
            }
            let (
                _,
                Answer::Matches {
                    targets,
                    badge: Badge::ScipUses,
                    ..
                },
            ) = file.lookup(line, 1, true, 0).unwrap()
            else {
                panic!("missing uses for {key} in {path}");
            };
            let mut paths = targets.iter().map(|t| t.path).collect::<Vec<_>>();
            paths.sort_unstable();
            let expected = if shared {
                vec!["a.py", "a.py", "lib.ts", "main.ts"]
            } else {
                vec![definition, path]
            };
            assert_eq!(paths, expected, "{key} from {path}");
        }
    }
    Ok(())
}

#[test]
fn qualification_requires_the_whole_global_symbol() {
    for key in [
        ". npm lib 1 find().",
        " npm lib 1 find().",
        "localtest npm lib 1 find().",
        "scip npm lib 1 ",
        "scip npm lib 1 find(invalid id).",
        "scip npm lib 1 [find.",
        "scip npm lib 1 (find().",
        "scip npm lib 1 find().unfinished",
        "scip npm lib 1 findé.",
        "scip npm lib 1 ``.",
        "scip npm lib 1 `find`.",
    ] {
        assert!(!display::name(key).is_some_and(|n| n.qualified), "{key}");
    }
    for key in [
        "scip npm my  package . `lib.ts`/find(+1).",
        "scip npm lib 1 Type#[T]find().(x)",
    ] {
        assert!(display::name(key).unwrap().qualified, "{key}");
    }
}

#[test]
fn suffixed_prebuilt_is_discovered_beside_a_known_producer() -> Result<()> {
    let f = Fixture::new(&[("t.ts", "x\n"), ("p.lua", "y\ny\n")]);
    f.export(
        &[doc("t.ts", vec![record("local 1", true, &[0, 0, 1])])],
        Some("scip-typescript"),
    )?;
    f.attach(&[doc(
        "p.lua",
        vec![
            record("local 1", true, &[0, 0, 1]),
            record("local 1", false, &[1, 0, 1]),
        ],
    )])?;
    let indexes = Database::all(f.dir.path(), "project", &f.snapshot, None);
    let dbs: Vec<_> = indexes.iter().collect();
    assert_eq!(dbs.len(), 2);
    let file = File::at(&dbs, "p.lua", Some(2)).unwrap();
    let (_, Answer::Jump { target, .. }) = file.lookup(2, 1, false, 0).unwrap() else {
        panic!("missing prebuilt definition")
    };
    assert_eq!(target.path, "p.lua");
    Ok(())
}

fn limits() -> [Limit; 4] {
    LIMITS.map(|(key, value, ceiling, _)| Limit {
        key,
        value,
        ceiling,
    })
}

#[test]
fn import_limits_defaults_ceilings_and_remedies() {
    let dir = tempfile::tempdir().unwrap();
    for (limit, (key, default, ceiling)) in limits().into_iter().zip([
        ("index.max_bytes", 256 << 20, 384 << 20),
        ("index.max_documents", 100_000, 125_000),
        ("index.max_symbols", 500_000, 750_000),
        ("index.max_occurrences", 3_000_000, 4_000_000),
    ]) {
        assert_eq!(
            (limit.key, limit.value, limit.ceiling),
            (key, default, ceiling)
        );
        assert_eq!(crate::settings::Snapshot::default().number(key), default);
        for n in [
            default - 1,
            default,
            default + 1,
            ceiling - 1,
            ceiling,
            ceiling + 1,
        ] {
            fs::write(dir.path().join("config.toml"), format!("{key} = {n}\n")).unwrap();
            let setting = crate::settings::Snapshot::read(dir.path());
            assert_eq!(setting.is_ok(), n <= ceiling, "{key}={n}");
            if let Ok(s) = setting {
                assert_eq!(s.number(key), n);
            }
            for value in [default, ceiling] {
                let result = Limit { value, ..limit }.check(n as u64);
                assert_eq!(result.is_ok(), n <= value);
                if let Err(e) = result {
                    let msg = e.to_string();
                    for part in [
                        key,
                        &n.to_string(),
                        &value.to_string(),
                        &ceiling.to_string(),
                        "narrower scope",
                    ] {
                        assert!(msg.contains(part), "{msg}");
                    }
                    assert_eq!(msg.contains("Raise"), n <= ceiling);
                }
            }
        }
    }
}

#[test]
fn import_limits_check_both_file_size_and_actual_read() {
    let limit = Limit {
        value: 4,
        ..limits()[0]
    };
    for n in [3, 4, 5] {
        let bytes = vec![0; n];
        assert_eq!(
            import::read_index(bytes.as_slice(), 1, limit).is_ok(),
            n <= 4
        );
        assert_eq!(import::read_index(&[][..], n as u64, limit).is_ok(), n <= 4);
    }
    let mut growing = &[0; 100][..];
    assert!(import::read_index(&mut growing, 1, limit).is_err());
    assert_eq!(growing.len(), 95);
}

#[test]
fn import_limits_count_across_documents_and_external_records_before_filtering() -> Result<()> {
    let f = Fixture::new(&[("a", "x y"), ("b", "z")]);
    let a = doc("a", vec![record("local 0", true, &[0, 0, 1])]);
    let b = doc("b", vec![record("local 0", true, &[0, 0, 1])]);
    let unused = doc("absent", vec![Bytes::new()]);
    let mut symbol = unused.clone();
    symbol.symbols.push(wire::Symbol::default());
    let file = f.write_index(&[a.clone(), b.clone()], None, &[])?;
    let size = fs::metadata(&file)?.len();
    let run = |key: &str, n: u64| {
        fs::write(f.dir.path().join("config.toml"), format!("{key} = {n}\n"))?;
        let settings = crate::settings::Snapshot::read(f.dir.path())?;
        change(
            f.dir.path(),
            "project",
            &f.reader,
            &f.snapshot,
            Some(&file),
            None,
            None,
            &settings,
        )
    };
    for (key, n) in [
        ("index.max_documents", 2),
        ("index.max_occurrences", 2),
        ("index.max_symbols", 2),
        ("index.max_bytes", size),
    ] {
        for value in [n + 1, n] {
            assert_eq!(run(key, value)?["documents"], 2);
        }
        let id = f.open().id;
        let e = run(key, n - 1).unwrap_err();
        assert!(format!("{e:#}").contains(key), "{e:#}");
        assert_eq!(id, f.open().id);
    }
    // Reference-only identities are interned separately. Repeated local names in
    // distinct documents above cannot share one identity.
    for (docs, external, key) in [
        (
            vec![a.clone(), unused.clone()],
            vec![],
            "index.max_occurrences",
        ),
        (vec![a.clone(), unused], vec![], "index.max_documents"),
        (
            vec![a.clone(), symbol.clone(), symbol.clone()],
            vec![],
            "index.max_symbols",
        ),
        (
            vec![doc("a", vec![record("external", true, &[0, 0, 1])]), symbol],
            vec!["external"],
            "index.max_symbols",
        ),
    ] {
        f.write_index(&docs, None, &external)?;
        let e = run(key, 1).unwrap_err();
        assert!(format!("{e:#}").contains(key), "{e:#}");
    }
    Ok(())
}

#[test]
fn import_limits_reject_truncation_and_expansion_before_decoding() {
    let error = |bytes: Vec<u8>| {
        wire::read(bytes.into(), limits())
            .err()
            .unwrap()
            .to_string()
    };
    // Protobuf frames declare byte lengths, not item counts.
    assert!(error(vec![0x12, 5, 0x0a, 1, b'a']).contains("Truncated SCIP record"));
    assert!(error(vec![0x12, 3, 0x12, 5, 0]).contains("buffer underflow"));
    let frame = |n| {
        let mut bytes = vec![0x12];
        prost::encode_length_delimiter(n, &mut bytes).unwrap();
        bytes
    };
    assert!(error(frame((16 << 20) + 1)).contains("maximum 16 MiB"));
    assert!(error(frame(16 << 20)).contains("Truncated"));
    // A two-byte empty symbol allocates a full Symbol in a decoded document.
    let count = (32 << 20) / size_of::<wire::Symbol>();
    let mut packed = frame(2 * (count + 1));
    packed.extend([0x1a, 0].repeat(count + 1));
    assert!(error(packed).contains("vectors"));
    let sites = (32 << 20) / size_of::<Bytes>() + 1;
    let mut packed = frame(2 * sites);
    packed.extend([0x12, 0].repeat(sites));
    assert!(error(packed).contains("vectors"));
    let mut paths = vec![];
    let d = doc(&"x".repeat(4096), vec![]);
    for _ in 0..4097 {
        prost::encoding::message::encode(2, &d, &mut paths);
    }
    assert!(error(paths).contains("SCIP paths"));
}

#[test]
fn import_limits_bound_pages_even_for_small_exports_with_large_excerpts() -> Result<()> {
    let mut conn = Connection::open_in_memory()?;
    let page: u64 = conn.query_row("PRAGMA page_size", [], |r| r.get(0))?;
    let reserve = 128 << 20;
    assert!(
        output(&mut conn, reserve, |_| Ok(()))
            .unwrap_err()
            .to_string()
            .contains("free bytes")
    );
    output(&mut conn, u64::MAX, |db| {
        let n: u64 = db.query_row("PRAGMA max_page_count", [], |r| r.get(0))?;
        assert_eq!(n * page, 768 << 20);
        Ok(())
    })?;
    let f = Fixture::new(&[("a", &format!("x{}\n", "a".repeat(255)).repeat(500))]);
    let d = doc(
        "a",
        (0..500)
            .map(|i| record("local 0", true, &[i, 0, 1]))
            .collect(),
    );
    let file = f.write_index(&[d], None, &[])?;
    assert!(fs::metadata(&file)?.len() < 10_000);
    let e = output(&mut conn, reserve + page * 16, |db| {
        import::compile(&file, &f.reader, &f.snapshot, db, limits()).map(|_| ())
    })
    .unwrap_err();
    assert!(e.to_string().contains("16 pages"), "{e:#}");
    Ok(())
}

#[test]
fn import_limits_skip_a_large_saved_source_and_verify_the_rest() -> Result<()> {
    let mut f = Fixture::new(&[("a.go", "x123"), ("b.go", "y12")]);
    f.reader = f.reader.with_budgets(rvw_git::Budgets {
        diff_bytes: 3,
        ..Default::default()
    });
    let docs = ["a.go", "b.go"].map(|p| doc(p, vec![record("local 0", true, &[0, 0, 1])]));
    let file = f.write_index(&docs, Some("scip-go"), &[])?;
    let root = f.dir.path().join("source");
    let scope = root.to_str().unwrap();
    let mut inputs = Inputs::capture(&root, f.snapshot.clone(), Default::default(), "go")?;
    inputs.built.resolution.environment = "test".into();
    let result = change(
        f.dir.path(),
        scope,
        &f.reader,
        &f.snapshot,
        Some(&file),
        Some(&inputs),
        None,
        &Default::default(),
    )?;
    assert_eq!(result["documents"], 1);
    assert_eq!(result["skipped"], 1);
    assert_eq!(
        result["skipped_files"][0],
        "a.go: 4 bytes exceed git.diff_bytes=3. Too large for navigation. Definitions open at the top of this file."
    );
    let db = Database::open(f.dir.path(), scope, &f.snapshot, None).unwrap();
    assert!(!db.covers("a.go"));
    assert!(db.covers("b.go"));
    assert_eq!(db.report(), Some(result));
    Ok(())
}

#[test]
fn skipped_scip_source_keeps_overloads_in_the_definition_list() -> Result<()> {
    let key = "test npm app 1.0 choose().";
    let number = "declare function choose(n: number): number;\n";
    let string = "declare function choose(s: string): string;\n";
    for extra in [0, 161_320] {
        let large = format!("{number}{}", "// generated\n".repeat(extra));
        let f = Fixture::new(&[
            ("main.ts", "choose(1);"),
            ("overloads.d.ts", string),
            ("generated.d.ts", &large),
        ]);
        let report = f.attach(&[
            doc("main.ts", vec![record(key, false, &[0, 0, 6])]),
            doc("overloads.d.ts", vec![record(key, true, &[0, 17, 23])]),
            doc("generated.d.ts", vec![record(key, true, &[0, 17, 23])]),
        ])?;
        assert_eq!(report["skipped"], usize::from(extra > 0));
        let db = f.open();
        let file = db.file("main.ts", None)?;
        for answer in [
            file.lookup(1, 1, false, 0).unwrap().1,
            file.links().next().unwrap().answer,
        ] {
            assert!(
                matches!(answer, Answer::Matches { .. }),
                "wrong jump: {answer:?}"
            );
            let Answer::Matches {
                targets, truncated, ..
            } = answer
            else {
                unreachable!()
            };
            assert!(!truncated);
            assert_eq!(targets.len(), 2);
            assert_eq!(targets[0].path, "generated.d.ts");
            assert_eq!(
                targets[0].signature.unwrap().contains("too large"),
                extra > 0
            );
            assert_eq!(targets[1].path, "overloads.d.ts");
            assert_eq!(targets[1].signature, Some(string.trim()));
        }
    }
    Ok(())
}

#[test]
fn skipped_scip_source_marks_other_indexes_even_past_a_full_page() -> Result<()> {
    let mut f = Fixture::new(&[
        ("a.ts", "x"),
        ("b.ts", &"x\n".repeat(66)),
        ("c.ts", &"x".repeat(133)),
    ]);
    f.reader = f.reader.with_budgets(rvw_git::Budgets {
        diff_bytes: 132,
        ..Default::default()
    });
    let key = "test npm sample 1.0 x.";
    let source = doc(
        "b.ts",
        (0..66).map(|i| record(key, i == 0, &[i, 0, 1])).collect(),
    );
    f.export(&[source], Some("scip-typescript"))?;
    let old = f.open();
    let other = doc("a.ts", vec![record("local 0", true, &[0, 0, 1])]);
    let omitted = doc(
        "c.ts",
        vec![
            record("", false, &[0, 0, 1]),
            record("local 0", true, &[0, 0, 1]),
            record(key, false, &[123, 456, 789]),
        ],
    );
    let report = f.export(&[other, omitted], Some("scip-go"))?;
    assert_eq!(report["occurrences"], 1);
    assert_eq!(report["documents"], 1);
    let dbs = Database::all(f.dir.path(), "project", &f.snapshot, None);
    let other = dbs.iter().find(|d| d.covers("a.ts")).unwrap();
    let both = [&old, other];
    let file = File::at(&both, "b.ts", None).unwrap();
    assert!(matches!(
        file.lookup(1, 1, false, 0).unwrap().1,
        Answer::Jump { .. }
    ));
    for offset in [0, 64] {
        let (_, _, count, incomplete) = file.page(1, 1, true, offset).unwrap();
        assert_eq!(count, if offset == 0 { 65 } else { 66 });
        assert!(incomplete);
    }
    let (_, _, _, incomplete) = File::at(&both, "a.ts", None)
        .unwrap()
        .page(1, 1, true, 0)
        .unwrap();
    assert!(!incomplete);
    assert!(File::at(&both, "c.ts", None).is_none());
    Ok(())
}

#[test]
fn skipped_scip_source_legacy_files_preserve_precise_signatures() -> Result<()> {
    let f = Fixture::new(&[("a.ts", "let a = 0;")]);
    let mut d = doc("a.ts", vec![record("local 0", true, &[0, 4, 5])]);
    d.symbols.push(wire::Symbol {
        symbol: "local 0".into(),
        signature: Some(wire::Signature {
            text: "let a: number".into(),
        }),
        ..Default::default()
    });
    f.attach(&[d])?;
    let p = f.open().path;
    Connection::open(p)?
        .execute_batch("ALTER TABLE files DROP COLUMN skipped; DROP INDEX missing;")?;
    let db = f.open();
    assert!(db.covers("a.ts"));
    let file = db.file("a.ts", None)?;
    let (_, Answer::Jump { target, .. }) = file.lookup(1, 5, false, 0).unwrap() else {
        panic!()
    };
    assert_eq!(target.signature, Some("let a: number"));
    assert!(!file.page(1, 5, true, 0).unwrap().3);
    Ok(())
}

#[test]
fn cross_index_definitions_keep_readable_and_skipped_choices() -> Result<()> {
    let choose = "test npm app 1.0 choose().";
    let calculate = "test npm app 1.0 calculate().";
    let string = "declare function choose(s: string): string;";
    let number = "declare function choose(n: number): number;";
    for skipped in [false, true] {
        let generated = format!(
            "// header\n{number}\ndeclare function calculate(): number;\n{}",
            if skipped {
                "// generated\n".repeat(161_320)
            } else {
                String::new()
            }
        );
        let f = Fixture::new(&[
            ("main.ts", "choose(1);\ncalculate();"),
            ("overloads.d.ts", string),
            ("generated.d.ts", &generated),
            ("side.ts", "side"),
        ]);
        f.export(
            &[
                doc(
                    "main.ts",
                    vec![
                        record(choose, false, &[0, 0, 6]),
                        record(calculate, false, &[1, 0, 9]),
                    ],
                ),
                doc("overloads.d.ts", vec![record(choose, true, &[0, 17, 23])]),
            ],
            Some("scip-typescript"),
        )?;
        f.export(
            &[
                doc("side.ts", vec![record("local 0", true, &[0, 0, 4])]),
                doc(
                    "generated.d.ts",
                    vec![
                        record(choose, true, &[1, 17, 23]),
                        record(calculate, true, &[2, 17, 26]),
                    ],
                ),
            ],
            Some("scip-go"),
        )?;
        let dbs = Database::all(f.dir.path(), "project", &f.snapshot, None);
        let both: Vec<_> = dbs.iter().collect();
        let a = owner(&both, "main.ts").unwrap();
        for line in [None, Some(1)] {
            let file = File::at(&both, "main.ts", line).unwrap();
            let answer = file.links().next().unwrap().answer;
            let Answer::Matches {
                targets,
                badge: Badge::Scip,
                ..
            } = answer
            else {
                panic!("wrong jump: {answer:?}")
            };
            assert_eq!(targets.len(), 2);
            assert_eq!(targets[0].path, "overloads.d.ts");
            assert_eq!(targets[0].signature, Some(string));
            assert_eq!(targets[1].path, "generated.d.ts");
            assert_eq!(targets[1].span.line, if skipped { 1 } else { 2 });
            assert_eq!(targets[1].signature.unwrap().contains("too large"), skipped);
        }
        let file = File::at(&both, "main.ts", Some(2)).unwrap();
        let answer = file.lookup(2, 1, false, 0).unwrap().1;
        let Answer::Jump {
            badge: Badge::Scip,
            target,
        } = answer
        else {
            panic!("missing: {answer:?}")
        };
        assert_eq!(target.path, "generated.d.ts");
        assert_eq!(target.span.line, if skipped { 1 } else { 3 });
        assert_eq!(target.signature.unwrap().contains("too large"), skipped);
        let parser = Index::default();
        let (span, mut lone) = file.lookup(2, 1, false, 0).unwrap();
        file.reconcile("main.ts", span, &mut lone, &parser, false);
        assert!(matches!(lone,Answer::Matches{targets,..} if targets.len()==1));
        let only = [a];
        let file = File::at(&only, "main.ts", None).unwrap();
        assert!(matches!(
            file.lookup(1, 1, false, 0).unwrap().1,
            Answer::Jump { .. }
        ));
        assert!(matches!(
            file.lookup(2, 1, false, 0).unwrap().1,
            Answer::External { .. }
        ));
    }
    Ok(())
}

impl Database {
    fn file(&self, path: &str, line: Option<u32>) -> rusqlite::Result<File<'_>> {
        self.load(path, line, &[])
    }
}

#[test]
fn cross_index_definitions_deduplicate_shared_sites_and_recheck_current_indexes() -> Result<()> {
    let key = "scip-typescript npm fixture 1.0.0 `shared.ts`/shared().";
    let f = Fixture::new(&[
        ("main.ts", "shared();"),
        ("shared.ts", "export function shared() {}"),
        ("other.ts", "export function shared() {}"),
    ]);
    let definition = |path| doc(path, vec![record(key, true, &[0, 16, 22])]);
    let common = definition("shared.ts");
    f.export(
        &[
            doc("main.ts", vec![record(key, false, &[0, 0, 6])]),
            common.clone(),
        ],
        Some("scip-typescript"),
    )?;
    f.export(std::slice::from_ref(&common), Some("scip-python"))?;
    f.export(&[common, definition("other.ts")], Some("scip-go"))?;
    let dbs = Database::all(f.dir.path(), "project", &f.snapshot, None);
    let find = |lang: &str| dbs.iter().find(|db| db.language == lang).unwrap();
    let (a, b, c) = (find("typescript"), find("python"), find("go"));
    for current in [&[a, b][..], &[a, b, c][..], &[c, b, a][..], &[b, a][..]] {
        let f = File::at(current, "main.ts", None).unwrap();
        let (span, mut answer) = f.lookup(1, 1, false, 0).unwrap();
        let parser = Index::default();
        assert!(f.reconcile("main.ts", span, &mut answer, &parser, true));
        if let Answer::Matches { truncated, .. } = &mut answer {
            *truncated = true;
        }
        f.reconcile("main.ts", span, &mut answer, &parser, false);
        assert!(matches!(
            answer,
            Answer::Matches {
                truncated: true,
                ..
            }
        ));
        f.reconcile("main.ts", span, &mut answer, &parser, true);
        assert!(matches!(
            answer,
            Answer::Matches {
                badge: Badge::BestMatches,
                ..
            }
        ));
        let mut answer = f.lookup(1, 1, false, 0).unwrap().1;
        assert!(f.reconcile("main.ts", span, &mut answer, &parser, false));
        match answer {
            Answer::Jump { target, .. } if current.len() == 2 => {
                assert_eq!(target.path, "shared.ts")
            }
            Answer::Matches { targets, .. } if current.len() == 3 => assert_eq!(
                targets.iter().map(|t| t.path).collect::<Vec<_>>(),
                ["shared.ts", "other.ts"]
            ),
            _ => panic!("duplicate or stale definition: {answer:?}"),
        }
    }
    Ok(())
}

#[test]
fn cross_index_definitions_bound_choices_and_leave_local_symbols_private() -> Result<()> {
    let key = "test npm app 1 choose().";
    let f = Fixture::new(&[
        ("a.ts", "choose();\nx"),
        ("b.ts", &"choose();\n".repeat(70)),
        ("c.ts", "choose();\nx"),
    ]);
    let local = || record("local 0", true, &[1, 0, 1]);
    let use_site = || record(key, true, &[0, 0, 6]);
    f.export(
        &[doc("a.ts", vec![use_site(), local()])],
        Some("scip-typescript"),
    )?;
    f.export(
        &[doc(
            "b.ts",
            (0..70).map(|i| record(key, true, &[i, 0, 6])).collect(),
        )],
        Some("scip-python"),
    )?;
    f.export(&[doc("c.ts", vec![use_site(), local()])], Some("scip-go"))?;
    let dbs = Database::all(f.dir.path(), "project", &f.snapshot, None);
    let current: Vec<_> = dbs.iter().collect();
    let file = File::at(&current, "a.ts", None).unwrap();
    let (
        _,
        Answer::Matches {
            targets, truncated, ..
        },
    ) = file.lookup(1, 1, false, 0).unwrap()
    else {
        panic!()
    };
    assert!(truncated);
    assert_eq!(targets.len(), LIMIT);
    let sym = file.site(1, 1).unwrap().sym;
    assert_eq!(file.data.symbols[&sym].definitions.len(), LIMIT + 1);
    let (_, Answer::Jump { target, .. }) = file.lookup(2, 1, false, 0).unwrap() else {
        panic!()
    };
    assert_eq!(target.path, "a.ts");
    Ok(())
}

// scip-typescript 0.6.2 output with the machine-specific metadata replaced
// by the producer name. Each root used include ["*.ts"], noLib and strict.
// The caller and b are lib@1.0.0, except that app imports a nested lib in
// the last two cases. Export roots separately from the repository root.
#[tokio::test]
async fn package_relative_symbols_preserve_parser_and_index_choices() -> Result<()> {
    let caller = include_bytes!("tests/decl-caller.scip").as_slice();
    let packages = include_bytes!("tests/packages-caller.scip").as_slice();
    let other = include_bytes!("tests/decl-other.scip").as_slice();
    for (case, a, b, count) in [
        (
            "resolved",
            include_bytes!("tests/impl-caller.scip").as_slice(),
            include_bytes!("tests/impl-other.scip").as_slice(),
            2,
        ),
        ("declarations", caller, other, 2),
        ("unparsed", caller, other, 1),
        (
            "overloads",
            caller,
            include_bytes!("tests/overloads.scip").as_slice(),
            3,
        ),
        (
            "skipped",
            caller,
            include_bytes!("tests/large.scip").as_slice(),
            2,
        ),
        ("copies", packages, other, 2),
        (
            "unique",
            packages,
            include_bytes!("tests/unique.scip").as_slice(),
            1,
        ),
    ] {
        let f = Fixture::new(&[]);
        let root = f.dir.path().canonicalize()?.join("source");
        let scope = root.to_str().unwrap();
        let nested = matches!(case, "copies" | "unique");
        let implementation = case == "resolved";
        let api = if implementation { "api.ts" } else { "api.d.ts" };
        let local = if nested {
            format!("lib/{api}")
        } else {
            api.into()
        };
        let import = if nested { "lib/api" } else { "api" };
        let function = |arg: &str, ty: &str| {
            if implementation {
                format!("export function choose({arg}: {ty}): {ty} {{ return {arg}; }}\n")
            } else {
                format!("export declare function choose({arg}: {ty}): {ty};\n")
            }
        };
        fs::write(
            root.join("main.ts"),
            format!(
                "import {{choose}} from './{import}';\nchoose('hello');\nexport const ours = 1;\n"
            ),
        )?;
        if nested {
            fs::create_dir(root.join("lib"))?;
        }
        // The producer omits the padded file with --max-file-byte-size 1kb.
        let mut string = function("s", "string");
        if !nested {
            string.push_str(&format!(
                "//{}\n",
                "x".repeat(if case == "unparsed" { 1_100_000 } else { 1400 })
            ));
        }
        fs::write(root.join(&local), string)?;
        if case != "unique" {
            fs::create_dir(root.join("b"))?;
            fs::write(
                root.join("b/main.ts"),
                "import {choose} from './api';\nchoose(1);\n",
            )?;
            let mut body = format!("// header\n{}", function("n", "number"));
            if case == "overloads" {
                body.push_str(&function("s", "boolean"));
            }
            // Exported with --max-file-byte-size 4mb, skipped on import.
            if case == "skipped" {
                body.push_str(&format!("//{}\n", "x".repeat(2_100_000)));
            }
            fs::write(root.join("b").join(api), body)?;
        }
        let index = f.dir.path().join("source.scip");
        fs::write(&index, a)?;
        let nav = Navigation::open(&f, index.clone(), None, "main.ts").await?;
        let before = nav.refreshed("head").await?;
        fs::write(&index, b)?;
        for language in if case == "copies" {
            vec!["go", "python"]
        } else {
            vec!["go"]
        } {
            nav.api
                .change_index(
                    scope.into(),
                    "WORKTREE".into(),
                    Some(index.clone()),
                    Some(language),
                )
                .await?;
            let page = nav.refreshed("head").await?;
            assert_ne!(page["attachment"], before["attachment"]);
            let point = nav.point("head", "definition", 2, 1).await?;
            let refs = nav.point("head", "references", 2, 1).await?;
            assert_eq!(refs["answer"]["badge"], "scip_uses");
            let answer = &point["answer"];
            assert_eq!(&link(&page, 2, 1)["answer"], answer, "{case}");
            if case == "unparsed" {
                assert_eq!(point["incomplete"], true);
                assert_eq!(answer["kind"], "matches", "{point}");
                assert_eq!(answer["targets"].as_array().unwrap().len(), 1);
            } else if count == 1 {
                assert_eq!(answer["kind"], "jump", "{case} {point}");
                assert_eq!(answer["target"]["path"], local);
                assert_eq!(answer["badge"], "scip");
            } else {
                assert_eq!(answer["kind"], "matches", "{case} {point}");
                let targets = answer["targets"].as_array().unwrap();
                assert_eq!(targets.len(), count, "{case} {point}");
                assert!(
                    targets.iter().any(|t| t["path"] == local && t["line"] == 1),
                    "{point}"
                );
                assert!(
                    targets.iter().any(|t| t["path"] == format!("b/{api}")
                        && if case == "skipped" {
                            t["signature"].to_string().contains("too large")
                        } else {
                            t["line"] == 2
                        }),
                    "{point}"
                );
            }
        }
        nav.api.shutdown().await;
    }
    Ok(())
}

#[test]
fn cross_index_distinct_columns_on_one_line() -> Result<()> {
    let key = "test npm lib 1.0 find().";
    let f = Fixture::new(&[("main.ts", "find()"), ("lib.ts", "`find` find")]);
    f.export(
        &[
            doc("main.ts", vec![record(key, false, &[0, 0, 4])]),
            doc("lib.ts", vec![record(key, true, &[0, 1, 5])]),
        ],
        Some("scip-typescript"),
    )?;
    // Include just the opening or closing backtick. Changing either
    // endpoint alone must distinguish two declarations on the same line.
    let ranges = [[0, 0, 5], [0, 1, 6], [0, 7, 11]];
    let sites = ranges.iter().map(|r| record(key, true, r)).collect();
    f.export(&[doc("lib.ts", sites)], Some("scip-python"))?;
    let dbs = Database::all(f.dir.path(), "project", &f.snapshot, None);
    let both: Vec<_> = dbs.iter().collect();
    let file = File::at(&both, "main.ts", None).unwrap();
    let Answer::Matches { targets, .. } = file.lookup(1, 1, false, 0).unwrap().1 else {
        panic!("different columns collapsed")
    };
    assert_eq!(
        targets.iter().map(|t| t.span.columns).collect::<Vec<_>>(),
        [[2, 5], [1, 5], [2, 6], [8, 11]]
    );
    Ok(())
}

#[tokio::test]
async fn cross_index_stale_declaration_leaves_the_cached_choices() -> Result<()> {
    let f = Fixture::new(&[
        ("main.ts", "find();"),
        ("lib.ts", "function find() {}"),
        ("lib.py", "def find(): pass"),
        ("pyproject.toml", ""),
    ]);
    let key = "test npm lib 1.0 find().";
    let nav = Navigation::attach(
        &f,
        &[
            doc("main.ts", vec![record(key, false, &[0, 0, 4])]),
            doc("lib.ts", vec![record(key, true, &[0, 9, 13])]),
        ],
        None,
        &[],
    )
    .await?;
    let dir = f.dir.path().canonicalize()?;
    let root = dir.join("source");
    let env = dir.join("venv");
    let packages = env.join("lib/python3.12/site-packages");
    fs::create_dir_all(&packages)?;
    let pth = packages.join("library.pth");
    fs::write(&pth, "original")?;
    let mut inputs = Inputs::capture(&root, f.snapshot.clone(), Default::default(), "python")?;
    inputs.built.resolution.capture(
        &root,
        "python",
        &[("VIRTUAL_ENV".into(), env.display().to_string())],
    )?;
    let file = f.write_index(
        &[doc("lib.py", vec![record(key, true, &[0, 4, 8])])],
        Some("scip-python"),
        &[],
    )?;
    nav.api
        .attach_built(root.to_str().unwrap().into(), file, inputs)
        .await?;
    let both = nav.refreshed("head").await?;
    assert_eq!(
        link(&both, 1, 1)["answer"]["targets"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    fs::write(&pth, "changed")?;
    let single = nav.refreshed("head").await?;
    assert_ne!(single["attachment"], both["attachment"]);
    assert_eq!(link(&single, 1, 1)["answer"]["target"]["path"], "lib.ts");
    fs::write(&pth, "original")?;
    assert_eq!(nav.refreshed("head").await?, both);
    nav.api.shutdown().await;
    Ok(())
}

#[test]
fn cross_index_legacy_globals_and_private_names() -> Result<()> {
    let key = "test npm lib 1 find().";
    let f = Fixture::new(&[
        ("owner.ts", "find"),
        ("other.ts", "find"),
        ("private.ts", "x"),
    ]);
    f.export(
        &[
            doc("owner.ts", vec![record(key, true, &[0, 0, 4])]),
            doc("private.ts", vec![record("local 0", true, &[0, 0, 1])]),
        ],
        Some("scip-typescript"),
    )?;
    f.export(
        &[doc("other.ts", vec![record(key, true, &[0, 0, 4])])],
        Some("scip-python"),
    )?;
    let base = path(f.dir.path(), "project", &f.snapshot);
    let other = base.with_extension("python.sqlite");
    let dbs = Database::all(f.dir.path(), "project", &f.snapshot, None);
    let mut keys = vec![];
    dbs[0]
        .reader
        .lock()
        .unwrap()
        .load("owner.ts", None, false, &mut keys)?;
    assert!(keys.is_empty());
    drop(dbs);
    // A private name must not query any sites from an unrelated export.
    Connection::open(&other)?.execute_batch("DROP TABLE sites")?;
    let dbs = Database::all(f.dir.path(), "project", &f.snapshot, None);
    assert!(File::at(&[&dbs[0], &dbs[1]], "private.ts", None).is_some());
    drop(dbs);
    Connection::open(&other)?.execute_batch("DROP TABLE globals")?;
    let dbs = Database::all(f.dir.path(), "project", &f.snapshot, None);
    let both = [&dbs[0], &dbs[1]];
    let file = File::at(&both, "owner.ts", None).unwrap();
    let (span, mut answer) = file.lookup(1, 1, false, 0).unwrap();
    let parser = Index::default();
    assert!(!file.reconcile("owner.ts", span, &mut answer, &parser, true));
    assert!(matches!(answer, Answer::Jump { .. }));
    Ok(())
}

#[tokio::test]
async fn different_spans_in_parser_and_scip_answers() -> Result<()> {
    let f = Fixture::new(&[
        ("main.ts", "find();\nfindMore();\nfunction findMore() {}"),
        (
            "one.d.ts",
            "declare function find(): void; declare function find(s:string): void;",
        ),
        ("two.d.ts", "declare function find(n:number): void;"),
    ]);
    let key = "test npm lib 1 find().";
    let nav = Navigation::attach(
        &f,
        &[doc(
            "main.ts",
            vec![
                record(key, false, &[0, 0, 4]),
                record(key, false, &[1, 0, 4]),
            ],
        )],
        None,
        &[],
    )
    .await?;
    let root = f.dir.path().canonicalize()?.join("source");
    let b = f.write_index(
        &[doc("one.d.ts", vec![record(key, true, &[0, 17, 21])])],
        Some("scip-go"),
        &[],
    )?;
    nav.api
        .change_index(
            root.to_str().unwrap().into(),
            "WORKTREE".into(),
            Some(b),
            None,
        )
        .await?;
    let page = nav.refreshed("head").await?;
    let first = &link(&page, 1, 1)["answer"];
    assert_eq!(first["targets"].as_array().unwrap().len(), 3, "{first}");
    // Only the prefix of findMore has a SCIP occurrence. Don't add the
    // parser's definition of the longer token to that occurrence.
    let prefix = &link(&page, 2, 1)["answer"];
    assert_eq!(prefix["targets"].as_array().unwrap().len(), 1, "{prefix}");
    assert_eq!(prefix["targets"][0]["path"], "one.d.ts");
    nav.api.shutdown().await;
    Ok(())
}
