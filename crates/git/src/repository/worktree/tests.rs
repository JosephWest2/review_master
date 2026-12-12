use super::*;
use std::process::Command;

fn git(dir: &Path, args: &[&str]) {
    assert!(
        Command::new("git")
            .current_dir(dir)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .args([
                "-c",
                "user.name=Test",
                "-c",
                "user.email=test@example.invalid"
            ])
            .args(args)
            .status()
            .unwrap()
            .success()
    );
}

#[test]
fn same_tick_metadata_is_rechecked_in_index_and_cache() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("repo");
    fs::create_dir(&root).unwrap();
    git(&root, &["init", "-q", "-b", "main"]);
    let path = root.join("f");
    fs::write(&path, "old").unwrap();
    git(&root, &["add", "."]);
    git(&root, &["commit", "-qm", "initial"]);
    let store = Arc::new(DirectoryStore::new(tmp.path().join("store")).unwrap());
    let reader = Reader::new(&root, store.clone()).unwrap();
    let head = reader.snapshot("HEAD").unwrap();
    fs::write(&path, "new").unwrap();
    let f = fs::File::open(&path).unwrap();
    let stat = rustix::fs::fstat(&f).unwrap();
    // Simulate a coarse clock: the original metadata still matches
    // exactly after a same-size edit within the verification tick.
    let tick = (stat.st_mtime as _, stat.st_mtime_nsec as _);
    let cached = [
        stat.st_ctime as _,
        stat.st_ctime_nsec as _,
        stat.st_mtime as _,
        stat.st_mtime_nsec as _,
        0,
        stat.st_ino as _,
        stat.st_uid,
        stat.st_gid,
        3,
    ];
    let old = &head.files["f"];
    assert!(clean(&stat, cached, old.mode, (i64::MAX, 0)));
    assert!(!clean(&stat, cached, old.mode, tick));
    let key = hash(reader.root.as_os_str().as_encoded_bytes(), Kind::Sha256).unwrap();
    let c = Candidate {
        path: "f".into(),
        index: Some(old.clone()),
        extra: false,
    };
    let mut cache = Cache::default();
    cache.insert(tick, &c, &stat, Attributes::default(), old);
    assert!(cache.get(&c, &stat, &Attributes::default()).is_none());
    // Also model a cache written by a clock with lower resolution
    // than the process clock. Its on-disk timestamp ties the edit.
    cache.insert((i64::MAX, 0), &c, &stat, Attributes::default(), old);
    cache.save(store.as_ref(), &key).unwrap();
    fs::File::open(tmp.path().join("store").join(format!("verified-{key}")))
        .unwrap()
        .set_modified(f.metadata().unwrap().modified().unwrap())
        .unwrap();
    assert!(
        Cache::open(store.as_ref(), &key)
            .get(&c, &stat, &Attributes::default())
            .is_none()
    );
    assert_eq!(
        reader.snapshot("WORKTREE").unwrap().files["f"].id,
        hash(b"new", Kind::Sha1).unwrap()
    );
}

#[test]
fn hashing_timeout_is_explicit() {
    let tmp = tempfile::tempdir().unwrap();
    let reader = Reader::new(
        tmp.path(),
        Arc::new(DirectoryStore::new(tmp.path()).unwrap()),
    )
    .unwrap()
    .with_timeout(Duration::ZERO);
    let dir = fs::File::open(tmp.path()).unwrap();
    fs::write(tmp.path().join("f"), "file").unwrap();
    let (_, name, stat) = locate(&dir, "f").unwrap().unwrap();
    let mut content = Content::open(&dir, name, &stat).unwrap();
    let err = content
        .verify(
            &mut reader.operation(),
            Kind::Sha1,
            Attributes::default(),
            None,
        )
        .unwrap_err();
    assert!(err.to_string().contains("timed out while hashing"));
}

#[test]
fn verified_over_budget_entries_compare_by_content() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("repo");
    fs::create_dir(&root).unwrap();
    git(&root, &["init", "-q", "-b", "main"]);
    let path = root.join("f");
    fs::write(&path, "first").unwrap();
    git(&root, &["add", "."]);
    git(&root, &["commit", "-qm", "initial"]);
    let reader = Reader::new(
        &root,
        Arc::new(DirectoryStore::new(tmp.path().join("store")).unwrap()),
    )
    .unwrap();
    let capture = || reader.operation().capture(None, 1).unwrap();
    fs::write(&path, "second").unwrap();
    let a = capture();
    let b = capture();
    assert!(a.files["f"].unavailable() && b.files["f"].unavailable());
    assert!(
        reader
            .compare(&a, Some(&b))
            .unwrap()
            .changed_paths()
            .unwrap()
            .is_empty()
    );
    fs::write(&path, "third!").unwrap();
    assert_eq!(
        reader
            .compare(&capture(), Some(&b))
            .unwrap()
            .changed_paths()
            .unwrap()["f"]
            .status,
        Status::Modified
    );
    fs::write(&path, "first").unwrap();
    git(&root, &["rm", "-q", "--cached", "f"]);
    assert_eq!(capture().tree(), reader.snapshot("HEAD").unwrap().tree());
}

#[test]
fn untracked_limit_keeps_eligible_paths_and_counts_the_tail() {
    let mut data = b"nested/\0first\0".to_vec();
    for _ in 0..40 {
        data.extend_from_slice(b"bad/\0");
    }
    data.extend_from_slice(b"second\0third\0fourth\0");
    let (size, (prefix, extra)) =
        untracked(io::BufReader::with_capacity(3, data.as_slice()), 2).unwrap();
    assert_eq!(size, prefix.len());
    assert!(prefix.ends_with(b"second\0"));
    assert_eq!(extra, 11);
}

#[test]
fn touched_and_copied_files_do_not_consume_storage_budget() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("repo");
    fs::create_dir(&root).unwrap();
    git(&root, &["init", "-q", "-b", "main"]);
    for n in 0..8 {
        fs::write(root.join(n.to_string()), format!("content {n}")).unwrap();
    }
    git(&root, &["add", "."]);
    git(&root, &["commit", "-qm", "initial"]);
    for copy in [true, false] {
        let path = if copy {
            let dest = tmp.path().join("copy");
            assert!(
                Command::new("cp")
                    .arg("-a")
                    .arg(&root)
                    .arg(&dest)
                    .status()
                    .unwrap()
                    .success()
            );
            dest
        } else {
            for n in 0..8 {
                fs::File::open(root.join(n.to_string()))
                    .unwrap()
                    .set_modified(std::time::SystemTime::UNIX_EPOCH)
                    .unwrap();
            }
            root.clone()
        };
        let reader = || {
            Reader::new(
                &path,
                Arc::new(DirectoryStore::new(tmp.path().join("cache")).unwrap()),
            )
            .unwrap()
        };
        let head = reader().snapshot("HEAD").unwrap();
        for pass in 0..2 {
            let reader = reader();
            let mut op = reader.operation();
            let s = op.capture(None, 5).unwrap();
            assert!(
                reader
                    .compare(&s, Some(&head))
                    .unwrap()
                    .changed_paths()
                    .unwrap()
                    .is_empty()
            );
            assert_eq!(s.tree(), head.tree());
            assert!(!s.tree().is_empty() && s.stored.is_empty());
            assert_eq!(op.file_bytes, if pass == 0 { 72 } else { 0 });
        }
    }
}

#[test]
#[ignore = "release capture measurement on 50,000 files"]
fn measure_worktree() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("repo");
    fs::create_dir(&root).unwrap();
    git(&root, &["init", "-q", "-b", "main"]);
    let path = |i| root.join(format!("dir{}/file{i}", i / 1000));
    for i in 0..50_000 {
        if i % 1000 == 0 {
            fs::create_dir(path(i).parent().unwrap()).unwrap();
        }
        let mut data = [b'x'; 10240];
        data[..4].copy_from_slice(&(i as u32).to_le_bytes());
        fs::write(path(i), data).unwrap();
    }
    git(&root, &["add", "."]);
    git(&root, &["-c", "gc.auto=0", "commit", "-qm", "initial"]);
    let cache = tmp.path().join("store");
    let reader = Reader::new(&root, Arc::new(DirectoryStore::new(&cache).unwrap())).unwrap();
    let head = reader.snapshot("HEAD").unwrap();
    let measure = |name: &str, changed: usize| {
        let mut op = reader.operation();
        let start = Instant::now();
        let shot = op.worktree().unwrap();
        let elapsed = start.elapsed();
        let count = fs::read_dir(&cache)
            .unwrap()
            .filter(|e| e.as_ref().unwrap().file_name().len() == 40)
            .count();
        eprintln!(
            "{name}: {elapsed:?}, {} working bytes, {count} objects",
            op.file_bytes
        );
        assert_eq!(count, changed);
        assert_eq!(
            reader
                .compare(&shot, Some(&head))
                .unwrap()
                .changed_paths()
                .unwrap()
                .len(),
            changed
        );
        assert_eq!(shot.tree() == head.tree(), changed == 0);
    };
    measure("clean", 0);
    let time = std::time::SystemTime::now();
    for i in 0..50_000 {
        fs::File::open(path(i)).unwrap().set_modified(time).unwrap();
    }
    measure("touched", 0);
    measure("repeat", 0);
    fs::write(path(0), [b'y'; 10240]).unwrap();
    measure("edited", 1);
}

#[test]
fn content_exceeding_the_remaining_budget_stays_present_without_a_blob() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("plain");
    let cache = tmp.path().join("cache");
    fs::create_dir(&root).unwrap();
    fs::write(root.join("a"), "1234").unwrap();
    fs::write(root.join("b"), "5678").unwrap();
    let reader = Reader::new(&root, Arc::new(DirectoryStore::new(&cache).unwrap())).unwrap();
    // Use the same limit check without hashing 128 MiB in a debug build.
    let shot = reader.operation().capture(None, 7).unwrap();
    assert_eq!(shot.files.len(), 2);
    assert!(!shot.files["a"].unavailable());
    assert!(shot.files["b"].unavailable());
    assert_eq!(shot.files["b"].size, 4);
    assert_eq!(
        reader
            .compare(&shot, None)
            .unwrap()
            .rows("b")
            .unwrap()
            .notices,
        [Notice::Large]
    );
    assert_eq!(fs::read_dir(cache).unwrap().count(), 1);
    assert!(shot.tree().is_empty());
}
