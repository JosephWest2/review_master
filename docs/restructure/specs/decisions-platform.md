# Spec: docs/decisions/platform.md

Purpose: how the application is built: shell, viewer, daemon, feedback delivery, highlighting, repository reads. Projected lines: ~90 (6 entries × ~14 + 4).

## D1: Application shell
- Decision: Electron, as a thin window around the web client the daemon serves; part of the MVP; the client also opens in a paired browser on the same machine. Type: decision. Source: decisions.md:58-61.
- Status: Accepted 2026-12-12.
- Why not a browser window (owner, from daily use): an app-mode window belongs to the browser and closes with it; it is hard to find in the window switcher; the tool has one window and a launcher, not tabs; a page cannot bring an existing window forward, so links from chat open new tabs. Type: reason. Source: decisions.md:63-79.
- Requirement kept from the shell list: the shell has no UI of its own and nothing in the client depends on it, so everything also works in a browser. Type: requirement. Source: decisions.md:89-90.
- Cost accepted: the cost falls on the project (download size, memory, Chromium fixes only via release, per-platform packaging and signing), not on the person installing. Type: reason. Source: decisions.md:81-85.
- What would change it: the client in Electron missing the scroll, open or cold-link budgets; the native option is reconsidered. Source: decisions.md:101-102.
- Alternatives: browser tab or app-mode window (reasons above); Tauri (system webview, WebKitGTK slower and inconsistent on Linux); native Rust GUI (viewer, selection, comments and accessibility all by hand; pre-1.0). Source: decisions.md:51-56.

## D2: Code viewer
- Decision: a custom virtualized read-only renderer over rows from the daemon; framework SolidJS. Type: decision. Source: decisions.md:119-124, 139-140.
- Status: Accepted 2026-12-12.
- Why: no text cursor (D15), solid code with boxes over it (D24), tokens and rows paged from the daemon, one row model for unified and split; an editor core wants the whole document client-side and brings an unused cursor model. SolidJS is lowest-stakes because the viewer does not depend on it. Type: reason. Source: decisions.md:119-124, 139-140.
- What it must build an editor would give: link the renderer list in requirements.md (roadmap.md:98-116), do not restate. Type: requirement. Source: decisions.md:130-133.
- What would change it: the renderer missing the scroll and pointer budgets with all of that built; fallback is read-only CodeMirror 6 with removed lines interleaved. Source: decisions.md:135-137.
- Alternatives: CodeMirror 6 (mature, but two-side numbers and split built on top; more than needed); an existing diff component (highlights with its own engine, so the daemon's tokens are not drawn); Monaco (large, built for editing). Source: decisions.md:112-117.

## D5: One Rust daemon
- Decision: one long-running Rust process per user holds all state and serves MCP, the HTTP API and the web client; the CLI and MCP stdio shim are the same binary. Type: decision. Source: decisions.md:226-227.
- Status: Accepted as built (crates/rvw, crates/server; SQLite store crates/core/src/schema.sql).
- Why one process: several agents and windows share reviews, caches and events; one owner of the database and caches avoids coordination. Why Rust: parsing, diffing and indexing are hot paths; tree-sitter is native; one binary installs easily. Type: reason. Source: decisions.md:229-233.
- What would change it: none stated; write "nothing foreseen".
- Alternative: Node or Bun with native addons: faster to start, but hot paths behind a foreign-function boundary and a runtime to install. Source: decisions.md:235-236.
- Writer note: drop "gitoxide is native to it" as a reason for reads; see D9.

## D6: Feedback delivery
- Decision: an append-only event log that agents long-poll with a cursor through `wait_for_feedback` (and `rvw wait`). Type: decision. Source: decisions.md:242-243.
- Status: Accepted as built; a callback URL for orchestrators is not built.
- Why long polling: an agent acts only when a tool call returns; server-initiated MCP messages are handled unevenly across clients; a waiting call is the one mechanism every client supports and behaves like push. Type: reason. Source: decisions.md:245-248.
- Cost: an agent looping on the wait spends a model turn each time it times out; the wait length is set by the daemon because clients have time limits. Type: reason. Source: decisions.md:250-252, 741-742.
- What would change it: measured tokens per hour of waiting and time to deliver feedback per client and transport; either alternative could become the default for long waits. Source: decisions.md:259-264.
- Alternatives: push via server-initiated messages (uneven client support); the MCP tasks extension where clients support it (to measure); a background `rvw wait` for clients with background tasks (to measure). Source: decisions.md:245-247, 259-261.

## D7: Where highlighting happens
- Decision: in the daemon, with tree-sitter, reusing the parse navigation needs; tokens are sent to the client. Markdown follows the same rule: parsed in the daemon, drawn by the client. Type: decision. Source: decisions.md:270, 282-283.
- Status: Accepted as built (crates/intelligence/src/highlight.rs; token cache in crates/server/src/viewer/rows.rs).
- Why: one parser, one set of grammars, one cache; a smaller client; native parsing is faster and reused across reviews. Mermaid diagrams are laid out by the client in a sandboxed frame when they come into view, keeping diagram layout out of the daemon and out of startup. Type: reason. Source: decisions.md:272-274, 284-286.
- Cost: tokens travel to the client; quality depends on each language's queries. Source: decisions.md:276-277.
- What would change it: none stated; write "nothing foreseen".
- Alternative: client-side highlighting (Shiki, TextMate grammars): often nicer out of the box, but a second parser and a larger client. Source: decisions.md:279-280.

## D9: Reading repositories
- Decision as built: the installed Git binary does the repository reads: revisions, merge bases, raw objects (batched through `cat-file --batch`), index entries, attributes, ignore rules, and pin ref updates. gitoxide crates decode commits and trees, hash and encode objects, and compute diffs. A working revision pins the checkout commit and stores other captured content outside the repository; no commit is created. Type: decision. Source: decisions.md:324-329; crates/git/src/repository.rs, crates/git/src/command.rs, crates/git/Cargo.toml.
- Status: Accepted as built.
- Why: Git is complete and correct for every repository format; one batched process avoids a process per read; the reader can stop a stalled operation even during pack decompression. Type: reason. Source: decisions.md:302, 324-326.
- Requirement: every Git call runs hardened, with nothing a repository's configuration names allowed to run (link security.md, do not restate). Source: decisions.md:318-322.
- What would change it: none stated; write "nothing foreseen" (or the writer omits the field).
- Alternatives: gitoxide for all reads with Git as fallback (the original recommendation; incomplete for reftable, partial clones and SHA-256 at the time); libgit2 (C dependency, handle hard to share across threads). Source: decisions.md:298-306, 308-316.

## Considered and left out
- decisions.md:87-99 the shell's behaviour list (pairing, one window, sandbox, `rvw` inside, signed installers later): built behaviour in desktop/main.cjs and desktop tests; sandbox rule handed to security.md; signed installers are roadmap.md's.
- decisions.md:104-106 state of Tauri and GPUI at the time: history.
- decisions.md:126-128 word comparison on paired lines: mechanism, crates/git/src/diff/words.rs.
- decisions.md:130-134 what the renderer must build: duplicate of roadmap.md:98-116 (kept by requirements.md); linked.
- decisions.md:151-154: see reading spec (D3).
- decisions.md:252-257 vendor timeout figures as reported: history, unchecked; 45 s default handed to agents.md.
- decisions.md:308-317 gitoxide known-gaps table: described gitoxide as reader, which it is not; history.
- decisions.md:318-323 hardening detail list: mechanism in crates/git/src/command.rs; the requirement goes to security.md.
- ui.md:678-689 why a custom viewer: duplicate of D2.

## Handoffs
- security.md: every Git call is hardened: no hooks, filters, external diff or text conversion, pager, prompts or fetching of missing objects; system and global configuration ignored where they could name a program. It is the primary reader, not a fallback. Type: requirement. Source: decisions.md:318-322; crates/git/src/command.rs.
- security.md: the desktop page runs sandboxed with context isolation and no Node integration, shows only the daemon's origin, and opens other origins in the system browser. Type: requirement. Source: decisions.md:95-96.
- agents.md (limits): a feedback wait holds up to 45 seconds by default (`server.wait_ms`). Type: limit. Source: decisions.md:256-257; crates/server/src/settings/registry.rs.
- planned.md: a callback URL for orchestrators (D6). Type: unbuilt. Source: decisions.md:243.
