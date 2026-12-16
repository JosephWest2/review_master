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
        let file = self.dir.path().join("prebuilt.scip");
        fs::write(&file, input)?;
        change(
            self.dir.path(),
            "project",
            &self.reader,
            &self.snapshot,
            Some(&file),
        )
    }
    fn open(&self) -> Database {
        Database::open(self.dir.path(), "project", &self.snapshot, None).unwrap()
    }
}
fn record(key: &str, definition: bool, range: &[i32]) -> Bytes {
    Occurrence {
        range: range.to_vec(),
        symbol: key.into(),
        roles: i32::from(definition),
        ..Default::default()
    }
    .encode_to_vec()
    .into()
}
fn doc(path: &str, occurrences: Vec<Bytes>) -> Document {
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
