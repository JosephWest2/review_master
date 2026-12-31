# Agents

Agents reach the daemon two ways, and neither is a fallback: MCP tools, served over stdio by `rvw mcp`,
and the `rvw` command. Both come from one operation table. `rvw <command> --schema` prints an operation's
contract, and `rvw guidance show [--repo <path>]` exactly what an agent is told.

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

A new operation goes into `crates/server/src/operations.rs` and into this table.

## Rules across tools

**Sessions.** The agent token authenticates the caller, and a name connects its work. Each `rvw mcp`
connection gets one. On the command line `RVW_SESSION` or `--session` gives it, and the same name keeps
claims and retry keys across commands and connections. `rvw submit` without one makes up a name and
returns it as `session`.

**Retries.** Calls that write to a review, a discussion or a reading list take an optional `key`, so that a
repeat is no second change. A failed call leaves its key free. After a review is removed, a retry says
so and does not create it again.

**State.** State is the truth and events are notifications: `get_review` always returns the current
state. A failed call changes nothing. A call that names a `revision` needs the latest one. An older
revision, a closed or withdrawn review, or a list that was replaced meanwhile is a conflict.

**Amending from a submission.** `amend_review` takes what `submit_review` does, so one file serves both.
It changes the title, reasons, summary, mode and items that are given. What belongs to the review, such
as its code and author, has to match and is refused otherwise, never ignored.

**Reasons.** `why` is the reason for the whole change and is shown before the summary. On a revision it
is that revision's own, returned as `notes_why`.

**Policy.** A repository can require a blocking review for itself or for paths that a revision touches. A
request for `non_blocking` is then overridden on submit and revise, and refused on amend.

**The cursor.** Pass back the cursor from your last wait. It keeps a position per review and repository,
because one position would lose events when the watched set changes. It never expires. Each filter has
its own.

**Pushes.** A push is a `thread.created` event with `thread.comments[0].push` set, and its question is
the `body`. With no question, explain the selection. A push from a review and one from standalone
exploration arrive in separate feeds. Several listeners can see one, so claim `thread.id` before or with
the answer. A new listener is offered every push that nobody answered. `thread.original.source` says what
the reader saw, also if the checkout has changed since or the review does not hold the file.

**Paths.** MCP needs absolute paths. A directory inside a working tree stands for the root of that tree.
Linked worktrees and submodules have reviews, lists and gates of their own, and a submodule that is not
checked out is refused, so that a review never goes to the outer repository by mistake. Reviews and the
gate need a working tree. Reading lists and repository waits also work in a plain directory.

**Quotes.** The daemon quotes the saved source, not the caller's text. `show` and `annotate` report each
place as `found`, `corrected` or `unverified`, and one that is unverified cannot be opened.

**Showing.** While the person writes in the window, a `show` waits there in a notice and answers with
`offered`. `get_context` has `not_shown` when the session's last `show` did not reach the screen.
Writing or adding to a repository's list shows it too, unless `quiet` is given. While a review is on
screen, that waits in a notice as well, because the list is not part of the review.

**A list for each explanation.** `set_reading_list` begins a new list, and its answer has the `list_id`
to change, add to, read or remove it by. Without one it writes the session's own list of the same title
again. The other calls then take the session's last list, or to read and add the newest one
([D42](decisions/reviews.md#d42-each-explanation-has-a-reading-list-of-its-own)).

**A response without an answer.** The reader can finish without choosing. `option` is then `null`, `note`
and the threads say what they want, and nothing is approved. An answer from the repository is in
`repository.option` instead. An agent that records one for the reader gives a note.

**What stays with the reader.** Drafts, held comments and answers in the undo window are private.
`rvw thread edit` takes the text of the held comment that it changes, so it tells nobody what is held.
Check-offs are the reader's to set, and agents can read them
([D39](decisions/reviews.md#d39-agents-can-read-the-readers-ticks)). An agent may record the reader's
decision, or resolve and reopen threads, at the reader's request. Items the reader added stay the
reader's ([D33](decisions/reviews.md#d33-an-item-the-owner-added-is-the-owners)).

**Waiting.** Feedback arrives by waiting, or later through `list_reviews` with `open_threads`. Run long
waits as `rvw wait` in the background. Nothing depends on server notifications, sampling or tasks,
because clients differ in what they support. While a blocking review has no answer, `next` in a result
gives the call that waits.

**Indexes.** Opening a project says in `navigation` what state its index is in and what to do about it.
The window makes the offer to build one, and an agent builds if the person has asked for an index.
`language` and `project` build or detach a part. Wait with `list_indexers`. With `repo`, its
`parser` names the projects without a current index, and `partly_covered` and `unanswered` say what an
index leaves out. What a project needs is in [indexes.md](indexes.md).

**What agents are told** is configuration
([D19](decisions/principles.md#d19-mechanism-in-the-core-behaviour-in-configuration)). Changed
instructions and tool descriptions reach clients that connect afterwards, changed guidelines at once. The
person's own words are in `guidance.custom_instructions`. They come first, and with the default
instructions stay within 2,048 characters, where some clients stop reading.

**Settings.** The whole registry would fill an agent's context, so only a setting asked for by name comes
with everything about it. A long value is cut and then called `value_start`, so that nobody saves the cut
text. A batch is validated whole and applied together. `repo` limits a change to that repository. Undo
goes by change id, and is refused if the setting changed since.

**The gate** ([D4](decisions/reviews.md#d4-enforcing-a-blocking-review)). `rvw gate` allows only the
given answer, on the latest revision of a review in this repository whose tree is that of the commit,
with no pending blocking review of the tree. A withdrawn review never passes, closing keeps the answer,
and an answer in its undo window counts as pending. It denies a response without an answer, and `reason`
says so. A rebase or squash that keeps the files still
matches. Use `pre-push`: `pre-merge-commit` skips fast-forward merges and conflicts resolved by hand. The
gate does not work in hosted CI.

**Exit status** of a command: 0 success, 1 the gate denied, 2 the call failed. A change that was made is
a success even if its reply could not be written, so that a retry does not make it twice.

## Limits an agent can hit

`find_settings` with `keys` gives the value and range of those that are settings.

| Limit | Value or setting | What happens |
| --- | --- | --- |
| A line to `rvw mcp`, a command's `--input` | 2 MiB | Refused |
| A call | 90 s, `install_indexer` 10 minutes more | It fails. A write that timed out has an unknown outcome, so retry it with its key |
| A held wait | `server.wait_ms` | Returns `timed_out: true` with the same cursor |
| Events per wait | 100 | `more: true`; wait again at once |
| A thread claim | `review.claim_ms` | Lapses without activity; the session's activity, a wait included, renews it |
| The reader's undo window | `review.undo_ms` | While an answer is held, decide, close and mode changes conflict |
| Line ranges per item | 256 (`lines` plus `base_lines`) | The item is refused |
| Places per `show`, notes per `annotate` | 256 | Refused |
| Correcting a quote's position | within 80 lines | Otherwise the place is `unverified` |
| An index build | `index.memory_mb`, `index.timeout_minutes` | The build is stopped |
