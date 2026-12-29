# Agents

Agents reach the daemon two ways, and neither is a fallback: MCP tools, served over stdio by
`rvw mcp`, and the `rvw` command. Both come from one operation table. The command costs no
context until used, works from any shell, script or hook, and `rvw wait` can run outside a
client's time limit on tool calls.

Each operation's contract comes from the code: `rvw <command> --schema` (offline) and `rvw help`.
`rvw guidance show [--repo <path>]` prints exactly what an agent is told.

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
| Record the reader's choice, close, or both | `record_review_decision` | `rvw decide` |
| List reviews and open threads, or the inbox across repositories | `list_reviews` | `rvw list` |
| Start a published discussion | `start_thread` | `rvw thread start` |
| Reply, claim, release, address, decline, resolve, reopen | `reply_to_thread` | `rvw reply` |
| Change or discard a comment that the reader holds, given its text | none: done by a person | `rvw thread edit` |
| Add to a review's or the repository's reading list | `add_items` | `rvw add-items` |
| Write, read or remove the repository reading list | `set_reading_list`, `get_reading_list`, `remove_reading_list` | `rvw reading-list set`, `get`, `remove` |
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

Opening a path with `rvw .` prints how the window or browser opens, then navigation. It starts
the browser after that, or before it in a repository with more than 60,000 files, and nothing
waits for pairing.
While the person types in the window, a notice there offers the page instead of opening it. The
command line says so, and `get_context`, `show` and `annotate` answer with `offered` while the
notice is there. If the notice goes without being opened, the `view` ends with it.
`get_context`, `show` and `annotate` return the same information in `navigation` on both
interfaces. Each entry names a project with an indexer by language and directory, with the
`state` of its index for the displayed snapshot. `guidance` says what that means and what to do.
An entry has none if one before it says the same. A `show` that opens a window on a repository
with more than 60,000 files leaves `navigation` out, because its files are still being listed.
The next answer has it. The texts are settings:

| `state` | Setting | An offer |
| --- | --- | --- |
| `not_built`, `stale` | `guidance.navigation`, `guidance.index.stale` | No. The window makes the offer, once. An agent builds if the person has asked for an index |
| `not_built`, `stale` after a yes | `guidance.index.kept` | No. The window builds it by itself |
| `declined` | `guidance.index.declined` | No. The person said no to an index here, or to any |
| `failed`, `cancelled` | `guidance.index.` and the state | No. With the start and the end of the error, which `list_indexers` has in full. They hold for the code that the build ran on |
| `building` | `guidance.index.building` | No. Any build in this repository counts, as only one runs at a time |
| `attached` | `guidance.index.attached` | No |
| `other_code`, `no_git`, `unavailable` | `guidance.index.` and the state | No. No build would help for this code |

If the caller's path and its usual install directory lack a tool that the build needs,
`guidance.index.missing` takes the place of the text.
A project is left out when indexes stored for another language or directory
answer for at least half of its source, as an attached file can.
Packages that are not installed appear in `warnings`, as in the answer to a build
request and under `parser` in `list_indexers`. So do files without precise answers, if they are ten or more and
a tenth of the project's, and a project that only one side of a comparison has an index for. What concerns several projects
is said with the first and names the others.

The indexer languages are `rust`, `typescript` (also `javascript`), `python`, `go` and `java`.
A build [finds the projects](using.md#precise-index-projects) in the repository and runs one
after another, Rust first and then the largest first. One failure leaves the others running or
queued. `builds` reports each project and `build` gives the first. A request builds up to
`index.max_projects`; `left_out` names the rest, and building again continues with them.
`note` counts the projects inside those named. Each gets a build of its own if the outer index
leaves it out. `partly_covered` in `list_indexers` names those an index answers for with fewer
than nine in ten of their files. `unanswered` counts a project's files that no index answers for, and
`warnings` names where they are.
Wait with `list_indexers` or `rvw index list --wait`, optionally with a number of seconds. With `repo`, its `parser` names the projects without a current index, with the same `state` except `declined`. An index attached as `prebuilt` does not count there, though it can answer for their files.
Cancelling stops the remaining work for the repository.

Set `language` (`--language` on the command line) to build, attach or detach just one, and
`project` to build or detach the index of one directory, such as `web`, or `.` for the root.
Attach infers the language from a known producer. Other exports share a single slot,
`prebuilt`, unless you name the language. Detach with neither removes all indexes for
the specified snapshot. Removing an indexer leaves its indexes attached.

Each import checks the [SCIP limits](using.md#precise-index-limits) separately.
`attach_index` and `rvw index attach` report failures directly. For builds, read
`error` or the `attached` report in `list_indexers` or `rvw index list`. Check
`skipped` and `skipped_files` for omitted files, and `misplaced` for files with a name that a build
left to the parser because it was not where the indexer said, up to ten and how many more. Sources over 2 MB have no
internal navigation. For a limit error, raise the named settings within their range or
export a narrower project. A failed replacement keeps the previous attachment.

A build reuses an index only when its saved tree and the hashes of inputs outside the
tree still match, and this version would import the same from it. Until it is built again an
older index keeps answering as before. If inputs change while indexing, `list_indexers` reports a failed build.
Build again once the files settle. A commit that leaves the files as they are does not matter. A cached result for the same repository leaves any running
build visible to `list_indexers` and `cancel_index_build`. Both install and build use the
caller's proxy settings and the system trust store, or the PEM bundle in `SSL_CERT_FILE` when set.

## Rules across tools

**Opening a project.** `show` with just `repo` (`rvw show --repo <path>`) opens the working tree
without a comparison, or `HEAD` in a bare repository. If the project is already open, it keeps
the reader's current view.

**Sessions.** The agent token authenticates the caller. Each `rvw mcp` connection gets its own
name. On the command line, `RVW_SESSION`, `--session` or `caller` gives the name, and the same name
keeps claims and retry keys across commands and connections. `rvw submit` works without one: it
makes up a name and returns it as `session`. With a `key`, the name comes from the repository and
all arguments, so repeating the exact call is a retry and any other call is a new review.
Annotations, waits, `list --open-threads` and the other operations under **Retries** need a name,
because each command is a new process and only the name connects them. Standalone commands such as
`rvw show` and `rvw index attach` work unnamed. Unnamed CLI settings changes are recorded as `command_line`.

**Retries.** Calls that create or change something take an optional `key`: submit, amend, revise,
withdraw, decide, start a thread, reply, add items, and set or remove the reading list. A failed
call leaves its key free. After a review is
removed, a retry reports the removal instead of recreating it. Without a key each call runs anew.

**State.** State is the truth and events are notifications: the later event wins, and `get_review`
always returns the current state. A failed call changes nothing it touched. A call that names a
`revision` needs the latest one; an older revision, a withdrawn or closed review, or a list
replaced in the meantime fails as a conflict and changes nothing.

**Amending from a submission.** `amend_review` takes everything `submit_review` does, so one file
serves both. An amendment changes the mode, title, both reasons, summary and items, and only
the ones it gives. `repo`, `head`, `base`,
`compare`, `agent`, `session`, `follows` and `options` have to match the review, and a value that
does not is refused, never ignored. An item keeps its tick when the file gives its `id`. A branch or
`WORKTREE` counts by the code it names now: once that has moved, leave it out to keep amending, or
send the new code as a revision. Of files the snapshot left out, only the listed names are compared,
not what is in them, and of a large untracked file only its size. A file name that is not UTF-8 can
count as a difference between a commit and `WORKTREE`: leave `head` out then. `head` and `base` are
resolved together, so the same head on another history can be refused for its merge base. On the
command line, a flag and the file that give the same field have to agree.

**The reason for a change.** `why` on a submission is stored beside its summary, and the reader sees
it first. Later revisions keep both. `why` on a revision is the reason for that revision, shown before its
notes and returned as `notes_why`. An amendment corrects each under its own name: `why` is always the
reason for the change, whichever revision it names, and `notes_why` that revision's own. Its reply gives both.

**Policy.** A repository can require a blocking review for itself or for paths a revision touches.
A request for `non_blocking` is then overridden on submit and revise, and refused on amend.

**The cursor.** Pass back the cursor from your last wait, also while it is still null. It
keeps a position per review and repository, because one position would lose events when the watched
set changes: a review it has not seen starts from its beginning. Cursors never expire. Push waits
replay only work still available.

**Paths.** MCP needs absolute paths; the command line resolves relative ones from its
directory. A directory inside a working tree selects that tree's root, and file paths are relative
to it. Linked worktrees and submodules have their own reviews, lists and gates. A submodule that is
not checked out, or that `.gitmodules` lists under a misspelled path, is refused, so that a review
never goes to the outer repository by mistake.
Reviews, guidelines and the gate need a Git working tree, which a bare repository lacks; reading
lists, open threads and repository waits also work in a plain directory. A call that names a review
or a thread can also give its repository. It is a check, and another repository is refused. The
filesystem root, the home directory and missing directories are refused.

**A `show` that did not arrive.** `get_context` has `not_shown` when the last `show` of the
calling session did not reach the screen. Its next `show` that arrives clears it. Only the project
that the `show` was for has it. A command without a session name hears of the last one of any agent.
While the person writes in the window, `show` answers with `offered`, and `not_shown` has `offered`
for as long as the notice there waits.

**Quotes.** The daemon quotes the saved source, not the caller's text. `show` and `annotate` match
a quote with CRLF and LF alike, may move its start to a unique match nearby, and report each place
as `found`, `corrected` or `unverified`. An unverified place cannot be opened, and its `problem`
says why. A place in `show` can leave the quote out, and is then found by its lines.

**What stays with the reader.** Drafts, held comments and answers still in the undo window are
private; agents see published comments and delivered answers. `rvw thread edit` takes the text of
the held comment that it changes, so it tells nobody what is held. Check-offs are the reader's to set.
An item with several ranges has `progress` in `get_review` and `get_reading_list`, which says
what the reader has ticked ([D39](decisions/reviews.md#d39-agents-can-read-the-readers-ticks)).
An agent may record the reader's decision, or resolve and reopen threads, at the reader's
request. Items the reader added stay the reader's ([D33](decisions/reviews.md#d33-an-item-the-owner-added-is-the-owners)).

**Feedback.** Feedback arrives by waiting, the usual way for a blocking review, or later through
`list_reviews` with `open_threads`, for non-blocking work and comments made outside a review. Run
long waits as `rvw wait` in the background. Everything works through plain tool calls; nothing
depends on server notifications, sampling, tasks or input requests, because client support varies.

**Files that may have changed.** Where only a Git filter or encoding could tell, `submit` and
`revise` warn `maybe_changed` (side, count, sample paths), `head.maybe_changed` keeps the paths in
`get_review`, and a refusal for want of changes names them. `git add` settles it.

**What is next.** While a blocking review has no answer, `next` in the result of `submit_review`,
`amend_review`, `submit_revision` and `get_review` gives the call that waits, for the agent's
interface, and the number of open discussions. Questions, requests and the answer reach the agent
only through that call. An agent that ends its reply sooner is asked to say so, and to have the
person write to it once they have answered. For an agent that was asked only to submit and stopped,
they are saved with the review, and `get_review` shows them later.
`get_review` gives `next` only to the session that submitted the review.
`rvw submit`, `amend` and `revise` also print it on standard error, after the JSON.
The texts are the `guidance.next.*` settings.

**Listening for pushes.** Watch the repository for standalone exploration, or the
review or submitting session for review feedback. These feeds are separate. A push is a
`thread.created` event with `thread.comments[0].push` set. The question is its `body`.
With no question, explain the selection. Several listeners may see it.
Claim `thread.id` before or with the answer
(`rvw reply <thread> --claim --body …` or `reply_to_thread` with `claim: true` and `body`)
so one answer appears beside the code.

`thread.original.quote` is the selection. `thread.original.source` gives the saved
path, side, lines, any columns, commit and file content ID. A working tree or plain
directory has a null commit. The checkout may have changed since the reader opened it.
For a review, `thread.original.data` locates the same text on `thread.revision`, which
can differ from the custom comparison the reader saw. Older pushes lack `source`.
A reader's comment on code outside the review has a null `original.data`. Its `quote` and
`source` say where it was written, which can be a file the review does not hold.

A fresh push wait offers unanswered pushes again, including after a disconnect or restart.
A published agent reply answers a push. Another listener’s claim holds it until release or
expiry. Only open discussions in active reviews or standalone exploration are available.
The cursor continues the same listener until the daemon restarts. Ordinary waits still
include answered pushes. Each filter has its own cursor. Push waits also report closure,
withdrawal and removal.

**What agents are told** is configuration
([D19](decisions/principles.md#d19-mechanism-in-the-core-behaviour-in-configuration)). Changed
instructions and tool descriptions reach clients that connect afterwards; changed guidelines are
seen at once.

**The person's standing instructions** are the text in `guidance.custom_instructions`, empty by
default and up to 1,000 characters. They come first in the MCP server instructions and in command
help, as last saved when a client connects. Together with Review Master's default instructions
they stay within 2,048 characters, where some clients stop reading; `get_guidelines` has the
full guidance. `standing_instructions` in the result of
`submit_review`, of `show` with `repo` and of any other call that opens a project always has the
current text; `rvw .` prints it last, because agents overlooked it above the rest, and
`rvw sessions` prints it on standard error, because some stopped there. Other
results leave it out, so reading and steering cost nothing extra. Without it, whether to build
an index is the person's choice.

**Reading settings.** The whole registry fills an agent's context, so only a setting asked for by
name comes with everything about it. A search or a list of modified settings gives key, label and
value, and a request with no search gives the groups with their sizes. A long value is cut
and then called `value_start`, so that the cut text is not saved back as the setting.

**Changing settings.** A batch is validated whole and applied together; a refused value comes with the
accepted values ([keys are stable](requirements.md#settings)). Port and connection settings wait
for a restart and say `restart: true`. `repo` (`--repo`) scopes a change to that repository. Undo
by change id, so agents do not undo each other; an undo is refused, naming the later change, if
the setting changed since.

**The gate** ([D4](decisions/reviews.md#d4-enforcing-a-blocking-review)). `rvw gate` needs the review,
revision and option, because option ids are local to a revision. It allows only that answer on
the latest revision of a review in this repository whose tree matches the commit, with no pending
blocking review of that tree. Withdrawn never passes, closing keeps the answer, an answer in its
undo window counts as pending, and a rebase or squash that keeps the files still matches.

Snapshots with omissions follow [requirements.md](requirements.md). `pre-push` is the dependable
hook; `pre-merge-commit` skips fast-forward merges and hand-resolved conflicts, and the gate does
not work in hosted CI.

**Exit status** of a command: 0 success, 1 the gate denied, 2 the call failed. A change that was
made is a success even if its reply could not be written, so that a retry does not make it twice.

## Limits an agent can hit

Limits held in settings are named by key; `find_settings` with `keys` gives the value and range.

| Limit | Value or setting | What happens |
| --- | --- | --- |
| A line to `rvw mcp`, a command's `--input` | 2 MiB | The line gets a parse error and the shim reads on; the command fails |
| An explicit indexer install | 10 min for the download plus the usual 90 s per call | `rvw index install` and `install_indexer` wait for the verified installation. A timed-out request cannot publish a release later. |
| Other calls | 90 s | The call fails. A write that timed out has an unknown outcome, so retry it with its key |
| A held wait | `server.wait_ms` | Returns `timed_out: true` with the same cursor |
| Events per wait | 100 | `more: true`; wait again at once |
| Every wait slot busy | `server.retry_ms` | The wait returns nothing new after that pause; wait again |
| A thread claim | `review.claim_ms` | Lapses without activity; the session's activity, a wait included, renews it |
| The reader's undo window | `review.undo_ms` | While an answer is held, decide, close and mode changes conflict |
| Line ranges per item | 256 (`lines` plus `base_lines`) | The item is refused |
| A thread anchor's quoted text | 64 KiB | Refused |
| Places per `show` or notes per `annotate`; a `contains` or `lacks` filter | 1–256; 4,096 bytes | Refused |
| Correcting a quote's position | within 80 lines | Otherwise the place is `unverified` |
| Viewer windows waiting to open | 64 | The next launch fails |
| Snapshot and comparison budgets | `git.*` | A working-tree capture warns `paths_omitted` (side, count, sample paths); a comparison's line `stats` are null |
| A repository settings file | 256 KiB | The file is ignored with a warning |
| The indexer and the processes it starts, a Gradle daemon or .NET build server included | `index.memory_mb`, `index.timeout_minutes`; one at a time | Exceeding a limit stops the build. A warning reports when memory cannot be measured. |
| Waiting on a build with `list_indexers` | 60 s | Returns the build as it is then; ask again |
