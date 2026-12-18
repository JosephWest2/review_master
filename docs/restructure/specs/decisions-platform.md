# Spec: docs/decisions/platform.md

Purpose: how the application is built: shell, viewer, daemon, feedback delivery, highlighting, repository reads. Each entry has only the five fields: Decision / Status / Why / What would change it / Alternatives. Projected lines: ~94 (6 entries × ~15 with blanks + 4).

## D1: Application shell
- Decision: Electron, as a thin window around the web client the daemon serves; the client also opens in a paired browser on the same machine. Type: decision. Source: decisions.md:58-61.
- Status: Accepted 2026-12-12.
- Why (owner, from daily use): an app-mode browser window closes with the browser, is hard to find in the window switcher, and cannot be brought forward, so links from chat open new tabs; the tool has one window and a launcher, not tabs. Electron's costs (download size, memory, packaging) fall on the project, not the person installing. Type: reason. Source: decisions.md:63-85.
- What would change it: the client in Electron missing the scroll, open or cold-link budgets (link `budgets.md`); the native option is reconsidered. Source: decisions.md:101-102.
- Alternatives: browser tab or app-mode window (above); Tauri (system webview, WebKitGTK slower and inconsistent on Linux); native Rust GUI (viewer, selection, comments and accessibility all by hand). Source: decisions.md:51-56.

## D2: Code viewer
- Decision: a custom virtualized read-only renderer over rows from the daemon; framework SolidJS. Type: decision. Source: decisions.md:119-124, 139-140.
- Status: Accepted 2026-12-12.
- Why: no text cursor (D15), solid code with boxes over it (D24), tokens and rows paged from the daemon, one row model for unified and split; an editor core wants the whole document client-side and brings an unused cursor model. SolidJS is lowest-stakes because the viewer does not depend on it. Type: reason. Source: decisions.md:119-124, 139-140.
- What would change it: the renderer missing the scroll and pointer budgets with the renderer list in `requirements.md` built (link, do not restate); the fallback is read-only CodeMirror 6 with removed lines interleaved. Source: decisions.md:130-137.
- Alternatives: CodeMirror 6 (two-side numbers and split built on top; more than needed); an existing diff component (its own highlighting, so the daemon's tokens are not drawn); Monaco (large, built for editing). Source: decisions.md:112-117.

## D5: One Rust daemon
- Decision: one long-running Rust process per user holds all state and serves MCP, the HTTP API and the web client; the CLI and MCP stdio shim are the same binary. Type: decision. Source: decisions.md:226-227.
- Status: Accepted as built.
- Why one process: several agents and windows share reviews, caches and events; one owner of the database and caches avoids coordination. Why Rust: parsing, diffing and indexing are hot paths; tree-sitter is native; one binary installs easily. Type: reason. Source: decisions.md:229-233.
- What would change it: nothing foreseen.
- Alternative: Node or Bun with native addons: hot paths behind a foreign-function boundary and a runtime to install. Source: decisions.md:235-236.
- Writer note: drop "gitoxide is native to it" as a reason; see D9.

## D6: Feedback delivery
- Decision: an append-only event log that agents long-poll with a cursor through `wait_for_feedback` (and `rvw wait`). Type: decision. Source: decisions.md:242-243.
- Status: Accepted as built; a callback URL for orchestrators is not built.
- Why: an agent acts only when a tool call returns; server-initiated MCP messages are handled unevenly across clients; a waiting call is the one mechanism every client supports and behaves like push. Type: reason. Source: decisions.md:245-248.
- What would change it: measured tokens per hour of waiting (each timeout costs a model turn) and time to deliver feedback per client and transport; either alternative below could become the default for long waits. Source: decisions.md:250-252, 259-264.
- Alternatives: push via server-initiated messages (uneven client support); the MCP tasks extension where clients support it (to measure); a background `rvw wait` for clients with background tasks (to measure). Source: decisions.md:245-247, 259-261.

## D7: Where highlighting happens
- Decision: in the daemon, with tree-sitter, reusing the parse navigation needs; tokens are sent to the client. Markdown is parsed in the daemon and drawn by the client; Mermaid diagrams are laid out by the client in a sandboxed frame when they come into view. Type: decision. Source: decisions.md:270, 282-286.
- Status: Accepted as built.
- Why: one parser, one set of grammars, one cache; a smaller client; native parsing is faster and reused across reviews; diagram layout stays out of the daemon and out of startup. Type: reason. Source: decisions.md:272-274, 284-286.
- What would change it: nothing foreseen.
- Alternative: client-side highlighting (Shiki, TextMate grammars): often nicer out of the box, but a second parser and a larger client. Source: decisions.md:279-280.

## D9: Reading repositories
- Decision: Git does revisions, merge bases, objects, the index, attributes, ignore rules and the pin refs; the daemon reads working-tree files itself; gitoxide crates (gix-hash, gix-object, gix-imara-diff) decode, hash and diff; every Git call runs hardened (security.md). Type: decision. Source: decisions.md:318-329; crates/git/src/repository.rs, crates/git/src/repository/worktree.rs, crates/git/src/command.rs, crates/git/Cargo.toml.
- Status: Accepted as built, 2026-12-17.
- Why: Git is complete and correct for every repository format; one batched process avoids a process per read; the reader can stop a stalled operation even during pack decompression. Reading the working tree through Git could run a configured clean filter, so the daemon opens those files itself without following symlinks. Type: reason. Source: decisions.md:302, 324-326; crates/git/src/repository/worktree.rs:1-2.
- What would change it: nothing foreseen.
- Alternatives: gitoxide for all reads with Git as a fallback (incomplete for reftable, partial clones and SHA-256 when compared); libgit2 (C dependency, handle hard to share across threads). Source: decisions.md:298-316.

## Considered and left out
- Fields outside the five, folded or dropped: D1 requirement (shell has no UI of its own, everything also works in a browser), cost (folded into Why) and measured evidence (`budgets.md` holds it); D2 renderer-list requirement (in `requirements.md`, linked) and evidence (`budgets.md`); D6 cost (folded into What would change it); D7 cost (tokens travel, quality depends on queries); D9 hardening requirement (folded into Decision; `security.md` 11 states it).
- decisions.md:87-99 the shell's behaviour list (pairing, one window, sandbox, `rvw` inside, signed installers later): built behaviour in desktop/main.cjs and desktop tests; sandbox rule carried by security.md 25; signed installers are roadmap.md's.
- decisions.md:104-106 state of Tauri and GPUI at the time: history.
- decisions.md:126-128 word comparison on paired lines: mechanism, crates/git/src/diff/words.rs.
- decisions.md:130-134 what the renderer must build: kept by requirements.md; linked.
- decisions.md:151-154: see reading spec (D3).
- decisions.md:252-257 vendor timeout figures as reported: unchecked; the 45 s default is the `server.wait_ms` setting, which agents.md item 34 names.
- decisions.md:308-317 gitoxide known-gaps table: described gitoxide as the reader, which it is not.
- decisions.md:318-323 hardening detail list: mechanism in crates/git/src/command.rs; the requirement is security.md 11.
- decisions.md:327-329 a working revision pins the checkout commit and stores other captured content outside the repository: code (crates/git).
- ui.md:678-689 why a custom viewer: duplicate of D2.

Handoffs: merged into the target specs.
