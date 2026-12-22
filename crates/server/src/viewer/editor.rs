use super::*;
use std::path::{Component, Path, PathBuf};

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
) -> Result<Vec<u8>> {
    let file = working_file(Path::new(scope), Path::new(path));
    let Some(args) = command else {
        return json(file.is_some());
    };
    let file = file
        .and_then(|p| p.into_os_string().into_string().ok())
        .ok_or_else(|| invalid("No regular file at this path in the working tree"))?;
    let line = line.unwrap_or(std::num::NonZeroU32::MIN).to_string();
    let mut command =
        crate::desktop_command(args.first().map_or(crate::SYSTEM_OPENER, String::as_str));
    crate::desktop_environment(&mut command);
    let mut supplied = false;
    for arg in args.iter().skip(1) {
        supplied |= arg.contains("{path}");
        command.arg(arg.replace("{line}", &line).replace("{path}", &file));
    }
    if !supplied {
        command.arg(file);
    }
    let mut child = tokio::process::Command::from(command)
        .spawn()
        .map_err(|e| invalid(format!("Could not start the editor: {e}")))?;
    tokio::spawn(async move {
        let _ = child.wait().await;
    });
    json(true)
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
