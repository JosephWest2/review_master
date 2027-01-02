//! Node is private to each script installation. Package pins describe the
//! complete, flat production dependency tree, so no package manager runs.
use super::reads::{MANIFEST, Reads};
use super::*;

const NODE: &[(&str, &str, &str)] = &[
    ("linux", "x86_64", "linux-x64"),
    ("linux", "aarch64", "linux-arm64"),
    ("macos", "x86_64", "darwin-x64"),
    ("macos", "aarch64", "darwin-arm64"),
];

/// Node's own limit, which is the setting unless the machine has less.
const OUT_OF_MEMORY: Cause = Cause {
    text: "heap out of memory",
    missing: "memory for the indexer",
    supply: "Build a directory with its own configuration, naming it as the project, or raise index.memory_mb if the machine has more, and build again.",
};

pub(super) const TYPESCRIPT: Recipe = Recipe {
    language: "typescript",
    indexer: "scip-typescript",
    markers: &["tsconfig.json", "jsconfig.json", "package.json"],
    program: "node",
    format: Format::Node("dist/src/main.js"),
    copy: false,
    platforms: NODE,
    args: index,
    progress: &["+"],
    needs: &[],
    causes: &[
        OUT_OF_MEMORY,
        Cause {
            text: "error ts5083",
            missing: "the extended TypeScript configuration",
            supply: "Restore the base configuration or update extends and build again.",
        },
        Cause {
            text: "error ts6053",
            missing: "a file referenced by the TypeScript configuration",
            supply: "Install project dependencies with the project's package manager or restore the referenced config, then build again.",
        },
        Cause {
            text: "no files got indexed",
            missing: "source files included by the TypeScript configuration",
            supply: "Check tsconfig.json includes the project sources (allowJs for JavaScript), then build again.",
        },
    ],
    warnings: &[Cause {
        text: "missing tsconfig.json",
        missing: "a referenced tsconfig.json",
        supply: "Restore project references and rebuild for names in those projects.",
    }],
    version: "0.6.2",
    url: "https://registry.npmjs.org/@sourcegraph/scip-typescript/-/scip-typescript-{version}.tgz",
    sha256: &[(
        "any",
        "85f21cb0769770507648be8435d8ebd7b3046a711171c4a81f2b0e8307334c24",
    )],
};

pub(super) const PYTHON: Recipe = Recipe {
    language: "python",
    indexer: "scip-python",
    markers: &[
        "pyproject.toml",
        "setup.py",
        "setup.cfg",
        "requirements.txt",
        "Pipfile",
        "pyrightconfig.json",
    ],
    program: "node",
    format: Format::Node("index.js"),
    copy: false,
    platforms: NODE,
    args: index,
    progress: &["("],
    needs: &[],
    causes: &[
        OUT_OF_MEMORY,
        Cause {
            text: "valid pip command",
            missing: "pip for the project's Python environment",
            supply: "Activate the project's Python 3.10+ environment with pip and its dependencies, then build again.",
        },
    ],
    warnings: &[
        Cause {
            text: "could not be parsed",
            missing: "readable Python configuration",
            supply: "Check the project's Pyright configuration and rebuild for project-specific imports.",
        },
        Cause {
            text: "python.cjs does not fit",
            missing: "a scip-python release that Review Master can mend",
            supply: "Some names may lead to the wrong declaration.",
        },
    ],
    version: "0.6.8",
    url: "https://registry.npmjs.org/@sourcegraph/scip-python/-/scip-python-{version}.tgz",
    sha256: &[(
        "any",
        "2fbf424f75d83bcc2815d37e3fba55272a1456f957c60a3fdbeaa93fcb015653",
    )],
};

pub(super) const GO: Recipe = Recipe {
    language: "go",
    indexer: "scip-go",
    markers: &["go.mod"],
    program: "scip-go",
    format: Format::TarGz,
    copy: false,
    platforms: &[
        ("linux", "x86_64", "linux-amd64"),
        ("linux", "aarch64", "linux-arm64"),
        ("macos", "aarch64", "darwin-arm64"),
    ],
    args: index,
    progress: &[
        "go: downloading",
        "Resolving",
        "Loading",
        "Visiting",
        "Indexing",
    ],
    needs: &[Need {
        program: "go",
        homes: &[],
        missing: "the Go toolchain",
        supply: "An index needs the Go version in go.mod (https://go.dev/dl/), with go on PATH.",
    }],
    causes: &[
        embedded("no matching files found"),
        embedded("contains no embeddable files"),
        Cause {
            text: "missing go.sum entry",
            missing: "a go.sum entry for a required Go module",
            supply: "Run go mod download all in the module and build again.",
        },
        Cause {
            text: "but go.work lists go",
            missing: "the Go version that a module needs in go.work",
            supply: "With at least that Go version on PATH, run go work use . in the module's directory and build again.",
        },
        Cause {
            text: "requires go",
            missing: "the Go version required by go.mod",
            supply: "Put that Go toolchain on PATH and build again.",
        },
        Cause {
            text: "listed in go.work file: open",
            missing: "the go.mod of a directory that go.work lists",
            supply: "Restore it, or remove that directory from go.work, and build again.",
        },
        Cause {
            text: "inconsistent vendoring",
            missing: "a vendor directory that matches go.work or go.mod",
            supply: "Run go work vendor in the workspace, or go mod vendor in a module without one. If it is current, build with GOFLAGS=-mod=readonly, which reads Go's module cache instead.",
        },
        NO_MODULE,
        Cause {
            text: "go.mod file not found",
            ..NO_MODULE
        },
        Cause {
            text: "module lookup disabled by goproxy=off",
            missing: "Go packages required by this module",
            supply: "Your Go settings turn downloads off. Run go mod download in the module's directory with them on, or change GOPROXY, and build again.",
        },
    ],
    warnings: &[],
    version: "0.2.10",
    url: "https://github.com/scip-code/scip-go/releases/download/v{version}/scip-go-{platform}.tar.gz",
    sha256: &[
        (
            "linux-amd64",
            "880cc963e16bdf0e38fe624b8ed278eeddce32efd81056375a00dc1b6a0cfc93",
        ),
        (
            "linux-arm64",
            "ad2d37f19062441ba73ed5192e74d3410b0ee870cfcb5650e92e338f2aef1327",
        ),
        (
            "darwin-arm64",
            "ea57a0a7bcd593aa4a520ddd3eff9503a9dc9c29ae890f503885b4650d976ecd",
        ),
    ],
};

/// What to say instead when the build asked no server.
pub(super) const GO_OFFLINE: &[Cause] = &[
    Cause {
        text: "module lookup disabled by goproxy=off",
        missing: "Go packages that are not downloaded",
        supply: "This build had no settings of your shell, so it asked no server for them. Run rvw index build in a terminal in the repository, which downloads them.",
    },
    Cause {
        text: "requires go",
        missing: "the Go version required by go.mod",
        supply: "This build had no settings of your shell, so it asked no server for it. Put that Go on PATH, or run rvw index build in a terminal in the repository, where Go can fetch it.",
    },
];

const NO_MODULE: Cause = Cause {
    text: "does not contain main module",
    missing: "a Go module in this directory",
    supply: "Name a directory with a go.mod as the project, or create one with go mod init.",
};

const fn embedded(text: &'static str) -> Cause {
    Cause {
        text,
        missing: "files that a go:embed line names",
        supply: "They are often build output, such as a frontend. Build or generate them, then build the index again.",
    }
}

/// Whether a package.json here names a package to install. One that cannot
/// be read might.
fn declares_packages(reads: &mut Reads, directory: &Path) -> bool {
    let Some(text) = reads.read(&directory.join("package.json"), MANIFEST) else {
        return false;
    };
    let Ok(package) = serde_json::from_slice::<Value>(&text) else {
        return true;
    };
    [
        "dependencies",
        "devDependencies",
        "peerDependencies",
        "optionalDependencies",
    ]
    .iter()
    .any(|k| package[k].as_object().is_some_and(|d| !d.is_empty()))
}

/// Whether packages are installed for this directory or one above it.
pub(super) fn installed(reads: &mut Reads, root: &Path) -> bool {
    let mut above = root.ancestors().map(|d| d.join("node_modules"));
    above.any(|d| reads.metadata(&d).is_some_and(|m| m.is_dir()))
}

/// How many packages the closest package.json names, and how many of them
/// Node would not find. A project can install its own below a directory with
/// a node_modules for others. Peers and optional packages can be left out.
fn uninstalled(reads: &mut Reads, root: &Path, repo: &Path) -> Option<(usize, usize)> {
    let mut above = root.ancestors().take_while(|d| d.starts_with(repo));
    let text = above.find_map(|d| reads.read(&d.join("package.json"), MANIFEST))?;
    let package: Value = serde_json::from_slice(&text).ok()?;
    let named: HashSet<_> = ["dependencies", "devDependencies"]
        .iter()
        .filter_map(|k| package[k].as_object())
        .flat_map(|d| d.keys())
        .collect();
    let mut missing = 0;
    for name in &named {
        let mut above = root.ancestors().map(|d| d.join("node_modules").join(name));
        let found = above.any(|d| reads.metadata(&d).is_some());
        // Not looked up is not missing.
        if reads.over.is_some() {
            return None;
        }
        missing += usize::from(!found);
    }
    (missing > 0).then_some((missing, named.len()))
}

/// What an index of this project would lack, known before it is built. The
/// place is the active Python environment.
pub(super) fn lacking(
    reads: &mut Reads,
    language: &str,
    root: &Path,
    repo: &Path,
    place: Option<&str>,
) -> Option<String> {
    reads.over = None;
    let lacks = packages(reads, language, root, repo, place);
    reads.over.take().map(|file| unread(reads, &file)).or(lacks)
}

pub(super) fn unread(reads: &Reads, file: &Path) -> String {
    let file = file.display();
    let why = if reads.slow() {
        "Reading the files before it took too long, as on a slow disk."
    } else {
        "It is too large or cannot be read as a file, or there are too many like it."
    };
    format!("{file} was not read. {why} Names from packages that are not installed may be missing.")
}

/// The same, where `reads` can say that something was not read.
pub(super) fn packages(
    reads: &mut Reads,
    language: &str,
    root: &Path,
    repo: &Path,
    place: Option<&str>,
) -> Option<String> {
    let install = "Install dependencies with the project's package manager, then build the index.";
    let mut above = root.ancestors().take_while(|d| d.starts_with(repo));
    match language {
        "typescript" => {
            let warning = if installed(reads, root) {
                let (missing, all) = uninstalled(reads, root, repo)?;
                format!(
                    "Packages named in package.json that are not installed: {missing} of {all}. Names from them may be missing. {install}"
                )
            } else {
                // A workspace can declare and install packages at its root,
                // above this project.
                above.clone().find(|d| declares_packages(reads, d))?;
                format!(
                    "No node_modules. Names from uninstalled packages may be missing. {install}"
                )
            };
            // Packages stay in archives that the indexer's compiler does not open.
            if above.any(|d| {
                let packed = reads.metadata(&d.join(".pnp.cjs"));
                packed.is_some_and(|m| m.is_file())
            }) {
                return Some("Packages are installed with Yarn Plug'n'Play, which the indexer cannot read. Names from them may be missing.".into());
            }
            Some(warning)
        }
        "python" => python::lacking(reads, root, repo, place),
        _ => None,
    }
}

fn index(_: &Path, output: &Path) -> Vec<std::ffi::OsString> {
    vec!["index".into(), "--output".into(), output.into()]
}

pub(super) fn node() -> Value {
    json!({"version":"22.24.0","url":"https://nodejs.org/dist/v{version}/node-v{version}-{platform}.tar.gz","sha256":{
        "linux-x64":"041b90ba23e6cdf953295aa9eb437e4eba1e161eb492d52b63c1860ae428a463",
        "linux-arm64":"c43161714546e5d65752727747aa2cec49248b03429bc26d406a8c1b097cee85",
        "darwin-arm64":"3c50870c74752340f1413be9b5005f1b1d71dbbe8e1a890a9425568614a75b5b",
        "darwin-x64":"c31d8e8e0312aa534472f9bbc08745cc00df11ec32038a29a52c34a486478741"
    }})
}
