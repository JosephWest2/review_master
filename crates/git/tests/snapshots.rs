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
    fn shot(&self, at: &str) -> Snapshot {
        self.reader.snapshot(at).unwrap()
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
    assert_eq!(wt.untracked(), [".gitattributes", "extra"]);
    assert_eq!(wt.omitted(), ["big"]);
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
    fs::File::create(r.path.join("tracked"))
        .unwrap()
        .set_len(17 << 20)
        .unwrap();
    assert!(r.reader.snapshot("WORKTREE").is_err());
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
        let prepared = self.code().prepare(core::Prepare {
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
        core::Store::open(
            ":memory:",
            vec![Arc::new(self.code())],
            core::Settings::default(),
        )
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
        priority: core::Priority::Medium,
        note: String::new(),
        target,
        added_by: None,
    }
}
fn next(id: core::Id, payload: Value) -> core::RevisionInput {
    core::RevisionInput {
        review: id,
        payload,
        notes: String::new(),
        items: None,
        options: None,
        addresses: vec![],
    }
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
    assert!(
        r.reader
            .snapshot("HEAD")
            .unwrap_err()
            .to_string()
            .contains("shallow")
    );
    fs::remove_file(r.path.join(".git/shallow")).unwrap();
    let blob = r.git(&["rev-parse", "HEAD:b"]);
    fs::remove_file(
        r.path
            .join(format!(".git/objects/{}/{}", &blob[..2], &blob[2..])),
    )
    .unwrap();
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
            .add_items(
                None,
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
async fn worktree_submission_survives_reopen_without_creating_objects_or_refs() {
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
    assert_eq!(state(), before);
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
    assert!(
        r.reader
            .snapshot(&commit)
            .unwrap_err()
            .to_string()
            .contains("unsafe")
    );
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
    let bare = r._tmp.path().join("bare");
    r.git(&["clone", "-q", "--bare", ".", bare.to_str().unwrap()]);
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
        .add_items(
            None,
            None,
            core::Target::Review {
                review: rec.review,
                revision: 1,
            },
            vec![item(json!({"path":"a","lines":[[1,1]]}))],
        )
        .await
        .unwrap();
    let mut addition = item(json!({"path":"./a","lines":[[1,1],[1,1]]}));
    addition.note = "update".into();
    let edit = core::Amendment {
        review: rec.review,
        revision: 1,
        title: None,
        summary: None,
        items: Some(vec![addition]),
    };
    let amended = db.amend("s".into(), None, edit).await.unwrap();
    assert_eq!(amended.revision.items.len(), 1);
    assert_eq!(amended.revision.items[0].id, owner[0].id);
    assert!(amended.revision.warnings.is_empty());
    db.check(rec.review, 1, owner[0].id.clone(), true)
        .await
        .unwrap();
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
async fn symbols_are_resolved_before_matching_owner_ranges() {
    struct Index;
    impl SymbolResolver for Index {
        fn resolve(
            &self,
            path: &str,
            bytes: &[u8],
            symbol: &str,
            _: Instant,
        ) -> anyhow::Result<[usize; 2]> {
            assert_eq!(
                (path, bytes, symbol),
                ("file", b"fn example() {}".as_slice(), "example")
            );
            Ok([1, 1])
        }
    }
    let r = Repo::new();
    r.file("file", "fn example() {}");
    r.commit();
    let code = r.code().with_symbols(Arc::new(Index));
    let db = core::Store::open(":memory:", vec![Arc::new(code)], core::Settings::default())
        .await
        .unwrap();
    let list = core::ReadingList {
        scope: r.scope().into(),
        kind: "code".into(),
        title: "Read".into(),
        items: vec![],
    };
    db.set_reading_list("s".into(), None, list.clone())
        .await
        .unwrap();
    let target = core::Target::Scope {
        scope: r.scope().into(),
        kind: "code".into(),
    };
    let owner = db
        .add_items(
            None,
            None,
            target,
            vec![item(json!({"path":"file","lines":[[1,1]]}))],
        )
        .await
        .unwrap();
    let result = db
        .set_reading_list(
            "s".into(),
            None,
            core::ReadingList {
                items: vec![item(json!({"path":"file","symbol":"example"}))],
                ..list
            },
        )
        .await
        .unwrap();
    assert_eq!(result.items, owner);
}
