# Review Master

Review code with an agent, or explore a repository on your own. The desktop app and the
browser use the same viewer. Your reviews, comments and reading progress stay on your machine.

An agent submits a snapshot, an optional comparison and a reading list. Open its link to see
the suggested files and ranges in the author's order. Expand a note, follow a definition, or
switch to the explorer to see what the list left out. You can comment as you read. The agent
can follow the discussion, send a revision and wait for your answer.

![An agent submits a change. The reader follows a name to the code behind it, finds that a customer could pay twice and asks on the line. The agent answers and sends a fix, and the reader approves it.](docs/demo/film.webp)

| A note on each place | Questions on the line | What changed since |
| --- | --- | --- |
| ![The reading list, the changed code and the agent's note](docs/demo/reading-list.webp) | ![A comment with the agent's answer over the code](docs/demo/answer.webp) | ![The lines that changed since the reader's comment](docs/demo/changes.webp) |

## Install from source

Build on Linux or macOS with Git 2.36 or newer, Git LFS, GNU Make, rustup, a C/C++ build
toolchain and Node 22.12 or newer with npm. The repository pins Rust 1.95.0. From the root
of this checkout, fetch the image assets and install the desktop app and `rvw` together.

```sh
git lfs install --local
git lfs pull
make desktop-install
```

Run the line for your platform in Bash or Zsh, then check `rvw --version`. Add the same
line to your shell's startup file to keep the command available in new terminals.

| Platform | Add the command to PATH | Start the app |
| --- | --- | --- |
| Linux | `export PATH="$HOME/.local/bin:$PATH"` | Choose **Review Master** in the launcher or run `"$HOME/.local/lib/review-master/review-master"` |
| macOS | `export PATH="$HOME/Applications/bin:$PATH"` | Open **Review Master.app** in your personal Applications folder |

In fish, use `fish_add_path "$HOME/.local/bin"` on Linux or
`fish_add_path "$HOME/Applications/bin"` on macOS.

You can set `PREFIX` when running Make. Its `bin` directory contains a link to the app's
own copy of `rvw`. Keep the app and that link together. On Linux, a browser instead of the app
needs `xdg-open`. The desktop app needs Electron's system libraries and permission to create
user namespaces for the Chromium sandbox. This local build has no distribution signing
or automatic updates.

Keep Git 2.36 or newer on the PATH of whichever process starts the daemon. If only your
shell can find Git, run `rvw` there before launching the app. This starts the daemon and
prints help. The window pairs itself on launch. A second launch brings it to the front.
Highlighting and navigation need no compiler, project dependencies or language server.

### Connect an agent

You can skip this step to explore or use the CLI. For MCP, run `rvw install` once.
It registers the local MCP server with the supported clients it finds. Restart the clients
to pick up the change. Use `rvw install --dry-run` to preview the edits, or `rvw uninstall` to remove
the entries. The preview names each file it would change for Codex, Claude Code, Antigravity and
Gemini CLI. If you manage those files with a dotfile manager, keep the entries in its
source too.

Ask an agent to submit the change with a short reading list, explain why each range matters
and wait for feedback. An agent can also show a location, explain a code base with a
reading list or leave annotations in the open viewer. The [agent reference](docs/agents.md) says which operations
MCP and the command line offer.

## Try it

With the desktop app open, run `rvw .` inside a project. Try these commands in this checkout.

```sh
rvw README.md:1
rvw . --compare HEAD
rvw . --at HEAD --compare HEAD~1
```

The first opens a file at line 1. The second compares the working tree with the current
commit. The third compares the last commit with its parent. A plain directory opens too.
Each starts the desktop app if it does not run. Use `rvw open --browser` to pair a browser and
open the queue there.

To try instant documentation on this project's own code, run
`rvw client/src/viewer/render.ts`. Press `Ctrl-F`, search for `hover(rows`, press
`Enter`, then `Escape`. Point at `hover` in the call. Its card shows the comment
from `hover.ts`. Press `v` to open it in the second pane and `q` to close that. Press `g` to
follow the name to its declaration and `Alt-Left` to go back.
On macOS use Command in place of Ctrl.

To try a review yourself, submit the current commit from this checkout.

```sh
rvw --session walkthrough submit --head HEAD --items '[{"section":"Start here","path":"README.md","note":"Check the setup steps."}]'
```

Run `rvw open rv_1`, replacing `rv_1` with the returned `review_id`. You can also open
the returned `url` in a paired browser.

- Select a reading-list item to see the marked range with context above it. For a long
  range the reader keeps the first line in view.
- Press `Ctrl-P` to find a file, `Ctrl-F` to search it and `Ctrl-Shift-F` to search the snapshot.
- Point at a resolved name to see its signature and any documentation attached to its
  definition. The card appears beside the source or above it in a narrow pane.
  Press `g` to follow the name, `v` to open it beside the code and `w` for uses. Press `Alt-Left` to go back.
  Ambiguous matches open a ranked list.
- Press `x` to check off the current reading item and advance. The eye hides or shows read items.
- For Markdown, choose **Source** to comment. Point at a line or select text, press `c`,
  type a comment and post with `Ctrl-Enter`. An agent can reply while you keep reading.
- In **Summary**, choose **Make non-blocking** to let the agent continue or **Make
  blocking** to ask it to wait. You can also ask the agent to change the
  [mode](docs/agents.md#which-operations-are-where). The offered answers stay the same.
- **Respond** with one of the offered answers, a comment, both or neither. You have a short time to undo.
  Expand **Resolved** in the launcher to reopen a review and use **Revision** to read an earlier submission.

Closing the window leaves the local daemon running. Use `rvw stop` to stop it.
For a browser-only build, `make build` produces `target/release/rvw` with the client embedded. Use it
with `--browser`, or turn on **Use a browser instead of the app**.
See [development and tests](AGENTS.md#development) and the
[performance budgets](docs/budgets.md).

The current scope is code review and exploration. The built-in assistant and dictation are
[future work](docs/roadmap.md). You can use your existing coding agent today.

## Documents

For what is built, the code and its tests are the source of truth. The documents hold what the
code cannot say; [docs/README.md](docs/README.md) maps them.

| Document | What it covers |
| --- | --- |
| [docs/overview.md](docs/overview.md) | What it is, its priorities, scope and the ideas it rests on |
| [docs/using.md](docs/using.md) | What a person can do today |
| [docs/agents.md](docs/agents.md) | Which operations MCP and `rvw` offer, and the limits an agent can hit |
| [docs/requirements.md](docs/requirements.md) | Requirements a change must keep |
| [docs/security.md](docs/security.md) | Trust boundaries and the code that enforces each |
| [docs/budgets.md](docs/budgets.md) | Performance budgets with their latest numbers |
| [docs/roadmap.md](docs/roadmap.md) | What is next and the open questions |
| [docs/planned.md](docs/planned.md) | What is decided about work not yet built |
| [docs/decisions/](docs/decisions/README.md) | Decisions D1–D35, with status, reasons and alternatives |

## The idea in one diagram

```mermaid
flowchart LR
    agent["Coding agent"] -->|"Submit snapshot + reading list over MCP or CLI"| daemon["Review Master daemon (Rust)"]
    daemon -->|"reads objects, never checks out"| repo[("Git repository")]
    daemon <-->|"HTTP + live events"| ui["Review UI"]
    human["You"] -->|"read, check off, comment"| ui
    daemon -->|"Live feedback over MCP or CLI"| agent
```

## Licence

Copyright 2026 The Review Master Authors.

Licensed under the Apache License, Version 2.0. See [LICENSE](LICENSE).
