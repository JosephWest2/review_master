# User interface

The UI has one job: get you through a review quickly and with confidence. It is read-only and
keyboard-first. This document describes the layout and the interactions. Visual design comes later.

## Principles

- **Nothing you did not ask for.** No editing, no terminal, no extensions panel, no settings
  sprawl. Each control on screen serves reading, deciding or commenting.
- **It works before you configure anything.** Every option has a default chosen to be right for
  most people. Changing an option is remembered. There is no first-run wizard.
- **The next thing is always one key away.** The reading list is a queue. Accepting an item moves
  to the next.
- **Never wait, never lose your place.** Files open from precomputed data. The next item is
  prefetched. Every jump can be undone with one key.
- **Never change what you are reading.** New revisions and new events arrive as notices.

## Layout

```
+----------------------------------------------------------------------------------------------+
| Move sessions to the database    BLOCKING    High 2/5  Medium 1/9  Low 0/4  Unlisted 3       |
| agent waiting                                          [Request changes]  [Approve]          |
+------------------------+--------------------------------------------------+------------------+
| READING LIST           | src / auth / session.rs            Unified  ...  | NOTE             |
| HIGH                   |--------------------------------------------------| Replaces the     |
| > session.rs    41-97  |  39   fn load(&self, id: &Id) -> Option<Session> | in-memory map    |
|   0042_sessions.sql    |  40       let row = self.db.get(id)?;            | with a table...  |
| MEDIUM                 |  41 -     self.map.get(id).cloned()              |                  |
|   mod.rs               |  41 +     let session = Session::from(row);      | THREADS          |
|   login.rs             |  42 +     if session.expires_at < now {          | must fix  61-64  |
| LOW                    |  43 +         return None;                       | "This leaves the |
|   Cargo.lock           |  44 +     }                                      |  expired row..." |
| UNLISTED (3)           |  45 +     Some(session)                          |                  |
|   session.rs (rest)    |  46   }                                          | CHANGED SYMBOLS  |
|------------------------|                                                  | SessionStore     |
| FILES                  |                                                  |   load           |
| v src                  |                                                  |   save           |
|   v auth               |                                                  |                  |
|     > session.rs   M   |                                                  |                  |
|       mod.rs       M   |                                                  |                  |
+------------------------+--------------------------------------------------+------------------+
```

- **Header.** Title, mode, progress per priority, whether an agent is listening, and the verdict
  buttons. In a blocking review, Approve is enabled when the gate is satisfied.
- **Left panel.** The reading list above the file explorer. Both are visible, so you see the file
  being revealed in the tree when you open it. Either can be collapsed.
- **Centre.** The code viewer.
- **Right panel.** The current item's note, the threads in this file, and the changed symbols. It
  collapses. The assistant's chat opens here too.
- **Location list.** A panel that opens along the bottom when something produces a set of places:
  find-references, search, or the assistant.

Above all reviews sits the **inbox**: everything waiting for you, across repositories and agents,
with blocking requests first. Each entry shows its kind (a code review, a question), who asked and
from which session. When a blocking review or a question arrives, the daemon sends a desktop
notification, so that it does not depend on a tab being open.

### Exploring without a review

The same viewer opens any repository at any commit, with no review involved: `rvw open <repo>`. The
explorer, highlighting, navigation, search, the assistant and voice all work. There is no reading
list and nothing to mark. It is the tool for looking around a code base, and a review is the same
thing with a diff and a list on top.

## Reading list

Items grouped by priority, in the agent's order, then the unlisted items: changed files the agent
did not list, and the rest of files it listed only in part. Each row shows the file name, the line
ranges, the mark, and a count of open threads. Selecting a row opens the file at the
first range.

The rubric is one click away from the list, so you can see what the agent was told high, medium and
low mean.

## File explorer

The explorer shows the tree of the head snapshot. It is read from git, so it shows exactly what is
in the commit and nothing else.

- Changed files carry a status letter and a dot in their priority colour. Directories show a count
  of changed files beneath them.
- **Opening any file reveals it in the tree**: the tree expands to the file and scrolls it into
  view, whether you got there from the reading list, a link, or go-to-definition.
- A toggle switches between the whole repository and changed files only.
- A fuzzy file finder opens any file in the snapshot by name.

## Code viewer

The default view is the **whole file at head, with changes inline**: added lines in green, removed
lines in red in the place they were removed from, changed words marked inside changed lines. This is
the unified view of a normal git diff, except that the whole file is there, so you read the change
in its context and can scroll anywhere.

Toggles, each bound to a key:

| Toggle | Effect |
| --- | --- |
| Changes only | Collapse unchanged regions to a few lines of context |
| Split | Base on the left, head on the right |
| Whitespace | Hide whitespace-only changes |
| Fold unchanged | Fold functions the change did not touch |
| Wrap | Wrap long lines |

The choices are remembered as your defaults.

In the gutter and margins:

- Line numbers for head, and for base on removed lines.
- A bar in the priority colour beside the ranges the agent pointed at, with the note pinned above
  the first range.
- Markers for threads.
- A scrollbar overview showing where the changes, the agent's ranges and the threads are in the
  file.

Files that are not part of the change open in the same viewer, at the head snapshot, with a banner
saying so. That is where go-to-definition usually lands.

### Navigation

The viewer has a **cursor**, as a read-only editor buffer does. It moves with the usual motions (by
character, word, line, page, to a search match) and with the mouse, and it is what "the name under
the cursor" refers to. Nothing can be typed into the code.

- **Go to definition** on the name under the cursor, or with a modified click. A result the code
  itself determines (a local, an import) jumps. A match by name alone opens a list in place, best
  match first, with each candidate's signature and path. A badge says how the answer was found. See
  [code-intelligence.md](code-intelligence.md#go-to-definition-in-tiers).
- **Go to implementation** on an interface, a trait or one of its methods lists the implementing
  types or methods.
- **Peek** shows the definition in an inline panel without leaving the file.
- **Find references** lists uses of a name, with those inside the change first. The results open in
  the location list.
- **Back and forward** walk the jump history. A jump never loses your place in the review: the
  reading list keeps its selection, and one key returns to the current item.
- **Hover** shows the signature line of the definition, when there is exactly one.

### Location list

Any set of places in the code is shown the same way: a titled list of locations, optionally grouped,
each with its file, its lines, a preview of the line and, when there is one, a reason. Selecting an
entry opens it in the viewer with the range highlighted. Two keys step to the next and previous
entry from anywhere, so you can walk a list while your attention stays on the code.

Find-references, search and the assistant all fill this one panel. A list stays until it is
replaced, and earlier lists can be recalled.

### Why a custom viewer

An editor component would bring editing, input methods and incremental parsing, none of which is
needed here. What is needed (tokens computed elsewhere, removed lines that are real navigable text,
comment rows between lines, switching between unified and split without re-layout) cuts against how
an editor models a document. The proposal is a small virtualized renderer over the daemon's rows.
The risks are the things an editor core gives for free: the cursor, text selection and copy across
rows that are not in the DOM, find-in-file, wrapped lines, and accessibility. So the custom renderer
has to beat a read-only CodeMirror 6 in a spike before it is chosen.
[decisions.md](decisions.md#d2-code-viewer) compares the options.

## Commenting

Commenting has to be as cheap as thinking the thought.

- Select text, or put the cursor on a line, and press the comment key. A composer opens under the
  line. The selection is the anchor.
- Choose the intent with one key: must fix, suggestion, question, note. The default is suggestion.
- A second key posts. Escape keeps the draft.
- Threads show inline under their lines and in the right panel. Replies from the agent appear live.
- Comments can also be left on a whole file or on the review.

In a blocking review, marking an item *needs changes* opens the composer if the item has no thread
yet.

## Assistant

A chat panel for asking about the code and being taken to it. It is described in
[assistant.md](assistant.md). What matters for the UI:

- One key opens the chat with your current context attached: the file, the visible lines, the
  selection, the name under the cursor.
- Its answers do things in the viewer. A list of related files arrives as a location list. "Take me
  to" opens the place and highlights it. A walkthrough arrives as a tour, with the narration for each
  stop shown beside the code.
- Every reference to code in an answer is a link to a location that has been checked against the
  snapshot.
- Three shortcuts skip the typing: explain the selection, ask about this change, ask about this
  name.
- It never marks, resolves or approves. It can draft a comment for you to post.

If no way to reach a model is found, the panel shows one field for a key and nothing else changes.

## Voice

Every text field accepts dictation: the comment composer, the assistant chat, answer boxes. Hold the
voice key and speak, and the text appears as you talk. In the assistant chat, releasing the key
sends the message, so "show me where this is used" needs no typing at all. A speech provider is
chosen automatically for the platform. See [voice.md](voice.md).

## Settings

Most changes to settings are made by asking: you tell a coding agent or the assistant what you
want, and a notice shows what changed, with an undo. The settings page exists for looking and for
the few things only you may change. It has a search box, the handful of settings most people touch,
a view of what differs from the defaults, and any requests from agents waiting for your
confirmation. See [configuration.md](configuration.md).

## Keyboard

Proposed defaults, in the vim tradition. All rebindable.

| Key | Action |
| --- | --- |
| `h` `j` `k` `l`, `w` `b`, `gg` `G`, `Ctrl-d` `Ctrl-u` | Move the cursor in the code |
| `J` / `K` | Next / previous item in the reading list |
| `]c` / `[c` | Next / previous change in the file |
| `x` | Accept the item and move to the next |
| `r` | Mark the item needs changes |
| `v` / `V` | Select text / whole lines, to comment on or to ask the assistant about |
| `c` | Comment on the line or selection |
| `gd` | Go to definition |
| `gr` | Find references |
| `gi` | Go to implementation |
| `gp` | Peek the definition |
| `Ctrl-o` / `Ctrl-i` | Back / forward in jump history |
| `]q` / `[q` | Next / previous entry in the location list |
| `a` | Open the assistant with the current context |
| `ga` | Ask the assistant to explain the selection or the name under the cursor |
| `Ctrl-Space` (hold or tap) | Dictate into the focused field, or to the assistant when no field is focused |
| `Ctrl-p` | Find a file |
| `/` | Search in the file |
| `s` | Toggle split view |
| `z` | Toggle changes only |
| `e` | Toggle the explorer and reveal the current file |
| `,` | Open settings |
| `?` | Show all keys |

## How it stays fast

- The daemon sends rows and tokens. The client does no diffing and no parsing.
- The viewer draws only the rows on screen. Code rows share one height, so positions are computed,
  not measured. The exceptions (wrapped lines, inline threads, pinned notes, peek panels) are
  measured once and kept in an index of offsets.
- Opening a link from cold has its own budget, because a click in a chat window opens a new tab
  each time.
- The next item in the reading list is fetched before you ask for it.
- Recently viewed files stay in memory, so back and forward are instant.
- Payloads are compact and compressed. Live updates come over one event stream.
