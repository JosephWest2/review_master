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
            fs::create_dir_all(source.join(path).parent().unwrap()).unwrap();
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
        self.change(&self.write_index(docs, tool, &[])?)
    }
    fn change(&self, index: &Path) -> Result<Value> {
        change(
            self.dir.path(),
            "project",
            &self.reader,
            &self.snapshot,
            Some(index),
            None,
            (None, None),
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
        // The definition is no use.
        assert_eq!(targets.len(), 1);
        assert_eq!((targets[0].path, targets[0].span.line), (path, 2));
    }
}

#[test]
fn unstated_encoding_skips_only_columns_after_non_ascii_text() {
    // scip-python states no encoding. A name after "é" could be at UTF-8
    // byte 14 or UTF-16 unit 13; leave it to the parser, keep the rest.
    let f = Fixture::new(&[("a.py", "x = 'é'; y = x\nz = x\ny\n")]);
    let d = doc(
        "a.py",
        vec![
            record("local 0", true, &[0, 0, 1]),
            record("local 0", false, &[0, 13, 14]),
            record("local 0", false, &[0, 12, 13]),
            record("local 0", false, &[1, 4, 5]),
            record("scip-python python p 1 a/y.", true, &[0, 9, 10]),
            record("scip-python python p 1 a/y.", false, &[2, 0, 1]),
        ],
    );
    assert_eq!(
        f.attach(std::slice::from_ref(&d)).unwrap()["occurrences"],
        3
    );
    let db = f.open();
    let file = db.file("a.py", None).unwrap();
    assert!(file.lookup(1, 14, false, 0).is_none());
    let (_, Answer::Jump { target, .. }) = file.lookup(2, 5, false, 0).unwrap() else {
        panic!()
    };
    assert_eq!((target.span.line, target.span.columns), (1, [1, 1]));
    // Both lists of uses lack a place, and say so.
    for (line, column) in [(2, 5), (3, 1)] {
        assert!(file.page(line, column, true, 0).unwrap().3);
    }
    // scip-python counts as JavaScript does. An alias is not a place in the
    // list either, nor is "y as z" in an import.
    let mut d = d;
    d.occurrences.extend([
        record("scip-python python p 1 a/y.", false, &[1, 0, 1]),
        record("scip-python python p 1 a/z.", true, &[1, 0, 1]),
        record("scip-python python p 1 a/z.", false, &[1, 0, 5]),
    ]);
    fs::remove_file(&db.path).unwrap();
    assert_eq!(
        f.export(&[d], Some("scip-python")).unwrap()["occurrences"],
        6
    );
    let db = f.open();
    let file = db.file("a.py", None).unwrap();
    assert!(!file.page(2, 5, true, 0).unwrap().3);
    for line in [2, 3] {
        assert!(file.page(line, 1, true, 0).unwrap().3);
    }
    assert!(matches!(
        file.lookup(3, 1, false, 0),
        Some((_, Answer::Jump { target, .. })) if target.span.columns == [10, 10]
    ));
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
    // The definition that can be read is not the only one. scip-clang counts
    // in UTF-8, so there it is one of two.
    let f = Fixture::new(&[("c.cc", "/*é*/ TYPE;\nTYPE;\nTYPE;\n")]);
    let key = "cxx . . $ TYPE#";
    let sites = [(true, [0, 7, 11]), (true, [1, 0, 4]), (false, [2, 0, 4])];
    let mut d = doc("c.cc", sites.map(|(def, at)| record(key, def, &at)).into());
    d.occurrences.push(record("local 0", true, &[1, 0, 4]));
    let answer = |tool| {
        f.export(std::slice::from_ref(&d), tool).unwrap();
        let db = f.open();
        let file = db.file("c.cc", None).unwrap();
        file.lookup(3, 1, false, 0).map(|(_, answer)| match answer {
            Answer::Matches { targets, .. } => targets.iter().map(|t| t.span).collect(),
            _ => vec![],
        })
    };
    assert!(answer(None).is_none());
    let spans = answer(Some("scip-clang")).unwrap();
    let places: Vec<_> = spans.iter().map(|s| (s.line, s.columns)).collect();
    assert_eq!(places, [(1, [7, 10]), (2, [1, 4])]);
}

#[test]
fn a_list_of_uses_says_when_it_lacks_one_that_is_not_written_as_a_name() -> Result<()> {
    let source = "\
fn add_assign() {}
fn blank() {}
fn wide() {}
fn module() {}
add_assign() blank() wide() module()
x += 1;
(
    wide
)
new old
";
    let f = Fixture::new(&[("a.rs", source)]);
    let names = ["add_assign", "blank", "wide", "module"];
    let keys = names.map(|name| format!("rust-analyzer cargo a 1 {name}()."));
    let [add_assign, blank, wide, module] = keys.each_ref().map(String::as_str);
    let mut sites = vec![
        // A local has no name before its definition.
        record("local 1", false, &[9, 0, 3]),
        record("local 1", true, &[9, 4, 7]),
        record(add_assign, false, &[5, 2, 4]),
        // rust-analyzer puts the operator on the spaces around it too.
        record(add_assign, false, &[5, 1, 2]),
        record(blank, false, &[5, 4, 5]),
        record(blank, false, &[7, 8, 8, 0]),
        record(wide, false, &[6, 0, 8, 1]),
        // The definition of a module is its whole file.
        record(module, true, &[0, 0, 8, 1]),
    ];
    let uses = source.lines().nth(4).unwrap();
    for (line, (name, key)) in names.iter().zip(&keys).enumerate() {
        let ends = |start: usize| [start, start + name.len()].map(|n| n as i32);
        let ([a, b], [c, d]) = (ends(3), ends(uses.find(name).unwrap()));
        sites.push(record(key, true, &[line as i32, a, b]));
        sites.push(record(key, false, &[4, c, d]));
    }
    f.attach(&[doc("a.rs", sites)])?;
    let db = f.open();
    let file = db.file("a.rs", None)?;
    let marked = [1, 2, 3, 4].map(|line| file.page(line, 4, true, 0).unwrap().3);
    assert_eq!(marked, [true, false, true, false]);
    assert!(file.lookup(10, 1, false, 0).is_none());
    assert!(file.page(10, 5, true, 0).unwrap().3);
    Ok(())
}

#[test]
fn a_python_list_that_lacks_a_use_through_an_alias_says_so() -> Result<()> {
    // As scip-python 0.6.8 exports it: with "from a import Rect as Box" in
    // lib.py, lib.Box is on the class that has its definition. When lib is an
    // installed package, nothing else in the export has the word Box.
    let f = Fixture::new(&[
        ("a.py", "class Rect: pass\n"),
        ("m.py", "import a, lib\na.Rect(1)\nlib.Box(2)\n"),
    ]);
    let rect = "scip-python python p 1 a/Rect#";
    let docs = [
        doc("a.py", vec![record(rect, true, &[0, 6, 10])]),
        doc(
            "m.py",
            vec![
                record(rect, false, &[1, 2, 6]),
                record(rect, false, &[2, 4, 7]),
            ],
        ),
    ];
    f.change(&f.write_index(&docs, Some("scip-python"), &[])?)?;
    let db = f.open();
    let file = db.file("m.py", None)?;
    let (_, _, count, marked) = file.page(2, 3, true, 0).unwrap();
    assert_eq!((count, marked), (1, true));
    Ok(())
}

/// What each name leads to: a place, a package outside, or the parser ("").
fn led(f: &Fixture, path: &str, columns: &[(u32, u32)]) -> Result<Vec<String>> {
    let db = f.open();
    let file = db.file(path, None)?;
    let at = |&(line, column)| match file.lookup(line, column, false, 0) {
        Some((_, Answer::Jump { target, .. })) => {
            format!("{}:{:?}", target.path, target.span.columns)
        }
        Some((_, Answer::External { origin, .. })) => origin.to_owned(),
        _ => String::new(),
    };
    Ok(columns.iter().map(at).collect())
}

#[test]
fn a_rust_module_leads_to_its_file_and_a_crate_to_its_root() -> Result<()> {
    let f = Fixture::new(&[
        (
            "lib.rs",
            "mod config;\nuse crate::config;\nuse std::io;\nuse other as own_lib;\n",
        ),
        ("config.rs", "pub fn read() {}\n"),
        ("main.rs", "use own_lib::config;\n"),
    ]);
    let own = "rust-analyzer cargo own-lib 1 lib/";
    let config = &format!("{own}config/");
    let std = "rust-analyzer cargo std https://example.org lib/";
    let other = "rust-analyzer cargo other 1 lib/";
    f.attach(&[
        doc(
            "lib.rs",
            vec![
                record(own, true, &[0, 0, 4, 0]),
                record(config, false, &[0, 4, 10]),
                record(own, false, &[1, 4, 9]),
                record(config, false, &[1, 11, 17]),
                record(std, false, &[2, 4, 7]),
                record(other, false, &[3, 4, 9]),
                record(other, false, &[3, 13, 20]),
            ],
        ),
        doc("config.rs", vec![record(config, true, &[0, 0, 1, 0])]),
        doc("main.rs", vec![record(own, false, &[0, 4, 11])]),
    ])?;
    let names = [(1, 5), (2, 5), (2, 12), (3, 5), (4, 5), (4, 14)];
    assert_eq!(
        led(&f, "lib.rs", &names)?,
        [
            "config.rs:[1, 0]",
            "lib.rs:[1, 0]",
            "config.rs:[1, 0]",
            "std",
            "other",
            ""
        ]
    );
    assert_eq!(led(&f, "main.rs", &[(1, 5)])?, ["lib.rs:[1, 0]"]);
    // The file is a target, and no name in it.
    assert_eq!(f.open().file("config.rs", None)?.links().count(), 0);
    Ok(())
}

#[test]
fn a_python_module_leads_to_its_file_unless_it_can_be_another() -> Result<()> {
    let f = Fixture::new(&[
        ("pkg/__init__.py", ""),
        ("pkg/types.py", "x = 1\n"),
        (
            "use.py",
            "import pkg, os.path\nfrom pkg import types\nimport types\nfrom . import types\nimport pkg.types\nimport pkg.types\nfrom .types import x\n",
        ),
    ]);
    let module = |name: &str| format!("scip-python python p 1 {name}/__init__:");
    let [pkg, types, short] = ["pkg", "`pkg.types`", "types"].map(module);
    let path = "scip-python python python-stdlib 3 `os.path`/__init__:";
    let docs = [
        doc("pkg/__init__.py", vec![record(&pkg, true, &[0, 0, 0])]),
        doc("pkg/types.py", vec![record(&types, true, &[0, 0, 0])]),
        doc(
            "use.py",
            vec![
                record(&pkg, false, &[0, 7, 10]),
                record(path, false, &[0, 12, 19]),
                record(&pkg, false, &[1, 5, 8]),
                record(&types, false, &[1, 16, 21]),
                record(&short, false, &[2, 7, 12]),
                record(&short, false, &[3, 14, 19]),
                record(&types, false, &[4, 7, 16]),
                // As installed from this source.
                record(&types.replace("p 1", "p 2"), false, &[5, 7, 16]),
                record(&short, false, &[6, 5, 11]),
            ],
        ),
    ];
    f.change(&f.write_index(&docs, Some("scip-python"), &[])?)?;
    let [pkg, types] = ["pkg/__init__.py:[1, 0]", "pkg/types.py:[1, 0]"];
    for (at, to) in [
        ((1, 8), pkg),
        ((1, 13), "python-stdlib::os"),
        ((1, 16), "python-stdlib::os.path"),
        ((2, 17), types),
        ((3, 8), ""),
        ((4, 15), ""),
        ((5, 8), pkg),
        ((5, 12), types),
        ((6, 8), ""),
        ((6, 12), ""),
        ((7, 7), ""),
    ] {
        assert_eq!(led(&f, "use.py", &[at])?, [to], "{at:?}");
    }
    let db = f.open();
    let file = db.file("use.py", None)?;
    // The relative import can be a use of pkg.types.
    assert!(file.page(2, 17, true, 0).unwrap().3);
    Ok(())
}

#[test]
fn a_definition_is_no_jump_when_a_library_has_one_too() -> Result<()> {
    let here = "\
namespace std { template <> struct hash<A> {}; using size_t = int;
template <> struct tuple_size // two

  <A> {};
template <> struct tuple_element /* one */ <A> {}; }
namespace lib { template <> struct box<A> { int item; }; void go<A>(); }
namespace own { struct shared {}; struct single {}; struct pair {}; template <> struct pair<A> {}; }
namespace mine { template <> struct part<A> {}; }
typedef unsigned char Byte;
";
    let uses = "std hash tuple_size tuple_element size_t lib box item go own shared single pair mine part Byte\n";
    let keys = [
        "std/",
        "std/hash#",
        "std/tuple_size#",
        "std/tuple_element#",
        "std/size_t#",
        "lib/",
        "lib/box#",
        "lib/box#item.",
        "lib/go(1).",
        "own/",
        "own/shared#",
        "own/single#",
        "own/pair#",
        "mine/",
        "mine/part#",
        "Byte#",
    ];
    let keys = keys.map(|name| format!("cxx . . $ {name}"));
    let site = |text: &str, (key, name): (&String, &str), def| {
        let line = text.lines().position(|l| l.contains(name)).unwrap();
        let start = text.lines().nth(line).unwrap().find(name).unwrap();
        let ends = [line, start, start + name.len()].map(|n| n as i32);
        record(key, def, &ends)
    };
    let sites = |text, def| {
        let names = keys.iter().zip(uses.split_whitespace());
        names.map(|name| site(text, name, def)).collect()
    };
    let mut definitions: Vec<_> = sites(here, true);
    // A template with a specialization, both here, is a list that lacks nothing.
    let line = here.lines().position(|l| l.contains("pair<A>")).unwrap();
    let start = here.lines().nth(line).unwrap().find("pair<A>").unwrap();
    let ends = [line, start, start + 4].map(|n| n as i32);
    definitions.push(record("cxx . . $ own/pair#", true, &ends));
    let docs = [doc("a.h", definitions), doc("b.cc", sites(uses, false))];
    // The index does not say which definition a use means. In libarchive some
    // files use the Byte of zlib, and others the one defined there. In C too.
    // scip-clang leaves out std::tuple_size, which the library declares first.
    // A header outside the repository has more names in own.
    let more = ["one", "two", "three", "four"].map(|n| format!("cxx . . $ own/{n}#"));
    let left_out = |key: &&str| {
        !["tuple", "single", "pair", "mine"]
            .iter()
            .any(|n| key.contains(n))
    };
    let external = keys.iter().chain(&more).map(String::as_str);
    let external: Vec<_> = external.filter(left_out).collect();
    let mut f = Fixture::new(&[("a.h", here), ("b.cc", uses)]);
    let mut found = |tool, limit| -> Result<Vec<&str>> {
        f.reader = f.reader.clone().with_budgets(rvw_git::Budgets {
            diff_bytes: limit,
            ..Default::default()
        });
        f.change(&f.write_index(&docs, Some(tool), &external)?)?;
        let db = f.open();
        let file = db.file("b.cc", None)?;
        let kinds = file.links().map(|link| match link.answer {
            Answer::External { .. } => "outside",
            Answer::Jump { .. } => "jump",
            Answer::Matches {
                targets,
                truncated: true,
                ..
            } if targets.len() == 1 && targets[0].signature.is_some() => "list",
            Answer::Matches {
                targets,
                truncated: false,
                ..
            } if targets.len() == 2 => "both",
            answer => panic!("{answer:?}"),
        });
        let kinds = kinds.collect();
        // A definition leads to itself, apart from std and the two of pair.
        let own = db.file("a.h", None)?;
        let jump = |l: &Link| matches!(l.answer, Answer::Jump { .. });
        assert!(own.links().filter(|l| !jump(l)).count() <= 3);
        Ok(kinds)
    };
    let mut kinds = [
        "outside", "list", "list", "list", "list", "list", "list", "list", "list", "list", "list",
        "jump", "both", "jump", "jump", "list",
    ];
    assert_eq!(found("scip-clang", 1 << 20)?, kinds);
    // In a file too large to read, a specialization cannot be told apart.
    kinds[11..13].fill("list");
    assert_eq!(found("scip-clang", uses.len())?, kinds);
    // Nothing is known about the external names of other indexers.
    let others = found("other", 1 << 20)?;
    assert!(others.iter().all(|kind| matches!(*kind, "jump" | "both")));
    Ok(())
}

#[test]
fn a_document_that_does_not_fit_its_file_leaves_that_file_to_the_parser() {
    // scip-python declares PEP 695 classes at the wrong place. One such
    // line in django must not refuse the other 7,000 files.
    let mut f = Fixture::new(&[
        ("a.py", "class A[T]: pass\n"),
        ("aa.py", ""),
        ("b.py", "b = 1\nb\n"),
    ]);
    // Old source, or a test of encodings.
    fs::write(f.dir.path().join("source/ab.py"), b"c = '\xe9'\n").unwrap();
    f.snapshot = f.reader.snapshot("WORKTREE").unwrap();
    let latin = doc("ab.py", vec![record("local 0", true, &[0, 0, 1])]);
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
    // A file without names is not left out in place of the refused one.
    let empty = doc("aa.py", vec![]);
    let result = f
        .attach(&[bad_symbol.clone(), empty, latin, good, generated])
        .unwrap();
    assert_eq!(
        (result["documents"].as_u64(), result["occurrences"].as_u64()),
        (Some(2), Some(2))
    );
    assert_eq!(result["skipped"], 3);
    let skipped = result["skipped_files"].to_string();
    assert!(
        skipped.contains("a.py: line 1: SCIP definition differs"),
        "{skipped}"
    );
    assert!(skipped.contains("ab.py: not UTF-8 text"), "{skipped}");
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
    // An export of another tree, or of a directory in this one, matches
    // nothing, and says why.
    let error = f.attach(&[bad_symbol]).unwrap_err().to_string();
    assert!(
        error.contains("No SCIP document matches this snapshot")
            && error.contains("the repository's root"),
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
fn a_definition_from_a_macro_is_a_choice_when_the_index_shows_the_macro() -> Result<()> {
    // From fmt's base.h. scip-clang puts the specialization where the macro
    // is used, and links the same word to the macro by its #define.
    let macros = "#  define TYPE(T) template <> struct kind<T> {}\n";
    let header =
        "struct kind {};\nTYPE(int);\nkind k;\nstruct last {};\nlast l;\nmade m;\nTYPE(char);\n";
    let (kind, last) = ("cxx . . $ kind#", "cxx . . $ last#");
    let made = "cxx . . $ made#";
    let place = "cxx . . $ `m.h:1:11`!";
    let docs = |place: Option<&str>| {
        let mut sites = vec![
            // The indexer's order is not the source's.
            record(kind, false, &[1, 0, 4]),
            record(kind, true, &[1, 0, 4]),
            record(kind, true, &[0, 7, 11]),
            record(kind, true, &[1, 0, 4]),
            // A template parameter of the macro, without a name of its own.
            record("local 0", true, &[1, 0, 4]),
            record(kind, false, &[2, 0, 4]),
            record(last, true, &[3, 7, 11]),
            record(last, false, &[4, 0, 4]),
            record(made, true, &[1, 0, 4]),
            record(made, false, &[5, 0, 4]),
            record(kind, true, &[6, 0, 4]),
        ];
        for line in [1, 6] {
            sites.extend(place.map(|p| record(p, false, &[line, 0, 4])));
        }
        [doc("a.h", sites)]
    };
    let f = Fixture::new(&[("a.h", header), ("m.h", macros)]);
    assert_eq!(f.attach(&docs(Some(place)))?["skipped"], 0);
    let db = f.open();
    let file = db.file("a.h", None)?;
    // The plain one alone would be a wrong jump for kind<int>.
    let Some((_, Answer::Matches { targets, .. })) = file.lookup(3, 1, false, 0) else {
        panic!()
    };
    let found: Vec<_> = targets.iter().map(|t| (t.span.line, t.signature)).collect();
    assert_eq!(
        found,
        [
            (1, Some("struct kind {};")),
            (2, Some("TYPE(int);")),
            (7, Some("TYPE(char);"))
        ]
    );
    assert!(matches!(
        file.lookup(5, 1, false, 0),
        Some((_, Answer::Jump { target, .. })) if target.span.line == 4
    ));

    // Without a definition that has the name, the macro is no target.
    assert!(matches!(
        file.lookup(6, 1, false, 0),
        Some((_, Answer::External { .. }))
    ));
    // Then its list of uses lacks the line that defines it.
    assert!(file.page(6, 1, true, 0).unwrap().3);
    assert!(!file.page(5, 1, true, 0).unwrap().3);
    // The macro's own name is for the parser.
    assert!(file.lookup(2, 1, false, 0).is_none());
    assert!(file.lookup(7, 1, false, 0).is_none());

    // Without that evidence, or from other source, the file is refused.
    let moved = format!("\n{macros}");
    let renamed = header.replace("TYPE", "KIND");
    for (header, macros, place) in [
        (header, macros, None),
        (header, macros, Some("cxx . . $ `TYPE`!")),
        (header, macros, Some("cxx . . $ `gone.h:1:11`!")),
        (header, &moved, Some(place)),
        (header, "#  ifdef  TYPE\n", Some(place)),
        (&renamed, macros, Some(place)),
    ] {
        let f = Fixture::new(&[("a.h", header), ("m.h", macros)]);
        let error = f.attach(&docs(place)).unwrap_err().to_string();
        assert!(error.contains("SCIP definition differs"), "{error}");
    }
    Ok(())
}

#[test]
fn macro_definitions_are_choices_in_whichever_order_they_come() -> Result<()> {
    // scip-clang gives no display names and does not sort its occurrences.
    let header =
        "#define TYPE(T) template <> struct kind<T> {}\nstruct kind {};\nTYPE(int);\nkind k;\n";
    let f = Fixture::new(&[
        ("a.h", header),
        ("b.h", "TYPE(char); value;\n"),
        ("c.h", "TYPE(bool);\n"),
    ]);
    let kind = "cxx . . $ kind#";
    let plain = record(kind, true, &[1, 7, 11]);
    let made = record(kind, true, &[2, 0, 4]);
    for order in [[&plain, &made], [&made, &plain]] {
        let mut sites = order.map(Bytes::clone).to_vec();
        sites.extend([
            record("cxx . . $ `a.h:1:9`!", false, &[2, 0, 4]),
            record(kind, false, &[3, 0, 4]),
            // Without a macro this is only synthetic. The file stays.
            record("cxx . . $ `<file>/a.h`/", true, &[1, 0, 6]),
        ]);
        // As Abseil's log/internal/flags.h: choices for others, and no name
        // that the index answers for.
        let only = vec![
            record(kind, true, &[0, 0, 4]),
            record("cxx . . $ `a.h:1:9`!", false, &[0, 0, 4]),
            record("local 0", true, &[0, 0, 4]),
            record("local 0", false, &[0, 12, 17]),
        ];
        // Nothing here differs from a name. It was never refused.
        let quiet = vec![
            record("cxx . . $ made#", true, &[0, 0, 4]),
            record("cxx . . $ `a.h:1:9`!", false, &[0, 0, 4]),
        ];
        let result = f.attach(&[doc("a.h", sites), doc("b.h", only), doc("c.h", quiet)])?;
        let reason = "b.h: line 1: SCIP definition differs from the snapshot";
        assert_eq!(result["skipped_files"], json!([reason]));
        let db = f.open();
        assert_eq!((db.holds("."), db.covers("b.h")), (2, false));
        let file = db.file("a.h", None)?;
        let Some((_, Answer::Matches { targets, .. })) = file.lookup(4, 1, false, 0) else {
            panic!()
        };
        assert_eq!(
            targets
                .iter()
                .map(|t| (t.path, t.span.line))
                .collect::<Vec<_>>(),
            [("a.h", 2), ("a.h", 3), ("b.h", 1)]
        );
        assert!(file.lookup(2, 1, false, 0).is_none());
    }
    Ok(())
}

#[test]
fn a_local_that_a_macro_declares_leaves_the_macros_word_to_the_parser() -> Result<()> {
    // As scip-clang 0.4.3 exports it: a local has no name anywhere.
    let source = "\
#define VAR(e) int value = check(\"VAR\", e)
#define USE (void)value
#define SELF SELF
void a() { VAR(1); USE; value; }
void b() { int VAR = 1; VAR; VAR(2); }
void c() { int SELF = 1; SELF; }
";
    let f = Fixture::new(&[("a.cc", source)]);
    let macros = [1, 2, 3].map(|line| format!("cxx . . $ `a.cc:{line}:9`!"));
    let [var, used, own] = macros.each_ref().map(String::as_str);
    let sites = vec![
        record("local 0", true, &[3, 11, 14]),
        record("local 0", false, &[3, 11, 14]),
        record(var, false, &[3, 11, 14]),
        record("local 0", false, &[3, 19, 22]),
        record(used, false, &[3, 19, 22]),
        record("local 0", false, &[3, 24, 29]),
        // Without parentheses this is no use of VAR, also beside one.
        record(var, false, &[4, 29, 32]),
        record("local 1", true, &[4, 15, 18]),
        record("local 1", false, &[4, 24, 27]),
        // SELF expands to itself, so the local is called that.
        record("local 2", true, &[5, 15, 19]),
        record(own, false, &[5, 15, 19]),
        record("local 2", false, &[5, 25, 29]),
        record(own, false, &[5, 25, 29]),
    ];
    f.attach(&[doc("a.cc", sites)])?;
    let db = f.open();
    let file = db.file("a.cc", None)?;
    for column in [12, 20, 25] {
        assert!(file.lookup(4, column, false, 0).is_none(), "{column}");
        assert!(file.lookup(4, column, true, 0).is_none(), "{column}");
    }
    for (line, column) in [(5, 25), (6, 26)] {
        assert!(matches!(
            file.lookup(line, column, false, 0),
            Some((_, Answer::Jump { target, .. }))
                if (target.span.line, target.span.columns[0]) == (line, 16)
        ));
    }
    Ok(())
}

#[test]
fn a_misplaced_definition_costs_only_its_name_in_an_index_built_here() -> Result<()> {
    // scip-python declares PEP 695 classes at the type parameter.
    let source = "class A[T]: pass\nA\nclass A: pass\nclass B: pass\nB\n";
    let mut files = vec![("a.py", source), ("c.py", "class A[T]: pass\nB\n")];
    files.push(("ba.py", "class A[T]: pass\nclass A: pass\n"));
    files.push(("cb.py", "class C: pass\n"));
    let names: Vec<_> = (0..10).map(|n| format!("d{n}.py")).collect();
    files.extend(
        names
            .iter()
            .map(|name| (name.as_str(), "class A[T]: pass\n")),
    );
    files.push(("macro.rs", "fn derive(input: T) {}\n"));
    let f = Fixture::new(&files);
    let (a, b) = ("scip-python python x 1 a/A#", "scip-python python x 1 a/B#");
    let mut d = doc(
        "a.py",
        vec![
            record(a, true, &[0, 8, 9]),
            record(a, false, &[1, 0, 1]),
            record(a, true, &[2, 6, 7]),
            record(b, true, &[3, 6, 7]),
            record(b, false, &[4, 0, 1]),
        ],
    );
    for (symbol, name) in [(a, "A"), (b, "B")] {
        d.symbols.push(wire::Symbol {
            symbol: symbol.into(),
            display_name: name.into(),
            ..Default::default()
        });
    }
    // Attached by hand, nothing says that it was built from this source.
    let error = f.attach(std::slice::from_ref(&d)).unwrap_err().to_string();
    assert!(error.contains("SCIP definition differs"), "{error}");

    let mut docs = vec![d];
    // A local has no name that could be checked.
    docs.push(doc(
        "c.py",
        vec![
            record(a, true, &[0, 8, 9]),
            record("local 0", true, &[0, 6, 7]),
            record(b, false, &[1, 0, 1]),
        ],
    ));
    // Nothing is left of this one once the name goes to the parser.
    let both = vec![record(a, true, &[0, 8, 9]), record(a, true, &[1, 6, 7])];
    docs.push(doc("ba.py", both));
    let c = "scip-python python x 1 cb/C#";
    docs.push(doc("cb.py", vec![record(c, true, &[0, 6, 7])]));
    for name in &names {
        let own = format!("scip-python python x 1 {name}/A#");
        docs.push(doc(
            name,
            vec![record(a, true, &[0, 8, 9]), record(&own, true, &[0, 6, 7])],
        ));
    }
    let make = "rust-analyzer cargo m 1 proc-macro/Make:";
    let input = "rust-analyzer cargo m 1 input.";
    let sites = vec![
        record(make, true, &[0, 3, 9]),
        record(input, true, &[0, 10, 15]),
    ];
    docs.push(doc("macro.rs", sites));
    docs[14].symbols.push(wire::Symbol {
        symbol: make.into(),
        display_name: "Make".into(),
        ..Default::default()
    });
    let index = f.write_index(&docs, Some("scip-python"), &[])?;
    let root = f.dir.path().join("source");
    let scope = root.to_str().unwrap();
    let inputs = Inputs::capture(&root, f.snapshot.clone(), Default::default(), "python")?;
    let result = change(
        f.dir.path(),
        scope,
        &f.reader,
        &f.snapshot,
        Some(&index),
        Some(&inputs),
        (None, None),
        &Default::default(),
    )?;
    // No definition of the second file is in its place, so it does not count
    // as held, and a list of uses is not complete without the parser's.
    let reasons = ["c.py", "ba.py"]
        .map(|file| format!("{file}: line 1: SCIP definition differs from the snapshot"));
    assert_eq!(result["skipped_files"], json!(reasons));
    // The derive macro is where it should be, under another name.
    let misplaced = result["misplaced"].as_array().unwrap();
    assert_eq!(
        (&misplaced[0], misplaced.len()),
        (&json!("a.py: line 1"), 11)
    );
    assert_eq!(misplaced[10], "and 1 more");
    let db = Database::open(f.dir.path(), scope, &f.snapshot, None).unwrap();
    assert_eq!((db.holds("."), db.covers("c.py")), (13, false));
    let file = db.file("a.py", None)?;
    // The other class A must not look like the only one.
    assert!(file.lookup(2, 1, false, 0).is_none());
    assert!(matches!(
        file.lookup(5, 1, false, 0),
        Some((_, Answer::Jump { target, .. })) if target.span.line == 4
    ));
    Ok(())
}

#[test]
fn java_tab_columns_are_read_as_scip_java_writes_them() {
    let f = Fixture::new(&[(
        "E.java",
        "enum E { ONE; }\n  \tE a;\t\tE b;\n\t\t/* é */ E c;\tE d;\n",
    )]);
    let class = "scip-java maven . . p/E#";
    // javac's tab stops are every eight columns. scip-java takes them back
    // for the tabs that a line starts with.
    let uses = [[1, 8, 9], [1, 24, 25], [2, 10, 11], [2, 18, 19]];
    let mut records = vec![record(class, true, &[0, 5, 6])];
    records.extend(uses.iter().map(|at| record(class, false, at)));
    let docs = [doc("E.java", records)];
    let result = f.export(&docs, Some("scip-java")).unwrap();
    assert_eq!(result["skipped"], 0, "{result}");
    let db = f.open();
    let file = db.file("E.java", None).unwrap();
    for (line, column) in [(2, 4), (2, 10), (3, 11), (3, 16)] {
        assert!(
            matches!(
                file.lookup(line, column, false, 0),
                Some((_, Answer::Jump { .. }))
            ),
            "{line}:{column}"
        );
    }
}

#[test]
fn java_enum_constants_are_shown_with_their_arguments() -> Result<()> {
    let f = Fixture::new(&[("M.java", "enum M { MAY(5); M(int n) {} M m = MAY; }\n")]);
    let may = "scip-java maven . . p/M#MAY.";
    let mut d = doc(
        "M.java",
        vec![
            record(may, true, &[0, 9, 12]),
            record(may, false, &[0, 35, 38]),
        ],
    );
    d.symbols.push(wire::Symbol {
        symbol: may.into(),
        display_name: "MAY(5)".into(),
        ..Default::default()
    });
    assert_eq!(f.attach(&[d])?["skipped"], 0);
    let db = f.open();
    let file = db.file("M.java", None)?;
    assert!(matches!(
        file.lookup(1, 36, false, 0),
        Some((_, Answer::Jump { target, .. })) if target.span.columns == [10, 12]
    ));
    Ok(())
}

/// scip-dotnet leaves out some uses and gives others the wrong overload.
#[test]
fn csharp_answers_only_where_scip_dotnet_is_certain() -> Result<()> {
    let text = "class C { void F(int a) {} void F(string b) {} } // 1\n\
        static class E { static void X(this int a) {} static void X(this string b) {} } // 2\n\
        class B<T> { } record R(string N); // 3\n\
        class U { void M(R r) { new C().F(1); 1.X(); \"\".X(); new B<int>(); var n = r.N; Made(); } B b; }\n\
        partial class P { int one; } partial class P { P p; }\n\
        class W { int w; } class W<T> { int w; W v; }\n";
    let f = Fixture::new(&[
        ("A.cs", text),
        ("V.razor", "<a @onclick=\"() => E.New()\">"),
    ]);
    let own = |name: &str| format!("scip-dotnet nuget . . {name}");
    let at = |line: usize, start: &str, word: &str| {
        let row = text.lines().nth(line).unwrap();
        let column = row.find(start).unwrap() + start.find(word).unwrap();
        [line, column, column + word.len()].map(|n| n as i32)
    };
    let shown = [
        ("C#F().", "public void C.F(int a)"),
        ("C#F(+1).", "public Task<bool> C.F(string b)"),
        ("E#X().", "void int.X()"),
        ("E#X(+1).", "void string.X()"),
        ("B#", "class B<T>"),
        ("R#", "record R"),
        ("R#`.ctor`().(N)", "string N"),
    ];
    let uses = [
        ("C#F().", true, at(0, "F(int", "F")),
        ("C#F(+1).", true, at(0, "F(string", "F")),
        ("E#", true, at(1, "E {", "E")),
        ("E#X().", true, at(1, "X(this int", "X")),
        ("E#X(+1).", true, at(1, "X(this string", "X")),
        ("B#", true, at(2, "B<T>", "B")),
        ("R#", true, at(2, "R(string", "R")),
        ("R#`.ctor`().(N)", true, at(2, "N)", "N")),
        ("R#", false, at(3, "R r", "R")),
        ("C#F().", false, at(3, "F(1)", "F")),
        ("E#X().", false, at(3, "X();", "X")),
        ("E#X().", false, at(3, "\"\".X", "X")),
        ("R#N.", false, at(3, "N;", "N")),
        ("U#Made().", false, at(3, "Made", "Made")),
        ("B#", false, at(3, "B b", "B")),
        ("P#", true, at(4, "P { int", "P")),
        ("P#", true, at(4, "P { P", "P")),
        ("P#", false, at(4, "P p", "P")),
        ("W#", true, at(5, "W {", "W")),
        ("W#", true, at(5, "W<T>", "W")),
        ("W#", false, at(5, "W v", "W")),
        ("W#w.", true, at(5, "w; } class", "w")),
        ("W#w.", true, at(5, "w; W", "w")),
    ];
    let records = uses.iter().map(|(s, def, at)| record(&own(s), *def, at));
    let mut one = doc("A.cs", records.collect());
    one.symbols = shown
        .map(|(symbol, form)| wire::Symbol {
            symbol: own(symbol),
            documentation: vec![format!("```cs\n{form}\n```")],
            ..Default::default()
        })
        .into();
    one.symbols[0]
        .documentation
        .push("<member name=\"M:C.F\">\n <summary>Adds <paramref name=\"a\"/> &amp; more.</summary>\n <returns>None.</returns>\n</member>".into());
    // Another project compiles the same file. The last one is generated.
    let other = one.clone();
    let generated = doc("A/obj/G.cs", vec![record(&own("G#"), true, &[0, 0, 1])]);
    f.export(&[one, other, generated], Some("scip-dotnet"))?;
    let db = f.open();
    let file = db.file("A.cs", None)?;
    let ask = |at: [i32; 3], uses| file.page(at[0] as u32 + 1, at[1] as u32 + 1, uses, 0);
    let jump = |at: [i32; 3]| match ask(at, false) {
        Some((_, Answer::Jump { target, .. }, _, _)) => {
            Some([target.span.line, target.span.columns[0]])
        }
        _ => None,
    };
    let place = |at: [i32; 3]| Some([at[0] as u32 + 1, at[1] as u32 + 1]);
    assert_eq!(jump(at(3, "F(1)", "F")), place(at(0, "F(int", "F")));
    assert_eq!(jump(at(3, "N;", "N")), place(at(2, "N)", "N")));
    assert_eq!(jump(at(0, "C {", "C")), None);
    for unsure in [
        at(3, "X();", "X"),
        at(3, "\"\".X", "X"),
        at(3, "Made", "Made"),
    ] {
        assert!(ask(unsure, false).is_none(), "{unsure:?}");
    }
    let (_, answer, _, _) = ask(at(3, "F(1)", "F"), false).unwrap();
    let Answer::Jump { target, .. } = answer else {
        panic!("no jump")
    };
    assert_eq!(target.signature, Some("public void C.F(int a)"));
    assert_eq!(
        target.documentation,
        Some("Adds `a` & more.\n\nReturns: None.")
    );
    // The parts of one class, and two classes with the same symbol.
    let (_, answer, _, _) = ask(at(4, "P p", "P"), false).unwrap();
    assert!(matches!(answer, Answer::Matches { targets, .. } if targets.len() == 2));
    assert!(ask(at(5, "W v", "W"), false).is_none());
    assert!(ask(at(5, "w; W", "w"), false).is_none());
    let incomplete = |at| ask(at, true).unwrap().3;
    assert!(!incomplete(at(0, "F(int", "F")));
    assert!(incomplete(at(1, "X(this int", "X")));
    assert!(incomplete(at(2, "B<T>", "B")));
    // A page names it.
    assert!(incomplete(at(1, "E {", "E")));
    Ok(())
}

/// Overloads are counted in each compilation, and a call of a generic one always
/// means the first. Uses that no name stands for are not recorded.
#[test]
fn csharp_overload_numbers_and_missing_uses_are_not_trusted() -> Result<()> {
    let text = "class C { public C(int x) { } int this[int i] => i; void M() { new C(1); nameof(Only); }\n\
        void X<T>(T a, int n) { n = 1; } void X(int a, int n) { } void Y(int k) { } void Only() { }\n\
        void U() { X(a: 1, n: 2); Y(k: 3); N(4); int G<T>(T g) => 1; G<int>(7); }\n\
        class Own { void Free(int z) { } void Go() { Free(z: 8); /* Free */ Go(\"Free\"); } }\n\
        class Two(int q) { } class MarkAttribute { public MarkAttribute(int p) { } }\n\
        [Mark(9)] class On { void Q() { X(a: 1, n\n\
        : 2); } }\n\
        partial class H { partial void Z(int a); partial void Z(int b) { } partial void Z(bool c); partial void Z(bool d) { } }\n\
        class V { int value; int P { set { value = 1; } } }\n";
    let shared = "partial class C { void N(int o) { } Own w; }\n";
    let some = "partial class C { void N(string s) { } }\n";
    let f = Fixture::new(&[("A.cs", text), ("S.cs", shared), ("I.cs", some)]);
    let at = |source: &str, line: usize, start: &str, word: &str| {
        let row = source.lines().nth(line).unwrap();
        let column = row.find(start).unwrap() + start.find(word).unwrap();
        [line, column, column + word.len()].map(|n| n as i32)
    };
    let a = |line, start, word| at(text, line, start, word);
    let own = |name: &str| match name.starts_with("local ") {
        true => name.to_owned(),
        false => format!("scip-dotnet nuget . . {name}"),
    };
    let make = |path: &str, sites: &[(&str, bool, [i32; 3])]| {
        let records = sites.iter().map(|(s, def, at)| record(&own(s), *def, at));
        doc(path, records.collect())
    };
    let argument = |start| a(2, start, &start[..1]);
    let mut one = make(
        "A.cs",
        &[
            ("C#", true, a(0, "C {", "C")),
            ("C#`.ctor`().", true, a(0, "C(int", "C")),
            ("C#", false, a(0, "C(1)", "C")),
            ("C#`this[]`.(i)", true, a(0, "i]", "i")),
            ("C#get_Item().(i)", false, a(0, "i;", "i")),
            ("C#X().", true, a(1, "X<", "X")),
            ("C#X().(n)", true, a(1, "n) { n", "n")),
            ("C#X().(n)", false, a(1, "n = 1", "n")),
            ("C#X(+1).", true, a(1, "X(int", "X")),
            ("C#X(+1).(n)", true, a(1, "n) { }", "n")),
            ("C#Y().", true, a(1, "Y(int", "Y")),
            ("C#Y().(k)", true, a(1, "k)", "k")),
            ("C#Only().", true, a(1, "Only", "Only")),
            ("C#X().", false, a(2, "X(a", "X")),
            ("C#X().(n)", false, argument("n: 2")),
            ("C#Y().(k)", false, argument("k: 3")),
            ("C#N().", false, a(2, "N(4)", "N")),
            ("local 0", true, a(2, "G<T>", "G")),
            ("Own#", true, a(3, "Own", "Own")),
            ("Own#Free().", true, a(3, "Free(int", "Free")),
            ("Own#Free().(z)", true, a(3, "z)", "z")),
            ("Own#Free().", false, a(3, "Free(z", "Free")),
            ("Own#Free().(z)", false, a(3, "z: 8", "z")),
            ("Two#", true, a(4, "Two", "Two")),
            (
                "MarkAttribute#",
                true,
                a(4, "MarkAttribute {", "MarkAttribute"),
            ),
            (
                "MarkAttribute#`.ctor`().",
                true,
                a(4, "MarkAttribute(", "MarkAttribute"),
            ),
            ("MarkAttribute#`.ctor`().", false, a(5, "Mark", "Mark")),
            ("C#X().(n)", false, a(5, ", n", "n")),
            ("H#Z().", true, a(7, "Z(int a", "Z")),
            ("H#Z().", true, a(7, "Z(int b", "Z")),
            ("H#Z(+1).", true, a(7, "Z(bool c", "Z")),
            ("H#Z().", true, a(7, "Z(bool d", "Z")),
            ("V#value.", true, a(8, "value;", "value")),
            ("V#set_P().(value)", false, a(8, "value = 1", "value")),
        ],
    );
    let generic = "```cs\nvoid C.X<T>(T a, int n)\n```";
    one.symbols.push(wire::Symbol {
        symbol: own("C#X()."),
        documentation: vec![generic.into()],
        ..Default::default()
    });
    let int_n = at(shared, 0, "N(int", "N");
    let own_w = at(shared, 0, "Own", "Own");
    let docs = [
        one,
        make("S.cs", &[("C#N(+1).", true, int_n), ("Own#", false, own_w)]),
        // The other project does not have I.cs.
        make("S.cs", &[("C#N().", true, int_n), ("Two#", false, own_w)]),
        make("I.cs", &[("C#N().", true, at(some, 0, "N(", "N"))]),
    ];
    f.export(&docs, Some("scip-dotnet"))?;
    let db = f.open();
    let file = db.file("A.cs", None)?;
    let ask = |at: [i32; 3], uses| file.page(at[0] as u32 + 1, at[1] as u32 + 1, uses, 0);
    for certain in [
        a(1, "n = 1", "n"),
        argument("k: 3"),
        a(3, "Free(z", "Free"),
        a(3, "z: 8", "z"),
    ] {
        let answer = ask(certain, false);
        assert!(
            matches!(answer, Some((_, Answer::Jump { .. }, _, _))),
            "{certain:?}"
        );
    }
    for (unsure, why) in [
        (a(2, "X(a", "X"), "a generic overload"),
        (argument("n: 2"), "an argument of one"),
        (a(5, ", n", "n"), "its colon on the next line"),
        (a(7, "Z(int a", "Z"), "the halves of partial methods"),
        (a(2, "N(4)", "N"), "two projects count differently"),
    ] {
        assert!(ask(unsure, false).is_none(), "{why}");
    }
    // Each project means another class here.
    let [line, column, _] = own_w.map(|n| n as u32 + 1);
    assert!(
        db.file("S.cs", None)?
            .page(line, column, false, 0)
            .is_none()
    );
    let incomplete = |at| ask(at, true).unwrap().3;
    for (missing, why) in [
        (a(0, "C(int", "C"), "new C()"),
        (a(0, "i]", "i"), "the body of an indexer"),
        (a(1, "Only", "Only"), "nameof"),
        (a(1, "n) { }", "n"), "an argument of a dropped overload"),
        (a(2, "G<T>", "G"), "a local function with type arguments"),
        (a(4, "Two", "Two"), "new(1)"),
        (a(4, "MarkAttribute {", "MarkAttribute"), "an attribute"),
    ] {
        assert!(incomplete(missing), "{why}");
    }
    assert!(!incomplete(a(1, "k)", "k")));
    // Also named in a string and a comment.
    assert!(!incomplete(a(3, "Free(int", "Free")));
    assert!(!incomplete(a(8, "value;", "value")), "value in a setter");
    // The parser lists what it finds in these files.
    let indexes = [&db];
    let [line, column, _] = a(0, "C(int", "C").map(|n| n as u32 + 1);
    let file = File::at(&indexes, "A.cs", Some(line)).unwrap();
    assert!(file.unnamed(line, column).contains_key("A.cs"));
    Ok(())
}

/// C# ends a line at more characters than the reader does.
#[test]
fn csharp_places_are_read_with_the_line_ends_of_csharp() -> Result<()> {
    let text = "class S\n{\n// a\r\r\nint F(int a) => 1;\nint F(long a) => 2;\n// F(more)\n\
        int G() => 1;\u{85} int H() => 2; // c\u{2028} /* 🍐 */ int I() => G<int>();\u{2029} int J() => 4;\r int K() => 5;\n}\n";
    let used = "class U { int M(S s) => s.F(1) + s.F(1L) + s.H() + s.I() + s.J() + s.K(); }\n";
    let f = Fixture::new(&[
        ("S.cs", text),
        ("U.cs", used),
        ("X.cs", "class X {\r int B; }\n"),
    ]);
    let own =
        |name: &str, def, at: [i32; 3]| record(&format!("scip-dotnet nuget . . {name}"), def, &at);
    // As scip-dotnet 0.2.16 writes them.
    let places = [
        ("S#F().", [4, 4, 5]),
        ("S#F(+1).", [5, 4, 5]),
        ("S#H().", [8, 5, 6]),
        ("S#I().", [9, 14, 15]),
        ("S#J().", [10, 5, 6]),
        ("S#K().", [11, 5, 6]),
    ];
    let defs = [("S#", [0, 6, 7]), ("S#G().", [7, 4, 5])];
    let defs = defs
        .into_iter()
        .chain(places)
        .map(|(s, at)| own(s, true, at));
    let columns: Vec<_> = used.match_indices("s.").map(|(at, _)| at + 2).collect();
    let uses = places.iter().zip(&columns);
    let uses = uses.map(|((s, _), &at)| own(s, false, [0, at as i32, at as i32 + 1]));
    let docs = [
        doc("S.cs", defs.collect()),
        doc("U.cs", uses.collect()),
        // Past the end of its line, and not on the next one.
        doc(
            "X.cs",
            vec![own("X#", true, [0, 6, 7]), own("X#B.", true, [0, 15, 16])],
        ),
    ];
    f.export(&docs, Some("scip-dotnet"))?;
    let db = f.open();
    let lines: Vec<_> = text.split('\n').collect();
    let column =
        |row: usize, name: &str| lines[row][..lines[row].find(name).unwrap()].chars().count();
    let shown = [
        (4, "F(int"),
        (5, "F(long"),
        (7, "H("),
        (7, "I("),
        (7, "J("),
        (7, "K("),
    ];
    let file = db.file("U.cs", None)?;
    for (at, (line, name)) in columns.into_iter().zip(shown) {
        let found = file.page(1, at as u32 + 1, false, 0);
        let Some((_, Answer::Jump { target, .. }, ..)) = found else {
            panic!("{name}");
        };
        let at = column(line as usize - 1, name) as u32 + 1;
        assert_eq!(
            (target.path, target.span.line, target.span.columns[0]),
            ("S.cs", line, at),
            "{name}"
        );
    }
    // A name that it did not record, after a comment that ends at one of these.
    let (.., incomplete) = db.file("S.cs", None)?.page(7, 5, true, 0).unwrap();
    assert!(incomplete);
    assert!(db.covers("S.cs") && !db.covers("X.cs"));
    Ok(())
}

/// The first document of a file answers for all projects that compile it.
#[test]
fn csharp_branches_of_other_projects_are_left_to_the_parser() -> Result<()> {
    let shared = "#if A\nclass K { int f; }\npartial class R { }\n\
        #else\nclass K { int f; }\npartial class R { }\nclass G { }\n#endif\n\
        class M { K k; void Go() {\n#if A\nint x = 1;\n#else\nint x = 2;\n#endif\nx++; } }\n";
    let used = "class U { K k; M m; G g; R r; int F() => k.f; }\n";
    let f = Fixture::new(&[("S.cs", shared), ("G.cs", "class G { }\n"), ("U.cs", used)]);
    let own = |name: &str| match name.starts_with("local ") {
        true => name.to_owned(),
        false => format!("scip-dotnet nuget . . {name}"),
    };
    let make = |path: &str, sites: &[(&str, bool, [i32; 3])]| {
        let records = sites.iter().map(|(s, def, at)| record(&own(s), *def, at));
        doc(path, records.collect())
    };
    let both = [
        ("M#", true, [8, 6, 7]),
        ("K#", false, [8, 10, 11]),
        ("local 0", false, [14, 0, 1]),
    ];
    let one = [
        ("K#", true, [1, 6, 7]),
        ("K#f.", true, [1, 14, 15]),
        ("R#", true, [2, 14, 15]),
        ("local 0", true, [10, 4, 5]),
    ];
    let other = [
        ("K#", true, [4, 6, 7]),
        ("K#f.", true, [4, 14, 15]),
        ("R#", true, [5, 14, 15]),
        ("G#", true, [6, 6, 7]),
        ("local 0", true, [12, 4, 5]),
    ];
    let one = make("S.cs", &[&both[..], &one].concat());
    let uses = ["K k", "M m", "G g", "R r", "f;"].map(|word| used.find(word).unwrap() as i32);
    let sites = ["K#", "M#", "G#", "R#", "K#f."].into_iter().zip(uses);
    let sites: Vec<_> = sites.map(|(s, at)| (s, false, [0, at, at + 1])).collect();
    let docs = [
        one.clone(),
        // Only the third project differs.
        one,
        make("S.cs", &[&both[..], &other].concat()),
        make("G.cs", &[("G#", true, [0, 6, 7])]),
        make("U.cs", &sites),
    ];
    f.export(&docs, Some("scip-dotnet"))?;
    let db = f.open();
    let jump = |path: &str, line: u32, at: i32| {
        let file = db.file(path, None).unwrap();
        file.page(line, at as u32 + 1, false, 0).is_some()
    };
    assert_eq!(
        uses.map(|at| jump("U.cs", 1, at)),
        [false, true, false, false, false]
    );
    assert!(!jump("S.cs", 9, 10), "a class");
    assert!(!jump("S.cs", 15, 0), "a local variable");
    Ok(())
}

/// Each project uses the build of a library that fits it. The index has one of them.
#[test]
fn csharp_uses_of_another_build_are_left_to_the_parser() -> Result<()> {
    let library = "class V {\n#if NET\n  void Go(object o) { }\n#endif\n  void Go(int i) { }\n\
        \u{20}void Try(int i) { }\n#if NEW\n  void Try(string s) { }\n#endif\n\
        #if NET\n  int Prop;\n#else\n  int Prop;\n#endif\n\
        #if NET\n  int Only;\n  void Call() { Fine(1);\n    Fine(2); }\n#endif\n\
        \u{20}void Fine(int i) { }\n  void Part(int i) { }\n}\n\
        record R(\n#if NET\n  int Name\n#else\n  int Name\n#endif\n) { int Own => Name; }\n";
    let used = "Name; Go(1); Try(s); Prop; Only; Fine(1); Part(i: 1);\n";
    let f = Fixture::new(&[
        ("L/V.cs", library),
        ("L/Old.cs", "partial class V { void Part(object o) { } }\n"),
        ("Same/U.cs", used),
        ("Old/U.cs", used),
        ("Win/U.cs", used),
    ]);
    let own = |name: &str| format!("scip-dotnet nuget . . {name}");
    let names = ["Name", "Go", "Try", "Prop", "Only", "Fine", "Part", "i:"];
    let symbols = [
        "R#Name.",
        "V#Go(+1).",
        "V#Try().",
        "V#Prop.",
        "V#Only.",
        "V#Fine().",
        "V#Part().",
        "V#Part().(i)",
    ];
    let mut sites = vec![record(&own("V#"), true, &[0, 6, 7])];
    let places = [
        ("V#Go().", 2, "Go"),
        ("V#Go(+1).", 4, "Go"),
        ("V#Try().", 5, "Try"),
        ("V#Prop.", 10, "Prop"),
        ("V#Only.", 15, "Only"),
        ("V#Fine().", 16, "Fine"),
        ("V#Fine().", 17, "Fine"),
        ("V#Fine().", 19, "Fine"),
        ("V#Part().", 20, "Part"),
        ("V#Part().(i)", 20, "i)"),
        ("R#", 22, "R"),
        ("R#`.ctor`().(Name)", 24, "Name"),
        ("R#Name.", 28, "Name;"),
    ];
    for (symbol, line, word) in places {
        let row = library.lines().nth(line).unwrap();
        let at = row.find(word).unwrap() as i32;
        let end = at + word.trim_end_matches([')', ';']).len() as i32;
        let definition = !matches!(line, 16 | 17) && word != "Name;";
        sites.push(record(&own(symbol), definition, &[line as i32, at, end]));
    }
    let uses = |project: &str| {
        let sites = names.iter().zip(symbols).map(|(name, symbol)| {
            let at = used.find(name).unwrap() as i32;
            let end = at + name.trim_end_matches(':').len() as i32;
            record(&own(symbol), false, &[0, at, end])
        });
        doc(&format!("{project}/U.cs"), sites.collect())
    };
    // MSBuild adds this to each project.
    let built = |project: &str, directory: &str, framework: &str| {
        let path = format!("{project}/obj/Debug/{directory}/{framework}.AssemblyAttributes.cs");
        doc(&path, vec![])
    };
    let net = ".NETCoreApp,Version=v10.0";
    let mut docs = [
        doc("L/V.cs", sites),
        built("L", "net10.0", net),
        uses("Same"),
        built("Same", "net10.0", net),
        uses("Old"),
        built("Old", "net48", ".NETFramework,Version=v4.8"),
        uses("Win"),
        built("Win", "net10.0-windows", net),
    ];
    docs[0].symbols.push(wire::Symbol {
        symbol: own("R#`.ctor`().(Name)"),
        documentation: vec!["```cs\nint Name\n```".into()],
        ..Default::default()
    });
    f.export(&docs, Some("scip-dotnet"))?;
    let db = f.open();
    let answers = |path: &str| {
        let file = db.file(path, None).unwrap();
        names.map(|name| {
            let at = used.find(name).unwrap() as u32 + 1;
            file.page(1, at, false, 0).is_some()
        })
    };
    assert_eq!(answers("Same/U.cs"), [true; 8]);
    let file = db.file("L/V.cs", None)?;
    let at = library.lines().nth(28).unwrap().find("Name;").unwrap() as u32;
    assert!(
        file.page(29, at + 1, false, 0).is_some(),
        "in the library itself"
    );
    // Go has another number there. Try has one that the index lacks, as Part has in
    // a file of its own. Prop is declared twice. The rest is the same or not there.
    let other = [false, false, false, false, true, true, false, false];
    assert_eq!(answers("Old/U.cs"), other);
    assert_eq!(answers("Win/U.cs"), other);
    Ok(())
}

/// The rule for another build looks at the framework, not at the directory of a
/// project, and at the members of a type, not at the type.
#[test]
fn csharp_uses_of_the_same_build_stay() -> Result<()> {
    let private = "class E {\n#if OLD\n  private E(string s) { }\n#endif\n  E(int i) { }\n}\n";
    let spaced = "class S {\n# if NET\n  void H(object o) { }\n# endif\n  void H(int i) { }\n}\n";
    // Lines end here without the reader seeing it.
    let odd = "class Q {\r#if NET\r  void J(object o) { }\r#endif\r  void J(int i) { }\r\
        #if NET\r  int Y;\r  int Z;\r#else\r  int Z;\r#endif\r}\r";
    let used = "E H J Z Y\n";
    // The directory, whether MSBuild names a platform there, and whether the project
    // is for the framework of the library.
    let projects = [
        ("Same/obj/Debug/net10.0", None, true),
        ("Rid/obj/Debug/net10.0/linux-x64", Some(false), true),
        ("artifacts/obj/Rids/debug_net10.0_linux-x64", None, true),
        ("artifacts/obj/Flat/debug", Some(false), true),
        ("Old/obj/Debug/net8.0", Some(false), false),
        ("Win/obj/Debug/net10.0-windows", Some(true), false),
        (
            "artifacts/obj/Wins/debug_net10.0-windows_win-x64",
            None,
            false,
        ),
        ("artifacts/obj/FlatWin/debug", Some(true), false),
        ("artifacts/obj/Unknown/debug", None, false),
    ];
    let user = |i: usize| format!("U{i}.cs");
    let users: Vec<_> = (0..projects.len()).map(user).collect();
    let mut files = vec![("E.cs", private), ("S.cs", spaced), ("Q.cs", odd)];
    files.extend(users.iter().map(|path| (path.as_str(), used)));
    let f = Fixture::new(&files);
    let own = |name: &str| format!("scip-dotnet nuget . . {name}");
    let make = |path: &str, sites: &[(&str, bool, [i32; 3])]| {
        let records = sites.iter().map(|(s, def, at)| record(&own(s), *def, at));
        doc(path, records.collect())
    };
    let mut docs = vec![
        make(
            "E.cs",
            &[("E#", true, [0, 6, 7]), ("E#`.ctor`().", true, [4, 2, 3])],
        ),
        make(
            "S.cs",
            &[
                ("S#", true, [0, 6, 7]),
                ("S#H().", true, [2, 7, 8]),
                ("S#H(+1).", true, [4, 7, 8]),
            ],
        ),
        make(
            "Q.cs",
            &[
                ("Q#", true, [0, 6, 7]),
                ("Q#J().", true, [2, 7, 8]),
                ("Q#J(+1).", true, [4, 7, 8]),
                ("Q#Y.", true, [6, 6, 7]),
                ("Q#Z.", true, [7, 6, 7]),
            ],
        ),
        doc(
            "L/obj/Debug/net10.0/.NETCoreApp,Version=v10.0.AssemblyAttributes.cs",
            vec![],
        ),
    ];
    for (path, (directory, platform, _)) in users.iter().zip(projects) {
        docs.push(make(
            path,
            &[
                ("E#", false, [0, 0, 1]),
                ("S#H(+1).", false, [0, 2, 3]),
                ("Q#J(+1).", false, [0, 4, 5]),
                ("Q#Z.", false, [0, 6, 7]),
                ("Q#Y.", false, [0, 8, 9]),
            ],
        ));
        let version = if directory.ends_with("net8.0") {
            "8"
        } else {
            "10"
        };
        let name = format!("{directory}/.NETCoreApp,Version=v{version}.0.AssemblyAttributes.cs");
        docs.push(doc(&name, vec![]));
        if let Some(platform) = platform {
            let library = "scip-dotnet nuget System.Runtime 10.0.0.0 Versioning";
            let name = if platform {
                "TargetPlatform"
            } else {
                "TargetFramework"
            };
            let symbol = format!("{library}/{name}Attribute#`.ctor`().");
            let sites = vec![record(&symbol, false, &[0, 0, 1])];
            docs.push(doc(&format!("{directory}/P.AssemblyInfo.cs"), sites));
        }
    }
    f.export(&docs, Some("scip-dotnet"))?;
    let db = f.open();
    for (path, (directory, _, same)) in users.iter().zip(projects) {
        let file = db.file(path, None)?;
        let answers = [1, 3, 5, 7, 9].map(|at| file.page(1, at, false, 0).is_some());
        assert_eq!(answers, [true, same, same, same, true], "{directory}");
    }
    Ok(())
}

/// The parser lists what it finds of a name that scip-dotnet did not record.
#[tokio::test]
async fn csharp_uses_from_the_parser_can_be_incomplete() -> Result<()> {
    let text = "class A { public A(int x) { } public A() { } }\nclass B { A a = new A(1), b = new(2); void F(int f) { F(3); } }\n";
    let block = "static class T { extension(string s) { public int W(int by) => 1; } }\n";
    let f = Fixture::new(&[
        ("A.cs", text),
        ("T.cs", block),
        ("U.cs", "class U { int M() => \"\".W(by: 1); }\n"),
    ]);
    let own = |name: &str| format!("scip-dotnet nuget . . {name}");
    // These have a symbol of their file only.
    let [w, by] = ["W(", "by)"].map(|word| block.find(word).unwrap() as i32);
    let mut members = doc(
        "T.cs",
        vec![
            record("local 1", true, &[0, w, w + 1]),
            record("local 2", true, &[0, by, by + 2]),
        ],
    );
    members.symbols.push(wire::Symbol {
        symbol: "local 1".into(),
        documentation: vec!["```cs\npublic int T.extension(string).W(int by)\n```".into()],
        ..Default::default()
    });
    let calls = vec![record("local 0", false, &[0, 24, 25])];
    let docs = [
        members,
        doc("U.cs", calls),
        doc(
            "A.cs",
            vec![
                record(&own("A#"), true, &[0, 6, 7]),
                record(&own("A#`.ctor`()."), true, &[0, 17, 18]),
                record(&own("A#"), false, &[1, 10, 11]),
                record(&own("A#"), false, &[1, 20, 21]),
            ],
        ),
    ];
    let mut nav = Navigation::attach(&f, &docs, None, &[]).await?;
    nav.refreshed("head").await?;
    let [w, by] = [w, by].map(|at| at as u32 + 1);
    for (path, line, column, uses) in [
        ("A.cs", 1, 18, 2),
        ("A.cs", 2, 44, 1),
        ("T.cs", 1, w, 1),
        ("T.cs", 1, by, 0),
    ] {
        nav.path = path.into();
        let found = nav.point("head", "references", line, column).await?;
        assert_eq!(found["incomplete"], true, "{found}");
        let targets = found["answer"]["targets"].as_array().unwrap();
        assert_eq!(targets.len(), uses, "{found}");
    }
    nav.api.shutdown().await;
    Ok(())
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
    assert_eq!(hits.len(), 69);
    assert_eq!(hits[0].path, "calls.ts");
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
fn a_python_signature_is_said_once() {
    let said = |first: &str| {
        let mut info = wire::Symbol {
            documentation: vec![first.into()],
            ..Default::default()
        };
        display::python_signature(&mut info);
        let signature = info.signature.map(|s| s.text);
        (signature, info.documentation.concat())
    };
    let sum = "def sum(\n  self,\n  rows: list[int] = []\n) -> int:";
    let whole = "def sum(self, rows: list[int] = []) -> int:".to_owned();
    assert_eq!(
        said(&format!("```python\n{sum}\n```\nAdds them.")),
        (Some(whole.clone()), "Adds them.".into())
    );
    assert_eq!(
        said(&format!("```python\n@cached\n{sum}\n```")),
        (Some(whole), "```python\n@cached\n```".into())
    );
    // The type of a variable is no declaration of it.
    let value = "```python\nbuiltins.int\n```";
    assert_eq!(said(value), (None, value.into()));
}

#[test]
fn an_overloaded_python_method_shows_all_its_forms() -> Result<()> {
    // As scip-python 0.6.8 exports it: one definition, and each form by itself.
    let f = Fixture::new(&[(
        "a.py",
        "@overload\ndef get(k: int) -> int: ...\n@overload\ndef get(k: str) -> str: ...\n\
         def get(k):\n    return k\nget(1)\n",
    )]);
    let get = "scip-python python p 1 a/get().";
    let mut a = doc(
        "a.py",
        vec![
            record(get, true, &[1, 4, 7]),
            record(get, false, &[3, 4, 7]),
            record(get, false, &[4, 4, 7]),
            record(get, false, &[6, 0, 3]),
        ],
    );
    let form = |text: &str, help: &[&str]| wire::Symbol {
        symbol: get.into(),
        documentation: [format!("```python\n{text}:\n```")]
            .into_iter()
            .chain(help.iter().map(|text| text.to_string()))
            .collect(),
        ..Default::default()
    };
    // The function's own comment counts, and decorators are none.
    for (function, comment) in [
        (form("def get(\n  k\n)", &["Gets one."]), "Gets one."),
        (form("@classmethod\ndef get(\n  k\n)", &[]), "By number."),
    ] {
        a.symbols = vec![
            form("@overload\ndef get(\n  k: int\n) -> int", &["By number."]),
            form("@overload\ndef get(\n  k: str\n) -> str", &[]),
            function,
        ];
        f.change(&f.write_index(std::slice::from_ref(&a), Some("scip-python"), &[])?)?;
        let db = f.open();
        let file = db.file("a.py", None)?;
        let Some((_, Answer::Jump { target, .. })) = file.lookup(7, 1, false, 0) else {
            panic!("expected a jump");
        };
        let both = "def get(k: int) -> int:\ndef get(k: str) -> str:";
        assert_eq!(target.signature, Some(both));
        assert_eq!(target.documentation, Some(comment));
    }
    Ok(())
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
fn repeated_dependency_links_do_not_query_each_parser_candidate() {
    let source = format!("fn run() {{}}\n{}", "run();\n".repeat(128));
    let f = Fixture::new(&[("main.rs", &source), ("other.rs", "fn run() {}\n")]);
    let external = "rust-analyzer cargo dep 1 run().";
    let local = "rust-analyzer cargo app 1 run().";
    let mut main = doc(
        "main.rs",
        (1..=128)
            .map(|line| {
                record(
                    if line == 1 { local } else { external },
                    false,
                    &[line, 0, 3],
                )
            })
            .collect(),
    );
    // A partial export knows this package but omits the declaration.
    main.symbols.push(wire::Symbol {
        symbol: local.into(),
        ..Default::default()
    });
    let other = record("rust-analyzer cargo app 1 other/run().", true, &[0, 3, 6]);
    f.attach(&[main, doc("other.rs", vec![other])]).unwrap();
    let db = f.open();
    let file = db.file("main.rs", None).unwrap();
    let index = std::sync::RwLock::new(Index::default());
    crate::navigation::Blobs::without_time_limit()
        .build(&f.reader, &f.snapshot, &Default::default(), &index, || {
            false
        })
        .unwrap();
    let index = index.read().unwrap();
    let span = Span {
        line: 1,
        columns: [4, 6],
    };
    let target = db.location((0, span));
    assert_eq!(file.links().count(), 128);
    for link in file.links().chain(file.links()) {
        assert_eq!(
            file.can_define(link.span, &index, &target),
            link.span.line == 2
        );
        // The same place in another file has a definition of its own.
        assert!(!file.can_define(link.span, &index, &db.location((1, span))));
    }
    let reader = db.reader.lock().unwrap();
    let query = reader.conn.prepare_cached(CHECK_TARGET).unwrap();
    assert_eq!(query.get_status(rusqlite::StatementStatus::Run), 2);
    assert_eq!(query.get_status(rusqlite::StatementStatus::RePrepare), 0);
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
        let repo = f.dir.path().canonicalize()?.join("source");
        let tool = match docs[0].relative_path.rsplit('.').next() {
            Some("rs") => "rust-analyzer",
            Some("go") => "scip-go",
            Some("cs") => "scip-dotnet",
            _ => "scip-typescript",
        };
        let index = f.write_index(docs, Some(tool), external)?;
        let api = crate::Api::open(f.dir.path(), 0, "a".repeat(64)).await?;
        for at in ["WORKTREE"].into_iter().chain(base) {
            api.change_index(
                repo.to_str().unwrap().into(),
                at.into(),
                Some(index.clone()),
                (None, None),
            )
            .await?;
        }
        let shot = api.explore(json!({"repo":repo,"compare":base})).await?;
        Ok(Self {
            api,
            exploration: shot["exploration_id"].clone(),
            path: docs[0].relative_path.clone(),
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
            // Only ends a hang. It does not wait for this.
            assert!(start.elapsed() < Duration::from_secs(30), "{page}");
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
        .unwrap_or_else(|| panic!("no link at {line}:{start} in {page}"))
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
            // The parser can still be at work behind the first answer.
            let attached = batch["attachment"].as_str().unwrap();
            assert_eq!(attached.strip_suffix(":pending").unwrap_or(attached), id);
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

// vite's playground/ssr-wasm imports its helpers through an alias. Its index
// names them from the package around both, which holds no exported document.
#[tokio::test]
async fn a_declaration_in_another_project_of_the_repository_is_not_external() -> Result<()> {
    let package = |name| format!(r#"{{"name":"{name}","version":"1.0.0"}}"#);
    let main = "\
import { findAssetFile, installed, linked } from '~utils';
findAssetFile();
findAssetFile();
installed();
linked();
function one(svc) { svc.run(); }
function two(svc) { svc.run(); }
function six(svc) { svc.run(); }
";
    let helper = "export function findAssetFile() {}\n";
    let f = Fixture::new(&[
        (".gitignore", "node_modules\n"),
        ("playground/package.json", &package("@vitejs/playground")),
        ("playground/lib/utils.ts", helper),
        ("playground/wasm/package.json", &package("@vitejs/wasm")),
        ("playground/wasm/main.ts", main),
        ("playground/lib/a.ts", "export class A { run() {} }\n"),
        ("playground/lib/b.ts", "export class B { run() {} }\n"),
        ("playground/lib/c.ts", "export class C { run() {} }\n"),
        // The parser takes this for the closest one.
        ("playground/wasm/other.ts", helper),
        ("copied/package.json", &package("copied")),
        ("copied/a.ts", "export function installed() {}\n"),
        ("linked/package.json", &package("linked")),
        ("linked/a.ts", "export function linked() {}\n"),
        (
            "playground/wasm/node_modules/copied/package.json",
            &package("copied"),
        ),
        ("playground/wasm/node_modules/copied/a.ts", ""),
    ]);
    let root = f.dir.path().canonicalize()?.join("source");
    let modules = root.join("playground/wasm/node_modules");
    std::os::unix::fs::symlink("../../../linked", modules.join("linked"))?;
    // The second is another version, as installed from a registry.
    let calls = [
        (
            1,
            13,
            "@vitejs/playground 1.0.0 lib/`utils.ts`/findAssetFile().",
        ),
        (
            2,
            13,
            "@vitejs/playground 2.0.0 lib/`utils.ts`/findAssetFile().",
        ),
        (3, 9, "copied 1.0.0 `a.ts`/installed()."),
        (4, 6, "linked 1.0.0 `a.ts`/linked()."),
    ];
    let calls = calls.map(|(line, end, name)| {
        let id = format!("scip-typescript npm {name}");
        record(&id, false, &[line, 0, end])
    });
    // A build names files from the project.
    let mut main = doc("main.ts", calls.to_vec());
    for (line, name) in [(5, "`a.ts`/A"), (6, "`b.ts`/B"), (7, "`c.ts`/C")] {
        let id = format!("scip-typescript npm @vitejs/playground 1.0.0 lib/{name}#run().");
        main.occurrences.push(record(&id, false, &[line, 24, 27]));
    }
    // The project's own package is in the export.
    main.symbols.push(wire::Symbol {
        symbol: "scip-typescript npm @vitejs/wasm 1.0.0 `main.ts`/".into(),
        ..Default::default()
    });
    let file = f.write_index(&[main], Some("scip-typescript"), &[])?;
    let mut inputs = Inputs::capture(&root, f.snapshot.clone(), Default::default(), "typescript")?;
    inputs.built.project = "playground/wasm".into();
    inputs.built.resolution.environment = "recorded".into();
    let api = crate::Api::open(f.dir.path(), 0, "a".repeat(64)).await?;
    let scope = root.to_str().unwrap();
    api.attach_built(scope.into(), file, inputs).await?;
    let shot = api.explore(json!({"repo":root})).await?;
    let nav = Navigation {
        api,
        exploration: shot["exploration_id"].clone(),
        path: "playground/wasm/main.ts".into(),
    };
    let page = nav.refreshed("head").await?;
    let helper = nav.point("head", "definition", 2, 2).await?;
    // The index knows the file, so it comes first.
    let targets = &helper["answer"]["targets"];
    assert_eq!(targets[0]["path"], "playground/lib/utils.ts", "{helper}");
    assert_eq!(targets[1]["path"], "playground/wasm/other.ts", "{helper}");
    let id = link(&page, 2, 1)["answer"]["id"].as_u64().unwrap();
    assert_eq!(page["candidates"][id as usize], helper["answer"]);
    // The parser has one list for all three. Each name starts with its own.
    for (line, first) in [(6, "a.ts"), (7, "b.ts"), (8, "c.ts")] {
        let point = nav.point("head", "definition", line, 25).await?;
        let path = format!("playground/lib/{first}");
        assert_eq!(point["answer"]["targets"][0]["path"], path, "{point}");
        let id = link(&page, line, 25)["answer"]["id"].as_u64().unwrap();
        assert_eq!(page["candidates"][id as usize], point["answer"]);
    }
    // The import reads the installed copy, not the saved file.
    for (line, kind) in [(3, "external"), (4, "external"), (5, "matches")] {
        let point = nav.point("head", "definition", line, 2).await?;
        assert_eq!(point["answer"]["kind"], kind, "{point}");
    }
    nav.api.shutdown().await;
    Ok(())
}

// Three names in clap and ripgrep. A module starts its list with the line that
// declares it. For the others the index has no reason to change the order.
#[tokio::test]
async fn a_list_keeps_its_order_unless_the_index_knows_better() -> Result<()> {
    let f = Fixture::new(&[
        (
            "a/main.rs",
            "use crate::escape::go;\nfn main() { common::basic(); }\n#[arg]\nstruct A;\nuse crate::kind::go;\n",
        ),
        ("a/lib.rs", "mod escape;\nmod arg;\n"),
        // The module of another parent.
        ("a/deep.rs", "mod escape;\n"),
        (
            "a/escape.rs",
            "pub fn escape() {}\npub fn arg() {}\npub fn kind() {}\n",
        ),
        ("b/lib.rs", "mod kind;\n"),
        ("a/common.rs", "pub fn basic() {}\n"),
        ("b/common.rs", "pub fn basic() {}\n"),
    ]);
    let symbol = |name: &str| format!("rust-analyzer cargo a 1 {name}");
    let used = [
        ("lib/escape/", [0, 11, 17]),
        // rust-analyzer gives the helper another symbol where it is declared,
        // and the index has nothing about the crate beside this one.
        ("test/main/common/basic().", [1, 20, 25]),
        ("proc-macro/arg:", [2, 2, 5]),
        ("lib/kind/", [4, 11, 15]),
    ];
    let used = used.map(|(name, at)| record(&symbol(name), false, &at));
    let basic = record(&symbol("test/common/basic()."), true, &[0, 7, 12]);
    let line = |name: &str| record(&symbol(name), false, &[0, 4, 10]);
    let docs = [
        doc("a/main.rs", used.to_vec()),
        doc("a/lib.rs", vec![line("lib/escape/")]),
        doc("a/deep.rs", vec![line("lib/deep/escape/")]),
        doc("a/escape.rs", vec![]),
        doc("a/common.rs", vec![basic]),
    ];
    let nav = Navigation::attach(&f, &docs, None, &[]).await?;
    nav.refreshed("head").await?;
    for (line, column, order) in [
        (1, 12, ["a/lib.rs", "a/escape.rs"]),
        (2, 21, ["a/common.rs", "b/common.rs"]),
        (3, 3, ["a/escape.rs", "a/lib.rs"]),
        (5, 12, ["a/escape.rs", "b/lib.rs"]),
    ] {
        let point = nav.point("head", "definition", line, column).await?;
        let paths = [0, 1].map(|i| point["answer"]["targets"][i]["path"].clone());
        assert_eq!(paths, order, "{point}");
    }
    nav.api.shutdown().await;
    Ok(())
}

// scip-typescript 0.6.2 gives a field of "A & { field: string }" and a method of
// an object a symbol of their own file, and none where another file uses them.
#[tokio::test]
async fn uses_of_a_member_the_index_cannot_name_elsewhere_follow_as_possible() -> Result<()> {
    let f = Fixture::new(&[
        (
            "a.ts",
            "export type T = U & { demo: boolean; only: 1 };\nfunction f(demo: T) { demo.demo }\ng().demo;\n",
        ),
        (
            "b.ts",
            "import { T } from './a';\nlet t: T; t.demo; t.only;\n",
        ),
        ("c.ts", "let demo = 1; demo;\n"),
    ]);
    let known = |symbol: &str, text: &str| {
        let signature = wire::Signature { text: text.into() };
        wire::Symbol {
            symbol: symbol.into(),
            signature: Some(signature),
            ..Default::default()
        }
    };
    let mut a = doc(
        "a.ts",
        vec![
            record("local 1", true, &[0, 22, 26]),
            record("local 4", true, &[0, 37, 41]),
            record("local 2", true, &[1, 11, 15]),
            record("local 2", false, &[1, 22, 26]),
            record("local 1", false, &[1, 27, 31]),
            record("local 3", false, &[2, 4, 8]),
        ],
    );
    a.symbols = vec![
        known("local 1", "(property) demo: boolean"),
        known("local 2", "(parameter) demo: T"),
        known("local 4", "(property) only: 1"),
    ];
    let mut c = doc(
        "c.ts",
        vec![
            record("local 1", true, &[0, 4, 8]),
            record("local 1", false, &[0, 14, 18]),
        ],
    );
    c.symbols = vec![known("local 1", "var demo: number")];
    let b = doc(
        "b.ts",
        vec![
            record("local 7", false, &[1, 12, 16]),
            record("local 8", false, &[1, 20, 24]),
        ],
    );
    let nav = Navigation::attach(&f, &[a, b, c], None, &[]).await?;
    nav.refreshed("head").await?;
    let uses = async |column: u32, line: u32, offset: usize| {
        let input = json!({"action":"references","side":"head","line":line,"column":column,"offset":offset});
        nav.read("navigation", input).await
    };
    let first = uses(23, 1, 0).await?;
    assert_eq!(first["answer"]["targets"].as_array().unwrap().len(), 1);
    assert_eq!(first["answer"]["truncated"], true);
    assert_eq!(first["incomplete"], true);
    let rest = uses(23, 1, 1).await?;
    assert_eq!(rest["answer"]["badge"], "syntactic");
    let rest = rest["answer"]["targets"].as_array().unwrap();
    let rest: Vec<_> = (rest.iter())
        .map(|t| json!([t["path"], t["line"], t["columns"][0]]))
        .collect();
    // The exact use at column 28 of the second line is not listed again.
    assert_eq!(
        rest,
        [
            json!(["a.ts", 2, 23]),
            json!(["a.ts", 3, 5]),
            json!(["b.ts", 2, 13])
        ]
    );
    // Without an exact use, the first page has the possible ones.
    let only = uses(38, 1, 0).await?;
    assert_eq!(only["answer"]["badge"], "syntactic", "{only}");
    assert_eq!(only["answer"]["targets"][0]["path"], "b.ts");
    assert_eq!(only["incomplete"], true);
    // A parameter has no uses elsewhere.
    let own = uses(12, 2, 0).await?;
    assert_eq!(
        (&own["answer"]["truncated"], &own["incomplete"]),
        (&json!(false), &json!(false))
    );
    nav.api.shutdown().await;
    Ok(())
}

#[tokio::test]
async fn a_go_package_name_leads_to_its_import_and_keeps_its_uses() -> Result<()> {
    let f = Fixture::new(&[
        (
            "main.go",
            "package main\n\nimport \"example.org/a/store\"\n\nvar _ = store.New()\n",
        ),
        ("store/a.go", "package store\n"),
        (
            "store/b.go",
            "package store\n\nfunc New() int { return 1 }\n",
        ),
        ("go.mod", "module example.org/a\n"),
    ]);
    let store = "scip-go gomod example.org/a 1 `example.org/a/store`/";
    let clause = |path| doc(path, vec![record(store, true, &[0, 8, 13])]);
    let main = doc("main.go", vec![record(store, false, &[4, 8, 13])]);
    let mut docs = [main, clause("store/a.go"), clause("store/b.go")];
    docs[1].symbols = vec![wire::Symbol {
        symbol: store.into(),
        display_name: "store".into(),
        documentation: vec!["Package store keeps things.".into()],
        ..Default::default()
    }];
    let nav = Navigation::attach(&f, &docs, None, &[]).await?;
    let page = nav.refreshed("head").await?;
    let point = nav.point("head", "definition", 5, 9).await?;
    for answer in [&link(&page, 5, 9)["answer"], &point["answer"]] {
        assert_eq!(
            (&answer["kind"], &answer["target"]["line"]),
            (&json!("jump"), &json!(3))
        );
    }
    let doc = link(&page, 5, 9)["doc"].as_u64().unwrap() as usize;
    assert_eq!(page["docs"][doc], "Package store keeps things.");
    let uses = nav.point("head", "references", 5, 9).await?;
    assert_eq!(uses["answer"]["badge"], "scip_uses");
    assert_eq!(uses["answer"]["targets"].as_array().unwrap().len(), 1);
    nav.api.shutdown().await;
    Ok(())
}

#[tokio::test]
async fn a_comment_the_index_lacks_comes_from_the_parser() -> Result<()> {
    let f = Fixture::new(&[(
        "a.rs",
        "/// From the source.\nfn one() {}\n/// Not this.\nfn two() {}\nfn main() { one(); two() }\n",
    )]);
    let [one, two] = ["one", "two"].map(|n| format!("rust-analyzer cargo a 1 {n}()."));
    let mut a = doc(
        "a.rs",
        vec![
            record(&one, true, &[1, 3, 6]),
            record(&two, true, &[3, 3, 6]),
            record(&one, false, &[4, 12, 15]),
            record(&two, false, &[4, 19, 22]),
        ],
    );
    let described = wire::Symbol {
        symbol: two,
        documentation: vec!["From the index.".into()],
        ..Default::default()
    };
    a.symbols = vec![described];
    let nav = Navigation::attach(&f, &[a], None, &[]).await?;
    let page = nav.refreshed("head").await?;
    let shown = [13, 20]
        .map(|at| page["docs"][link(&page, 5, at)["doc"].as_u64().unwrap() as usize].clone());
    assert_eq!(shown, ["From the source.", "From the index."]);
    nav.api.shutdown().await;
    Ok(())
}

// Going up from the project, the closest node_modules with the name decides.
#[test]
fn an_installed_copy_hides_the_saved_file_only_where_the_import_reads_it() -> Result<()> {
    let manifest = |name, version| format!(r#"{{"name":"{name}","version":"{version}"}}"#);
    let f = Fixture::new(&[
        ("packages/nanoid/package.json", &manifest("nanoid", "5.1.5")),
        ("packages/nanoid/a.ts", ""),
        ("packages/nanoid/src.ts", ""),
        ("packages/scoped/package.json", &manifest("@a/b", "5.1.5")),
        ("packages/scoped/a.ts", ""),
        ("packages/app/package.json", "{}"),
    ]);
    let root = f.dir.path().canonicalize()?.join("source");
    let (link, copy, old) = ("", "5.1.5", "5.1.4");
    // The project, what is installed where, and the name and file in use.
    type Row<'a> = (&'a str, &'a [(&'a str, &'a str)], &'a str, &'a str, bool);
    let rows: [Row; 8] = [
        // npm, with an example that is installed on its own.
        (
            ".",
            &[("", link), ("examples/demo/", copy)],
            "nanoid",
            "a.ts",
            false,
        ),
        // pnpm, with the published version in the root.
        (
            "packages/app",
            &[("packages/app/", link), ("", copy)],
            "nanoid",
            "a.ts",
            false,
        ),
        (
            "packages/app",
            &[("packages/app/", copy), ("", link)],
            "nanoid",
            "a.ts",
            true,
        ),
        (".", &[("packages/app/", copy)], "nanoid", "a.ts", false),
        ("packages/app", &[("", copy)], "nanoid", "a.ts", true),
        ("packages/app", &[("", copy)], "@a/b", "a.ts", true),
        // The import cannot have read these from the copy.
        ("packages/app", &[("", old)], "nanoid", "a.ts", false),
        ("packages/app", &[("", copy)], "nanoid", "src.ts", false),
    ];
    for (project, places, name, file, hidden) in rows {
        for (place, version) in places {
            let at = root.join(place).join("node_modules").join(name);
            fs::create_dir_all(at.parent().unwrap())?;
            if *version == link {
                std::os::unix::fs::symlink(root.join("packages/nanoid"), at)?;
                continue;
            }
            fs::create_dir(&at)?;
            fs::write(at.join("package.json"), manifest(name, version))?;
            fs::write(at.join("a.ts"), "")?;
        }
        let packages = packages::Directories::new(&f.reader, &f.snapshot, &root, project)?;
        let symbol = format!("scip-typescript npm {name} 5.1.5 `{file}`/pick().");
        let found = packages.file(&f.snapshot, &symbol, &format!("{file}/"));
        assert_eq!(
            found.is_none(),
            hidden,
            "{project} {places:?} {name} {file}"
        );
        for (place, _) in places {
            fs::remove_dir_all(root.join(place).join("node_modules"))?;
        }
    }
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

#[tokio::test]
async fn a_skipped_file_marks_only_the_names_it_spells() -> Result<()> {
    // skipped.ts has a line over the limit, and spells `total` and `assert`
    // but not `count` or `equal`.
    let skipped = format!(
        "export const x = total, assert;\n// {}\n",
        "x".repeat(16 << 10)
    );
    let f = Fixture::new(&[
        (
            "use.ts",
            "import { count, total } from \"./shop\";\ncount(); total();\nimport * as assert from \"assert\";\nassert.equal();\n",
        ),
        (
            "shop.ts",
            "export function count() {}\nexport function total() {}\n",
        ),
        ("skipped.ts", &skipped),
    ]);
    let main = doc("use.ts", vec![record("local 0", true, &[0, 0, 6])]);
    let nav = Navigation::attach(&f, &[main], None, &[]).await?;
    let page = nav.refreshed("head").await?;
    assert_eq!(page["incomplete"], false, "{page}");
    let (count, total) = (link(&page, 2, 1), link(&page, 2, 10));
    assert_eq!(count["answer"]["kind"], "jump", "{count}");
    assert_eq!(count.get("incomplete"), None, "{count}");
    assert_eq!(total["incomplete"], true, "{total}");
    // `assert` may name skipped.ts as a module, so `equal` is not called
    // outside, and its answer is marked although it spells neither.
    let equal = link(&page, 4, 8);
    assert_eq!(equal["incomplete"], true, "{equal}");
    assert_ne!(equal["answer"]["kind"], "outside", "{equal}");
    for action in ["definition", "references"] {
        let count = nav.point("head", action, 2, 1).await?;
        let total = nav.point("head", action, 2, 10).await?;
        assert_eq!(count["incomplete"], action == "references", "{count}");
        assert_eq!(total["incomplete"], true, "{total}");
    }
    assert_eq!(
        nav.point("head", "definition", 2, 10).await?["answer"]["kind"],
        "matches"
    );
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
            (None, None),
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
        let named = format!("Files changed while the index was building. {name} changed.");
        assert!(error.contains(&named), "{name}: {error}");
        assert!(!path(f.dir.path(), scope, &after).exists());
        fs::write(&path_on_disk, before).unwrap();
    }
    attach(&f.snapshot, &capture()).unwrap();
    let open = || Database::open(f.dir.path(), scope, &f.snapshot, None).unwrap();
    let cached = open();
    assert!(cached.reusable(scope, &f.snapshot));
    fs::remove_file(root.join("generated.rs")).unwrap();
    assert!(cached.changed(scope, &mut Default::default()).is_some());
    assert!(!open().reusable(scope, &f.snapshot));
}

#[test]
fn what_cargo_writes_during_a_build_is_allowed_but_then_part_of_the_index() {
    let f = Fixture::new(&[
        ("a.rs", "pick();"),
        ("Cargo.toml", "[package]"),
        (".gitignore", "Cargo.lock\ncustom/\n"),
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
    let out = root.join("custom/debug/build/fruit-1/out");
    fs::create_dir_all(&out).unwrap();
    fs::write(out.join("generated.rs"), "fn pick() {}").unwrap();
    let after = f.reader.snapshot("WORKTREE").unwrap();
    change(
        f.dir.path(),
        scope,
        &f.reader,
        &after,
        Some(&file),
        Some(&inputs),
        (None, None),
        &Default::default(),
    )
    .unwrap();
    let mut db = Database::open(f.dir.path(), scope, &after, None).unwrap();
    assert!(db.reusable(scope, &f.snapshot));
    let mut filtered = json!(f.snapshot);
    filtered["uncertain"] = json!(["a.rs"]);
    assert!(!db.reusable(scope, &serde_json::from_value(filtered).unwrap()));
    // An older index still answers, but a build request builds again.
    let format = std::mem::take(&mut db.built.as_mut().unwrap().format);
    assert!(!db.reusable(scope, &f.snapshot));
    assert_eq!(db.changed(scope, &mut Default::default()), None);
    db.built.as_mut().unwrap().format = format;
    fs::write(out.join("generated.rs"), "fn choose() {}").unwrap();
    let reason = db.changed(scope, &mut Default::default()).unwrap();
    assert!(reason.contains("fruit-1/out/generated.rs"), "{reason}");
    fs::remove_file(out.join("generated.rs")).unwrap();
    std::os::unix::fs::symlink("missing", out.join("generated.rs")).unwrap();
    assert!(!db.reusable(scope, &f.snapshot));
    fs::remove_dir_all(root.join("custom")).unwrap();
    assert!(db.reusable(scope, &f.snapshot));
    fs::write(root.join("Cargo.lock"), "updated").unwrap();
    assert!(!db.reusable(scope, &f.snapshot));
}

// rust-analyzer runs the build scripts and then loads what they wrote.
#[test]
fn generated_code_must_not_change_once_rust_analyzer_has_loaded_it() -> Result<()> {
    // A saved file can have a path like that of generated code.
    let saved = "crates/build/src/out/b.rs";
    let f = Fixture::new(&[
        ("a.rs", "pick();"),
        (saved, "one"),
        (".gitignore", "target/\nclone/\n"),
    ]);
    let root = f.dir.path().join("source");
    let scope = root.to_str().unwrap();
    let a = doc("a.rs", vec![record("local 1", true, &[0, 0, 4])]);
    let file = f.write_index(&[a], None, &[])?;
    let write = |build: &str, text: &str| -> Result<()> {
        let out = root.join(format!("target/{build}/build/fruit-1/out"));
        fs::create_dir_all(&out)?;
        Ok(fs::write(out.join("generated.rs"), text)?)
    };
    let clean = || Ok(fs::remove_dir_all(root.join("target"))?);
    let idle = || Ok(());
    type Step<'a> = &'a dyn Fn() -> Result<()>;
    let build_for = |language, scripts: Step, meanwhile: Step| {
        // Linux stamps files with the time of its last tick.
        let tick = || std::thread::sleep(std::time::Duration::from_millis(12));
        let mut inputs = Inputs::capture(&root, f.snapshot.clone(), Default::default(), language)?;
        inputs.built.resolution.environment = "recorded".into();
        scripts()?;
        tick();
        inputs.built.resolution.loaded = Some(std::time::SystemTime::now());
        tick();
        meanwhile()?;
        change(
            f.dir.path(),
            scope,
            &f.reader,
            &f.snapshot,
            Some(&file),
            Some(&inputs),
            (None, None),
            &Default::default(),
        )
    };
    let build = |scripts: Step, meanwhile: Step| build_for("rust", scripts, meanwhile);
    let open = || Database::open(f.dir.path(), scope, &f.snapshot, None).unwrap();
    // A first run of the script, then a later one with another result.
    for before in ["one", "three"] {
        build(&|| write("debug", before), &idle)?;
    }
    for first in [false, true] {
        if first {
            clean()?;
        }
        let error = build(&|| write("debug", "one"), &|| write("debug", "two"));
        let error = error.unwrap_err().to_string();
        assert!(error.contains("out/generated.rs changed"), "{error}");
    }
    // A script can copy a file with its time, as fs::copy does on macOS.
    let copy = || {
        write("debug", "three")?;
        let path = root.join("target/debug/build/fruit-1/out/generated.rs");
        let file = fs::File::options().append(true).open(path)?;
        Ok(file.set_modified(std::time::SystemTime::UNIX_EPOCH)?)
    };
    assert!(build(&idle, &copy).is_err());
    write("debug", "two")?;
    // Writing the same again is no change.
    build(&idle, &|| write("debug", "two"))?;
    // Another build has a directory of its own.
    build(&idle, &|| write("release", "one"))?;
    clean()?;
    build(&|| write("debug", "one"), &|| write("release", "two"))?;
    // cargo clean and a script that empties its output directory both make
    // that again. The code can be known from before or from this first run.
    let empty = || {
        fs::remove_dir_all(root.join("target/debug/build/fruit-1/out"))?;
        write("debug", "two")
    };
    let again = || clean().and_then(|()| write("debug", "two"));
    let profile = || {
        fs::remove_dir_all(root.join("target/debug"))?;
        write("debug", "two")
    };
    // Another build's directory from before says nothing about the first.
    for (remake, release) in [(&empty as Step, true), (&again, false)] {
        for first in [false, true] {
            clean()?;
            if release {
                write("release", "one")?;
            }
            if !first {
                write("debug", "one")?;
            }
            let error = build(&|| write("debug", "one"), remake).unwrap_err();
            let error = error.to_string();
            assert!(error.contains("out/generated.rs changed"), "{error}");
            // Building again is enough.
            build(&|| write("debug", "two"), &idle)?;
        }
    }
    // Known from before, whatever other builds left.
    write("release", "one")?;
    write("debug", "one")?;
    assert!(build(&idle, &profile).is_err());
    // cargo clean leaves nothing to compare, until the code returns.
    build(&idle, &clean)?;
    assert!(open().reusable(scope, &f.snapshot));
    write("debug", "one")?;
    assert!(!open().reusable(scope, &f.snapshot));
    // A clone inside the repository builds for itself.
    let out = root.join("clone/target/debug/build/fruit-1/out");
    fs::create_dir_all(&out)?;
    fs::write(out.join("generated.rs"), "one")?;
    fs::create_dir(root.join("clone/.git"))?;
    build(&idle, &idle)?;
    fs::write(out.join("generated.rs"), "two")?;
    assert!(open().reusable(scope, &f.snapshot));
    // A build script can clone code to include.
    let out = root.join("target/debug/build/fruit-1/out/repo");
    fs::create_dir_all(out.join(".git"))?;
    fs::write(out.join("pick.rs"), "pub use crate::one::pick;")?;
    build(&idle, &idle)?;
    assert!(open().reusable(scope, &f.snapshot));
    fs::write(out.join("pick.rs"), "pub use crate::two::pick;")?;
    assert!(!open().reusable(scope, &f.snapshot));
    build(&idle, &idle)?;
    // The index still answers for the tree it was built from.
    fs::write(root.join(saved), "two")?;
    assert!(open().reusable(scope, &f.snapshot));
    fs::write(root.join(saved), "one")?;
    // Generated Rust code is nothing to a project in another language.
    build_for("typescript", &idle, &|| write("debug", "four"))?;
    write("debug", "five")?;
    let all = Database::all(f.dir.path(), scope, &f.snapshot, None);
    let other = all.iter().find(|db| db.language == "typescript").unwrap();
    assert_eq!(other.changed(scope, &mut Default::default()), None);
    Ok(())
}

// Cargo has many ways to reach a package that Git ignores. rust-analyzer
// lists no documents for one outside the project. A package is left out only
// if Cargo is known not to read it, such as those of an agent's worktree.
#[tokio::test]
async fn ignored_packages_are_compared_unless_cargo_is_known_not_to_read_them() -> Result<()> {
    let package = |name: &str, more: &str| {
        format!("[package]\nname = \"{name}\"\nversion = \"0.1.0\"\n{more}\n")
    };
    let by_name = "[dependencies]\nhub = \"0.1\"";
    let patch = "[patch.crates-io]\nhub = { path = \"ROOT/copies/hub\" }";
    let vendored = "[source.crates-io]\nreplace-with = \"v\"\n[source.v]\ndirectory = \"copies\"";
    let include = "include = [\"more.toml\"]";
    let paths = "paths = [\"ROOT/copies/hub\"]";
    let others = "[workspace]\nmembers = [\"root\"]";
    let exclude = "[dependencies]\nexclude = { path = \"../copies/hub\", package = \"hub\" }";
    let windows = "[target.\"cfg(windows)\".dependencies]\nhub = { path = \"../copies/hub\" }";
    let onward = "[dependencies]\nstep = { path = \"../copies/link\" }";
    let members = "[workspace]\nmembers = [\"app\", \"copies/*\"]";
    // An optional dependency that is not used has the same name and version
    // as the patch, which is the one in the lock file.
    let twice = &format!(
        "{by_name}\nstep = {{ path = \"../copies/step\" }}\n{}",
        patch.replace("hub\" }", "root\" }")
    );
    let optional = &package(
        "step",
        "[dependencies]\nhub = { path = \"../hub\", optional = true }",
    );
    let same = &package("hub", "");
    // How app gets to hub, files beside that, and whether Cargo tells enough
    // to leave out the agent's worktree.
    type Row<'a> = (&'a str, &'a [(&'a str, &'a str)], bool);
    let elsewhere = &package("hub", "workspace = \"../../copies/root\"");
    let root = "[workspace]\nmembers = [\"../hub\"]";
    let saved = "[dependencies]\nhub = { path = \"../hub\" }";
    let inner = "[dependencies]\nhub = { path = \"../copies/step/hub\" }";
    let locked = "# This file is automatically @generated by Cargo.\n\
        # It is not intended for manual editing.\nversion = 4\n\n\
        [[package]]\nname = \"app\"\nversion = \"0.1.0\"\n";
    let excluded = "[workspace]\nexclude = [\"app\", \"copies\"]";
    let ignored = "copies/\nagents/\n/Cargo.toml\n";
    let lockfile = "[resolver]\nlockfile-path = \"ROOT/other/Cargo.lock\"";
    let rows: [Row; 21] = [
        // Without the exclude, app would be in the workspace above it.
        (
            exclude,
            &[(".gitignore", ignored), ("Cargo.toml", excluded)],
            true,
        ),
        // Cargo 1.97 reads that lock file and not the one beside app.
        ("", &[(".cargo/config.toml", lockfile)], false),
        (exclude, &[], true),
        (windows, &[], true),
        (onward, &[], true),
        (
            exclude,
            &[
                ("copies/hub/Cargo.toml", elsewhere),
                ("copies/root/Cargo.toml", root),
            ],
            true,
        ),
        ("", &[("Cargo.toml", members)], true),
        (
            twice,
            &[
                ("copies/step/Cargo.toml", optional),
                ("copies/step/src/lib.rs", ""),
                ("copies/root/Cargo.toml", same),
                ("copies/root/src/lib.rs", ""),
            ],
            false,
        ),
        // Unused for now. An edit there can change that.
        (patch, &[], false),
        ("", &[("../home/config.toml", patch)], false),
        (
            "",
            &[(".cargo/config.toml", include), (".cargo/more.toml", paths)],
            false,
        ),
        (by_name, &[(".cargo/config.toml", vendored)], false),
        // Cargo builds with hub, but does not say what hub depends on,
        // because a workspace around it does not have it.
        (
            exclude,
            &[
                ("copies/Cargo.toml", others),
                ("copies/root/Cargo.toml", same),
                ("copies/root/src/lib.rs", ""),
            ],
            false,
        ),
        // The manifest of a package that Git ignores or has, of a workspace
        // or above a package, or the lock file is a link to an ignored one.
        (
            exclude,
            &[
                ("copies/root/Cargo.toml", same),
                ("copies/hub/Cargo.toml", "-> ../root/Cargo.toml"),
            ],
            false,
        ),
        (
            saved,
            &[
                ("hub/Cargo.toml", "-> ../copies/hub/Cargo.toml"),
                ("hub/src/lib.rs", ""),
            ],
            false,
        ),
        (
            exclude,
            &[
                ("copies/hub/Cargo.toml", elsewhere),
                ("copies/step/Cargo.toml", root),
                ("copies/root/Cargo.toml", "-> ../step/Cargo.toml"),
            ],
            false,
        ),
        (
            inner,
            &[
                ("copies/step/hub/Cargo.toml", same),
                ("copies/step/hub/src/lib.rs", ""),
                ("copies/root/Cargo.toml", "[workspace]\nexclude = [\"hub\"]"),
                ("copies/step/Cargo.toml", "-> ../root/Cargo.toml"),
            ],
            false,
        ),
        (
            "",
            &[
                ("copies/root/Cargo.toml", same),
                ("copies/root/Cargo.lock", locked),
                ("app/Cargo.lock", "-> ../copies/root/Cargo.lock"),
            ],
            false,
        ),
        // The lock file is older than the manifest, missing or not there to
        // read, and the manifest is no longer one.
        (exclude, &[("app/Cargo.lock", "version = 4")], false),
        (exclude, &[("app/Cargo.lock", "")], false),
        (exclude, &[("app/Cargo.toml", "edited")], false),
    ];
    for (app, files, known) in rows {
        let f = Fixture::new(&[
            (".gitignore", "copies/\nagents/\n"),
            ("app/Cargo.toml", &package("app", app)),
            ("app/src/main.rs", "pick();"),
            ("copies/hub/Cargo.toml", &package("hub", "")),
            ("copies/hub/.cargo-checksum.json", "{\"files\":{}}"),
            ("copies/hub/src/lib.rs", ""),
            ("agents/a/app/Cargo.toml", &package("app", "")),
            ("agents/a/app/src/main.rs", ""),
        ]);
        let root = f.dir.path().canonicalize()?.join("source");
        let write = |name: &str, text: &str| -> Result<()> {
            let path = root.join(name);
            fs::create_dir_all(path.parent().unwrap())?;
            if let Some(target) = text.strip_prefix("-> ") {
                let _ = fs::remove_file(&path);
                return Ok(std::os::unix::fs::symlink(target, path)?);
            }
            Ok(fs::write(
                path,
                text.replace("ROOT", root.to_str().unwrap()),
            )?)
        };
        write("app/Cargo.toml", &package("app", app))?;
        if app == onward {
            let to_hub = "[dependencies]\nhub = { path = \"../hub\" }";
            write("copies/step/Cargo.toml", &package("step", to_hub))?;
            write("copies/step/src/lib.rs", "")?;
            std::os::unix::fs::symlink("step", root.join("copies/link"))?;
        }
        let cargo = || {
            let mut command = tokio::process::Command::new(std::env::var_os("CARGO").unwrap());
            command.current_dir(root.join("app"));
            command.env("CARGO_HOME", root.join("../home"));
            command
        };
        // A row's own app/ files come after the lock file.
        let late = |(name, _): &&(&str, &str)| name.starts_with("app/");
        for (name, text) in files.iter().filter(|file| !late(file)) {
            write(name, text)?;
        }
        let lock = cargo()
            .args(["generate-lockfile", "--offline"])
            .output()
            .await?;
        assert!(lock.status.success(), "{app} {files:?} {lock:?}");
        for (name, text) in files.iter().filter(late) {
            write(name, text)?;
        }
        let snapshot = f.reader.snapshot("WORKTREE")?;
        let lock = fs::read(root.join("app/Cargo.lock")).ok();
        let packages = crate::indexing::cargo::packages(cargo).await;
        assert_eq!(packages.complete, known, "{app} {files:?}");
        // A workspace is not a package, and has no code to compare.
        assert!(!packages.directories.contains(&root));
        assert_eq!(fs::read(root.join("app/Cargo.lock")).ok(), lock);
        let main = doc("app/src/main.rs", vec![record("local 1", true, &[0, 0, 4])]);
        let file = f.write_index(&[main], None, &[])?;
        let scope = root.to_str().unwrap();
        let build = |during: &dyn Fn()| {
            let mut inputs = Inputs::capture(&root, snapshot.clone(), Default::default(), "rust")?;
            assert!(inputs.built.resolution.cargo.asked);
            inputs.built.resolution.cargo = packages.clone();
            during();
            change(
                f.dir.path(),
                scope,
                &f.reader,
                &snapshot,
                Some(&file),
                Some(&inputs),
                (None, None),
                &Default::default(),
            )
        };
        build(&|| {})?;
        let db = Database::open(f.dir.path(), scope, &snapshot, None).unwrap();
        // The code there counts too where Cargo says that it is a dependency.
        let code = if known { "copies/hub/src/lib.rs" } else { "" };
        let manifests = ["hub", "step", "root"].map(|d| format!("copies/{d}/Cargo.toml"));
        let read = manifests.iter().map(|name| &**name);
        let top = files.iter().any(|(_, text)| *text == ignored);
        let top = if top { "Cargo.toml" } else { "" };
        for name in read.chain([code, top, "copies/root/Cargo.lock"]) {
            if !root.join(name).is_file() || root.join(name).is_symlink() {
                continue;
            }
            let before = fs::read(root.join(name))?;
            let edit = || fs::write(root.join(name), "# edited").unwrap();
            let error = build(&edit).unwrap_err().to_string();
            assert!(error.contains(&format!("{name} changed")), "{error}");
            let reason = db.changed(scope, &mut Default::default());
            assert!(reason.unwrap().contains(name), "{app} {files:?}");
            fs::write(root.join(name), before)?;
        }
        fs::write(root.join("agents/a/app/Cargo.toml"), "[package]")?;
        assert_eq!(db.reusable(scope, &snapshot), known, "{app} {files:?}");
        fs::remove_dir_all(root.join("agents"))?;
        assert_eq!(db.reusable(scope, &snapshot), known);
    }
    Ok(())
}

// As for a crate with its fuzz targets in fuzz/, a workspace of its own.
// rust-analyzer lists documents for the project alone.
#[test]
fn ignored_sources_count_for_a_package_without_documents() -> Result<()> {
    let f = Fixture::new(&[
        (".gitignore", "made.rs\ntarget/\n"),
        ("Cargo.toml", "[package]"),
        ("made.rs", ""),
        ("fuzz/Cargo.toml", "[package]"),
        ("fuzz/main.rs", "pick();"),
        ("fuzz/made.rs", ""),
        ("all/Cargo.toml", "[workspace]"),
        ("all/made.rs", ""),
        ("target/debug/build/fruit-1/out/made.rs", ""),
    ]);
    let root = f.dir.path().canonicalize()?.join("source");
    let scope = root.to_str().unwrap();
    let edit = |name: &str| fs::write(root.join(name), "edited");
    let mut inputs = Inputs::capture(&root, f.snapshot.clone(), Default::default(), "rust")?;
    let cargo = &mut inputs.built.resolution.cargo;
    assert!(cargo.asked);
    cargo.directories = [root.clone(), root.join("fuzz")].into();
    cargo.workspaces = [root.join("all")].into();
    edit("target/debug/build/fruit-1/out/made.rs")?;
    let main = doc("fuzz/main.rs", vec![record("local 1", true, &[0, 0, 4])]);
    change(
        f.dir.path(),
        scope,
        &f.reader,
        &f.snapshot,
        Some(&f.write_index(&[main], None, &[])?),
        Some(&inputs),
        (None, None),
        &Default::default(),
    )?;
    let db = Database::open(f.dir.path(), scope, &f.snapshot, None).unwrap();
    // The project's own files are listed if they are used.
    edit("fuzz/made.rs")?;
    edit("all/made.rs")?;
    assert_eq!(db.changed(scope, &mut Default::default()), None);
    edit("made.rs")?;
    assert!(db.changed(scope, &mut Default::default()).is_some());
    Ok(())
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

#[tokio::test]
async fn shallow_attachment_explains_the_worktree_alternative() -> Result<()> {
    let f = Fixture::new(&[("a.rs", "fn add() {}")]);
    let root = f.dir.path().canonicalize()?.join("source");
    let git = git_at(&root);
    git(&["init", "-q", "-b", "main"]);
    git(&["add", "."]);
    git(&["commit", "-qm", "start"]);
    fs::copy(root.join(".git/refs/heads/main"), root.join(".git/shallow"))?;
    let docs = [doc("a.rs", vec![record("local 1", true, &[0, 3, 6])])];
    let index = f.write_index(&docs, None, &[])?;
    let api = crate::Api::open(f.dir.path(), 0, "a".repeat(64)).await?;
    let attach = |at: &str| {
        api.change_index(
            root.to_str().unwrap().into(),
            at.into(),
            Some(index.clone()),
            (None, None),
        )
    };
    assert_eq!(attach("HEAD").await?["documents"], 1);
    let message = attach("HEAD~1").await.unwrap_err().to_string();
    for part in ["shallow", "WORKTREE", "HEAD~1", "--deepen"] {
        assert!(message.contains(part), "{message}");
    }
    assert_eq!(attach("WORKTREE").await?["documents"], 1);
    Ok(())
}

#[test]
fn a_commit_during_a_build_matters_only_if_the_code_differs() -> Result<()> {
    let rust = [
        "new.rs",
        ".cargo/config.toml",
        ".cargo/config",
        "sub/rust-toolchain.toml",
        "rust-toolchain",
    ];
    for (language, added) in [("rust", &rust[..]), ("typescript", &["new.ts"])] {
        let f = Fixture::new(&[("a.rs", "one"), ("b.rs", "b"), ("sub/c.rs", "")]);
        fs::create_dir(f.dir.path().join("source/.cargo"))?;
        let root = f.dir.path().join("source");
        let scope = root.to_str().unwrap();
        let git = git_at(&root);
        git(&["init", "-q", "-b", "main"]);
        git(&["add", "."]);
        git(&["commit", "-qm", "start"]);
        let docs = [doc("b.rs", vec![record("local 1", true, &[0, 0, 1])])];
        let index = f.write_index(&docs, None, &[])?;
        let capture = || {
            let saved = f.reader.snapshot("WORKTREE")?;
            Inputs::capture(&root, saved, Default::default(), language)
        };
        let attach = |inputs: Inputs| -> Result<Snapshot> {
            let now = f.reader.snapshot("WORKTREE")?;
            let (dir, none) = (f.dir.path(), (None, None));
            let settings = Default::default();
            let (file, inputs) = (Some(&*index), Some(&inputs));
            change(dir, scope, &f.reader, &now, file, inputs, none, &settings)?;
            Ok(now)
        };
        let answers = |at: &str| -> Result<bool> {
            let snapshot = f.reader.snapshot(at)?;
            Ok(Database::open(f.dir.path(), scope, &snapshot, None).is_some())
        };

        // The commit has what was staged, and the working tree more than that.
        fs::write(root.join("a.rs"), "two")?;
        git(&["add", "."]);
        fs::write(root.join("a.rs"), "three")?;
        let inputs = capture()?;
        git(&["commit", "-qm", "staged"]);
        attach(inputs)?;
        assert_eq!((answers("HEAD")?, answers("WORKTREE")?), (false, true));

        fs::write(root.join("a.rs"), "four")?;
        let inputs = capture()?;
        git(&["commit", "-qam", "all"]);
        let now = attach(inputs)?;
        assert!(answers("HEAD")?);
        // The clean-up finds the commit that is checked out in its name.
        assert!(path(f.dir.path(), scope, &now).exists());

        for new in added {
            let inputs = capture()?;
            fs::write(root.join(new), "new")?;
            git(&["add", "."]);
            git(&["commit", "-qm", "another file"]);
            let Err(error) = attach(inputs) else {
                panic!("{new}");
            };
            let error = error.to_string();
            assert!(error.contains(&format!("{new} was added")), "{error}");
            assert!(!answers("HEAD")?);
        }
    }
    Ok(())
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
        (None, None),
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
        let error = result.unwrap_err().to_string();
        assert!(
            error.contains("exports.rs was touched or replaced"),
            "{error}"
        );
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
            (None, None),
            &Default::default(),
        )
        .unwrap_err();
        assert!(error.to_string().contains(input), "{error}");
    }
}

// TypeScript lists a file by the first path it finds, which can lead through
// a link to a directory. vite has such a link among its tracked files.
#[test]
fn sources_read_through_links_are_compared_where_they_are() -> Result<()> {
    let f = Fixture::new(&[
        ("main.ts", "pick();"),
        ("packages/lib/a.ts", "a"),
        ("generated/b.ts", "b"),
        (".gitignore", "generated\nredirect\n"),
    ]);
    let root = f.dir.path().join("source");
    fs::create_dir_all(f.dir.path().join("outside/packages/lib"))?;
    fs::write(f.dir.path().join("outside/packages/lib/a.ts"), "other")?;
    fs::create_dir(f.dir.path().join("outside/child"))?;
    // On disk this makes linked/hop lead to outside/packages.
    std::os::unix::fs::symlink("../outside/child", root.join("redirect"))?;
    fs::write(f.dir.path().join("outside/c.ts"), "c")?;
    fs::create_dir(root.join("linked"))?;
    for (link, target) in [
        ("lib", "../packages/lib"),
        ("made", "../generated"),
        ("outside", "../../outside"),
        ("hop", "../redirect/../packages"),
    ] {
        std::os::unix::fs::symlink(target, root.join("linked").join(link))?;
    }
    let saved = f.reader.snapshot("WORKTREE")?;
    let scope = root.to_str().unwrap();
    let attach_at = |saved: &Snapshot, path: &str, during: &dyn Fn()| {
        let main = doc("main.ts", vec![record("local 1", true, &[0, 0, 4])]);
        let file = f.write_index(&[main, doc(path, vec![])], None, &[])?;
        let mut inputs = Inputs::capture(&root, saved.clone(), Default::default(), "typescript")?;
        inputs.built.resolution.environment = "recorded".into();
        during();
        let now = f.reader.snapshot("WORKTREE")?;
        let inputs = Some(&inputs);
        let to = (f.dir.path(), scope, &f.reader, &now);
        let settings = Default::default();
        change(
            to.0,
            to.1,
            to.2,
            to.3,
            Some(&file),
            inputs,
            (None, None),
            &settings,
        )
    };
    let attach = |path: &str, during: &dyn Fn()| attach_at(&saved, path, during);
    for (path, real) in [
        ("linked/lib/a.ts", "packages/lib/a.ts"),
        ("linked/made/b.ts", "generated/b.ts"),
    ] {
        let result = attach(path, &|| {})?;
        let skipped = result["skipped_files"][0].as_str().unwrap();
        assert!(skipped.starts_with(path), "{result}");
        let before = fs::read(root.join(real))?;
        let edit = || fs::write(root.join(real), "edited").unwrap();
        let error = attach(path, &edit).unwrap_err().to_string();
        assert!(error.contains(&format!("{real} changed")), "{error}");
        fs::write(root.join(real), before)?;
    }
    // The indexes above are still there. The one through generated/ ends
    // with the file it was computed from.
    let db = Database::open(f.dir.path(), scope, &saved, None).unwrap();
    fs::write(root.join("generated/b.ts"), "later")?;
    let reason = db.changed(scope, &mut Default::default()).unwrap();
    assert!(reason.contains("generated/b.ts"), "{reason}");
    // Nothing recorded can show whether these stayed the same.
    for path in ["linked/outside/c.ts", "linked/hop/lib/a.ts", "missing.ts"] {
        let error = attach(path, &|| {}).unwrap_err().to_string();
        assert!(
            error.contains(&format!("Cannot check that {path}")),
            "{error}"
        );
        assert!(!error.contains("Files changed"), "{error}");
    }
    // A link to a single file can also be the name that the indexer lists.
    let link = "linked/one.ts";
    let outside = f.dir.path().join("outside/c.ts");
    std::os::unix::fs::symlink("../../outside/c.ts", root.join(link))?;
    let saved = f.reader.snapshot("WORKTREE")?;
    let edit = || fs::write(&outside, "edited").unwrap();
    let error = attach_at(&saved, link, &edit).unwrap_err().to_string();
    assert!(error.contains("linked/one.ts changed"), "{error}");
    attach_at(&saved, link, &|| {})?;
    let db = Database::open(f.dir.path(), scope, &saved, None).unwrap();
    assert!(db.changed(scope, &mut Default::default()).is_none());
    // A branch can be called topic.ts.
    fs::create_dir(root.join(".git"))?;
    fs::write(root.join(".git/topic.ts"), "")?;
    assert!(db.reusable(scope, &saved));
    fs::remove_dir_all(root.join(".git"))?;
    fs::write(&outside, "later")?;
    assert!(db.changed(scope, &mut Default::default()).is_some());
    fs::remove_file(root.join(link))?;
    let add = || fs::write(root.join("generated/new\n.ts"), "new").unwrap();
    let error = attach("generated/new\n.ts", &add).unwrap_err().to_string();
    assert!(error.contains("generated/new .ts was added"), "{error}");
    Ok(())
}

fn typescript_inputs(f: &Fixture, root: &Path, project: &str, report: &Path) -> Result<Inputs> {
    let mut inputs = Inputs::capture(root, f.snapshot.clone(), Default::default(), "typescript")?;
    let resolution = &mut inputs.built.resolution;
    resolution.capture(root, &root.join(project), "typescript", &[])?;
    let script = f.dir.path().join("script.cjs");
    fs::write(&script, "")?;
    let config = ["tsconfig.json", "jsconfig.json"].map(|f| root.join(f));
    let config = config.iter().find(|f| f.is_file()).unwrap();
    // Use the same TypeScript API from make client, without downloading an indexer.
    let server = Path::new(env!("CARGO_MANIFEST_DIR"));
    let result = std::process::Command::new("node")
        .current_dir(root.join(project))
        .env("NODE_PATH", server.join("../../client/node_modules"))
        .env("RVW_CONFIGS", report)
        .env("RVW_CONFIG", config)
        .arg("--require")
        .arg(server.join("src/indexing/configs.cjs"))
        .arg(&script)
        .output()?;
    ensure!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    resolution.include(serde_json::from_slice(&fs::read(report)?)?);
    Ok(inputs)
}

#[test]
fn a_key_is_found_in_the_members_of_a_union_that_have_it() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let source = "type A = { once: number }; type B = { once: string };\n\
        declare function on(options?: boolean | A): void;\ndeclare function any(o: 1 | A | B): void;\n\
        on({ once: 1 }); any({ once: 1 }); on({ other: 1 });\n";
    fs::write(dir.path().join("a.ts"), source)?;
    fs::write(dir.path().join("tsconfig.json"), "{}")?;
    // What scip-typescript 0.6.2 asks the compiler.
    let script = r#"const ts = require("typescript");
const program = ts.createProgram(["a.ts"], { noLib: true, strict: true });
const checker = program.getTypeChecker();
(function visit(node) {
  if (ts.isPropertyAssignment(node)) {
    const type = checker.getContextualType(node.parent).getNonNullableType();
    console.log((type.getProperty(node.name.text)?.getDeclarations() ?? []).map((d) => d.pos).join());
  }
  ts.forEachChild(node, visit);
})(program.getSourceFile("a.ts"));"#;
    fs::write(dir.path().join("script.cjs"), script)?;
    let server = Path::new(env!("CARGO_MANIFEST_DIR"));
    let result = std::process::Command::new("node")
        .current_dir(&dir)
        .env("NODE_PATH", server.join("../../client/node_modules"))
        .env("RVW_CONFIGS", dir.path().join("report"))
        .env("RVW_CONFIG", dir.path().join("tsconfig.json"))
        .arg("--require")
        .arg(server.join("src/indexing/configs.cjs"))
        .arg(dir.path().join("script.cjs"))
        .output()?;
    let printed = String::from_utf8(result.stdout)? + &String::from_utf8(result.stderr)?;
    assert_eq!(printed, "10\n10,37\n\n");
    Ok(())
}

#[tokio::test]
async fn files_with_a_typescript_configuration_of_their_own_need_an_index_built_with_it()
-> Result<()> {
    let config = r#"{"compilerOptions":{"composite":true}}"#;
    let f = Fixture::new(&[
        (
            "tsconfig.json",
            r#"{"include":["*","*/*"],"references":[{"path":"linked"},{"path":"both"},{"path":"broken"},{"path":"nested/tsconfig.build.json"},
                {"path":"twice/tsconfig.build.json"},{"path":"twice"},{"path":"mixed/jsconfig.json"},{"path":"js/jsconfig.json"},{"path":"split"},
                {"path":"order/tsconfig.node.json"},{"path":"order"}]}"#,
        ),
        ("main.ts", "find()\n"),
        ("nested/tsconfig.json", config),
        ("nested/tsconfig.build.json", config),
        ("nested/a.ts", "export function find() {}\nfind()\n"),
        // The indexer takes this one first, with a file of the next.
        (
            "linked/tsconfig.json",
            r#"{"include":[".","../both/a.ts"]}"#,
        ),
        ("linked/a.ts", "find()\n"),
        (
            "both/tsconfig.json",
            r#"{"compilerOptions":{"composite":true},"include":["b.ts"],"references":[{"path":"."}]}"#,
        ),
        ("both/a.ts", "find()\n"),
        ("both/b.ts", "find()\n"),
        (
            "broken/tsconfig.json",
            r#"{"compilerOptions":{"module":"none such"}}"#,
        ),
        ("broken/a.ts", "find()\n"),
        ("twice/tsconfig.build.json", config),
        (
            "twice/tsconfig.json",
            r#"{"references":[{"path":"tsconfig.build.json"}]}"#,
        ),
        ("twice/a.ts", "find()\n"),
        ("mixed/tsconfig.json", config),
        ("mixed/jsconfig.json", config),
        ("mixed/a.ts", "find()\n"),
        ("js/jsconfig.json", config),
        ("js/a.ts", "find()\n"),
        ("loose/jsconfig.json", config),
        ("loose/a.ts", "find()\n"),
        (
            "split/tsconfig.json",
            r#"{"files":[],"references":[{"path":"tsconfig.app.json"}]}"#,
        ),
        ("split/tsconfig.app.json", config),
        ("split/a.ts", "find()\n"),
        ("split/test/tsconfig.json", "{}"),
        ("split/test/a.ts", "find()\n"),
        // An editor takes the first that the closest one references.
        (
            "order/tsconfig.json",
            r#"{"files":[],"references":[{"path":"../broken"},{"path":"tsconfig.app.json"},{"path":"tsconfig.node.json"}]}"#,
        ),
        ("order/tsconfig.app.json", config),
        ("order/tsconfig.node.json", config),
        ("order/a.ts", "find()\n"),
        ("plain/a.ts", "find()\n"),
    ]);
    let dir = f.dir.path().canonicalize()?;
    let root = dir.join("source");
    let scope = root.to_str().unwrap();
    let key = "scip-typescript npm example 1.0 nested/`a.ts`/find().";
    let used = |path: &str| doc(path, vec![record(key, false, &[0, 0, 4])]);
    let docs = [
        used("main.ts"),
        used("linked/a.ts"),
        used("both/a.ts"),
        used("both/b.ts"),
        used("broken/a.ts"),
        used("twice/a.ts"),
        used("mixed/a.ts"),
        used("js/a.ts"),
        used("loose/a.ts"),
        used("split/a.ts"),
        used("order/a.ts"),
        doc(
            "nested/a.ts",
            vec![
                record(key, true, &[0, 16, 20]),
                record(key, false, &[1, 0, 4]),
            ],
        ),
    ];
    let file = f.write_index(&docs, Some("scip-typescript"), &[])?;
    let inputs = typescript_inputs(&f, &root, "", &dir.join("inputs"))?;
    // Files of a configuration that was not used need no mention.
    let elsewhere = ["both/a.ts", "order/a.ts", "twice/a.ts"].map(|p| root.join(p));
    assert_eq!(inputs.built.resolution.elsewhere, elsewhere.into());
    let api = crate::Api::open(&dir, 0, "a".repeat(64)).await?;
    api.attach_built(scope.into(), file, inputs).await?;
    let all = Database::all(&dir, scope, &f.snapshot, None);
    for path in [
        "main.ts",
        "linked/a.ts",
        "both/b.ts",
        "js/a.ts",
        "split/a.ts",
    ] {
        assert!(all[0].covers(path), "{path}");
    }
    for directory in [
        "both", "nested", "broken", "twice", "mixed", "loose", "order",
    ] {
        assert!(!all[0].covers(&format!("{directory}/a.ts")), "{directory}");
    }
    // So the nested project is due.
    assert_eq!(["nested", "both"].map(|d| all[0].holds(d)), [0, 1]);
    // An index of both would not hold both/a.ts either, nor one of split
    // its tests.
    let rows = api.snapshot_indexes(scope, &f.snapshot);
    assert!(rows.iter().any(|r| r["state"] == "attached"), "{rows:?}");
    assert!(rows.iter().all(|r| r["partly_covered"].is_null()));
    let shot = api.explore(json!({"repo":root})).await?;
    let mut nav = Navigation {
        api,
        exploration: shot["exploration_id"].clone(),
        path: "main.ts".into(),
    };
    // The jump into the nested project was resolved with main.ts's options.
    nav.refreshed("head").await?;
    let call = nav.point("head", "definition", 1, 1).await?;
    assert_eq!(call["answer"]["badge"], "scip", "{call}");
    assert_eq!(call["answer"]["target"]["path"], "nested/a.ts");
    // The second pane calls a skipped file too large to index.
    assert!(call["answer"]["target"]["skipped"].is_null(), "{call}");
    let uses = nav.point("head", "references", 1, 1).await?;
    let targets = uses["answer"]["targets"].as_array().unwrap();
    assert_eq!(targets.len(), 5, "{uses}");
    assert!(targets.iter().all(|t| t["path"] != "nested/a.ts"));
    nav.path = "nested/a.ts".into();
    assert_eq!(nav.refreshed("head").await?["scip"], false);
    // Built in plain, with the configuration above but not its references.
    let below = typescript_inputs(&f, &root, "plain", &dir.join("inputs"))?;
    let configs = Configs::new(&f.snapshot);
    let plain = &mut Database::all(&dir, scope, &f.snapshot, None)[0];
    let built = plain.built.as_mut().unwrap();
    built.project = "plain".into();
    built.resolution = below.built.resolution;
    plain.yield_files(scope, &configs);
    let answers = ["main.ts", "linked/a.ts"].map(|p| plain.covers(p));
    assert_eq!(answers, [true, false]);
    // An index from before this was recorded cannot tell.
    let old = &mut Database::all(&dir, scope, &f.snapshot, None)[0];
    old.built.as_mut().unwrap().resolution.configured = None;
    old.yield_files(scope, &configs);
    let reason = old.changed(scope, &mut Default::default()).unwrap();
    assert!(reason.contains("nested TypeScript"), "{reason}");
    // The indexer gets options that extend a jsconfig.json at the root, and
    // references are not inherited.
    fs::rename(root.join("tsconfig.json"), root.join("jsconfig.json"))?;
    let inputs = typescript_inputs(&f, &root, "", &dir.join("inputs"))?;
    assert_eq!(inputs.built.resolution.configured, Some([root].into()));
    nav.api.shutdown().await;
    Ok(())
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
    let report = dir.join("inputs");
    let capture = || typescript_inputs(&f, &root, "", &report);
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
    assert_eq!(
        legacy.changed(scope, &mut Default::default()).unwrap(),
        "Index out of date. It has no record of the dependencies it was built with."
    );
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
    assert!(
        db.changed(scope, &mut Default::default())
            .unwrap()
            .contains("base.json")
    );
    let opened = nav.api.explore(json!({"path":root})).await?;
    assert_eq!(opened["navigation"][0]["attached"], false, "{opened}");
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
        resolution.capture(&root, &root, "go", &[("GOFLAGS".into(), tag.into())])?;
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
    // A page keeps showing this tree.
    api.explore(json!({"path":root})).await?;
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
    replacement
        .built
        .resolution
        .capture(&root, &root, "go", &[])?;
    replacement.built.resolution.settings = json!({"GOFLAGS":""});
    assert!(transfer.cancel());
    let error = restarted
        .attach_built(scope.into(), data.join("prebuilt.scip"), replacement)
        .await
        .unwrap_err();
    assert!(error.to_string().contains("cancelled"), "{error}");
    check(&restarted).await?;
    let detached = restarted
        .change_index(scope.into(), "WORKTREE".into(), None, (None, None))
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
            (None, None),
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
fn an_index_that_cannot_be_deleted_is_logged_once() -> Result<()> {
    let data = tempfile::tempdir()?;
    // Nobody can delete a directory as a file, not even root.
    let stuck = data.path().join("stuck.sqlite");
    fs::create_dir(&stuck)?;
    let gone = data.path().join("gone.sqlite");
    let news = [&stuck, &stuck, &gone].map(|path| unused::remove(data.path(), path));
    assert_eq!(news, [true, false, false]);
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
        .change_index(repo.into(), "WORKTREE".into(), Some(file), (None, None))
        .await?;
    let page = nav.refreshed("head").await?;
    assert_ne!(page["attachment"], before["attachment"]);
    assert_eq!(page["scip"], true);
    let exact = nav.point("head", "references", 2, 1).await?;
    assert_eq!(exact["answer"]["badge"], "scip_uses", "{exact}");
    let rows = exact["answer"]["targets"].as_array().unwrap();
    assert_eq!(rows.len(), 64);
    assert_eq!(rows[1]["path"], "client.py");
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
        4,
        "{tail}"
    );
    assert_eq!(tail["answer"]["truncated"], true);
    let rest = more(68).await?;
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
        .change_index(repo.into(), "WORKTREE".into(), None, (Some("python"), None))
        .await?;
    assert_eq!(nav.refreshed("head").await?["scip"], true);
    assert_eq!(
        nav.point("head", "definition", 1, 1).await?["answer"]["target"]["path"],
        "main.ts"
    );
    nav.api.shutdown().await;
    Ok(())
}

/// A build can compile the same file with other features inside.
#[tokio::test]
async fn an_inner_index_answers_for_names_the_outer_one_lacks() -> Result<()> {
    // More than a page of uses that both hold.
    let many = format!("one two three four\n{}\n", "one ".repeat(70));
    let f = Fixture::new(&[
        ("main.ts", "one\n"),
        ("web/a.ts", &many),
        ("web/b.ts", "two three four\n"),
    ]);
    let key = |name: &str| format!("test npm example 1.0 {name}().");
    let own = |name: &str, definition, range: &[i32]| record(&key(name), definition, range);
    let ones = || (0..70).map(|i| own("one", false, &[1, i * 4, i * 4 + 3]));
    let mut shared = vec![
        own("one", false, &[0, 0, 3]),
        record("test npm other 1.0 two().", false, &[0, 4, 7]),
        own("four", true, &[0, 14, 18]),
    ];
    shared.extend(ones());
    let docs = [
        doc("main.ts", vec![own("one", true, &[0, 0, 3])]),
        // It knows two only as from elsewhere, and nothing about three.
        doc("web/a.ts", shared),
    ];
    let mut nav = Navigation::attach(&f, &docs, None, &["test npm other 1.0 two()."]).await?;
    let root = f.dir.path().canonicalize()?.join("source");
    let mut inputs = Inputs::capture(&root, f.snapshot.clone(), Default::default(), "typescript")?;
    inputs.built.project = "web".into();
    inputs.built.automatic = true;
    let resolution = &mut inputs.built.resolution;
    resolution.capture(&root, &root, "typescript", &[])?;
    // The project has a package name of its own.
    let four = "test npm web 1.0 four().";
    let mut shared = vec![
        own("one", false, &[0, 0, 3]),
        own("two", false, &[0, 4, 7]),
        own("three", false, &[0, 8, 13]),
        record(four, true, &[0, 14, 18]),
    ];
    shared.extend(ones());
    let docs = [
        doc("a.ts", shared),
        doc(
            "b.ts",
            vec![
                own("two", true, &[0, 0, 3]),
                own("three", true, &[0, 4, 9]),
                record(four, false, &[0, 10, 14]),
            ],
        ),
    ];
    let file = f.write_index(&docs, Some("scip-typescript"), &[])?;
    nav.api
        .attach_built(root.to_str().unwrap().into(), file, inputs)
        .await?;
    nav.path = "web/a.ts".into();
    let page = nav.refreshed("head").await?;
    let targets = [(1, "main.ts"), (5, "web/b.ts"), (9, "web/b.ts")];
    for (column, target) in targets {
        let point = nav.point("head", "definition", 1, column).await?;
        for answer in [&link(&page, 1, column)["answer"], &point["answer"]] {
            assert_eq!(answer["badge"], "scip", "{column}: {answer}");
            assert_eq!(answer["target"]["path"], target, "{column}: {answer}");
        }
    }
    // From any use, each place is there once, over all pages.
    let ones = (0..70).map(|i| ("web/a.ts", 2, i * 4 + 1));
    let ones = ones.chain([("web/a.ts", 1, 1)]);
    let lists = [
        (("main.ts", 1, 1), ones.collect::<Vec<_>>()),
        (("web/b.ts", 1, 1), vec![("web/a.ts", 1, 5)]),
        (("web/b.ts", 1, 5), vec![("web/a.ts", 1, 9)]),
        (("web/a.ts", 1, 15), vec![("web/b.ts", 1, 11)]),
    ];
    for (definition, mut places) in lists {
        places.sort_unstable();
        for (path, line, column) in places.iter().rev().take(2).chain([&definition]) {
            nav.path = (*path).into();
            let mut found = vec![];
            loop {
                let input = json!({"action":"references","side":"head","line":line,"column":column,"offset":found.len()});
                let answer = nav.read("navigation", input).await?["answer"].take();
                for t in answer["targets"].as_array().unwrap() {
                    let number = |v: &Value| v.as_u64().unwrap() as i32;
                    let place = (number(&t["line"]), number(&t["columns"][0]));
                    found.push((t["path"].as_str().unwrap().to_owned(), place.0, place.1));
                }
                if answer["truncated"] != true {
                    break;
                }
            }
            found.sort_unstable();
            let found: Vec<_> = found.iter().map(|(p, l, c)| (&**p, *l, *c)).collect();
            assert_eq!(found, places, "{path}:{line}:{column}");
        }
    }
    nav.api.shutdown().await;
    Ok(())
}

#[tokio::test]
async fn the_index_built_closest_around_a_file_answers_for_it() -> Result<()> {
    let source = "find()\nmake()\nimport { build as make } from \"./b\";\n";
    let f = Fixture::new(&[
        ("main.ts", "export function find() {}\nfind()\n"),
        ("web/a.ts", source),
        ("web/b.ts", "export function build() {}\n"),
        ("web-old/b.ts", "find()\n"),
    ]);
    let key = "test npm example 1.0 find().";
    let used = |path: &str| doc(path, vec![record(key, false, &[0, 0, 4])]);
    let main = |path: &str| {
        let at = [
            record(key, true, &[0, 16, 20]),
            record(key, false, &[1, 0, 4]),
        ];
        doc(path, at.into())
    };
    let docs = [main("main.ts"), used("web/a.ts"), used("web-old/b.ts")];
    let mut nav = Navigation::attach(&f, &docs, None, &[]).await?;
    let root = f.dir.path().canonicalize()?.join("source");
    let mut inputs = Inputs::capture(&root, f.snapshot.clone(), Default::default(), "typescript")?;
    inputs
        .built
        .resolution
        .capture(&root, &root, "typescript", &[])?;
    inputs.built.project = "web".into();
    // Paths start at the project. One leaves the repository.
    let mut a = used("a.ts");
    a.text = source.into();
    let build = "scip-typescript npm web 1 `b.ts`/build().";
    let made = "scip-typescript npm web 1 `a.ts`/make.";
    a.occurrences.push(record(build, false, &[1, 0, 4]));
    a.occurrences.push(record(made, true, &[2, 18, 22]));
    let docs = [a, main("../main.ts"), used("../../a.ts")];
    let file = f.write_index(&docs, Some("scip-typescript"), &[])?;
    let scope = root.to_str().unwrap();
    let report = nav.api.attach_built(scope.into(), file, inputs).await?;
    assert_eq!(report["project"], "web");
    assert_eq!(report["documents"], 2);
    assert_eq!(
        report["skipped_files"],
        json!(["../../a.ts: outside the repository"])
    );
    let owners = |snapshot| {
        let all = Database::all(&nav.api.directory, scope, snapshot, None);
        let all: Vec<_> = all.iter().collect();
        ["main.ts", "web/a.ts", "web-old/b.ts"]
            .map(|p| owner(&all, p).unwrap().project().to_owned())
    };
    assert_eq!(owners(&f.snapshot), [".", "web", "."]);
    // Both indexes hold every use. Each is listed once.
    for path in ["main.ts", "web/a.ts"] {
        nav.path = path.into();
        let line = if path == "main.ts" { 2 } else { 1 };
        let uses = nav.point("head", "references", line, 1).await?;
        assert_eq!(uses["answer"]["badge"], "scip_uses", "{uses}");
        let mut paths: Vec<_> = uses["answer"]["targets"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["path"].as_str().unwrap())
            .collect();
        paths.sort_unstable();
        assert_eq!(paths, ["main.ts", "web-old/b.ts", "web/a.ts"]);
    }
    // A symbol names its file from the project too.
    let page = nav.refreshed("head").await?;
    let call = &link(&page, 2, 1)["answer"];
    assert_eq!(call["target"]["path"], "web/b.ts", "{call}");
    // A lock file above a TypeScript project says what it resolves to.
    let mut resolution = crate::indexing::Resolution::default();
    resolution.capture(&root, &root.join("web"), "typescript", &[])?;
    assert!(resolution.changed(&mut Default::default()).is_none());
    fs::write(root.join("yarn.lock"), "")?;
    assert!(resolution.changed(&mut Default::default()).is_some());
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
        &root,
        "python",
        &[("VIRTUAL_ENV".into(), env.display().to_string())],
    )?;
    let file = f.write_index(&[symbols("b.py", 0)], Some("scip-python"), &[])?;
    nav.api.attach_built(scope.into(), file, inputs).await?;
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
    assert_eq!(
        list["parser"],
        json!([{"repo":scope,"language":"python","project":".","state":"stale","warnings":list["parser"][0]["warnings"]}])
    );
    fs::write(&pth, "original")?;
    nav.path = "b.py".into();
    assert_eq!(nav.refreshed("head").await?["scip"], true);
    nav.api
        .change_index(scope.into(), "WORKTREE".into(), None, (None, None))
        .await?;
    assert!(nav.refreshed("head").await?["attachment"].is_null());
    nav.api.shutdown().await;
    Ok(())
}

#[test]
fn only_qualified_symbols_share_exact_uses_between_indexes() -> Result<()> {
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
            let (_, Answer::Jump { target, .. }) = file.lookup(line, 1, false, 0).unwrap() else {
                panic!("missing definition for {key} in {path}");
            };
            assert_eq!(target.path, definition);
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
                vec!["a.py", "main.ts"]
            } else {
                vec![path]
            };
            assert_eq!(paths, expected, "{key} from {path}");
        }
    }
    Ok(())
}

/// Two projects of one repository, built at different commits of the same code.
#[test]
fn uses_are_joined_when_only_the_commit_in_a_symbol_differs() -> Result<()> {
    let (one, two) = ("1".repeat(40), "2".repeat(40));
    let (none, work) = (Some(["", ""]), Some(["/r/go.work", "/r/go.work"]));
    // The go.work of each. The second is attached by hand where there is none.
    for (tool, own, used, other, work, joined) in [
        (
            "go",
            "ex.com/a 111111111111",
            "ex.com/a 222222222222",
            "ex.com/b 222222222222",
            none,
            true,
        ),
        (
            "go",
            "ex.com/a v1.0.0",
            "ex.com/a 222222222222",
            "ex.com/b 222222222222",
            none,
            true,
        ),
        // go.work, and a release of the module instead of the code here.
        (
            "go",
            "ex.com/a 111111111111",
            "ex.com/a .",
            "ex.com/b 222222222222",
            work,
            true,
        ),
        // Another workspace has another module of that path.
        (
            "go",
            "ex.com/a 111111111111",
            "ex.com/a .",
            "ex.com/b 222222222222",
            Some(["", "/r/b/go.work"]),
            false,
        ),
        // It defines a copy of a release.
        (
            "go",
            "ex.com/a 111111111111",
            "ex.com/a v1.2.3",
            "ex.com/a v1.2.3",
            None,
            false,
        ),
        (
            "go",
            "ex.com/a 111111111111",
            "ex.com/a v1.0.0",
            "ex.com/b 222222222222",
            none,
            false,
        ),
        (
            "python",
            &format!("a {one}"),
            &format!("a {two}"),
            &format!("a {two}"),
            none,
            true,
        ),
        // These versions are in pyproject.toml, so they are two packages.
        ("python", "a 1.0", "a 2.0", "a 2.0", none, false),
    ] {
        let f = Fixture::new(&[("a/a", "add\n"), ("b/b", "add\nown\n")]);
        let symbol = |package: &str, name: &str| format!("scip-{tool} manager {package} {name}().");
        let [def, r#use, own] = [
            symbol(own, "add"),
            symbol(used, "add"),
            symbol(other, "own"),
        ];
        let a = doc("a", vec![record(&def, true, &[0, 0, 3])]);
        let records = vec![
            record(&r#use, false, &[0, 0, 3]),
            record(&own, true, &[1, 0, 3]),
        ];
        let b = doc(if work.is_some() { "b" } else { "b/b" }, records);
        for (i, (project, doc)) in [("a", a), ("b", b)].into_iter().enumerate() {
            let root = f.dir.path().join("source");
            let mut inputs = Inputs::capture(&root, f.snapshot.clone(), Default::default(), tool)?;
            inputs.built.project = project.into();
            inputs.built.resolution.settings = json!({"GOWORK":work.unwrap_or_default()[i]});
            let built = work.is_some() || project == "a";
            let file = f.write_index(&[doc], Some(&format!("scip-{tool}")), &[])?;
            change(
                f.dir.path(),
                root.to_str().unwrap(),
                &f.reader,
                &f.snapshot,
                Some(&file),
                built.then_some(&inputs),
                (None, None),
                &Default::default(),
            )?;
        }
        let scope = f.dir.path().join("source");
        let all = Database::all(f.dir.path(), scope.to_str().unwrap(), &f.snapshot, None);
        let all: Vec<_> = all.iter().collect();
        for path in ["a/a", "b/b"] {
            let file = File::at(&all, path, Some(1)).unwrap();
            let (_, Answer::Matches { targets, .. }) = file.lookup(1, 1, true, 0).unwrap() else {
                panic!("missing uses in {path}");
            };
            let uses = usize::from(joined || path == "b/b");
            assert_eq!(targets.len(), uses, "{def} {use} {path}");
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
        reached: Default::default(),
    })
}

#[test]
fn a_file_outside_the_repository_is_named_with_what_to_do() -> Result<()> {
    let f = Fixture::new(&[("a.ts", "word")]);
    let doc = doc("../shared/o.ts", vec![]);
    let error = f.attach(&[doc]).unwrap_err().to_string();
    assert!(
        error.contains("../shared/o.ts") && error.contains("reference"),
        "{error}"
    );
    Ok(())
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
            let setting = crate::settings::Snapshot::read(dir.path()).unwrap();
            let used = if n <= ceiling { n } else { default };
            assert_eq!(setting.number(key), used, "{key}={n}");
            limit.reached.set(0);
            let result = limit.count(n as u64);
            assert_eq!(result.is_ok(), n <= ceiling);
            if let Err(e) = result {
                let msg = e.to_string();
                for part in [
                    &format!("{key}={ceiling}"),
                    &n.to_string(),
                    "narrower scope",
                ] {
                    assert!(msg.contains(part), "{msg}");
                }
            }
        }
    }
}

#[test]
fn import_limits_check_both_file_size_and_actual_read() {
    let [mut limit, ..] = limits();
    limit.ceiling = 4;
    let limit = &limit;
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
            (None, None),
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
        let needs = format!("needs {key}={n} (now {}).", n - 1);
        assert!(e.to_string().contains(&needs), "{e:#}");
        assert_eq!(id, f.open().id);
    }
    // All of them are known after one attempt.
    let e = run("index.max_symbols = 1\nindex.max_documents", 1).unwrap_err();
    let needs = "needs index.max_documents=2 (now 1) and index.max_symbols=2 (now 1).";
    assert!(e.to_string().contains(needs), "{e:#}");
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
        wire::read(bytes.into(), &limits())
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
        let place = (f.dir.path(), ".");
        import::compile(&file, place, false, &f.reader, &f.snapshot, db, &limits()).map(|_| ())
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
        (None, None),
        &Default::default(),
    )?;
    assert_eq!(result["documents"], 1);
    assert_eq!(result["skipped"], 1);
    assert_eq!(
        result["skipped_files"][0],
        "a.go: 4 bytes, over the 3 that an index reads. Too large for navigation. Definitions open at the top of this file."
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
    for offset in [0, 64] {
        let (_, _, count, incomplete) = file.page(1, 1, true, offset).unwrap();
        assert_eq!(count, 65);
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
    Connection::open(p)?.execute_batch(
        "ALTER TABLE files DROP COLUMN skipped; DROP INDEX missing;
        ALTER TABLE symbols DROP COLUMN elsewhere;",
    )?;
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

#[tokio::test]
async fn window_indexes_use_the_saved_exploration_and_detach_one_slot() -> Result<()> {
    let f = Fixture::new(&[("a.rs", "fn add() {}")]);
    let repo = f.dir.path().canonicalize()?.join("source");
    let git = git_at(&repo);
    git(&["init", "-q", "-b", "main"]);
    git(&["add", "."]);
    git(&["commit", "-qm", "start"]);
    let docs = [doc("a.rs", vec![record("local 0", true, &[0, 3, 6])])];
    let nav = Navigation::attach(&f, &docs, None, &[]).await?;
    let api = &nav.api;
    let file = f.write_index(&docs, None, &[])?;
    api.change_index(
        repo.to_str().unwrap().into(),
        "WORKTREE".into(),
        Some(file),
        (None, None),
    )
    .await?;
    let id = api.store.pair_browser([1; 32]).await?;
    let call = async |name: &str, mut input: Value| {
        let owner = api
            .store
            .authenticate_browser(id, [1; 32], false)
            .await?
            .unwrap();
        input["exploration_id"] = nav.exploration.clone();
        api.owner(owner, name, input).await
    };
    let list = || call("list_indexers", json!({"side":"head"}));
    fs::write(repo.join("a.rs"), "fn changed() {}")?;
    assert_eq!(list().await?["indexes"].as_array().unwrap().len(), 2);
    for input in [
        json!({"side":"head"}),
        json!({"side":"head","language":"unknown"}),
        json!({"side":"base","language":"rust"}),
    ] {
        assert!(call("detach_index", input).await.is_err());
    }
    assert_eq!(
        call("detach_index", json!({"side":"head","language":"prebuilt"})).await?["removed"],
        true
    );
    let remaining = list().await?;
    assert_eq!(remaining["indexes"].as_array().unwrap().len(), 1);
    assert_eq!(remaining["indexes"][0]["language"], "rust");
    // A moved checkout must not redirect a build into a different repository.
    let other = f.dir.path().join("other");
    fs::rename(&repo, &other)?;
    std::os::unix::fs::symlink(&other, &repo)?;
    let error = call("build_index", json!({})).await.unwrap_err();
    assert!(
        error.to_string().contains("Reopen the repository"),
        "{error}"
    );
    Ok(())
}

#[tokio::test]
async fn same_version_in_two_packages_leaves_definitions_hover_and_uses_to_the_parser() -> Result<()>
{
    // #656. The producer includes a but not b in the caller's export, even
    // though this call imports b. Both declarations have the same SCIP key.
    let f = Fixture::new(&[
        (
            "main.ts",
            "import {choose} from './b/api';\nchoose(1);\nexport const ours = 1;\n",
        ),
        ("package.json", r#"{"name":"app","version":"1.0.0"}"#),
    ]);
    let root = f.dir.path().canonicalize()?.join("source");
    let scope = root.to_str().unwrap();
    let manifest = r#"{"name":"lib","version":"1.0.0"}"#;
    for (dir, ty) in [("a", "string"), ("b", "number")] {
        fs::create_dir(root.join(dir))?;
        fs::write(root.join(dir).join("package.json"), manifest)?;
        fs::write(
            root.join(dir).join("api.d.ts"),
            format!("export declare function choose(arg: {ty}): {ty};\n"),
        )?;
    }
    let key = "scip-typescript npm lib 1.0.0 `api.d.ts`/choose().";
    let ours = "scip-typescript npm app 1.0.0 `main.ts`/ours.";
    let caller = doc(
        "main.ts",
        vec![
            record(key, false, &[1, 0, 6]),
            record(ours, true, &[2, 13, 17]),
        ],
    );
    let declaration = |path| {
        let mut d = doc(path, vec![record(key, true, &[0, 24, 30])]);
        d.symbols.push(wire::Symbol {
            symbol: key.into(),
            documentation: vec!["Only this index supplied this documentation.".into()],
            ..Default::default()
        });
        d
    };
    let nav = Navigation::attach(&f, &[caller, declaration("a/api.d.ts")], None, &[]).await?;
    // Changing the checkout cannot change the answer for the saved tree.
    fs::remove_file(root.join("b/package.json"))?;
    let mut answers = Vec::new();
    for phase in ["one", "both", "parser"] {
        if phase == "both" {
            fs::write(root.join("b/package.json"), manifest)?;
            let other =
                f.write_index(&[declaration("b/api.d.ts")], Some("scip-typescript"), &[])?;
            nav.api
                .change_index(
                    scope.into(),
                    "WORKTREE".into(),
                    Some(other),
                    (Some("go"), None),
                )
                .await?;
        } else if phase == "parser" {
            nav.api
                .change_index(scope.into(), "WORKTREE".into(), None, (None, None))
                .await?;
        }
        let links = nav.refreshed("head").await?;
        let point = nav.point("head", "definition", 2, 1).await?;
        let uses = nav.point("head", "references", 2, 1).await?;
        assert_eq!(links["scip"], phase != "parser");
        if phase != "parser" {
            assert_eq!(link(&links, 3, 14)["answer"]["badge"], "scip");
        }
        assert_ne!(point["answer"]["target"]["path"], "a/api.d.ts", "{point}");
        assert!(!links.to_string().contains("Only this index"));
        assert_ne!(uses["answer"]["badge"], "scip_uses");
        let hover = &link(&links, 2, 1)["answer"];
        let hover = if let Some(id) = hover["id"].as_u64() {
            &links["candidates"][id as usize]
        } else {
            hover
        };
        answers.push((
            hover.clone(),
            point["answer"].clone(),
            uses["answer"].clone(),
        ));
    }
    assert_eq!(answers[0], answers[2]);
    assert_eq!(answers[1], answers[2]);
    nav.api.shutdown().await;
    Ok(())
}

#[test]
fn duplicate_identities_are_specific_to_manager_name_and_version() -> Result<()> {
    let names = [
        "a", "choose", "choose", "Choose", "e", "f", "g", "h", "i", "Choose", "Choose", "choose",
        "choose", "choose", "choose",
    ];
    let f = Fixture::new(&[("main.ts", &names.join("\n"))]);
    let root = f.dir.path().join("source");
    for dir in ["a", "b"] {
        let dir = root.join(dir);
        fs::create_dir(&dir)?;
        for (file, body) in [
            ("package.json", r#"{"name":"my lib","version":"1"}"#),
            (
                "Cargo.toml",
                "[package]\nname='example'\nversion.workspace=true",
            ),
            (
                "pyproject.toml",
                "[project]\nname='demo'\n[tool.poetry]\nname='other'\nversion='2'",
            ),
            ("go.mod", "module example.org/lib// comment\n"),
        ] {
            fs::write(dir.join(file), body)?;
        }
    }
    let poetry = "[tool.poetry]\nname='verse'\nversion='1.2.3'";
    let cargo = "[package]\nname='plain'";
    for (dir, project, version) in [
        ("c", "", ""),
        ("d", "[project]\ndescription='example'", "version='1.2.3'"),
        (
            "e",
            "[project]\nname='other'\nversion='2'",
            "version='0.0.0'",
        ),
    ] {
        let dir = root.join(dir);
        fs::create_dir(&dir)?;
        fs::write(dir.join("pyproject.toml"), format!("{project}\n{poetry}"))?;
        fs::write(dir.join("Cargo.toml"), format!("{cargo}\n{version}"))?;
    }
    let f = Fixture {
        snapshot: f.reader.snapshot("WORKTREE")?,
        ..f
    };
    let keys = [
        "scip-typescript npm my  lib 1 a.",
        "rust-analyzer cargo example 1.0.0 lib/choose().",
        "scip-python python demo c37de8fdcf1fc5aee54d83b36297eb52b4293c45 api/choose().",
        "scip-go gomod example.org/lib c37de8fdcf1f `example.org/lib`/Choose().",
        "test npm my  lib 11 e.",
        "test npm my  library 1 f.",
        "test npm example 1.0.0 g.",
        "local 0",
        "other npm my  lib 1 i.",
        "scip-go gomod example.org/lib v1.2.3 `example.org/lib`/Choose().",
        "scip-go gomod example.org/other v1.2.3 `example.org/other`/Choose().",
        "scip-python python other 2 api/choose().",
        "scip-python python verse 1.2.3 api/choose().",
        "rust-analyzer cargo plain 0.0.0 lib/choose().",
        "rust-analyzer cargo plain 1.2.3 lib/choose().",
    ];
    let sites = keys
        .iter()
        .enumerate()
        .map(|(i, key)| record(key, true, &[i as i32, 0, names[i].len() as i32]))
        .collect();
    f.attach(&[doc("main.ts", sites)])?;
    assert_eq!(f.open().file("main.ts", None)?.links().count(), keys.len());
    let dbs = navigation(
        Database::all(f.dir.path(), "project", &f.snapshot, None),
        "project",
        &f.reader,
        &f.snapshot,
    );
    let file = dbs[0].file("main.ts", None)?;
    assert_eq!(
        file.links().map(|l| l.span.line).collect::<Vec<_>>(),
        [5, 6, 7, 8, 11, 12, 15]
    );
    Ok(())
}

/// Attaches each as a build of its project and opens a file.
async fn built(f: &Fixture, all: &[(&str, &str, Vec<Document>)], file: &str) -> Result<Navigation> {
    let root = f.dir.path().canonicalize()?.join("source");
    let api = crate::Api::open(f.dir.path(), 0, "a".repeat(64)).await?;
    for (language, project, docs) in all {
        let tool = crate::indexing::RECIPES
            .iter()
            .find(|r| r.language == *language);
        let index = f.write_index(docs, Some(tool.unwrap().indexer), &[])?;
        let snapshot = f.reader.snapshot("WORKTREE")?;
        let language = tool.unwrap().language;
        let mut inputs = Inputs::capture(&root, snapshot, Default::default(), language)?;
        inputs.built.project = (*project).into();
        inputs.built.resolution.environment = "recorded".into();
        let work = root.join("go.work");
        let work = if work.exists() {
            work.to_str().unwrap()
        } else {
            ""
        };
        inputs.built.resolution.settings = json!({"GOWORK": work});
        api.attach_built(root.to_str().unwrap().into(), index, inputs)
            .await?;
    }
    let shot = api.explore(json!({"repo":root})).await?;
    Ok(Navigation {
        api,
        exploration: shot["exploration_id"].clone(),
        path: file.into(),
    })
}

/// The kind of an answer and how it was found, with its places. Streamed links and a lookup agree.
async fn places(nav: &Navigation, line: u32, column: u32) -> Result<(String, Vec<String>)> {
    let page = nav.refreshed("head").await?;
    let point = nav.point("head", "definition", line, column).await?["answer"].clone();
    let streamed = &link(&page, line, column)["answer"];
    match streamed["id"].as_u64() {
        Some(id) => assert_eq!(page["candidates"][id as usize], point),
        None => assert_eq!(*streamed, point),
    }
    let one = point["target"]
        .as_object()
        .map(|_| vec![point["target"].clone()]);
    let all = one.or_else(|| point["targets"].as_array().cloned());
    let place = |t: &Value| format!("{}:{}", t["path"].as_str().unwrap(), t["line"]);
    let all = all.unwrap_or_default().iter().map(place).collect();
    let words = ["kind", "badge"].map(|key| point[key].as_str());
    let saved = (point["saved"] == true).then_some("saved");
    let kind: Vec<_> = words.into_iter().chain([saved]).flatten().collect();
    Ok((kind.join(" "), all))
}

#[tokio::test]
async fn a_go_name_leads_to_the_module_that_the_project_reads() -> Result<()> {
    let (own, before) = ("222222222222", "111111111111");
    let replace = |to: &str| format!("require ex.com/a v1.0.0\nreplace ex.com/a => {to} // here\n");
    let version = |used: &str, more: &str| {
        let two = "replace ex.com/a v1.0.0 => ../a\nreplace ex.com/a v1.1.0 => ../other\n";
        format!("require ex.com/a {used}\n{more}{two}")
    };
    let block = "require ex.com/a v1.0.0\nreplace (\n\tex.com/a v1.0.0 => ../a\n)\n";
    let used = "go 1.21\nuse (\n\t./a\n\t./b\n)\n";
    let overridden = "use ./b\nreplace ex.com/a => ../other\n";
    let jump = ("jump scip", vec!["a/a.go:2"]);
    let parsed = ("jump resolved", vec!["a/a.go:2"]);
    let external = ("external", vec![]);
    for (name, module, work, version, indexed, expected) in [
        ("replaced", replace("../a").as_str(), "", own, true, &jump),
        ("in a block", block, "", own, true, &jump),
        ("a release", &replace("../a"), "", "v1.0.0", true, &external),
        ("outside", &replace("../../a"), "", own, true, &external),
        // A tag gives the project the version of a release it depends on.
        (
            "not replaced",
            "require ex.com/a v1.0.0\n",
            "",
            own,
            true,
            &external,
        ),
        // The code here has the tag of the release that is used.
        (
            "another version",
            &version("v1.5.0", ""),
            "",
            "v1.5.0",
            true,
            &external,
        ),
        // A dependency asks for more than the project does.
        (
            "a raised version",
            &version("v1.0.0", ""),
            "",
            "v1.5.0",
            true,
            &external,
        ),
        ("two versions", &version("v1.0.0", ""), "", own, true, &jump),
        (
            "a version and any",
            &version("v1.0.0", "replace ex.com/a => ../other\n"),
            "",
            own,
            true,
            &jump,
        ),
        // The module in the directory calls itself what the other one is called.
        (
            "its own path is elsewhere",
            "replace ex.com/x => ../a\nreplace ex.com/a => ../../a\n",
            "",
            own,
            true,
            &external,
        ),
        ("a workspace", "", used, ".", true, &jump),
        (
            "another workspace",
            "",
            "use (\n./b\n../a\n)",
            ".",
            true,
            &external,
        ),
        (
            "overridden",
            &replace("../a"),
            overridden,
            own,
            true,
            &external,
        ),
        // The directory has a module of another name, so no name is equal.
        ("renamed", &replace("../a"), "", own, true, &parsed),
        // The parser resolves the import, and is right about the directory.
        ("no index of it", &replace("../a"), "", own, false, &parsed),
    ] {
        let main = "package b\nimport \"ex.com/a\"\nfunc Go() { a.Add() }\n";
        let module = format!("module ex.com/b\n{module}");
        let mut files = vec![
            (
                "a/go.mod",
                match name {
                    "renamed" => "module ex.com/fork\n",
                    _ => "module ex.com/a\n",
                },
            ),
            ("a/a.go", "package a\nfunc Add() {}\n"),
            ("b/go.mod", &module),
            ("b/b.go", main),
        ];
        if !work.is_empty() {
            files.push(("go.work", work));
        }
        let f = Fixture::new(&files);
        let path = if name == "renamed" { "fork" } else { "a" };
        let add = |version| format!("scip-go gomod ex.com/{path} {version} `ex.com/a`/Add().");
        let own = if version == "v1.5.0" { version } else { own };
        let go = format!("scip-go gomod ex.com/b {own} `ex.com/b`/Go().");
        let calls = vec![
            record(&go, true, &[2, 5, 7]),
            record(&add(version), false, &[2, 14, 17]),
        ];
        let mut all = vec![("go", "b", vec![doc("b.go", calls)])];
        if indexed {
            // Built at an earlier commit. Its own path is in its names.
            let own_name = add(before).replace("`ex.com/a`", &format!("`ex.com/{path}`"));
            let add = record(&own_name, true, &[1, 5, 8]);
            all.push(("go", "a", vec![doc("a.go", vec![add])]));
        }
        let nav = built(&f, &all, "b/b.go").await?;
        let (kind, found) = places(&nav, 3, 15).await?;
        assert_eq!(
            (kind.as_str(), found),
            (
                expected.0,
                expected.1.iter().map(|s| s.to_string()).collect()
            ),
            "{name}"
        );
        nav.api.shutdown().await;
    }
    Ok(())
}

// A vendored release has no index of its own. A module that go.work puts in
// place of another has one, and scip-go names it by its path here.
#[tokio::test]
async fn a_go_name_leads_to_the_copy_here_that_go_builds() -> Result<()> {
    let own = "222222222222";
    let listed = "# ex.com/a v1.0.0\n## explicit\nex.com/a\n";
    let work = "use ./b\nreplace ex.com/a => \"./my a\" // here\n";
    for (name, file, text, directory, version, expected) in [
        (
            "vendored",
            "b/vendor/modules.txt",
            listed,
            "b/vendor/ex.com/a",
            "v1.0.0",
            "jump resolved",
        ),
        (
            "another release",
            "b/vendor/modules.txt",
            listed,
            "b/vendor/ex.com/a",
            "v1.1.0",
            "external",
        ),
        ("replaced", "go.work", work, "my a", own, "jump scip"),
    ] {
        let source = format!("{directory}/a.go");
        let mut files = vec![
            (
                "b/go.mod",
                "module ex.com/b\ngo 1.21\nrequire ex.com/a v1.0.0\n",
            ),
            (
                "b/b.go",
                "package b\nimport \"ex.com/a\"\nfunc Go() { a.Add() }\nfunc To(t a.T) { t.Get() }\n",
            ),
            (file, text),
            (
                &source,
                "package a\nfunc Add() {}\ntype T int\nfunc (T) Get() {}\n",
            ),
        ];
        // A list without the index, which knows the package and the type.
        files.push(("b/c.go", "package b\ntype U int\nfunc (U) Get() {}\n"));
        if name == "replaced" {
            files.push(("my a/go.mod", "module ex.com/a\n"));
        }
        let f = Fixture::new(&files);
        let path = f.dir.path().canonicalize()?.join("source/my  a");
        let add = |module: &str| format!("scip-go gomod {module} {version} `ex.com/a`/Add().");
        let go = format!("scip-go gomod ex.com/b {own} `ex.com/b`/Go().");
        let module = match name {
            "replaced" => path.to_str().unwrap(),
            _ => "ex.com/a",
        };
        let calls = vec![
            record(&go, true, &[2, 5, 7]),
            record(&add(module), false, &[2, 14, 17]),
            record(&add(module).replace("Add", "T#Get"), false, &[3, 19, 22]),
        ];
        let mut all = vec![("go", "b", vec![doc("b.go", calls)])];
        if name == "replaced" {
            let add = record(&add("ex.com/a"), true, &[1, 5, 8]);
            all.push(("go", "my a", vec![doc("a.go", vec![add])]));
        }
        let nav = built(&f, &all, "b/b.go").await?;
        let (kind, found) = places(&nav, 3, 15).await?;
        assert_eq!(kind, expected, "{name}");
        if kind != "external" {
            assert_eq!(found, [format!("{source}:2")], "{name}");
        }
        if name == "vendored" {
            let (kind, found) = places(&nav, 4, 20).await?;
            assert_eq!(
                (&*kind, found),
                ("jump resolved", vec![format!("{source}:4")])
            );
        }
        nav.api.shutdown().await;
    }
    Ok(())
}

// The code that cgo makes is in Go's cache, outside the repository.
#[tokio::test]
async fn a_go_index_can_have_code_from_the_cache_of_go() -> Result<()> {
    let f = Fixture::new(&[
        ("go.mod", "module ex.com/a\n"),
        ("a.go", "package a\nfunc Add() {}\n"),
    ]);
    let add = "scip-go gomod ex.com/a 1 `ex.com/a`/Add().";
    let docs = |path: &str| {
        let sites = || vec![record(add, true, &[1, 5, 8])];
        vec![doc("a.go", sites()), doc(path, sites())]
    };
    let cached = format!("../../.cache/go-build/ab/{}-d", "ab".repeat(32));
    let nav = built(&f, &[("go", ".", docs(&cached))], "a.go").await?;
    assert_eq!(places(&nav, 2, 6).await?.0, "jump scip");
    nav.api.shutdown().await;
    let other = built(&f, &[("go", ".", docs("../other/b.go"))], "a.go").await;
    assert!(other.is_err_and(|e| e.to_string().contains("outside the repository")));
    Ok(())
}

// axum-extra in axum has its own index beside the one of the workspace.
#[tokio::test]
async fn a_rust_name_of_another_crate_here_is_not_external() -> Result<()> {
    let package = |name, version| format!("[package]\nname='{name}'\nversion='{version}'\n");
    let extra = package("extra", "1.0.0")
        + "[dependencies]\ncore = { path = '../core' }\nnear = { path = '../near' }\n";
    let source = "use core::Part;\nfn take(_: Part) {}\nuse near::Other;\n";
    let f = Fixture::new(&[
        (
            "Cargo.toml",
            "[workspace]\nmembers=['core','extra','near']\n",
        ),
        ("core/Cargo.toml", &package("core", "1.0.0")),
        ("core/src/lib.rs", "pub struct Part;\n"),
        ("near/Cargo.toml", &package("near", "1.0.0")),
        ("near/src/lib.rs", "pub struct Other;\n"),
        ("extra/Cargo.toml", &extra),
        ("extra/src/lib.rs", source),
    ]);
    let core = |version, name| format!("rust-analyzer cargo core {version} lib/{name}#");
    let take = "rust-analyzer cargo extra 1.0.0 lib/take().";
    let uses = |version| {
        vec![
            record(&core(version, "Part"), false, &[0, 10, 14]),
            record(take, true, &[1, 3, 7]),
            record(&core(version, "Part"), false, &[1, 11, 15]),
            // As a macro in near can make it from what is in core.
            record(&core(version, "Other"), false, &[2, 10, 15]),
        ]
    };
    let own = |version| ("rust", "extra", vec![doc("src/lib.rs", uses(version))]);
    // Where nothing says that the saved package is the one.
    let unsure = |version: &str, dependency: &str| {
        let core = format!("[package]\nname='core'\nversion{version}\n");
        let extra = package("extra", "1.0.0") + "[dependencies]\ncore = " + dependency;
        Fixture::new(&[
            ("Cargo.toml", "[workspace.package]\nversion='1.0.0'\n"),
            ("core/Cargo.toml", &core),
            ("core/src/lib.rs", "pub struct Part;\npub struct Other;\n"),
            ("extra/Cargo.toml", &extra),
            ("extra/src/lib.rs", source),
        ])
    };
    let release = unsure("='1.0.0'", "'1.0.0'");
    let inherited = unsure(".workspace=true", "{ path = '../core' }");
    let part = record(&core("1.0.0", "Part"), true, &[0, 11, 15]);
    let declared = doc("core/src/lib.rs", vec![part]);
    let whole = vec![declared.clone(), doc("extra/src/lib.rs", uses("1.0.0"))];
    for (f, all, expected) in [
        (&f, vec![("rust", ".", whole), own("1.0.0")], "jump scip"),
        // It does not hold the file, so it can be of other packages.
        (
            &f,
            vec![("rust", ".", vec![declared]), own("1.0.0")],
            "jump resolved",
        ),
        (&f, vec![own("1.0.0")], "jump resolved"),
        // A release of it from a registry.
        (&f, vec![own("0.9.0")], "external"),
        (&release, vec![own("1.0.0")], "external"),
        (&inherited, vec![own("0.9.0")], "external"),
    ] {
        let nav = built(f, &all, "extra/src/lib.rs").await?;
        let (kind, found) = places(&nav, 2, 12).await?;
        assert_eq!(kind, expected);
        assert!(
            kind == "external" || found == ["core/src/lib.rs:1"],
            "{found:?}"
        );
        if kind == "jump scip" {
            // Both indexes have the two places in this file.
            let uses = nav.point("head", "references", 2, 12).await?;
            let uses = uses["answer"]["targets"].as_array().unwrap();
            let place = |t: &Value| format!("{}:{}", t["path"].as_str().unwrap(), t["line"]);
            let uses: Vec<_> = uses.iter().map(place).collect();
            assert_eq!(uses, ["extra/src/lib.rs:1", "extra/src/lib.rs:2"]);
        }
        // The parser finds one in another package than the index names.
        let (kind, _) = places(&nav, 3, 11).await?;
        assert_eq!(kind.contains("saved"), expected != "external", "{kind}");
        assert!(kind.starts_with("external"), "{kind}");
        nav.api.shutdown().await;
        fs::remove_dir_all(f.dir.path().join("scip"))?;
    }
    Ok(())
}

// tests/utils/command.rs in bat. rust-analyzer names a helper once for each
// test that has the module, and defines only one of the names.
#[tokio::test]
async fn a_helper_shared_by_tests_is_found_from_each() -> Result<()> {
    let main = "mod utils;\nuse utils::help;\nfn b() { help(); derived(); }\n";
    let f = Fixture::new(&[
        (
            "Cargo.toml",
            "[package]\nname='bat'\nversion.workspace=true\n",
        ),
        ("src/lib.rs", ""),
        (
            "tests/one.rs",
            "mod utils;\nuse utils::help;\nfn a() { help(); }\n",
        ),
        ("tests/two.rs", main),
        (
            "tests/utils/mod.rs",
            "pub fn help() {}\npub fn alone() {}\n",
        ),
    ]);
    let name = |test, name| format!("rust-analyzer cargo bat 1.0.0 test/{test}/{name}");
    let docs = vec![
        doc(
            "tests/one.rs",
            vec![record(&name("one", "utils/help()."), false, &[2, 9, 13])],
        ),
        doc(
            "tests/two.rs",
            vec![
                record(&name("two", "utils/help()."), false, &[2, 9, 13]),
                record(&name("two", "impl#[A]derived()."), false, &[2, 17, 24]),
            ],
        ),
        doc(
            "tests/utils/mod.rs",
            vec![
                record(&name("one", "utils/help()."), true, &[0, 7, 11]),
                record(&name("one", "utils/alone()."), true, &[1, 7, 12]),
            ],
        ),
    ];
    let mut nav = built(&f, &[("rust", ".", docs)], "tests/two.rs").await?;
    let (_, found) = places(&nav, 3, 10).await?;
    assert_eq!(found, ["tests/utils/mod.rs:1"]);
    // The index holds the package, so its code is here, though no place for it
    // is known and the manifest does not say the version.
    let derived = nav.point("head", "definition", 3, 18).await?;
    assert_eq!(derived["answer"]["saved"], true, "{derived}");
    for (path, line, column, incomplete) in [
        ("tests/utils/mod.rs", 1, 8, true),
        ("tests/one.rs", 3, 10, true),
        ("tests/two.rs", 3, 10, true),
        ("tests/utils/mod.rs", 2, 8, false),
    ] {
        nav.path = path.into();
        let uses = nav.point("head", "references", line, column).await?;
        assert_eq!(uses["incomplete"], incomplete, "{path}: {uses}");
    }
    nav.api.shutdown().await;
    Ok(())
}

// salsa makes `loc`. The index has a name for it, but no place.
#[tokio::test]
async fn a_method_that_a_macro_made_offers_its_type_if_that_is_certain() -> Result<()> {
    let main = "struct Id;\nenum Any { Id }\nstruct Two;\nmod b { struct Two; }\nfn f() { loc(); two(); eq(); far() }\n";
    let f = Fixture::new(&[
        ("Cargo.toml", "[package]\nname='app'\nversion='1.0.0'\n"),
        ("src/lib.rs", main),
    ]);
    let name = |name| format!("rust-analyzer cargo app 1.0.0 lib/{name}");
    let sites = vec![
        record(&name("Id#"), true, &[0, 7, 9]),
        record(&name("Any#Id#"), true, &[1, 11, 13]),
        record(&name("Two#"), true, &[2, 7, 10]),
        record(&name("b/Two#"), true, &[3, 15, 18]),
        record(&name("impl#[`Id<'db>`]loc()."), false, &[4, 9, 12]),
        record(&name("impl#[Two]two()."), false, &[4, 16, 19]),
        record(&name("impl#[Id][Eq]eq()."), false, &[4, 23, 25]),
        record(&name("b/impl#[Id]far()."), false, &[4, 29, 32]),
    ];
    let docs = vec![doc("src/lib.rs", sites)];
    let nav = built(&f, &[("rust", ".", docs)], "src/lib.rs").await?;
    for (column, line) in [
        (10, json!(1)),
        (17, json!(null)),
        (24, json!(null)),
        (30, json!(null)),
    ] {
        let made = nav.point("head", "definition", 5, column).await?;
        assert_eq!(made["answer"]["kind"], "external", "{made}");
        assert_eq!(made["type"]["line"], line, "{made}");
    }
    nav.api.shutdown().await;
    Ok(())
}

// scip-python gives most names of installed packages the project's own name.
#[tokio::test]
async fn an_installed_python_package_stays_external() -> Result<()> {
    let f = Fixture::new(&[
        ("pyproject.toml", "[project]\nname='app'\nversion='1.0'\n"),
        (
            "app.py",
            "from flask import Flask\ndef make(): return Flask()\n",
        ),
    ]);
    let flask = "scip-python python app 1.0 `flask.app`/Flask#";
    let mut app = doc(
        "app.py",
        vec![
            record(flask, false, &[0, 18, 23]),
            record("scip-python python app 1.0 app/make().", true, &[1, 4, 8]),
            record(flask, false, &[1, 19, 24]),
        ],
    );
    app.symbols.push(wire::Symbol {
        symbol: flask.into(),
        documentation: vec!["class Flask".into()],
        ..Default::default()
    });
    let nav = built(&f, &[("python", ".", vec![app])], "app.py").await?;
    for (line, column) in [(1, 19), (2, 20)] {
        assert_eq!(places(&nav, line, column).await?.0, "external");
    }
    nav.api.shutdown().await;
    Ok(())
}

// The cases of #656. Both packages are lib 1.0.0, so their names are equal.
#[tokio::test]
async fn a_declaration_in_another_index_never_replaces_the_one_that_is_meant() -> Result<()> {
    let package = |name| format!(r#"{{"name":"{name}","version":"1.0.0"}}"#);
    let (lib, app) = (package("lib"), package("app"));
    let one = |ty| format!("export declare function choose(arg: {ty}): {ty};\n");
    let (string, number) = (one("string"), format!("// header\n{}", one("number")));
    let two = number.clone() + &one("boolean");
    let large = format!("{number}//{}\n", "x".repeat(2_100_000));
    let body = "export function choose(s: string): string { return s; }\n";
    let key = "scip-typescript npm lib 1.0.0 `api.d.ts`/choose().";
    let source = "scip-typescript npm lib 1.0.0 `api.ts`/choose().";
    for (case, package, own, theirs, key, saved) in [
        (1, &lib, ("api.ts", body), &number, source, true),
        (2, &lib, ("api.d.ts", &*string), &two, key, true),
        (3, &lib, ("api.d.ts", &string), &large, key, true),
        (4, &app, ("lib/api.d.ts", &string), &number, key, true),
        // Installed, and not in the repository.
        (
            5,
            &app,
            ("node_modules/lib/api.d.ts", &string),
            &number,
            key,
            false,
        ),
    ] {
        let import = match case {
            4 => "./lib/api",
            5 => "lib/api",
            _ => "./api",
        };
        let main = format!("import {{choose}} from '{import}';\nchoose('hello');\n");
        let copied = own.0.replace("api.d.ts", "package.json");
        let theirs_at = if case == 1 { "b/api.ts" } else { "b/api.d.ts" };
        let mut files = vec![
            (".gitignore", "node_modules\n"),
            ("package.json", package.as_str()),
            ("main.ts", &main),
            own,
            ("b/package.json", &lib),
            (theirs_at, theirs),
            ("b/main.ts", "choose(1);\n"),
        ];
        if case > 3 {
            files.push((&copied, &lib));
        }
        let f = Fixture::new(&files);
        // The indexer left out the declaration, but names it.
        let ours = "scip-typescript npm app 1.0.0 `main.ts`/";
        let mut a = doc("main.ts", vec![record(key, false, &[1, 0, 6])]);
        a.symbols.push(wire::Symbol {
            symbol: ours.into(),
            ..Default::default()
        });
        let lines = if case == 2 { 1..3 } else { 1..2 };
        let b = lines
            .map(|line| record(key, true, &[line, 24, 30]))
            .collect();
        let caller = doc("main.ts", vec![record(key, false, &[0, 0, 6])]);
        let b = vec![doc(theirs_at.trim_start_matches("b/"), b), caller];
        let all = [("typescript", ".", vec![a]), ("typescript", "b", b)];
        let nav = built(&f, &all, "main.ts").await?;
        let (kind, found) = places(&nav, 2, 1).await?;
        assert!(
            !kind.starts_with("jump") || !found[0].starts_with("b/"),
            "{case}: {found:?}"
        );
        let meant = format!("{}:1", own.0);
        assert_eq!(found.contains(&meant), saved, "{case}: {kind} {found:?}");
        nav.api.shutdown().await;
    }
    Ok(())
}
