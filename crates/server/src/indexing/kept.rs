//! What an index keeps of its caller's environment, for a build that has no caller.
//! What is gone since then must not keep such a build from what there is now.
use super::*;

/// Only paths, versions and flags: the others can hold a password.
const KEPT: &[&str] = &[
    "PATH",
    "RUSTUP_HOME",
    "CARGO_HOME",
    "GOARCH",
    "GOOS",
    "GOFLAGS",
    "GOTOOLCHAIN",
    "GOWORK",
    "GOENV",
    "CGO_ENABLED",
    "GOPATH",
    "GOMODCACHE",
    "GOROOT",
    "GOCACHE",
    "VIRTUAL_ENV",
    "RUSTUP_TOOLCHAIN",
    "JAVA_HOME",
    "MAVEN_USER_HOME",
    "GRADLE_USER_HOME",
    "ANDROID_HOME",
    "ANDROID_SDK_ROOT",
    "XDG_CACHE_HOME",
    "DOTNET_ROOT",
    "DOTNET_CLI_HOME",
    "NUGET_PACKAGES",
    "NUGET_HTTP_CACHE_PATH",
];

pub(super) const SHELL: &str =
    "If you have it in a shell, run rvw index build in the shell that you build this project in.";

pub(super) fn is(name: &str) -> bool {
    KEPT.contains(&name)
}

type Env = [(String, String)];
pub(super) fn of(env: &Env) -> Vec<(String, String)> {
    env.iter().filter(|(k, _)| is(k)).cloned().collect()
}

pub(super) struct Given {
    pub environment: Vec<(String, String)>,
    /// For the next index. What is gone stays in it: it can come back, and the next
    /// build has to say again that it is missing.
    pub kept: Vec<(String, String)>,
    /// Names and values that are not in the environment.
    pub gone: Vec<(String, String)>,
}

impl Given {
    /// The project has another one now.
    pub fn replaced(&mut self, name: &str) {
        let gone = self.gone.iter().any(|(k, _)| k == name);
        self.gone.retain(|(k, _)| k != name);
        self.kept.retain(|(k, _)| k != name || !gone);
    }
    /// What an index of this language can lack now. Tools use other caches by
    /// themselves, and a missing program ends the build.
    pub fn without(&self, language: &str) -> Vec<String> {
        let names: &[&str] = match language {
            "rust" => &["RUSTUP_HOME", "RUSTUP_TOOLCHAIN", "CARGO_HOME"],
            "python" => &["VIRTUAL_ENV"],
            "go" => &["GOROOT", "GOWORK", "GOENV"],
            "java" => &[
                "JAVA_HOME",
                "MAVEN_USER_HOME",
                "GRADLE_USER_HOME",
                "ANDROID_HOME",
                "ANDROID_SDK_ROOT",
            ],
            "csharp" => &["DOTNET_ROOT", "NUGET_PACKAGES"],
            _ => &[],
        };
        let gone = self.gone.iter().filter(|(k, _)| names.contains(&&**k));
        gone.map(|(name, value)| {
            format!("Built without {name}, which was {value} before. That is gone. Run rvw index build in the shell that you build this project in, for an index with what you use now.")
        })
        .collect()
    }
}

/// Whether what this names is still there. What cannot be read may be.
fn there(name: &str, value: &str, root: &Path, env: &Env) -> bool {
    let exists = |path: PathBuf| path.try_exists().unwrap_or(true);
    match name {
        _ if value.is_empty() => true,
        "GOARCH" | "GOOS" | "GOFLAGS" | "GOTOOLCHAIN" | "CGO_ENABLED" => true,
        "GOWORK" | "GOENV" | "GOCACHE" if matches!(value, "off" | "auto") => true,
        "GOPATH" => std::env::split_paths(value).any(exists),
        // One that is only half deleted has no packages either.
        "VIRTUAL_ENV" => exists(root.join(value).join("lib")),
        "RUSTUP_TOOLCHAIN" if !value.contains('/') => {
            let given = env.iter().find(|(k, _)| k == "RUSTUP_HOME");
            let given = given
                .map(|(_, home)| PathBuf::from(home))
                .filter(|h| h.is_dir());
            let home = given.or_else(|| Some(std::env::home_dir()?.join(".rustup")));
            let installed = home.and_then(|home| std::fs::read_dir(home.join("toolchains")).ok());
            installed.is_none_or(|mut all| {
                all.any(|entry| {
                    let name = entry.map(|e| e.file_name().to_string_lossy().into_owned());
                    // The platform follows the version.
                    name.is_ok_and(|n| n == value || n.starts_with(&format!("{value}-")))
                })
            })
        }
        _ => exists(root.join(value)),
    }
}

/// The directories of the kept PATH that are there, and after them the daemon's.
fn path(kept: &str) -> String {
    let own = std::env::var_os("PATH").unwrap_or_default();
    let mut dirs: Vec<PathBuf> = vec![];
    let kept = std::env::split_paths(kept).filter(|dir| dir.is_dir());
    for dir in kept.chain(std::env::split_paths(&own)) {
        if !dirs.contains(&dir) {
            dirs.push(dir);
        }
    }
    let joined = std::env::join_paths(dirs).unwrap_or(own);
    joined.to_string_lossy().into_owned()
}

/// What a build without a caller has: what the last index was built with, if there
/// is one that kept it, and from `run`, the last caller in this run of the daemon,
/// what no index keeps or what took the place of something that is gone.
pub(super) fn given(last: Option<&Env>, run: &Env, root: &Path) -> Given {
    let mut all = last.map_or_else(|| run.to_vec(), <[_]>::to_vec);
    if last.is_some() {
        all.extend(run.iter().filter(|(k, _)| !is(k)).cloned());
    }
    let mut kept = of(&all);
    let mut gone = vec![];
    let known = all.clone();
    all.retain_mut(|(name, value)| {
        if name == "PATH" {
            *value = path(value);
            return true;
        }
        if !is(name) || there(name, value, root, &known) {
            return true;
        }
        let now = run
            .iter()
            .find(|(k, v)| k == name && there(k, v, root, run));
        let Some((_, now)) = now else {
            gone.push((name.clone(), value.clone()));
            return false;
        };
        for (_, old) in kept.iter_mut().filter(|(k, _)| k == name) {
            old.clone_from(now);
        }
        value.clone_from(now);
        true
    });
    Given {
        environment: all,
        kept,
        gone,
    }
}
