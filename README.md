# Review Master

A local app for reading and reviewing code with a coding agent — or exploring a repository on your own.

Coding agents write changes faster than you can review raw diffs in a terminal. Review Master gives your agent a real reader to hand you: a curated reading list with notes, built-in code navigation without a build or language server, and live comments beside the code while your agent listens and replies. Your reviews, comments, and reading progress stay on your machine.

## Why Review Master

### Guided reviews, not raw diffs

Your agent organizes its change into sections in the order that makes sense, with notes explaining why each piece is there. Check off items as you read, spot anything the list left out in the file tree, and respond when you are ready.

### Point at a name, see what it does

Hover over a name to read its signature and doc comment beside the code, jump to its definition, open it in a second pane, or find where it is used — with no compiler, dependencies, or language server to set up. Built-in navigation covers Rust, TypeScript, JavaScript, Python, Go, C, C++, Java, C#, and PHP ([full language list](docs/parser-support.md)); when you want exact type-aware navigation, build a [precise index](docs/indexes.md) for Rust, TypeScript, JavaScript, Python, Go, Java, or C#.

### A live loop with your agent

Comment on any line or selection, or push code straight to your agent to ask a question — if no agent is listening yet, the next one gets it. Your agent sees what you are looking at, can point out files and lines in your window, and can write reading lists that explain how an unfamiliar codebase works.

### Read any version, with or without a diff

Open a Git repository at any commit, branch, tag, or working tree — or open a plain directory — and compare any two versions whenever you want. Markdown files open as readable pages with Mermaid diagrams.

### Built for reading, not editing

No text cursor, no editor clutter, and single-key navigation from start to finish. Works in the desktop app or your browser, with keyboard and screen-reader support, light and dark color schemes, custom [shortcuts](docs/using.md#shortcuts), and [your own CSS](docs/styling.md).

## Install from source

There are no prebuilt downloads yet. Build and install on Linux or macOS with Git 2.36+, Git LFS, GNU Make, `rustup`, a C/C++ build toolchain, and Node 22.12+ with `npm`.

Clone the repository and install the desktop app and `rvw` command:

```sh
git clone https://github.com/JosephWest2/review_master.git
cd review_master
git lfs install --local
git lfs pull
make desktop-install
```

Add `rvw` to your `PATH` (and put the same line in your shell startup file), then check `rvw --version`:

| Platform | Add to `PATH` (Bash / Zsh) | Launch the app |
| --- | --- | --- |
| Linux | `export PATH="$HOME/.local/bin:$PATH"` | Choose **Review Master** in your launcher, or run `"$HOME/.local/lib/review-master/review-master"` |
| macOS | `export PATH="$HOME/Applications/bin:$PATH"` | Open **Review Master.app** in `~/Applications` |

For `fish`, custom install prefixes, browser-only builds, data locations, or troubleshooting, see [Installing](docs/installing.md).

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

Inside a Git repository (a plain directory works for `rvw .` and file paths too):

```sh
rvw .                         # open the current repository or directory
rvw . --compare HEAD          # compare your working tree with HEAD
rvw path/to/file:1            # open a file at line 1
```

Each command launches the app if it is not already open. Add `--browser` to open it in your browser instead.

A few keys to start with (on macOS, use `Cmd` in place of `Ctrl`):

- `?` — list every command and shortcut
- `Shift-L` — open the launcher (reviews, explanations, and repositories)
- `j` / `k` / `x` / `r` — step through a reading list, check off an item, and respond
- `g` / `v` / `w` — go to definition, open definition in a second pane, or find uses of the name under your pointer (`Alt-←` goes back)
- `Ctrl-P` / `Ctrl-O` / `Ctrl-Shift-F` — find a file, find a symbol, or search all files
- `c` / `p` — comment on a line or selection, or push it straight to an agent
- `Ctrl-,` — open Settings

## Guides

- [Using Review Master](docs/using.md) — reviewing, reading, navigating, commenting, and settings
- [Installing](docs/installing.md) — install options, browser mode, stopping, backups, and troubleshooting
- [Precise indexes](docs/indexes.md) — exact type-aware navigation using each language's own analyzer
- [Your own CSS](docs/styling.md) — stable CSS variables and area selectors
- [Agents and CLI reference](docs/agents.md) — MCP tools, CLI commands, and Git hooks

## Contributing and design

Building, testing, and repository conventions live in [AGENTS.md](AGENTS.md#development). Architecture, requirements, security boundaries, performance budgets, decisions, and roadmap are indexed in [docs/README.md](docs/README.md).

## License

Copyright 2026 The Review Master Authors.

Licensed under the Apache License, Version 2.0. See [LICENSE](LICENSE).
