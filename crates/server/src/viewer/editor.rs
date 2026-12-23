use super::*;
use std::{
    path::{Component, Path, PathBuf},
    time::Duration,
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Request {
    pub path: String,
    pub line: Option<std::num::NonZeroU32>,
}

// The saved scope is canonical. Reject replaced roots and links at any depth.
fn working_file(scope: &Path, path: &Path) -> Option<PathBuf> {
    if path
        .components()
        .any(|part| !matches!(part, Component::Normal(_)))
        || (!scope.join(".git").exists()
            && scope.join("HEAD").exists()
            && scope.join("objects").exists())
    {
        return None;
    }
    let file = scope.join(path);
    (file.canonicalize().ok()? == file && file.is_file()).then_some(file)
}

pub(super) fn handle(
    scope: &str,
    path: &str,
    line: Option<std::num::NonZeroU32>,
    command: Option<Vec<String>>,
) -> Result<Response> {
    let file = working_file(Path::new(scope), Path::new(path));
    let Some(args) = command else {
        return json(file.is_some()).map(reply);
    };
    let file = file
        .and_then(|p| p.into_os_string().into_string().ok())
        .ok_or_else(|| invalid("No regular file at this path in the working tree"))?;
    let line = line.unwrap_or(std::num::NonZeroU32::MIN).to_string();
    Ok(records(launch(args, &file, &line, WATCH)))
}

// A later exit says nothing about opening the file.
const WATCH: Duration = Duration::from_secs(5);

/// The first record answers at once with the name of what was started. A
/// second one follows if it fails within `watch`.
fn launch(
    args: Vec<String>,
    file: &str,
    line: &str,
    watch: Duration,
) -> impl futures_util::Stream<Item = std::io::Result<Vec<u8>>> + Send + 'static {
    let record = |value: Value| Ok(format!("{value}\n").into_bytes());
    let program = args.first().map_or(crate::SYSTEM_OPENER, String::as_str);
    let mut command = crate::desktop_command(program);
    crate::desktop_environment(&mut command);
    let mut supplied = false;
    for arg in args.iter().skip(1) {
        supplied |= arg.contains("{path}");
        command.arg(arg.replace("{line}", line).replace("{path}", file));
    }
    if !supplied {
        command.arg(file);
    }
    let base = file.rsplit('/').next().unwrap_or(file).to_owned();
    let (name, hint) = if args.is_empty() {
        (
            program.to_owned(),
            " There may be no app for this type of file.",
        )
    } else {
        (crate::editors::name(program), "")
    };
    let mut child = match tokio::process::Command::from(command).spawn() {
        Ok(child) => child,
        Err(e) => {
            let error = format!("Could not start {program} to open {base}: {e}");
            return stream::iter([record(serde_json::json!({"error":error}))]).left_stream();
        }
    };
    let (done, exit) = tokio::sync::oneshot::channel();
    // The editor outlives the request, and is reaped whenever it closes.
    tokio::spawn(async move {
        let _ = done.send(child.wait().await);
    });
    let shown = if args.is_empty() {
        "the default app"
    } else {
        &name
    };
    let first = record(serde_json::json!({"name":shown}));
    let failure = async move {
        match tokio::time::timeout(watch, exit).await {
            Ok(Ok(Ok(status))) if !status.success() => {
                let error = format!("{name} did not open {base} ({status}).{hint}");
                record(serde_json::json!({"error":error}))
            }
            _ => Ok(vec![]),
        }
    };
    stream::iter([first])
        .chain(stream::once(failure))
        .right_stream()
}

#[tokio::test]
async fn reports_a_start_and_an_early_failure() {
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("out");
    let file = "/repo/-o $(x) '{line}\n.rs";
    let run = |args: &[&str], watch| {
        let args = args.iter().map(|a| a.to_string()).collect();
        let records = launch(args, file, "7", Duration::from_millis(watch));
        async {
            let lines = records.map(|r| String::from_utf8(r.unwrap()).unwrap());
            lines.collect::<String>().await
        }
    };
    let error = run(&["sh", "-c", "exit 3"], 60000).await;
    let failure = r#"{"error":"sh did not open -o $(x) '{line}\n.rs (exit status: 3)."}"#;
    assert_eq!(error, format!("{{\"name\":\"sh\"}}\n{failure}\n"));
    let script = format!("printf '%s|' \"$@\" > '{}'", out.display());
    let args = ["sh", "-c", &script, "sh", "--line", "{line}", "{path}"];
    assert_eq!(run(&args, 60000).await, "{\"name\":\"sh\"}\n");
    assert_eq!(
        std::fs::read_to_string(out).unwrap(),
        format!("--line|7|{file}|")
    );
    // Still running when the wait ends, whatever it returns later.
    let running = run(&["sh", "-c", "sleep 1; exit 1"], 20).await;
    assert_eq!(running, "{\"name\":\"sh\"}\n");
    let missing = run(&["/nowhere/edit"], 0).await;
    assert!(missing.starts_with("{\"error\":\"Could not start /nowhere/edit to open -o "));
}

#[test]
fn only_regular_files_below_the_saved_root() {
    use std::{fs, os::unix::fs::symlink};
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let repo = root.join("repo");
    fs::create_dir(&repo).unwrap();
    fs::write(repo.join("file"), "").unwrap();
    fs::write(root.join("outside"), "").unwrap();
    symlink(&root, repo.join("link")).unwrap();
    symlink(root.join("outside"), repo.join("file-link")).unwrap();
    assert_eq!(
        working_file(&repo, Path::new("file")),
        Some(repo.join("file"))
    );
    for path in ["../outside", "link/outside", "file-link", "missing", "."] {
        assert!(working_file(&repo, Path::new(path)).is_none());
    }
    assert!(working_file(&repo, &repo.join("file")).is_none());
}
