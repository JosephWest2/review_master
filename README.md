# Review Master

A local app for reading and reviewing code with a coding agent — or exploring a repository on your own.

Coding agents write changes faster than you can review raw diffs in a terminal. Review Master gives your agent a real reader to hand you: a curated reading list in the order that makes sense, notes explaining why each change exists, instant jump-to-definition without a build or language server, and live comments beside the code while your agent listens and replies. Everything stays on your machine.

## Why read code here

- **Guided reviews, not wall-of-text diffs.** Your agent submits a snapshot — with or without a comparison — and a reading list organized into sections with notes. Step through items (`j` / `k`), check them off as you read (`x`), spot unlisted changes in the file tree, and send your response (`r`) with a 15-second undo.
- **Instant navigation with zero setup.** Syntax highlighting, hover signatures and doc comments, go-to-definition (`g`), a side-by-side second pane (`v`), where-used (`w`), symbol search (`Ctrl-O`), and full-snapshot search (`Ctrl-Shift-F`) work out of the box on any commit or working tree — no compiler, project dependencies, or language server required. When you want exact type-aware navigation, build a [SCIP index](docs/indexes.md) for Rust, TypeScript, JavaScript, Python, Go, Java, or C#.
- **Live two-way loop with your agent.** Comment on any line or selection (`c`), hold comments until you publish, or push code straight to a listening agent (`p`) to ask a question. Your agent sees what you are looking at, can show you files and locations, leave notes on code, and write reading lists that explain how a codebase works.
- **Any snapshot, diff optional.** Open any Git repository (at any commit, branch, tag, or working tree) or plain directory, and compare any two repository versions (`Shift-D`). Markdown opens as a rendered page with Mermaid diagrams (`m` switches to source).
- **Minimal and built for reading.** No text cursor, single-key navigation, keyboard and screen-reader support, light and dark color schemes, customizable [shortcuts](docs/using.md#shortcuts), and [your own CSS](docs/styling.md). Runs as a desktop app or in a paired browser.

## Install from source

There are no prebuilt downloads yet. Build and install on Linux or macOS with Git 2.36+, Git LFS, GNU Make, `rustup`, a C/C++ build toolchain, and Node 22.12+ with `npm`.

Clone the repository and build the desktop app and `rvw` CLI:

```sh
git clone https://github.com/JosephWest2/review_master.git
cd review_master
git lfs install --local
git lfs pull
make desktop-install
```

Add `rvw` to your `PATH` (put the same line in your shell startup file), then check `rvw --version`:

| Platform | Add to `PATH` (Bash / Zsh) | Launch the app |
| --- | --- | --- |
| Linux | `export PATH="$HOME/.local/bin:$PATH"` | Choose **Review Master** in your launcher, or run `"$HOME/.local/lib/review-master/review-master"` |
| macOS | `export PATH="$HOME/Applications/bin:$PATH"` | Open **Review Master.app** in `~/Applications` |

In fish, run `fish_add_path "$HOME/.local/bin"` on Linux or `fish_add_path "$HOME/Applications/bin"` on macOS.

For browser-only builds, custom install prefixes, data locations, or install troubleshooting, see [Installing](docs/installing.md).

## Connect an agent

Skip this if you only want to explore repositories on your own. To connect a coding agent over MCP, run:

```sh
rvw install
```

It detects and configures **Codex**, **Claude Code**, **Antigravity**, and **Gemini CLI**. Restart your agent client to pick up the server. Preview changes first with `rvw install --dry-run`, or remove them later with `rvw uninstall`.

Once connected, ask your agent things like:
- *"Submit this change to Review Master with a reading list explaining each part, and wait for my feedback."*
- *"Write a reading list explaining how authentication works in this repository."*
- *"Show me where sessions expire."*

## Open your first project

From any repository or directory, run:

```sh
rvw .                         # explore the current project
rvw . --compare HEAD          # compare your working tree with HEAD
rvw README.md:1               # open a file at line 1
```

Each command launches the app if it is not already open. Add `--browser` to open in a paired browser instead.

A few keys to start with (on macOS, use `Cmd` in place of `Ctrl`):

- `?` — list every command and shortcut
- `Shift-L` — open the launcher (reviews, explanations, and repositories)
- `g` / `v` / `w` — go to definition, open definition in a second pane, or find uses of the name under your pointer (`Alt-←` goes back)
- `Ctrl-P` / `Ctrl-O` / `Ctrl-Shift-F` — find a file, find a symbol, or search all files
- `c` / `p` — comment on a line or selection, or push it straight to a listening agent
- `Ctrl-,` — open Settings

## Guides

- [Using Review Master](docs/using.md) — reviewing, reading, navigating, commenting, and settings
- [Installing](docs/installing.md) — install options, browser mode, stopping, backups, and troubleshooting
- [Precise indexes](docs/indexes.md) — building SCIP indexes for exact type-aware navigation
- [Your own CSS](docs/styling.md) — stable CSS variables and area selectors
- [Agents and CLI reference](docs/agents.md) — MCP tools, CLI commands, and Git gates

## Contributing and design

Building, testing, and repository conventions live in [AGENTS.md](AGENTS.md#development). Architecture, requirements, security boundaries, performance budgets, decisions, and roadmap are indexed in [docs/README.md](docs/README.md).

## License

Copyright 2026 The Review Master Authors.

Licensed under the Apache License, Version 2.0. See [LICENSE](LICENSE).
