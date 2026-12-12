# Review model

This document defines the things Review Master stores and the rules that govern them. It is
independent of the technology choices.

It describes the model as it applies to a code change, which is the first kind of review. The parts
that are the same for every kind, and how other kinds plug in, are in
[extensibility.md](extensibility.md).

## Vocabulary

| Term | Meaning |
| --- | --- |
| Review | One request for a human to look at something an agent did. Has a kind, a mode, a status and one or more revisions. |
| Kind | What is being reviewed. `code` here; `question` and others later. |
| Revision | One snapshot to read and, usually, a base to compare it with. A review gets a new revision each time the agent pushes fixes. |
| Item | An entry in the reading list: a file, optional line ranges, a priority and a note. |
| Unlisted item | Changed code the agent did not put in the reading list. The daemon adds it. |
| Mark | Your decision on an item: accepted or needs changes. |
| Thread | A comment anchored to code, with replies. |
| Response | Your answer to the whole review. For a code change it is a **verdict**: approved or changes requested. |
| Event | A numbered record of something that happened, delivered to agents. |

```mermaid
erDiagram
    REPO ||--o{ REVIEW : has
    REVIEW ||--|{ REVISION : has
    REVIEW ||--o{ ITEM : lists
    REVIEW ||--o{ THREAD : has
    REVIEW ||--o{ EVENT : emits
    REVISION ||--o| RESPONSE : "answered by"
    REVISION ||--o{ FILE_CHANGE : contains
    ITEM }o--o| FILE_CHANGE : "covers hunks of"
    ITEM ||--o| MARK : receives
    THREAD ||--|{ COMMENT : contains

    REVIEW {
        string id
        string kind "code, question, ..."
        string mode "blocking or non_blocking"
        string status "pending, responded, withdrawn, closed"
        string title
        string summary
        string scope "the repository"
        string agent
        string session
        string follows "an earlier review, optional"
    }
    REVISION {
        int number
        string base_requested
        string base_commit "the effective base"
        string head_commit
        string compare "merge_base or direct"
    }
    ITEM {
        string id "stable across revisions"
        string path
        string priority "high, medium, low or unlisted"
        string ranges "line ranges, optional"
        string note "about three sentences"
    }
    MARK {
        string state "accepted or needs_changes"
        int revision
    }
    THREAD {
        string intent "must_fix, suggestion, question or note"
        string state
        string anchor "summary, quote and data"
        string claimed_by
    }
    RESPONSE {
        string outcome "approved or changes_requested"
        string body "a note, and any gate override"
    }
    EVENT {
        int seq
        string type
    }
```

## What is compared

The viewer can show any snapshot of the code, compared with any other or with nothing (see
[code-intelligence.md](code-intelligence.md#snapshots-and-comparisons)). A review pins one such
view, so that the reading list, the marks and the approval all refer to the same thing.

A revision names a **head** and, almost always, a **base**. The agent may pass any git revision (a branch, a tag,
`HEAD~20`, a commit id). The daemon resolves both to commit ids when the review is submitted and
uses those ids from then on, so the review does not move if a branch moves.

There are two ways to compare:

- `merge_base` (the default) shows what head changed since it forked from base. This is what a pull
  request shows. The daemon stores both the base the agent asked for and the effective base, which
  is the merge base. If the two commits have no common ancestor, or more than one, the submission is
  refused with a message saying so, and the agent can use `direct`.
- `direct` shows the exact difference between the two trees.

**A review with no base** is allowed. It asks you to read code as it is, with no change involved:
a module the agent wants you to understand before a decision, or a guided reading of unfamiliar
code. The items point at files and ranges, there are no hunks to cover, and the gate is simply the
items.

The series of commits between base and head does not matter. An agent that took 20 commits to do the
work submits the two ends.

**Work that is already merged** is reviewed the same way, because only the two commit ids matter:

| How it was merged | Base | Head |
| --- | --- | --- |
| Merge commit `M` | `M^1` | `M` |
| Squash commit `S` | `S^` | `S` |
| Fast-forward or rebase | the tip of the target branch before | the tip after |

**Work that is not committed** can be submitted too, with `head: "WORKTREE"`. Agents often finish
with a dirty tree, and many are told not to commit without being asked. The daemon snapshots the
working tree (tracked changes and untracked files that are not ignored) into a commit object that is
on no branch. It does not touch the index, the working tree or any branch. Untracked files are
included only up to a size and count limit. Anything over the limit is left out and named in a
warning, so that build output or a stray secrets file does not end up in a git object.

**Pinning.** The daemon creates a ref for each commit under `refs/review-master/` in the repository.
Without it, git could delete the commits during garbage collection once a branch is rebased or
removed. The refs are deleted when the review is archived. Those refs, and the snapshot commit
above, are the only things the daemon writes to a repository.

## Items

An item tells you where to look and why. It has:

- a **path** at head (or at base, for a deleted file; for a renamed file either path is accepted);
- optional **line ranges**, when only part of the file deserves the priority;
- a **priority**: high, medium or low;
- a **note** of about three sentences. It says what this is, why it matters, and, when useful,
  what to check. The length is for the reader, who is scanning a list. A longer note is accepted
  and shown folded after the first few lines. It is not refused.

A file can have several items, for example one high-priority range and a low-priority item for the
rest. The file shows the highest priority among its items. Within a priority, the order in which the
agent listed the items is the suggested reading order.

An example note:

> Replaces the in-memory session map with a database table. Expiry is now checked on read instead of
> by a sweeper, so an expired session lives until someone uses it. Check the read path at line 61.

### Nothing is hidden

The agent chooses the order. It does not choose what you see or what you have to check. The unit of
coverage is the **hunk**: a contiguous block of changed lines. When a review is submitted, the
daemon compares the items against the real diff:

- An item with no line ranges covers every hunk in its file. An item with ranges covers the hunks
  those ranges touch.
- **Every hunk no item covers goes into an unlisted item.** A changed file with no item at all
  becomes one unlisted item. A file the agent listed with a narrow range gets an unlisted
  *rest of file* item for its other hunks. Unlisted items have their own section in the reading
  list, their count is always visible in the review header, and in a blocking review they have to be
  marked like any other item.
- A line range that touches no changed line is kept but flagged, since the agent may be pointing at
  context on purpose.
- An item for a file that did not change is allowed and labelled *context*. It is how an agent says
  "read this unchanged function to understand the change". It covers no hunks and needs no mark.

## Priorities and the rubric

Priorities only help if you and the agents mean the same thing by them. The rubric is the shared
definition. Agents can fetch it over MCP, and the UI shows it next to the reading list.

### Default rubric

**High: read every line.** Use it when any of these is true:

- It changes behaviour on a path where a mistake is expensive: authentication and permissions,
  money, deleting or migrating data, concurrency, a security boundary.
- It changes a contract other code or other people depend on: a public API, a schema, a wire or
  file format, a configuration default.
- The agent made a design decision that the request did not dictate, or departed from the request.
- The agent is unsure the code is right, or could not test it.
- It adds a dependency, a permission, or anything that runs at build or deploy time.

**Medium: read for shape, sample the detail.** The main implementation of the change, where it
follows patterns already in the codebase and has tests. Non-trivial refactors. Tests that define the
behaviour of high-priority code.

**Low: a glance is enough.** Mechanical changes: renames, moves, formatting, generated files, lock
files, snapshots, boilerplate, fixtures.

### Rules that go with it

- High should be the smaller part of the change. If more than about a third of the changed lines are
  high, the daemon returns a warning with the submission: either the change is too big for one
  review or the priorities are inflated.
- Code may never be left out to keep the list short. Give it low priority instead.
- When in doubt between two levels, choose the higher.

### Changing the rules

The defaults need no setup. These can override them:

- your own settings, for every repository or for one, changed by you or by an agent you asked;
- files in a repository: `.review-master/rubric.md` for the rubric and `.review-master/config.toml`
  for gate rules and for policy, such as paths that always need a blocking review.

Repository files are read from the repository's default branch (the branch `origin/HEAD` points
at, or else the local `main` or `master`; it can be set), never from the commits under review, so a change cannot loosen the rules it is reviewed under. Any change to files under
`.review-master/` is treated as high priority whatever the agent says.

## Modes

The agent proposes the mode when it submits. Repository policy can require blocking, and you can
switch a review's mode in the UI at any time.

### Non-blocking

The agent does not wait. This is for changes that are already merged, for low-risk work, or for
keeping you informed.

- You read when you like. The reading list shows which items you have opened. You may also mark
  items, but nothing requires it.
- Any comments you leave are recorded as threads. The submitting agent, or whichever agent works in
  the repository next, picks them up as follow-up work.
- No response is required. You close the review when you are done with it.
- Fixes that follow from your comments on merged work are submitted as a **new review** that names
  this one in `follows`. It shows only the fix, with the earlier threads linked.

### Blocking

The agent waits for your verdict before it merges or continues.

- You mark each item **accepted** or **needs changes**. Marking an item needs changes requires a
  thread on it, so the agent knows what to do.
- **Approve** becomes available when the gate is satisfied. The default gate is: every high and
  medium item is accepted, every low and unlisted item is accepted (they can be accepted together
  with one action), and no must-fix thread is open.
- **Request changes** is available at any time.
- You can approve over an unsatisfied gate. The UI asks for confirmation and the override is
  recorded in the verdict.
- **An approval belongs to one revision.** It approves the exact tree of that revision's head. If
  the agent submits another revision afterwards, the approval no longer applies and the review is
  pending again.

What blocking can and cannot enforce is covered in
[decisions.md](decisions.md#d4-enforcing-a-blocking-review).

### Status

Every review, of every kind, has one of four statuses. The kind adds an **outcome** when you
respond. For a code change the outcomes are `approved` and `changes_requested`.

```mermaid
stateDiagram-v2
    [*] --> pending: agent submits
    pending --> responded: your response is delivered
    responded --> pending: agent submits a revision
    pending --> withdrawn: agent withdraws
    responded --> withdrawn: agent withdraws
    pending --> closed: you close it
    responded --> closed: you close it, or the work is merged
    withdrawn --> [*]
    closed --> [*]
```

| From | What happens | To | Event |
| --- | --- | --- | --- |
| | The agent submits | `pending` | `review.submitted` |
| `pending` | You open it for the first time | `pending` | `review.opened` |
| `pending` | You approve, and the undo window passes | `responded`, outcome `approved` | `response.set` |
| `pending` | You request changes, and the undo window passes | `responded`, outcome `changes_requested` | `response.set` |
| `pending` | You undo within the undo window | `pending` | none |
| `responded` or `pending` | The agent submits a revision | `pending` | `revision.added` |
| `pending` or `responded` | The agent withdraws | `withdrawn` | `review.withdrawn` |
| `pending` | You close it without responding | `closed` | `review.closed` |
| `responded` | You close it, or the daemon finds the approved head merged into the default branch | `closed` | `review.closed` |
| any open status | You switch the mode | unchanged | `review.mode_changed` |

**The undo window.** When you give a response, it is not part of the review's state yet. It is held
for a short time (15 seconds by default), like a draft, and you can take it back. During the window
the review is still `pending` everywhere an agent can look: `get_review`, a wait result, and
`rvw gate`. When the window passes the response is delivered: the status becomes `responded` and
the event is appended. After that it stands. This avoids the case where you undo an approval after
the agent has already merged on it. If you change your mind later, you comment, and the fix arrives
as a follow-up review.

A non-blocking review uses the same statuses: it is `pending` until you close it, and it may never
be `responded`.

Closed and withdrawn reviews are **archived** after a retention period: their pinned refs are
removed and their cached data becomes eligible for eviction.

### Feedback as you go

By default every mark and every posted comment is delivered to the agent at once. The agent can
start on a fix while you are still reading the next file.

Two rules keep that from disrupting you:

- **The content you are reading never changes under you.** When the agent submits a new revision
  mid-review, the UI shows a notice. You switch to it when you choose.
- **You can hold feedback.** With the per-review switch *hold until I publish*, your marks and
  comments are saved as drafts. Drafts are not part of the review's state yet: they produce no
  events and agents cannot read them. **Publish** makes them real all at once and appends their
  events then. Giving a verdict publishes any drafts first. The default for the switch is a user
  setting.

## Threads and comments

A thread is anchored to code so that an agent can act on it without opening the UI.

**Anchor.** A thread records the revision, the side (base or head), the path and a line range. If
you selected text inside a line, it also records the columns. It stores the quoted text itself, so
the thread still makes sense after the code moves. A thread can also be anchored to a whole file or
to the review, with no lines.

**Intent.** You choose one when you comment. It tells the agent how much weight the comment carries.

| Intent | Meaning | Blocks approval |
| --- | --- | --- |
| Must fix | The change is not acceptable until this is addressed | Yes |
| Suggestion | Do it unless there is a reason not to | No |
| Question | Answer it; a fix may follow | No |
| Note | For information; no reply needed | No |

**State.**

```mermaid
stateDiagram-v2
    [*] --> open
    open --> addressed: agent submits a revision that addresses it
    open --> declined: agent explains why not
    addressed --> resolved: human confirms
    declined --> resolved: human accepts
    addressed --> open: human reopens
    declined --> open: human reopens
    open --> resolved: human resolves directly
    resolved --> [*]
```

An agent can move a thread to *addressed* or *declined*. Only you can resolve it. A user setting can
resolve addressed threads automatically when the anchored lines changed in the new revision.

**Claims.** Several agents may work in one repository. Before working on a thread an agent claims
it, and a claimed thread is not offered to others. A claim is a field on the thread, not a state.
It records the claiming session, and it lapses when that session has made no call for 30 minutes
(a setting).

**Authorship.** A comment records who wrote it. A comment that the built-in assistant drafted and
you posted is marked as drafted by the assistant, in the UI and in what the agent receives, so that
text from a model is never presented as if you had typed it.

**Questions to the built-in assistant are not comments.** A question asked at the code with `q` is
between you and the assistant. It is not a thread, it produces no events, and the submitting agent
does not receive it. It enters the review only if you turn it into a comment and post it
([assistant.md](assistant.md#asking-in-place)).

**What the agent receives** for each thread: the path, the line range at the current head, the
quoted code, the intent, and the comments. That is enough to make the fix.

**Suggested changes.** There is no editing, but a comment can carry a replacement for the anchored
lines. The agent applies it. This is planned for after the first version.

## Revisions

When the agent pushes fixes, it submits a new revision of the same review: a new head, and a new
base if it rebased. The submission says which threads it addresses, and may update the reading list.

Your work carries forward by content, not by position:

- **Items.** Items keep their ids. If the agent sends no new list, each item's ranges are mapped
  onto the new head by diffing the old file against the new one. New files and new hunks that no
  item covers become unlisted items, as on first submission.
- **Marks.** A mark carries over when every hunk the item covers is unchanged: the same removed
  lines and the same added lines. It survives a rebase and edits elsewhere in the file. If any
  covered hunk changed, the item returns to unreviewed, with a badge saying it changed since you
  reviewed it.
- **Threads.** The anchored lines are mapped across the same way. If they survived, the thread moves
  with them. If they changed, the thread is shown as *outdated*, with the original quote kept.
- **Interdiff.** You can view what changed between revision *n* and revision *n+1* instead of the
  whole change again. For a file whose base did not move, this is the diff of its two head versions.
  For a rebased file, it is the diff of the two head versions with a notice that the base also moved.
- **Response.** A response belongs to the revision it was given on. A new revision starts without
  one.

## Events

Every state change appends an event with a sequence number that only increases.

| Event | When |
| --- | --- |
| `review.submitted`, `review.opened` | The agent submits; you open it for the first time |
| `item.marked` | You accept an item, mark it needs changes, or clear a mark |
| `items.amended` | The agent changes the reading list. Lists items whose priority was lowered or that were removed after you marked them. |
| `thread.created`, `comment.added` | You or an agent comment |
| `thread.claimed` | An agent session claims a thread, or a claim lapses |
| `thread.state_changed` | A thread is addressed, declined, resolved or reopened |
| `response.set` | Your response is delivered, after the undo window |
| `revision.added` | The agent submits a revision |
| `review.mode_changed` | You switch the review between blocking and non-blocking |
| `review.withdrawn`, `review.closed` | The review ends |

Events are notifications. The stored review is the truth. If you accept an item and then clear the
mark, the agent sees two events and the later one wins, and reading the review always returns the
current state.

Events are named for the core, not for code: `response.set`, not "verdict". The same events carry a
question's answer. The envelope is shown in [extensibility.md](extensibility.md#the-core-schema).

## Other kinds of review

The project is not called "Diff Master". The same loop (an agent submits, a human reads in priority
order, marks, comments, and gives an answer that flows back) applies to other things an agent
produces: a question, a design decision, a plan, an image or a 3D model.

The review core knows about reviews, items, marks, threads, responses, events and the gate. It does
not know what a diff is. Everything on this page that mentions files, lines, hunks or commits
belongs to the `code` kind. [extensibility.md](extensibility.md) describes the boundary, the
kinds that are planned, and how users can add their own.
