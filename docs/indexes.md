# Precise indexes

Review Master's built-in parser gives highlighting and navigation with zero setup. When you want exact type-aware definitions, uses, and hover docs, build a SCIP index using the language's own analyzer — supported for **Rust**, **TypeScript**, **JavaScript**, **Python**, **Go**, **Java**, and **C#**.

## Build and manage indexes

- **One-click offer:** opening a repository without an index offers to build one once. After you click **Build**, Review Master keeps it up to date while a window shows the repository (controlled by `index.build`).
- **In the app:** press `Shift-I` for **Repository indexes** to build, cancel, detach, or remove indexes and see missing prerequisites.
- **From the terminal:** run `rvw index build` (optionally `--language <lang>` or `--project <dir>`), `rvw index list`, or `rvw index attach <rev> <file.scip>` for a prebuilt SCIP file.
- **What a build runs:** building an index fetches the language's pinned indexer on first use and **runs the project's own build scripts and macros**, just like compiling the project. Builds take seconds to minutes and can use several GB of memory on large projects.
- **Reading while building:** you can keep reading and committing during a build. If tracked files change, the build is discarded and reported. An index answers only for the code it was built from (older commit indexes are pruned via `index.max_commits`); everywhere else, the parser answers.
- **Shell environment:** the desktop window does not inherit your shell variables. If a build needs them, run `rvw index build` once from your shell — later builds reuse those toolchain paths and flags (excluding options that could hold passwords).

## What each language needs

| Language | Prerequisite |
| --- | --- |
| Rust | Cargo. Writes to the project's `target/` and may create `Cargo.lock` |
| TypeScript, JavaScript | Project packages installed (`node_modules`) |
| Python | Project packages installed in the active environment or `.venv` |
| Go | Go toolchain. If checksums are missing, run `go mod download all`. No indexer for Intel Macs |
| Java | JDK 17+ and Maven, Gradle, or the project wrapper; code must compile |
| C# | Required .NET SDK plus a .NET 8+ runtime |

Projects are discovered from standard manifests (`Cargo.toml`, `package.json`, `pyproject.toml`, `go.mod`, `pom.xml`, `.sln`, etc.). Directories like `vendor`, `node_modules`, `tests`, and `examples` are skipped unless named explicitly with `--project`. Each build covers up to `index.max_projects` projects; running it again continues with the rest.

### Java notes

- Builds run in a private copy so your checkout's `target/` and `build/` stay untouched (this requires extra disk space).
- Builds referencing relative paths outside the repository will not find them; absolute paths write where they point.
- Multi-module Maven projects that depend on sibling artifacts need `mvn install` first (which writes to `target/` and `~/.m2`).

### C# notes

- Review Master loads the solution naming the most projects (or all projects in the directory without one); use `--project` to target another directory.
- Builds run in a private copy like Java; unloadable projects are listed in warnings. Multi-target projects index one target framework.
- Where `scip-dotnet` cannot be certain (such as constructor calls, some overloads, and source-generated code), the parser fills in and usage lists note they may be incomplete.

## Limits

If an import exceeds a size limit, the message names the setting to raise (`rvw config search index.max`) and the previous index stays intact. Files over 2 MiB have no navigation inside them. Builds stop if they exceed `index.memory_mb` or `index.timeout_minutes`.
