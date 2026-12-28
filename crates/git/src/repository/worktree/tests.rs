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
                "maintenance.auto=false",
                "-c",
                "gc.auto=0",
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
    let c = Candidate {
        path: "f".into(),
        index: Some(old.clone()),
        size: None,
        extra: false,
    };
    let mut cache = Cache::default();
    cache.insert(tick, &c, &stat, Attributes::default(), old);
    assert!(cache.get(&c, &stat, &Attributes::default()).is_none());
    cache.insert((tick.0 + 1, tick.1), &c, &stat, Attributes::default(), old);
    cache.save(store.as_ref(), &reader.root).unwrap();
    assert!(
        Cache::open(store.as_ref(), &reader.root)
            .get(&c, &stat, &Attributes::default())
            .is_none()
    );
    assert_eq!(
        reader.snapshot("WORKTREE").unwrap().files["f"].id,
        hash(b"new", Kind::Sha1).unwrap()
    );
}

/// Tests that read much set their own limits, so that none depends on the speed of
/// the machine.
#[test]
fn a_reader_starts_with_the_default_limits() {
    let tmp = tempfile::tempdir().unwrap();
    let store = Arc::new(DirectoryStore::new(tmp.path()).unwrap());
    let reader = Reader::new(tmp.path(), store).unwrap();
    let before = Instant::now();
    let deadline = reader.operation().deadline;
    let limit = Duration::from_secs(8);
    assert!(before + limit <= deadline && deadline <= Instant::now() + limit);
    assert_eq!(reader.budgets.file_bytes, 16 << 20);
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
    let mut content = Content::open(&dir, name, &stat, false, &reader.operation()).unwrap();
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
fn the_index_decides_the_executable_bit_without_file_modes() {
    use std::os::unix::fs::PermissionsExt;
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("repo");
    fs::create_dir(&root).unwrap();
    git(&root, &["init", "-q", "-b", "main"]);
    let set = |name: &str, mode| {
        fs::set_permissions(root.join(name), fs::Permissions::from_mode(mode)).unwrap()
    };
    for (name, mode) in [("plain", 0o644), ("run", 0o755)] {
        fs::write(root.join(name), name).unwrap();
        set(name, mode);
    }
    git(&root, &["add", "."]);
    git(&root, &["commit", "-qm", "initial"]);
    set("plain", 0o755);
    set("run", 0o644);
    let store = Arc::new(DirectoryStore::new(tmp.path().join("store")).unwrap());
    let reader = Reader::new(&root, store).unwrap();
    // Everything counts as old enough for the verification cache.
    let capture = || {
        let mut op = reader.operation();
        op.capture_at(None, MAX_BYTES, (i64::MAX, 0)).unwrap()
    };
    let head = reader.snapshot("HEAD").unwrap();
    assert_ne!(capture().tree(), head.tree());
    git(&root, &["config", "core.fileMode", "false"]);
    assert_eq!(capture().tree(), head.tree());
    fs::write(root.join("new"), "new").unwrap();
    set("new", 0o755);
    fs::write(root.join("run"), "edited").unwrap();
    let edited = capture();
    let modes = ["new", "plain", "run"].map(|name| edited.files[name].mode);
    assert_eq!(modes, [0o100644, 0o100644, 0o100755]);
    git(&root, &["config", "core.fileMode", "true"]);
    assert_eq!(capture().files["plain"].mode, 0o100755);
}

#[test]
fn untracked_limit_keeps_eligible_paths_and_counts_the_tail() {
    let mut data = b"? nested/\0? first\0".to_vec();
    for _ in 0..40 {
        data.extend_from_slice(b"? bad/\0");
    }
    data.extend_from_slice(b"? second\0? third\0? fourth\0H ");
    let (prefix, extra) =
        untracked(&mut io::BufReader::with_capacity(3, data.as_slice()), 2).unwrap();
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
            let s = op.capture_at(None, 5, (i64::MAX, 0)).unwrap();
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
    std::thread::sleep(Duration::from_millis(2100));
    measure("clean", 0);
    let time = std::time::SystemTime::now();
    for i in 0..50_000 {
        fs::File::open(path(i)).unwrap().set_modified(time).unwrap();
    }
    std::thread::sleep(Duration::from_millis(2100));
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

#[test]
fn coarse_repository_fine_store() {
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
    let old = &head.files["f"];
    let c = Candidate {
        path: "f".into(),
        index: Some(old.clone()),
        size: None,
        extra: false,
    };
    // Edit 1 at t=S+0.3 s gets the coarse stamp (S, 0). Capture starts at S+0.5 s.
    let f = fs::File::open(&path).unwrap();
    let mut stat = rustix::fs::fstat(&f).unwrap();
    let s = stat.st_mtime;
    stat.st_mtime_nsec = 0;
    stat.st_ctime = s;
    stat.st_ctime_nsec = 0;
    let before = (s as i64, 500_000_000);
    let mut cache = Cache::default();
    cache.insert(before, &c, &stat, Attributes::default(), old);
    // The store uses its own clock.
    cache.save(store.as_ref(), &reader.root).unwrap();
    // Edit 2 at S+0.8 s, same size, same inode: coarse stamp is still (S, 0).
    // The next capture loads the cache and looks the file up with the same stamp.
    let hit = Cache::open(store.as_ref(), &reader.root).get(&c, &stat, &Attributes::default());
    assert!(
        hit.is_none(),
        "stale cache hit for an edited file: {:?}",
        hit.map(|e| e.id)
    );
    assert!(!verify::predates_index(&stat, before));
    let safe = (before.0 + 3, 0);
    cache.insert(safe, &c, &stat, Attributes::default(), old);
    assert!(cache.get(&c, &stat, &Attributes::default()).is_some());
    stat.st_ino += 1;
    assert!(cache.get(&c, &stat, &Attributes::default()).is_none());
}

#[test]
fn test_repositories_disable_automatic_maintenance() {
    let tmp = tempfile::tempdir().unwrap();
    for option in ["maintenance.auto", "gc.auto"] {
        git(tmp.path(), &["config", "--get", option]);
    }
}

#[test]
fn staged_over_budget_content_keeps_its_fingerprint() {
    let tmp = tempfile::tempdir().unwrap();
    let reader = Reader::new(
        tmp.path(),
        Arc::new(DirectoryStore::new(tmp.path()).unwrap()),
    )
    .unwrap();
    let mut shot = Snapshot::default();
    let id = hash(b"staged", Kind::Sha1).unwrap();
    shot.files.insert(
        "f".into(),
        Entry {
            mode: 0o100644,
            size: 6,
            id: id.clone(),
        },
    );
    reader
        .operation()
        .preserve_index(&mut shot, &BTreeSet::new(), &mut 0)
        .unwrap();
    assert!(shot.files["f"].unavailable());
    assert_eq!(shot.fingerprints["f"], id);
}

#[test]
fn changing_file_uses_one_bounded_read_and_is_not_cached() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("repo");
    fs::create_dir(&root).unwrap();
    git(&root, &["init", "-q", "-b", "main"]);
    let path = root.join("log");
    fs::write(&path, "initial").unwrap();
    git(&root, &["add", "."]);
    fs::write(&path, "log\r\n").unwrap();
    fs::write(root.join(".gitattributes"), "log text\n").unwrap();
    let store = Arc::new(DirectoryStore::new(tmp.path().join("store")).unwrap());
    let reader = Reader::new(&root, store.clone()).unwrap();
    let mut op = reader.operation();
    op.on_read = Some(Box::new(move |_| {
        fs::OpenOptions::new()
            .append(true)
            .open(&path)
            .unwrap()
            .write_all(b"+")
            .unwrap();
    }));
    let shot = op.capture_at(None, MAX_BYTES, (i64::MAX, 0)).unwrap();
    let id = &shot.files["log"].id;
    assert_eq!(store.get(id, 100).unwrap(), b"log\n++");
    assert_eq!(hash(b"log\n++", Kind::Sha1).unwrap(), *id);
    assert!(
        reader
            .compare(&shot, None)
            .unwrap()
            .rows("log")
            .unwrap()
            .notices
            .contains(&Notice::Changing)
    );
    assert!(store.verification(&reader.root).is_none());
}

#[test]
fn timed_out_hashing_retains_completed_files_and_rechecks_missing_blobs() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("repo");
    fs::create_dir(&root).unwrap();
    git(&root, &["init", "-q", "-b", "main"]);
    for name in ["a", "b"] {
        fs::write(root.join(name), "old").unwrap();
    }
    git(&root, &["add", "."]);
    for name in ["a", "b"] {
        fs::write(root.join(name), name).unwrap();
    }
    let dir = tmp.path().join("store");
    let store = Arc::new(DirectoryStore::new(&dir).unwrap());
    let reader = Reader::new(&root, store.clone()).unwrap();
    let capture = |op: &mut Operation<'_>| op.capture_at(None, MAX_BYTES, (i64::MAX, 0));
    let mut op = reader.operation();
    op.on_read = Some(Box::new(|op| {
        if op.file_bytes > 2 {
            op.deadline = Instant::now();
        }
    }));
    assert!(
        capture(&mut op)
            .unwrap_err()
            .to_string()
            .contains("timed out")
    );
    let mut op = reader.operation();
    let shot = capture(&mut op).unwrap();
    assert_eq!(op.file_bytes, 2);
    let id = &shot.files["a"].id;
    fs::remove_file(dir.join(id)).unwrap();
    let mut op = reader.operation();
    assert_eq!(capture(&mut op).unwrap().files, shot.files);
    assert_eq!(op.file_bytes, 2);
    assert_eq!(store.get(id, 10).unwrap(), b"a");
}

/// An operation for a test that reads far more than a slow machine hashes
/// within the usual limit, and is not about time.
fn unhurried(reader: &Reader) -> Operation<'_> {
    let mut op = reader.operation();
    op.deadline += Duration::from_secs(600);
    op
}

#[test]
fn large_touched_file_matches_index_in_one_pass() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("repo");
    fs::create_dir(&root).unwrap();
    git(&root, &["init", "-q", "-b", "main"]);
    let path = root.join("log");
    let file = fs::File::create(&path).unwrap();
    let size = 2 * MAX_FILE + 1;
    file.set_len(size as u64).unwrap();
    git(&root, &["add", "."]);
    git(&root, &["commit", "-qm", "initial"]);
    let reader = Reader::new(
        &root,
        Arc::new(DirectoryStore::new(tmp.path().join("store")).unwrap()),
    )
    .unwrap();
    let head = reader.snapshot("HEAD").unwrap();
    let mut op = unhurried(&reader);
    let mut time = std::time::UNIX_EPOCH + Duration::from_secs(1);
    file.set_modified(time).unwrap();
    op.on_read = Some(Box::new(move |_| {
        time += Duration::from_secs(1);
        file.set_modified(time).unwrap();
    }));
    let shot = op.worktree().unwrap();
    assert_eq!(shot.files, head.files);
    assert!(shot.changing.is_empty());
    assert_eq!(op.file_bytes, size);
}

#[test]
fn an_lfs_file_over_the_budget_is_read_once() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("repo");
    fs::create_dir(&root).unwrap();
    git(&root, &["init", "-q", "-b", "main"]);
    fs::write(root.join("image"), "old").unwrap();
    git(&root, &["add", "."]);
    git(&root, &["commit", "-qm", "initial"]);
    fs::write(root.join(".gitattributes"), "image filter=lfs\n").unwrap();
    fs::write(root.join("image"), [7; 5000]).unwrap();
    let store = Arc::new(DirectoryStore::new(tmp.path().join("store")).unwrap());
    let reader = Reader::new(&root, store).unwrap();
    for first in [true, false] {
        let mut op = reader.operation();
        let shot = op.capture_at(None, 1000, (i64::MAX, 0)).unwrap();
        assert!(!shot.files["image"].unavailable());
        assert_eq!(op.file_bytes / 5000, usize::from(first));
    }
}

#[test]
fn large_file_touched_between_stat_and_open_can_still_be_verified() {
    let tmp = tempfile::tempdir().unwrap();
    let parent = fs::File::open(tmp.path()).unwrap();
    let file = fs::File::create(tmp.path().join("log")).unwrap();
    let size = 2 * MAX_FILE + 1;
    file.set_len(size as u64).unwrap();
    let observed = rustix::fs::fstat(&file).unwrap();
    file.set_modified(std::time::UNIX_EPOCH + Duration::from_secs(2))
        .unwrap();
    let reader = Reader::new(
        tmp.path(),
        Arc::new(DirectoryStore::new(tmp.path()).unwrap()),
    )
    .unwrap();
    let mut op = unhurried(&reader);
    let mut content = Content::open(&parent, "log", &observed, false, &op).unwrap();
    let (id, len) = content
        .verify(&mut op, Kind::Sha1, Attributes::default(), None)
        .unwrap();
    assert_eq!(len, size as u64);
    assert_eq!(id, hash(&vec![0; size], Kind::Sha1).unwrap());
    assert_eq!(op.file_bytes, size);
}

#[test]
fn unreadable_tracked_directory_names_the_index_path() -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let tmp = tempfile::tempdir()?;
    let root = tmp.path().join("repo");
    let config = root.join("config");
    fs::create_dir_all(&config)?;
    git(&root, &["init", "-q"]);
    fs::write(
        root.join("tsconfig.json"),
        r#"{"extends":"./config/base.json"}"#,
    )?;
    fs::write(config.join("base.json"), "{}")?;
    git(&root, &["add", "."]);
    git(&root, &["commit", "-qm", "tracked config"]);
    let store = Arc::new(DirectoryStore::new(tmp.path().join("store"))?);
    let reader = Reader::new(&root, store)?;
    let permissions = config.metadata()?.permissions();
    fs::set_permissions(&config, fs::Permissions::from_mode(0o000))?;
    let denied = fs::File::open(&config).is_err();
    let result = reader.snapshot("WORKTREE");
    fs::set_permissions(&config, permissions)?;
    if denied {
        let error = result.unwrap_err();
        assert!(
            format!("{error:#}").contains("config/base.json"),
            "{error:#}"
        );
        assert_eq!(
            error.downcast_ref::<io::Error>().unwrap().kind(),
            io::ErrorKind::PermissionDenied
        );
    }
    Ok(())
}

#[test]
fn a_large_file_that_keeps_changing_is_copied_now_and_then() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("source");
    fs::create_dir(&root).unwrap();
    let write = |name: &str, n: usize| {
        fs::write(root.join(name), vec![b'a' + n as u8; (1 << 20) + n]).unwrap()
    };
    let store = Arc::new(DirectoryStore::new(tmp.path().join("store")).unwrap());
    let reader = Reader::new(&root, store.clone()).unwrap();
    let capture = |look: bool| {
        let mut op = reader.operation();
        op.look = look;
        op.worktree().unwrap()
    };
    let size = |shot: &Snapshot| shot.files["log"].size - (1 << 20);
    write("log", 1);
    assert_eq!(size(&capture(true)), 1);
    // Looks show the last copy and say so. What else changed is new.
    for n in 2..5 {
        write("log", n);
        fs::write(root.join("small"), n.to_string()).unwrap();
        let shot = capture(true);
        assert_eq!(size(&shot), 1);
        assert!(shot.changing.contains("log") && !shot.changing.contains("small"));
        let small = store.get(&shot.files["small"].id, 9).unwrap();
        assert_eq!(small, n.to_string().as_bytes());
        assert!(store.contains(&shot.files["log"].id));
    }
    // A submission or Reload gets what is on disk, and so does a later look.
    let shot = capture(false);
    assert_eq!(size(&shot), 4);
    assert!(shot.changing.is_empty());
    write("log", 5);
    assert_eq!(size(&capture(true)), 4);
    let key = (reader.root.clone(), "log".to_owned());
    let mut copies = COPIES.lock().unwrap();
    copies.get_mut(&key).unwrap().1 -= Duration::from_secs(11);
    drop(copies);
    assert_eq!(size(&capture(true)), 5);
}
