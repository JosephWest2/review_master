# Review Master

A fast, local-first tool for a human to review what coding agents did, and to explore code.

An agent finishes a large change (say 20 files and a few thousand lines). Over MCP or the command line it submits the two
commits to compare, plus a reading list: which files and lines matter most, and a short note on each.
You open the link, read the change in a diff viewer that has syntax highlighting and go-to-definition
with no checkout or build, check things off, and leave comments. The agent receives your decisions
and comments as you make them.

The other use is exploring. Run `rvw .` in any project directory, as you would open an editor
there, and look around with no diff and no agent involved. If you are new to a code base, ask the built-in assistant for a
tour, or where something is handled, and it takes you there. A diff is a layer you can turn on
against any other commit, and a review is one use of the same viewer.

It is a review tool, not an editor. Most of what makes an IDE heavy is there to support writing code
by hand. Review Master leaves that out and spends the budget on speed.

It works out of the box. There is no language to configure and no compiler or language server to
install: you can review Java on a machine with no JDK.

Two things sit beside the code review loop. Agents can work with the viewer: one you are already
talking to, or the built-in assistant, answers questions by taking you to the code. It
opens files at exact lines, lists places for you to click through, and leaves notes on the code. And code is only the first kind of review: the same loop is designed to
carry questions, decisions and, through plugins, things like images and 3D models.

## Status

**Being built.** The design is in the documents below, and the first usable version is tracked in
[issue #1](https://github.com/JosephWest2/review_master/issues/1), which lists the work in order.
Technology choices are marked *proposed* in [docs/decisions.md](docs/decisions.md) until a
measurement settles them.

## Trying the scaffold

On Linux or macOS with GNU Make, rustup and Node 22.12+ with npm, run `make build` at the
repository root. Run `target/release/rvw serve` to serve the client at <http://127.0.0.1:4810/>.
Stop it with `target/release/rvw stop`. The binary includes the client. See [AGENTS.md](AGENTS.md#development) for checks and layout.

## Documents

Start with the overview. It takes about ten minutes and links to everything else.

| Document | What it covers |
| --- | --- |
| [docs/overview.md](docs/overview.md) | The recommended architecture, the open decisions, performance budgets |
| [docs/review-model.md](docs/review-model.md) | Reviews, priorities and their rubric, blocking and non-blocking modes, comments, revisions |
| [docs/mcp-api.md](docs/mcp-api.md) | The agent interface: MCP tools and the equivalent `rvw` commands, with example payloads, and how feedback reaches agents |
| [docs/code-intelligence.md](docs/code-intelligence.md) | Reading git without a checkout, diffing, highlighting, go-to-definition in tiers |
| [docs/ui.md](docs/ui.md) | Layout, the code viewer, pointing and keys, search, commenting |
| [docs/zero-setup.md](docs/zero-setup.md) | What "works out of the box" means, and the default that removes each piece of setup |
| [docs/configuration.md](docs/configuration.md) | Settings: one registry, changed by asking an agent, through the CLI or MCP, or on a small settings page |
| [docs/assistant.md](docs/assistant.md) | Agents in the viewer: the tools any agent can call, location lists, tours, annotations, and the built-in assistant |
| [docs/voice.md](docs/voice.md) | Dictating comments and questions, and how speech providers are chosen |
| [docs/extensibility.md](docs/extensibility.md) | Kinds of review beyond code: questions, decisions, plugins |
| [docs/decisions.md](docs/decisions.md) | Each architecture decision: options, recommendation, what would change it |
| [docs/roadmap.md](docs/roadmap.md) | Spikes, milestones, open questions |

## The idea in one diagram

```mermaid
flowchart LR
    agent["Coding agent"] -->|"MCP or CLI: submit two commits + reading list"| daemon["Review Master daemon (Rust)"]
    daemon -->|"reads objects, never checks out"| repo[("Git repository")]
    daemon <-->|"HTTP + live events"| ui["Review UI"]
    human["You"] -->|"read, check off, comment"| ui
    daemon -->|"MCP or CLI: decisions and comments, as they happen"| agent
```

## Licence

Copyright 2026 The Review Master Authors.

Licensed under the Apache License, Version 2.0. See [LICENSE](LICENSE).
