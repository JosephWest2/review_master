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
| Kind | What is being reviewed. `code_change` here; `question` and others later. |
| Revision | One pair of commits to compare. A review gets a new revision each time the agent pushes fixes. |
| Item | An entry in the reading list: a file, optional line ranges, a priority and a note. |
| Unlisted file | A file that changed but that the agent did not put in the reading list. The daemon adds it. |
| Mark | Your decision on an item: accepted or needs changes. |
| Thread | A comment anchored to code, with replies. |
| Verdict | Your decision on the whole review: approved or changes requested. |
| Event | A numbered record of something that happened, delivered to agents. |

```mermaid
erDiagram
    REPO ||--o{ REVIEW : has
    REVIEW ||--|{ REVISION : has
    REVIEW ||--o{ ITEM : lists
    REVIEW ||--o{ THREAD : has
    REVIEW ||--o{ EVENT : emits
    REVIEW ||--o| VERDICT : "ends with"
    REVISION ||--|{ FILE_CHANGE : contains
    ITEM }o--|| FILE_CHANGE : "points at"
    ITEM ||--o| MARK : receives
    THREAD ||--|{ COMMENT : contains
    THREAD }o--o| FILE_CHANGE : "anchored in"

    REVIEW {
        string id
        string kind "code_change, question, ..."
        string mode "blocking or non_blocking"
        string status
        string title
        string summary
        string agent
    }
    REVISION {
        int number
        string base_commit
        string head_commit
        string compare "merge_base or direct"
    }
    ITEM {
        string path
        string priority "high, medium, low or unlisted"
        string ranges "line ranges, optional"
        string note "three sentences at most"
    }
    MARK {
        string state "accepted or needs_changes"
        int revision
    }
    THREAD {
        string intent "must_fix, suggestion, question or note"
        string state
        string anchor
    }
    EVENT {
        int seq
        string type
    }
```

## What is compared

A revision names a **base** and a **head**. The agent may pass any git revision (a branch, a tag,
`HEAD~20`, a commit id). The daemon resolves both to commit ids when the review is submitted and
uses those ids from then on, so the review does not move if a branch moves.

The daemon also creates a ref for each commit under `refs/review-master/` in the repository. Without
it, git could delete the commits during garbage collection once a branch is rebased or removed. The
refs are deleted when the review is archived. This is the only thing the daemon writes to a
repository.

There are two ways to compare:

- `merge_base` (the default) shows what head changed since it forked from base. This is what a pull
  request shows.
- `direct` shows the exact difference between the two trees.

The series of commits between base and head does not matter. An agent that took 20 commits to do the
work submits the two ends.

Work that is already merged is reviewed the same way, because only the two commit ids matter:

| How it was merged | Base | Head |
| --- | --- | --- |
| Merge commit `M` | `M^1` | `M` |
| Squash commit `S` | `S^` | `S` |
| Fast-forward or rebase | the tip of the target branch before | the tip after |

Uncommitted work cannot be submitted in the first version. The agent commits first. Snapshotting a
dirty working tree is a later option (see [roadmap.md](roadmap.md#open-questions)).

## Items

An item tells you where to look and why. It has:

- a **path** at head (or at base, for a deleted file);
- optional **line ranges**, when only part of the file deserves the priority;
- a **priority**: high, medium or low;
- a **note** of at most three sentences and 400 characters. It says what this is, why it matters,
  and, when useful, what to check.

A file can have several items, for example one high-priority range and a low-priority item for the
rest. The file shows the highest priority among its items. Within a priority, the order in which the
agent listed the items is the suggested reading order.

An example note:

> Replaces the in-memory session map with a database table. Expiry is now checked on read instead of
> by a sweeper, so an expired session lives until someone uses it. Check the read path at line 61.

### Nothing is hidden

The agent chooses the order. It does not choose what you see. When a review is submitted, the daemon
compares the items against the real diff:

- Every changed file with no item becomes an **unlisted** item. Unlisted files get their own section
  in the reading list, and their count is always visible in the review header.
- A line range that touches no changed line is kept but flagged, since the agent may be pointing at
  context on purpose.
- An item for a file that did not change is allowed and labelled *context*. It is how an agent says
  "read this unchanged function to understand the change".

## Priorities and the rubric

Priorities only help if you and the agents mean the same thing by them. The rubric is the shared
definition. Agents fetch it over MCP before they submit, and the UI shows it next to the reading list.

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
- A file may never be left out to keep the list short. Give it low priority instead.
- When in doubt between two levels, choose the higher.

### Changing the rubric

A repository can override the default with a file at `.review-master/rubric.md`, and can set gate
rules in `.review-master/config.toml`. Both are read from the **base** commit, not the head, so a
change cannot loosen the rules it is reviewed under. Any change to files under `.review-master/` is
treated as high priority whatever the agent says.

## Modes

The agent picks the mode when it submits.

### Non-blocking

The agent does not wait. This is for changes that are already merged, for low-risk work, or for
keeping you informed.

- You read when you like. Opening an item marks it *seen*. You may also mark items, but nothing
  requires it.
- Any comments you leave are recorded as threads. The submitting agent, or whichever agent works in
  the repository next, picks them up as follow-up work.
- There is no verdict. You close the review when you are done with it, or leave it open.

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

Blocking is a statement about the workflow, and the tool cannot by itself stop a merge. Enforcement
is covered in [decisions.md](decisions.md#d4-enforcing-a-blocking-review).

### Status

```mermaid
stateDiagram-v2
    [*] --> submitted
    submitted --> in_review: human opens it
    in_review --> changes_requested: verdict
    changes_requested --> in_review: agent submits a revision
    in_review --> approved: verdict
    approved --> in_review: human undoes the verdict
    submitted --> withdrawn: agent withdraws
    in_review --> withdrawn: agent withdraws
    changes_requested --> withdrawn: agent withdraws
    in_review --> abandoned: human abandons
    approved --> [*]
    withdrawn --> [*]
    abandoned --> [*]
```

A non-blocking review uses a shorter path: `submitted`, `in_review`, then `closed`.

### Feedback as you go

By default every mark and every posted comment is delivered to the agent at once. The agent can
start on a fix while you are still reading the next file.

Two rules keep that from disrupting you:

- **The content you are reading never changes under you.** When the agent submits a new revision
  mid-review, the UI shows a notice. You switch to it when you choose.
- **You can hold feedback.** A per-review switch, *send when I finish*, keeps marks and comments
  private until you give a verdict. The default for the switch is a user setting.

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
    open --> addressed: agent replies with a revision that fixes it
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

**What the agent receives** for each thread: the path, the line range at the current head, the
quoted code, the intent, and the comments. That is enough to make the fix.

**Suggested changes.** There is no editing, but a comment can carry a replacement for the anchored
lines. The agent applies it. This is planned for after the first version.

## Revisions

When the agent pushes fixes, it submits a new revision of the same review: a new head, and a new
base if it rebased.

Because every file version has a content id, carrying your work forward is simple and exact:

- **Marks.** An item keeps its mark if the file's base and head contents are both identical to the
  revision you marked it in. Otherwise the item returns to unreviewed, with a badge saying it
  changed since you reviewed it.
- **Threads.** The daemon diffs the old file version against the new one and maps the anchored lines
  across. If the lines survived, the thread moves with them. If they changed, the thread is shown as
  *outdated*, with the original quote kept.
- **Interdiff.** You can view what changed between revision *n* and revision *n+1* instead of the
  whole change again. For a file whose base did not move, this is the diff of its two head versions.
  For a rebased file, it is the diff of the two head versions with a notice that the base also moved.

## Events

Every state change appends an event with a sequence number that only increases.

| Event | When |
| --- | --- |
| `review.opened` | You open the review for the first time |
| `item.marked` | You accept an item, mark it needs changes, or clear a mark |
| `thread.created`, `comment.added` | You or an agent comment |
| `thread.state_changed` | A thread is addressed, declined, resolved or reopened |
| `verdict.set`, `verdict.cleared` | You give or undo a verdict |
| `revision.added` | The agent submits a revision |
| `review.withdrawn`, `review.abandoned`, `review.closed` | The review ends without approval |

Events are notifications. The stored review is the truth. If you accept an item and then clear the
mark, the agent sees two events and the later one wins, and reading the review always returns the
current state.

## Other kinds of review

The project is not called "Diff Master". The same loop (an agent submits, a human reads in priority
order, marks, comments, and gives an answer that flows back) applies to other things an agent
produces: a question, a design decision, a plan, an image or a 3D model.

The review core knows about reviews, items, marks, threads, responses, events and the gate. It does
not know what a diff is. Everything on this page that mentions files, lines or commits belongs to
the `code_change` kind. [extensibility.md](extensibility.md) describes the boundary, the kinds that
are planned, and how users can add their own.
