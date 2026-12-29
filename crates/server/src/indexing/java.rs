//! scip-java compiles with the project's own Maven or Gradle build, which
//! writes beside the sources and has to start from nothing.
use super::{
    copy::{spaced, work},
    *,
};
use anyhow::{Context, Result, bail};
use std::{
    cmp::Reverse,
    ffi::{OsStr, OsString},
    fs,
    os::unix::fs::PermissionsExt,
};

pub(super) const NO_COMPILER: Cause = Cause {
    text: "no scip shards found",
    missing: "compiler output for scip-java",
    supply: "The build finished, but its own compiler settings replaced the compiler scip-java adds itself to, or it compiled no Java. In Maven, look for <executable> or <fork>false</fork> in the maven-compiler-plugin configuration, in Gradle for a task that calls javac itself. Take them out or make them a property, then build again.",
};
const DEPENDENCIES: Cause = Cause {
    text: "could not resolve",
    missing: "something the build needs: one of the project's own modules that is not installed, or a library, plugin or build tool that could not be fetched",
    supply: "If the name is one of the project's own modules, mvn install supplies it, but writes target/ directories into the checkout and the modules into ~/.m2. Otherwise check network access and any repository credentials. Then build again.",
};
const SOURCE_LEVEL: Cause = Cause {
    text: "error: release version",
    missing: "a JDK that compiles this project's Java version",
    supply: "Set JAVA_HOME to a JDK, 17 or newer, that supports the version the project sets, then build again.",
};
const TOOLCHAIN: Cause = Cause {
    text: "no matching toolchain",
    missing: "the JDK the project's Gradle toolchain asks for",
    supply: "Install that version, then build again.",
};
pub(super) const COMPILES: Cause = Cause {
    text: "[error]*.java:[",
    missing: "source that compiles",
    supply: "Fix the error, or commit or stash unfinished work, then build again.",
};

pub(super) const JAVA: Recipe = Recipe {
    language: "java",
    indexer: "scip-java",
    markers: &[
        "pom.xml",
        "settings.gradle",
        "settings.gradle.kts",
        "build.gradle",
        "build.gradle.kts",
    ],
    program: "scip-java",
    format: Format::File,
    copy: true,
    // One file for every platform. The JDK comes from the machine.
    platforms: &[
        ("linux", "x86_64", "any"),
        ("linux", "aarch64", "any"),
        ("macos", "x86_64", "any"),
        ("macos", "aarch64", "any"),
    ],
    args: |_, output| vec!["index".into(), "--output".into(), output.into()],
    progress: &[
        "[INFO] Building ",
        "[INFO] Compiling ",
        "[INFO] Downloading ",
        "Downloading ",
        "> Task ",
        "Aggregated ",
    ],
    needs: &[],
    causes: &[
        // javac reports it as an error in the source it was compiling.
        Cause {
            text: "no space left on device",
            missing: "disk space for a copy of the repository and its build",
            supply: "Free some, then build again.",
        },
        Cause {
            text: "unsupported class file major version",
            missing: "a JDK that this project's Gradle runs on",
            supply: "Set JAVA_HOME to an older JDK, 17 or newer, or update the project's Gradle, then build again.",
        },
        SOURCE_LEVEL,
        Cause {
            text: "invalid target release",
            ..SOURCE_LEVEL
        },
        Cause {
            text: "is no longer supported. use",
            ..SOURCE_LEVEL
        },
        TOOLCHAIN,
        Cause {
            text: "cannot find a java installation",
            ..TOOLCHAIN
        },
        Cause {
            text: "sdk location not found",
            missing: "the Android SDK",
            supply: "Set ANDROID_HOME, or sdk.dir in local.properties, then build again.",
        },
        DEPENDENCIES,
        Cause {
            text: "could not be resolved",
            ..DEPENDENCIES
        },
        Cause {
            text: "non-resolvable",
            ..DEPENDENCIES
        },
        Cause {
            text: "unknownhostexception",
            ..DEPENDENCIES
        },
        Cause {
            text: "failed to fetch",
            ..DEPENDENCIES
        },
        // The Gradle wrapper, by the exception or by the address it names.
        Cause {
            text: "exception in thread \"main\" java*.net.",
            ..DEPENDENCIES
        },
        Cause {
            text: "exception in thread \"main\" java*http",
            ..DEPENDENCIES
        },
        COMPILES,
        Cause {
            text: ": error: ",
            ..COMPILES
        },
        NO_COMPILER,
    ],
    warnings: &[],
    version: "0.14.2",
    url: "https://github.com/scip-code/scip-java/releases/download/v{version}/scip-java-v{version}",
    sha256: &[(
        "any",
        "6620a8f2af822ccfa23fbf8a852560edd05c3834dc8cf779ca507abce71586dc",
    )],
};

/// scip-java itself and its compiler plugin need this version.
const OLDEST: u32 = 17;
pub(super) const JDK: (&str, &str) = (
    "a JDK, version 17 or newer",
    "An index needs one (https://adoptium.net). It is found through JAVA_HOME, PATH and the usual directories.",
);

/// Where to build. scip-java splits its compiler options at spaces, and the
/// data directory has one on macOS.
pub(super) fn home(usual: PathBuf, get: impl Fn(&str) -> Option<OsString>) -> Result<PathBuf> {
    let user = PathBuf::from(get("HOME").unwrap_or_default());
    let caches = match get("XDG_CACHE_HOME").map(PathBuf::from) {
        Some(given) if given.is_absolute() => given,
        _ if cfg!(target_os = "macos") => user.join("Library/Caches"),
        _ => user.join(".cache"),
    };
    let caches = caches.join("review-master");
    for home in [&usual, &caches] {
        fs::create_dir_all(home).with_context(|| format!("Cannot create {home:?}"))?;
        let home = home.canonicalize()?;
        if !spaced(&home) {
            return Ok(home);
        }
    }
    bail!(
        "scip-java cannot build in a directory with a space in its path, and both {usual:?} and {caches:?} have one. Set XDG_CACHE_HOME to a directory without one, then build again."
    )
}

/// Beside the script that scip-java writes as the compiler.
const COMPILER: &str = "tmp/bin/compiler";

/// The build tool for a project and the directory to put first on PATH.
pub(super) struct Tool {
    pub name: &'static str,
    pub command: String,
    pub directory: PathBuf,
}

/// The wrapper nearest the project, otherwise the installed tool on `path`.
pub(super) fn tool(
    directory: &Path,
    repo: &Path,
    path: &OsStr,
) -> std::io::Result<std::result::Result<Tool, (&'static str, &'static str)>> {
    let has = |names: &[&str]| names.iter().any(|n| directory.join(n).is_file());
    let wrapper = |name: &str| {
        let above = directory.ancestors().take_while(|d| d.starts_with(repo));
        above.map(|d| d.join(name)).find(|f| f.is_file())
    };
    let gradle = has(&JAVA.markers[1..]);
    let maven = has(&JAVA.markers[..1])
        && !(gradle && wrapper("mvnw").is_none() && wrapper("gradlew").is_some());
    let (name, program, script, homes, lacks) = if maven {
        let lacks = (
            "Maven",
            "The project has no mvnw and mvn is not on PATH. Install Maven (https://maven.apache.org/install.html), then build again.",
        );
        let homes = [".sdkman/candidates/maven/current/bin"];
        ("maven", "mvn", "mvnw", homes, lacks)
    } else if gradle {
        let lacks = (
            "Gradle",
            "The project has no gradlew and gradle is not on PATH. Install Gradle (https://gradle.org/install), then build again.",
        );
        let homes = [".sdkman/candidates/gradle/current/bin"];
        ("gradle", "gradle", "gradlew", homes, lacks)
    } else {
        return Ok(Err((
            "a Maven or Gradle build in this directory",
            "Name the directory that holds pom.xml, settings.gradle or build.gradle.",
        )));
    };
    let work = work(repo);
    let executable = |file: &Path, text: String| -> std::io::Result<()> {
        fs::create_dir_all(file.parent().unwrap())?;
        fs::write(file, text)?;
        fs::set_permissions(file, fs::Permissions::from_mode(0o755))
    };
    if maven {
        // scip-java's compiler script fails in Bash 3.2, which macOS has,
        // when it is given no option for the JVM.
        let text = "#!/bin/sh\nexec \"${0%/*}/javac\" \"$@\" -J-Drvw=1\n";
        executable(&work.join(COMPILER), text.into())?;
    }
    let Some(script) = wrapper(script) else {
        return Ok(build::find(program, &homes, path)
            .map(|directory| Tool {
                name,
                command: directory.join(program).display().to_string(),
                directory,
            })
            .ok_or(lacks));
    };
    // scip-java runs a wrapper only if it is executable and in the project's
    // own directory. Name the one that applies as the installed tool.
    let bin = work.join("bin");
    let quoted = |text: String| text.replace('\'', r"'\''");
    let (path, file) = (path.to_string_lossy().into(), script.display().to_string());
    // The wrapper can run the installed tool, which must not be this again.
    let text = format!(
        "#!/bin/sh\nPATH='{}' exec /bin/sh '{}' \"$@\"\n",
        quoted(path),
        quoted(file)
    );
    executable(&bin.join(program), text)?;
    Ok(Ok(Tool {
        name,
        command: script.display().to_string(),
        directory: bin,
    }))
}

pub(super) fn arguments(tool: &Tool, work: &Path) -> Vec<OsString> {
    let mut args: Vec<OsString> = vec![format!("--build-tool={}", tool.name).into()];
    for (flag, name) in [("--targetroot", "output"), ("--temporary-directory", "tmp")] {
        args.extend([flag.into(), work.join(name).into()]);
    }
    args.push("--".into());
    let build: &[&str] = if tool.name == "maven" {
        &[
            "--batch-mode",
            "test-compile",
            // Checks of the source or the machine, not part of compiling it.
            "-Denforcer.skip=true",
            "-Dcheckstyle.skip=true",
            "-Drat.skip=true",
            "-Dspotless.check.skip=true",
            // The parent of the Apache Commons projects names the compiler
            // through this property. Empty restores the one scip-java sets.
            "-Dcommons.compiler.fork=true",
            "-Dcommons.compiler.javac=",
        ]
    } else {
        &[
            "scipCompileAll",
            // The project's build can publish a report of itself.
            "--no-scan",
            // Do not hand sources to a Kotlin daemon the person has running.
            "-Pkotlin.compiler.execution.strategy=in-process",
        ]
    };
    args.extend(build.iter().map(Into::into));
    if tool.name == "maven" {
        let mut compiler = OsString::from("-Dmaven.compiler.executable=");
        compiler.push(work.join(COMPILER));
        args.push(compiler);
    }
    args
}

pub(super) struct Jdk {
    pub home: PathBuf,
    pub version: u32,
}

/// JDKs by preference: the person's own, then others on the machine with
/// the version most builds accept first.
pub(super) fn jdks(get: impl Fn(&str) -> Option<OsString>) -> Vec<Jdk> {
    let jdk = |home: PathBuf| {
        let release = fs::read_to_string(home.join("release")).ok()?;
        let version = release
            .lines()
            .find_map(|l| l.strip_prefix("JAVA_VERSION="))?
            .trim_matches('"');
        let version = version.strip_prefix("1.").unwrap_or(version);
        let digits = version.split(|c: char| !c.is_ascii_digit()).next()?;
        home.join("bin/javac").is_file().then_some(Jdk {
            version: digits.parse().ok()?,
            home,
        })
    };
    let on_path = build::find("java", &[], &get("PATH").unwrap_or_default())
        .and_then(|d| d.join("java").canonicalize().ok())
        .and_then(|p| Some(p.parent()?.parent()?.to_owned()));
    let own = get("JAVA_HOME").filter(|h| !h.is_empty()).map(Into::into);
    let mut found: Vec<_> = own.into_iter().chain(on_path).filter_map(jdk).collect();
    let user = PathBuf::from(get("HOME").unwrap_or_default());
    let mut others = vec![];
    for (parent, inside) in [
        (Path::new("/usr/lib/jvm").to_owned(), ""),
        ("/Library/Java/JavaVirtualMachines".into(), "Contents/Home"),
        (
            user.join("Library/Java/JavaVirtualMachines"),
            "Contents/Home",
        ),
        (
            "/opt/homebrew/opt".into(),
            "libexec/openjdk.jdk/Contents/Home",
        ),
        ("/usr/local/opt".into(), "libexec/openjdk.jdk/Contents/Home"),
        (user.join(".sdkman/candidates/java"), ""),
        (user.join(".local/share/mise/installs/java"), ""),
        (user.join(".asdf/installs/java"), ""),
        (user.join(".jdks"), ""),
    ] {
        let entries = fs::read_dir(parent).into_iter().flatten().flatten();
        others.extend(entries.filter_map(|e| jdk(e.path().join(inside).components().collect())));
    }
    others.sort_by_key(|j| (j.version != 21, Reverse(j.version), j.home.clone()));
    found.extend(others);
    found
}

/// The first JDK that is new enough and starts. The error says what was found.
pub(super) async fn working_jdk(found: Vec<Jdk>) -> std::result::Result<Jdk, String> {
    let mut unsuitable = vec![];
    for jdk in found {
        let at = format!("JDK {} at {}", jdk.version, jdk.home.display());
        if jdk.version < OLDEST {
            unsuitable.push(format!("{at} is too old."));
            continue;
        }
        let mut probe = tokio::process::Command::new(jdk.home.join("bin/java"));
        probe.arg("-version").kill_on_drop(true);
        let run = tokio::time::timeout(Duration::from_secs(20), probe.output()).await;
        if matches!(run, Ok(Ok(out)) if out.status.success()) {
            return Ok(jdk);
        }
        unsuitable.push(format!("{at} does not start."));
    }
    unsuitable.truncate(3);
    Err(unsuitable.join(" "))
}

/// Files outside the repository that the build tools read their settings from.
pub(super) fn settings(get: impl Fn(&str) -> Option<OsString>) -> [PathBuf; 2] {
    let home = PathBuf::from(get("HOME").unwrap_or_default());
    let gradle = get("GRADLE_USER_HOME").map_or_else(|| home.join(".gradle"), Into::into);
    [
        home.join(".m2/settings.xml"),
        gradle.join("gradle.properties"),
    ]
}

/// A missing JDK, as far as the files on disk show without running one.
pub(super) fn lacks_jdk(get: impl Fn(&str) -> Option<OsString>) -> bool {
    jdks(get).iter().all(|j| j.version < OLDEST)
}
