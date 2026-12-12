use rvw_git::{Budgets, DirectoryStore, Reader};
use rvw_intelligence::navigation::{Answer, Badge, Index};
use rvw_server::navigation::{Blobs, Stats};
use std::{
    fs,
    sync::{Arc, RwLock},
};

fn build(files: &[(&str, &[u8])], budgets: Budgets) -> (Index, Stats) {
    let root = tempfile::tempdir().unwrap();
    let objects = tempfile::tempdir().unwrap();
    for (path, bytes) in files {
        let path = root.path().join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, bytes).unwrap();
    }
    let reader = Reader::new(
        root.path(),
        Arc::new(DirectoryStore::new(objects.path()).unwrap()),
    )
    .unwrap()
    .with_budgets(budgets);
    let shot = reader.snapshot("WORKTREE").unwrap();
    let index = RwLock::new(Index::default());
    let stats = Blobs::default()
        .build(&reader, &shot, &Default::default(), &index, || false)
        .unwrap();
    (index.into_inner().unwrap(), stats)
}

#[test]
fn global_partial_type_overloads_span_directories() {
    let panel = "partial class Panel {
    void Paint(double x) {}
    void Run() { this.Paint(3); Paint(3); }
}";
    let (index, stats) = build(
        &[
            ("Panel.cs", panel.as_bytes()),
            (
                "Types/Extra.cs",
                b"partial class Panel { void Paint(int x) {} }",
            ),
            (
                "Other.cs",
                b"namespace Other; partial class Panel { void Paint(long x) {} }",
            ),
        ],
        Budgets::default(),
    );
    assert_eq!(stats.skipped, 0);
    assert!(!index.incomplete);
    for (offset, _) in panel.lines().nth(2).unwrap().match_indices("Paint") {
        let answer = index.lookup("Panel.cs", 3, offset as u32 + 1);
        let Answer::Matches { targets, .. } = answer else {
            panic!("expected both overloads, got {answer:?}");
        };
        assert_eq!(
            targets.iter().map(|t| t.path).collect::<Vec<_>>(),
            ["Panel.cs", "Types/Extra.cs"]
        );
    }
}

const RUN: &str = "namespace N; partial class Widget { void Run(){ this.Print(3); } }";
const WIDGET: &[u8] = b"namespace N; partial class Widget { void Print(double x) {} }";
const MORE: &str = "namespace N; partial class Widget { void Print(int x) {} }";

fn print_call(index: &Index) -> Answer<'_> {
    index.lookup("Run.cs", 1, RUN.find("Print").unwrap() as u32 + 1)
}

#[test]
fn unreadable_source_keeps_a_single_visible_overload_in_a_list() {
    let utf16: Vec<_> = format!("\u{feff}{MORE}")
        .encode_utf16()
        .flat_map(u16::to_le_bytes)
        .collect();
    for bytes in [
        utf16,
        format!("{MORE}\0").into_bytes(),
        [MORE.as_bytes(), b"// \xff"].concat(),
        format!("{MORE:256}").into_bytes(),
    ] {
        let (index, stats) = build(
            &[
                ("Run.cs", RUN.as_bytes()),
                ("Widget.cs", WIDGET),
                ("More.cs", &bytes),
            ],
            Budgets {
                diff_bytes: 192,
                ..Default::default()
            },
        );
        assert_eq!(stats.skipped, 1);
        assert!(index.incomplete);
        let answer = print_call(&index);
        assert!(
            matches!(answer, Answer::Matches { badge: Badge::BestMatches, ref targets, .. }
            if targets.len() == 1 && targets[0].path == "Widget.cs"),
            "{answer:?}"
        );
    }
}

#[test]
fn unreadable_assets_leave_a_unique_definition_resolved() {
    let (index, stats) = build(
        &[
            ("Run.cs", RUN.as_bytes()),
            ("Types/Widget.cs", WIDGET),
            (
                "Other.cs",
                b"namespace Other; class Widget { void Print(int x) {} }",
            ),
            ("binary.bin", b"\0"),
            ("info.md", b"\xff"),
            ("large.dat", &[0; 256]),
        ],
        Budgets {
            diff_bytes: 128,
            ..Default::default()
        },
    );
    assert_eq!(stats.skipped, 0);
    assert!(!index.incomplete);
    let answer = print_call(&index);
    assert!(
        matches!(answer, Answer::Jump { badge: Badge::Resolved, ref target }
        if target.path == "Types/Widget.cs"),
        "{answer:?}"
    );
}

#[test]
fn a_readable_first_line_can_identify_unreadable_source() {
    let (index, stats) = build(
        &[
            ("script", b"#!/usr/bin/env python3\n# \xff"),
            ("page", b"<?php\n\0"),
        ],
        Budgets::default(),
    );
    assert_eq!(stats.skipped, 2);
    assert!(index.incomplete);
}
