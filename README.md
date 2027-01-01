# Review Master

A local desktop and browser app for reviewing code with a coding agent or exploring a repository on your own. Your reviews, comments, and reading progress stay on your machine.

## Use cases

- **Review an agent's change:** read a submitted change through a curated reading list with notes, check off items, comment inline, and respond.
- **Have a codebase explained:** ask an agent how code works; using your view as context, it writes a reading list, opens locations, or annotates code.
- **Explore on your own:** open any Git commit, branch, tag, working tree, or plain directory, compare revisions, and read rendered Markdown with Mermaid diagrams.

Review an agent's change:

![Opening a review, reading its list, going to a definition, commenting on a line, reading the answer and the changes since, and approving](docs/demo/review.webp)

Find your way in a codebase:

![Go to file, hover documentation, go to definition, find references, back, find in files and a reading list by an agent](docs/demo/explore.webp)

## Key features

- **Navigation with no build or language server:** go to definition, find references (*Where used*), hover documentation, and a second pane in Rust, TypeScript, JavaScript, Python, Go, Java, C#, C, C++, and PHP ([support](docs/parser-support.md)); optional [precise indexes](docs/indexes.md) for the first seven.
- **Search and diff:** go to file (*Find a file*), go to symbol (*Find a symbol*), find in files on any revision, file filters, and unified, split, or *Changes only* diff views.
- **Live comments:** post or hold code comments, or *Push* code to a listening agent (or the next one that listens).
- **Keyboard-driven reader:** read-only (no text cursor), command palette (`?`), light/dark schemes, custom [shortcuts](docs/using.md#shortcuts), and [your own CSS](docs/styling.md).

## Install from source

There are no prebuilt downloads yet. Requires Linux or macOS with Git 2.36+, Git LFS, GNU Make, `rustup`, a C/C++ toolchain, and Node 22.12+ with `npm`.

```sh
git clone https://github.com/JosephWest2/review_master.git
cd review_master
git lfs install --local
git lfs pull
make desktop-install
```

Add `rvw` to `PATH` (and your shell startup file), then check `rvw --version`:

| Platform | Add to `PATH` (Bash / Zsh) | Launch the app |
| --- | --- | --- |
| Linux | `export PATH="$HOME/.local/bin:$PATH"` | **Review Master** in your launcher, or `"$HOME/.local/lib/review-master/review-master"` |
| macOS | `export PATH="$HOME/Applications/bin:$PATH"` | **Review Master.app** in `~/Applications` |

See [Installing](docs/installing.md) for `fish`, custom `PREFIX`, browser-only builds, backups, and troubleshooting.

## Connect an agent

Optional for standalone exploration. Run `rvw install` once to register the local MCP server with **Codex**, **Claude Code**, **Antigravity**, and **Gemini CLI**, then restart your client (`--dry-run` previews; `rvw uninstall` removes). Then ask your agent to submit a review with a reading list, or to explain part of a repository in Review Master.

## Open a project

```sh
rvw .                   # open the current repository or directory
rvw . --compare HEAD    # compare a Git working tree with HEAD
rvw path/to/file:1      # open a file at line 1
```

Each command launches the app if it is not running (add `--browser` to use your browser). Press `?` for all commands and shortcuts, or see [Using Review Master](docs/using.md).

## Guides

- [Using Review Master](docs/using.md) — workflows, shortcuts, and settings
- [Installing](docs/installing.md) — install options, browser mode, stopping, backups, and troubleshooting
- [Precise indexes](docs/indexes.md) — type-aware navigation using each language's own analyzer
- [Your own CSS](docs/styling.md) — stable CSS variables and area selectors
- [Agents and CLI reference](docs/agents.md) — MCP tools, CLI commands, and Git hooks

## Contributing and design

Building, testing, and repository conventions are in [AGENTS.md](AGENTS.md#development). Architecture, requirements, security boundaries, performance budgets, decisions, and roadmap are indexed in [docs/README.md](docs/README.md).

## License

Copyright 2026 The Review Master Authors.

Licensed under the Apache License, Version 2.0. See [LICENSE](LICENSE).
