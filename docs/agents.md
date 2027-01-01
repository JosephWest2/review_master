# Agents and CLI reference

Looking to connect a coding agent? Start with [Connect an agent](../README.md#connect-an-agent) and [Work with agents in your window](using.md#work-with-agents-in-your-window).

Agents talk to the daemon through two first-class interfaces built from one operation table: MCP tools over stdio (`rvw mcp`) and the `rvw` CLI. Run `rvw <command> --schema` for an operation's contract, or `rvw guidance show [--repo <path>]` for the exact instructions agents receive.

## Which operations are where

| Operation | MCP tool | Command |
| --- | --- | --- |
| Read the rubric, policy and default answers | `get_guidelines` | `rvw guidelines` |
| Ask for a reading of a snapshot or comparison | `submit_review` | `rvw submit` |
| Change mode, title, reasons, summary or items of the pending revision | `amend_review` | `rvw amend` |
| Send fixes as a new revision | `submit_revision` | `rvw revise` |
| Read a revision, its answer and threads | `get_review` | `rvw status` |
| Wait for feedback | `wait_for_feedback` | `rvw wait` |
| Listen for unanswered pushes in reviews | `wait_for_feedback` with `until: "push"` | `rvw wait <review> --until push` |
| Listen for unanswered pushes during exploration | `wait_for_feedback` with `repo` and `until: "push"` | `rvw wait --repo <path> --until push` |
| Take back a review | `withdraw_review` | `rvw withdraw` |
| Record the reader's response, close, or both | `record_review_decision` | `rvw decide` |
| List reviews and open threads, or the inbox across repositories | `list_reviews` | `rvw list` |
| Start a published discussion | `start_thread` | `rvw thread start` |
| Reply, claim, release, address, decline, resolve, reopen | `reply_to_thread` | `rvw reply` |
| Change or discard a comment that the reader holds, given its text | none: done by a person | `rvw thread edit` |
| Add to a review's or a repository's reading list | `add_items` | `rvw add-items` |
| Write, read or remove a repository's reading lists | `set_reading_list`, `get_reading_list`, `remove_reading_list` | `rvw reading-list set`, `get`, `remove` |
| Open a repository, read and steer the window | `get_context`, `show`, `annotate` | `rvw context`, `rvw show`, `rvw annotate` |
| Attach a SCIP file; detach by language, project or all | `attach_index`, `detach_index` | `rvw index attach`, `rvw index detach` |
| Build every project or one, list or cancel builds | `build_index`, `list_indexers`, `cancel_index_build` | `rvw index build`, `list`, `cancel` |
| Fetch or delete a language's indexer | `install_indexer`, `remove_indexer` | `rvw index install`, `remove` |
| Find settings; change or unset several in one batch | `find_settings`, `change_settings` | `rvw config search`, `set` |
| Get one setting, list settings, unset one | none: use `find_settings` with `keys` or `modified`, and `change_settings` with no value | `rvw config get`, `list`, `unset` |
| Settings registry, change log, undo; what agents are told | none | `rvw config schema`, `log`, `undo`; `rvw guidance show` |
| Check a commit against an answer | none: run by a hook or script | `rvw gate` |
| Open a path for exploration | none | `rvw <path>[:line] [--at] [--compare] [--browser]` |
| Install, uninstall, browser sessions, serve, stop, open, the MCP server | none: done by a person or script | `rvw install`, `uninstall`, `sessions [revoke]`, `serve`, `stop`, `open`, `mcp` |

Add any new operation to both `crates/server/src/operations.rs` and this table.

## Rules across tools

- **Sessions.** The agent token authenticates callers; a session name links their work. Each `rvw mcp` connection gets one. On the CLI, pass `--session` or `RVW_SESSION` to preserve claims and retry keys across commands and connections (`rvw submit` invents and returns `session` if omitted).
- **Retries.** Calls that write to a review, discussion, or reading list accept an optional `key` so repeats are idempotent. Failed calls leave keys unused; retrying after a review is removed reports that instead of recreating it.
- **State.** State is truth and events are notifications: `get_review` returns current state, failed calls change nothing, and calls specifying `revision` require the latest one. Stale revisions, closed/withdrawn reviews, or replaced lists return a conflict.
- **Amending from a submission.** `amend_review` accepts the same payload as `submit_review` so one submission file serves both. It updates only the title, reasons, summary, mode, or items that are given; review-level fields (code, author, etc.) must match and are refused otherwise, never silently ignored.
- **Reasons.** `why` explains the whole change and displays before the summary; on a revision it explains that revision (`notes_why`).
- **Policy.** When a repository requires blocking reviews for itself or touched paths, `non_blocking` is overridden on submit/revise and refused on amend.
- **Cursors.** Pass back the cursor returned by your last wait. It tracks positions per review and repository (never expires, one cursor per filter) so changing the watched set never drops events.
- **Pushes.** A push is a `thread.created` event with `thread.comments[0].push` set and the question in `body` (if empty, explain the selection). Review and exploration pushes arrive on separate feeds. Claim `thread.id` before or with your reply when multiple listeners exist. New listeners receive all unanswered pushes; `thread.original.source` captures what the reader saw even if the checkout changed or the file is outside the review.
- **Paths.** MCP requires absolute paths; a directory inside a working tree resolves to that tree's root. Linked worktrees and submodules have separate reviews, lists, and gates, and uninitialized submodules are refused so that a review never goes to the outer repository by mistake. Reviews and `rvw gate` require a working tree; reading lists and repository waits also work in plain directories.
- **Quotes.** The daemon quotes saved snapshots rather than caller text. `show` and `annotate` tag each location `found`, `corrected`, or `unverified` (unverified locations cannot open).
- **Showing.** While the reader is typing, `show` queues in a notice and returns `offered` (`get_context` reports `not_shown` when your last `show` did not reach the screen). Writing or adding to a repository list displays it unless `quiet` is set, or queues in a notice while a review is open, because the list is not part of the review.
- **Explanation lists.** `set_reading_list` begins a new list and returns `list_id` to change, add to, read, or remove it by (without `list_id`, it overwrites the session's own list of the same title). Other list calls take the session's last list, or the newest list for reads and additions ([D43](decisions/reviews.md#d43-each-explanation-has-a-reading-list-of-its-own)).
- **Responses without an option.** Readers may finish without picking an option (`option: null`, approving nothing); read `note` and threads for what they want. Repository-configured answers appear in `repository.option`. An agent recording a response without an option for the reader must give a `note`.
- **Reader privacy and ownership.** Drafts, held comments, and responses inside the undo window stay private (`rvw thread edit` requires the held comment's current text so it reveals nothing). Only readers toggle check-offs, though agents can read them ([D39](decisions/reviews.md#d39-agents-can-read-the-readers-ticks)). Reader-added items stay theirs ([D33](decisions/reviews.md#d33-an-item-the-owner-added-is-the-owners)). Agents may record decisions or resolve/reopen threads only at the reader's request.
- **Waiting.** Poll feedback via `wait_for_feedback` / `rvw wait`, or check later via `list_reviews` (`open_threads`). Run long waits as `rvw wait` in the background; nothing relies on MCP server notifications, sampling, or tasks, because clients differ in what they support. While a blocking review awaits an answer, `next` gives the wait call.
- **Indexes.** Opening a project reports index status in `navigation`. The window offers builds; agents build when asked (`language` / `project` build or detach a subset; wait via `list_indexers`). With `repo`, `parser` names the projects without a current index, and `partly_covered` / `unanswered` report gaps. See [indexes.md](indexes.md).
- **Agent guidance.** Configurable ([D19](decisions/principles.md#d19-mechanism-in-the-core-behaviour-in-configuration)). Edits to instructions and tool descriptions apply to new client connections; guideline edits apply immediately. `guidance.custom_instructions` comes first and, with default instructions, fits within 2,048 characters (where some clients stop reading).
- **Settings.** Only settings requested by key return full metadata so registries do not flood context. Truncated values return as `value_start` to prevent saving partial text. Batches validate and apply atomically; `repo` scopes a change to one repository; undo takes a change id and fails if the setting changed since.
- **The gate** ([D4](decisions/reviews.md#d4-enforcing-a-blocking-review)). `rvw gate` passes only when the commit's tree matches the latest revision of the named review in this repository with the expected option and no pending blocking review of that tree (withdrawn reviews fail, closing preserves the answer, undo-window answers count as pending, and null options are denied with `reason`). Tree-preserving rebases or squashes still match. Install in `pre-push` (`pre-merge-commit` misses fast-forwards and manual conflict resolutions); not usable in hosted CI.
- **Exit status.** `0` success, `1` gate denied, `2` call failed. A completed mutation exits `0` even if stdout fails, preventing duplicate retries.

## Limits an agent can hit

Use `find_settings` with `keys` to inspect setting values and ranges.

| Limit | Value or setting | What happens |
| --- | --- | --- |
| Input line to `rvw mcp` or CLI `--input` | 2 MiB | Refused |
| Single call timeout | 90 s (`install_indexer` +10 min) | Fails; a write that timed out has an unknown outcome, so retry it with its `key` |
| Held wait duration | `server.wait_ms` | Returns `timed_out: true` with same cursor |
| Events per wait | 100 | Returns `more: true`; wait again immediately |
| Thread claim duration | `review.claim_ms` | Expires on inactivity; session activity (including waits) renews it |
| Reader undo window | `review.undo_ms` | Decide, close, and mode changes conflict while held |
| Line ranges per item | 256 (`lines` + `base_lines`) | Item refused |
| Places per `show`, notes per `annotate` | 256 | Refused |
| Quote position correction | ±80 lines | Beyond that, marked `unverified` |
| Index build | `index.memory_mb`, `index.timeout_minutes` | Build stopped |
