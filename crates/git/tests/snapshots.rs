use rvw_core::{self as core, Kind};
use rvw_git::*;
use serde_json::{Value, json};
use std::{
    fs,
    os::unix::fs::{PermissionsExt, symlink},
    path::{Path, PathBuf},
    process::Command,
    sync::Arc,
    time::{Duration, Instant},
};
use tempfile::{TempDir, tempdir};

struct Repo {
    _tmp: TempDir,
    path: PathBuf,
    reader: Reader,
}
fn git(path: &Path, args: &[&str]) -> String {
    let result = Command::new("git")
        .current_dir(path)
        .env_clear()
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .args([
            "-c",
            "maintenance.auto=false",
            "-c",
            "gc.auto=0",
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.invalid",
            "-c",
            "commit.gpgsign=false",
        ])
        .args(args)
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&result.stderr)
    );
    String::from_utf8(result.stdout).unwrap().trim_end().into()
}
impl Repo {
    fn plain() -> Self {
        let tmp = tempdir().unwrap();
        let path = tmp.path().join("source");
        fs::create_dir(&path).unwrap();
        let reader = Reader::new(
            &path,
            Arc::new(DirectoryStore::new(tmp.path().join("cache")).unwrap()),
        )
        .unwrap();
        Self {
            _tmp: tmp,
            path,
            reader,
        }
    }
    fn new() -> Self {
        let repo = Self::plain();
        repo.git(&["init", "-q", "-b", "main"]);
        repo
    }
    fn git(&self, args: &[&str]) -> String {
        git(&self.path, args)
    }
    fn file(&self, name: &str, data: impl AsRef<[u8]>) {
        fs::write(self.path.join(name), data).unwrap();
    }
    fn commit(&self) -> String {
        self.git(&["add", "-A"]);
        self.git(&["commit", "-qm", "example"]);
        self.git(&["rev-parse", "HEAD"])
    }
    /// The default limits but the one on time, for a file of many MiB. A slow
    /// machine can take longer than that to hash one.
    fn unhurried(&self) -> Reader {
        self.reader.clone().with_budgets(Budgets {
            timeout_ms: 600_000,
            ..Default::default()
        })
    }
    fn shot(&self, at: &str) -> Snapshot {
        self.reader.snapshot(at).unwrap()
    }
}

#[test]
fn files_and_folders_count_alike_in_a_commit_and_a_working_tree() {
    let r = Repo::new();
    fs::create_dir_all(r.path.join("a/b")).unwrap();
    for name in ["a/b/one", "a/two", "three"] {
        r.file(name, name);
    }
    let commit = r.commit();
    let reader = |files| {
        r.reader.clone().with_budgets(Budgets {
            files,
            ..Default::default()
        })
    };
    for at in ["WORKTREE", &commit] {
        assert_eq!(reader(5).snapshot(at).unwrap().files().len(), 3);
        let error = reader(4).snapshot(at).unwrap_err().to_string();
        assert!(error.contains("files and folders"), "{at}: {error}");
    }
    // The folders of a file that no commit has yet.
    fs::create_dir_all(r.path.join("new/folder")).unwrap();
    r.file("new/folder/four", "four");
    assert_eq!(reader(8).snapshot("WORKTREE").unwrap().files().len(), 4);
    let error = reader(7).snapshot("WORKTREE").unwrap_err().to_string();
    assert!(error.contains("files and folders"), "{error}");
}

#[test]
fn the_start_of_a_file_comes_without_the_rest() {
    let r = Repo::new();
    r.file("large", "pear\n".repeat(100_000));
    r.file("small", "pear\n");
    let commit = r.commit();
    r.file("changed", "plum\n".repeat(100_000));
    for at in ["WORKTREE", &commit] {
        let shot = r.shot(at);
        let start = |path| r.reader.start(&shot, path, 7).ok();
        assert_eq!(start("large").unwrap(), b"pear\npe");
        assert_eq!(start("small").unwrap(), b"pear\n");
        let changed = (at == "WORKTREE").then(|| b"plum\npl".to_vec());
        assert_eq!(start("changed"), changed);
    }
}

#[test]
fn plain_directory_is_immutable_and_comparison_is_optional() {
    let r = Repo::plain();
    r.file(".gitignore", "ignored\n");
    r.file("ignored", "private");
    r.file("file", "before\n");
    let before = r.shot("WORKTREE");
    assert!(!before.files().contains_key("ignored"));
    r.file("file", "after\n");
    let after = r.shot("WORKTREE");
    let view = r.reader.compare(&before, None).unwrap();
    assert!(view.changed_paths().is_none());
    let rows = view.rows("file").unwrap();
    assert_eq!(rows.rows[0].text, "before");
    assert_eq!(rows.rows[0].base, None);
    let view = r.reader.compare(&after, Some(&before)).unwrap();
    assert_eq!(
        view.changed_paths().unwrap()["file"].status,
        Status::Modified
    );
    assert!(!r.path.join(".git").exists());
}

#[test]
fn a_snapshot_with_one_list_of_all_files_still_opens() {
    let r = Repo::new();
    r.file("a", "1");
    r.file("b", "2");
    r.commit();
    let mut side = r.reader.capture("HEAD").unwrap();
    let store = DirectoryStore::new(r._tmp.path().join("cache")).unwrap();
    // As earlier versions saved it.
    let id = side["manifest"].as_str().unwrap();
    let mut saved: Value = serde_json::from_slice(&store.get(id, 1 << 20).unwrap()).unwrap();
    saved.as_object_mut().unwrap().remove("parts").unwrap();
    let shot = r.shot("HEAD");
    saved["files"] = shot
        .files()
        .iter()
        .map(|(p, e)| (p.clone(), json!(e)))
        .collect();
    let bytes = serde_json::to_vec(&saved).unwrap();
    let key = gix_object::compute_hash(gix_hash::Kind::Sha256, gix_object::Kind::Blob, &bytes);
    let key = key.unwrap().to_string();
    store.put(&key, &bytes).unwrap();
    side["manifest"] = json!(key);
    let payload = json!({"head":side,"base":null});
    let revision = core::Revision {
        payload,
        ..Default::default()
    };
    let (saved, _) = r.reader.saved(&revision).unwrap();
    assert!(saved.files() == shot.files() && saved.files().len() == 2);
}

#[test]
fn a_commit_of_more_than_a_hundred_thousand_files_opens() {
    let r = Repo::new();
    r.file("empty", "");
    let blob = r.git(&["hash-object", "-w", "empty"]);
    let list: String = (0..100_001)
        .map(|i| format!("100644 blob {blob}\t{i:06}\n"))
        .collect();
    r.file("list", list);
    let list = fs::File::open(r.path.join("list")).unwrap();
    let tree = Command::new("git")
        .arg("-C")
        .arg(&r.path)
        .arg("mktree")
        .stdin(list)
        .output();
    let tree = String::from_utf8(tree.unwrap().stdout).unwrap();
    let commit = r.git(&["commit-tree", "-m", "large", tree.trim()]);
    let shot = r.unhurried().snapshot(&commit).unwrap();
    assert_eq!(shot.files().len(), 100_001);
    for (from, to, count) in [("05", "1", 50_000), ("", "0", 0), ("000007", "x", 99_994)] {
        assert_eq!(shot.files().count(from, to), count);
    }
    let small = r.reader.clone().with_budgets(Budgets {
        files: 100_000,
        ..Default::default()
    });
    // The person can raise the limit.
    let error = small.snapshot(&commit).unwrap_err().to_string();
    assert!(error.contains("more than 100,000 files") && error.contains("git.files"));
}

/// An edit saves what it changed, and leaves the parts of all other files as they are.
#[test]
fn versions_share_the_parts_that_are_the_same() {
    let r = Repo::new();
    fs::create_dir(r.path.join("d")).unwrap();
    for i in 0..6000 {
        r.file(&format!("d/{i}"), "");
    }
    r.commit();
    let cache = r._tmp.path().join("cache");
    r.reader.capture("HEAD").unwrap();
    let before = objects(&cache);
    assert!(before > 4, "{before}");
    r.file("d/17", "edited");
    fs::remove_file(r.path.join("d/3000")).unwrap();
    r.file("d/new", "");
    r.reader.capture("WORKTREE").unwrap();
    // The manifest, the text of a file and at most one part for each of the three.
    let new = objects(&cache) - before;
    assert!((3..=5).contains(&new), "{new}");
    let view = (r.shot("WORKTREE"), r.shot("HEAD"));
    let view = r.reader.compare(&view.0, Some(&view.1)).unwrap();
    let paths: Vec<_> = view.changed_paths().unwrap().keys().collect();
    assert_eq!(paths, ["d/17", "d/new"]);
    // The tree is the one that Git makes of the same files.
    r.git(&["add", "-A"]);
    let tree = r.git(&["write-tree"]);
    assert_eq!(r.shot("WORKTREE").tree(), tree);
}

#[test]
fn renames_of_a_large_folder_and_of_the_closest_files() {
    let r = Repo::new();
    let text = |id: &str, changed: usize| {
        (0..10)
            .map(|i| match i < changed {
                true => format!("changed {i} in {id}\n"),
                false => format!("line {i} of {id}\n"),
            })
            .collect::<String>()
    };
    let put = |path: String, text: &str| {
        let path = r.path.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    };
    // Both names of the files in a folder, and one name in many folders.
    for i in 0..1100 {
        put(format!("old/{i}.ts"), &text(&i.to_string(), 0));
    }
    for i in 0..40 {
        put(format!("old/{i}/index.ts"), &text(&format!("index {i}"), 0));
        put(format!("old/{i}/copy.ts"), "The same everywhere");
    }
    put("one".into(), &text("one", 0));
    let base = r.commit();
    fs::remove_dir_all(r.path.join("old")).unwrap();
    for i in 0..1100 {
        put(format!("new/{i}.ts"), &text(&i.to_string(), 1));
    }
    for i in 0..40 {
        put(format!("new/{i}/index.ts"), &text(&format!("index {i}"), 1));
        put(format!("new/{i}/copy.ts"), "The same everywhere");
    }
    // One file is not paired with two, and the closer one gets it.
    fs::remove_file(r.path.join("one")).unwrap();
    put("a".into(), &text("one", 3));
    put("b".into(), &text("one", 2));
    r.commit();
    let (head, before) = (r.shot("main"), r.shot(&base));
    let renames = |rename_pairs| {
        let reader = r.reader.clone().with_budgets(Budgets {
            rename_pairs,
            ..Default::default()
        });
        let view = reader.compare(&head, Some(&before)).unwrap();
        let paths = view.changed_paths().unwrap();
        let renamed = paths
            .iter()
            .filter_map(|(path, change)| Some((path.clone(), change.previous.clone()?)))
            .collect::<std::collections::BTreeMap<_, _>>();
        (renamed, paths["a"].status, view.notices.clone())
    };
    let (all, a, notices) = renames(Budgets::default().rename_pairs);
    assert_eq!((a, &notices[..]), (Status::Added, &[][..]));
    assert_eq!(all.len(), 1181);
    for (path, from) in &all {
        match path.strip_prefix("new/") {
            Some(rest) => assert_eq!(*from, format!("old/{rest}")),
            None => assert_eq!((path.as_str(), from.as_str()), ("b", "one")),
        }
    }
    // Over the limit, copies and files that kept a name of their own are still found.
    let (some, _, notices) = renames(100);
    assert_eq!(notices, [Notice::RenameLimit]);
    assert_eq!(some.len(), 1140);
    assert!(some.iter().all(|pair| all.get(pair.0) == Some(pair.1)));
    // Without the text of a file, as in a partial clone, what needs no text is found.
    let id = &head.files()["b"].id;
    fs::remove_file(r.path.join(".git/objects").join(&id[..2]).join(&id[2..])).unwrap();
    let (some, _, notices) = renames(999_999);
    assert_eq!(notices, [Notice::RenameLimit]);
    assert!(some.len() >= 40 && some.iter().all(|pair| all.get(pair.0) == Some(pair.1)));
}

#[test]
fn paths_without_line_diffs_and_unified_and_split_rows() {
    let r = Repo::new();
    r.file("old", "same\nmore\nend\n");
    r.file("gone", "remove\n");
    r.file("mode", "same");
    r.file("src", "a\nb\nc\n");
    let base = r.commit();
    fs::rename(r.path.join("old"), r.path.join("new")).unwrap();
    r.file("new", "same\nmore\nlast\n");
    fs::remove_file(r.path.join("gone")).unwrap();
    fs::set_permissions(r.path.join("mode"), fs::Permissions::from_mode(0o755)).unwrap();
    r.file("src", "a\ninsert\nextra\nc\n");
    r.file("binary", [0, 1, 2]);
    r.file("huge", vec![42; 3 << 20]);
    r.commit();
    let head = r.shot("main");
    let before = r.shot(&base);
    let view = r.reader.compare(&head, Some(&before)).unwrap();
    let paths = view.changed_paths().unwrap();
    assert_eq!(paths.len(), 6);
    assert_eq!(paths["new"].status, Status::Renamed);
    assert_eq!(paths["new"].previous.as_deref(), Some("old"));
    assert_eq!(paths["gone"].status, Status::Deleted);
    assert_eq!(paths["mode"].status, Status::Modified);
    assert_eq!(paths["binary"].status, Status::Added);
    assert_eq!(view.rows("old").unwrap().rows.last().unwrap().text, "last");
    assert_eq!(view.rows("gone").unwrap().rows[0].head, None);
    assert_eq!(view.rows("binary").unwrap().notices, [Notice::Binary]);
    assert_eq!(view.rows("huge").unwrap().notices, [Notice::Large]);
    let file = view.rows("src").unwrap();
    assert_eq!(
        file.rows
            .iter()
            .map(|r| (r.base, r.head))
            .collect::<Vec<_>>(),
        [
            (Some(1), Some(1)),
            (Some(2), None),
            (None, Some(2)),
            (None, Some(3)),
            (Some(3), Some(4))
        ]
    );
    let split = file.split();
    assert_eq!(split.len(), 4);
    assert_eq!(split[1].left.unwrap().text, "b");
    assert_eq!(split[1].right.unwrap().text, "insert");
    assert!(split[2].left.is_none());
    let unpaired = r.reader.compare(&head, None).unwrap().rows("src").unwrap();
    assert_eq!(unpaired.rows.len(), 4);
}

#[test]
fn worktree_is_raw_ignores_untracked_output_and_never_changes_git() {
    let r = Repo::new();
    r.file("tracked", "old");
    r.file(".gitignore", "ignored\n");
    r.commit();
    let base = r.shot("HEAD");
    r.file("tracked", "dirty");
    r.file("extra", "new");
    r.file("ignored", "ignored");
    r.file("big", vec![42; (1 << 20) + 1]);
    r.file(".gitattributes", "* filter=bad diff=bad\n");
    for key in [
        "filter.bad.clean",
        "filter.bad.smudge",
        "diff.bad.textconv",
        "core.fsmonitor",
        "credential.helper",
    ] {
        r.git(&["config", key, "touch RAN"]);
    }
    let objects = || r.git(&["cat-file", "--batch-all-objects", "--batch-check"]);
    let refs = || r.git(&["show-ref"]);
    let original = (
        objects(),
        refs(),
        fs::read(r.path.join(".git/index")).unwrap(),
    );
    let wt = r.shot("WORKTREE");
    assert_eq!(wt.untracked(), [".gitattributes", "big", "extra"]);
    assert!(wt.omitted().is_empty());
    assert!(wt.files()["big"].unavailable());
    assert!(!wt.files().contains_key("ignored"));
    assert_eq!(
        wt.files()["tracked"].id,
        r.git(&["hash-object", "--no-filters", "tracked"])
    );
    assert!(!r.path.join("RAN").exists());
    assert_eq!(
        original,
        (
            objects(),
            refs(),
            fs::read(r.path.join(".git/index")).unwrap()
        )
    );
    let view = r.reader.compare(&wt, Some(&base)).unwrap();
    assert_eq!(view.rows("tracked").unwrap().rows[1].text, "dirty");
    assert_eq!(view.rows("tracked").unwrap().notices, [Notice::RawFilter]);
    let big = view.rows("big").unwrap();
    assert!(big.notices.contains(&Notice::Large));
    assert_eq!(
        big.reason.as_deref(),
        Some(
            "1.1 MB, over the 1 MB for a file that Git does not track. After git add the limit is 16 MB"
        )
    );
    let less = r.reader.clone().with_budgets(Budgets {
        diff_bytes: 1 << 20,
        ..Default::default()
    });
    let view = less.compare(&wt, Some(&base)).unwrap();
    assert_eq!(
        view.rows("big").unwrap().reason.as_deref(),
        Some("1.1 MB, over the 1 MB that this view shows")
    );
    assert_eq!(
        r.reader
            .compare(&base, Some(&wt))
            .unwrap()
            .changed_paths()
            .unwrap()["extra"]
            .status,
        Status::Deleted
    );
}

#[test]
fn hostile_targets_and_bounded_reads() {
    let r = Repo::new();
    r.file("tracked", "ok");
    r.commit();
    for name in [
        "--help",
        "--output=bad",
        "HEAD:tracked",
        "../outside",
        "-c",
        "HEAD\nHEAD",
    ] {
        assert!(r.reader.snapshot(name).is_err());
    }
    let outside = r._tmp.path().join("outside");
    fs::write(&outside, "secret").unwrap();
    symlink("../outside", r.path.join("link")).unwrap();
    let wt = r.shot("WORKTREE");
    let view = r.reader.compare(&wt, None).unwrap();
    assert_eq!(view.rows("link").unwrap().rows[0].text, "../outside");
    assert!(view.rows("../outside").is_err());
    let start = Instant::now();
    assert!(
        r.reader
            .clone()
            .with_timeout(Duration::ZERO)
            .snapshot("HEAD")
            .is_err()
    );
    assert!(start.elapsed() < Duration::from_secs(1));
    for path in ["tracked", "new"] {
        let file = fs::File::create(r.path.join(path)).unwrap();
        file.set_len((16 << 20) + 1).unwrap();
    }
    let large = r.unhurried().snapshot("WORKTREE").unwrap();
    assert!(large.files()["tracked"].unavailable());
    // The other way round, the file on the screen is a short one.
    let small = r.shot("HEAD");
    let view = r.reader.compare(&small, Some(&large)).unwrap();
    assert_eq!(
        view.rows("tracked").unwrap().reason.as_deref(),
        Some("The old version has 16.1 MB, over the 16 MB that this view shows")
    );
    let view = r.reader.compare(&large, None).unwrap();
    for path in ["tracked", "new"] {
        assert_eq!(
            view.rows(path).unwrap().reason.as_deref(),
            Some("16.1 MB, over the 16 MB that this view shows")
        );
    }
}

impl Repo {
    fn code(&self) -> Code {
        Code::new(Arc::new(
            DirectoryStore::new(self._tmp.path().join("cache")).unwrap(),
        ))
    }
    fn scope(&self) -> &str {
        self.path.to_str().unwrap()
    }
    fn prepare(&self, payload: Value, n: u32) -> core::Result<core::Revision> {
        self.prepare_with(self.code(), payload, n)
    }
    fn prepare_with(&self, code: Code, payload: Value, n: u32) -> core::Result<core::Revision> {
        let prepared = code.prepare(core::Prepare {
            scope: self.scope(),
            number: n,
            payload,
            previous: None,
        })?;
        Ok(core::Revision {
            number: n,
            payload: prepared.payload,
            ..Default::default()
        })
    }
    async fn store(&self) -> core::Store {
        self.store_with(self.code()).await
    }
    async fn store_with(&self, code: Code) -> core::Store {
        core::Store::open(":memory:", vec![Arc::new(code)], core::Settings::default())
            .await
            .unwrap()
    }
    fn submission(&self, payload: Value, items: Vec<core::Item>) -> core::Submission {
        core::Submission {
            scope: self.scope().into(),
            kind: "code".into(),
            agent: "test".into(),
            mode: core::Mode::Blocking,
            follows: None,
            title: "Read".into(),
            why: String::new(),
            summary: String::new(),
            payload,
            items,
            options: None,
        }
    }
}
fn item(target: Value) -> core::Item {
    core::Item {
        id: String::new(),
        section: Some("Follow the request".into()),
        note: String::new(),
        target,
        added_by: None,
        origin: None,
    }
}
fn next(id: core::Id, payload: Value) -> core::RevisionInput {
    core::RevisionInput {
        review: id,
        payload,
        why: String::new(),
        notes: String::new(),
        items: None,
        options: None,
        addresses: vec![],
    }
}

#[test]
fn discussion_remapping_compares_only_the_selected_source_bytes() {
    let r = Repo::new();
    r.file("bytes", b"abc\n\x80\xef\xbf\xbd\xea\x80Z\n");
    r.commit();
    let one = r.prepare(json!({"head":"HEAD"}), 1).unwrap();
    r.file("bytes", b"abc\r\n\x81\xef\xbf\xbd\xe1\x80Z\n");
    r.commit();
    let two = r.prepare(json!({"head":"HEAD"}), 2).unwrap();
    let code = r.code();
    for (lines, columns, expected, survives) in [
        ([1, 1], [4, 4], "\n", false),
        ([1, 1], [1, 3], "abc", true),
        ([2, 2], [1, 1], "�", false),
        ([2, 2], [2, 2], "�", true),
        ([2, 2], [3, 3], "�", false),
        ([2, 2], [4, 4], "Z", true),
        ([2, 2], [2, 4], "��Z", false),
    ] {
        let location = json!({"path":"bytes","lines":lines,"columns":columns});
        let anchor = code
            .anchor(r.scope(), Some(&one), location.clone())
            .unwrap();
        assert_eq!(anchor.quote.as_deref(), Some(expected));
        let mapped = code.remap(r.scope(), &one, &two, &anchor).unwrap();
        assert_eq!(mapped.is_some(), survives, "{location}");
    }
}

#[test]
fn discussion_legacy_lf_quotes_require_unchanged_original_separators() {
    let r = Repo::new();
    r.file("f", "one\r\ntwo\nthree\r\n");
    r.commit();
    let one = r.prepare(json!({"head":"HEAD"}), 1).unwrap();
    let code = r.code();
    let mut legacy = code
        .anchor(r.scope(), Some(&one), json!({"path":"f","lines":[1,3]}))
        .unwrap();
    legacy.quote = Some("one\ntwo\nthree".into());
    r.file("f", "intro\none\r\ntwo\nthree\r\n");
    r.commit();
    let two = r.prepare(json!({"head":"HEAD"}), 2).unwrap();
    let moved = code.remap(r.scope(), &one, &two, &legacy).unwrap().unwrap();
    assert_eq!(moved.data["lines"], json!([2, 4]));
    assert_eq!(moved.quote.as_deref(), Some("one\r\ntwo\nthree"));
    r.file("f", "one\ntwo\nthree\r\n");
    r.commit();
    let three = r.prepare(json!({"head":"HEAD"}), 3).unwrap();
    assert!(
        code.remap(r.scope(), &one, &three, &legacy)
            .unwrap()
            .is_none()
    );
}

#[test]
fn discussion_legacy_quote_at_the_size_limit_can_still_move() {
    let r = Repo::new();
    let first = "x".repeat(65534);
    r.file("f", format!("{first}\r\ny\n"));
    r.commit();
    let one = r.prepare(json!({"head":"HEAD"}), 1).unwrap();
    let legacy = core::Anchor {
        summary: "f:1-2".into(),
        source: None,
        quote: Some(format!("{first}\ny")),
        data: json!({"path":"f","lines":[1,2]}),
    };
    let code = r.code();
    assert!(
        code.anchor(r.scope(), Some(&one), legacy.data.clone())
            .is_err()
    );
    r.file("f", format!("intro\n{first}\r\ny\n"));
    r.commit();
    let two = r.prepare(json!({"head":"HEAD"}), 2).unwrap();
    let moved = code.remap(r.scope(), &one, &two, &legacy).unwrap().unwrap();
    assert_eq!(moved.data["lines"], json!([2, 3]));
    assert_eq!(moved.quote.as_deref(), legacy.quote.as_deref());
}

#[test]
fn discussion_base_path_follows_both_renames_and_rebased_lines() {
    let r = Repo::new();
    r.file("before", "first\nselected\nlast\n");
    let base = r.commit();
    r.git(&["mv", "before", "after"]);
    r.commit();
    let one = r.prepare(json!({"head":"HEAD","base":base}), 1).unwrap();
    r.git(&["switch", "-c", "rebased", &base]);
    r.git(&["mv", "before", "before-again"]);
    r.file("before-again", "prefix\nfirst\nselected\nlast\n");
    let next_base = r.commit();
    r.git(&["mv", "before-again", "after-again"]);
    r.commit();
    let two = r
        .prepare(json!({"head":"HEAD","base":next_base}), 2)
        .unwrap();
    let code = r.code();
    for side in ["base", "head"] {
        for path in ["before", "after"] {
            for lines in [json!([2, 2]), Value::Null] {
                let requested = json!({"path":path,"side":side,"lines":lines});
                let anchor = code.anchor(r.scope(), Some(&one), requested).unwrap();
                let mapped = code.remap(r.scope(), &one, &two, &anchor).unwrap().unwrap();
                assert_eq!(mapped.data["path"], "after-again");
                assert_eq!(mapped.data["side"], side);
                assert_eq!(mapped.quote, anchor.quote);
                if lines.is_array() {
                    let source = anchor.source.unwrap();
                    assert_eq!(
                        source["path"],
                        if side == "base" { "before" } else { "after" }
                    );
                    assert_eq!(source["commit"], one.payload[side]["commit"]);
                    assert_eq!(mapped.data["lines"], json!([3, 3]));
                    assert_eq!(mapped.quote.as_deref(), Some("selected"));
                }
            }
        }
    }
}

#[test]
fn discussion_exploration_recovers_the_source_before_trying_the_other_side() {
    let r = Repo::new();
    r.file(
        "before",
        "unchanged first line\nselected\nunchanged last line\n",
    );
    let base = r.commit();
    r.git(&["mv", "before", "after"]);
    r.file(
        "after",
        "unchanged first line\nchanged\nunchanged last line\n",
    );
    r.commit();
    let comparison = r.prepare(json!({"head":"HEAD","base":base}), 1).unwrap();
    let single = r.prepare(json!({"head":base}), 2).unwrap();
    let code = r.code();
    let original = code
        .anchor(
            r.scope(),
            Some(&comparison),
            json!({"path":"after","side":"base","lines":[2,2]}),
        )
        .unwrap();
    // A review revision never changes sides to recover a missing base.
    assert!(
        code.remap(r.scope(), &comparison, &single, &original)
            .unwrap()
            .is_none()
    );
    let moved = code
        .remap_exploration(r.scope(), &comparison, &single, &original)
        .unwrap()
        .unwrap();
    assert_eq!(moved.data["side"], "head");
    assert_eq!(moved.data["path"], "before");
    assert_eq!(moved.quote.as_deref(), Some("selected"));
    // Returning to the comparison must use its canonical display path.
    let back = code
        .remap_exploration(r.scope(), &single, &comparison, &moved)
        .unwrap()
        .unwrap();
    assert_eq!(back.data, original.data);
    assert_eq!(back.quote, original.quote);
}

#[test]
fn snapshots_remember_the_ref_git_resolved_at_capture() {
    let r = Repo::new();
    r.file("source", "before");
    let before = r.commit();
    r.file("source", "after");
    let after = r.commit();
    r.git(&["branch", "shared"]);
    let branch = r.reader.capture("shared").unwrap();
    r.git(&["tag", "-a", "shared", "-m", "release", &before]);
    assert_eq!(branch["requested"], "refs/heads/shared");
    assert_eq!(branch, r.reader.capture("refs/heads/shared").unwrap());
    assert_eq!(branch["commit"], after);

    let review = r
        .prepare(json!({"head":"heads/shared","base":"shared"}), 1)
        .unwrap();
    assert_eq!(review.payload["head"]["requested_ref"], "refs/heads/shared");
    assert_eq!(review.payload["head"]["commit"], after);
    assert_eq!(review.payload["base"]["requested_ref"], "refs/tags/shared");
    assert_eq!(review.payload["base"]["commit"], before);
    assert_eq!(
        r.reader.capture("shared").unwrap()["requested"],
        "refs/tags/shared"
    );

    let remote = "refs/remotes/origin/main";
    r.git(&["update-ref", remote, &before]);
    assert_eq!(
        r.reader.capture("origin/main").unwrap()["requested"],
        remote
    );
    assert!(r.reader.refs().unwrap().iter().any(|name| name == remote));

    r.git(&["tag", &after, &before]);
    for name in ["HEAD", &after, "main^0"] {
        let side = r.reader.capture(name).unwrap();
        assert_eq!(side["commit"], after);
        assert_eq!(side["requested"], name);
        assert!(side["requested_ref"].is_null());
    }
    assert_eq!(
        r.reader.capture(&format!("refs/tags/{after}")).unwrap()["commit"],
        before
    );
}

#[test]
fn too_many_remote_names_leave_the_local_branches() {
    let r = Repo::new();
    r.file("source", "one");
    let commit = r.commit();
    r.git(&["branch", "local"]);
    let packed: String = (0..150_000)
        .map(|i| format!("{commit} refs/remotes/origin/{i:0220}\n"))
        .collect();
    r.file(".git/packed-refs", packed);
    let names = r.reader.refs().unwrap();
    assert_eq!(names.last().unwrap(), "refs/tags/..");
    let listed = &names[..names.len() - 1];
    assert!(listed.iter().any(|name| name == "refs/heads/local"));
    assert!(listed.iter().all(|name| name.starts_with("refs/heads/")));
}

#[test]
fn merge_base_direct_and_independent_repeatable_pins() {
    let r = Repo::new();
    r.file("common", "a");
    let fork = r.commit();
    r.git(&["branch", "topic"]);
    r.file("main", "b");
    let tip = r.commit();
    r.git(&["switch", "-q", "topic"]);
    r.file("feature", "c");
    let head = r.commit();
    let one = r.prepare(json!({"base":"main","head":"HEAD"}), 1).unwrap();
    assert_eq!(one.payload["base"]["commit"], fork);
    assert_eq!(one.payload["base"]["requested_commit"], tip);
    assert_eq!(one.payload["head"]["commit"], head);
    r.file("extra", "d");
    let next = r.commit();
    let two = r
        .prepare(json!({"base":"main","head":"topic","compare":"direct"}), 2)
        .unwrap();
    assert_eq!(two.payload["base"]["commit"], tip);
    let code = r.code();
    r.file(
        ".git/hooks/reference-transaction",
        "#!/bin/sh\ntouch RAN\nexit 1\n",
    );
    fs::set_permissions(
        r.path.join(".git/hooks/reference-transaction"),
        fs::Permissions::from_mode(0o755),
    )
    .unwrap();
    for rev in [&two, &one, &two, &one] {
        code.pin(r.scope(), 7, rev).unwrap();
    }
    assert!(!r.path.join("RAN").exists());
    for (suffix, commit) in [
        ("1-head", head),
        ("1-base", fork),
        ("1-requested", tip),
        ("2-head", next),
    ] {
        assert_eq!(
            r.git(&["rev-parse", &format!("refs/review-master/7/{suffix}")]),
            commit
        );
    }
    code.pin(r.scope(), 70, &two).unwrap();
    r.git(&["-c", "core.hooksPath=/dev/null", "pack-refs", "--all"]);
    for _ in 0..2 {
        code.cleanup(r.scope(), 7).unwrap();
    }
    assert!(r.git(&["for-each-ref", "refs/review-master/7"]).is_empty());
    assert!(!r.git(&["for-each-ref", "refs/review-master/70"]).is_empty());
}

#[test]
fn a_kept_base_has_its_name_only_while_that_means_it() {
    // What a revision without a base says of it: its name, ref and commit.
    let revise = |r: &Repo, head: &str, first: &core::Revision| {
        let prepared = r
            .code()
            .prepare(core::Prepare {
                scope: r.scope(),
                number: 2,
                payload: json!({ "head": head }),
                previous: Some(first),
            })
            .unwrap();
        let base = prepared.payload["base"].clone();
        assert_eq!(
            base["requested_commit"],
            first.payload["base"]["requested_commit"]
        );
        (base["requested"].clone(), base["requested_ref"].clone())
    };
    let named = |name: &str| (json!(name), Value::Null);

    // A fix on top.
    let r = Repo::new();
    r.file("a", "1");
    let start = r.commit();
    r.file("a", "2");
    let change = r.commit();
    let first = r
        .prepare(json!({"head":"HEAD","base":"HEAD~1"}), 1)
        .unwrap();
    assert_eq!(revise(&r, "HEAD", &first), named("HEAD~1"));
    r.file("a", "3");
    r.commit();
    assert_eq!(revise(&r, "HEAD", &first), named(&start));

    // The working tree, committed in between.
    r.git(&["reset", "-q", "--hard", &change]);
    r.file("a", "4");
    let first = r
        .prepare(json!({"head":"WORKTREE","base":"HEAD"}), 1)
        .unwrap();
    assert_eq!(revise(&r, "WORKTREE", &first), named("HEAD"));
    r.commit();
    r.file("a", "5");
    assert_eq!(revise(&r, "WORKTREE", &first), named(&change));
    r.commit();

    // A branch that is rebased on what came to main.
    r.git(&["switch", "-q", "-c", "feat"]);
    r.file("feat", "1");
    r.commit();
    let first = r.prepare(json!({"head":"feat","base":"main"}), 1).unwrap();
    let main = first.payload["base"]["requested_commit"].as_str().unwrap();
    assert_eq!(
        revise(&r, "feat", &first),
        (json!("main"), json!("refs/heads/main"))
    );
    r.git(&["switch", "-q", "main"]);
    r.file("b", "1");
    r.commit();
    r.git(&["rebase", "-q", "main", "feat"]);
    assert_eq!(revise(&r, "feat", &first), named(main));
}

#[test]
fn a_shallow_clone_is_compared_unless_the_base_could_be_another() {
    let r = Repo::new();
    let mut n = 0;
    let mut commit = |parents: &[&str]| {
        n += 1;
        r.file("a", n.to_string());
        r.git(&["add", "a"]);
        let tree = r.git(&["write-tree"]);
        let mut args = vec!["commit-tree", "-m", "x", &tree];
        args.extend(parents.iter().flat_map(|p| ["-p", p]));
        r.git(&args)
    };
    let root = commit(&[]);
    let fork = commit(&[&root]);
    let main = commit(&[&fork]);
    let topic = commit(&[&fork]);
    // It goes back to the root on one way and to the fork on the other.
    let first = commit(&[&root]);
    let merged = commit(&[&first, &topic]);
    let unrelated = commit(&[]);
    // Without the parents of main, the fork seems to be a second base.
    let left = commit(&[&main, &fork]);
    let right = commit(&[&main, &fork]);
    for (cut, base, head, expected) in [
        (&[&fork][..], &main, &topic, Some(&fork)),
        (&[&main, &topic], &main, &topic, None),
        // What is here says the root.
        (&[&topic], &main, &merged, None),
        (&[], &main, &merged, Some(&fork)),
        (&[&main], &left, &right, None),
        (&[&fork], &left, &right, Some(&main)),
        // The base is before the head on a way that is here.
        (&[&topic], &first, &merged, Some(&first)),
    ] {
        let cut: String = cut.iter().map(|c| format!("{c}\n")).collect();
        r.file(".git/shallow", cut);
        let done = r.prepare(json!({"base":base,"head":head}), 1);
        match expected {
            Some(expected) => assert_eq!(done.unwrap().payload["base"]["commit"], **expected),
            None => {
                let error = done.err().unwrap().to_string();
                assert!(error.contains("--deepen"), "{error}");
                assert!(error.contains("direct"), "{error}");
            }
        }
    }
    // All of both histories is here, and they have nothing in common.
    r.file(".git/shallow", format!("{main}\n"));
    let error = r.prepare(json!({"base":unrelated,"head":root}), 1);
    let error = error.err().unwrap().to_string();
    assert!(error.contains("no common ancestor"), "{error}");
}

#[test]
fn missing_objects_shallow_unrelated_and_empty_diffs() {
    let r = Repo::new();
    r.file("a", "a");
    let base = r.commit();
    assert!(r.prepare(json!({"base":"HEAD","head":"HEAD"}), 1).is_err());
    r.git(&["switch", "--orphan", "other"]);
    r.file("b", "b");
    let head = r.commit();
    let error = r
        .prepare(json!({"base":base,"head":"HEAD"}), 1)
        .unwrap_err()
        .to_string();
    assert!(error.contains("direct"), "{error}");
    r.prepare(json!({"base":base,"head":head,"compare":"direct"}), 1)
        .unwrap();
    r.file(".git/shallow", format!("{head}\n"));
    assert_eq!(
        r.reader.snapshot("HEAD").unwrap().commit(),
        Some(head.as_str())
    );
    let older = r.reader.snapshot("HEAD~1").unwrap_err().to_string();
    assert!(older.contains("shallow"), "{older}");
    fs::remove_file(r.path.join(".git/shallow")).unwrap();
    let blob = r.git(&["rev-parse", "HEAD:b"]);
    fs::remove_file(
        r.path
            .join(format!(".git/objects/{}/{}", &blob[..2], &blob[2..])),
    )
    .unwrap();
    // The commit was read before, and its list is kept for a while.
    forget(Duration::ZERO);
    assert!(
        r.reader
            .snapshot("HEAD")
            .unwrap_err()
            .to_string()
            .contains(&blob)
    );
}

#[tokio::test]
async fn coverage_by_side_and_metadata_is_private_advice() {
    let r = Repo::new();
    r.file("context", "look here\n");
    r.file("edit", "unchanged\nold\n");
    r.file("mode", "same\n");
    let base = r.commit();
    r.file("edit", "unchanged\nnew\n");
    r.file("large", "line\n".repeat(5000));
    r.file("absent", "new\n");
    r.file("empty", "");
    r.file("binary", [0, 1]);
    fs::set_permissions(r.path.join("mode"), fs::Permissions::from_mode(0o755)).unwrap();
    r.commit();
    let db = r.store().await;
    let payload = json!({"base":base,"head":"HEAD"});
    let items = vec![
        item(json!({"path":"context"})),
        item(json!({"path":"./large","lines":[[1,1]]})),
        item(json!({"path":"edit","lines":[[1,1]]})),
        item(json!({"path":"mode","lines":[[1,1]]})),
        item(json!({"path":"binary"})),
    ];
    let rec = db
        .submit("s".into(), None, r.submission(payload.clone(), items))
        .await
        .unwrap();
    assert_eq!(rec.revision.items.len(), 5);
    assert_eq!(rec.revision.items[1].target["path"], "large");
    let warnings = &rec.revision.warnings;
    assert!(
        warnings.contains(
            &json!({"code":"unlisted_changes","paths":["absent","edit","empty","large","mode"]})
        ),
        "{warnings:?}"
    );
    assert!(warnings.contains(&json!({"code":"range_outside_change","item":"it_3","lines":[1,1]})));
    assert!(
        db.view(rec.review, None)
            .await
            .unwrap()
            .revision
            .warnings
            .is_empty()
    );
    let items = ["absent", "empty", "binary", "mode"].map(|path| item(json!({"path":path})));
    let mut items = items.to_vec();
    items.push(item(json!({"path":"large","lines":[[1,5000]]})));
    items.push(item(
        json!({"path":"edit","lines":[[2,2]],"base_lines":[[2,2]]}),
    ));
    let rec = db
        .submit("s".into(), None, r.submission(payload, items))
        .await
        .unwrap();
    assert!(rec.revision.warnings.is_empty());
    let invalid = r.submission(
        json!({"head":"HEAD"}),
        vec![item(json!({"path":"../file"}))],
    );
    assert!(db.submit("s".into(), None, invalid).await.is_err());
}

#[tokio::test]
async fn a_refused_target_says_which_item_and_what_is_wrong() {
    let r = Repo::new();
    r.file("a", "1\n2\n");
    r.file("gone", "1\n");
    r.commit();
    r.file("a", "1\n2\n3\n");
    r.file("binary", "\0");
    fs::remove_file(r.path.join("gone")).unwrap();
    r.commit();
    let db = r.store().await;
    let head = json!({"head":"HEAD"});
    let both = json!({"base":"HEAD~1","head":"HEAD"});
    for (payload, target, problem) in [
        (
            &head,
            json!({"path":"b","lines":[[1,2]]}),
            "item core: the file b is not in head",
        ),
        (
            &both,
            json!({"path":"b"}),
            "item core: the file b is not in head or base",
        ),
        (
            &head,
            json!({"path":"a","lines":[[1,1],[2,9]]}),
            "item core: lines 2–9 of a, but the file has 3 lines in head",
        ),
        (
            &both,
            json!({"path":"a","lines":[[3,3]],"base_lines":[[3,3]]}),
            "item core: base_lines 3–3 of a, but the file has 2 lines in base",
        ),
        (
            &head,
            json!({"path":"a","base_lines":[[1,1]]}),
            "item core: base_lines 1–1 of a, but the submission has no base",
        ),
        (
            &both,
            json!({"path":"gone","lines":[[1,1]]}),
            "item core: lines 1–1 of gone, but the file is not in head",
        ),
        (
            &head,
            json!({"path":"binary","lines":[[1,1]]}),
            "item core: lines 1–1 of binary, but its lines cannot be read: Binary",
        ),
    ] {
        let mut item = item(target);
        item.id = "core".into();
        let input = r.submission(payload.clone(), vec![item]);
        let refused = db.submit("s".into(), None, input).await.unwrap_err();
        assert!(refused.to_string().contains(problem), "{refused}");
    }
}

#[tokio::test]
async fn amendments_distinguish_identical_edits_at_different_targets() {
    let r = Repo::new();
    for value in ["old", "new"] {
        let read = format!("read\n{value}\n");
        let write = format!("write\n{value}\n");
        r.file("read", &read);
        r.file("write", &write);
        r.file("both", read + &write);
        r.commit();
    }
    let db = r.store().await;
    let payload = json!({"head":"HEAD","base":"HEAD~1"});
    let items = vec![
        item(json!({"path":"read"})),
        item(json!({"path":"both","lines":[[2,2]]})),
    ];
    let one = db
        .submit("author".into(), None, r.submission(payload.clone(), items))
        .await
        .unwrap();
    let id = one.review;
    for name in ["it_1", "it_2"] {
        db.check(id, 1, name.into(), true).await.unwrap();
    }
    let mut items = one.revision.items.clone();
    items[0].target = json!({"path":"write"});
    items[1].target = json!({"path":"both","lines":[[4,4]]});

    // A new revision compares content, even with an explicit replacement list.
    let mut revision = next(id, payload);
    revision.items = Some(items);
    let two = db.revise("editor".into(), None, revision).await.unwrap();
    assert_eq!(two.carried, ["it_1", "it_2"]);
    assert!(two.revision.changed.is_empty());

    // Point the same ids back at the original targets within that revision.
    let edit = core::Amendment {
        review: id,
        revision: 2,
        mode: None,
        title: None,
        why: None,
        notes_why: None,
        summary: None,
        items: Some(one.revision.items),
    };
    let amended = db.amend("editor".into(), None, edit).await.unwrap();
    assert_eq!(json!(amended.revision.changed), json!(["it_1", "it_2"]));
    assert!(db.view(id, None).await.unwrap().checks.is_empty());
    assert_eq!(db.view(id, Some(1)).await.unwrap().checks.len(), 2);
}

#[tokio::test]
async fn amendments_keep_checks_for_oversized_worktree_targets() {
    let r = Repo::new();
    r.file("large", "before");
    r.commit();
    fs::File::create(r.path.join("large"))
        .unwrap()
        .set_len(SmallFiles.budgets().file_bytes as u64 + 1)
        .unwrap();
    let code = r.code().with_configuration(Arc::new(SmallFiles));
    let db = r.store_with(code).await;
    let payload = json!({"head":"WORKTREE","base":"HEAD"});
    let items = vec![item(json!({"path":"large"}))];
    let one = db
        .submit("author".into(), None, r.submission(payload.clone(), items))
        .await
        .unwrap();
    let id = one.review;
    db.check(id, 1, "it_1".into(), true).await.unwrap();
    let mut moved = one.revision.items[0].clone();
    moved.target = json!({"path":"./large"});
    moved.section = Some("Details".into());
    moved.note = "Read last".into();
    let edit = core::Amendment {
        review: id,
        revision: 1,
        mode: None,
        title: None,
        why: None,
        notes_why: None,
        summary: None,
        items: Some(vec![moved]),
    };
    let amended = db.amend("editor".into(), None, edit).await.unwrap();
    assert!(amended.revision.changed.is_empty());
    let view = db.view(id, None).await.unwrap();
    assert!(view.checks.contains_key("it_1"));
    let item = &view.revision.items[0];
    assert_eq!(item.added_by, one.revision.items[0].added_by);
    assert_eq!(item.note, "Read last");
    assert_eq!(item.section.as_deref(), Some("Details"));

    // The unavailable bytes still cannot establish continuity across revisions.
    let two = db
        .revise("editor".into(), None, next(id, payload))
        .await
        .unwrap();
    assert!(two.carried.is_empty());
    assert!(two.revision.changed.contains("it_1"));
}

#[tokio::test]
async fn rebase_maps_read_ranges_and_threads_but_changed_content_resets() {
    let r = Repo::new();
    r.file("code", "one\nold\nend\n");
    r.file("context", "first");
    let base = r.commit();
    r.file("code", "one\nnew\nend\n");
    r.commit();
    let db = r.store().await;
    let items = vec![
        item(json!({"path":"code","lines":[[2,2]]})),
        item(json!({"path":"context"})),
        item(json!({"path":"code"})),
    ];
    let one = db
        .submit(
            "s".into(),
            None,
            r.submission(json!({"head":"HEAD","base":base}), items),
        )
        .await
        .unwrap();
    for name in ["it_1", "it_2", "it_3"] {
        db.check(one.review, 1, name.into(), true).await.unwrap();
    }
    let anchor = r
        .code()
        .anchor(
            r.scope(),
            Some(&one.revision),
            json!({"path":"code","lines":[2,2]}),
        )
        .unwrap();
    assert_eq!(anchor.quote.as_deref(), Some("new"));
    r.git(&["switch", "-c", "rebased", &base]);
    r.file("code", "prefix\none\nold\nend\n");
    r.file("context", "rewritten");
    let updated = r.commit();
    r.file("code", "prefix\none\nnew\nend\n");
    r.commit();
    let payload = json!({"head":"HEAD","base":updated});
    let two = db
        .revise("s".into(), None, next(one.review, payload.clone()))
        .await
        .unwrap();
    assert_eq!(two.carried, ["it_1", "it_3"]);
    assert_eq!(two.revision.items[0].target["lines"], json!([[3, 3]]));
    let mapped = r
        .code()
        .remap(r.scope(), &one.revision, &two.revision, &anchor)
        .unwrap()
        .unwrap();
    assert_eq!(mapped.data["lines"], json!([3, 3]));
    r.file("code", "prefix\none\ndifferent\nend\n");
    r.commit();
    let three = db
        .revise("s".into(), None, next(one.review, payload))
        .await
        .unwrap();
    assert!(three.carried.is_empty());
    assert!(
        r.code()
            .remap(r.scope(), &one.revision, &three.revision, &anchor)
            .unwrap()
            .is_none()
    );
}

#[tokio::test]
async fn vanished_owner_targets_are_retained_for_both_kinds_of_revision() {
    for explicit in [false, true] {
        let r = Repo::new();
        r.file("gone", "old\n");
        r.file("keep", "here");
        r.commit();
        let db = r.store().await;
        let one = db
            .submit(
                "s".into(),
                None,
                r.submission(json!({"head":"HEAD"}), vec![]),
            )
            .await
            .unwrap();
        let items = db
            .add_own_items(
                None,
                core::Target::Review {
                    review: one.review,
                    revision: 1,
                },
                vec![item(json!({"path":"gone","lines":[[1,1]]}))],
            )
            .await
            .unwrap();
        db.check(one.review, 1, items[0].id.clone(), true)
            .await
            .unwrap();
        fs::remove_file(r.path.join("gone")).unwrap();
        r.commit();
        let mut rev = next(one.review, json!({"head":"HEAD"}));
        if explicit {
            rev.items = Some(items);
        }
        let two = db.revise("s".into(), None, rev).await.unwrap();
        assert!(two.carried.is_empty());
        assert_eq!(two.revision.items[0].target["missing"], true);
    }
}

#[tokio::test]
async fn worktree_submission_only_pins_the_existing_checkout() {
    let r = Repo::new();
    r.file("tracked", "old");
    r.commit();
    r.file("tracked", "new");
    r.file("other", "extra");
    let state = || {
        (
            r.git(&["show-ref"]),
            r.git(&["cat-file", "--batch-all-objects", "--batch-check"]),
        )
    };
    let before = state();
    let rec = r
        .store()
        .await
        .submit(
            "s".into(),
            None,
            r.submission(json!({"head":"WORKTREE"}), vec![]),
        )
        .await
        .unwrap();
    assert_eq!(rec.revision.payload["head"]["untracked"], json!(["other"]));
    r.file("other", "later");
    let (head, base) = r.code().snapshots(r.scope(), &rec.revision).unwrap();
    assert!(base.is_none());
    assert_eq!(
        r.reader
            .compare(&head, None)
            .unwrap()
            .rows("other")
            .unwrap()
            .rows[0]
            .text,
        "extra"
    );
    let after = state();
    assert_eq!(after.1, before.1);
    assert_eq!(
        after.0,
        format!(
            "{}\n{} refs/review-master/{}/1-head",
            before.0,
            r.git(&["rev-parse", "HEAD"]),
            rec.review
        )
    );
}

#[tokio::test]
async fn policy_notice_follows_the_comparison_even_when_files_leave_the_directory() {
    let r = Repo::new();
    fs::create_dir(r.path.join(".review-master")).unwrap();
    r.file(".review-master/guidance.md", "old guidance");
    r.file(".review-master/other", "unchanged");
    let base = r.commit();
    r.git(&["mv", ".review-master/guidance.md", "notes.md"]);
    r.commit();
    let db = r.store().await;
    let request = r.submission(json!({"head":"HEAD","base":base}), vec![]);
    let receipt = db.submit("s".into(), None, request).await.unwrap();
    assert!(receipt.revision.items.is_empty());
    assert_eq!(
        receipt.revision.payload["policy_notice"],
        json!({"paths":[".review-master/guidance.md"]})
    );
    let snapshot = db
        .revise(
            "s".into(),
            None,
            next(receipt.review, json!({"head":"HEAD","base":null})),
        )
        .await
        .unwrap();
    assert!(snapshot.revision.payload["policy_notice"].is_null());
    assert!(snapshot.revision.items.is_empty());
}

/// A small limit for each file, so that one over it takes no time to hash.
struct SmallFiles;
impl Configuration for SmallFiles {
    fn budgets(&self) -> Budgets {
        Budgets {
            file_bytes: 64 << 10,
            ..Default::default()
        }
    }
    fn policy(&self, _: &Reader) -> core::Result<Policy> {
        Ok(Policy {
            sets: Code::default_options(),
            rules: Value::Null,
            warnings: vec![],
            default_mode: core::Mode::Blocking,
            require_blocking: false,
            require_read: false,
            blocking_paths: Default::default(),
        })
    }
}

#[test]
fn policy_notice_uses_the_fingerprint_of_omitted_worktree_content() {
    let r = Repo::new();
    let prepare = |payload, n| {
        r.prepare_with(
            r.code().with_configuration(Arc::new(SmallFiles)),
            payload,
            n,
        )
    };
    let policy = ".review-master/guidance.md";
    fs::create_dir(r.path.join(".review-master")).unwrap();
    let original = vec![b'a'; SmallFiles.budgets().file_bytes + 1];
    r.file(policy, &original);
    let base = r.commit();
    r.file(policy, "temporary guidance");
    r.commit();

    // Restoring the original bytes does not put them in the snapshot store.
    // The fingerprint still identifies the same content as the comparison base.
    r.file(policy, &original);
    let request = json!({"head":"WORKTREE","base":base});
    assert!(matches!(
        prepare(request.clone(), 1),
        Err(core::Error::Invalid(message)) if message.contains("no changes between snapshots")
    ));

    r.file("other", "change");
    let restored = prepare(request.clone(), 1).unwrap();
    let (head, _) = r.code().snapshots(r.scope(), &restored).unwrap();
    assert!(head.files()[policy].unavailable());
    assert_eq!(restored.payload["stats"]["files"], 1);
    assert!(restored.payload["policy_notice"].is_null());

    let mut changed = original;
    changed[0] = b'b';
    r.file(policy, changed);
    let edited = prepare(request, 2).unwrap();
    assert_eq!(edited.payload["stats"]["files"], 2);
    assert_eq!(edited.payload["policy_notice"], json!({"paths":[policy]}));
}

#[tokio::test]
#[ignore = "manual code review budget measurement"]
async fn submit_twenty_files() {
    let r = Repo::new();
    r.file("start", "base");
    let base = r.commit();
    let mut items = vec![];
    for i in 0..20 {
        let name = format!("file{i}");
        r.file(&name, "code\n".repeat(250));
        items.push(item(json!({"path":name,"lines":[[1,250]]})));
    }
    r.commit();
    let db = r.store().await;
    let t = Instant::now();
    let receipt = db
        .submit(
            "s".into(),
            None,
            r.submission(json!({"base":base,"head":"HEAD"}), items),
        )
        .await
        .unwrap();
    eprintln!("submit 20 files, 5000 lines: {:?}", t.elapsed());
    assert!(receipt.revision.warnings.is_empty());
}

#[test]
fn rejects_hostile_tree_components_and_symlinked_pin_directory() {
    let r = Repo::new();
    r.file("ok", "plain");
    r.commit();
    let blob = r.git(&["rev-parse", "HEAD:ok"]);
    let mut bytes = b"100644 ../outside\0".to_vec();
    for i in (0..blob.len()).step_by(2) {
        bytes.push(u8::from_str_radix(&blob[i..i + 2], 16).unwrap());
    }
    r.file("bad-tree", bytes);
    let tree = r.git(&["hash-object", "-w", "--literally", "-t", "tree", "bad-tree"]);
    let commit = r.git(&["commit-tree", &tree, "-m", "unsafe tree"]);
    let shot = r.shot(&commit);
    assert!(shot.files().is_empty());
    assert_eq!(shot.omitted(), ["../outside"]);
    let revision = r.prepare(json!({"head":"HEAD"}), 1).unwrap();
    let outside = r._tmp.path().join("outside");
    fs::create_dir(&outside).unwrap();
    symlink(&outside, r.path.join(".git/refs/review-master")).unwrap();
    assert!(r.code().pin(r.scope(), 1, &revision).is_err());
    assert_eq!(fs::read_dir(outside).unwrap().count(), 0);
}

#[test]
fn sha256_commit_and_worktree_agree() {
    let r = Repo::plain();
    r.git(&["init", "-q", "-b", "main", "--object-format=sha256"]);
    r.file("file", "bytes\n");
    fs::create_dir_all(r.path.join("dir/sub")).unwrap();
    r.file("dir/sub/file", "inner");
    r.file("dir.txt", "other");
    let id = r.commit();
    let shot = r.shot("HEAD");
    assert_eq!(shot.commit(), Some(id.as_str()));
    assert_eq!(shot.files()["file"].id.len(), 64);
    assert_eq!(shot.files(), r.shot("WORKTREE").files());
    assert_eq!(shot.tree(), r.shot("WORKTREE").tree());
}

#[test]
fn linked_worktrees_and_bare_repositories_read_the_same_commit() {
    let r = Repo::new();
    r.file("file", "bytes\n");
    r.commit();
    let linked = r._tmp.path().join("linked");
    r.git(&[
        "worktree",
        "add",
        "-q",
        "--detach",
        linked.to_str().unwrap(),
        "HEAD",
    ]);
    // As Git writes it with worktree.useRelativePaths.
    let back = r.path.join(".git/worktrees/linked/gitdir");
    fs::write(back, "../../../../linked/.git\n").unwrap();
    let bare = r._tmp.path().join("bare");
    r.git(&["clone", "-q", "--bare", ".", bare.to_str().unwrap()]);
    // Its configuration can name a tree that holds something else.
    git(&bare, &["config", "core.bare", "false"]);
    git(&bare, &["config", "core.worktree", r.scope()]);
    let reader = r.code().reader(bare.to_str().unwrap()).unwrap();
    let error = reader.snapshot("WORKTREE").unwrap_err().to_string();
    assert!(error.contains("no working tree"), "{error}");
    git(&bare, &["config", "--unset", "core.worktree"]);
    git(&bare, &["config", "core.bare", "true"]);
    // Its objects may be on another drive.
    let objects = r._tmp.path().join("objects");
    fs::rename(bare.join("objects"), &objects).unwrap();
    std::os::unix::fs::symlink(&objects, bare.join("objects")).unwrap();
    for root in [&linked, &bare] {
        let scope = root.to_str().unwrap();
        let code = r.code();
        let prepared = code
            .prepare(core::Prepare {
                scope,
                number: 1,
                payload: json!({"head":"HEAD"}),
                previous: None,
            })
            .unwrap();
        let revision = core::Revision {
            number: 1,
            payload: prepared.payload,
            ..Default::default()
        };
        let (head, _) = code.snapshots(scope, &revision).unwrap();
        assert_eq!(head.files(), r.shot("HEAD").files());
        code.pin(scope, 1, &revision).unwrap();
        assert_eq!(
            git(root, &["rev-parse", "refs/review-master/1/1-head"]),
            head.commit().unwrap()
        );
        code.cleanup(scope, 1).unwrap();
    }
}

#[test]
fn multiple_merge_bases_need_direct_comparison() {
    let r = Repo::new();
    r.file("a", "first");
    let common = r.commit();
    r.file("a", "left");
    let left = r.commit();
    r.git(&["switch", "-c", "other", &common]);
    r.file("a", "right");
    let right = r.commit();
    let merge = |a: &str, b: &str| {
        r.git(&[
            "commit-tree",
            &format!("{a}^{{tree}}"),
            "-p",
            a,
            "-p",
            b,
            "-m",
            "merge",
        ])
    };
    let a = merge(&left, &right);
    let b = merge(&right, &left);
    let err = r.prepare(json!({"head":a,"base":b}), 1).unwrap_err();
    assert!(err.to_string().contains("multiple merge bases"));
    r.prepare(json!({"head":a,"base":b,"compare":"direct"}), 1)
        .unwrap();
}

#[test]
fn plain_text_notices_and_line_endings() {
    let r = Repo::new();
    r.file("end", "a\r\nb\n");
    r.file("encoding", [255, b'\n']);
    r.file(
        "pointer",
        "version https://git-lfs.github.com/spec/v1\noid sha256:0123\nsize 123456\n",
    );
    r.commit();
    r.file("end", "a\nb\n");
    let head = r.shot("WORKTREE");
    let base = r.shot("HEAD");
    let view = r.reader.compare(&head, Some(&base)).unwrap();
    let end = view.rows("end").unwrap();
    assert_eq!(end.notices, [Notice::LineEndings]);
    assert_eq!(end.rows[0].text, "a");
    assert_eq!(end.rows[0].ending, "\r\n");
    assert!(
        view.rows("encoding")
            .unwrap()
            .notices
            .contains(&Notice::InvalidUtf8)
    );
    assert!(
        view.rows("pointer")
            .unwrap()
            .notices
            .contains(&Notice::Lfs(123456))
    );
}

#[tokio::test]
async fn code_owner_normalisation_and_revision_without_a_diff() {
    let r = Repo::new();
    r.file("a", "text\n");
    r.commit();
    let db = r.store().await;
    let rec = db
        .submit(
            "s".into(),
            None,
            r.submission(json!({"head":"HEAD"}), vec![]),
        )
        .await
        .unwrap();
    let owner = db
        .add_own_items(
            None,
            core::Target::Review {
                review: rec.review,
                revision: 1,
            },
            vec![item(json!({"path":"a","lines":[[1,1]]}))],
        )
        .await
        .unwrap();
    db.check(rec.review, 1, owner[0].id.clone(), true)
        .await
        .unwrap();
    let mut addition = item(json!({"path":"./a","lines":[[1,1],[1,1]]}));
    addition.note = "update".into();
    let edit = core::Amendment {
        review: rec.review,
        revision: 1,
        mode: None,
        title: None,
        why: None,
        notes_why: None,
        summary: None,
        items: Some(vec![addition]),
    };
    let amended = db.amend("s".into(), None, edit).await.unwrap();
    assert_eq!(amended.revision.items.len(), 1);
    assert_eq!(amended.revision.items[0].id, owner[0].id);
    assert_eq!(amended.revision.items[0].added_by, owner[0].added_by);
    assert_eq!(amended.revision.items[0].note, "update");
    assert!(amended.revision.changed.is_empty());
    assert!(amended.revision.warnings.is_empty());
    r.file("a", "prefix\ntext\n");
    r.commit();
    let revised = db
        .revise("s".into(), None, next(rec.review, json!({"head":"HEAD"})))
        .await
        .unwrap();
    assert_eq!(revised.carried, [owner[0].id.as_str()]);
    assert_eq!(revised.revision.items[0].target["lines"], json!([[2, 2]]));
}

#[tokio::test]
async fn whole_file_disappears_and_old_rename_paths_resolve_in_revisions() {
    let r = Repo::new();
    r.file("gone", "gone");
    r.file("old", "a");
    let base = r.commit();
    let db = r.store().await;
    let one = db
        .submit(
            "s".into(),
            None,
            r.submission(json!({"head":"HEAD"}), vec![item(json!({"path":"gone"}))]),
        )
        .await
        .unwrap();
    fs::remove_file(r.path.join("gone")).unwrap();
    fs::rename(r.path.join("old"), r.path.join("new")).unwrap();
    r.commit();
    let two = db
        .revise("s".into(), None, next(one.review, json!({"head":"HEAD"})))
        .await
        .unwrap();
    assert_eq!(two.revision.items[0].target["missing"], true);
    assert!(two.revision.changed.contains("it_1"));
    let mut revision = next(one.review, json!({"head":"HEAD","base":base}));
    revision.items = Some(vec![item(json!({"path":"old"}))]);
    let three = db.revise("s".into(), None, revision).await.unwrap();
    assert_eq!(three.revision.items[0].target["path"], "new");
    assert_eq!(
        three.revision.warnings,
        [json!({"code":"unlisted_changes","paths":["gone"]})]
    );
}

#[test]
fn large_clean_tree_only_copies_the_modified_file_and_reuses_store_objects() {
    use std::os::unix::fs::MetadataExt;
    let mut r = Repo::new();
    r.reader = r.unhurried();
    fs::File::create(r.path.join("large"))
        .unwrap()
        .set_len(20 << 20)
        .unwrap();
    for n in 1..6 {
        fs::hard_link(r.path.join("large"), r.path.join(format!("large{n}"))).unwrap();
    }
    fs::File::create(r.path.join("touched"))
        .unwrap()
        .set_len(17 << 20)
        .unwrap();
    r.file("small", "first");
    r.commit();
    let head = r.shot("HEAD");
    // Exercise the stable index shortcut even on a fast checkout.
    std::thread::sleep(Duration::from_millis(2100));
    let cache = r._tmp.path().join("cache");
    assert_eq!(r.shot("WORKTREE").files(), head.files());
    fs::File::open(r.path.join("touched"))
        .unwrap()
        .set_modified(std::time::SystemTime::UNIX_EPOCH)
        .unwrap();
    for _ in 0..2 {
        let shot = r.shot("WORKTREE");
        assert_eq!(shot.tree(), head.tree());
        assert!(
            r.reader
                .compare(&shot, Some(&head))
                .unwrap()
                .changed_paths()
                .unwrap()
                .is_empty()
        );
    }
    assert_eq!(objects(&cache), 0);
    r.file("small", "changed");
    let shot = r.shot("WORKTREE");
    let view = r.reader.compare(&shot, Some(&head)).unwrap();
    assert_eq!(view.changed_paths().unwrap().len(), 1);
    assert_eq!(view.rows("large").unwrap().notices, [Notice::Large]);
    let object = cache.join(&shot.files()["small"].id);
    assert_eq!(objects(&cache), 1);
    let original = fs::File::open(&object).unwrap();
    assert_eq!(shot.tree(), r.shot("WORKTREE").tree());
    assert_eq!(
        original.metadata().unwrap().ino(),
        fs::metadata(object).unwrap().ino()
    );
}

#[test]
fn duplicate_put_preserves_the_original_object() {
    use std::os::unix::fs::MetadataExt;
    let dir = tempdir().unwrap();
    let store = DirectoryStore::new(dir.path()).unwrap();
    let id = gix_object::compute_hash(gix_hash::Kind::Sha1, gix_object::Kind::Blob, b"contents")
        .unwrap()
        .to_string();
    store.put(&id, b"contents").unwrap();
    let path = dir.path().join(&id);
    let file = fs::File::open(&path).unwrap();
    store.put(&id, b"contents").unwrap();
    assert_eq!(
        file.metadata().unwrap().ino(),
        fs::metadata(path).unwrap().ino()
    );
}

#[test]
fn excess_untracked_paths_have_a_bounded_report() {
    let r = Repo::new();
    for n in 0..1101 {
        r.file(&format!("file{n:04}"), "a");
    }
    let rev = r.prepare(json!({"head":"WORKTREE"}), 1).unwrap();
    let head = &rev.payload["head"];
    assert_eq!(head["untracked"].as_array().unwrap().len(), 1000);
    assert_eq!(head["omitted_count"], 101);
    assert_eq!(head["omitted"].as_array().unwrap().len(), 32);
    assert_eq!(head["omitted"][0], "file1000");
}

#[test]
fn standalone_items_and_quotes_read_only_their_paths_and_write_nothing() {
    let r = Repo::new();
    r.file("file", "hello");
    r.file("other", "unrelated");
    r.commit();
    let bare = r._tmp.path().join("bare");
    r.git(&["clone", "-q", "--bare", ".", bare.to_str().unwrap()]);
    r.file("file", "new");
    for (scope, text) in [(r.scope(), "new"), (bare.to_str().unwrap(), "hello")] {
        let mut items = [item(json!({"path":"file","lines":[[1,1]]}))];
        r.code()
            .prepare_items(scope, None, core::ItemSource::New, &mut items)
            .unwrap();
        assert_eq!(
            r.code()
                .anchor(scope, None, json!({"path":"file","lines":[1,1]}))
                .unwrap()
                .quote
                .as_deref(),
            Some(text)
        );
        assert_eq!(
            fs::read_dir(r._tmp.path().join("cache")).unwrap().count(),
            0
        );
    }
}

#[test]
fn a_listed_item_keeps_its_lines_when_its_old_text_is_lost() {
    let r = Repo::new();
    r.file("file", "zero\none\n");
    let target = json!({"path":"file","lines":[[1,1]]});
    let mut items = [item(target.clone())];
    items[0].origin = Some(json!({"head":{"manifest":"0".repeat(64)},"base":null}));
    r.code().follow(r.scope(), None, &mut items).unwrap();
    assert_eq!(items[0].target, target);
}

#[test]
fn nested_repositories_and_worktrees_are_reported_and_skipped() {
    for plain in [true, false] {
        let r = if plain { Repo::plain() } else { Repo::new() };
        r.file("ok", "a");
        if !plain {
            r.commit();
            r.git(&["worktree", "add", "-q", "--detach", ".worktrees/feature"]);
        }
        r.git(&["init", "-q", "sub"]);
        r.file("sub/secret", "nested");
        let s = r.shot("WORKTREE");
        assert_eq!(s.files().len(), 1);
        assert!(s.omitted().iter().any(|p| p == "sub/"));
        if !plain {
            assert!(s.omitted().iter().any(|p| p == ".worktrees/feature/"));
        }
    }
}

#[test]
fn a_submodule_is_its_own_repository_in_every_checkout() {
    let r = Repo::new();
    r.file("inner", "inner");
    let inner = r.commit();
    let tmp = r._tmp.path().canonicalize().unwrap();
    let (outer, other) = (tmp.join("outer"), tmp.join("other"));
    git(&tmp, &["init", "-q", "-b", "main", "outer"]);
    let allow = ["-c", "protocol.file.allow=always", "submodule", "-q"];
    let submodule = |root: &Path, args: &[&str]| git(root, &[&allow, args].concat());
    submodule(&outer, &["add", r.scope(), "deps/sub"]);
    // More siblings than one short Git answer holds.
    for n in 0..80 {
        fs::write(outer.join(format!("deps/{n}")), "").unwrap();
    }
    git(&outer, &["add", "deps"]);
    git(&outer, &["commit", "-qm", "outer"]);
    git(&outer, &["worktree", "add", "-q", "--detach", "../other"]);
    // What the top bar calls them, by the repository that a linked worktree belongs to.
    for (bare, at) in [("hull.git", "on-hull"), ("keel/.bare", "keel/main")] {
        git(&tmp, &["clone", "-q", "--bare", r.scope(), bare]);
        let add = ["worktree", "add", "-q", "--detach"];
        let to = tmp.join(at);
        git(
            &tmp.join(bare),
            &[&add[..], &[to.to_str().unwrap()]].concat(),
        );
    }
    let moved = tmp.join("moved");
    fs::create_dir(&moved).unwrap();
    fs::copy(other.join(".git"), moved.join(".git")).unwrap();
    for (path, name) in [
        ("outer", "outer"),
        ("outer/deps/sub", "sub"),
        ("other", "outer"),
        ("on-hull", "hull"),
        ("keel/main", "keel"),
        ("moved", "moved"),
        ("gone", "gone"),
    ] {
        assert_eq!(rvw_git::repository_name(&tmp.join(path)), name, "{path}");
    }
    let open = |path: &Path| {
        Reader::new(
            path,
            Arc::new(DirectoryStore::new(tmp.join("cache")).unwrap()),
        )
    };
    // Until it is filled, the directory belongs to no repository a caller means.
    let sub = other.join("deps/sub");
    assert!(open(&other).unwrap().in_empty_submodule(&sub).unwrap());
    for below in ["build", "build/deep"] {
        let below = sub.join(below);
        fs::create_dir(&below).unwrap();
        assert!(open(&other).unwrap().in_empty_submodule(&below).unwrap());
    }
    let beside = other.join("deps");
    assert!(!open(&other).unwrap().in_empty_submodule(&beside).unwrap());
    fs::remove_dir_all(sub.join("build")).unwrap();
    submodule(&other, &["update", "--init"]);

    // Git's reason names the line, in the settings shared with the main checkout.
    let config = outer.join(".git/config");
    let valid = fs::read_to_string(&config).unwrap();
    fs::write(&config, "[oops\n").unwrap();
    let error = open(&other).unwrap().is_worktree_root().unwrap_err();
    let reason = rvw_git::refusal(&error).unwrap().to_string();
    let line = format!("line 1 of {} is", config.display());
    assert!(reason.contains(&line), "{reason}");
    fs::write(&config, valid).unwrap();

    // Its scope is the Git directory, never the place core.worktree names.
    git(
        &sub,
        &["worktree", "add", "-q", "--detach", "../../../linked"],
    );
    let linked = open(&tmp.join("linked")).unwrap();
    let common = PathBuf::from(git(&sub, &["rev-parse", "--absolute-git-dir"]));
    assert_eq!(linked.settings_scope().unwrap(), common);

    for root in [outer.join("deps/sub"), sub.clone()] {
        let reader = open(&root).unwrap();
        assert!(reader.is_worktree_root().unwrap());
        assert_eq!(reader.settings_scope().unwrap(), root);
        assert!(reader.project_revisions("", "").is_ok());
        let live = reader.snapshot("WORKTREE").unwrap();
        assert_eq!(live.checkout(), Some(inner.as_str()));
        let scope = root.to_str().unwrap();
        let payload = json!({"head":{"commit":inner}});
        let revision = core::Revision {
            number: 1,
            payload,
            ..Default::default()
        };
        r.code().pin(scope, 9, &revision).unwrap();
        assert_eq!(
            git(&root, &["rev-parse", "refs/review-master/9/1-head"]),
            inner
        );
    }
    assert_eq!(git(&outer, &["for-each-ref", "refs/review-master"]), "");

    let refused = |path: &Path| {
        let error = open(path).err().expect("opened");
        let reason = rvw_git::refusal(&error).unwrap().to_string();
        assert!(reason.contains("does not lead back"), "{reason}");
    };
    // The index and any .gitmodules together say what an unfilled submodule is.
    let modules = |names: &[&str]| {
        fs::write(other.join(".gitmodules"), "").unwrap();
        for name in names {
            let key = format!("submodule.{name}.path");
            git(&other, &["config", "-f", ".gitmodules", &key, name]);
        }
        git(&other, &["add", ".gitmodules"]);
    };
    let link = |name: &str| {
        let entry = format!("160000,{inner},{name}");
        git(&other, &["update-index", "--add", "--cacheinfo", &entry]);
    };
    // Rewrites a name's entry as both sides of a conflict.
    let conflict = |name: &str| {
        let entry = git(&other, &["ls-files", "--stage", "--", name]);
        let (id, _) = entry.split_once(" 0\t").unwrap();
        fs::write(
            tmp.join("stages"),
            format!(
                "0 {} 0\t{name}\n{id} 2\t{name}\n{id} 3\t{name}\n",
                "0".repeat(inner.len())
            ),
        )
        .unwrap();
        let status = Command::new("git")
            .current_dir(&other)
            .args(["update-index", "--index-info"])
            .stdin(fs::File::open(tmp.join("stages")).unwrap())
            .status();
        assert!(status.unwrap().success());
    };
    let unfilled = |name: &str| {
        let directory = other.join(name);
        fs::create_dir_all(&directory).unwrap();
        open(&other)
            .unwrap()
            .in_empty_submodule(&directory)
            .unwrap()
    };
    fs::write(other.join("file"), "").unwrap();
    git(&other, &["add", "file"]);
    fs::remove_file(other.join("file")).unwrap();
    for name in ["deps/new", ":(top)odd", "embedded"] {
        link(name);
    }
    git(&other, &["rm", "-q", "--cached", ".gitmodules"]);
    assert!(!unfilled("embedded"));
    // Only the working tree, only the index and only HEAD list it.
    modules(&["embedded"]);
    git(&other, &["rm", "-qf", "--cached", ".gitmodules"]);
    assert!(unfilled("embedded"));
    modules(&["embedded"]);
    fs::remove_file(other.join(".gitmodules")).unwrap();
    assert!(unfilled("embedded"));
    git(&other, &["rm", "-qf", "--cached", ".gitmodules"]);
    assert!(!unfilled("embedded"));
    assert!(unfilled("deps/sub"));

    // Git cannot fill a submodule that is listed under a misspelled path.
    for (path, told) in [
        ("embedded/", true),
        (".//embedded", true),
        ("EMBEDDED", true),
        ("embedded2", false),
    ] {
        modules(&[path]);
        let answer = open(&other)
            .unwrap()
            .in_empty_submodule(&other.join("embedded"));
        match answer {
            Ok(unfilled) => assert!(!told && !unfilled, "{path}"),
            Err(e) => {
                let text = rvw_git::refusal(&e).unwrap().to_string();
                assert!(told && text.contains(&format!("\"{path}\"")), "{text}");
            }
        }
    }

    // Where the disk tells case apart, that can be another submodule.
    if fs::create_dir(other.join("EMBEDDED")).is_ok() {
        modules(&["EMBEDDED"]);
        assert!(!unfilled("embedded"));
    }

    // The message names the place, which may no longer be the working tree.
    modules(&["embedded/"]);
    fs::write(other.join(".gitmodules"), "").unwrap();
    let reader = open(&other).unwrap();
    let error = reader.in_empty_submodule(&other.join("embedded"));
    let error = error.unwrap_err().to_string();
    assert!(error.contains(".gitmodules in the index"), "{error}");
    // Nor does an entry count that .gitmodules includes from another file.
    let included = tmp.join("included");
    fs::write(&included, "[submodule \"e\"]\npath = embedded\n").unwrap();
    let include = format!("[include]\npath = {}\n", included.display());
    fs::write(other.join(".gitmodules"), include).unwrap();
    git(&other, &["add", ".gitmodules"]);
    assert!(!unfilled("embedded"));

    // A conflict counts even after .gitmodules lost the entry, as when one
    // side removed the submodule.
    modules(&[":(top)odd"]);
    conflict("deps/new");
    for (name, expected) in [
        ("deps/new/below", true),
        ("deps/newer", false),
        (":(top)odd", true),
        // Nothing can fill it, and its files belong to the outer repository.
        ("embedded/below", false),
        ("file/below", false),
    ] {
        assert_eq!(unfilled(name), expected, "{name}");
    }
    // A conflict in .gitmodules may hide any of them.
    conflict(".gitmodules");
    for (name, expected) in [("deps/new", true), ("embedded", true), ("file", false)] {
        assert_eq!(unfilled(name), expected, "{name} in a conflict");
    }
    git(&other, &["reset", "-q"]);
    // An embedded repository needs no .gitmodules anywhere.
    git(&other, &["rm", "-q", "--cached", ".gitmodules"]);
    git(&other, &["commit", "-qm", "no modules"]);
    fs::remove_file(other.join(".gitmodules")).unwrap();
    link("embedded");
    assert!(!unfilled("embedded"));

    // A copy's .git file leads to the original's repository.
    for (from, copy) in [("outer/deps/sub", "outer/deps/copy"), ("linked", "copied")] {
        let copy = tmp.join(copy);
        fs::create_dir(&copy).unwrap();
        fs::copy(tmp.join(from).join(".git"), copy.join(".git")).unwrap();
        refused(&copy);
    }

    // Objects must not come from another place through a link.
    fs::rename(common.join("objects"), tmp.join("objects")).unwrap();
    std::os::unix::fs::symlink(tmp.join("objects"), common.join("objects")).unwrap();
    assert_eq!(git(&sub, &["rev-parse", "HEAD"]), inner);
    refused(&sub);
    refused(&tmp.join("linked"));
}

#[test]
fn a_directory_without_a_valid_repository_is_plain() {
    use rvw_git::{Repository, repository_at};
    type Setup = fn(&Path);
    let cases: [(&str, Setup); 3] = [
        ("empty directory", |dot| fs::create_dir(dot).unwrap()),
        ("neither HEAD nor objects", |dot| {
            fs::create_dir_all(dot.join("refs")).unwrap()
        }),
        ("empty file", |dot| fs::write(dot, "").unwrap()),
    ];
    for (name, setup) in cases {
        let r = Repo::plain();
        r.file("file", "text");
        setup(&r.path.join(".git"));
        assert_eq!(repository_at(&r.path).unwrap(), None, "{name}");
        let shot = r.code().reader(r.scope()).unwrap().snapshot("WORKTREE");
        let shot = shot.unwrap();
        let files: Vec<_> = shot.files().keys().collect();
        assert_eq!(files, ["file"], "{name}");
    }

    // These held somebody's work, so they are never passed over.
    // Nor may one lead to another repository, here the sibling "other".
    use std::os::unix::fs::symlink;
    type Damage = fn(&Path, &Path);
    let cases: [(&str, Damage); 17] = [
        ("does not lead to a repository", |dot, _| {
            fs::remove_dir_all(dot).unwrap();
            fs::write(dot, "gitdir: /nowhere\n").unwrap();
        }),
        ("is damaged", |dot, _| {
            fs::remove_file(dot.join("HEAD")).unwrap()
        }),
        ("is damaged", |dot, _| {
            fs::remove_dir_all(dot.join("objects")).unwrap()
        }),
        ("is damaged", |dot, _| {
            fs::remove_dir_all(dot.join("objects")).unwrap();
            symlink("/nowhere", dot.join("objects")).unwrap();
            fs::remove_file(dot.join("HEAD")).unwrap();
        }),
        ("is a symbolic link", |dot, _| {
            fs::remove_dir_all(dot).unwrap();
            symlink("/nowhere", dot).unwrap();
        }),
        ("is a symbolic link", |dot, other| {
            fs::remove_dir_all(dot).unwrap();
            symlink(other, dot).unwrap();
        }),
        ("from another directory", |dot, other| {
            fs::remove_dir_all(dot.join("objects")).unwrap();
            symlink(other.join("objects"), dot.join("objects")).unwrap();
        }),
        ("from another directory", |dot, other| {
            fs::write(dot.join("commondir"), other.to_str().unwrap()).unwrap()
        }),
        // Bare directories with another repository's data.
        ("from another directory", |dot, other| {
            let root = dot.parent().unwrap();
            for name in ["HEAD", "objects", "refs"] {
                fs::rename(dot.join(name), root.join(name)).unwrap();
            }
            fs::remove_dir_all(dot).unwrap();
            fs::write(root.join("commondir"), other.to_str().unwrap()).unwrap();
        }),
        ("from another directory", |dot, other| {
            let root = dot.parent().unwrap();
            fs::rename(dot.join("HEAD"), root.join("HEAD")).unwrap();
            fs::remove_dir_all(dot).unwrap();
            fs::write(root.join("commondir"), other.to_str().unwrap()).unwrap();
        }),
        ("leads to a bare repository", |dot, other| {
            fs::remove_dir_all(dot).unwrap();
            git(other, &["config", "core.bare", "true"]);
            fs::write(dot, format!("gitdir: {}\n", other.display())).unwrap();
        }),
        // Git keeps a space at the end of a path, where another directory is.
        ("does not lead back", |dot, other| {
            let own = dot.with_file_name("own");
            fs::rename(dot, &own).unwrap();
            let root = dot.parent().unwrap().to_str().unwrap();
            git(&own, &["config", "core.worktree", root]);
            symlink(other, dot.with_file_name("own ")).unwrap();
            fs::write(dot, "gitdir: own \n").unwrap();
        }),
        ("does not lead back", |dot, _| {
            let own = dot.with_file_name("own");
            fs::rename(dot, &own).unwrap();
            let root = format!("{} ", dot.parent().unwrap().display());
            git(&own, &["config", "core.worktree", &root]);
            fs::write(dot, "gitdir: own\n").unwrap();
        }),
        ("does not lead back", |dot, other| {
            let own = dot.with_file_name("own");
            let registered = own.join("worktrees/tree");
            fs::rename(dot, &own).unwrap();
            fs::create_dir_all(&registered).unwrap();
            fs::copy(own.join("HEAD"), registered.join("HEAD")).unwrap();
            fs::write(registered.join("gitdir"), dot.to_str().unwrap()).unwrap();
            fs::write(registered.join("commondir"), "../.. \n").unwrap();
            symlink(other, own.join("worktrees/.. ")).unwrap();
            fs::write(dot, "gitdir: own/worktrees/tree\n").unwrap();
        }),
        ("outside Git metadata", |dot, _| {
            let root = dot.parent().unwrap();
            fs::rename(dot.join("HEAD"), root.join("HEAD")).unwrap();
            fs::remove_dir_all(dot).unwrap();
            fs::write(root.join("commondir"), "../..").unwrap();
            fs::write(root.join("gitdir"), "/checkout/.git").unwrap();
        }),
        // Git's reason, for the repository that a .git file leads to.
        ("not valid. Run git status", |dot, _| {
            let own = dot.with_file_name("own");
            fs::rename(dot, &own).unwrap();
            fs::write(own.join("config"), "[core\n").unwrap();
            fs::write(dot, "gitdir: own\n").unwrap();
        }),
        // It leads back, but the other repository does not register it.
        ("does not lead back", |dot, other| {
            let planted = dot.with_file_name("planted");
            fs::create_dir(&planted).unwrap();
            fs::rename(dot.join("HEAD"), planted.join("HEAD")).unwrap();
            fs::write(planted.join("gitdir"), dot.to_str().unwrap()).unwrap();
            fs::write(planted.join("commondir"), other.to_str().unwrap()).unwrap();
            fs::remove_dir_all(dot).unwrap();
            fs::write(dot, format!("gitdir: {}\n", planted.display())).unwrap();
        }),
    ];
    for (n, (reason, damage)) in cases.into_iter().enumerate() {
        let r = Repo::new();
        let root = r.path.canonicalize().unwrap();
        let other = root.with_file_name("other");
        git(&root, &["init", "-q", other.to_str().unwrap()]);
        damage(&root.join(".git"), &other.join(".git"));
        assert!(repository_at(&root).unwrap().is_some(), "case {n}");
        let error = r.code().reader(r.scope()).err();
        let error = error.unwrap_or_else(|| panic!("case {n} opened"));
        let text = rvw_git::refusal(&error).map(ToString::to_string);
        assert!(
            text.is_some_and(|t| t.contains(reason)),
            "case {n}: {error:#}"
        );
    }

    let r = Repo::new();
    r.git(&["commit", "-q", "--allow-empty", "-m", "one"]);
    r.git(&["switch", "-q", "--detach"]);
    assert_eq!(repository_at(&r.path).unwrap(), Some(Repository::Checkout));

    // What Git says is told without text from a file the setting names.
    let included = r._tmp.path().join("included");
    fs::write(&included, "[core]\ncreateObject = SECRET\n").unwrap();
    r.git(&["config", "include.path", included.to_str().unwrap()]);
    let error = r.reader.is_worktree_root().unwrap_err();
    let text = rvw_git::refusal(&error).unwrap().to_string();
    assert!(text.contains("Run git status there"), "{text}");
    assert!(!format!("{error:#}").contains("SECRET"), "{error:#}");
}

#[test]
fn user_ignore_rules_are_isolated_from_all_other_configuration() {
    if std::env::var_os("TEST_IGNORE_CHILD").is_some() {
        let r = Repo::new();
        r.file(".env", "secret");
        r.file("custom", "private");
        r.file("visible", "ok");
        let home = PathBuf::from(std::env::var_os("HOME").unwrap());
        let config = PathBuf::from(std::env::var_os("XDG_CONFIG_HOME").unwrap()).join("git");
        fs::create_dir_all(&config).unwrap();
        fs::write(config.join("ignore"), ".env\n").unwrap();
        r.git(&["config", "core.excludesfile", "/dev/null"]);
        assert!(!r.shot("WORKTREE").files().contains_key(".env"));
        fs::write(home.join("rules"), "custom\n").unwrap();
        fs::write(
            home.join(".gitconfig"),
            "[core]\n excludesFile = ~/rules\n fsmonitor = touch RAN\n",
        )
        .unwrap();
        let s = r.shot("WORKTREE");
        assert!(!s.files().contains_key("custom"));
        assert!(s.files().contains_key(".env") && s.files().contains_key("visible"));
        assert!(!r.path.join("RAN").exists());
        return;
    }
    let temp = tempdir().unwrap();
    assert!(
        Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "user_ignore_rules_are_isolated_from_all_other_configuration"
            ])
            .env("TEST_IGNORE_CHILD", "1")
            .env("HOME", temp.path())
            .env("XDG_CONFIG_HOME", temp.path().join("config"))
            .status()
            .unwrap()
            .success()
    );
}

#[test]
fn path_type_changes_never_follow_the_replacement() {
    let r = Repo::new();
    r.file("a", "was file");
    for d in ["b", "c"] {
        fs::create_dir(r.path.join(d)).unwrap();
        r.file(&format!("{d}/inside"), "was inside");
    }
    r.commit();
    fs::remove_file(r.path.join("a")).unwrap();
    fs::create_dir(r.path.join("a")).unwrap();
    r.file("a/inside", "new");
    for d in ["b", "c"] {
        fs::remove_dir_all(r.path.join(d)).unwrap();
    }
    r.file("b", "now file");
    symlink("a", r.path.join("c")).unwrap();
    let s = r.shot("WORKTREE");
    assert_eq!(
        s.files().keys().map(String::as_str).collect::<Vec<_>>(),
        ["a/inside", "b", "c"]
    );
    assert_eq!(s.files()["c"].mode, 0o120000);
}

#[test]
fn clean_crlf_and_sparse_entries_reuse_the_index() {
    for attr in [true, false] {
        let r = Repo::new();
        if attr {
            r.file(".gitattributes", "*.txt text eol=crlf\n");
        } else {
            r.git(&["config", "core.autocrlf", "true"]);
        }
        fs::create_dir(r.path.join("hidden")).unwrap();
        r.file("hidden/file", "unseen");
        r.file("text.txt", "line\r\n");
        r.commit();
        let head = r.shot("HEAD");
        assert_eq!(r.shot("WORKTREE").files(), head.files());
        r.git(&["sparse-checkout", "set", "--cone", "other"]);
        assert!(!r.path.join("hidden/file").exists());
        r.file("text.txt", "line\r\n");
        let s = r.shot("WORKTREE");
        assert_eq!(s.files(), head.files());
        assert_eq!(
            r.reader
                .compare(&s, None)
                .unwrap()
                .rows("hidden/file")
                .unwrap()
                .rows[0]
                .text,
            "unseen"
        );
    }
}

#[test]
fn unusual_tree_index_and_untracked_names_are_handled_per_entry() {
    use std::os::unix::ffi::OsStrExt;
    let r = Repo::new();
    r.file("a\\b", "a");
    let odd = |name: &[u8]| r.path.join(std::ffi::OsStr::from_bytes(name));
    // Some filesystems (APFS) refuse names that are not UTF-8. Such a name can
    // still arrive in a tree made elsewhere, so there it goes in through the index
    // and only the commit is checked.
    let on_disk = fs::write(odd(b"one\xff"), "bad").is_ok();
    if on_disk {
        r.commit();
        fs::write(odd(b"two\xff"), "bad").unwrap();
    } else {
        r.git(&["add", "-A"]);
        let blob = r.git(&["rev-parse", ":a\\b"]);
        let mut entry = format!("100644,{blob},").into_bytes();
        entry.extend_from_slice(b"one\xff");
        let status = Command::new("git")
            .current_dir(&r.path)
            .env_clear()
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .args(["update-index", "--add", "--cacheinfo"])
            .arg(std::ffi::OsStr::from_bytes(&entry))
            .status()
            .unwrap();
        assert!(status.success());
        r.git(&["commit", "-qm", "example"]);
    }
    let cases: &[(&str, usize)] = if on_disk {
        &[("HEAD", 1), ("WORKTREE", 2)]
    } else {
        &[("HEAD", 1)]
    };
    for &(at, count) in cases {
        let shot = r.shot(at);
        assert!(shot.files().contains_key("a\\b"));
        assert_eq!(shot.files().len(), 1);
        assert_eq!(shot.omitted().len(), count);
    }
}

#[test]
fn cleanup_after_removal_is_a_noop() {
    let r = Repo::new();
    fs::remove_dir_all(&r.path).unwrap();
    r.code().cleanup(r.scope(), 42).unwrap();
}

#[test]
fn missing_promisor_blob_stays_missing_even_with_file_transport_enabled_locally() {
    let r = Repo::new();
    r.file("file", "local");
    r.commit();
    let origin = r._tmp.path().join("origin");
    r.git(&["clone", "-q", "--bare", ".", origin.to_str().unwrap()]);
    let blob = r.git(&["rev-parse", "HEAD:file"]);
    r.git(&["remote", "add", "origin", origin.to_str().unwrap()]);
    r.git(&["config", "remote.origin.promisor", "true"]);
    r.git(&["config", "protocol.file.allow", "always"]);
    r.git(&["config", "remote.origin.uploadpack", "touch RAN"]);
    let loose = r
        .path
        .join(format!(".git/objects/{}/{}", &blob[..2], &blob[2..]));
    fs::remove_file(&loose).unwrap();
    let err = r.reader.snapshot("HEAD").unwrap_err();
    assert!(format!("{err:#}").contains(&blob), "{err:#}");
    assert!(!loose.exists() && !r.path.join("RAN").exists());
    assert_eq!(
        fs::read_dir(r.path.join(".git/objects/pack"))
            .unwrap()
            .count(),
        0
    );
}

#[tokio::test]
async fn agents_can_echo_missing_items_but_cannot_hide_present_items() {
    for owner in [false, true] {
        for revise in [false, true] {
            let r = Repo::new();
            r.file("gone", "x");
            r.file("live", "y");
            r.file("mine", "z");
            r.commit();
            let db = r.store().await;
            let head = json!({"head":"HEAD"});
            let one = db
                .submit(
                    "s".into(),
                    None,
                    r.submission(
                        head.clone(),
                        vec![
                            item(json!({"path":"gone","lines":[[1,1]]})),
                            item(json!({"path":"live"})),
                        ],
                    ),
                )
                .await
                .unwrap();
            let id = one.review;
            if owner {
                db.add_own_items(
                    None,
                    core::Target::Review {
                        review: id,
                        revision: 1,
                    },
                    vec![item(json!({"path":"mine"}))],
                )
                .await
                .unwrap();
            }
            fs::remove_file(r.path.join("gone")).unwrap();
            r.commit();
            let two = db
                .revise("s".into(), None, next(id, head.clone()))
                .await
                .unwrap();
            let mut items = two.revision.items;
            assert_eq!(items[0].target["missing"], true);
            db.check(id, 2, items[0].id.clone(), true).await.unwrap();
            items[0].note = "edited".into();
            items[1].target["missing"] = json!(true);
            let result = if revise {
                r.file("more", "z");
                r.commit();
                let mut rev = next(id, head);
                rev.items = Some(items);
                db.revise("s".into(), None, rev).await.unwrap()
            } else {
                db.amend(
                    "s".into(),
                    None,
                    core::Amendment {
                        review: id,
                        revision: 2,
                        mode: None,
                        title: None,
                        why: None,
                        notes_why: None,
                        summary: None,
                        items: Some(items),
                    },
                )
                .await
                .unwrap()
            };
            assert_eq!(result.revision.items[0].target["missing"], true);
            assert!(result.revision.items[1].target.get("missing").is_none());
            let view = db.view(id, None).await.unwrap();
            assert_eq!(
                view.checks.contains_key(&view.revision.items[0].id),
                !revise
            );
        }
    }
}

#[test]
fn version_is_detected_once_and_unsupported_git_has_a_clear_error() {
    if let Ok(mode) = std::env::var("TEST_VERSION_CHILD") {
        let r = Repo::plain();
        let bin = r._tmp.path().join("bin");
        // The parent supplies the isolated PATH so no real executable is a fallback.
        let git = PathBuf::from(std::env::var_os("PATH").unwrap()).join("git");
        if mode != "missing" {
            let real = std::env::var("TEST_REAL_GIT").unwrap();
            let script = format!(
                r#"#!/bin/sh
if [ "$1" = --version ]; then
    echo probe >> '{}'
    echo 'git version {mode}'
    exit 0
fi
exec '{real}' "$@"
"#,
                bin.display()
            );
            fs::write(&git, script).unwrap();
            fs::set_permissions(&git, fs::Permissions::from_mode(0o755)).unwrap();
        }
        if mode == "2.39.1" {
            for _ in 0..2 {
                r.shot("WORKTREE");
            }
            assert_eq!(fs::read_to_string(bin).unwrap(), "probe\n");
        } else {
            let error = format!("{:#}", r.reader.snapshot("WORKTREE").unwrap_err());
            assert!(error.contains("2.36") && error.contains(&mode), "{error}");
        }
        return;
    }
    let real = std::env::split_paths(&std::env::var_os("PATH").unwrap())
        .map(|p| p.join("git"))
        .find(|p| p.is_file())
        .unwrap();
    for mode in ["missing", "2.35.1", "2.39.1"] {
        let temp = tempdir().unwrap();
        assert!(
            Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "version_is_detected_once_and_unsupported_git_has_a_clear_error"
                ])
                .env("TEST_VERSION_CHILD", mode)
                .env("PATH", temp.path())
                .env("TEST_REAL_GIT", &real)
                .status()
                .unwrap()
                .success()
        );
    }
}

#[test]
fn a_missing_commit_is_a_permanent_pin_failure() {
    let r = Repo::new();
    r.file("a", "b");
    r.commit();
    let mut revision = r.prepare(json!({"head":"HEAD"}), 1).unwrap();
    revision.payload["head"]["commit"] = json!("a".repeat(40));
    let err = r.code().pin(r.scope(), 7, &revision).unwrap_err();
    assert!(matches!(err, core::Error::Permanent(_)), "{err:?}");
}

#[cfg(target_os = "linux")]
#[test]
fn only_a_dirty_file_is_read_and_identical_repetition_writes_nothing() {
    use rustix::fs::inotify::{self, CreateFlags, WatchFlags};
    use std::mem::MaybeUninit;
    let r = Repo::new();
    for n in 0..1024 {
        r.file(&format!("file{n}"), "unchanged");
    }
    r.commit();
    // Age the unchanged files beyond the coarse filesystem safety margin.
    std::thread::sleep(Duration::from_millis(2100));
    r.file("file17", "edited");
    let fd = inotify::init(CreateFlags::NONBLOCK | CreateFlags::CLOEXEC).unwrap();
    inotify::add_watch(&fd, &r.path, WatchFlags::ACCESS).unwrap();
    let cache = r._tmp.path().join("cache");
    let first = r.prepare(json!({"head":"WORKTREE"}), 1).unwrap();
    let mut buf = [MaybeUninit::uninit(); 8192];
    let mut log = inotify::Reader::new(&fd, &mut buf);
    let mut read = std::collections::BTreeSet::new();
    loop {
        match log.next() {
            Ok(event) => {
                if let Some(name) = event.file_name() {
                    read.insert(name.to_str().unwrap().to_owned());
                }
            }
            Err(rustix::io::Errno::WOULDBLOCK) => break,
            Err(e) => panic!("{e}"),
        }
    }
    assert_eq!(
        read,
        std::collections::BTreeSet::from(["file17".to_owned()])
    );
    // The blob, the manifest and the list of files in two parts.
    assert_eq!(objects(&cache), 4);
    let writes = inotify::init(CreateFlags::NONBLOCK | CreateFlags::CLOEXEC).unwrap();
    inotify::add_watch(
        &writes,
        &cache,
        WatchFlags::CREATE | WatchFlags::MODIFY | WatchFlags::MOVED_TO,
    )
    .unwrap();
    let second = r.prepare(json!({"head":"WORKTREE"}), 2).unwrap();
    assert_eq!(first.payload, second.payload);
    assert!(matches!(
        inotify::Reader::new(writes, &mut buf).next(),
        Err(rustix::io::Errno::WOULDBLOCK)
    ));
}

#[test]
fn configured_programs_cannot_run_during_reads_or_ref_transactions() {
    let r = Repo::new();
    r.file(".gitattributes", "* filter=x diff=x\n");
    r.file("f", "one");
    let base = r.commit();
    r.file("f", "two");
    r.commit();
    r.file("f", "three");
    r.file("other", "four");
    let script = r._tmp.path().join("program");
    let marker = r._tmp.path().join("ran");
    fs::write(
        &script,
        format!("#!/bin/sh\ntouch '{}'\nexit 1\n", marker.display()),
    )
    .unwrap();
    fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
    let program = script.to_str().unwrap();
    for name in [
        "pre-commit",
        "post-checkout",
        "reference-transaction",
        "post-index-change",
        "fsmonitor-watchman",
        "pre-auto-gc",
    ] {
        symlink(&script, r.path.join(".git/hooks").join(name)).unwrap();
    }
    for key in [
        "core.fsmonitor",
        "core.sshCommand",
        "core.pager",
        "core.gitProxy",
        "core.askPass",
        "core.alternateRefsCommand",
        "filter.x.clean",
        "filter.x.smudge",
        "filter.x.process",
        "diff.x.textconv",
        "diff.x.command",
        "diff.external",
        "pager.cat-file",
        "uploadpack.packObjectsHook",
        "gpg.program",
    ] {
        r.git(&["config", key, program]);
    }
    for key in [
        "alias.cat-file",
        "alias.ls-files",
        "alias.rev-parse",
        "credential.helper",
    ] {
        r.git(&["config", key, &format!("!{program}")]);
    }
    r.file(".git/included", format!("[core]\n fsmonitor = {program}\n"));
    for (key, value) in [
        ("include.path", "included"),
        ("core.hooksPath", ".git/hooks"),
        ("core.untrackedCache", "true"),
        ("core.preloadIndex", "true"),
        ("filter.x.required", "true"),
        ("gc.auto", "1"),
        ("maintenance.auto", "true"),
        ("remote.origin.promisor", "true"),
        ("extensions.partialClone", "origin"),
    ] {
        r.git(&["config", key, value]);
    }
    r.git(&["config", "remote.origin.url", &format!("ext::{program}")]);
    for head in ["HEAD", "WORKTREE"] {
        let rev = r.prepare(json!({"head":head,"base":base}), 1).unwrap();
        let code = r.code();
        let (at, before) = code.snapshots(r.scope(), &rev).unwrap();
        let rows = r
            .reader
            .compare(&at, before.as_ref())
            .unwrap()
            .rows("f")
            .unwrap();
        assert_eq!(
            rows.rows.last().unwrap().text,
            if head == "HEAD" { "two" } else { "three" }
        );
        code.pin(r.scope(), 42, &rev).unwrap();
        code.cleanup(r.scope(), 42).unwrap();
    }
    assert!(!marker.exists());
}

#[test]
fn schemas_describe_unicode_columns_and_computed_missing_state() {
    let r = Repo::plain();
    r.file("file", "aéλz");
    let schemas = r.code().schemas();
    assert_eq!(schemas.target["properties"]["missing"]["readOnly"], true);
    assert_eq!(
        schemas.anchor["properties"]["columns"]["items"]["minimum"],
        1
    );
    let anchor = r
        .code()
        .anchor(
            r.scope(),
            None,
            json!({"path":"file","lines":[1,1],"columns":[2,3]}),
        )
        .unwrap();
    assert_eq!(anchor.quote.as_deref(), Some("éλ"));
}

#[test]
fn quote_preserves_line_endings_and_scalar_boundaries() {
    let r = Repo::plain();
    r.file("file", "\t🍐a\r\n\nλz");
    for (lines, columns, expected) in [
        ([1, 3], [2, 1], "🍐a\r\n\nλ"),
        ([1, 1], [4, 4], "\r\n"),
        ([2, 3], [1, 2], "\nλz"),
    ] {
        let anchor = r
            .code()
            .anchor(
                r.scope(),
                None,
                json!({"path":"file","lines":lines,"columns":columns}),
            )
            .unwrap();
        assert_eq!(anchor.quote.as_deref(), Some(expected));
    }
    assert!(
        r.code()
            .anchor(
                r.scope(),
                None,
                json!({"path":"file","lines":[3,3],"columns":[3,3]})
            )
            .is_err()
    );
}

fn prune(r: &Repo) {
    r.git(&["reflog", "expire", "--expire=now", "--all"]);
    r.git(&["gc", "-q", "--prune=now"]);
}

fn durable_capture(case: &str) {
    let r = Repo::new();
    r.file("f", "base");
    r.file("g", "context");
    r.commit();
    if case == "branch" {
        r.git(&["switch", "-c", "work"]);
    }
    r.file("f", case);
    if matches!(case, "branch" | "reset") {
        r.commit();
    } else {
        r.git(&["add", "f"]);
    }
    r.file("g", "dirty");
    let tip = r.git(&["rev-parse", "HEAD"]);
    let mut payload = json!({"head":"WORKTREE"});
    if case != "reset" {
        payload["base"] = json!("main");
    }
    let revision = r.prepare(payload, 2).unwrap();
    let code = r.code();
    let read = || {
        let (head, base) = code.snapshots(r.scope(), &revision).unwrap();
        let render = |shot: &Snapshot, before: Option<&Snapshot>| {
            let view = r.reader.compare(shot, before).unwrap();
            shot.files()
                .keys()
                .map(|p| serde_json::to_value(view.rows(p).unwrap()).unwrap())
                .collect::<Vec<_>>()
        };
        (
            render(&head, None),
            base.as_ref().map(|b| render(b, None)),
            render(&head, base.as_ref()),
        )
    };
    let expected = read();
    for _ in 0..2 {
        code.pin(r.scope(), 7, &revision).unwrap();
    }
    match case {
        "branch" => {
            r.git(&["switch", "main"]);
            r.git(&["branch", "-D", "work"]);
        }
        "reset" => {
            r.git(&["reset", "--hard", "HEAD~1"]);
        }
        "stash" => {
            r.git(&["stash", "-q"]);
            r.git(&["stash", "drop", "-q"]);
        }
        _ => {
            r.git(&["reset", "--hard"]);
        }
    }
    prune(&r);
    assert_eq!(read(), expected);
    assert_eq!(r.git(&["rev-parse", "refs/review-master/7/2-head"]), tip);
    code.cleanup(r.scope(), 7).unwrap();
    assert!(r.git(&["for-each-ref", "refs/review-master/"]).is_empty());
}

#[test]
fn discarded_stage_survives_gc() {
    durable_capture("stage")
}
#[test]
fn deleted_branch_survives_gc() {
    durable_capture("branch")
}
#[test]
fn no_base_survives_gc() {
    durable_capture("reset")
}
#[test]
fn dropped_stash_survives_gc() {
    durable_capture("stash")
}

#[tokio::test]
async fn pruned_old_revision_does_not_block_inheritance() {
    revise_after_prune(false).await;
    revise_after_prune(true).await;
}

async fn revise_after_prune(promisor: bool) {
    let r = Repo::new();
    r.file("f", "old\n");
    r.file("same", "context\n");
    r.commit();
    let db = r.store().await;
    let payload = json!({"head":"WORKTREE"});
    let one = db
        .submit(
            "s".into(),
            None,
            r.submission(
                payload.clone(),
                vec![
                    item(json!({"path":"f","lines":[[1,1]]})),
                    item(json!({"path":"same"})),
                ],
            ),
        )
        .await
        .unwrap();
    for id in ["it_1", "it_2"] {
        db.check(one.review, 1, id.into(), true).await.unwrap();
    }
    let anchor = r
        .code()
        .anchor(
            r.scope(),
            Some(&one.revision),
            json!({"path":"f","lines":[1,1]}),
        )
        .unwrap();
    // Simulate an older review without a checkout pin.
    r.code().cleanup(r.scope(), one.review).unwrap();
    r.file("f", "replacement\n");
    r.git(&["commit", "-qam", "replacement", "--amend"]);
    prune(&r);
    if promisor {
        r.git(&["config", "core.repositoryFormatVersion", "1"]);
        r.git(&["config", "remote.origin.url", "file:///nonexistent"]);
        r.git(&["config", "remote.origin.promisor", "true"]);
        r.git(&["config", "extensions.partialClone", "origin"]);
    }
    let two = db
        .revise("s".into(), None, next(one.review, payload))
        .await
        .unwrap();
    assert_eq!(two.revision.items.len(), 2);
    assert_eq!(two.revision.items[0].target["missing"], true);
    assert_eq!(two.carried, ["it_2"]);
    assert!(
        r.code()
            .remap(r.scope(), &one.revision, &two.revision, &anchor)
            .unwrap()
            .is_none()
    );
}

#[test]
fn checkout_pruned_before_pin_is_permanent() {
    let r = Repo::new();
    r.file("f", "first");
    r.commit();
    let rev = r.prepare(json!({"head":"WORKTREE"}), 1).unwrap();
    r.file("f", "replacement");
    r.git(&["commit", "-qam", "replacement", "--amend"]);
    prune(&r);
    assert!(matches!(
        r.code().pin(r.scope(), 7, &rev),
        Err(core::Error::Permanent(_))
    ));
}

#[test]
fn removed_git_directory_is_permanent() {
    let r = Repo::new();
    r.file("f", "first");
    r.commit();
    let rev = r.prepare(json!({"head":"HEAD"}), 1).unwrap();
    fs::remove_dir_all(r.path.join(".git")).unwrap();
    assert!(matches!(
        r.code().pin(r.scope(), 7, &rev),
        Err(core::Error::Permanent(_))
    ));
}

#[test]
fn config_diagnostics_cannot_add_lines_or_terminal_controls() {
    let r = Repo::new();
    r.git(&["config", "core.autocrlf", "bad\ntext\t\x1b[31m"]);
    let err = r
        .prepare(json!({"head":"WORKTREE"}), 1)
        .unwrap_err()
        .to_string();
    assert!(
        err.contains("Git repository")
            && !err.contains("fatal:")
            && !err.contains("bad text")
            && !err.chars().any(char::is_control),
        "{err:?}"
    );
}

#[test]
fn touched_auto_text_preserves_index_crlf_and_stores_no_blob() {
    let r = Repo::new();
    r.file("file", "one\r\ntwo\r\n");
    r.commit();
    r.file(".gitattributes", "file text=auto\n");
    r.commit();
    let head = r.shot("HEAD");
    fs::File::open(r.path.join("file"))
        .unwrap()
        .set_modified(std::time::SystemTime::UNIX_EPOCH)
        .unwrap();
    let work = r.shot("WORKTREE");
    assert_eq!(work.tree(), head.tree());
    assert!(
        !r._tmp
            .path()
            .join("cache")
            .join(&head.files()["file"].id)
            .exists()
    );
}

#[test]
fn external_filter_only_disables_identity_for_raw_changes() {
    let r = Repo::new();
    r.file(".gitattributes", "file filter=external\n");
    r.file("file", "unchanged");
    r.commit();
    r.git(&["config", "filter.external.clean", "false"]);
    let prepare = || {
        r.code()
            .prepare(core::Prepare {
                scope: r.scope(),
                number: 1,
                payload: json!({"head":"WORKTREE"}),
                previous: None,
            })
            .unwrap()
    };
    let tree = r.git(&["rev-parse", "HEAD^{tree}"]);
    assert_eq!(prepare().identity.as_ref(), Some(&tree));
    fs::File::open(r.path.join("file"))
        .unwrap()
        .set_modified(std::time::SystemTime::UNIX_EPOCH)
        .unwrap();
    assert_eq!(prepare().identity.as_ref(), Some(&tree));
    r.file("file", "dirty");
    assert!(prepare().identity.is_none());
}

#[test]
fn unknown_large_contents_are_not_equal() {
    let r = Repo::new();
    let size = (1 << 20) + 1;
    r.file("extra", vec![1; size]);
    let a = r.shot("WORKTREE");
    r.file("extra", vec![2; size]);
    let b = r.shot("WORKTREE");
    assert_eq!(
        r.reader
            .compare(&b, Some(&a))
            .unwrap()
            .changed_paths()
            .unwrap()["extra"]
            .status,
        Status::Modified
    );
}

#[test]
fn index_rewrites_cannot_hide_a_file() {
    if let Ok(path) = std::env::var("TEST_LISTING_RACE") {
        let reader = Reader::new(
            &path,
            Arc::new(
                DirectoryStore::new(Path::new(&path).parent().unwrap().join("store")).unwrap(),
            ),
        )
        .unwrap();
        let s = reader.snapshot("WORKTREE").unwrap();
        assert!(s.files().contains_key("moving"));
        assert!(s.files().contains_key("tracked"));
        return;
    }
    let r = Repo::new();
    r.file("tracked", "a");
    r.commit();
    r.file("moving", "b");
    let real = std::env::split_paths(&std::env::var_os("PATH").unwrap())
        .map(|p| p.join("git"))
        .find(|p| p.is_file())
        .unwrap();
    let bin = r._tmp.path().join("git");
    fs::write(
        &bin,
        format!(
            r#"#!/bin/sh
case " $* " in
    *" ls-files "*)
        '{0}' "$@" || exit 1
        : > .git/interleaved
        echo change >> tracked
        '{0}' add moving tracked || exit 1
        ;;
    *) exec '{0}' "$@" ;;
esac
"#,
            real.display()
        ),
    )
    .unwrap();
    fs::set_permissions(&bin, fs::Permissions::from_mode(0o755)).unwrap();
    assert!(
        Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "index_rewrites_cannot_hide_a_file"])
            .env("TEST_LISTING_RACE", &r.path)
            .env("PATH", r._tmp.path())
            .status()
            .unwrap()
            .success()
    );
    assert!(r.path.join(".git/interleaved").exists());
}

// Real files are only needed for the paths a snapshot keeps. A wrapper
// appends the rest of a listing larger than the 32 MiB output limit to
// Git's own, so the reader must stream it as Git writes it.
#[test]
fn untracked_listing_can_exceed_git_output_buffer() {
    let name = |i: usize| format!("{i:06}{}", "a".repeat(239));
    if let Ok(path) = std::env::var("TEST_UNTRACKED_LISTING") {
        let path = Path::new(&path);
        let reader = Reader::new(
            path,
            Arc::new(DirectoryStore::new(path.parent().unwrap().join("cache")).unwrap()),
        )
        .unwrap();
        let shot = reader.snapshot("WORKTREE").unwrap();
        assert_eq!(shot.files().len(), 1000);
        assert_eq!(shot.omitted_count(), 139_000);
        assert_eq!(shot.omitted().len(), 32);
        assert_eq!(shot.omitted()[0], name(1000));
        fs::write(path.parent().unwrap().join("checked"), "").unwrap();
        return;
    }
    let r = Repo::new();
    for i in 0..1000 {
        r.file(&name(i), []);
    }
    let listing = r._tmp.path().join("listing");
    let mut records = Vec::new();
    for i in 1000..140_000 {
        records.extend_from_slice(format!("? {}\0", name(i)).as_bytes());
    }
    assert!(records.len() > 32 << 20);
    fs::write(&listing, records).unwrap();
    let real = std::env::split_paths(&std::env::var_os("PATH").unwrap())
        .map(|p| p.join("git"))
        .find(|p| p.is_file())
        .unwrap();
    let bin = r._tmp.path().join("git");
    fs::write(
        &bin,
        format!(
            r#"#!/bin/sh
case " $* " in
    *" ls-files "*" --others "*)
        '{0}' "$@" || exit 1
        : > '{1}.served'
        exec /bin/cat '{1}'
        ;;
    *) exec '{0}' "$@" ;;
esac
"#,
            real.display(),
            listing.display()
        ),
    )
    .unwrap();
    fs::set_permissions(&bin, fs::Permissions::from_mode(0o755)).unwrap();
    assert!(
        Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "untracked_listing_can_exceed_git_output_buffer"])
            .env("TEST_UNTRACKED_LISTING", &r.path)
            .env("PATH", r._tmp.path())
            .status()
            .unwrap()
            .success()
    );
    assert!(r._tmp.path().join("listing.served").exists());
    assert!(r._tmp.path().join("checked").exists());
}

fn objects(cache: &Path) -> usize {
    fs::read_dir(cache)
        .unwrap()
        .filter(|e| {
            e.as_ref()
                .unwrap()
                .file_name()
                .to_str()
                .unwrap()
                .bytes()
                .all(|b| b.is_ascii_hexdigit())
        })
        .count()
}

#[test]
fn unborn_and_intent_to_add_files_are_saved_outside_git() {
    let r = Repo::new();
    r.file("staged", "staged");
    r.file("intent", "working");
    r.file("empty", "");
    r.git(&["add", "staged"]);
    r.git(&["add", "-N", "intent", "empty"]);
    let rev = r.prepare(json!({"head":"WORKTREE"}), 1).unwrap();
    r.code().pin(r.scope(), 7, &rev).unwrap();
    fs::remove_dir_all(r.path.join(".git")).unwrap();
    let (shot, _) = r.code().snapshots(r.scope(), &rev).unwrap();
    assert_eq!(shot.checkout(), None);
    let view = r.reader.compare(&shot, None).unwrap();
    assert_eq!(view.rows("staged").unwrap().rows[0].text, "staged");
    assert_eq!(view.rows("intent").unwrap().rows[0].text, "working");
    assert!(view.rows("empty").unwrap().rows.is_empty());
}

#[test]
fn crlf_split_across_buffers_is_normalized_before_comparison() {
    let r = Repo::new();
    r.file(".gitattributes", "file text\n");
    let text = format!("{}\r\nend\r", "x".repeat(65535));
    r.file("file", &text);
    r.commit();
    fs::File::open(r.path.join("file"))
        .unwrap()
        .set_modified(std::time::SystemTime::UNIX_EPOCH)
        .unwrap();
    assert_eq!(r.shot("WORKTREE").tree(), r.shot("HEAD").tree());
    r.file("file", format!("{text}extra"));
    assert_eq!(
        r.shot("WORKTREE").files()["file"].id,
        r.git(&["hash-object", "file"])
    );
}

#[test]
fn missing_checkout_still_pins_base() {
    let r = Repo::new();
    r.file("f", "base");
    let base = r.commit();
    r.file("f", "checkout");
    let checkout = r.commit();
    let rev = r
        .prepare(json!({"head":"WORKTREE","base":base}), 1)
        .unwrap();
    r.git(&["reset", "--hard", &base]);
    prune(&r);
    for _ in 0..2 {
        assert!(matches!(r.code().pin(r.scope(), 7, &rev),
            Err(core::Error::Permanent(message)) if message.contains(&checkout)));
        assert_eq!(r.git(&["rev-parse", "refs/review-master/7/1-base"]), base);
    }
}

#[test]
fn removed_linked_worktree_registration_is_permanent() {
    let r = Repo::new();
    r.file("f", "base");
    r.commit();
    let linked = r._tmp.path().join("linked");
    let scope = linked.to_str().unwrap();
    r.git(&["worktree", "add", "-q", "--detach", scope]);
    let rev = r.prepare(json!({"head":"HEAD"}), 1).unwrap();
    fs::remove_dir_all(r.path.join(".git/worktrees/linked")).unwrap();
    assert!(matches!(
        r.code().pin(scope, 7, &rev),
        Err(core::Error::Permanent(_))
    ));
}

#[test]
fn recapture_repairs_corrupt_objects() {
    let r = Repo::plain();
    r.file("f", "content");
    let rev = r.prepare(json!({"head":"WORKTREE"}), 1).unwrap();
    let (shot, _) = r.code().snapshots(r.scope(), &rev).unwrap();
    let dir = r._tmp.path().join("cache");
    let store = DirectoryStore::new(&dir).unwrap();
    for id in [
        &shot.files()["f"].id[..],
        rev.payload["head"]["manifest"].as_str().unwrap(),
    ] {
        let path = dir.join(id);
        let original = fs::read(&path).unwrap();
        fs::write(&path, b"").unwrap();
        assert!(!store.contains(id));
        assert!(store.get(id, 1024).is_err());
        r.prepare(json!({"head":"WORKTREE"}), 1).unwrap();
        assert_eq!(fs::read(path).unwrap(), original);
    }
}

#[tokio::test]
async fn corrupt_historical_blob_does_not_block_revision() {
    let r = Repo::plain();
    r.file("f", "old\n");
    let db = r.store().await;
    let payload = json!({"head":"WORKTREE"});
    let one = db
        .submit(
            "s".into(),
            None,
            r.submission(
                payload.clone(),
                vec![item(json!({"path":"f","lines":[[1,1]]}))],
            ),
        )
        .await
        .unwrap();
    let (shot, _) = r.code().snapshots(r.scope(), &one.revision).unwrap();
    fs::write(
        r._tmp.path().join("cache").join(&shot.files()["f"].id),
        "bad\n",
    )
    .unwrap();
    r.file("f", "replacement\n");
    let two = db
        .revise("s".into(), None, next(one.review, payload))
        .await
        .unwrap();
    assert_eq!(two.revision.items[0].target["missing"], true);
}

/// Git's index can no longer vouch for the file.
fn touch(r: &Repo, name: &str) {
    fs::File::open(r.path.join(name))
        .unwrap()
        .set_modified(std::time::SystemTime::UNIX_EPOCH)
        .unwrap();
}

#[test]
fn lfs_files_are_compared_by_their_pointer() {
    let r = Repo::new();
    // The SHA-256 of "abc", from FIPS 180-2.
    let abc = "version https://git-lfs.github.com/spec/v1\noid sha256:\
        ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad\nsize 3\n";
    let mut extended = abc.replace("oid", "ext-0-a sha256:0\noid");
    extended.pop();
    for (name, text) in [("a", abc), ("b", abc), ("empty", ""), ("held", &extended)] {
        r.file(name, text);
    }
    r.commit();
    r.file(
        ".gitattributes",
        "* filter=lfs text eol=crlf\n.git* !filter\n",
    );
    r.commit();
    r.file("a", "abc");
    r.file("b", "abcd");
    r.file("new", "abc");
    touch(&r, "empty");
    touch(&r, "held");
    let changes = || {
        let (head, base) = (r.shot("WORKTREE"), r.shot("HEAD"));
        let view = r.reader.compare(&head, Some(&base)).unwrap();
        assert!(view.notices.is_empty());
        let paths = view.changed_paths().unwrap().keys().cloned();
        (
            paths.collect::<Vec<_>>(),
            view.rows("b").unwrap(),
            r.shot("WORKTREE").files()["new"].id.clone(),
        )
    };
    let (paths, rows, new) = changes();
    assert_eq!(paths, ["b", "new"]);
    assert_eq!(rows.notices, [Notice::Lfs(3), Notice::Lfs(4)]);
    assert_eq!(new, r.git(&["rev-parse", "HEAD:a"]));

    // An extension changes what the pointer names, so that is not known.
    r.git(&["config", "lfs.extension.x.clean", "false"]);
    assert!(changes().1.notices.contains(&Notice::RawFilter));
}

#[test]
fn an_expanded_ident_is_not_a_change() {
    let r = Repo::new();
    r.file("file", "a $Id$ $Id: open\n$Id$\n");
    r.file(".gitattributes", "file ident\n");
    r.commit();
    r.file("file", "a $Id: 1 $ $Id: open\n$Id: 2 $\n");
    let (head, base) = (r.shot("WORKTREE"), r.shot("HEAD"));
    let view = r.reader.compare(&head, Some(&base)).unwrap();
    assert!(view.changed_paths().unwrap().is_empty());
}

#[test]
fn filtered_files_of_the_same_size_may_have_changed() {
    let r = Repo::new();
    r.file(
        ".gitattributes",
        "sed filter=external\nwide working-tree-encoding=UTF-16BE\n",
    );
    r.git(&["config", "filter.external.clean", "printf stored"]);
    r.file("sed", "plain text");
    r.file("wide", b"\0w\0i\0d\0e");
    r.commit();
    touch(&r, "sed");
    touch(&r, "wide");
    let base = r.shot("HEAD");
    let head = r.shot("WORKTREE");
    assert_eq!(head.tree(), base.tree());
    let view = r.reader.compare(&head, Some(&base)).unwrap();
    assert!(view.changed_paths().unwrap().is_empty());
    let rows = view.rows("sed").unwrap();
    assert_eq!(rows.notices, [Notice::RawFilter, Notice::MaybeChanged]);
    let prepared = r.code().prepare(core::Prepare {
        scope: r.scope(),
        number: 1,
        payload: json!({"head":"WORKTREE"}),
        previous: None,
    });
    assert!(prepared.unwrap().identity.is_none());

    // The executable bit is certain all the same.
    let path = r.path.join("wide");
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    let head = r.shot("WORKTREE");
    let view = r.reader.compare(&head, Some(&base)).unwrap();
    let paths: Vec<_> = view.changed_paths().unwrap().keys().collect();
    assert_eq!(paths, ["wide"]);
    assert_eq!(head.files()["wide"].id, base.files()["wide"].id);
    fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();

    r.file("sed", "longer plain text");
    r.file("wide", "short");
    let head = r.shot("WORKTREE");
    assert!(head.uncertain().is_empty());
    let view = r.reader.compare(&head, Some(&base)).unwrap();
    assert_eq!(view.changed_paths().unwrap().len(), 2);
    assert_eq!(view.rows("sed").unwrap().notices, [Notice::RawFilter]);
}

#[test]
fn an_index_entry_without_a_size_decides_nothing_about_a_filtered_file() {
    let r = Repo::new();
    r.file(".gitattributes", "* filter=external\n.git* !filter\n");
    r.git(&["config", "filter.external.clean", "printf stored"]);
    r.file("file", "plain text");
    r.commit();
    // Git leaves the size and times out of an entry that it reads from a tree.
    r.git(&["read-tree", "--empty"]);
    r.git(&["read-tree", "HEAD"]);
    // `git add -N` leaves them out as well, and an empty blob for the file.
    r.file("new", "one\ntwo\n");
    r.git(&["add", "-N", "new"]);
    let (head, base) = (r.shot("WORKTREE"), r.shot("HEAD"));
    assert_eq!(head.uncertain().iter().collect::<Vec<_>>(), ["file"]);
    let view = r.reader.compare(&head, Some(&base)).unwrap();
    let paths: Vec<_> = view.changed_paths().unwrap().keys().collect();
    assert_eq!(paths, ["new"]);
    assert_eq!(view.rows("new").unwrap().rows.len(), 2);
}

#[test]
fn a_change_is_known_by_both_of_its_sides() {
    let r = Repo::new();
    r.file("edited", "one\n");
    r.file("gone", "gone\n");
    r.file("old", "a text that moves to another name\n");
    r.file("script", "exit\n");
    r.file("image", b"\0one");
    let base = r.shot(&r.commit());
    r.file("edited", "two\n");
    fs::remove_file(r.path.join("gone")).unwrap();
    fs::rename(r.path.join("old"), r.path.join("new")).unwrap();
    fs::set_permissions(r.path.join("script"), fs::Permissions::from_mode(0o755)).unwrap();
    r.file("image", b"\0two");
    let id = |head: &Snapshot, base: &Snapshot, path: &str| {
        let view = r.reader.compare(head, Some(base)).unwrap();
        view.change_id(path).unwrap()
    };
    let paths = ["edited", "gone", "new", "script", "image"];
    let ids = |head: &Snapshot, base: &Snapshot| paths.map(|path| id(head, base, path));
    let edits = r.shot("WORKTREE");
    let read = ids(&edits, &base);
    // The commit of the same, and one that leaves these files alone.
    r.commit();
    r.file("other", "more\n");
    let after = r.shot(&r.commit());
    assert_eq!(ids(&after, &base), read);
    // Turned around, each is another change.
    let back = ["edited", "gone", "old", "script", "image"].map(|path| id(&base, &after, path));
    assert!(read.iter().all(|id| !back.contains(id)));
    // So it is with another text or mode on either side, or without the rename.
    r.file("edited", "three\n");
    r.file("image", b"\0three");
    r.file("script", "exit 1\n");
    r.file("gone", "back\n");
    r.file("old", "a text that moves to another name\n");
    let last = r.shot("WORKTREE");
    for (now, was) in ids(&last, &base).iter().zip(&read) {
        assert_ne!(now, was);
    }
    assert_ne!(id(&last, &after, "edited"), id(&last, &base, "edited"));
    // An edit that nobody would see must not keep a mark.
    r.file(".gitattributes", "edited filter=external\n");
    r.git(&["config", "filter.external.clean", "printf stored"]);
    r.git(&["add", "edited"]);
    let filtered = r.shot("WORKTREE");
    let view = r.reader.compare(&filtered, Some(&base)).unwrap();
    assert!(filtered.uncertain().contains("edited"));
    assert_eq!(view.change_id("edited"), None);
}

#[tokio::test]
async fn a_target_that_may_have_changed_is_read_again() {
    let r = Repo::new();
    r.file(".gitattributes", "sed filter=external\n");
    r.git(&["config", "filter.external.clean", "printf stored"]);
    r.file("sed", "plain text");
    r.file("other", "text");
    r.commit();
    let db = r.store().await;
    let payload = json!({"head":"WORKTREE"});
    let items = ["sed", "other"].map(|path| item(json!({"path":path})));
    let one = r.submission(payload.clone(), items.to_vec());
    let one = db.submit("s".into(), None, one).await.unwrap();
    for item in ["it_1", "it_2"] {
        db.check(one.review, 1, item.into(), true).await.unwrap();
    }
    r.file("sed", "plain-text");
    let two = db.revise("s".into(), None, next(one.review, payload.clone()));
    let two = two.await.unwrap();
    assert_eq!(two.carried, ["it_2"]);
    assert!(two.revision.changed.contains("it_1"));
}
