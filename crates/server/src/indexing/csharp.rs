//! scip-dotnet loads a solution with the project's own .NET SDK. MSBuild writes
//! beside the sources, so it gets a private copy of them.
use super::*;
use std::{ffi::OsString, fs};

const PACKAGES: Cause = Cause {
    text: "error nu",
    missing: "NuGet packages that could not be restored",
    supply: "Check network access, and the sources and credentials in your NuGet configuration. dotnet restore in the project shows the same. Then build again.",
};
const SDK: Cause = Cause {
    text: "msb4236",
    missing: "an MSBuild SDK that a project names",
    supply: "If it is a workload, dotnet workload restore in the project installs it. Then build again.",
};

pub(super) const CSHARP: Recipe = Recipe {
    language: "csharp",
    indexer: "scip-dotnet",
    markers: &["*.sln", "*.slnx", "*.csproj"],
    program: "tools/net10.0/any/scip-dotnet.dll",
    format: Format::Zip,
    copy: true,
    // One package for every platform. The runtime comes from the machine.
    platforms: &[
        ("linux", "x86_64", "any"),
        ("linux", "aarch64", "any"),
        ("macos", "x86_64", "any"),
        ("macos", "aarch64", "any"),
    ],
    args: |_, _| vec![],
    progress: &["  Restored ", "  Determining projects to restore"],
    needs: &[],
    causes: &[
        Cause {
            text: "no space left on device",
            missing: "disk space for a copy of the repository and its build",
            supply: "Free some, then build again.",
        },
        Cause {
            text: "netsdk1045",
            missing: "a newer .NET SDK, for the framework that a project targets",
            supply: "Install it (https://dotnet.microsoft.com/download), then build again.",
        },
        Cause {
            text: "netsdk1147",
            missing: "a .NET workload that a project needs",
            supply: "Run dotnet workload restore in the project, then build again.",
        },
        SDK,
        Cause {
            text: "could not resolve sdk",
            ..SDK
        },
        PACKAGES,
    ],
    warnings: &[],
    version: "0.2.16",
    url: "https://api.nuget.org/v3-flatcontainer/scip-dotnet/{version}/scip-dotnet.{version}.nupkg",
    sha256: &[(
        "any",
        "70255008a2f3054701bafb551b51c3af0c1e0ac7624e63ec2e852b3f72e5df58",
    )],
};

/// The versions that scip-dotnet has a build for, the best first.
const RUNTIMES: [u32; 3] = [10, 9, 8];
pub(super) const DOTNET: (&str, &str) = (
    "a .NET SDK with a runtime of .NET 8 or newer",
    "An index needs one (https://dotnet.microsoft.com/download). It is found through DOTNET_ROOT, PATH and the usual directories.",
);

/// For every dotnet command: nothing is reported to anyone, nothing is set up for
/// the person, no server stays behind, and messages are in the language that this
/// reads. Projects for Windows load elsewhere too. An audit of the packages asks
/// more servers, and what it finds looks like a project that does not load. SourceLink
/// says the same of the repository, because the private copy has no remote address.
pub(super) const SETTINGS: &[(&str, &str)] = &[
    ("DOTNET_CLI_TELEMETRY_OPTOUT", "1"),
    ("DOTNET_NOLOGO", "1"),
    ("DOTNET_GENERATE_ASPNET_CERTIFICATE", "false"),
    ("DOTNET_ADD_GLOBAL_TOOLS_TO_PATH", "false"),
    ("DOTNET_CLI_WORKLOAD_UPDATE_NOTIFY_DISABLE", "true"),
    ("DOTNET_CLI_UI_LANGUAGE", "en"),
    ("DOTNET_CLI_USE_MSBUILD_SERVER", "0"),
    ("MSBUILDDISABLENODEREUSE", "1"),
    ("MSBUILDTERMINALLOGGER", "off"),
    ("UseSharedCompilation", "false"),
    ("UseRazorBuildServer", "false"),
    ("EnableWindowsTargeting", "true"),
    ("NuGetAudit", "false"),
    ("EnableSourceControlManagerQueries", "false"),
    ("EnableSourceLink", "false"),
];

/// A directory with a dotnet that can run scip-dotnet.
pub(super) struct Dotnet {
    pub root: PathBuf,
    /// scip-dotnet's build for it.
    pub tool: &'static str,
    /// Its runtime is newer than any of those builds.
    pub newer: bool,
}

/// Those on this machine by preference: the person's own, then others.
pub(super) fn dotnets(get: impl Fn(&str) -> Option<OsString>) -> Vec<Dotnet> {
    let on_path = build::find("dotnet", &[], &get("PATH").unwrap_or_default())
        .and_then(|d| d.join("dotnet").canonicalize().ok())
        .and_then(|p| Some(p.parent()?.to_owned()));
    let own = get("DOTNET_ROOT").filter(|r| !r.is_empty()).map(Into::into);
    let user = PathBuf::from(get("HOME").unwrap_or_default());
    let usual = [
        user.join(".dotnet"),
        "/usr/share/dotnet".into(),
        "/usr/lib/dotnet".into(),
        "/usr/lib64/dotnet".into(),
        "/usr/local/share/dotnet".into(),
        "/opt/homebrew/opt/dotnet/libexec".into(),
        "/usr/local/opt/dotnet/libexec".into(),
        user.join(".local/share/mise/dotnet-root"),
        "/snap/dotnet-sdk/current".into(),
    ];
    let mut roots: Vec<PathBuf> = vec![];
    for root in own.into_iter().chain(on_path).chain(usual) {
        if !roots.contains(&root) {
            roots.push(root);
        }
    }
    let versions = |dir: PathBuf| -> Vec<u32> {
        let entries = fs::read_dir(dir).into_iter().flatten().flatten();
        let names = entries.map(|e| e.file_name().to_string_lossy().into_owned());
        // A preview does not run what is built for the release.
        let names = names.filter(|n| !n.contains('-'));
        names
            .filter_map(|n| n.split('.').next()?.parse().ok())
            .collect()
    };
    let usable = |root: PathBuf| {
        let runtimes = versions(root.join("shared/Microsoft.NETCore.App"));
        let tool = RUNTIMES.into_iter().find(|v| runtimes.contains(v));
        let newer = runtimes.iter().any(|v| *v > RUNTIMES[0]);
        let has = root.join("dotnet").is_file() && root.join("sdk").is_dir();
        let tool = tool.or(newer.then_some(RUNTIMES[0])).filter(|_| has)?;
        Some(Dotnet {
            newer: !runtimes.contains(&tool),
            tool: match tool {
                8 => "net8.0",
                9 => "net9.0",
                _ => "net10.0",
            },
            root,
        })
    };
    roots.into_iter().filter_map(usable).collect()
}

/// The first one with an SDK that this project accepts, and the version of that.
/// What the others said is the error: a global.json can ask for another SDK.
pub(super) async fn sdk(
    found: Vec<Dotnet>,
    directory: &Path,
    environment: &[(String, String)],
) -> std::result::Result<(Dotnet, String), String> {
    let mut problems = vec![];
    for dotnet in found {
        let mut probe = dotnet.command(environment);
        probe.arg("--version").current_dir(directory);
        let run = tokio::time::timeout(Duration::from_secs(20), probe.output()).await;
        let Ok(Ok(out)) = run else {
            problems.push(format!("{} does not start.", dotnet.root.display()));
            continue;
        };
        let said = String::from_utf8_lossy(&out.stdout).into_owned();
        if out.status.success()
            && let Some(version) = said.lines().map(str::trim).rfind(|l| !l.is_empty())
        {
            return Ok((dotnet, version.to_owned()));
        }
        let said = format!("{said}\n{}", String::from_utf8_lossy(&out.stderr));
        let wanted = said
            .lines()
            .find_map(|l| l.trim().strip_prefix("Requested SDK version:"));
        problems.push(match wanted {
            Some(version) => format!(
                "global.json asks for SDK {}, and {} has none that fits.",
                version.trim(),
                dotnet.root.display()
            ),
            None => format!("{} does not start.", dotnet.root.display()),
        });
    }
    problems.truncate(3);
    Err(problems.join(" "))
}

impl Dotnet {
    pub fn command(&self, environment: &[(String, String)]) -> tokio::process::Command {
        let mut command = tokio::process::Command::new(self.root.join("dotnet"));
        let path = environment.iter().find(|(k, _)| k == "PATH");
        let mut dirs = vec![self.root.clone()];
        dirs.extend(path.iter().flat_map(|(_, v)| std::env::split_paths(v)));
        command
            .envs(environment.iter().map(|(k, v)| (k, v)))
            .envs(SETTINGS.iter().copied())
            .env("DOTNET_ROOT", &self.root)
            .kill_on_drop(true);
        // scip-dotnet starts dotnet by its name.
        if let Ok(path) = std::env::join_paths(dirs) {
            command.env("PATH", path);
        }
        if self.newer {
            command.env("DOTNET_ROLL_FORWARD", "Major");
        }
        command
    }
}

/// What to load in this directory: the solution that names the most projects, or
/// else its projects.
pub(super) fn targets(directory: &Path) -> std::io::Result<Vec<PathBuf>> {
    let mut files = fs::read_dir(directory)?
        .map(|e| Ok(e?.path()))
        .collect::<std::io::Result<Vec<_>>>()?;
    files.sort();
    let of = |ending: &str| {
        let own = files
            .iter()
            .filter(|f| f.extension().is_some_and(|e| e == ending));
        own.filter(|f| f.is_file()).cloned().collect::<Vec<_>>()
    };
    let count = |file: &PathBuf| {
        let text = fs::read(file).unwrap_or_default();
        String::from_utf8_lossy(&text).matches(".csproj").count()
    };
    let mut solutions = [of("sln"), of("slnx")].concat();
    solutions.retain(|file| count(file) > 0);
    // The first of several with as many.
    let solution = solutions.into_iter().rev().max_by_key(count);
    Ok(solution.map_or_else(|| of("csproj"), |s| vec![s]))
}

/// Whether a project of these is for several frameworks. scip-dotnet takes one.
pub(super) fn several(repo: &Path, directory: &Path, targets: &[PathBuf]) -> bool {
    let read = |file: &Path| {
        let text = fs::read(file).unwrap_or_default();
        String::from_utf8_lossy(&text).into_owned()
    };
    let named = |file: &PathBuf| {
        let text = read(file).replace('\\', "/");
        let names = text.split('"').filter(|n| n.ends_with(".csproj"));
        names.map(|n| directory.join(n)).collect::<Vec<_>>()
    };
    let mut files: Vec<_> = targets.iter().flat_map(named).collect();
    files.extend(targets.iter().cloned());
    for project in files.clone() {
        let project = project.canonicalize().unwrap_or_default();
        let above = project.ancestors().skip(1);
        for directory in above.take_while(|d| d.starts_with(repo)) {
            // MSBuild takes the closest one, which can import the next.
            let shared = directory.join("Directory.Build.props");
            let ends = shared.is_file() && !read(&shared).contains("Directory.Build.props");
            files.push(shared);
            if ends {
                break;
            }
        }
    }
    files.iter().any(|file| {
        let text = read(file);
        let lists = text.split("<TargetFrameworks").skip(1);
        let mut lists = lists.filter_map(|t| t.split("</").next());
        lists.any(|list| list.trim_end_matches(';').contains(';'))
    })
}

/// The address of a NuGet source can hold a password before the host, in its path
/// or after it. Only the host is kept, which says what source it is, and nothing
/// if the address is not a plain one: a password can hold any character.
pub(super) fn without_addresses(line: &str) -> String {
    let mut text = String::new();
    let mut rest = line;
    while let Some((before, after)) = rest.split_once("://") {
        text.push_str(before);
        text.push_str("://");
        let part = after.split("://").next().unwrap_or_default();
        // Up to the last @, whatever is before it.
        let start = part.rfind('@').map_or(0, |at| at + 1);
        let end = part[start..].find(char::is_whitespace);
        let address = &part[..end.map_or(part.len(), |end| start + end)];
        let address = address.trim_end_matches(|c| "'\")>].,;:".contains(c));
        let place = address.split(['/', '?', '#']).next().unwrap_or_default();
        let host = place.rsplit('@').next().unwrap_or_default();
        let port = host.split_once(':').map_or("", |(_, port)| port);
        let odd = |c: char| c.is_whitespace() || "'\"<>".contains(c);
        let plain = !address.contains(odd)
            && !address[place.len()..].contains('@')
            && port.chars().all(|c| c.is_ascii_digit());
        if !plain {
            text.push('…');
        } else {
            text.push_str(host);
            text.push_str(if address.len() > place.len() {
                "/…"
            } else {
                ""
            });
        }
        rest = &after[address.len()..];
    }
    text + rest
}

/// What MSBuild reported as it loaded the projects, errors and warnings alike.
/// scip-dotnet says it at its end and still succeeds.
pub(super) fn unloaded<'a>(lines: impl Iterator<Item = &'a String>) -> Vec<String> {
    let mut found: Vec<String> = vec![];
    for line in lines {
        let Some((_, text)) = line.split_once("] Failure: ") else {
            continue;
        };
        // An F# or C++ project has no C# that could be missing.
        if text.contains("is not associated with a language") {
            continue;
        }
        let text = text.rsplit_once(" (occurred ").map_or(text, |(t, _)| t);
        let text = text
            .strip_prefix("Msbuild failed when processing the file ")
            .unwrap_or(text)
            .replacen(" with message: ", ": ", 1);
        if !found.contains(&text) {
            found.push(text);
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_directory_loads_its_largest_solution_or_all_its_projects() {
        let dir = tempfile::tempdir().unwrap();
        let load = || {
            let found = targets(dir.path()).unwrap().into_iter();
            let names = found.map(|f| f.file_name().unwrap().to_str().unwrap().to_owned());
            names.collect::<Vec<_>>()
        };
        let write = |name: &str, text: &str| fs::write(dir.path().join(name), text).unwrap();
        write("B.csproj", "");
        write("A.csproj", "<TargetFrameworks>net8.0;</TargetFrameworks>");
        assert_eq!(load(), ["A.csproj", "B.csproj"]);
        assert!(!several(
            dir.path(),
            dir.path(),
            &targets(dir.path()).unwrap()
        ));
        write("0.sln", "\"C.vcxproj\"");
        assert_eq!(load(), ["A.csproj", "B.csproj"]);
        write("a.sln", "\"A.csproj\" \"B.csproj\"");
        write("b.slnx", "\"A.csproj\" \"B.csproj\"");
        write("c.sln", "\"A.csproj\"");
        // The first of two with as many projects.
        assert_eq!(load(), ["a.sln"]);
        write(
            "B.csproj",
            "<TargetFrameworks>net8.0;net9.0</TargetFrameworks>",
        );
        assert!(several(
            dir.path(),
            dir.path(),
            &targets(dir.path()).unwrap()
        ));
    }

    #[test]
    fn several_frameworks_are_found_in_the_closest_properties_above_a_project() {
        let dir = tempfile::tempdir().unwrap();
        let repo = dir.path().canonicalize().unwrap().join("repo");
        let write = |name: &str, text: &str| {
            let file = repo.join(name);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, text).unwrap();
        };
        let both = "<TargetFrameworks>net11.0;net10.0</TargetFrameworks>";
        let several = || several(&repo, &repo.join("src"), &[repo.join("src/a.sln")]);
        write(
            "src/a.sln",
            "\"test\\unit\\T.csproj\" \"..\\lib\\L.csproj\"",
        );
        write("src/test/unit/T.csproj", "");
        write("lib/L.csproj", "");
        // Above no project of the solution, or outside the repository.
        write("src/other/Directory.Build.props", both);
        write("src/test/unit/deep/Directory.Build.props", both);
        write("../Directory.Build.props", both);
        assert!(!several());
        write("src/test/Directory.Build.props", both);
        assert!(several());
        // Only the closest counts, unless it imports the next.
        write("src/test/unit/Directory.Build.props", "<Project/>");
        assert!(!several());
        let import = "$([MSBuild]::GetPathOfFileAbove('Directory.Build.props', '..'))";
        write("src/test/unit/Directory.Build.props", import);
        assert!(several());
        write("src/test/Directory.Build.props", "<Project/>");
        assert!(!several());
        write("Directory.Build.props", both);
        assert!(
            several(),
            "the other project, in no directory of the solution"
        );
    }

    #[test]
    fn only_the_host_of_an_address_is_shown() {
        for (line, shown) in [
            ("at https://api.nuget.org.", "at https://api.nuget.org."),
            (
                "https://u:p@h.test:81/k/index.json 'x'",
                "https://h.test:81/… 'x'",
            ),
            ("'https://h.test/x': no", "'https://h.test/…': no"),
            ("[https://h.test/@s/x?key=a@b] y", "[https://…] y"),
            ("https://u:pa/ss@h.test/x", "https://…"),
            ("https://u:12/34@h.test/x", "https://…"),
            ("of https://u:1'2@h.test/x.", "of https://…."),
            ("https://u:1<2>3\"4@h.test/x", "https://…"),
            ("https://u:12 34@h.test/x no", "https://… no"),
            ("https://h.test/?key=a'b", "https://…"),
            ("a://h/x \"http://u@h2\"", "a://h/… \"http://h2\""),
        ] {
            assert_eq!(without_addresses(line), shown);
        }
    }
}
