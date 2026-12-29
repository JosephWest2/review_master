# Precise indexes

The built-in parser answers without any setup. An index is made by the language's own analyzer, knows
types, and gives exact definitions and uses: for Rust, TypeScript, JavaScript, Python, Go, Java and C#.

## Getting one

- A window on a repository without an index offers one, once. After *Build* it is kept up to date while a
  window shows the repository. The answer is the setting `index.build`.
- *Repository indexes* (`Shift-i`) builds, cancels and removes them, and says what is missing. From a
  terminal: `rvw index build`, with `--language` or `--project <directory>` for a part, and
  `rvw index list`.
- **A build runs the project's own build scripts and macros**, as building it would. The first one also
  downloads the indexer. It takes seconds to minutes, and for a large project several GB of memory.
- You can read and commit meanwhile. If a file changes, the build is discarded and says so.
- An index answers only for the code it was built from, and those of older commits are removed
  (`index.max_commits`). Elsewhere, and in files it leaves out, the parser answers.
- A window has none of your shell's variables. If a build needs them, run `rvw index build` in the shell
  once. Later builds use the paths and flags it had, but no options that could hold a password.
- To attach an index that you made elsewhere: `rvw index attach <rev> <file.scip>`.

## What a project needs

| Language | Before you build |
| --- | --- |
| Rust | Cargo. The build writes to the project's `target/` and can create `Cargo.lock` |
| TypeScript, JavaScript | Its packages installed |
| Python | Its packages in the active environment or in a `.venv` of the project |
| Go | Go. If checksums are missing, run `go mod download all`. There is no indexer for Macs with Intel |
| Java | A JDK, 17 or newer, and Maven or Gradle, or the project's wrapper. The code has to compile |
| C# | The .NET SDK that the project asks for, and a runtime of .NET 8 or newer beside it |

Projects are found by their usual files, such as `Cargo.toml`, `package.json`, `pyproject.toml`,
`go.mod`, `pom.xml` or a solution. Names such as `vendor`, `node_modules`, `tests` and `examples` are
passed over: name such a directory with `--project` to build it. One build takes up to
`index.max_projects`, and building again goes on with the rest.

### Java

- The build runs in a private copy and compiles everything, so it needs disk space for that. Your own
  `target/` and `build/` stay as they are.
- A build that reads files outside the repository by a relative path does not find them, and one that
  names an absolute path writes there.
- A module that needs the packaged file of another one finds it only after `mvn install`. That writes
  `target/` directories into your checkout and the modules into `~/.m2`.

### C#

- The solution that names the most projects is loaded, or without one every project in the directory.
  Name another directory with `--project`.
- The build runs in a private copy, as for Java. What cannot be loaded is named in a warning.
- For a project with several target frameworks the index has one of them.
- For some code scip-dotnet has no certain answer, such as constructor calls, some overloads and code
  from source generators. The parser answers there, and a list of uses says that it can be incomplete.

## Limits

An import that is too large names the setting to raise (`rvw config search index.max`) and the value it
needs. The previous index stays. Files over 2 MB have no navigation inside them. A build is stopped when
it passes `index.memory_mb` or `index.timeout_minutes`.
