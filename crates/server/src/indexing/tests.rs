use super::build::{Build, Builds, Plan};
use super::*;
use sha2::{Digest, Sha256};
use std::{
    io::{Read, Write},
    net::TcpListener,
    os::unix::fs::PermissionsExt,
    sync::Arc,
    time::Duration,
};

fn install(
    recipe: &Recipe,
    release: &Value,
    data: &Path,
    env: &[(String, String)],
) -> anyhow::Result<PathBuf> {
    super::install(&Default::default(), recipe, release, data, env)
}

fn recipe(format: Format, needs: &'static [Need]) -> &'static Recipe {
    Box::leak(Box::new(Recipe {
        language: "test",
        indexer: "test-indexer",
        markers: &["marker"],
        program: "indexer",
        format,
        platforms: &[(std::env::consts::OS, std::env::consts::ARCH, "here")],
        args: |_, output| vec![output.into()],
        progress: &["step "],
        needs,
        causes: &[Cause {
            text: "no default is configured",
            missing: "a default toolchain",
            supply: "Choose one.",
        }],
        warnings: &[],
        version: "1",
        url: "",
        sha256: &[],
    }))
}

/// Serve one body per request: the bytes, and the length to announce.
fn serve(body: Vec<u8>, announce: usize) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut request = [0; 4096];
            let _ = stream.read(&mut request);
            let head = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {announce}\r\nConnection: close\r\n\r\n"
            );
            let _ = stream.write_all(head.as_bytes());
            let _ = stream.write_all(&body);
        }
    });
    format!("http://{address}/{{version}}/{{platform}}.gz")
}

fn gzip(data: &[u8]) -> Vec<u8> {
    let mut encoder = flate2::write::GzEncoder::new(vec![], flate2::Compression::fast());
    encoder.write_all(data).unwrap();
    encoder.finish().unwrap()
}

fn release(url: &str, body: &[u8]) -> Value {
    json!({"version":"1","url":url,"sha256":{"here":format!("{:x}", Sha256::digest(body))}})
}

fn leftovers(home: &Path) -> Vec<String> {
    std::fs::read_dir(home)
        .map(|d| {
            d.map(|e| e.unwrap().file_name().into_string().unwrap())
                .collect()
        })
        .unwrap_or_default()
}

#[test]
fn install_keeps_only_a_verified_complete_download() {
    let data = tempfile::tempdir().unwrap();
    let recipe = recipe(Format::Gzip, &[]);
    let body = gzip(b"#!/bin/sh\necho indexed\n");
    let good = release(&serve(body.clone(), body.len()), &body);
    let program = install(recipe, &good, data.path(), &[]).unwrap();
    assert_eq!(
        std::fs::read(&program).unwrap(),
        b"#!/bin/sh\necho indexed\n"
    );
    assert_eq!(
        std::fs::metadata(&program).unwrap().permissions().mode() & 0o777,
        0o755
    );
    std::fs::write(&program, b"changed").unwrap();
    assert!(
        install(recipe, &good, data.path(), &[])
            .unwrap_err()
            .to_string()
            .contains("executable has changed")
    );
    assert!(remove(recipe, data.path()).unwrap());

    // A changed release and a short one each leave nothing behind.
    let mut wrong = good.clone();
    wrong["sha256"]["here"] = json!("0".repeat(64));
    let short = release(&serve(body[..body.len() / 2].to_vec(), body.len()), &body);
    for (release, says) in [(wrong, "pinned checksum"), (short, "Nothing was installed")] {
        let error = format!(
            "{:#}",
            install(recipe, &release, data.path(), &[]).unwrap_err()
        );
        assert!(error.contains(says), "{error}");
        assert!(installed(recipe, data.path(), &release).is_none());
        assert!(leftovers(&recipe.home(data.path())).is_empty());
    }
}

#[test]
fn install_refuses_an_archive_that_reaches_outside_its_directory() {
    let data = tempfile::tempdir().unwrap();
    let recipe = recipe(Format::TarGz, &[]);
    let entry = |name: &[u8], kind: tar::EntryType, body: &[u8]| {
        let mut header = tar::Header::new_old();
        header.as_old_mut().name[..name.len()].copy_from_slice(name);
        header.set_entry_type(kind);
        header.set_size(body.len() as u64);
        header.set_mode(0o755);
        if kind == tar::EntryType::Symlink {
            header.set_link_name("/").unwrap();
        }
        header.set_cksum();
        let mut bytes = header.as_bytes().to_vec();
        bytes.extend(body);
        bytes.resize(bytes.len().next_multiple_of(512), 0);
        bytes
    };
    let archive = |entries: Vec<Vec<u8>>| gzip(&[entries.concat(), vec![0; 1024]].concat());
    let good = archive(vec![entry(b"indexer", tar::EntryType::Regular, b"ok")]);
    let program = install(
        recipe,
        &release(&serve(good.clone(), good.len()), &good),
        data.path(),
        &[],
    );
    assert_eq!(std::fs::read(program.unwrap()).unwrap(), b"ok");
    remove(recipe, data.path()).unwrap();
    for bad in [
        entry(b"../escaped", tar::EntryType::Regular, b"out"),
        entry(b"link", tar::EntryType::Symlink, b""),
    ] {
        let body = archive(vec![bad, entry(b"indexer", tar::EntryType::Regular, b"ok")]);
        let error = install(
            recipe,
            &release(&serve(body.clone(), body.len()), &body),
            data.path(),
            &[],
        );
        assert!(format!("{:#}", error.unwrap_err()).contains("outside plain files"));
        assert!(!recipe.home(data.path()).join("escaped").exists());
        assert!(leftovers(&recipe.home(data.path())).is_empty());
    }
}

struct Run {
    data: tempfile::TempDir,
    builds: Arc<Builds>,
    recipe: &'static Recipe,
}

impl Run {
    /// Put a script in place as the installed indexer.
    fn new(script: &str, needs: &'static [Need]) -> Self {
        let data = tempfile::tempdir().unwrap();
        let recipe = recipe(Format::Gzip, needs);
        let dir = install::target(recipe, data.path(), &json!({"version":"1"}));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("indexer"), format!("#!/bin/sh\n{script}\n")).unwrap();
        std::fs::write(
            dir.join("indexer.hash"),
            blake3::hash(&std::fs::read(dir.join("indexer")).unwrap()).to_string(),
        )
        .unwrap();
        std::fs::set_permissions(dir.join("indexer"), std::fs::Permissions::from_mode(0o755))
            .unwrap();
        Self {
            data,
            builds: Default::default(),
            recipe,
        }
    }

    fn pid(&self) -> Option<i32> {
        let text = std::fs::read_to_string(self.data.path().join("pid")).ok()?;
        text.trim().parse().ok()
    }

    async fn run(&self, memory: u64, time: Duration, cancel_after: Option<Duration>) -> Build {
        let start = Build::new("repo".into(), self.recipe, "1".into());
        let (build, cancel) = self.builds.start(start).ok().unwrap();
        let plan = Plan {
            reader: rvw_git::Reader::new(
                self.data.path(),
                Arc::new(rvw_git::DirectoryStore::new(self.data.path()).unwrap()),
            )
            .unwrap(),
            recipe: self.recipe,
            release: json!({"version":"1"}),
            data: self.data.path().to_owned(),
            root: self.data.path().to_owned(),
            environment: vec![("PATH".into(), "/usr/bin:/bin".into())],
            memory,
            time,
        };
        let task = tokio::spawn(self.builds.clone().run(
            build.id,
            cancel.unwrap(),
            plan,
            |file, _| async move {
                let size = std::fs::metadata(&file).map_err(|e| e.to_string())?.len();
                Ok(json!({"bytes":size}))
            },
        ));
        if let Some(after) = cancel_after {
            tokio::time::sleep(after).await;
            assert!(self.builds.cancel("repo").unwrap().is_some());
        }
        task.await.unwrap();
        self.builds.list(Some("repo")).unwrap().pop().unwrap()
    }
}

const MINUTE: Duration = Duration::from_secs(60);
const GIB: u64 = 1 << 30;

#[tokio::test]
async fn a_finished_build_hands_its_output_to_attach() {
    let run = Run::new(
        "echo 'step one'\necho 'WARN `cargo metadata` failed and returning succeeded result with `--no-deps` error=error: failed to get `missing-path-dep` as a dependency of package `fixture`' >&2\nprintf index > \"$1\"",
        &[],
    );
    let build = run.run(GIB, MINUTE, None).await;
    assert_eq!(build.state, "attached", "{:?}", build.error);
    assert_eq!(build.attached, Some(json!({"bytes":5})));
    assert!(
        build
            .warnings
            .iter()
            .any(|w| w.contains("missing-path-dep") && w.contains("will not resolve"))
    );
    assert!(
        leftovers(&run.data.path().join("indexers"))
            .iter()
            .all(|f| f == "test")
    );
}

#[tokio::test]
async fn cancel_timeout_and_memory_each_end_the_whole_process_group() {
    let wait = "sleep 30 & echo $! > \"$(dirname \"$1\")/../pid\"; wait";
    let grow = "s=x; i=0; while [ $i -lt 26 ]; do s=$s$s; i=$((i+1)); done; sleep 30";
    for (script, memory, time, cancel, says) in [
        (
            wait,
            GIB,
            MINUTE,
            Some(Duration::from_millis(500)),
            "cancelled",
        ),
        (wait, GIB, Duration::from_secs(1), None, "ran longer than"),
        (grow, 32 << 20, MINUTE, None, "used more than 32 MB"),
    ] {
        let run = Run::new(script, &[]);
        let build = run.run(memory, time, cancel).await;
        let outcome = format!("{} {}", build.state, build.error.unwrap_or_default());
        assert!(outcome.contains(says), "{outcome}");
        if let Some(pid) = run.pid() {
            // A killed child is gone once something reaps it.
            let start = std::time::Instant::now();
            // SAFETY: signal 0 only checks that the process exists.
            while unsafe { libc::kill(pid, 0) } == 0 {
                assert!(
                    start.elapsed() < Duration::from_secs(5),
                    "the indexer's child outlived it"
                );
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        }
    }
}

#[tokio::test]
async fn a_failed_build_names_what_is_missing() {
    static NEEDS: &[Need] = &[Need {
        program: "no-such-toolchain",
        homes: &[],
        missing: "the toolchain",
        supply: "Install it.",
    }];
    let build = Run::new("exit 0", NEEDS).run(GIB, MINUTE, None).await;
    assert_eq!(
        (
            build.state,
            build.missing.as_deref(),
            build.supply.as_deref()
        ),
        ("failed", Some("the toolchain"), Some("Install it."))
    );
    let run = Run::new("echo 'error: no default is configured' >&2\nexit 1", &[]);
    let build = run.run(GIB, MINUTE, None).await;
    assert_eq!(build.missing.as_deref(), Some("a default toolchain"));
    let error = build.error.unwrap();
    assert!(
        error.contains("The indexer said: error: no default is configured"),
        "{error}"
    );
    let build = Run::new("echo unexpected; exit 3", &[])
        .run(GIB, MINUTE, None)
        .await;
    let error = build.error.unwrap();
    assert!(
        error.contains("exit status: 3") && error.contains("unexpected"),
        "{error}"
    );
}

#[test]
fn one_build_runs_at_a_time_and_a_repeat_request_joins_it() {
    let builds = Builds::default();
    let recipe = recipe(Format::Gzip, &[]);
    let first = builds
        .start(Build::new("a".into(), recipe, "1".into()))
        .ok()
        .unwrap();
    let again = builds
        .start(Build::new("a".into(), recipe, "1".into()))
        .ok()
        .unwrap();
    assert_eq!((again.0.id, again.1.is_none()), (first.0.id, true));
    let other = builds.start(Build::new("b".into(), recipe, "1".into()));
    assert!(other.err().unwrap().to_string().contains("running for a."));
}

#[test]
fn a_release_setting_needs_a_version_a_url_and_checksums() {
    let pinned = RECIPES[0].release();
    assert!(valid_release(&pinned));
    for (key, value) in [
        ("version", json!("../up")),
        ("url", json!("file:///tmp/x")),
        ("sha256", json!({"here":"short"})),
        ("extra", json!(1)),
    ] {
        let mut changed = pinned.clone();
        changed[key] = value;
        assert!(!valid_release(&changed), "{key}");
    }
}

#[test]
fn a_cached_attachment_cannot_replace_a_running_build() {
    let builds = Builds::default();
    let request = || Build::new("repo".into(), &RECIPES[0], "1".into());
    let (running, _) = builds.start(request()).unwrap();
    let mut cached = request();
    cached.state = "attached";
    builds.record(&cached).unwrap();
    let (joined, cancel) = builds.start(request()).unwrap();
    assert_eq!(running.id, joined.id);
    assert!(cancel.is_none());
    let listed = builds.list(None).unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].id, running.id);
    assert_eq!(builds.cancel("repo").unwrap().unwrap().id, running.id);
}

#[test]
fn a_changed_url_or_checksum_never_reuses_an_installed_release() {
    let data = tempfile::tempdir().unwrap();
    let recipe = recipe(Format::Gzip, &[]);
    let body = gzip(b"original");
    let mut pin = release(&serve(body.clone(), body.len()), &body);
    let program = install(recipe, &pin, data.path(), &[]).unwrap();
    pin["url"] = json!(serve(body.clone(), body.len()));
    assert!(
        !describe(recipe, &pin, data.path())["installed"]
            .as_bool()
            .unwrap()
    );
    assert_ne!(program, install(recipe, &pin, data.path(), &[]).unwrap());
    pin["sha256"]["here"] = json!("0".repeat(64));
    assert!(installed(recipe, data.path(), &pin).is_none());
    assert!(
        install(recipe, &pin, data.path(), &[])
            .unwrap_err()
            .to_string()
            .contains("pinned checksum")
    );
}

#[test]
fn the_installer_uses_the_callers_trust_and_proxy_settings() {
    let data = tempfile::tempdir().unwrap();
    let recipe = recipe(Format::Gzip, &[]);
    let body = gzip(b"test");
    let pin = release(&serve(body.clone(), body.len()), &body);
    let mut env = vec![(
        "SSL_CERT_FILE".into(),
        data.path().join("absent").display().to_string(),
    )];
    assert!(
        install(recipe, &pin, data.path(), &env)
            .unwrap_err()
            .to_string()
            .contains("SSL_CERT_FILE")
    );
    env[0] = ("https_proxy".into(), "http://127.0.0.1:0".into());
    assert!(install(recipe, &pin, data.path(), &env).is_err());
    env.push(("NO_PROXY".into(), "127.0.0.1".into()));
    install(recipe, &pin, data.path(), &env).unwrap();
}

#[tokio::test(start_paused = true)]
async fn slow_or_missing_memory_samples_leave_a_visible_time_only_limit() {
    let builds = Builds::default();
    let (b, _) = builds
        .start(Build::new("repo".into(), &RECIPES[0], "1".into()))
        .unwrap();
    let start = tokio::time::Instant::now();
    assert!(builds.measure(b.id, std::future::pending()).await.is_none());
    assert!(start.elapsed() < Duration::from_secs(1));
    assert!(builds.list(None).unwrap()[0].warnings[0].contains("memory limit is not enforced"));
    assert!(!builds.list(None).unwrap()[0].finished());
    assert!(builds.cancel("repo").unwrap().is_some());
}

#[cfg(target_os = "linux")]
#[tokio::test]
async fn linux_reads_the_group_without_ps() {
    // SAFETY: getpgrp takes no arguments and changes nothing.
    let group = unsafe { libc::getpgrp() };
    assert!(build::resident(Some(group)).await.unwrap() > 0);
    assert!(build::resident(Some(-2)).await.is_none());
}
