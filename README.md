# Review Master

Review code with an agent, or explore a repository on your own. The desktop app and the
browser use the same viewer. Your reviews, comments and reading progress stay on your machine.

An agent submits a snapshot, an optional comparison and a reading list. Open its link to see
the suggested files and ranges in the author's order. Expand a note, follow a definition, or
switch to the explorer to see what the list left out. You can comment as you read. The agent
can follow the discussion, send a revision and wait for your answer.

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
own copy of `rvw`. Keep the app and that link together. On Linux, install `xdg-open` for browser
pairing. The desktop app needs Electron's system libraries and permission to create
user namespaces for the Chromium sandbox. This local build has no distribution signing
or automatic updates.

Keep Git 2.36 or newer on the PATH of whichever process starts the daemon. If only your
shell can find Git, run `rvw` there before launching the app. This starts the daemon and
prints help. The window pairs itself on launch. A second launch brings it to the front.
Highlighting and navigation need no compiler, project dependencies or language server.

### Connect an agent

You can skip this step to explore or use the CLI. For MCP, run `rvw install` once.
It registers the local MCP server with the supported clients it finds and opens a
browser for pairing. Restart the clients to pick up the change. Use
`rvw install --dry-run` to preview the edits, or `rvw uninstall` to remove the entries.
The [setup guide](docs/zero-setup.md#installation-and-browser-pairing-proposed) lists the
files for Codex, Claude Code, Antigravity and Gemini CLI. If you manage those files with
a dotfile manager, keep the entries in its source too.

Ask an agent to submit the change with a short reading list, explain why each range matters
and wait for feedback. An agent can also show a location, create a guided tour or leave
annotations in the open viewer. The [agent reference](docs/mcp-api.md) covers MCP and the
equivalent commands.

## Try it

With the desktop app open, run `rvw .` inside a project. Try these commands in this checkout.

```sh
rvw README.md:1
rvw . --compare HEAD
rvw . --at HEAD --compare HEAD~1
```

The first opens a file at line 1. The second compares the working tree with the current
commit. The third compares the last commit with its parent. A plain directory opens too.
Use `rvw open --browser` to pair a browser or open the queue there.

To try instant documentation on this project's own code, run
`rvw client/src/viewer/render.ts`. Press `Ctrl-F`, search for `hover(rows`, press
`Enter`, then `Escape`. Point at `hover` in the call. Its card shows the comment
from `hover.ts`. Press `v` to peek and `Escape` to close the peek. Press `g` to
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
  Press `g` to follow the name, `v` to peek and `w` for uses. Press `Alt-Left` to go back.
  Uncertain names preview up to five choices. Press `g` for the full ranked list.
  To add exact symbol links and documentation for a commit, run
  `rvw index attach HEAD /path/to/index.scip` with a prebuilt export from that commit.
  See [how attachments work](docs/code-intelligence.md#tier-1-a-precise-index).
- Press `x` to check off the current reading item and advance. The eye hides or shows read items.
- For Markdown, choose **Source** to comment. Point at a line or select text, press `c`,
  type a comment and post with `Ctrl-Enter`. An agent can reply while you keep reading.
- In **Summary**, choose **Make informational** to let the agent continue or **Make
  blocking** to ask it to wait. You can also ask the agent to change the
  [mode](docs/mcp-api.md#amend_review). The offered answers stay the same.
- Choose an answer from the review. You have a short time to undo. Expand **Resolved** in the launcher
  to reopen a review and use **Revision** to read an earlier submission.

Closing the window leaves the local daemon running. Use `rvw stop` to stop it.
For a browser-only build, `make build` produces `target/release/rvw` with the client embedded.
See [development and tests](AGENTS.md#development) and the
[measured performance and limitations](docs/measurements.md).

The current scope is code review and exploration. The built-in assistant and dictation are
[future work](docs/roadmap.md). You can use your existing coding agent today.

## Documents

The overview links the working viewer to the longer-term design. The roadmap separates them.

| Document | What it covers |
| --- | --- |
| [docs/overview.md](docs/overview.md) | Architecture, scope and performance budgets |
| [docs/measurements.md](docs/measurements.md) | Results on Git and Rust, methods and budgets missed |
| [docs/review-model.md](docs/review-model.md) | Reviews, reading lists and sections, blocking and non-blocking modes, comments, revisions |
| [docs/mcp-api.md](docs/mcp-api.md) | MCP tools and the equivalent `rvw` commands, with example payloads, and how feedback reaches agents |
| [docs/code-intelligence.md](docs/code-intelligence.md) | Reading git without a checkout, diffing, highlighting, go-to-definition in tiers |
| [docs/ui.md](docs/ui.md) | Layout, the code viewer, pointing and keys, search, commenting |
| [docs/zero-setup.md](docs/zero-setup.md) | What "works out of the box" means, and the default that removes each piece of setup |
| [docs/configuration.md](docs/configuration.md) | Settings, history and undo through the CLI and viewer, and the agent settings tools |
| [docs/assistant.md](docs/assistant.md) | Agent tools for location lists, tours and annotations, and the planned assistant |
| [docs/voice.md](docs/voice.md) | Dictating comments and questions, and how speech providers are chosen |
| [docs/extensibility.md](docs/extensibility.md) | How the review store and the code snapshot layer fit together |
| [docs/decisions.md](docs/decisions.md) | Architecture decisions, alternatives and open questions |
| [docs/roadmap.md](docs/roadmap.md) | Current features, original milestones and open questions |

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
