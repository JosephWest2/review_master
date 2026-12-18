# Page spec: docs/agents.md

## 1. Purpose and size

Purpose: for an agent (or a person writing one), which operations are reachable through MCP and
through `rvw`, the rules that hold across several tools, and the limits a caller can hit. Field
lists, result shapes and examples are left to `--schema`, `rvw help` and `POST /api/schema`.

Projected: about 135 lines (intro 6, operations table 38, rules 62, limits 24, headings 5).
45 items (1-42 plus 9a, 9b; handoffs split to 19 lines). Well under the layout's ~180; no split argued.

Replaces `docs/mcp-api.md` and `docs/viewer-api.md` (the latter has no successor: it is the web
client's contract, which the code states). **`AGENTS.md:173-174` must change** from "list any new
operation in the table in `docs/mcp-api.md`" to `docs/agents.md`. Inbound links to
`mcp-api.md#…`, `configuration.md#the-mcp-tools`, `#the-commands`,
`#what-agents-are-told-is-configuration-too` and `viewer-api.md` need redirecting (lead's link pass).

All sources are at b7d8fa01.

## 2. Sections and items

### Intro (no heading)

1. Two interfaces of equal standing reach the same operations in the daemon: MCP tools (stdio
   shim `rvw mcp`) and the `rvw` command; neither is a fallback. Link the parity rule in
   `AGENTS.md` ("The design"), do not restate it. — product — mcp-api.md:1-13, 14-19
2. The current contract of any operation comes from `rvw <command> --schema` (offline), `rvw help`,
   or `POST /api/schema`; `rvw guidance show [--repo]` prints exactly what an agent is told
   (instructions, tool descriptions, guidelines). — product — mcp-api.md:9-12, 1132-1136; configuration.md:107-119 (row `guidance show`)
3. Why an agent may prefer the command: costs no context until used, works in any shell, script or
   hook, `rvw wait` runs outside client tool-call time limits. One sentence. — reason — mcp-api.md:1119-1131

### Which operations are where

4. Table, one row per operation, columns Operation | MCP tool | Command. Built rows only (present
   tense = built). Rows, checked against `crates/server/src/operations.rs` (`OPERATIONS`,
   `Operation::mcp`) and `crates/rvw/src/main.rs` (`cli`, `run`): — requirement (AGENTS.md keeps this table) — mcp-api.md:1228-1254, 148-182; configuration.md:107-128
   - Read guidelines: `get_guidelines` / `rvw guidelines`
   - Submit a review: `submit_review` / `rvw submit`
   - Change mode, title, summary or items of a pending review: `amend_review` / `rvw amend`
   - Send a revision: `submit_revision` / `rvw revise`
   - Read a revision and the current summary: `get_review` / `rvw status`
   - Wait for feedback: `wait_for_feedback` / `rvw wait`
   - Withdraw: `withdraw_review` / `rvw withdraw`
   - Record a choice, close, or both: `record_review_decision` / `rvw decide`
   - List reviews and available threads, or the inbox across repositories: `list_reviews` / `rvw list`
   - Start a published discussion: `start_thread` / `rvw thread start`
   - Reply, claim, release, address, decline, resolve, reopen: `reply_to_thread` / `rvw reply`
   - Add to a review or repository list: `add_items` / `rvw add-items`
   - Write, read, remove the repository list: `set_reading_list`, `get_reading_list`, `remove_reading_list` / `rvw reading-list set|get|remove`
   - Viewer: `get_context`, `show`, `annotate` / `rvw context`, `rvw show`, `rvw annotate`
   - Find settings: `find_settings` / `rvw config search`
   - Change or unset settings in one batch: `change_settings` / `rvw config set`
   - Get one setting, list settings, unset one: no MCP tool (use `find_settings` with `keys` or
     `modified`, and `change_settings` with the value omitted) / `rvw config get`, `list`, `unset`
   - Settings schema, log, undo; `guidance show`: no / `rvw config schema|log|undo`, `rvw guidance show`
   - The gate: no, run by a hook or script / `rvw gate`
   - Open a path for exploration: no / `rvw <path>[:line] [--at] [--compare] [--browser]`
   - Install, uninstall, browser sessions and revoke, serve, stop, open, the MCP shim: no, done by a
     person or a script / `rvw install|uninstall [--dry-run]`, `rvw sessions [--history]`,
     `rvw sessions revoke <id|all>`, `rvw serve`, `rvw stop`, `rvw open [--browser] [review]`, `rvw mcp`
5. One sentence under the table: both interfaces and `POST /api/<name>` are generated from the one
   operation table in `crates/server/src/operations.rs`; HTTP reaches every operation, including
   command-only ones; `crates/rvw/tests/lifecycle/review.rs:1365-1379` checks the MCP tool list
   against it. A new operation goes in that table and in this one. — requirement (AGENTS.md) — mcp-api.md:1253

**Where the old table (mcp-api.md:1228-1252, 1194-1226) is wrong against the code:**
- Settings row (1243) lists "search, get, list, set and unset" against `find_settings`,
  `change_settings`. `get_setting`, `list_settings` and `unset_setting` are separate operations
  that `Operation::mcp` excludes (operations.rs:284-296); MCP reaches their effect only through
  the two tools. New table splits the row (item 4).
- Command table (1197-1199) marks `rvw uninstall`, `rvw sessions [--history]` and
  `rvw sessions revoke` as proposed. All three are built (main.rs:171-179, 206-210, 507-530).
- Moved, not wrong: the rows labelled Planned (1246, 1248, 1249; command rows 1222, 1225) name
  `rvw code`, `rvw index attach`, `rvw assistant connect`, none in `cli()`. They go to planned.md
  (H7) so the table holds only what is built.
- The table has no row for the HTTP route; `/api/<name>` serves gate and the settings commands too
  (api.rs:346-362). Covered by item 5.
- Not a table error but the adjacent rule: the key list at 28-30 omits `withdraw_review` (line 805
  covers it later) and, unless "changes to reading lists" is read to include it, review-scoped
  `add_items`. Item 8 lists every operation with `key` (operations.rs:150-176).
- A hidden `rvw desktop` launcher command exists (main.rs:180, 532); internal, kept out of the table.

### Rules across tools

Callers and sessions
6. A session is a self-declared name for cooperation; the agent token authenticates. Use one stable
   name so claims and keys survive reconnects and moving between MCP and the CLI. Precedence:
   `--session`, then `RVW_SESSION` (empty ignored), then `caller` in the arguments. — requirement — mcp-api.md:87-98, 797-808
7. Actionable waits skip the caller's own actions. On a wait, `session` names the session being
   watched, not the caller. Settings commands run from the CLI without a session are recorded as
   `command_line`. — requirement — mcp-api.md:94-98, 590-599; configuration.md:68-73

Retries and state
8. Calls that create or change something take an optional `key`: submit, amend, revise, withdraw,
   decide, start_thread, reply, add_items, set and remove reading list. Same key and content returns
   the first result; same key with different content is refused; keys are per session and per tool;
   a failed call leaves its key free; after a review is removed a retry reports the removal rather
   than recreating it. Without a key each call runs anew. — requirement — mcp-api.md:28-30, 797-808
9. State is the truth, events are notifications: the later event wins and `get_review` always
   returns current state. A failed call leaves everything it touched unchanged. — requirement — mcp-api.md:31-34, 457-459, 779-786; review-model.md:744-747
9a. A call that names a `revision` (amend, decide, `add_items`, `start_thread` on a review) needs the
   latest one; an older revision, a withdrawn or closed review, or a list replaced meanwhile fails as
   stale (409) and changes nothing. — requirement — mcp-api.md:426-429, 438-439, 476-477, 483-486, 720-722
9b. Repository policy can require a blocking review for the repository or for paths a revision
   touches; a request for `non_blocking` is then overridden on submit and revise and refused on
   amend. The reason lives on requirements.md. — requirement — mcp-api.md:255, 430-433; review-model.md:283-287
10. The cursor: pass back the one from your last wait. It holds a position per review (and per
   repository), so a review it has not seen starts from its beginning, the first wait needs none,
   repeating a cursor replays the same events, and it survives a daemon restart and never expires.
   Reason to keep: a single global position loses events when the set of watched reviews changes. — requirement + reason — mcp-api.md:611-631

Paths and revisions
11. MCP and HTTP need absolute paths; the CLI resolves relative ones from its directory. A directory
   inside a working tree selects its canonical root; file targets are relative to it. Linked
   worktrees have separate reviews, lists and gates. — requirement — mcp-api.md:138-142
12. A plain directory supports exploration lists, standalone threads and repository waits;
   submissions, review listings, guidelines and the gate need a working tree. Missing directories,
   the filesystem root and the home directory are refused. — requirement — mcp-api.md:142-147
13. The daemon never fetches: a shallow clone or missing object needs a complete local copy. Revision
   names starting with a dash, revision sets and path expressions are refused. — requirement — mcp-api.md:320-321

Locations (shared by items, anchors, show, annotate, get_context)
14. Lines are one-based and inclusive; columns are one-based Unicode scalar positions, a tab is one.
   A `get_context` selection ends at an exclusive caret, explicit ranges are inclusive; the column
   after a line's text stands for its whole ending, CRLF included. — requirement — mcp-api.md:322-333, 711-712, 836-845
15. The daemon quotes the saved source, not the caller's text. `show` and `annotate` match a quote
   with CRLF and LF alike, may move the start to a unique match nearby, and report each place as
   `found`, `corrected` or `unverified`; unverified places cannot be opened. — requirement — mcp-api.md:959-972

What stays with the reader
16. Drafts, individual check-offs, held comments and answers still in the undo window stay private;
   agents see published comments and delivered answers. Reading (`get_review`, `list_reviews`)
   leaves activity markers, cursors and claim deadlines alone. — requirement — mcp-api.md:381-383, 402-411, 1319-1331
17. An agent may record the reader's decision or resolve and reopen threads at their request. Only
   the reader removes the reader's own list additions; an agent's explicit `items` replace agent
   items and keep the reader's. — requirement — mcp-api.md:92-94, 470-477, 510-520

Feedback
18. Feedback arrives by waiting (the usual way for a blocking review) or by picking up later with
   `list_reviews` and `open_threads` (non-blocking work, and comments made with no review). For long
   waits run `rvw wait` in the background. — requirement — mcp-api.md:1000-1022, 1023-1036
19. Plain tool calls only: nothing depends on server notifications, sampling, tasks or input
   requests, because client support varies. — requirement + reason — mcp-api.md:35-37, 454-456

What agents are told
20. The server instructions, tool descriptions, CLI help, guidelines, warning wording and option
   sets are settings with defaults (`guidance.*`, `options.*`); names, fields and events are fixed.
   Link D19 and D17; do not restate. — requirement — mcp-api.md:38-41; configuration.md:270-276, 319-329, 408-412
21. Changed instructions and tool descriptions reach clients that connect afterwards; changed
   guidelines are seen at once. — requirement — configuration.md:396-400
22. Repository guidance and option sets reach an agent only in the marked `repository` section of
   `get_guidelines` and receipts. One line plus link to security.md (handoff H1a), which owns the reason. — requirement — configuration.md:383-395

Settings
23. A batch is validated whole and applied together; a refused value comes with the accepted
   values. Changes apply at once with no confirmation (link D12); port and connection settings
   apply on restart and say `restart: true`. `repo` (`--repo`) scopes a change to that repository's layer. — requirement — configuration.md:74-77, 86-90, 129-135
24. Undo by change id when several agents change settings; an undo is refused, naming the later
   change, if the setting has changed since. — requirement — configuration.md:98-106
25. Keys are stable: a renamed setting keeps working as an alias and `rvw config` says what it
   became; a removed setting's file entry is reported, not ignored. Rename aliases are not built
   yet (map note): write it as a requirement. — requirement (brief keeps it) — configuration.md:447-451
26. A provider key can be set by an agent but never read back by any path. One line linking
   security.md (owner of the rule). — requirement — configuration.md:158-164

Viewer tools
27. Whatever the owner can set about what the window shows (`at`, `compare`, file filters), an agent
   can set while the owner is looking, and `get_context` reports all three. Link D30. — requirement — mcp-api.md:955-957
28. Handles: a call with `view` keeps using that window; without one a matching window opens and the
   result says `opening: true`. The desktop app has one window, and a later launch retires the
   earlier handle. `get_context` reports pointer moves after a short quiet, so a call during
   movement can see the previous position. — requirement — mcp-api.md:849-884

The gate and CLI conventions
29. `rvw gate` needs review, revision and option, because option ids are local to a revision. It
   allows only the exact answer delivered on the latest revision whose tree matches, never
   withdrawn, with no pending blocking review of that tree; a snapshot with omissions cannot
   satisfy it. Link D4. — requirement — mcp-api.md:1162-1177; review-model.md:161, 349-357
30. Commands read JSON (`--input -` or a file, up to 2 MiB) and print JSON; flags use dashes for
   underscores and generally override fields from `--input`. Exceptions, where every value given
   must agree: `status`, `reply`, `thread start` and `gate` (all fields), `decide` (positional id,
   `--review`, `review_id`), `amend` (review, revision, mode, caller, key) and `list` (scope). Those
   commands, and their tools, also refuse a JSON field given twice. Exit 0 success, 1 the gate
   denied, 2 the call failed. — requirement — mcp-api.md:1132-1136, 1150-1161, 444-449 (checked against crates/rvw/src/main.rs:259-300 and `Operation::requires_unique_fields`)
31. Errors carry `error.code` from a fixed list (in each tool's `_meta`) and a message. Over HTTP:
   400 invalid, 401 missing credentials, 403 host or origin refused, 404 missing, 409 stale state or
   conflicting key, 503 `exhausted` (file descriptors; retry or raise the limit). — requirement — mcp-api.md:120-125

### Limits an agent can hit

Table: Limit | Value or setting | What happens. Settings named by key without the number where the
registry holds it (an agent reads it with `find_settings`); hard-coded limits with the number.

32. stdio line: 2 MiB; an oversized or non-UTF-8 line gets a parse error and the shim reads on. — limit — mcp-api.md:99-101 (crates/rvw/src/mcp.rs LIMIT)
33. HTTP request: body 2 MiB, 90 s; public headers 5 s; private connection headers and body
   `server.private_read_ms`, one request per connection. A write that times out has an unknown
   outcome: retry with its key. — limit — mcp-api.md:116-119 (90 s and 5 s headers: crates/server/src/lib.rs:187, 285; the 2 MiB body limit is axum's default for the `Bytes` extractor in api.rs `agent`, not lib.rs:57, which only drains refused bodies)
34. Wait: held up to `server.wait_ms`, then `timed_out: true` with the same cursor; at most 100 events
   per result with `more: true`; when every wait slot is busy, an empty poll with `retry_after_ms`
   (`server.retry_ms`), which direct HTTP clients should honour. — limit — mcp-api.md:600-610
35. Claims lapse after `review.claim_ms` without activity; a wait counts as activity for the
   caller's claims. — limit — review-model.md:599-601; mcp-api.md:688-690
36. Undo window `review.undo_ms`: while an answer is held, decide, close and mode changes conflict. — limit — review-model.md:491; mcp-api.md:426-429
37. Items: up to 256 line ranges per item (`lines` plus `base_lines`); quotes up to 64 KiB. — limit — mcp-api.md:322-333 (crates/git/src/code/items.rs:39, 471)
38. `show` and `annotate`: 1–256 places or notes per call; `contains` and `lacks` filters up to 4096
   bytes; a quote may be corrected within 80 lines. — limit — mcp-api.md:939-972, 973-999
39. Pending viewer launches: 64 can await pairing; the next fails. — limit — mcp-api.md:874-876
40. Snapshot capture and diff budgets are settings: `git.file_bytes`, `git.bytes`, `git.files`,
   `git.untracked`, `git.extra_bytes`, `git.timeout_ms`, `git.diff_lines`, `git.diff_bytes`,
   `git.stats_files`, `git.batch_bytes` (registry.rs:172-260). Over them, a working-tree capture reports
   `paths_omitted` (side, count, sample) and a comparison's line `stats` are null. — limit — mcp-api.md:288-292, 310-319
41. Repository settings files: up to 256 KiB each; each blocking-path list up to 1,024 relative paths
   of at most 4,096 bytes. — limit — configuration.md:359-382
42. Reading-list text limits for the reader are soft: a note longer than the suggested length
   (`review.suggested_note_words`) is accepted and shown folded. — limit — mcp-api.md:59-60

## 3. Considered and left out

mcp-api.md has no rows of kind requirement or decision; viewer-api.md has one (164-168). Listed
below: that row, every limit in both documents not carried above, and passages an agent might look
for here.

mcp-api.md
- 14-27 "few tools, short descriptions", spike 3 — open question is roadmap's; design prose.
- 42-74 Written for capable agents — duplicate of D17 (decisions.md:699-760) and AGENTS.md; item 20 links D17.
- 70-74 what is not relaxed (whole diff visible, response is yours, repository text untrusted) — handoffs H5 and H1a.
- 75-80 session-start hooks, Streamable HTTP later — handoff H8 if decided.
- 81-86 protocol versions 2026-07-28 / 2025-11-25 — code states it (crates/rvw/src/mcp.rs VERSION/LEGACY).
- 101-104 error ids for invalid or repeated request ids, task failures — code and tests (crates/rvw/src/mcp.rs tests).
- 105-109 `ttlMs: 0`, `cacheScope`, alternative-field checks — test crates/rvw/tests/lifecycle/review.rs:1346-1347; tool descriptions in operations.rs.
- 110-115 route, bearer and `X-Rvw-Session` headers — code (crates/server/src/api.rs `agent`); HTTP clients read `/api/schema`. Kept implicitly by item 5 and 31.
- 117-119 45-second default wait — carried as the setting key, number left in registry (registry.rs:99).
- 126-137 owner settings stream `/owner/settings_events` — web client contract, code (crates/server/src/api.rs, client).
- 183-189 required fields, defaults, item id pattern — per-operation fields, cut by the owner's rule. Required fields and id pattern are in the schema; the defaults (title = head, mode blocking) are stated only here (unsure list).
- 190-196 `items` ordering, `section`, legacy `priority` — schema description; legacy is history.
- 197-204 guidelines repository section shape — per-operation fields; crates/server/src/settings/layers.rs.
- 205-245, 259-287 example and receipt — examples, excluded by the owner. Drift noted: example lacks `carried`.
- 246-258 field table — per-operation fields, cut by the owner's rule. The enums are in the schema, but `WORKTREE` as head, an omitted base meaning no diff, and the policy override are stated only here (item 9b carries the override; the rest is on the unsure list).
- 288-292 256 changed files / 8 MiB stats limits — carried as `git.stats_files`/`git.batch_bytes` settings (item 40), numbers left to registry.
- 293-309 unlisted-changes, coverage advice keys, policy_notice — per-operation; registry `guidance.warnings.*`; reason "whole diff visible" handed off (H5).
- 310-319 first 32 omitted paths, `requested_ref` — code (crates/git/src/repository/worktree.rs:190-207); per-operation.
- 334-341, 358-386 get_review usage, rules attribution, withdraw result — per-operation fields; crates/core/src/reviews.rs, settings/layers.rs:467-476.
- 342-357 review summary versus inspected revision in `get_review` — per-operation, cut by the owner's rule; only the documents explain it (the schema descriptions say part). Unsure list.
- 387-411 list_reviews scopes and inbox fields — per-operation; crates/rvw/tests/lifecycle/inbox.rs. Privacy rule carried in item 16.
- 412-437 amend_review — per-operation; tests crates/rvw/tests/lifecycle/mode.rs. Atomicity carried in item 9.
- 438-477 record_review_decision, `rvw decide` agreement, protocol checks — per-operation; agreement rule generalised in item 30; protocol in item 19.
- 478-534 add_items, replacing items, amend coverage — per-operation; crates/core/tests/review.rs. Reader-additions rule in item 17.
- 535-563 repository reading lists — per-operation; descriptions in operations.rs. UI fact "Add to reading list" is UI (using.md owner).
- 564-569 links and item URLs — handoff H3a (person-facing).
- 570-573 keep the port stable, `server.port=0` recovery — handoff H3b; registry description of `server.port` states precedence.
- 574-580 browser sessions, 30 idle days, desktop handoff — `browser.idle_days` setting; handoff H1d.
- 581-589, 632-690 wait examples, event fields, anchor fields — per-operation fields and examples.
- 590-599 what each `until` value wakes on — per-operation, cut by the owner's rule; the schema has only the enum. Item 7 keeps "actionable waits skip the caller's own actions". Unsure list.
- 691-748 start_thread hand-off, CRLF examples — per-operation; tests crates/rvw/tests/lifecycle/start_thread.rs. Column rule in item 14.
- 749-796 reply_to_thread table and claim rules — per-operation; tests in crates/rvw/tests/lifecycle/review.rs.
- 809-827 submit_revision — per-operation; operations.rs description.
- 836-848 get_context fields — per-operation; schema.
- 852-855 100 ms quiet, lost-report resend — client code (client/src/agents.tsx); item 28 says "short quiet".
- 877-884 five-second routing wait, one-minute handle, three retries at 250/500/1000 ms — client and server internals (client/src/agents.tsx, crates/server/src/api.rs).
- 885-898 show ordering and cancel-on-file-choice, three retries — client behaviour (crates/rvw/tests/lifecycle/viewer.rs); person-facing part handed off (H3g).
- 899-938 show examples, pickers — examples; picker names are UI, handoff H3g (pickers are UI text).
- 973-999 CLI forms for locations/notes, set naming — per-operation; `rvw annotate --help`.
- 1023-1036 what waiting costs — duplicate of D6 (decisions.md:251-262); tasks extension handed off (H8).
- 1037-1093 sequence diagrams of the loops — design prose; item 18 states the two paths.
- 1094-1118 what the agent is told to do — restates `GUIDANCE` in operations.rs; `rvw guidance show` prints it.
- 1137-1149 example session — example (excluded).
- 1168-1177 "upgrading a hook" — history; current rules in item 29 and D4.
- 1178-1193 bare `rvw`, path parsing, `#explore` fragment — person-facing, handoff H3c; parsing in main.rs:469-499.
- 1194-1226 command table — merged into item 4; errors listed under item 4.
- 1227 `rvm` naming — history, cut by the brief.
- 1255-1261 owner API origin and header checks — handoff H1b.
- 1262-1348 owner API routes (`/owner/*`) — web client contract, code (client/src/api.ts, crates/server/src/api.rs, dispatch.rs). Reasons handed off: H5 (check_item target, displayed option).

viewer-api.md (the web client's owner API; no agent calls it)
- 1-41 selectors, explore, refresh, get_exploration, comment — client contract, code (client/src/api.ts, crates/server/src/viewer/).
- 44, 50 search text and `lacks` 1–4096 bytes — code (crates/server/src/viewer/search.rs); person-facing, handoff H3d.
- 59-62 100,000 hits per file, 10,000 lines across files, 30 s deadline — code (search.rs:186-245); handoff H3d (a reader sees "limited").
- 68 file_tree `limit` 1–4096, default 1024 — code (crates/server/src/viewer/tree.rs); internal paging.
- 81 tree page 256 KiB of path bytes — code (tree.rs:87).
- 94 256 ranges per file_rows request — code (crates/server/src/viewer/rows.rs).
- 96-97 row `limit` 1–512, default 128 — code (rows.rs).
- 106 row page 256 KiB of cell text — code (rows.rs:336).
- 133 word diff over 8 KiB or 512 tokens falls back to line highlighting — code (rows.rs); internal budget.
- 164-168 (requirement) repository strings, HTML and link destinations as text nodes — duplicate of overview.md:352-355; handoff H1c.
- 176-178 navigation continuation at 4 MiB or 40 ms — code (crates/server/src/viewer/navigation.rs:241-242); internal.
- 210 matches up to 64 per reply, definitions keep top 64 — code (crates/intelligence); person-facing, handoff H3e.
- 244 nothing is HTML, no event requests a resource — duplicate of H1c.
- 258-259 Markdown highlighting 64 KiB and 500 ms — code (crates/server/src/viewer/markdown.rs); internal budget.
- 264-265 Markdown 1 MiB, 32,768 events, 2 MiB destinations — code (markdown.rs:41,138); handoff H3f (rendering falls back to Source).

configuration.md, assistant.md, overview.md, review-model.md (agent-facing parts only)
- configuration.md:59-62 (requirement) nothing reads a changeable constant — AGENTS.md "every setting is declared in the settings registry"; requirements.md's area.
- configuration.md:136-138 assistant has the same two settings tools — handoff H8.
- configuration.md:165-183 key name, batch order, keyring five seconds, address detaches key — security.md's area; tests in crates/server/src/settings/tests.rs.
- configuration.md:204-207 (requirement) stricter repository policy wins — requirements.md's area (not agent-specific).
- configuration.md:308-318 option ids local to a set, `go_ahead` legacy, `review.require_read` — item 29 says ids are local; legacy is history; require_read is a registry row.
- configuration.md:330-358 coverage advice keys, default instructions, rubric map — registry and operations.rs `GUIDANCE`, `rubric()`.
- configuration.md:408-412 (requirement) mechanisms not configurable — D19 and AGENTS.md; item 20 links.
- assistant.md:343-356, 415-420, 447-465 (requirements on the unbuilt assistant) — planned.md's area (H8).
- overview.md:45-50 (requirement) written for capable agents — AGENTS.md and D17.
- overview.md:369-374 viewer tools and settings trust — security.md's area.
- review-model.md:275-277 no part of a review depends on an agent being present — handoff H5.
- assistant.md:23-26 (decision) `q` routing proposal — planned.md / D16.
- review-model.md:283-287 (requirement) policy-required blocking cannot be lowered — reason to requirements.md; agent effect carried in item 9b.
- review-model.md:371-374 (requirement) answer at any time unless `review.require_read` — requirements.md; registry row.
- review-model.md:418-421 (requirement) queue and history follow both parties — requirements.md / using.md.
- review-model.md:544-546 (requirement) content being read never changes underneath — requirements.md.
- review-model.md:609-612 (requirement) authorship, model text never shown as typed by the reader — requirements.md (security.md if framed as trust).
- overview.md:30-44 (requirements) priorities — overview.md.
- overview.md:217-231 (decision) decisions that need the owner — decisions/README.md status table.
- overview.md:250-282 (requirements) performance budgets — budgets.md.
- overview.md:299-306 (requirement) deliberately left out — overview.md.
- overview.md:324-338, 349-355 (requirements) security rules — security.md.
- review-model.md:718-743 event table — reference; event kinds are in crates/core/src (threads.rs, lib.rs) and delivered in wait results.
- review-model.md:814-820 attribution in events — security.md's area (pairing audit).

## 4. Handoffs

- H1a → security.md: repository guidance reaches agents only in the marked `repository` section of
  `get_guidelines` and receipts, never in instructions, tool descriptions or help, because those are
  given before any repository is known and one session spans repositories; an agent weighs it like a
  README. — requirement + reason — configuration.md:383-395
- H1b → security.md: owner routes need an exact same-origin `Origin`, refuse `Authorization`, and
  `/owner/` needs `X-Rvw-Browser`. — requirement — mcp-api.md:1255-1261
- H1c → security.md: repository strings are rendered as text; nothing is HTML and no rendered event
  requests a resource. — requirement — viewer-api.md:164-168, 244 (dup overview.md:352-355)
- H1d → security.md: links and the public shell contain no secret; a browser session expires after
  `browser.idle_days` idle. — requirement — mcp-api.md:574-577
- H2 → security.md: provider keys write-only, bound to their address — configuration.md:158-164 (agents.md item 26 links it).
- H3a → using.md: review and item links are stable while the port is; an item link opens the file at
  its first range with its note. — product — mcp-api.md:564-569
- H3b → using.md: a taken port is reported; `rvw config set server.port=0` recovers, and a port
  change needs fresh links and pairing. — product — mcp-api.md:570-573
- H3c → using.md: `rvw <path>[:line] [--at] [--compare] [--browser]` opens a path for exploration. — product — mcp-api.md:1178-1193
- H3d → using.md: search shows at most 100,000 hits in a file and 10,000 lines across files within
  30 s and says when it was limited; search text and Lacks take up to 4096 bytes. — limit — viewer-api.md:44, 50, 59-62
- H3e → using.md: navigation lists show up to 64 targets. — limit — viewer-api.md:210
- H3f → using.md: a Markdown file over 1 MiB (or too many events) stays as source. — limit — viewer-api.md:239-240, 264-265
- H3g → using.md: choosing a file while an agent's `show` loads cancels the jump. — product — mcp-api.md:885-890
- H4 → using.md (product, settings area): agents change settings by conversation with two tools;
  every change shows a notice with undo — configuration.md:63-67, 149-157.
- H5 → requirements.md: the reader sees every changed line whatever the agent listed
  (mcp-api.md:70-74, 293-297); a check-off carries the target the reader saw, so a changed list makes
  the reader decide again (mcp-api.md:1294-1305); an answer is checked against the option the reader
  was shown (mcp-api.md:1332-1337); no part of a review depends on an agent being present
  (review-model.md:275-277).
- H6 → planned.md (only if decided): read tools for agents, on for the built-in assistant and
  optional for outside agents (assistant.md:181-196); `draft_comment` for the assistant only
  (assistant.md:197-200); the assistant has no other tool the others lack (assistant.md:15-18).
- H7 → planned.md (only if decided): `rvw code <operation>`, `rvw index attach`,
  `rvw assistant connect --from-env` (mcp-api.md:1222, 1225, 1246-1249).
- H8 → planned.md or roadmap.md: session-start hook, Streamable HTTP, callbacks, per-client wait
  tuning, MCP tasks extension (mcp-api.md:75-80, 1006-1012, 1027, 1035-1036) — speculative unless a
  decision names them; assistant uses the same settings tools (configuration.md:136-138).
- H9 → AGENTS.md (lead): change the pointer at line 173-174 from `docs/mcp-api.md` to `docs/agents.md`.
