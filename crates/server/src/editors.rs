//! Editors that `editor.command` can name. They are looked up, never started.
use rustix::fs::{Access, access};
use serde::Serialize;
use std::{
    collections::HashSet,
    env,
    ffi::OsStr,
    fs::File,
    io::Read,
    os::unix::ffi::OsStrExt,
    path::{Path, PathBuf},
};

struct Editor {
    name: &'static str,
    programs: &'static [&'static str],
    // The same program inside a macOS application folder.
    bundled: &'static [&'static str],
    args: &'static [&'static str],
}

const fn editor(
    name: &'static str,
    programs: &'static [&'static str],
    bundled: &'static [&'static str],
    args: &'static [&'static str],
) -> Editor {
    Editor {
        name,
        programs,
        bundled,
        args,
    }
}

const GOTO: &[&str] = &["--goto", "{path}:{line}"];
const SUFFIX: &[&str] = &["{path}:{line}"];
const LINE: &[&str] = &["--line", "{line}", "{path}"];

const EDITORS: &[Editor] = &[
    editor(
        "VS Code",
        &["code"],
        &["Visual Studio Code.app/Contents/Resources/app/bin/code"],
        GOTO,
    ),
    editor(
        "VSCodium",
        &["codium"],
        &["VSCodium.app/Contents/Resources/app/bin/codium"],
        GOTO,
    ),
    editor(
        "Cursor",
        &["cursor"],
        &["Cursor.app/Contents/Resources/app/bin/cursor"],
        GOTO,
    ),
    editor(
        "Windsurf",
        &["windsurf"],
        &["Windsurf.app/Contents/Resources/app/bin/windsurf"],
        GOTO,
    ),
    // Some distributions rename it, because ZFS has a program called zed.
    editor(
        "Zed",
        &["zeditor", "zed"],
        &["Zed.app/Contents/MacOS/cli"],
        SUFFIX,
    ),
    editor(
        "Sublime Text",
        &["subl"],
        &["Sublime Text.app/Contents/SharedSupport/bin/subl"],
        SUFFIX,
    ),
    editor("Kate", &["kate"], &[], LINE),
    editor(
        "IntelliJ IDEA",
        &["idea", "intellij-idea-ultimate", "intellij-idea-community"],
        &[
            "IntelliJ IDEA.app/Contents/MacOS/idea",
            "IntelliJ IDEA CE.app/Contents/MacOS/idea",
        ],
        LINE,
    ),
    editor(
        "PyCharm",
        &["pycharm", "pycharm-professional", "pycharm-community"],
        &[
            "PyCharm.app/Contents/MacOS/pycharm",
            "PyCharm CE.app/Contents/MacOS/pycharm",
        ],
        LINE,
    ),
    editor(
        "WebStorm",
        &["webstorm"],
        &["WebStorm.app/Contents/MacOS/webstorm"],
        LINE,
    ),
    editor(
        "GoLand",
        &["goland"],
        &["GoLand.app/Contents/MacOS/goland"],
        LINE,
    ),
    editor(
        "RustRover",
        &["rustrover"],
        &["RustRover.app/Contents/MacOS/rustrover"],
        LINE,
    ),
    editor(
        "CLion",
        &["clion"],
        &["CLion.app/Contents/MacOS/clion"],
        LINE,
    ),
    editor(
        "PhpStorm",
        &["phpstorm"],
        &["PhpStorm.app/Contents/MacOS/phpstorm"],
        LINE,
    ),
    editor(
        "RubyMine",
        &["rubymine"],
        &["RubyMine.app/Contents/MacOS/rubymine"],
        LINE,
    ),
];

#[derive(Serialize, Debug, PartialEq)]
pub(crate) struct Suggestion {
    label: &'static str,
    value: Vec<String>,
}

pub(crate) fn suggestions() -> Vec<Suggestion> {
    let mut apps = vec![];
    if cfg!(target_os = "macos") {
        apps.push(PathBuf::from("/Applications"));
        apps.extend(env::var_os("HOME").map(|home| Path::new(&home).join("Applications")));
    }
    let mut list = vec![Suggestion {
        label: "System default",
        value: vec![],
    }];
    list.extend(installed(&env::var_os("PATH").unwrap_or_default(), &apps));
    list
}

/// The folders in PATH, in order, each once.
fn folders(path: &OsStr) -> Vec<PathBuf> {
    let mut seen = HashSet::new();
    env::split_paths(path)
        .filter(|dir| seen.insert(dir.clone()))
        .collect()
}

/// The program in a script's `#!` line. With `env`, that is `env` itself: what
/// it goes on to look for depends on its options and the PATH at the launch.
fn interpreter(file: &Path) -> Option<PathBuf> {
    // Linux reads this much of the line.
    let mut start = Vec::with_capacity(256);
    let file = File::open(file).ok()?;
    file.take(256).read_to_end(&mut start).ok()?;
    let line = start.strip_prefix(b"#!")?;
    let blank = line.iter().take_while(|b| b" \t".contains(b)).count();
    let line = &line[blank..];
    let end = line.iter().position(|b| b" \t\n".contains(b))?;
    let program = Path::new(OsStr::from_bytes(&line[..end]));
    program.is_absolute().then(|| program.into())
}

fn installed(path: &OsStr, apps: &[PathBuf]) -> Vec<Suggestion> {
    let folders = folders(path);
    // An execute bit may be for someone else, so ask about the current user.
    let allowed = |file: &Path| file.is_file() && access(file, Access::EXEC_OK).is_ok();
    // A script does not start without the program its first line names.
    let runs = |file: &Path| allowed(file) && interpreter(file).is_none_or(|p| allowed(&p));
    let find = |editor: &Editor| {
        let named = editor
            .programs
            .iter()
            .find(|name| folders.iter().any(|dir| runs(&dir.join(name))));
        if let Some(name) = named {
            return Some(name.to_string());
        }
        apps.iter()
            .flat_map(|dir| editor.bundled.iter().map(|file| dir.join(file)))
            .find(|file| runs(file))?
            .into_os_string()
            .into_string()
            .ok()
    };
    EDITORS
        .iter()
        .filter_map(|editor| {
            let args = editor.args.iter().map(|arg| arg.to_string());
            Some(Suggestion {
                label: editor.name,
                value: std::iter::once(find(editor)?).chain(args).collect(),
            })
        })
        .collect()
}

/// What to call a program: a known editor's name, or its file name.
pub(crate) fn name(program: &str) -> String {
    let path = Path::new(program);
    let file = path.file_name().and_then(OsStr::to_str).unwrap_or(program);
    EDITORS
        .iter()
        .find(|e| e.programs.contains(&file) || e.bundled.iter().any(|b| path.ends_with(b)))
        .map_or(file, |e| e.name)
        .into()
}

#[test]
fn finds_programs_without_starting_them() {
    use std::{
        fs,
        os::unix::fs::{MetadataExt, PermissionsExt},
    };
    let dir = tempfile::tempdir().unwrap();
    let put = |path: &str, mode, text: &str| {
        let file = dir.path().join(path);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(&file, text).unwrap();
        fs::set_permissions(&file, fs::Permissions::from_mode(mode)).unwrap();
        file.into_os_string().into_string().unwrap()
    };
    put("bin/code", 0o755, "#! /bin/sh -e\n");
    // Its interpreter is gone, so the search goes on to the other name.
    put("bin/idea", 0o755, "#!/nowhere/sh\n");
    put("bin/intellij-idea-community", 0o755, "");
    put("bin/kate", 0o755, "#! \t/nowhere/sh -e\n");
    // A relative one depends on the folder it is started in.
    put("bin/clion", 0o755, "#!nowhere/sh\n");
    put("bin/subl", 0o644, "");
    fs::create_dir(dir.path().join("bin/codium")).unwrap();
    // Only others may execute this one, so the search goes on to the bundled
    // Zed. Root may execute a file with any execute bit.
    let root = dir.path().metadata().unwrap().uid() == 0;
    put("bin/zeditor", if root { 0o644 } else { 0o001 }, "");
    let bundle = "Zed.app/Contents/MacOS/cli";
    let zed = put(&format!("apps/{bundle}"), 0o755, "");
    let [none, bin] = ["none", "bin"].map(|name| dir.path().join(name));
    let path = env::join_paths([&none, &bin, &none, &bin]).unwrap();
    assert_eq!(folders(&path), [none, bin]);
    let found = installed(&path, &[dir.path().join("apps")]);
    let row = |label, value: &[&str]| Suggestion {
        label,
        value: value.iter().map(|v| v.to_string()).collect(),
    };
    assert_eq!(
        found,
        [
            row("VS Code", &["code", "--goto", "{path}:{line}"]),
            row("Zed", &[&zed, "{path}:{line}"]),
            row(
                "IntelliJ IDEA",
                &["intellij-idea-community", "--line", "{line}", "{path}"]
            ),
            row("CLion", &["clion", "--line", "{line}", "{path}"]),
        ]
    );
    assert_eq!(name(&zed), "Zed");
    assert_eq!(name("/usr/bin/code"), "VS Code");
    assert_eq!(name("/opt/mine/edit"), "edit");
}
