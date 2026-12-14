# Review model

This document defines the things Review Master stores and the rules that govern them. It is
independent of the technology choices.

It covers reviews of code snapshots and the lists and comments you can use while
exploring a repository. See [D34](decisions.md#d34-project-scope).

## Vocabulary

| Term | Meaning |
| --- | --- |
| Review | A request to read a code snapshot or comparison. Has a kind, a mode, a status and one or more revisions. |
| Kind | The stored value is `code`. |
| Revision | One snapshot to read and, usually, a base to compare it with. A review gets a new revision each time the agent pushes fixes. |
| Item | An entry in the reading list: a file, optional line ranges, an optional section title and a note. Each revision has its own copy of the list, and an item keeps its id across them. |
| Check-off | Your note that you have read an item. It is not a judgement on it. |
| Thread | A comment anchored to code, with replies. |
| Option | One of the answers a review offers you. The submission sets them. |
| Response | Your answer to the whole review: the option you chose, and a note if you want one. |
| Event | A numbered record of something that happened, delivered to agents. |

```mermaid
erDiagram
    REPO ||--o{ REVIEW : has
    REPO ||--o| READING_LIST : has
    READING_LIST |o--o{ ITEM : lists
    READING_LIST {
        string title
        string kind
    }
    REPO ||--o{ THREAD : "has, with no review"
    REPO ||--o{ EVENT : emits
    REVIEW ||--|{ REVISION : has
    REVIEW ||--o{ THREAD : has
    REVIEW ||--o{ EVENT : emits
    REVISION |o--o{ ITEM : lists
    REVISION ||--|{ OPTION : offers
    REVISION ||--o| RESPONSE : "answered by"
    REVISION ||--o{ FILE_CHANGE : contains
    ITEM }o--o| FILE_CHANGE : "covers changes in"
    ITEM ||--o| CHECK_OFF : receives
    THREAD ||--|{ COMMENT : contains

    REVIEW {
        string id
        string kind "code"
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
        string rules "the rubric and policy in force"
    }
    ITEM {
        string id "the same in every revision"
        string path
        string section "optional title"
        string added_by "reader or agent session"
        string ranges "line ranges, optional"
        string note "about three sentences"
    }
    CHECK_OFF {
        string at "when you read it"
        bool carried "carried over from the revision before"
    }
    OPTION {
        string id
        string label
        string detail "one line, optional"
    }
    THREAD {
        int revision "the revision it was made on"
        string state
        string state_session "when an agent set the current state"
        string anchor "summary, quote and data"
        string claimed_by
    }
    RESPONSE {
        string option "the option chosen"
        string note "optional"
        string agent_session "when recorded by an agent"
        string state "held, delivered or unsent"
        string due "when a held response is delivered"
    }
    EVENT {
        int seq "one sequence for the whole daemon"
        string type
    }
```

*(Proposed, after an outside review on 2026-12-11.)* **Each revision keeps its own reading list,
check-offs, options and response**, and the rules it was submitted under. An earlier revision can
then be reopened from the history exactly as you read it, whatever the agent amended or removed
afterwards. A thread keeps the revision and the text it was made on, as well as where that text is
now. A thread and its events can belong to a repository with no review
([Comments with no review](#comments-with-no-review)).

## What is compared

The viewer can show any snapshot of the code, compared with any other or with nothing (see
[code-intelligence.md](code-intelligence.md#snapshots-and-comparisons)). A review pins one such
view, so that the reading list, the check-offs and the response all refer to the same thing.

A revision names a **head** and, almost always, a **base**. The agent can name a branch, a tag,
`HEAD~20` or a commit id. The daemon resolves both to commit ids when the review is submitted and
uses those ids from then on, so the review does not move if a branch moves. For a short branch
or tag name it also records which ref Git chose, so the picker can still identify it later.

There are two ways to compare:

- `merge_base` (the default) shows what head changed since it forked from base. This is what a pull
  request shows. The daemon stores both the base the agent asked for and the effective base, which
  is the merge base. If the two commits have no common ancestor, or more than one, the submission is
  refused with a message saying so, and the agent can use `direct`.
- `direct` shows the exact difference between the two trees.

**A review with no base** is allowed. It asks you to read code as it is, with no change involved:
a module the agent wants you to understand before a decision, or a guided reading of unfamiliar
code. The items point at files and ranges, and there is no change to cover.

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
working tree (tracked changes and untracked files that are not ignored) in a store it owns
(proposed). It computes the captured tree id in memory when all content ids are known.
Capturing leaves the working tree, index, objects and refs untouched. Files over the content
budget keep their size and mode. Untracked paths beyond the count limit are omitted with a
count and a sample of names. The limits do not recognise a secret. A small untracked file
that is not ignored, such as a stray credentials file, is included like any other. So the
result of the submission lists the untracked files that went in, and the review shows them.

**Pinning.** The daemon creates a ref for each commit under `refs/review-master/` in the repository.
Without it, git could delete the commits during garbage collection once a branch is rebased or
removed. The refs are kept for as long as the review is in your history, and deleted when it is
removed from it. These refs are the only repository writes. Each revision has its own refs
for the committed head, effective base and, if different, the requested base (proposed).
For a working tree, the head ref protects the checkout's existing `HEAD` at capture time.
That same commit is the parent for merge-base comparisons. Files outside its tree are
kept in the daemon's store within the [reader limits](code-intelligence.md#reader-limits-proposed).
A snapshot with omissions, unavailable bytes or raw filtered changes cannot satisfy the gate.

## Items

An item tells you where to look and why. It has:

- a **path** at head (or at base, for a deleted file; for a renamed file either path is accepted);
- optional **line ranges**, to point out part of a file;
- an optional **section** title;
- a **note** of about three sentences. It says what this is, why it matters, and, when useful,
  what to check. The length is for the reader, who is scanning a list. A longer note is accepted
  and shown folded after the first few lines. It is not refused.

The order of the items is the reading order. A run of items with the same title forms
one section. Omit the title to leave an item ungrouped. A title can recur later without
moving any items. Titles are nonblank strings, compared exactly, with no special names or
ranks. There is one level. The same file can appear in several places, each with its own
id, note and check-off. See [D32](decisions.md#d32-the-sections-of-a-reading-list-are-free-form).

An example note:

> Replaces the in-memory session map with a database table. Expiry is now checked on read instead of
> by a sweeper, so an expired session lives until someone uses it. Check the read path at line 61.

### Who chooses the list

Only the items someone chose appear in the reading list. It can be empty. The file explorer
marks every changed file whether or not it appears in the list. If you want the whole diff on
the list, ask an agent to add each changed file.

You can add items yourself in the viewer or with your own tools. The submitting agent and any
other agent session can do the same with [`add_items`](mcp-api.md#add_items) or `rvw add-items`.
An addition names the latest revision. It goes at the end of the last section with that
title, or at the end of the list for new titles and ungrouped items. Each item records who added it.
You can still add to a review after answering it, up to withdrawal or closure. Adding items leaves
the answer and status alone.

*(Proposed.)* Only you can remove an item you added. When an agent amends a list or supplies
one for a new revision, it replaces the items agents added. Your items stay on the list with
their check-offs. The first match after target preparation sets the position,
note and section. An agent returning your item's id keeps your mapped target. It keeps your id and shows you as the author.
Your other items follow in their previous order. Check-offs still follow the content when the
subject changes.

The code kind checks coverage on submission, revision and amendments with items.
Only the calling session sees that advice, in the receipt for that call.
The two [coverage settings](configuration.md#what-agents-are-told-is-configuration-too)
can hide each advisory independently. They leave the snapshot, validation of
reading targets and eligibility for the gate unchanged.
A file item covers the whole file, including a mode change, rename, binary change or empty file. A
range covers only the changed lines inside it. A single line inside a large addition leaves the
other lines uncovered. An unchanged file or range is valid context. Coverage creates no items,
reader warnings or counts. The code kind checks removed lines on the base side and added
lines on the head side. A path with even one uncovered change appears once in the advice
(proposed). An item that points only to context stays valid.

### A reading list while exploring

Ask an agent, for example, “Show me how sessions expire in this repository.” It can write a
titled reading list without submitting a review. Like a standalone thread, the list and its
events belong to the repository. It has the same items and private check-offs as a review list.
It has no status, response, queue entry or history entry.

Each repository has room for one current list. The first item you add while exploring
starts a list called “Reading list” and is checked against the snapshot on screen.
An agent sets a list before appending to it. An addition prepared for a list that has
since been replaced or removed fails as stale.

*(Proposed.)* The same ownership rule applies here. An agent can replace the title and the
items agents added. The same id and prepared target keep their author and check-off across
a replacement, including a move. Standalone lists have no frozen snapshot to compare.
A new id or target starts unread. Yours keep their check-offs. You can remove
the whole list, and an agent can remove it if it has no items of yours. Removal discards the
list and its check-offs. Past events remain available.

## Reading-list guidance

The rubric offers advice on what would help the reader understand the work. The author
chooses the places to visit, the order and any headings. The daemon checks targets and
reports uncovered changes to the caller. The viewer can show the guidance alongside the list.

### Changing the rules

The defaults need no setup. These can override them:

- your own settings, for every repository or for one, changed by you or by an agent you asked;
- files in a repository: `.review-master/rubric.md` for the rubric and `.review-master/config.toml`
  for review policy, such as paths that always need a blocking review.

Repository files come from the branch that `origin/HEAD` points at, falling back to local
`main` or `master`. A `repository.default_branch` override can select another branch,
including the one under review. Each revision records the source commit and any override,
the original policy for comparison and any settings warnings. See
[configuration.md](configuration.md#layers). A comparison with changes under
`.review-master/` carries a separate policy notice listing the affected paths, including
removed files. It stays with the revision even when the author lists none of them.

## Modes

The mode says whether the agent waits. The agent proposes it at submission.
While the latest revision is pending, you can change it in **Summary** or ask an
agent to change it with `amend_review` or `rvw amend`. Both name the review and
the revision on screen. A held answer on any revision prevents a switch until
you undo it or it is delivered.

- **Non-blocking.** The agent does not wait. This is for changes that are already merged, for
  low-risk work, or for keeping you informed. You read when you like. Comments you leave are
  recorded as threads, and the submitting agent, or whichever agent works in the repository next,
  picks them up as follow-up work. Fixes that follow from your comments on merged work are
  submitted as a **new review** that names this one in `follows`. It shows only the fix, with the
  earlier threads linked.
- **Blocking.** The agent waits for your response before it merges or continues. What blocking can
  and cannot enforce is covered in [decisions.md](decisions.md#d4-enforcing-a-blocking-review).

Only a blocking review has a *Blocking* mark. The mode remains a field in the API.
Waiting is private to the caller. No part of a review depends on an agent being present.

Changing the mode keeps the review in the queue with its revision, answers on
offer, check-offs, threads and drafts intact. Switching to informational releases
this review's block on its tree. An [exact-answer check](decisions.md#d4-enforcing-a-blocking-review)
still needs the specified answer to be delivered. Switching back restores the block.

The initial mode defaults to blocking. Each revision saves whether its policy
requires blocking, including the result of matching paths in the snapshot or
comparison. A revision with that requirement stays blocking. Later settings
changes apply to new submissions and revisions.

## Check-offs

As you read, you check items off. A check-off means "I have read this". The reading list shows
how many of its items you have read.

Within a revision, an amendment keeps a check-off when the item id and prepared target
stay the same. This includes moves and note edits even when the file was too large to
capture. A missing range stays missing when you move the item or edit its note, even
if another line now occupies its old position. An item pointing to that line stays
separate. Two ranges deleted in different revisions can share their last line numbers.
Missing items match only by id, so each keeps its own note and check-off.
A different file or range starts unread even if the edits look identical.
Across revisions, [check-offs follow the content](#revisions).

On both kinds of list, checking and unchecking apply to the item id and the place you saw.
If an amendment or replacement reuses the id for a different file or range, a click from
the old view leaves the new item's read state untouched. Moving the item between sections
or editing its note alone leaves the action valid.

A check-off is not a judgement. There is no accept or reject on an item. What you think of a piece
of code goes in a comment on it, and what you decide about the whole goes in your response.

*(Proposed.)* Check-offs are yours. The agent can see how far you have read, as counts in the
review's state, and is not woken by them.

## Responding

**The submission sets the options.** A review ends with a small set of answers to choose from. The
agent that submits it says what they are, because it knows what it is asking and what it will do
with each answer.

| The agent is asking | Options it might offer |
| --- | --- |
| "Here is what I changed, for your information." | *Seen* |
| "May I merge this?" | *Approve*, *Reject* |
| "I built it two ways. Which do you want?" | *Keep the first*, *Keep the second*, *Neither* |
| "This is the approach, before I go further." | *Go on*, *Rethink* |

Each choice has an `id`, a `label` and an optional `detail`. The reader shows each
label as supplied, with equal emphasis. The description explains what happens next.
The saved response includes the whole choice, so a later session can read the same
instructions even if a named set changes.

For example, *Keep the second* might say “Start from the second branch and send a
revision with the migration added.” Either choice ends the wait for an answer. The
agent can then prepare the requested revision. Review Master never infers an action
from an id, a label or a choice's position.

**You respond by choosing an option**, with a note if you want one. Your comments carry the detail.
You might leave a comment on one file saying you dislike how it is set up, one on another saying
you like the design, a question on a third, and then choose *Reject*. The agent receives the
option, the note and the threads together.

**You can also give your decision to a coding agent**, including the one that submitted
the review. It records the option on the latest revision you named. “Use the first one
and send a revision” leaves the review `responded`. “Looks good, close it” can record
the approval and close in one step. “Close it” alone preserves any answer already given.
The [decision operation](mcp-api.md#record_review_decision) records the acting session
and delivers the choice immediately. It leaves private drafts alone. While the reader
holds an answer for undo, the operation returns a conflict.

*(Proposed, the rest of this section.)*

**A hook can check for a particular answer.** For example,
`rvw gate HEAD --review rv_7 --revision 2 --option ship` checks for the delivered
choice `ship` on revision 2 of that review. The revision must still be current and
cover the exact tree in the same repository. A pending blocking review of the same
tree also prevents a match. A hook supplies its own criterion because the same option
id can mean different things in different reviews. See [D4](decisions.md#d4-enforcing-a-blocking-review).

**Defaults and examples.** The daemon keeps named option sets, and gives them to agents as
starting points. An agent can use a set by name, change it, or send options of its own. An agent
that sends nothing gets *Approve* and *Request changes* for a blocking review and
*Seen* for a non-blocking one. You or a repository can change the sets and the
defaults in the settings
([configuration.md](configuration.md#what-agents-are-told-is-configuration-too)).

An option list needs at least one choice. Each has a nonempty label and a nonempty id unique
within that list. Policy applies before the initial default is chosen. A mode amendment
keeps the resolved list, including defaults, named sets, repository attribution and
inline choices. For example, a review that offered *Seen* still offers *Seen* after
you make it blocking.

**By default you can answer at any time.** When `review.require_read` is enabled,
every item on that revision's reading list needs a check before any answer,
including one recorded through an agent. Closing without answering is still available.

**A response is for one revision.** You respond on the revision you have open, and the response is
recorded for that revision and no other.
The review's status comes from its latest revision. When the agent submits another, your earlier
response still stands as the answer to what you read, and the review is pending again until the
new revision has one.

Agents can inspect the revision you read with [`get_review` or `rvw status`](mcp-api.md#reading-and-updating-a-review-proposed).
The revision keeps its own choices, list, policy and delivered answer. Thread locations
follow the selected revision, while replies, claims and thread states stay current.
A project can explicitly choose the built-in default. Each new revision records
that choice of setting. Older records can leave its source unknown.

### Queue and history

*(From the owner, 2026-12-11. The details are proposed.)*

You see reviews in two lists.

- The **queue** holds every pending review. The store groups blocking ones first. The
  [launcher](ui.md) combines them in newest-first order and has a blocking filter.
- The **history** holds everything else, newest first: reviews you responded to, reviews you
  closed, and reviews an agent withdrew. An entry shows what it was, who sent it, the option you
  chose and when. Opening one shows the review as you left it, with its code, reading list,
  threads and response.

**Responding is what takes a review out of the queue.** There is no separate step to mark it done.
Choosing *Seen* on a non-blocking review, or *Approve* on a blocking one, moves it to the history.
It moves at once, with an undo offered for the length of the undo window described below. Until
that window passes, an agent still sees the review as pending.

**A review can come back.** If the agent submits a revision, the review is pending again and
returns to the queue, marked as a revision of something you have already answered.

**Later activity does not bring it back.** Once you answer the latest revision, an agent's
new discussion, reply or change of thread state marks the history entry as having something new. Claiming
or releasing work alone leaves that mark unchanged. The queue is only for what needs an
answer from you.

An agent can [list review summaries](mcp-api.md#list_reviews) across repositories to
find pending work and later activity. Agents see the activity marker only after
answer delivery. Listing leaves it alone. The summaries include reading and thread counts. Answer notes, individual checks and
discussion text stay out of the cross-repository list.

**Both lists follow what you and the agent did in Review Master, and nothing else.** A review does
not move because a branch was merged, rebased or deleted. See
[D21](decisions.md#d21-a-queue-and-a-history-and-status-that-does-not-follow-git).

Within each mode the queue shows the most recently submitted revision first. History uses the
time of the response or the end of the review. Opening the review clears the mark.
Fetching the review alone leaves it in place.

**History is kept.** An entry keeps everything stored with the review: its description, reading
list, notes, threads with the text they quote, your response and the event log. Its pinned commits
are kept for as long as the entry is, so the code still opens. Data the daemon computed from the
code (parsed files, highlighting, the index) can be dropped at any time and is rebuilt when you
open the entry. You can remove an entry, and a setting can remove entries older than an age you
choose. By default nothing is removed.

### Status

Every review has one of four statuses. `pending` is the queue. The other three are
the history, where the status is a label on the entry. What you answered is recorded with the
response, as the option you chose.

Status describes something asked of you. Opening a repository to explore it asks nothing, so it
has no status and no place in the queue
([overview.md](overview.md#exploring-and-reviewing-are-one-system)).

```mermaid
stateDiagram-v2
    [*] --> pending: agent submits
    pending --> responded: answer delivered
    responded --> pending: agent submits a revision
    pending --> pending: agent submits a revision
    pending --> withdrawn: agent withdraws
    responded --> withdrawn: agent withdraws
    pending --> closed: close with or without an answer
    responded --> closed: close
    withdrawn --> [*]
    closed --> [*]
```

| From | What happens | To | Event |
| --- | --- | --- | --- |
| | The agent submits | `pending` | `review.submitted` |
| `pending` | You open it for the first time | `pending` | `review.opened` |
| `pending` | You choose an option on the latest revision, and the undo window passes | `responded`, with the option | `response.set` |
| `pending` | An agent records your choice | `responded`, with the option | `response.set` |
| `pending` | An agent records your choice and closes the review together | `closed`, with the option | `response.set`, then `review.closed` |
| `pending` | You undo within the undo window | `pending` | none |
| `responded` or `pending` | The agent submits a revision | `pending` | `revision.added` |
| `pending` or `responded` | The agent withdraws | `withdrawn` | `review.withdrawn` |
| `pending` | You or an agent close an unanswered review | `closed` | `review.closed` |
| `responded` | You or an agent close it | `closed` | `review.closed` |
| `pending` with no held answer | You or an agent switch the mode | `pending` | `review.mode_changed` |

**The undo window.** When you answer in the reader, the response is held
for a short time (15 seconds by default), like a draft, and you can take it back. During the window
the review is still `pending` everywhere an agent can look: `get_review`, a wait result, and
`rvw gate`. When the window passes the response is delivered: the status becomes `responded` and
the event is appended. This gives you time to take the answer back before an agent can
act on it. If you change your mind after delivery, you can comment and ask for a revision.

*(Proposed, after an outside review on 2026-12-11, to the end of the table.)* A held response is
kept by the daemon, with the revision it is for and the time it is due. So it is the same in every
window, and it survives a restart. Delivery is one step: your drafts are published, the response
is recorded, the status changes and the events are appended, all together or not at all. There is
one held response per review. What happens to it in each case:

| While a response is held | What happens |
| --- | --- |
| You undo | It is discarded, and drafts stay drafts. Nothing was delivered. |
| You respond again, in this window or another | The new response replaces the held one, and the time starts again. |
| The agent submits a revision | The held response is delivered when due, for the revision it was given on. The review is then pending on the new revision, and the UI says that your answer was to the earlier one. |
| The agent withdraws the review | The review ends as withdrawn. The held response and any drafts are not delivered. They stay with the entry in your history, marked as not sent. |
| You close the review | The held response is delivered at once, and then the review is closed. |
| An agent tries to answer or close, or you or an agent try to switch mode | The call returns a conflict. The private answer and its deadline stay in place. |
| Delivery fails at the deadline | The daemon retries after one second, doubling the delay up to a minute. You can still close the review or the agent can withdraw it. The response stays in history marked as not sent and drafts stay private. Removing the entry discards both. You cannot undo or replace a due response during retries. |
| The daemon stops | When it starts again, a held response that is due is delivered then. One that is not due carries on waiting. |

Changing the undo window affects new holds. Existing deadlines stay fixed.
At the deadline delivery comes first, even if an undo or withdrawal arrives at that instant.
A replacement can name a different revision and replaces the one hold for the whole review *(proposed)*.
A delivered answer cannot be replaced. A hold on an older revision leaves the latest revision
where it was in the two lists. A hold on the latest moves the entry to history immediately,
where it can be removed after delivery or during retries if delivery fails.

**Responding while a newer revision exists.** A revision that arrives while you are reading does
not change what is on screen. You can still respond on the revision you have open. The response is
recorded for that revision, the header says which revision it answers and that a newer one is
waiting, and the review stays in the queue. An agent's `amend_review` names the revision it
changes. A later revision or a delivered response on the latest one prevents the edit.
An amendment must change at least one of the mode, list, title or summary. While a
response is held the agent can still edit the list, title and summary by omitting
`mode`. The whole amendment succeeds or fails together. It keeps the subject and
options fixed. Required reading is checked when you choose an answer. Only removing
an item or changing its target drops its check-off.

A non-blocking review uses the same statuses. It becomes `responded` when you choose one of its
options, such as *Seen*, and you can also close it without responding.

*(Proposed, the rest of this section.)*

**Withdrawn and closed both end a review.** No revision can be added to an ended review, so it
cannot return to the queue, and an agent waiting on it is told. The difference is what
happens to an existing answer when a hook checks it.

| | Who | What it is for | Your response, if you gave one | Replies |
| --- | --- | --- | --- | --- |
| `withdrawn` | The agent | Taking a request back when work was abandoned or replaced | Kept in history and excluded from hook matches | Neither you nor an agent can reply. |
| `closed` | You or an agent at your request | Finishing the review, with or without an answer | Stands | Neither you nor an agent can reply. |

In the two lists the difference is only the label. It matters to agents, and to `rvw gate`.

**No status changes because of something that happened in git.** An earlier draft
closed a review when the daemon found its head merged into the default branch. That is removed. A
squash or a rebase gives the merged work new commit ids. Uncommitted work is on no branch.
The rule would have worked for only some reviews.
With a queue and a history it also changed nothing you would see. Two things stay that are not this
problem. A response belongs to one revision, because that revision is what you read. And
`rvw gate` compares a commit with what Review Master recorded when someone runs it. It reads the
record and does not change it.

### Feedback as you go

By default every posted comment is delivered to the agent at once. The agent can
start on a fix while you are still reading the next file.

Two rules keep that from disrupting you:

- **The content you are reading never changes under you.** When the agent submits a new revision
  mid-review, the UI shows a notice. You switch to it when you choose.
- **You can hold feedback.** With the per-review switch *hold until I publish*, your
  comments are saved as drafts. Drafts are not part of the review's state yet: they produce no
  events and agents cannot read them. **Publish** makes them real all at once and appends their
  events then. Delivering a response from the reader publishes any drafts. An agent recording
  a decision leaves drafts private. The default for the switch is a user
  setting. Turning the switch off affects future comments. Drafts stay private until published,
  including replies on a draft thread. Publishing sends all drafts in the review in the order
  written, even across revisions. Closing without a held response leaves drafts for you to publish
  separately *(proposed)*. Withdrawal keeps them private permanently.

## Threads and comments

A thread is anchored to code so that an agent can act on it without opening the UI.

**Anchor.** A thread records the revision, the side (base or head), the path and a line range. If
you selected text inside a line, it also records the columns. It stores the quoted text itself, so
the thread still makes sense after the code moves. A thread can also be anchored to a whole file or
to the review, with no lines.

**Comment text.** Write what you want the agent to know. The model decides how to
act on your words. The comment box, tools and prompts leave that interpretation to
the model. New threads have no intent field. Older threads remain readable, including
any label they already carried. See
[D25](decisions.md#d25-one-list-of-everything-and-plain-comment-and-question-boxes).

**State.**

```mermaid
stateDiagram-v2
    [*] --> open
    open --> addressed: agent marks it addressed in a reply or revision
    open --> declined: agent explains why not
    addressed --> resolved: reader, agent or automatic resolution
    declined --> resolved: reader or agent
    addressed --> open: reader or agent
    declined --> open: reader or agent
    open --> resolved: reader or agent
    resolved --> open: reader or agent
```

An agent can mark an open discussion *addressed* or *declined*. You can resolve
or reopen a published discussion yourself or ask an agent, including the author of
the fix. This works while exploring and on an active review, even after you answer.
Closing or withdrawing a review ends the discussion.

Resolving keeps the revision that addressed the thread, if any. Reopening clears
that link and returns the thread to open work. Both keep the comments and anchor.
The thread records the agent session that set its current state. A later reply or
claim leaves that attribution in place. A change by you or by automatic resolution
clears it. The automatic setting resolves an addressed thread when the anchored
lines change in a new revision.

**Claims.** Several agents may work in one repository. Before working on a thread an agent claims
it, and a claimed thread is not offered to others. A claim is a field on the thread, not a state.
It records the claiming session and lapses after 30 minutes of inactivity (a setting).
Inspecting a revision with `get_review` or `rvw status` leaves the deadline alone.
The claiming session can release its claim to offer the open thread to others
immediately. Leaving the open state also releases the claim. Another agent
cannot reply, change the state, release the claim or list the thread as addressed
in a revision while the claim lasts. You retain the reader controls. A claim that
expires at the same time as a call lapses first.

**Authorship.** A comment records who wrote it. A comment that the built-in assistant drafted and
you posted is marked as drafted by the assistant, in the UI and in what the agent receives, so that
text from a model is never presented as if you had typed it.

You can ask a coding agent to [start a discussion](mcp-api.md#start_thread) on
your selection. Its session appears as the author. Its message goes out immediately
and your held comments and replies stay private. The agent names the current
submission or the saved exploration. If a newer submission arrives before the
comment is saved, the call fails. Once posted, the thread follows later revisions
like one you posted yourself.

**Questions to the built-in assistant are not comments.** A question asked at the code with `q` is
between you and the assistant. It is not a thread, it produces no events, and the submitting agent
does not receive it. It enters the review only if you turn it into a comment and post it
([assistant.md](assistant.md#asking-in-place)).

**What the agent receives.** Each line thread includes the path, the line range at the
current head, the quoted code and the conversation.

**Suggested changes.** There is no editing, but a comment can carry a replacement for the anchored
lines. The agent applies it. This is planned for after the first version.

### Comments with no review

*(Proposed. See [D22](decisions.md#d22-exploring-and-reviewing-are-one-system).)*

A comment made while exploring, with no review open, belongs to the repository. Its anchor records
the snapshot, side, path and quoted text. The original keeps the exploration id and file
content id. When you switch snapshots, the viewer looks for the quote on that side and
then the other side. It shows the comment as outdated if the quote cannot be located.
This leaves the original intact for agents. It has the same states as a review thread.
No agent submitted anything, so it is for whichever agent next works in that repository. An agent
finds it where it finds comments left on a non-blocking review: in the repository's open threads.
It claims the thread, replies, and marks it addressed, as it would on a review.

- **It goes out at once.** There is no response to hold it for.
- **On the working tree, it records what it was made on**: the path, the lines, the quoted text and
  the content id of the file as it was. The file may change afterwards, and the thread follows its
  text as any thread does. Nothing is written to the repository for it: no ref and no snapshot
  commit.
- **In the stored model**, a thread and its events can belong to a repository with no review, as
  the diagram at the top of this document shows.

## Revisions

When the agent pushes fixes, it submits a new revision of the same review: a new head, and a new
base if it rebased. The submission says which threads it addresses, and may update the reading list.

*(proposed)* When a revision omits the base, it keeps the resolved commit of the previous
base request. A moving branch therefore cannot silently change the comparison. The
comparison method carries forward unless supplied. Send an explicit null base to
drop the comparison.

Your work carries forward by content, not by position:

- **Items.** Each revision has its own copy. Omitting the list carries forward every item,
  including additions made while the revision was being prepared. The kind maps ranges to
  the new head. An explicit list replaces the agents' items, even if empty, and keeps
  [your additions](#who-chooses-the-list) *(proposed)*. If an addition arrives during revision preparation,
  the store repeats the list merge against the latest list using the already prepared subject.
  An inherited item whose target has gone stays on the list marked as no longer present.
  It loses its check-off. The agent can still submit the new revision. Required reading
  still applies when answering it, so you can check the missing item after inspecting
  what disappeared, or remove it if it was your addition. A historical snapshot object
  that fails its hash check is treated like a missing object. The new subject must
  still validate.
  Items that keep their ids keep their authors. The earlier revision keeps its list as it was.
- **Check-offs.** A check-off carries over when everything the item pointed at is the same in the
  new revision. For changed lines that means the same removed lines and the same added lines, and
  for a change to a file as a whole it means the same change. For lines that were not changed (a
  context item, an item in a review with no base, unchanged lines inside a range) it means the
  same text. So a check-off survives a rebase and edits elsewhere in the file, and a context file
  that was rewritten has to be read again. Otherwise the item returns to unread, with a badge
  saying it changed since you read it.
  The code kind maps head ranges between heads and base ranges between bases (proposed).
  It pairs replacement lines in order, as split view does. A range that loses an endpoint,
  or an unavailable file, gets `missing: true` on its target. For a range over replaced
  lines it compares the selected text and the opposite half of the replacement. For a
  whole changed file it compares the additions, removals, status and modes. A binary or
  summarised change uses the two exact file versions.
- **Options.** A revision inherits the previous choices and whether they came from defaults,
  unless the agent supplies new ones. If policy changes the mode, inherited defaults follow it
  *(proposed)*.
- **Threads.** The anchored lines are mapped across the same way. If they survived, the thread moves
  with them. If they changed, the thread is shown as *outdated*, with the original quote kept.
  Across a rename, the viewer shows the new name and follows the path on the selected side.
  The selected bytes must still match. This includes any selected line endings and bytes
  displayed as replacement characters. Changes outside a selection can leave it current.
- **Interdiff.** You can view what changed between revision *n* and revision *n+1* instead of the
  whole change again. For a file whose base did not move, this is the diff of its two head versions.
  For a rebased file, it is the diff of the two head versions with a notice that the base also moved.
- **Response.** A response belongs to the revision it was given on. A new revision starts without
  one.

### Two revisions, step by step

*(Proposed. Written out so that the stored model can be checked against it before it is fixed.)*

| Step | What is stored afterwards |
| --- | --- |
| The agent submits a blocking review. It lists `it_1`, `session.rs` lines 41 to 97 under “Expiry”, and `it_2`, `time.rs`. | Revision 1 with two items, the options *Approve* and *Request changes*, and the rules in force. Status `pending`. In the queue. |
| You check off `it_2` and ask the agent to delete the expired row on lines 61 to 64 of `session.rs`. | A check-off on revision 1's `it_2`. `th_9`, made on revision 1, with its quoted text. One event. |
| You choose *Approve*. | A held response for revision 1, due in 15 seconds. Agents see no change. |
| Five seconds later the agent submits a new head that addresses `th_9`. | Revision 2 with its own copy of both items. `it_1` covers lines that changed, so it is unread and marked as changed. `it_2` is the same, so its check-off is carried. `th_9` is addressed. |
| The 15 seconds pass. | The response is delivered for revision 1. Status stays `pending`, because revision 2 has no response. The review stays in the queue, and the header says your answer was to revision 1. |
| The agent's wait returns. | It receives `response.set` with `revision: 1` and the review's state with `latest_revision: 2` and no response to it. It keeps waiting. Neither revision matches the hook. Revision 1 is out of date and revision 2 is unanswered. |
| You read `it_1` in revision 2 and choose *Approve*. | A held response for revision 2, then a delivered one. Status `responded`. The review moves to the history. A hook checking for `approve` on this review and revision now passes for its tree if no other blocking review of the tree is pending. |
| A week later you open the entry in the history and switch to revision 1. | Its two items as they were, your check-off on `it_2`, `th_9` at lines 61 to 64 of that head, and your *Approve*. |

## Events

Every change an agent may need to know about appends an event with a sequence number that only
increases. There is one sequence for the whole daemon, so the order of events is defined across
reviews, and an event is appended in the same step as the change it reports. Three things you do append none: checking an item off, writing a draft, and giving a
response that is still inside its undo window. An agent reads how far you have read as counts.

| Event | When |
| --- | --- |
| `review.submitted`, `review.opened` | The agent submits; you open it for the first time |
| `review.amended` | The agent changes the title or summary. Carries the fields that changed. |
| `items.added` | You or an agent append items. Carries their ids and, for a review, the revision number. |
| `reading_list.set`, `reading_list.removed` | An agent writes or replaces a repository list. You can remove it, or an agent can if none of the items are yours. The set event includes its title, item ids and moves. |
| `item.removed` | You remove one of your items and its check-off. Carries the item id and, for a review, the revision number. |
| `items.amended` | The agent changes the reading list. Lists moves and items removed after you checked them off. |
| `thread.created`, `comment.added` | You or an agent comment |
| `thread.claimed` | An agent session claims or releases a thread, or a claim lapses |
| `thread.state_changed` | A thread is addressed, declined, resolved or reopened |
| `response.set` | Your response is delivered. It names the revision and identifies who recorded the choice. |
| `revision.added` | The agent submits a revision, including any moves |
| `review.mode_changed` | You or an agent switch modes, or policy changes the mode on a new revision |
| `review.withdrawn`, `review.closed` | The review ends |

`moved` lists the ids of items whose section title changed, including moves to or from
an ungrouped position. It follows the new order. A move alone keeps the check-off.

Events are notifications. The stored review is the truth. If a thread is resolved and then
reopened, the agent sees two events and the later one wins, and reading the review always returns
the current state.

A delivered answer produces a `response.set` event with the chosen option and any note.

### JSON in the store

Schema version 4 adds the optional `state_session` on threads. For older discussions
it uses the last state change in the event log. Saved calls and replies stay as
recorded, so retries across the upgrade return their original results.

Schema version 3 keeps old thread labels as optional legacy data. It leaves thread ids,
claims, states, mapped anchors, comments, check-offs, event positions and saved replies
in place. New threads omit the field and state changes are independent of the wording.

Schema version 2 adds repository lists. Opening a version 1 store removes generated items
and their check-offs and updates saved receipts. Older items may lack `added_by`.
Earlier documents and receipts can have `priority` in place of `section`. The label is
read as the title. Replay compares the same fields in saved inputs, leaving kind data
alone. Historical events retain their original fields.
Times are milliseconds since the Unix epoch. Review ids use `rv_` and hexadecimal digits, thread ids use `th_` and decimal digits. Item ids belong to
the kind. The core keeps kind-specific fields in `payload`, `target` and anchor `data`. The code
tool maps repository arguments and paths to those fields and adds links and statistics to its
result. For example, a submission to the core can look like this.

```json
{
  "kind": "code", "scope": "app", "agent": "author", "mode": "blocking",
  "title": "Session expiry", "summary": "Clear expired sessions", "follows": null,
  "payload": {"head": "HEAD"}, "options": null,
  "items": [{"id": "intro", "section": "Getting started", "note": "Check the cutoff", "target": {"path": "src/expiry.rs"}}]
}
```

A submission receipt contains the saved revision fields plus `review_id`, `mode` and `carried`
(an array of item ids). The receipt can include extra warnings for the submitting agent.
Older revisions can lack `blocking_required`. In that case the daemon checks the
saved rules against the saved manifests for the reader and again when asked to
lift a block. If those manifests are unavailable, you can still read the
discussion and the review stays blocking.
The store sets `added_by` from the caller, ignoring any attribution in the input.
This example abbreviates the saved snapshot metadata.

```json
{
  "revision": 1, "title": "Session expiry", "summary": "Clear expired sessions", "notes": "",
  "payload": {"head": {"requested": "HEAD"}, "base": null, "stats": null}, "rules": {}, "changed": [],
  "items": [{"id": "intro", "section": "Getting started", "note": "Check the cutoff", "target": {"path": "src/expiry.rs"},
             "added_by": {"by": "agent", "session": "s"}}],
  "default_options": true, "blocking_required": false,
  "options": [{"id": "proceed", "label": "Proceed"},
              {"id": "revise", "label": "Revise"}],
  "warnings": []
}
```

A comment target names a revision or a scope. The author fields appear directly on a comment.
A check-off belongs to the human view. The following examples show each value separately.

```json
[
  {"type": "review", "review": "rv_1", "revision": 1},
  {"type": "scope", "scope": "app", "kind": "code"},
  {"by": "human", "assistant_drafted": true, "body": "Why?", "at": 10, "draft": false},
  {"by": "agent", "session": "s", "body": "To limit risk.", "at": 20, "draft": false},
  {"at": 15, "carried": false}
]
```

**Attribution (proposed).** Agent session names are self-declared coordination labels.
A browser pairing records a private `browser.paired` event outside all review scopes
with `browser_session` and `paired_at`. The held answer keeps that public session id
through delivery, so the `response.set` event can be compared with the pairing time
even after revocation. A decision recorded through an agent carries `agent_session`
instead of a browser id. Older answers can lack both fields. No credential goes in an event.

An event combines its envelope with the fields for that event. `by` is `human`, `agent` or
`system`. Agent events include the session. On a response, `answered_at` records the choice
and `at` records delivery. A thread creation includes the whole thread, with its original
anchor, current anchor and published comments. Later events use its id.

```json
[
  {"seq": 6, "scope": "app", "kind": "code", "review": "rv_1", "by": "agent", "session": "s",
   "at": 20, "type": "comment.added", "thread": "th_1",
   "comment": {"by": "agent", "session": "s", "body": "To limit risk.", "at": 20, "draft": false}},
  {"seq": 7, "scope": "app", "kind": "code", "review": "rv_1", "by": "human",
   "at": 30, "type": "thread.state_changed", "thread": "th_1", "state": "resolved", "revision": null}
]
```

These are the remaining event fields after removing the common envelope. Opening, closing
and withdrawing carry just the event type alongside the envelope.

```json
[
  {"type": "review.submitted", "revision": 1, "mode": "blocking"},
  {"type": "review.amended", "revision": 1, "title": "Revised expiry check"},
  {"type": "items.added", "revision": 1, "items": ["intro"]},
  {"type": "reading_list.set", "title": "Session expiry", "items": ["intro"], "moved": []},
  {"type": "items.added", "items": ["next"]},
  {"type": "reading_list.removed"},
  {"type": "items.amended", "revision": 1, "moved": ["intro"], "removed": []},
  {"type": "thread.claimed", "thread": "th_1", "claimed_by": "s"},
  {"type": "review.mode_changed", "mode": "non_blocking"},
  {"type": "revision.added", "revision": 2, "notes": "Updated cutoff", "carried": ["intro"], "moved": []}
]
```
