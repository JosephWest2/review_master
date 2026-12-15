# Agent interface: MCP and the command line

Agents work with Review Master through two interfaces of equal standing: MCP tools and the `rvw`
command. Both reach the same operations in the daemon: submit a review, wait for feedback, reply,
submit fixes, show something in the viewer. An agent uses whichever suits it, or both. Nothing
here should be read as saying MCP is the only way in.

This document lists the operations, mostly under their MCP tool names, and shows how feedback
reaches an agent. Each tool is also a command, listed under
[The command line](#the-command-line). The [operations table](#which-operations-are-where)
marks future work. Some implemented details still await a design decision. To see the
current contract for an operation, use its `--schema` flag, for example `rvw submit --schema`.

## Design rules

- **Two interfaces, one set of operations.** Everything an agent can do exists as an `rvw`
  command, so an agent with a shell can do all of it without MCP. Every operation an agent uses
  during a session is also an MCP tool, with the same fields and the same result. Neither is a
  fallback for the other. A few rare operations are commands only, and
  [the table below](#which-operations-are-where) says which.
- **Few tools, short descriptions.** A tool list costs an agent context, though how much depends
  on the client: some load a tool's full description only when it is needed. The tools below cover
  reviews, reading lists, settings and your open window.
  The separate tools for reading code at a snapshot are planned. The cost of the tool
  list in each client is still an open question from [spike 3](roadmap.md#spike-3-mcp-client-behaviour).
- **Results are compact.** A submission returns ids, links, counts and warnings. Feedback
  can include quoted code, and `get_context` can return the line under the pointer.
- **Calls that create something accept an optional idempotency key** (`key`). Repeating a call
  with its key after a lost response returns the thing that was already created. This applies to `submit_review`,
  `submit_revision`, `amend_review`, `record_review_decision`, `start_thread`, `reply_to_thread` and changes to reading lists.
- **State is the truth, events are notifications.** `get_review` returns the current review
  summary alongside the revision you ask for.
  An agent that lost its cursor loses nothing: a wait without one starts each review from its
  beginning.
- **Plain tool calls only.** The design does not depend on server-to-client notifications, sampling
  or any optional MCP feature, because client support for those varies.
- **The words are configuration, the interface is not.** The server's instructions, every tool
  description, the guidelines and the option sets offered to agents are texts in the settings
  registry, with defaults, and a person can change any of them. The tools' names and fields are
  fixed. See [configuration.md](configuration.md#what-agents-are-told-is-configuration-too).

## Written for capable agents

Everything Review Master says to an agent (tool descriptions, guidelines, errors, the prompt given
to a wrapped client) is written for an agent that is capable and trustworthy, and getting more so.
Tools built for the agents of a few years ago now carry instructions that make good agents worse:
long lists of rules for mistakes that no longer happen. The aim is that this guidance still reads
as sensible to an agent far better than today's. The rule and its reasons are in
[D17](decisions.md#d17-agent-facing-guidance-assumes-capable-agents). In practice:

- **Say what is wanted and why, not how to do it.** The rubric explains what helps the reader.
  The author chooses the order and headings.
- **Give the reason with every rule.** An agent that knows why a rule exists can tell when a case
  falls outside it. A bare rule cannot be judged, only obeyed or broken.
- **Check facts, not behaviour.** The daemon refuses what it cannot make sense of: a commit that
  does not exist, a path that is not in the tree. It does not police the order of calls, the
  length of a note or whether the guidelines were read.
- **Limits that exist for the reader are soft.** A note longer than the suggested length is
  accepted and shown folded.
- **Errors say what was wrong and what would work**, in one or two sentences, and leave the fix to
  the agent.
- **No ceremony.** No call is required only to prove that the agent prepared. An agent that
  already knows a repository's rubric can submit straight away.
- **A rule is added only for a problem that keeps happening**, seen in real use and written down
  with the rule. A problem that might happen is not a reason.
- **Rules are removed.** Each one is retested with current agents when the guidance is revised,
  and deleted when the problem no longer appears without it.
- **A workaround for a weakness goes in the guidance text, not in the schema.** Text is cheap to
  delete. A required field or an extra call is not.

What this does not relax: the reader sees every changed line whatever the agent listed, the response
is yours, and text from a repository is treated as untrusted input. Those are about what a review
is for and about hostile input. They are not doubts about the agent.

## Transport

**The review loop runs over stdio** with `rvw mcp`. The shim starts the daemon on demand
and reads the agent token locally. Client configuration needs only the command and arguments.
Session-start hooks and Streamable HTTP transport are later work.

*(proposed)* The shim speaks [MCP 2026-07-28](https://modelcontextprotocol.io/specification/2026-07-28)
with per-request metadata, `server/discover`, `tools/list`, `tools/call`, ping and cancellation.
It also accepts the 2025-11-25 `initialize` handshake for older clients. It returns the same JSON
as the command in structured content and as text. A tool failure sets `isError` and includes the
JSON error as text. Only protocol messages go to stdout.

**Agent sessions (proposed).** A session is a self-declared name for cooperation. The token authenticates the agent. Use a stable name so thread claims and idempotency keys
work across commands and reconnects. The daemon filters the caller's own events out of actionable
waits. A coding agent can record the reader's decision under its own session. Individual
check-offs, private drafts and removing the reader's own additions stay with the reader.

Supply `--session` once, before or after the command. It takes precedence over
`RVW_SESSION`. An empty environment value is ignored. When neither is available,
pass `caller` in the arguments. A submission can also supply its caller as `session`.
Names use printable ASCII with no surrounding whitespace. An empty name or conflicting
identities fail. On a wait, `session` names the session **being watched**, independently
of the caller. Waiting renews claims without showing presence in the UI.

*(proposed)* Each stdio line is limited to 2 MiB. Bad UTF-8 and oversized lines yield a
parse error and the shim continues with the next line. An invalid, repeated or already
active request id gives an error with a null id. The original request keeps its own
reply. A task failure returns an internal error for that request. Transport failures use
`transport`, expired requests use `timeout` and a pending wait at end of input returns
`timed_out` with the incoming cursor.
Discovery and tool lists return `ttlMs: 0` and `cacheScope: private` on the modern protocol.
Tool inputs have object schemas. The operation checks alternative fields, including
exactly one of `reviews`, `session` or `repo` for a wait and either `repo` or the pair
`review_id` and `revision` for `add_items`.

### Local HTTP contract (proposed)

Post the JSON object to `/api/<tool_name>` with `Authorization: Bearer <agent-token>`
and `X-Rvw-Session: <name>`. The header is required even when the object names a caller.
`POST /api/schema` lists all agent contracts including command-only operations such as `gate`. The service
accepts the bound loopback host and rejects foreign origins. Agent requests carry no cookies.
Public headers have a five-second deadline. A private connection serves one request, with 500 ms each by default for its headers and its body. Requests are limited to 2 MiB and 90 seconds. A wait holds for up to 45 seconds by default pending
the client measurements in [D6](decisions.md#d6-feedback-delivery). Disconnecting releases
the wait. A timeout on a write can leave its outcome unknown, so the original key matters.

Each successful response is an object. Operation errors have `error.code` and `error.message`.
Missing resources return 404, stale state and conflicting keys return 409, invalid input
returns 400 and missing credentials return 401. The shared host and origin check returns
403 before dispatch. File descriptor exhaustion during Git work returns 503 with
`exhausted` so a caller can retry or raise the file limit.

MCP settings operations use the same caller as review operations. The authenticated private
CLI may omit the session for `config` and `guidance show`. Its changes then record
`command_line` as the actor. A paired
browser can post the settings operations to `/owner/<name>` with the usual session and
origin checks. Its public session number identifies the change. The settings-only stream
long polls `POST /owner/settings_events` with `{"after":0}` or the last delivered change
id. It receives `settings.changed` entries from the durable log, including id, time,
author and changes. It also carries `settings.warning` events for repository settings
problems, with the repository or the affected review id and revision. A paired browser
can request `/owner/get_review` with `review_id` and optional `revision` to read the
saved rules and warnings. This stream is independent of review feedback cursors.

MCP and HTTP require absolute repository paths. The MCP shim may run outside the
project. The CLI resolves relative paths from the calling directory. A directory
inside a Git working tree selects its canonical root in every operation. File targets
are relative to that root. Linked worktrees share Git objects with the main checkout
and have separate reviews, lists and gates. A plain directory supports exploration
lists, additions to those lists, standalone threads and waits for standalone events.
Use `list_reviews` with `open_threads: true` or `rvw list --open-threads` there. Submissions,
ordinary review listings, guidelines and the gate require a working tree. Missing directories, the
filesystem root and the home directory itself are refused.

## Tools

| Tool | Purpose |
| --- | --- |
| `get_guidelines` | Returns the reading-list rubric, the suggested note length, the option sets on offer and the review policy for a repository. Worth reading once per repository. Not required before submitting. |
| `submit_review` | Submits a code change for review |
| `add_items` | Appends items to the latest revision or to a repository reading list |
| `set_reading_list` | Writes or replaces the current titled reading list for a repository |
| `get_reading_list` | Returns the repository list with item ids and authors |
| `remove_reading_list` | Removes a repository list and its check-offs if all items were added by agents |
| `amend_review` | Changes the mode, title, summary or items on the latest pending revision |
| `submit_revision` | Adds a new head, and optionally a new base, to an existing review, after fixes |
| `get_review` | Reads a saved revision, its rules, answer and thread locations alongside the current review summary |
| `wait_for_feedback` | Waits for events on one or more reviews, from where the last wait left off |
| `start_thread` | Publishes one comment on a review revision or a saved exploration |
| `reply_to_thread` | Replies to a discussion, changes its state, claims it or releases the caller's claim |
| `withdraw_review` | Takes a review back |
| `record_review_decision` | Records the reader's choice, closes the review, or does both together |
| `list_reviews` | Lists a repository’s reviews and available threads, or review summaries across all repositories |

The settings tools are `find_settings` and `change_settings`. See
[configuration.md](configuration.md#the-mcp-tools).

These three tools work in both reviews and exploration.

| Tool | Purpose |
| --- | --- |
| `get_context` | Returns what you are looking at: the file, the visible lines, the selection, the code under the pointer, what is compared with what, and the file filters |
| `show` | Opens a place, or a list of places with a reason for each, or a tour, in your window |
| `annotate` | Leaves notes on ranges of code, shown as markers beside the lines |

They are how an agent you are talking to elsewhere can answer "show me the files related to the
transaction system" in your Review Master window. The proposed built-in assistant would use the same tools. See
[assistant.md](assistant.md#any-agent-can-drive-the-viewer).

### submit_review

*(proposed)* Only `repo` and `head` are required in addition to the caller.
The title defaults to the requested head, the agent to the caller, the mode to blocking,
the summary to empty and the list to no items. An item needs only a path. Omit
its id to have one assigned, or use ASCII letters, digits, underscores and dashes.

For every operation with `items`, the array gives the reading order. Consecutive items with
the same `section` share one heading. A title is any nonblank string. Omit it to leave an
item ungrouped. Titles can recur and carry no rank. The list can be empty. An addition
needs at least one item. Older calls can still send `priority` instead of `section`. Its
value becomes an ordinary title and responses use `section`. A retry with the equivalent
title and key returns the saved result.

The guidelines suggest 60 words by default and include the configured rubric, option sets and policy. Repository guidance, rubric, blocking paths, named sets and default option names appear
in the marked `repository` section. A repository default leaves the corresponding
top-level name null. `warnings` reports skipped entries and files, with the key or path
under `repository.key`. Search withholds repository text and names of repository-only sets.
When a review uses project answers, its receipt and status carry them in
`repository.options` and leave `options` empty. In summaries and feedback the complete
choice is in `repository.option` and the top-level `option` is absent.

```json
{
  "repo": "/work/app",
  "base": "main",
  "head": "HEAD",
  "compare": "merge_base",
  "mode": "blocking",
  "options": [
    { "id": "approve", "label": "Approve", "detail": "I will merge this to main." },
    { "id": "rework", "label": "Request changes", "detail": "I will fix what you comment on and send a revision." }
  ],
  "title": "Move sessions from memory to the database",
  "summary": "Sessions now survive a restart. Expiry is checked on read. All tests pass; the new table has a migration and a rollback.",
  "items": [
    {
      "path": "src/auth/session.rs",
      "section": "Session storage",
      "lines": [[41, 97]],
      "note": "Replaces the in-memory session map with a database table. Expiry is now checked on read instead of by a sweeper. Check the read path at line 61."
    },
    {
      "path": "migrations/0042_sessions.sql",
      "section": "Session storage",
      "note": "New table and its rollback. The index on expires_at is what the cleanup job relies on."
    },
    {
      "path": "src/auth/mod.rs",
      "section": "Login",
      "lines": [[10, 14]],
      "note": "Wires the new store into the login and logout handlers."
    },
    {
      "path": "Cargo.lock",
      "note": "Lock file update for the database driver."
    }
  ],
  "agent": "claude-code",
  "session": "sessions-to-db",
  "key": "sessions-to-db-1"
}
```

| Field | Notes |
| --- | --- |
| `repo` | Path to a repository. It is registered automatically on first use. A worktree path works; worktrees share one object database. |
| `base`, `head` | A branch, tag, commit id or ancestry expression such as `HEAD~2`, resolved on submission. `head` may be `"WORKTREE"` to submit uncommitted work; the daemon snapshots it. `base` may be left out, to ask for a reading of the code as it is, with no diff. |
| `compare` | `merge_base` (default) or `direct`. See [review-model.md](review-model.md#what-is-compared). |
| `mode` | `blocking` or `non_blocking`. Repository policy can override a request for non-blocking. |
| `options` | Optional. Use the name of an option set (`"approve_or_reject"`, `"seen"` or a configured set) or a list of choices. Each choice has an `id` unique in the list, a `label` and an optional `detail` describing what follows. Omitting `options` uses the defaults. See [Responding](review-model.md#responding). |
| `items[].section` | Optional section title, one level deep. |
| `items[].lines` | Optional. Line ranges on the head side, inclusive, counted from 1. `base_lines` points at removed code. |
| `items[].symbol` | Proposed alternative to `lines`. The MVP accepts the field in the schema but cannot resolve it for a submission. Supply line ranges. |
| `follows` | Optional. The id of an earlier review that this one follows up on. |
| `session` | The caller name identifying the conversation that asked (proposed) |

The response:

```json
{
  "review_id": "rv_7f3a",
  "revision": 1,
  "url": "http://127.0.0.1:4810/r/rv_7f3a",
  "mode": "blocking",
  "base": { "requested": "main", "commit": "9c1e…", "compare": "merge_base" },
  "head": { "requested": "HEAD", "commit": "4b77…", "tree": "e02a…" },
  "options": [
    { "id": "approve", "label": "Approve", "detail": "I will merge this to main." },
    { "id": "rework", "label": "Request changes", "detail": "I will fix what you comment on and send a revision." }
  ],
  "policy_notice": null,
  "stats": { "files": 21, "added": 1840, "removed": 312 },
  "items": [
    { "id": "it_1", "path": "src/auth/session.rs", "section": "Session storage", "url": "http://127.0.0.1:4810/r/rv_7f3a/it_1" },
    { "id": "it_2", "path": "migrations/0042_sessions.sql", "section": "Session storage", "url": "http://127.0.0.1:4810/r/rv_7f3a/it_2" },
    { "id": "it_3", "path": "src/auth/mod.rs", "section": "Login", "url": "http://127.0.0.1:4810/r/rv_7f3a/it_3" },
    { "id": "it_4", "path": "Cargo.lock", "url": "http://127.0.0.1:4810/r/rv_7f3a/it_4" }
  ],
  "warnings": [
    { "code": "unlisted_changes", "paths": ["src/auth/session.rs", "src/util/time.rs", "src/auth/mod.rs"] },
    { "code": "range_outside_change", "item": "it_3", "lines": [10, 14] }
  ]
}
```

*(proposed)* A comparison gives the changed file count. Added and removed lines count
rendered rows. The line counts are null if the comparison exceeds 256 changed files,
8 MiB of input, the per-file diff limit or the read budget. With no comparison, `stats`
and `base` are null. Results omit internal snapshot keys.

The result includes the curated items in order, with their ids, authors and links. It also gives
the effective mode, commits and options. The optional `unlisted_changes` warning names paths
with changes outside those items. It goes only to the submitting agent. The whole diff is
available in the viewer regardless of the list.

For a deliberately selective reading list, set `guidance.warnings.unlisted_changes`
or `guidance.warnings.range_outside_change` to an empty string to omit that
entry from `warnings`. Both default to visible. The daemon applies the current
wording when it returns a receipt, including a keyed retry. It still reports
omitted paths and retention failures.

When a comparison changes files under `.review-master/`, the receipt and
`get_review` revision include a separate `policy_notice`, for example
`{"paths":[".review-master/config.toml"]}`. It lists affected paths on either side of
the comparison, even if omitted from the reading list. Otherwise it is null. Older
receipts can omit it. The owner sees the same notice in the revision payload.

For `WORKTREE`, `head.commit` is null. The result lists `head.untracked` and gives the
captured tree id, or null when a file exceeded the content budget. Omitted entries are
reported by `omitted_count` and the first 32 paths in `omitted` on the affected side.
The caller gets `paths_omitted` with the side, count and sample (proposed). For a comparison, `base.requested_commit` is the resolved
request and `base.commit` is the effective comparison point (proposed). On either side,
`requested` keeps the original input. When Git resolves a short branch or tag name,
`requested_ref` records its full name, such as `refs/heads/main`. Older snapshots can
omit this field.

Revision names starting with a dash, revision sets and path expressions are refused.
A shallow repository or missing local object needs a complete local copy. The daemon never fetches.

The code kind accepts a path and optional arrays of inclusive pairs in `lines` and
`base_lines`. It normalises a leading `./`, either side of a rename and repeated ranges
before matching reader items. It accepts up to 256 ranges per item (proposed). The
`range_outside_change` advice identifies context-only ranges. Carried targets that are
gone have `missing: true`. An anchor uses a single inclusive pair and an optional pair
of one-based, inclusive Unicode scalar columns on the first and last lines. A tab
counts as one scalar. The next column after the text stands for its whole line
ending, including both bytes of CRLF. Quoting a line range without columns keeps
the separators between lines and omits the last line ending. Quotes are limited to
65,536 bytes.

### Reading and updating a review (proposed)

Use `get_review` with `{"review_id":"rv_1","revision":1}` or run
`rvw status rv_1 --revision 1` to inspect the first revision. Omit `revision` for the
latest. Use a positive integer and give each JSON field once. In `rvw status`, the
review and revision in `--input` must agree with any flags and the positional id.
A missing revision or a removed review returns `missing`, even when another revision
is available.

- `review` is the current summary. Its `latest_revision`, title, mode, status, progress
  counts and `response` describe the review today. The review URL opens the latest revision.
- `revision.revision` identifies the revision inspected. Its title, summary, notes, head,
  optional base, ordered `items`, `options` with any details, `rules`, `warnings` and
  `policy_notice` come from that revision. So does the top-level `pin_pending`.
  Only the latest list has item URLs because an earlier item can move or disappear.
- `revision.response` is the answer delivered for that revision, or null. For example,
  revision 1 can have an answer while `review.latest_revision` is 2 and `review.response`
  is null. Project choices use `revision.repository.options` and the delivered choice
  uses `revision.response.repository.option`, with the same attribution as in the summary.
- `threads` includes published discussions begun on or before the inspected revision.
  A thread's `revision` and `original` identify where it began. Its `anchor` points into
  the inspected revision. When `outdated` is true the original location stands in for
  a match that could no longer be found. `thread_state: "current"` means each thread's
  state, claim, `addressed_in` and published replies include subsequent activity.

`revision.rules.policy` records the default mode, required blocking and reading,
blocking paths and default option names at submission. `rules.rubric` holds the reading
advice. As in guidelines, project text is marked with `source: "repository"` in
`rules.repository`. When the project supplies the effective rubric, default name or
blocking paths, look there for the value. The corresponding local field is null.
Combined paths stay together there. If you overrode the rubric, you can compare
`rules.rubric` with `rules.repository.rubric`. The repository section also records the
branch, commit, whether a configuration file was present and any branch override,
with the original branch details in `original`.

`rules.differences` gives the saved setting values, sources, built-in and repository
comparisons and any change ids for those rules. Comparisons containing project text
are in `rules.repository.differences`. Explicit settings retain their source even
when the value equals the built-in default. The choices on the revision are the ones
offered, even if the defaults have since changed.

Older revisions sometimes saved a default value without recording whether the
repository selected it. When the source is unclear, `rules.unattributed` gives
the saved option name or empty blocking path list by setting key, such as
`options.default.non_blocking`. The corresponding local field is null. The saved
mode and flags still appear in `rules.policy`. An absent source on these older
records does not establish who set them. If no policy was saved, `rules` is null.

Reading leaves new activity, feedback cursors and claim deadlines alone. Drafts,
individual check-offs and answers held for undo or left unsent stay private.

`withdraw_review` takes `review_id` and an optional `key` and returns `withdrawn: true`.

### list_reviews

Use `rvw list` in a repository, `rvw list --repo PATH` elsewhere, or give
`list_reviews` a `repo`. With `open_threads: true` this includes available threads
in that repository, even ones outside a review. The status filter applies to reviews.

Use `rvw list --all` or `list_reviews` with `{"all_repositories":true}` for the inbox
across projects. Choose one scope. Giving both a repository and `--all` is an error.
The tool needs an explicit scope. The command defaults to the current repository.
When using `--input`, keep its scope consistent with the command-line flags.

The inbox lists reviews by most recent update first. Each summary gives the review
id, repository (`scope`), title, mode, status, latest revision, reading counts,
open thread count, `new_activity` and update time. The `threads` array is empty.
To read delivered answers and discussions, open one review with `get_review`.

Both views support `status` and `open_threads`. With `--open-threads` the list includes
a review only if it has an open, published thread available to the calling session.
Ended reviews and threads claimed by other sessions do not qualify. The count
includes all open, published threads on each returned review. The summaries and
available threads reflect the same point in time. After delivery,
`new_activity` shows the reader’s activity marker. An answer held for undo or left
unsent stays private, so a pending review always reports `false`. Listing leaves
the marker alone. Opening the review in the reader clears it.

### amend_review

Give the `review_id`, latest `revision` and any of `mode`, `title`, `summary` and
`items`. At least one field must change. For “This is FYI now,” the mode alone is enough.

```json
{"review_id":"rv_7f3a","revision":2,"mode":"non_blocking","key":"fyi"}
```

`non_blocking` lets the agent continue. `blocking` asks it to wait. The receipt
shows the resulting mode, the same revision and the choices already offered,
including resolved defaults and `repository.options`. The optional `key` replays
the original receipt, even if the mode has changed again. Use `get_review` or
`rvw status` for the current state.

The review must be pending on that revision. An amendment containing `mode`
also requires that no answer is held for undo, even on an older revision.
The saved policy can require blocking for the whole repository or for paths
affected by this revision. A conflict leaves every field unchanged.

One amendment can change several fields together. Only actual changes emit
events, in order of description (`review.amended`), list (`items.amended`) and
mode (`review.mode_changed`). The mode event carries the new `mode` and the
agent's `session` with `by: "agent"`. The reader's action has `by: "human"`
and the public `browser_session`. A mode change never delivers an answer.

### record_review_decision

Give the `review_id` and latest `revision` the reader saw. Supply an `option` id to
record the answer they chose, `close: true` to finish the review, or both. A `note`
goes with an option. The optional `key` makes retries safe. The result is the updated
summary in `review`, with the same option attribution as `get_review`.

Review ids use `rv_` followed by lowercase hexadecimal digits. In `rvw decide`,
the positional id, `--review` and the `review_id` in `--input` must agree whenever
you supply more than one. Give each JSON field once. MCP checks the whole request,
including the tool name and metadata, before dispatch. A tool call from a client
using the older handshake can omit `params._meta`. When supplied it must be
an object. A `progressToken` is a string or integer. The shim checks the types
of standard client metadata and leaves custom metadata to the client. It
runs tools directly. It does not accept [legacy task requests](https://modelcontextprotocol.io/specification/2025-11-25/basic/utilities/tasks)
or ask clients for [additional input](https://modelcontextprotocol.io/specification/2026-07-28/basic/patterns/mrtr).
Both protocol versions reject task requests, continuation state and replies to
input requests before recording a decision, including after a legacy handshake.

Use a positive integer for `revision` and a boolean for `close`.
A JSON object cannot stand in for a number, boolean or string. Wrong types,
repeated fields, invalid ids and conflicting targets leave every review unchanged.

```json
{ "review_id": "rv_7f3a", "revision": 2, "option": "approve", "note": "Looks good.", "close": true }
```

For “Use B and send a revision”, give the id for *Use B* and omit `close`.
The review becomes `responded` and can take another revision. The daemon uses the
saved id, label and description. Closing alone preserves an existing response
and leaves an unanswered review unanswered. With both fields the decision and
closure commit together. The events are `response.set` followed by `review.closed`.

The submitting agent or another session can act. Its name is in `response.agent_session`
and in the events as `session` with `by: "agent"`. The decision takes effect immediately.
Private drafts stay private. A held answer, a newer revision or an ended review prevents
the change. An existing answer cannot be replaced. When `review.require_read`
is enabled for the revision, every listed item must be checked before any answer.
This still allows closure without a response.

### add_items

The submitting session, another agent or the reader's own tools can append to the current
revision, even after a response. The viewer offers the same action. The operation returns the
added items with ids and `added_by` and emits `items.added`. It leaves status and responses
alone. A named addition goes after the last item with that section title. Ungrouped
items and new sections go at the end. A stale revision, withdrawn review or closed review
refuses additions. If the repository
list was replaced or removed during preparation, the call fails as stale. Concurrent additions
with distinct ids can both land. If they pick the same id, the later commit fails as stale.
Retrying without an id lets the kind choose one from the current list.

```json
{
  "review_id": "rv_7f3a", "revision": 1, "key": "clock",
  "items": [
    {"path": "src/util/time.rs", "note": "Clock used for expiry."}
  ]
}
```

To include every changed file on request, send an item for each one. Omitting a file from
the list leaves it in the file explorer. To append while exploring, pass `repo` instead of a review and revision.

```json
{
  "repo": "/work/app", "items": [
    {"path": "src/auth/mod.rs", "section": "Login", "note": "Start at the login handler."}
  ]
}
```

### Replacing items *(proposed)*

An agent's explicit `items` in `amend_review`, `submit_revision` or `set_reading_list` replaces
the items agents added. Only the reader can remove their own additions. A matching target
appears once, in the agent's position with the agent's new note and section. It keeps the
reader's id, `added_by` and check-off. Other reader additions follow in their existing order.
The first match wins after the kind prepares the targets. Returning a reader id keeps the
reader's mapped target, even when the supplied path is old. On a new revision a content
change still resets the check-off. A concurrent addition makes an amendment with items
or a repository replacement stale. A revision instead repeats the list merge.

Within a revision, `amend_review` keeps a check-off for the same id and prepared target.
The daemon computes `missing`. Returning a missing item with the same id, path and
ranges keeps it missing even if you omit the flag. Missing items do not cover changes.
They match only by id because different ranges can have the same last known coordinates.
Reusing an id for a different file or range resets the check-off even if the text is identical.
An `amend_review` that supplies items returns fresh coverage advice, including any
`unlisted_changes`. Advice belongs only to that call. A keyed retry in the same
session returns the original receipt with the current guidance settings. An edit
that only changes the title or summary returns no coverage advice.

The `items.amended`, `revision.added` and `reading_list.set` events include `moved`, the
ids that changed sections in the new reading order. Moving into or out of a section counts.
Read the current list for the new headings and notes.

### Repository reading lists

Ask an agent to make a reading list while exploring a repository. It calls `set_reading_list`
with a title and items. This writes the repository's one current list without opening a review.
Reusing the same id and prepared target keeps the author and check-off. Replacing a list
keeps the reader's additions as [described above](#replacing-items-proposed). Both writing and replacing emit `reading_list.set`.

```json
{
  "repo": "/work/app", "title": "How sessions expire", "key": "expiry-tour",
  "items": [
    {"path": "src/auth/session.rs", "lines": [[41, 97]], "section": "Session storage", "note": "Follow the expiry check on read."}
  ]
}
```

Both `set_reading_list` and `get_reading_list` return the list. The following argument works for
`get_reading_list` and `remove_reading_list`. Removing discards the list and its check-offs,
emits `reading_list.removed` and leaves earlier events available. When there is no list,
an agent must use `set_reading_list` before it can read the list or append to it.
The reader can start one with **Add to reading list** in the viewer.
That first addition creates a list titled *Reading list*. The reader can remove their own
items. An agent can remove the list only once it contains no reader additions.
Check-offs are private and emit no events.

```json
{"repo": "/work/app"}
```

### Links

Every review and every item has a stable URL. The agent pastes the review URL, or a list of item
URLs, into the chat. Opening an item URL opens the file at that item's first range, with the item's
note shown and the file revealed in the explorer.

- **Keep the port stable.** The daemon reports a conflict if its port is taken.
  An explicit `server.port` takes precedence over `RVW_PORT` at startup. The CLI
  can recover with `rvw config set server.port=0`. With zero, the OS picks a port on
  each start. A port change requires fresh links and browser pairing.
- **Browser sessions (proposed).** Links and the public shell contain no secret.
  `rvw open --browser` pairs the browser. Its session lives in storage scoped to the daemon's
  origin and expires after 30 idle days. See [pairing](zero-setup.md#installation-and-browser-pairing-proposed).
- **Desktop handoff.** A paired browser routes the link to the running desktop window
  ([D1](decisions.md#d1-application-shell)). With the app closed, the browser loads the
  viewer itself. Cold starts have their own [budget](overview.md#performance-budgets).

### wait_for_feedback

```json
{ "reviews": ["rv_7f3a"], "cursor": "c_5tQ9…", "until": "actionable" }
```

The call returns as soon as there is a matching event the agent has not been given, or when the
wait runs out.

- `reviews` takes several ids, so an agent can wait on several code reviews at once.
  `session` can be given instead, meaning everything that session submitted.
- `until` chooses what wakes the agent. `actionable` (the default) means anything the agent may
  need to act on, and anything that changes whether it should go on waiting: a thread or comment
  from you (including resolving or reopening a thread), a response, the review being closed or
  withdrawn, a change of mode and activity from other sessions. It skips the calling session's
  own actions and `review.opened`. When a revision triggers a policy mode change or automatic
  thread resolution, the system event names the submitting session in `cause`. That session skips
  it too. A claim expiring still wakes the session. `response` wakes only on a response or the
  end of the review. `any` wakes on everything.
- After a mode change, the current `mode` in each review summary says whether
  to keep waiting. A pending `non_blocking` review can still receive feedback.
- Events that arrive close together are returned together. A result carries at most 100. When
  there are more it says `more: true`, and calling again at once returns the rest.
- **The daemon limits each wait** to `server.wait_ms` (45 seconds by default).
  When the wait runs out, the tool returns `timed_out: true` with the same cursor, and the
  agent calls again. When every private wait slot is occupied, the daemon checks for
  available events immediately. An empty poll includes `retry_after_ms` (500 by default).
  The CLI and stdio shim wait that long before returning, leaving the socket free for
  short commands. Direct clients should delay the next call by the same interval.

**The cursor** *(proposed, after an outside review on 2026-12-11)*. A cursor comes only from a
wait, and the rule for an agent is one line: pass back the cursor from your last wait.

- It is an opaque value that records how far the agent has read **in each review**. Events have
  one sequence for the whole daemon, and the cursor is not a single position in it. A single
  position loses events when the set of reviews changes: an agent that submits review A, then B,
  and waits on both from B's position never sees a comment made on A in between.
- A review the cursor has not seen starts from its beginning. So the first wait needs no cursor,
  and adding a review to a wait needs no care. `submit_review` returns no cursor.
- Repeating a call with the same cursor returns the same events, which is how an agent recovers
  from a lost response. The cursor holds its positions itself, so this works across a restart of
  the daemon.
- A cursor does not expire. Events are kept as long as their review is. A review that was removed
  from the history is reported as `removed`.
- A page advances each position only to the last matching event returned for that target.
  Switching filters starts there. Positions outside this wait stay in the cursor *(proposed)*.
  A repository position tracks its standalone threads and reading list. Removal is reported
  once per cursor, even on a session wait.
- The state returned beside the events is read in the same step as they are, so the two never
  disagree.

```json
{
  "events": [
    {
      "seq": 1043,
      "type": "thread.created",
      "review": "rv_7f3a",
      "kind": "code",
      "by": "human",
      "thread": {
        "id": "th_9",
        "anchor": {
          "summary": "src/auth/session.rs lines 61-64 (head)",
          "quote": "if session.expires_at < now {\n    return None;\n}",
          "data": { "path": "src/auth/session.rs", "side": "head", "lines": [61, 64] }
        },
        "comments": [{ "by": "human", "body": "This leaves the expired row in the table. Delete it here or the table grows forever." }]
      }
    }
  ],
  "cursor": "c_7mW2…",
  "more": false,
  "reviews": {
    "rv_7f3a": {
      "status": "pending", "mode": "blocking", "latest_revision": 1, "response": null,
      "items": { "read": 2, "unread": 2 }, "open_threads": 1
    }
  },
  "timed_out": false
}
```

The examples show the fields needed here. Events also carry the scope, kind, actor and time.
The [stored examples](review-model.md#json-in-the-store) show the common fields in full.
When the response arrives, the event carries all of it.

```json
{
  "seq": 1051,
  "scope": "app", "kind": "code", "by": "human",
  "at": 25000, "answered_at": 10000,
  "type": "response.set",
  "review": "rv_7f3a",
  "revision": 1,
  "option": { "id": "rework", "label": "Request changes", "detail": "I will fix what you comment on and send a revision." },
  "note": "Fix the expired rows, then I'm happy."
}
```

`revision` says which revision you answered. If the agent has submitted another since, the state
beside it shows a later `latest_revision` with no response, and the review is still waiting
([an example](review-model.md#two-revisions-step-by-step)).

An `anchor` carries a text `summary`, an optional `quote` and `data` describing the location
in the code.

The caller's session is independent of the optional session being watched. The whole wait
counts as activity for claims held by the caller.

### start_thread

Select code and ask an agent “Ask the author why this retry is safe.” The agent can
take `snapshot`, `file` and `selection` from [`get_context`](#show-and-annotate)
and send the following request. The snapshot fields go at the top level.

```json
{
  "review_id": "rv_7f3a", "revision": 2,
  "anchor": {
    "path": "src/retry.rs",
    "selection": {
      "side": "base", "whole": false,
      "start": {"line": 41, "column": 5}, "end": {"line": 41, "column": 12}
    }
  },
  "body": "Why is this retry safe?", "key": "ask-about-retry"
}
```

The same selection can be given as an explicit range. A viewer selection ends
at an exclusive caret. Explicit lines and columns are one-based and inclusive.

```sh
rvw thread start --review rv_7f3a --revision 2 \
  --anchor '{"path":"src/retry.rs","side":"base","lines":[41,41],"columns":[5,11]}' \
  --body "Why is this retry safe?"
```

- For a review, give `review_id` and the latest `revision`. Omit `anchor` for the
  whole review. A later revision conflicts, even if the text still matches.
  Discussion stays open after an answer and ends on closing or withdrawal.
- While exploring, give `exploration_id` from `snapshot` and include an anchor.
  On the command line, pass `snapshot.exploration_id` from `rvw context --repo .`
  as `--exploration-id`. It identifies the repository and both saved sides.
  Later edits, pointer moves and picker changes leave it intact.
- A file anchor takes `path` and optionally `side` (`head` by default, or `base`).
  Add `lines` and optionally `columns` to quote code. Alternatively, give `path`
  and the entire `selection`, which carries its own side. The daemon quotes
  [the saved source](#submit_review). Whole-line selections keep the separators
  between lines and omit the last line ending, just like explicit line ranges.
  For a text selection on `abc` followed by CRLF, column 4 is the last caret
  on that line. To select just the line ending, start at column 4 and end at
  column 1 of the next line. The equivalent inclusive columns are `[4, 4]`.
  A missing side, bad range or oversized quote fails the call.
- A custom comparison in a review can refer to code outside the submission.
  A mixed selector or `base_revision` is rejected. To discuss the submitted
  comparison, return to **Submitted** and take the selection there.

The result is `{"thread_id":"th_9"}`. The reader sees the calling session as author.
Only the supplied `body` goes out, even while the reader is holding comments.
The review author receives `thread.created` through [`wait_for_feedback`](#wait_for_feedback).
A standalone thread appears in repository waits. The default wait skips the
sending session's own actions. Both kinds of thread appear in `list_reviews` with
`open_threads: true`. Retrying with the same session, `key` and inputs returns
the original id. [`annotate`](#show-and-annotate) leaves viewer notes without
starting a discussion or sending feedback.

### reply_to_thread

To claim a thread before starting on it:

```json
{ "thread_id": "th_9", "claim": true, "key": "take-th-9" }
```

To reply and change its state:

```json
{
  "thread_id": "th_9",
  "body": "Expired rows are now deleted on read, and there is a test for it.",
  "state": "addressed",
  "key": "th_9-fixed"
}
```

Once a comment is published, the reader can ask any agent, including the one
that made the fix, to resolve or reopen the discussion. This works on review
and standalone threads. Each call returns the updated `thread`. A `body` adds a
reply and can accompany any one of these actions.

| Request for `th_9` | Command | Effect |
| --- | --- | --- |
| `{"thread_id":"th_9","state":"resolved"}` | `rvw reply th_9 --state resolved` | Resolve an open, addressed or declined discussion. |
| `{"thread_id":"th_9","state":"open"}` | `rvw reply th_9 --state open` | Reopen a resolved, addressed or declined discussion. |
| `{"thread_id":"th_9","release":true}` | `rvw reply th_9 --release` | Give up your session's claim. Other agents can find the open thread immediately. |

Only open threads can be claimed, addressed or declined. Omitting `claim` or
passing `claim: false` leaves a claim alone. Leaving the open state clears it.
A claim also lapses when its session goes quiet. If another session holds the
claim, the call fails with that session's name. An explicit release requires your
own live claim. Use `release: true` without a state or `claim: true`. Resolve or
reopen without requesting a claim. You can do either on an unclaimed thread or
one you already hold.

An answer leaves the discussion active. Closing or withdrawing the review ends it.
Held comments stay private. If any part of a call fails, the whole thread stays
unchanged. Asking for its current state again is a conflict. Retrying a successful
call with its original key returns its first result.

`thread.state_changed` and `thread.claimed` record `by: "agent"` and the calling
`session`. An explicit release has `claimed_by: null`. Expiry has the same value
with `by: "system"`. Actionable waits skip the caller's own changes. The thread's
optional `state_session` names the agent that set the current state.

**Keys and callers** *(proposed)*. A `key` is optional. Without one, each call runs independently,
even with identical input. A supplied key must be nonempty and is remembered per session and
per tool. The reader's own list calls can use keys without an agent session. Their keys are
separate from every agent's and scoped per tool. Repeating a call with the same key and the
same content returns the first result. The same key with different
content is refused, since it means two different calls were given one name. The session is a name
the agent's client carries, from its environment or `--session`, and not the MCP connection. So an
agent keeps its claims and its keys across a reconnect, and when it moves between tool calls and
commands. Keys also cover amendments, claims and withdrawals. A failed call leaves its key
available. Removing a review erases its saved requests and results. Retrying one of its keys
then reports the removal, so a delayed retry cannot recreate the review.

### submit_revision

```json
{
  "review_id": "rv_7f3a",
  "head": "HEAD",
  "notes": "Deletes expired sessions on read.",
  "addresses": ["th_9"],
  "key": "sessions-to-db-2"
}
```

`base` is optional and only needed after a rebase. `items` is optional: without it, the existing
items, including later additions, carry onto the new head. An explicit list
[keeps the reader's additions](#replacing-items-proposed) even when the agent sends `[]` *(proposed)*.
`addresses` moves the listed threads to *addressed* and ties them to this revision.
The response has the same shape as `submit_review` and lists which check-offs
carried over.

### show and annotate

All three viewer tools take either `repo` or `review_id`. A repository matches both exploration
and review windows. A review matches only that review. The CLI uses the current directory
unless you give `--repo` or `--review`. As with review operations, identify the caller with
`RVW_SESSION`, `--session` or `caller`. An optional `agent` on `show` and `annotate` supplies
a display name alongside that session.

`get_context` (`rvw context`) returns the most recently used matching window's `view` handle,
`repo`, `snapshot` (the saved exploration or review and revision, or both), `at`, `compare`,
`head_commit`, `base_commit`, and configured `files`. A live side has no commit id. The file
and current item's note are `file` and `note`. In source view, `visible` gives the first and
last visible line on each side. `target` gives the active path, side, line, column and line
text. `selection` gives the source `side` used for copying, even when the pointer is on the
other side. Its `start` and `end` use one-based lines and Unicode scalar columns. The end is
exclusive, so selecting through the newline on line 5 ends at line 6, column 1. With
`whole: true`, both line numbers are inclusive and both columns are 1. This includes the
last line ending if present. Absent targets and selections are null. While rows load,
the viewer reports the visible lines it has and a null target or selection if the
corresponding row or selection boundary is missing. It updates the current view as
the rows arrive.
The viewer marks code locally as the pointer moves. It reports the new target
and visible lines after 100 ms of quiet, so a call during movement can still see the previous
position. Switching files and acknowledging a `show` do not wait for the pointer to stop.
If a report is lost, the viewer sends its current position on the next successful event
poll after input settles. A newer report supersedes the lost one. Closing the window
stops retries.
When `show` changes the snapshot, both `show` and `get_context` report the new pickers and
filters immediately. The file, note, visible lines, target and selection are null until the
viewer reports them for that snapshot.

A call can include `view` (`--view`) to keep using the same window. A closed handle or one
outside the requested repository or review gives an error. A call without a handle opens a
matching window if necessary. The result then has `opening: true` and a handle that works
while the window loads. The file and pointer details arrive when the window reports them.

The desktop app has one window. If another launch arrives while it is still opening
a destination, the window opens the last destination it receives and retires the
earlier handle. A later call can reopen the earlier destination with a new handle.

Browser launches for different windows can overlap. Each keeps its own destination
and queued commands. Up to 64 viewer launch files can await pairing at once. If all
64 are pending, the next launch fails and the earlier files remain available.

If the system opener fails, the CLI or MCP call returns its error. The daemon retires
that handle immediately unless the viewer has already registered. A concurrent call
waits for the launch result or registration, then checks which window the reader is
using again. If the launch result is lost, automatic routing waits at most five seconds
from the initial request before choosing another window.

While a window opens, the viewer retries a failed launch request, snapshot read or
initial registration up to three times for connection and server errors. The delays are
250 ms, 500 ms and one second. Navigation supersedes a pending read. If startup still
fails, the viewer reports the error and closes the handle so another call can open a
fresh window. If that close is lost, a window that has not registered within five seconds
drops out of automatic routing. Its handle still works for up to a minute from launch.

The daemon keeps shows in order until the window acknowledges them. A window opened
by `show` starts on the comparison used to check its locations. It can display the first
file while a checked location loads. In a new or existing window, choosing a file during
the load cancels the pending jump, its reason and its filters. If you stay on the same
snapshot, later shows still open the comparisons their locations were checked against
and apply their filter changes to the filters you kept. Leaving the snapshot discards
undelivered moves even if you return to that snapshot before they arrive.

A brief disconnect can resume on the same handle. If the connection drops while a
comparison loads, the viewer retries that show when it reconnects. Choosing a file
during the interruption still cancels the jump. A lost acknowledgement alone does
not repeat a move. If the load repeatedly loses its connection or gets a server error,
the viewer reports the error after three retries and moves on to the next show.

For example, an agent can show a list of places in the window the owner has open.

```json
{
  "repo": "/work/app",
  "view": "vw_3kd1",
  "title": "The transaction system",
  "locations": [
    {
      "path": "src/ledger/transaction.rs", "lines": [18, 64],
      "quote": "pub struct Transaction {",
      "reason": "The record itself, and the states it moves through."
    },
    {
      "path": "src/ledger/commit.rs", "lines": [40, 112],
      "quote": "fn commit(",
      "reason": "Where a transaction is applied. The retry budget is enforced here."
    }
  ]
}
```

`show` can also change what the window is showing and what it is compared with, with or without
locations:

```json
{ "repo": "/work/app", "at": "sessions-to-db", "compare": "main" }
```

`at` and `compare` each take a branch, a tag, a commit, or `"working-tree"`. `compare` also takes
`"none"` to turn the diff off, and in a review `"base"` or a revision number to compare with
the review's base or an earlier revision. Leaving either out leaves it as it is. On the command
line this is `rvw show --at <revision> --compare <revision>`. In a review, what is on screen can
change this way, and check-offs and the response still belong to the review's own comparison.

The viewer has separate *At* and *Compare with* pickers. *Previous revision* compares
with the immediately preceding submission. Earlier ones are in *Compare with*.
*Revision* switches the submission being read. *Submitted* restores that submission's
original view. Changing `compare` alone leaves `at` in place.

`show` also sets the [file filters](ui.md#filters) of the explorer in that window:

```json
{
  "repo": "/work/app",
  "files": { "include": "^src/", "exclude": "test|\\.lock$", "contains": "SessionStore", "lacks": "deprecated", "changed": true }
}
```

Each field is one filter. A field left out stays as it is, `null` turns that filter off, and
`"files": null` turns all five off. The `lacks` field keeps searchable files without the given
literal text. Like `contains`, it ignores case and accepts up to 4096 bytes. The command-line
flags are `--include`, `--exclude`, `--contains`, `--lacks`, `--changed` and `--no-filters`.
The panel then reads as if the owner had typed it,
and the owner can change it again.

The rule behind `at`, `compare` and `files`: whatever the owner can set about what the window
shows, an agent can set while the owner is looking at it
([D30](decisions.md#d30-file-filters-in-the-explorer)). `get_context` reports all three.

`view` is the handle `get_context` returned, and is optional. One location with no title opens
that place. Adding `narration` to each location and `"tour": true` makes the list a tour. The
result returns `locations` in order, each with a `status` of `found`, `corrected` or `unverified`.
The same check applies to the `notes` returned by `annotate`.

Give a repository-relative path, an inclusive pair of one-based lines and optionally `side`
(`head` by default, or `base` for the left side). A quote starts anywhere on the first line and
can span lines within the range. The daemon checks the displayed snapshot after applying the
pickers. It matches exact text with CRLF and LF treated alike. A unique match within 80 lines
can move the start while keeping the range length. A missing, blank or repeated quote, an
invalid range, an unavailable file or a missing comparison side leaves an unverified entry.
The viewer skips those entries when stepping through a list. Lists retain the snapshot they
were checked against.

The CLI accepts `--locations` and `--notes` as JSON arrays, file names or `-` for stdin. Each
call can send up to 256 places. Use `--title` for a list, `--tour` for a narrated tour, and
`--set` for notes. Sending notes again replaces the named set. The same caller session can
clear it with `--set NAME --clear`. Set names belong to a review or, in exploration, to the
repository. The daemon saves them outside the repository and checks them again when the
displayed snapshot changes. Clearing a set also removes its unverified notes.

To leave notes on code, and to clear them:

```json
{
  "repo": "/work/app",
  "set": "Transaction system",
  "notes": [
    {
      "path": "src/ledger/commit.rs", "lines": [71, 79],
      "quote": "if attempts > budget {",
      "body": "The retry budget. It is per transaction, not per account."
    }
  ]
}
```

```json
{ "repo": "/work/app", "set": "Transaction system", "clear": true }
```

### Attaching a code index

Use `attach_index` to supply prebuilt [SCIP navigation](code-intelligence.md#tier-1-a-precise-index)
for reviews and explorations of a snapshot. Give the absolute local paths to
the repository and export and the revision used to produce the export.

```json
{"repo":"/work/project","commit":"HEAD","file":"/work/exports/index.scip"}
```

The result includes the resolved `commit`, `tree`, generating `tool`, and the counts
of `documents` and usable `occurrences`. A failed import leaves an earlier attachment in
place. `detach_index` takes `repo` and `commit`, and returns `commit`, `tree` and `removed`.
For either operation use a commit id, a Git revision, or `WORKTREE` for the current
working tree. Keep the export outside the working tree when indexing dirty files.
The command line accepts relative paths and defaults to the current repository.

## How feedback reaches the agent

Agents can wait for feedback or pick it up later. A third option, callbacks, is planned.

**1. Waiting inside the session (the default for blocking reviews).** The agent calls
`wait_for_feedback` or `rvw wait` in a loop. Each call waits for feedback or a timeout.

**2. Picking up later (the default for non-blocking reviews).** The agent does not wait. At the
start of later work in the repository, an agent calls `list_reviews` with `open_threads: true` and
finds anything you left. A planned session-start hook would tell a new session about open
threads in its repository.

**3. A callback (optional, later).** An orchestrator registers a URL with the review and the daemon
posts each event to it. This suits agents that run outside an interactive session.

**Comments made with no review** belong to the repository
([review-model.md](review-model.md#comments-with-no-review)). They reach agents the second way:
`list_reviews` with `open_threads: true` returns them beside the reviews that have open threads.
`reply_to_thread` works on them as on any thread, and
`wait_for_feedback` can name a repository in place of a review, for an agent that wants to hear
about new ones as they are made. The cursor holds a position for a repository as it does for a
review.

### What waiting costs

A human may take hours to respond. Calling the tool again after each timeout can cost a
model turn. Three things keep that cost down.

- The daemon sets the wait length. Per-client tuning is planned after measurement.
- The default `until` wakes the agent only for actionable events.
- For long waits, an agent can run `rvw wait` as a background command where its client supports
  background tasks. The command exits on feedback or the poll deadline. The agent consumes
  no turns while it runs.

Newer revisions of MCP include a tasks extension for long-running calls. Where clients support it,
it could replace the loop. Comparing tokens per hour across clients remains future work.

A blocking review looks like this:

```mermaid
sequenceDiagram
    participant A as Agent
    participant D as Daemon
    participant H as Human

    A->>D: get_guidelines(repo)
    D-->>A: rubric and option sets
    A->>D: submit_review(mode: blocking)
    D-->>A: review id, links
    A->>H: "Review ready" with the links

    loop until a response
        A->>D: wait_for_feedback(cursor)
        H->>D: checks off an item
        H->>D: asks to delete the expired row at session.rs 61-64
        D-->>A: the thread event and a cursor
        A->>D: reply_to_thread(claim)
        A->>A: starts the fix
    end

    H->>D: chooses Request changes
    D-->>A: response.set, after the undo window
    A->>D: submit_revision(new head, addresses th_9)
    D-->>A: which check-offs carried over

    loop until a response
        A->>D: wait_for_feedback(cursor)
        H->>D: resolves the thread
        H->>D: chooses Approve
        D-->>A: response.set
    end
    A->>A: merges
```

A non-blocking review is shorter:

```mermaid
sequenceDiagram
    participant A as Agent
    participant D as Daemon
    participant H as Human
    participant B as A later agent

    A->>D: submit_review(mode: non_blocking)
    D-->>A: review id and links
    A->>H: "For your information" with the links
    A->>A: carries on, or the session ends
    H->>D: reads later, leaves a suggestion
    B->>D: list_reviews(repo, open_threads: true)
    D-->>B: the review and its open thread
    B->>D: reply_to_thread(claim), then the fix
    B->>D: submit_review(follows: the earlier review)
```

### What the agent is told to do

The points below summarise the workflow. Use `rvw guidance show` for the current
instructions, tool descriptions and guidelines. A person can [change that text](configuration.md#what-agents-are-told-is-configuration-too).
See [Written for capable agents](#written-for-capable-agents).

- The guidelines hold this repository's rubric, which the owner may have changed. They are worth
  reading before the first submission there.
- The agent sets the options the review offers, because it knows what it is asking and what it
  will do with each answer. Leaving them out gives the defaults.
- A blocking review means the owner wants to see the work before it goes further, so merging or
  building on it waits for their response while the review remains blocking.
  The owner can make it informational or ask the agent to amend its mode.
  The chosen label, detail and note explain
  what to do next. A choice such as *Use B* can start a new revision.
- Feedback may arrive before the response. Starting on it at once is fine. A revision is the way to
  send fixes, as soon as there is something worth re-reading.
- A revision keeps the owner's check-offs and threads. A withdrawn review goes to the owner's
  history with them, and a new review starts without them. So fixes go in a revision, and
  withdrawing is for work that is being abandoned or replaced.
- A response moves the review to history. The owner can also tell the agent their choice
  or ask it to close the review. Closing ends discussion and prevents further revisions.

How the agent orders its work, when it revises and what it puts in a note are its own judgement.

## The command line

The command line is a first-class interface for agents, not a fallback for those without MCP.
Every tool has a command with the same fields, and there are reasons an agent may prefer it:

- **It costs no context until it is used.** MCP tools sit in an agent's tool list in every
  session. A command is known by one line and described by `rvw help` when needed.
- **It works wherever there is a shell**, in any agent client, in scripts and in git hooks.
- **A long wait can run in the background.** `rvw wait` runs outside the time limits clients put on
  tool calls. Each call returns one page or a timeout.
- **It composes.** Output is JSON with `--json`, input can be a file or standard input, and exit
  codes mean something.

### Calling a command (proposed)

`rvw help` and command help use the same descriptions as MCP. `--schema` prints the full
operation contract offline. Results are JSON by default. `--json` is also accepted.
Exit 0 means success, 1 means the gate denied the commit, and 2 means a call failed.
Local usage and transport errors go to stderr.

```sh
export RVW_SESSION=expiry
rvw submit --input review.json
rvw status rv_1
rvw wait rv_1 --response
rvw reply th_1 --body "Fixed in the next revision"
rvw revise rv_1 --head HEAD --addresses th_1
rvw wait rv_1 --response
rvw gate HEAD --review rv_1 --revision 2 --option approve
```

`--input -` reads one JSON object from standard input. Flags generally override
individual fields. For `rvw thread start` and `rvw reply`, give each JSON field once. Values supplied
in more than one place must agree, including a positional thread id, `--thread`
and `thread_id` in the input.
For `rvw amend`, give each JSON field once. The review id, revision, mode, caller
and key must agree wherever you supply them.
Use dashes for underscores, `--review` for `review_id`, `--thread` for `thread_id` and
`--watch-session` for the session being watched. `--items` accepts an array, a file or
`-`. Supply multiple ids as an array or comma-separated list. Required repository paths
default to the current directory on the command line. For `add-items` and `wait`, give
the repository explicitly when it is the target. `--base null` drops a comparison
on a revision. To name a branch literally called `null`, use JSON input.
A local Git hook can run the last command without setting a session. Supply the
review id, revision number and expected option id from the workflow you want to
check. Option ids are local to a revision. A hook that wants `approve` must know
which review offered it and what it meant there. The CLI supplies the request
name `gate` if needed. Checking leaves registration and claims unchanged.

**Upgrading a hook.** An old `rvw gate HEAD` call exits 2 with usage guidance.
Add all three selectors. Missing or conflicting selectors fail the call. Values
given twice through JSON, flags or a positional commit must agree, and each JSON
field can appear only once. A valid check exits 1 when the expected answer is
absent, held for undo, on an older revision or on a withdrawn review. A pending
blocking review of the same tree still prevents a match. Making that review
informational lifts its block, but it still needs a delivered answer to satisfy
a hook that names it. Closing a review
preserves a delivered answer. The JSON result contains `allowed` and `tree`.

Bare `rvw` starts the daemon and prints help. Use `rvw open --browser` for the browser.
Opening a path captures the selected snapshot. A paired browser opens
`/#explore=<id>`. The running desktop window adds a navigation number before the
fragment so each handoff loads a fresh document, even while the queue is starting.
The capture id stays in the fragment.
Use `--browser` to go directly to the browser. A fragment can only name an existing capture.

A trailing `:number` selects a one-based line unless the literal path exists. Prefix names
that coincide with commands with `./`. A directory inside a repository opens the first file
under that path. With no `--at`, the default is `WORKTREE` (`HEAD` for a bare repository).
Use `rvw . --compare HEAD` for uncommitted changes. Comparisons are direct and resolve
local commits once, including branches, tags and commit ids.

The agent commands below assume `RVW_SESSION` is set as in the example above. You can
also put `--session NAME` before the command.

| Command | Does |
| --- | --- |
| `rvw uninstall [--dry-run]` | Removes installed client entries (proposed) |
| `rvw sessions [--history]` | Lists active browser sessions or includes ended sessions and delivered response ids (proposed) |
| `rvw sessions revoke <id>` or `rvw sessions revoke all` | Revokes browser access (proposed) |
| `rvw install [--dry-run]` | Adds the MCP server for [supported clients](zero-setup.md#what-happens-on-a-new-machine) and opens the browser for pairing. |
| `rvw serve` | Runs the daemon in the foreground. Normally it is started on demand. |
| `rvw stop` | Stops the daemon if it is running. |
| `rvw mcp` | Runs the stdio MCP shim |
| `rvw <path>[:line] [--browser]` | Opens a directory or file in the viewer, the way `code .` does: `rvw .`, `rvw src/auth`, `rvw src/auth/session.rs:61`. Inside a git repository it opens that repository's working tree, with the explorer at the path given. A directory that is not in a repository opens too, without comparisons. |
| `rvw` | Starts the daemon and prints help. Opening the queue is planned. |
| `rvw open [--browser] [review]` | Opens the queue or review in the running window, otherwise pairs a browser. `--browser` always uses the browser. |
| `rvw <path> [--at <revision>] [--compare <revision>]` | Opens the repository at any commit, compared with any other |
| `rvw submit --base main --head HEAD --items items.json` | Submits a review |
| `rvw decide rv_7f3a --revision 2 --option approve --close` | Records the offered approval and closes the review. Omit `--close` to allow further revisions or omit `--option` to close without a new answer. |
| `rvw add-items --review rv_7f3a --revision 1 --items items.json` | Adds items to a review |
| `rvw add-items --repo . --items items.json` | Adds items to a repository list |
| `rvw reading-list set --repo . --title "How sessions expire" --items items.json` | Writes or replaces a repository list |
| `rvw reading-list get --repo .`, `rvw reading-list remove --repo .` | Reads or removes the repository list |
| `rvw guidelines` | Prints the rubric, the option sets and the review policy for a repository |
| `rvw thread start --input -` | [Publish one comment on a review or exploration](#start_thread) |
| `rvw reply <thread>` | [Reply, claim, release or change the thread state](#reply_to_thread) |
| `rvw amend rv_7f3a --revision 2 --mode non_blocking` | Makes the pending review informational. Use `--mode blocking` to ask the agent to wait. You can also amend the title, summary or items. |
| `rvw revise`, `rvw withdraw`, `rvw list` | The other review operations, each matching the tool of the same purpose |
| `rvw wait <review>` | Waits for feedback or the poll deadline. `--response` selects the response or end of review. |
| `rvw status <review> [--revision <number>]` | Prints the requested revision and the current summary as JSON. Defaults to the latest revision. |
| `rvw context`, `rvw show`, `rvw annotate` | The viewer operations: what you are looking at, showing places in your window, leaving notes on code. See [assistant.md](assistant.md#any-agent-can-drive-the-viewer). |
| `rvw guidance show` | Prints everything an agent is told |
| `rvw assistant connect --from-env <NAME>` | **Planned.** Hands a key from your shell's environment to the daemon, as the connection for the assistant. See [zero-setup.md](zero-setup.md#connecting-the-assistant). |
| `rvw gate <commit> --review <id> --revision <number> --option <id>` | Exits 0 if this exact answer was delivered on the latest revision of this review, its eligible head tree matches the commit in this repository, the review was never withdrawn and no blocking review of the tree is pending. See [D4](decisions.md#d4-enforcing-a-blocking-review). |
| `rvw config search`, `get`, `set`, `unset`, `list`, `schema`, `log`, `undo` | Finds and changes settings. See [configuration.md](configuration.md#the-commands). |
| `rvw index attach <commit> <file> [--repo DIR]` | Attach or replace a [prebuilt SCIP index](#attaching-a-code-index). |
| `rvw index detach <commit> [--repo DIR]` | Remove the attachment and refresh parser answers. |

The command is `rvw`. `rvm` was considered and rejected because it is Ruby Version Manager's command.

### Which operations are where

Rows marked *Planned* describe possible future interfaces.

| Operations | MCP tool | Command |
| --- | --- | --- |
| The review loop: guidelines, submit, revise, wait, withdraw, list | Yes | Yes |
| Start a published discussion on a review or exploration | `start_thread` | `rvw thread start` |
| Reply, claim, release, address, decline, resolve or reopen a discussion | `reply_to_thread` | `rvw reply` |
| Inspect the latest or a saved review revision | `get_review` | `rvw status` |
| Change the mode, title, summary or items of a pending review | `amend_review` | `rvw amend` |
| Record a choice, close the review, or both | `record_review_decision` | `rvw decide` |
| Add to a review or repository reading list | `add_items` | `rvw add-items` |
| Write, replace, read or remove a repository list | `set_reading_list`, `get_reading_list`, `remove_reading_list` | `rvw reading-list set`, `get`, `remove` |
| Settings search, get, list, set and unset | `find_settings`, `change_settings` | `rvw config search`, `get`, `list`, `set`, `unset` |
| Open a directory, file or line for exploration | No | `rvw <path>[:line] [--at REV] [--compare REV]` |
| The viewer: context, show, annotate | Yes | Yes |
| *Planned.* Reading code at a snapshot (the read tools in [assistant.md](assistant.md#how-it-works)) | Yes, when the set is turned on | `rvw code <operation>`, for example `rvw code search` |
| Settings history and undo, the settings schema, `rvw guidance show` | No | Yes |
| Attach or remove a prebuilt SCIP index | `attach_index`, `detach_index` | `rvw index attach`, `rvw index detach` |
| *Planned.* Connecting the assistant from the shell | No | `rvw assistant connect --from-env` |
| The gate | No. It is run by a hook or a script | Yes |
| Installing, uninstalling, managing browser sessions, starting or stopping the daemon, opening the UI | No. These are done by a person or a script, and are not part of what an agent is offered | Yes |

Both interfaces are generated from one table of operations, so that they cannot drift apart.

## The UI's API

Browser POSTs require an exact same-origin `Origin` header and reject an Authorization
header. Requests under `/owner/` also require `X-Rvw-Browser`.
`POST /pair` exchanges a single-use ticket in the body for `{"session":"…"}`.
The client uses same-origin fetch with cookies omitted and redirects disabled.

The review client long polls `/owner/events` once per window. Start with an empty
object and send back the returned `version` and `after` on subsequent requests. A new
version signals a state change. Reload `/owner/inbox` (its `queue`, `history` and
`repositories`) and the revision on screen. On reconnect do the same. Private actions
such as checks and holds also wake readers. Agent feedback cursors stay separate.

The same reply includes `events` from the settings log. An omitted `after` starts at the
current position, including policy comparisons still in progress. Pass `after: 0` to read
from the beginning. Keep the returned position across reconnects so changes with their
actor and policy warnings appear in order. Use `/owner/undo_settings` with the change
`id` to undo it. The client uses this combined poll in place of the settings-only one.

`/owner/opened`, `/owner/close_review` and `/owner/undo_response` each take `review_id`
and return `received: true`. Opening clears the new activity indicator. Closing moves a
review to history. Undo cancels the held response during the undo window.

`/owner/amend_review` takes `review_id`, the displayed `revision`, a `mode` of
`blocking` or `non_blocking` and an optional retry `key`. It returns `received: true`.
The reader can change only the mode through this route. The same
[amendment checks](#amend_review) apply. A conflict returns 409. Reload the
displayed revision and inbox after a change or conflict.

`/owner/get_review` returns the revision and its private checks. `/owner/get_reading_list`
takes `repo` and returns `list` and `checks`. The owner views keep the code location under
`target` alongside each item's optional `section`. `/owner/add_items` accepts the same flat
items and destination as `add_items`, records human authorship and returns the added core
items. While exploring, the viewer also sends `exploration_id` so the daemon can check
the addition against the displayed snapshot. `/owner/remove_own_item` takes the list
destination, an `item` id and an optional retry `key`. It removes an owner addition and
returns `received: true`. Both operations work on a repository list or the current
revision of a review.

`/owner/check_item` takes the destination (`repo` or both `review_id` and `revision`), the id
in `item`, a boolean `read` and the complete `target` object from the row the reader saw.
Copy it from `revision.items` or `list.items` in the owner view, or from the owner addition
result. For example, to clear a check-off on a range, send
`{"review_id":"rv_1","revision":1,"item":"one","target":{"path":"checks.rs","lines":[[1,3]]},"read":false}`.

Both checking and unchecking require `target` (400 if absent or not an object). The store
compares it with the item's prepared target in the same transaction as the change. A changed
target returns 409 and a removed item returns 404. In either case refresh the list and checks
with `/owner/get_review` for that revision or `/owner/get_reading_list` for that repository.
Let the reader decide again after seeing the new list.

`/owner/comment` takes `review_id`, `revision`, `body` and an optional code
`anchor`, and returns `thread_id`. Omit the anchor for the whole review or supply a
path and side for the whole file. A selection can look like this.

```json
{"review_id":"rv_1","revision":1,"body":"What if the clock moves back?",
 "anchor":{"path":"src/expiry.rs","side":"head","lines":[6,6],"columns":[3,9]}}
```

The daemon takes the quote from the saved code. An agent reads the words of the
comment and decides what to do. An old thread can still carry its original label.
Summary counts use `open_threads` for every open, published thread.

These paired reader operations return `{"received":true}`.

| POST | Input | Effect |
| --- | --- | --- |
| `/owner/human_reply` | `thread_id`, `body` | Add a reply as the reader |
| `/owner/resolve` | `thread_id`, `resolved` | Resolve a published thread or reopen it with false |
| `/owner/hold_comments` | `review_id`, `hold` | Set delivery for future comments |
| `/owner/publish` | `review_id` | Release all held comments and replies across revisions |

`/owner/get_review` includes the requested revision's threads, including held
comments, the switch in `entry.hold_comments` and a review-wide `held_comments`
count. The agent sees only published comments.

`/owner/respond` takes `review_id`, `revision`, the
`option` id and an optional `note`. The client also sends the complete option it showed
in `displayed`. When supplied, the store checks it against the offered choice in the
same transaction, including its id, label and description. A receipt acknowledges the held answer. Delivery
waits for the undo window and publishes held comments.

When a window is connected, a browser visiting a review or item link gets a public
landing page. Its authenticated `POST /owner/open_link` takes a `path` like
`/r/rv_a/it_1` and returns `{"opened":true}` after the window acknowledges the
navigation. Only review and item paths are accepted. If the window is gone or the
browser has no session, the page retries with `?browser` to load the regular client.
The window marks its own navigations with `X-Rvw-Window` to skip the landing page.
That header only selects the public page. It grants no access.

The web client uses the daemon’s owner API for live updates, file rows, tree listings,
search, navigation and feedback. It authenticates with the paired browser or desktop session.
The [viewer API](viewer-api.md) describes how to read snapshots and comparisons.
