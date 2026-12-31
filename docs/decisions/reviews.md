# Decisions: reviews

## D4: Enforcing a blocking review

**Decision.** Tool descriptions tell agents to wait for the answer. `rvw gate` in a local Git hook
gives a repository that wants one a hard stop. The caller names the review, the revision and the
option it expects, and a pending blocking review of the same tree still stops it.

**Status.** Accepted as built.

**Reason.** Each review defines its own options, and even `ship` can mean different things on two
reviews, so the gate compares ids and never interprets labels. It guards against slips by capable,
cooperative agents, such as merging the wrong commit or a change made after approval. It does not
guard against an agent set on cheating, and it is optional (D17).

**What would change it.** A need for enforcement where merges happen. An approval would then be
exported as a signed record that hosted CI can verify, together with the hosting integration.

**Alternatives.** The agent only waits: it depends on instructions, and is kept as the default. A
status on the hosting service: it ties a local tool to a service and to credentials.

## D18: The submission sets the response options

**Decision.** The submitting agent sets the options: each has an id, a label and an optional line
saying what the agent will do with it. A response is one option or none, plus a note. Without one it is
stored so, and approves nothing. Nothing is fixed as accept or reject, and there is no verdict on each
item: a check-off is a reading aid.

**Status.** Accepted as built.

**Reason.** A fixed verdict backs the tool into a corner: one review needs only *Seen*, another
three alternatives. People comment where they have something to say and then answer the whole.
It is in the core because the viewer and the agent need one record of the choice, on the revision
the reader saw. Often the comments say it all, and none of the options fits.

**What would change it.** Nothing foreseen.

**Alternatives.** Approved or changes requested, declared by the review's kind, with a mark on
each item that gates approval: rejected for the reasons above. A made-up option for none: an agent or
the gate could take it for one that was offered.

## D21: A queue and a history, and status that does not follow Git

**Decision.** Two lists: the queue, waiting for you, and the history, what you have dealt with,
which can be reopened. Responding moves a review from one to the other. No status changes because
of Git.

**Status.** Accepted as built.

**Reason.** Status driven by Git worked for some reviews only: a squash or rebase changes commit
ids, a question has no commits, and uncommitted work is on no branch. With a history, it also
changed nothing you see.

**What would change it.** Nothing foreseen.

**Alternatives.** One inbox, with a review closed when its work is found merged: for the reasons
above. Archiving after a retention period: a history has to open the code, so its pins are kept.

## D22: Exploring and reviewing are one system

**Decision.** Both open a snapshot in the same viewer. A review adds a request for you to answer.
Exploring has no request and so no status: it is the same lifecycle with nothing in it, not a
second one.

**Status.** Accepted as built.

**Reason.** Notes made while reading are worth as much to the next agent as notes on a diff, so a
comment with no review belongs to the repository. A review is the repository at a comparison with
a list and a request added, so it opens in the same window.

**What would change it.** Nothing foreseen.

**Alternatives.** Giving an exploration a status, a placeholder option or a queue entry: it looks
joined, but adds states that mean nothing.

## D25: One list of everything, and plain comment and question boxes

**Decision.** One list, newest first, filtered by repository and by blocking. Items dealt with are
*resolved* and folded at the bottom. The launcher holds the list. `c` opens a comment box and `q`
is to open a question box, and a box never changes kind. Comments carry no intent: people and
agents write what they mean, and the model interprets it.

**Status.** Plain comments accepted 2026-12-12. The launcher is built. The question box waits for
the assistant.

**Reason.** Menus and sections ("waiting on you", repositories, history) were heavier than a
filter. The launcher has room for reviews beside repositories and keeps the review screen's width.
Interpreting a comment belongs to the model.

**What would change it.** Nothing foreseen.

**Alternatives.** Sidebar tabs: heavier than a filter. A rail at the far left: the launcher has
more room. An intent to pick on each comment: classifying it is the model's job.

## D31: A pull request can be reviewed

**Decision.** Review Master should be usable to review a pull request, with its description as the
review's summary. Nothing is written back to the hosting service until that is decided.

**Status.** From the owner 2026-12-11. Not built; proposed for after the first usable version. The
proposed form is [issue #20](https://github.com/JosephWest2/review_master/issues/20).

**Reason.** None recorded.

**What would change it.** None recorded.

**Alternatives.** None recorded.

## D32: The sections of a reading list are free-form

**Decision.** The author names the sections and sets the reading order. The program has no
built-in section names. There is one level.

**Status.** Accepted 2026-12-12. Built.

**Reason.** The author knows which order makes the code easiest to read: authentication and then
the front end, say, or a request from its entry point to storage.

**What would change it.** Nothing foreseen.

**Alternatives.** Built-in priority categories: the author knows the order better.

## D33: An item the owner added is the owner's

**Decision.** An item the owner added stays until the owner removes it. An agent's new list
replaces the agents' items and keeps the owner's, with their check-offs. Where both name the same
place there is one entry, and it stays the owner's. In a repository's list, entries of another agent go
only when the new list's author asks for that.

**Status.** Accepted as built.

**Reason.** Amending a list or sending a new revision could otherwise drop an item the owner had
added, without anyone being told. An agent asked to explain one thing does not know that the list it
finds is still being read.

**What would change it.** None recorded.

**Alternatives.** An agent's list replaces the whole list: it drops the owner's items. Several lists for
a repository: a picker and a name for each, for something nobody has asked for.

## D39: Agents can read the reader's ticks

**Decision.** The reader ticks each range of an item that has several. Agents can read which are
ticked, in a review and in a repository's list. Only the reader sets them.

**Status.** Accepted 2026-12-22. Built.

**Reason.** An agent can then explain or go on from what the reader has not reached. Before this,
agents saw only counts.

**What would change it.** Readers who want to keep their progress to themselves.

**Alternatives.** Ticks that stay private: the agent cannot tell where the reader is. Matching
ticks to ranges that an edit moved: left out, because a wrong match marks unread code as read.

## D40: Any changed file can be marked as read

**Decision.** Ticks belong to the items of a reading list. A changed file that is not on the list has
a mark of its own, which is the person's: agents are not told of it, and an approval does not ask for
it. `x` sets whichever the open file has. Neither sets the other: only the person marking a file marks
it as read. Where there is no list, `x` also goes on to the next changed file that is not marked. A held
key does not count for the file that came, nor does a press before its code is there or at once after.

**Status.** From the owner 2026-12-28. Built.

**Reason.** In a large change without a list, or for files that the list leaves out, nothing showed
what had been read. The mark is kept for the change and not for a review or a path, because the same
change is met again in the next revision, in the repository and in another worktree.

**What would change it.** People who read together and want to see each other's marks.

**Alternatives.** Adding unlisted files to the list: the reader loses the path the agent chose (D24).
Marks for each review: the same change would have to be read again elsewhere. Marking a file with its
last entry: entries can leave out lines of the change, which would then count as read everywhere.

## D43: Each explanation has a reading list of its own

**Decision.** A repository has any number of reading lists, and a window shows one of them. A review has
exactly the submitted one. A list is the same explanation again if the same session gives it the same
title, or if the call has its id. Whoever wrote a list last is its author. A window opens the one read
last there, or else the newest, and keeps it until the person or a `show` changes that. If the open
one is removed, the newest takes its place. The person can take a removal back: the list is deleted
only when the daemon starts a day or more later.

**Status.** From the owner 2026-12-30; built.

**Reason.** With one list, a second explanation was refused, mixed into the first or put in its place.

**What would change it.** Agents that give one explanation a new title each time, so that lists pile up.

**Alternatives.** An explanation stored as a review: a review holds a fixed commit, revisions and an
answer, and an explanation follows the code. One list for each session: an agent explains more than one
thing. A title alone: two agents would write over each other.
