# MCP interface

Agents do everything through MCP: submit a review, wait for feedback, reply, submit fixes. This
document lists the tools and shows how feedback reaches an agent. Names and fields are proposals.

## Design rules

- **Few tools, short descriptions.** Every tool description costs the agent context in every
  session. The whole surface is about ten tools.
- **Results are compact.** A tool returns ids, counts and warnings, not file contents. Agents
  already have the code.
- **Every call that creates something takes an idempotency key.** Repeating a call after a lost
  response returns the thing that was already created.
- **State is the truth, events are notifications.** `get_review` always returns the current state.
  An agent that lost its cursor loses nothing.
- **Plain tool calls only.** The design does not depend on server-to-client notifications, sampling
  or any optional MCP feature, because client support for those varies.

## Transport

The daemon serves MCP over streamable HTTP on the loopback interface. For clients that prefer to
launch a process, `rvw mcp` is a stdio server that forwards to the daemon and starts it if it is not
running. Both need the daemon's token, which lives in a file in the user's config directory. The
stdio shim reads it for you.

The official Rust SDK, `rmcp`, provides both transports. MCP itself is still changing, so the first
milestone includes a spike that checks transport and timeout behaviour in the clients that matter
(see [roadmap.md](roadmap.md#spike-3-mcp-client-behaviour)).

## Tools

| Tool | Purpose |
| --- | --- |
| `get_guidelines` | Returns the priority rubric, the note limits and the gate rules for a repository. Call before submitting. |
| `submit_review` | Submits a code change for review |
| `amend_review` | Changes the title, summary or items of a review that has no verdict yet |
| `submit_revision` | Adds a new pair of commits to an existing review, after fixes |
| `get_review` | Returns the current state: status, marks, threads, verdict |
| `wait_for_feedback` | Waits for events past a cursor |
| `reply_to_thread` | Replies to a thread and optionally marks it addressed or declined |
| `withdraw_review` | Takes a review back |
| `list_reviews` | Lists reviews for a repository, with filters such as "has open threads" |
| `attach_index` | Attaches a precise code index for a commit (optional, see [code-intelligence.md](code-intelligence.md#tier-1-an-attached-index)) |

Other kinds of review add `ask_question` and a generic `submit`. They are described in
[extensibility.md](extensibility.md#what-agents-call).

A later addition lets a coding agent show you places in the viewer (`show_locations`, `start_tour`),
using the same tools as the built-in assistant. See
[assistant.md](assistant.md#the-same-tools-for-outside-agents).

### submit_review

```json
{
  "repo": "/home/me/dev/app",
  "base": "main",
  "head": "HEAD",
  "compare": "merge_base",
  "mode": "blocking",
  "title": "Move sessions from memory to the database",
  "summary": "Sessions now survive a restart. Expiry is checked on read. All tests pass; the new table has a migration and a rollback.",
  "items": [
    {
      "path": "src/auth/session.rs",
      "priority": "high",
      "lines": [[41, 97]],
      "note": "Replaces the in-memory session map with a database table. Expiry is now checked on read instead of by a sweeper. Check the read path at line 61."
    },
    {
      "path": "migrations/0042_sessions.sql",
      "priority": "high",
      "note": "New table and its rollback. The index on expires_at is what the cleanup job relies on."
    },
    {
      "path": "src/auth/mod.rs",
      "priority": "medium",
      "note": "Wires the new store into the login and logout handlers."
    },
    {
      "path": "Cargo.lock",
      "priority": "low",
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
| `base`, `head` | Any git revision. Resolved to commit ids on submission. |
| `compare` | `merge_base` (default) or `direct`. See [review-model.md](review-model.md#what-is-compared). |
| `mode` | `blocking` or `non_blocking` |
| `items[].lines` | Optional. Line ranges on the head side, inclusive. `base_lines` points at removed code. |
| `items[].symbol` | Optional alternative to `lines`: a symbol name such as `SessionStore::load`. The daemon resolves it to a range. |
| `session` | A label for the agent session, shown in the UI so you can tell which conversation asked |

The response:

```json
{
  "review_id": "rv_7f3a",
  "url": "http://127.0.0.1:4810/r/rv_7f3a",
  "base_commit": "9c1e…",
  "head_commit": "4b77…",
  "stats": { "files": 21, "added": 1840, "removed": 312 },
  "items": [
    { "id": "it_1", "path": "src/auth/session.rs", "url": "http://127.0.0.1:4810/r/rv_7f3a/it_1" }
  ],
  "warnings": [
    { "code": "unlisted_files", "count": 3, "paths": ["src/util/time.rs", "tests/common.rs", "README.md"] },
    { "code": "range_outside_change", "item": "it_2", "lines": [10, 14] }
  ],
  "cursor": 1041
}
```

Warnings do not reject the submission. Unlisted files are added to the review by the daemon. The
agent can fix the list with `amend_review`.

### Links

Every review and every item has a stable URL. The agent pastes the review URL, or a list of item
URLs, into the chat. Opening an item URL opens the file at that item's first range, with the item's
note shown and the file revealed in the explorer.

### wait_for_feedback

```json
{ "review_id": "rv_7f3a", "cursor": 1041, "timeout_s": 60, "until": "event" }
```

The call returns as soon as there is at least one event after the cursor, or when the timeout
passes. `until: "verdict"` returns only when the review reaches a verdict or ends.

```json
{
  "events": [
    { "seq": 1042, "type": "item.marked", "item": "it_2", "state": "accepted" },
    {
      "seq": 1043,
      "type": "thread.created",
      "thread": {
        "id": "th_9",
        "intent": "must_fix",
        "path": "src/auth/session.rs",
        "side": "head",
        "lines": [61, 64],
        "quote": "if session.expires_at < now {\n    return None;\n}",
        "comments": [{ "by": "human", "body": "This leaves the expired row in the table. Delete it here or the table grows forever." }]
      }
    }
  ],
  "cursor": 1043,
  "status": "in_review",
  "verdict": null,
  "timed_out": false
}
```

The timeout is kept below the tool-call timeout of common clients. When it passes, the tool returns
`timed_out: true` with the same cursor and the agent calls again.

### reply_to_thread

```json
{
  "thread_id": "th_9",
  "body": "Expired rows are now deleted on read, and there is a test for it.",
  "state": "addressed",
  "revision": 2
}
```

### submit_revision

```json
{ "review_id": "rv_7f3a", "head": "HEAD", "notes": "Deletes expired sessions on read. Addresses th_9." }
```

`base` is optional and only needed after a rebase. The response has the same shape as
`submit_review` and lists which marks carried over.

## How feedback reaches the agent

There are three ways. All read the same event log.

**1. Waiting inside the session (the default for blocking reviews).** The agent calls
`wait_for_feedback` in a loop. Each call is a long poll: it holds until something happens. This
works in every MCP client because it is an ordinary tool call.

**2. Picking up later (the default for non-blocking reviews).** The agent does not wait. At the
start of later work in the repository, an agent calls `list_reviews` with `open_threads: true` and
finds anything you left.

**3. A callback (optional, later).** An orchestrator registers a URL with the review and the daemon
posts each event to it. This suits agents that run outside an interactive session.

A blocking review looks like this:

```mermaid
sequenceDiagram
    participant A as Agent
    participant D as Daemon
    participant H as Human

    A->>D: get_guidelines(repo)
    D-->>A: rubric and limits
    A->>D: submit_review(mode: blocking)
    D-->>A: review id, links, cursor
    A->>H: "Review ready" with the links

    loop until a verdict
        A->>D: wait_for_feedback(cursor)
        H->>D: accepts an item
        H->>D: must-fix comment on session.rs 61-64
        D-->>A: events, new cursor
        A->>A: starts the fix
    end

    H->>D: verdict: changes requested
    D-->>A: verdict event
    A->>D: reply_to_thread(addressed)
    A->>D: submit_revision(new head)
    D-->>A: which marks carried over

    loop until a verdict
        A->>D: wait_for_feedback(cursor)
        H->>D: resolves the thread, accepts the item
        H->>D: verdict: approved
        D-->>A: verdict event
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
    B->>D: reply_to_thread and submit_revision
```

### What the agent is told to do

The tool descriptions carry the workflow, so it does not depend on each repository's agent
instructions:

- Read the guidelines before the first submission in a repository.
- In a blocking review, do not merge or continue past the reviewed work until the verdict is
  `approved`.
- Feedback may arrive before the verdict. It is fine to start on must-fix threads at once. Submit a
  revision when a verdict asks for changes, or sooner if every open thread is addressed.
- Never withdraw and resubmit to clear feedback. Submit a revision.

## The command line

Every tool has a CLI form for scripts, hooks and agents without MCP.

| Command | Does |
| --- | --- |
| `rvw install` | Adds the MCP server to the agent clients found on the machine. The only setup step. |
| `rvw serve` | Runs the daemon. Normally it is started on demand. |
| `rvw mcp` | Runs the stdio MCP shim |
| `rvw submit --base main --head HEAD --items items.json` | Submits a review |
| `rvw wait <review>` | Blocks until there is feedback; `--verdict` waits for the verdict |
| `rvw status <review>` | Prints the current state as JSON |
| `rvw gate <commit>` | Exits 0 if no blocking review containing the commit is unapproved. For git hooks and CI. |
| `rvw open <review>` | Opens the review in the UI |

`rvw` is a working name.

## The UI's API

The web client uses an HTTP API on the same daemon, backed by the same core operations as the MCP
tools, and one event stream for live updates. It adds the read paths that agents do not need: file
rows and tokens for the viewer, tree listings for the explorer, and navigation queries. That API is
specified when the client is built.
