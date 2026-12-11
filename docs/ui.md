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

### One viewer, with or without a diff

There is one viewer and it has no modes. What it shows is set by two things in its header:

```
src / auth / session.rs      at  [ review head 4b77 ]    compared with  [ review base 9c1e  v ]
```

- **At** is the snapshot you are looking at: a commit, a branch, or the working tree.
- **Compared with** is what the diff is against. Its choices are:
  - *nothing*: the code as it is, with no diff;
  - the parent commit;
  - the point where this branch left the default branch;
  - `HEAD`, when looking at the working tree, which shows what is uncommitted;
  - any other branch, tag or commit;
  - in a review: the review's base (the default there), or an earlier revision, which shows only
    what changed since.

Changing either one changes what the diff layer shows and nothing else. The file stays open at the
same place, and the explorer, highlighting, navigation, search, the assistant and voice carry on as
they were. One key turns the comparison off and on, for a quick look at the code without the diff.

Opening a repository with no review, `rvw open <repo>`, starts with the working tree compared with
nothing. Opening a review starts with the review's head compared with its base, and adds the
reading list, marks and threads. In a review you can still change the comparison to look around.
The review itself stays tied to the comparison it was submitted with, and that is one click away.

The exact form of the two selectors is open. What is fixed is that there is one viewer and that the
comparison is optional.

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

When there is a comparison, the default view is the **whole file, with changes inline**: added lines in green, removed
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
entry from anywhere (`F8` and `Shift-F8`, or `]q` and `[q` in Vim mode), so you can walk a list while your attention stays on the code.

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
want, and a notice shows what changed, with an undo. The settings page exists for looking, and
for changing something by hand when that is quicker. It has a search box, the handful of settings
most people touch, a view of what differs from the defaults, and the recent changes with who made
them. See [configuration.md](configuration.md).

## Keyboard

Everything can be done from the keyboard. There are two key modes, and every binding in either can
be changed.

- **Standard**, the default. Arrow keys and the shortcuts people know from editors and from web
  apps. Nothing to learn before the first review.
- **Vim**, optional. The code is navigated with Vim's motions. It is one setting,
  `keys.mode = "vim"`, which you can turn on by asking an agent or on the settings page.

The command palette lists every action with its current key, in both modes, and is the way to find
anything not shown below.

### Actions and their keys

| Action | Standard | Vim mode |
| --- | --- | --- |
| Move the cursor | Arrows, `Home` `End`, `PageUp` `PageDown`, `Ctrl-Home` `Ctrl-End` | Vim motions, see below |
| Select text | `Shift` with the movement keys, or the mouse | `v`, `V` |
| Copy | `Ctrl-c` | `y` |
| Search in the file | `Ctrl-f`, then `Enter` / `Shift-Enter` | `/` `?`, then `n` / `N`; `*` `#` for the word under the cursor |
| Go to a line | `Ctrl-g` | `:` and the number, or the number and `G` |
| Go to definition | `F12` | `gd` |
| Go to implementation | `Ctrl-F12` | `gi` |
| Find references | `Shift-F12` | `gr` |
| Peek the definition | `Alt-F12` | `K` |
| Back / forward in jump history | `Alt-Left` / `Alt-Right` | `Ctrl-o` / `Ctrl-i` |
| Next / previous change in the file | `Alt-Down` / `Alt-Up` | `]c` / `[c` |
| Next / previous entry in the location list | `F8` / `Shift-F8` | `]q` / `[q` |
| Next / previous item in the reading list | `j` / `k` | `Ctrl-j` / `Ctrl-k` |
| Accept the item and move to the next | `x` | `x` |
| Mark the item needs changes | `r` | `r` |
| Comment on the line or selection | `c` | `c` |
| Open the assistant with the current context | `a` | `a` |
| Ask the assistant to explain the selection or name | `Shift-a` | `ga` |
| Toggle split view | `s` | `s` |
| Turn the comparison off / on | `d` | `d` |
| Choose what to compare with | `Shift-d` | `D` |
| Changes only / whole file | `z` | `zM` / `zR` |
| Fold or unfold at the cursor | `Ctrl-Shift-[` / `Ctrl-Shift-]` | `za` |
| Show the explorer and reveal the current file | `e` | `-` |
| Find a file | `Ctrl-p` | `Ctrl-p` |
| Command palette | `Ctrl-Shift-p` | `:` |
| Dictate (hold or tap) | `Ctrl-Space` | `Ctrl-Space` |
| Settings | `Ctrl-,` | `Ctrl-,` |
| Show all keys | `?` | `g?` |

Go-to-definition is also a modified click in both modes. Jump history is tied to the browser's
history, so the browser's own back and forward buttons and keys do the same thing.

Some standard keys (the function keys, `Ctrl-p`, `Ctrl-Shift-p`) belong to the browser when the UI
runs in an ordinary tab, and not every browser lets a page take them. The standard defaults are
therefore settled by testing in each browser, and every action is reachable from the command
palette whatever happens to its key. An app-mode window or a packaged shell frees those keys, which
is one of the inputs to the [shell decision](decisions.md#d1-application-shell). Vim mode is mostly
unaffected, since it uses plain letters.

Single letters can be actions because nothing can be typed into the code. Inside a text field (the
comment composer, the chat, an answer box) keys type text as usual, and `Escape` returns to the code.

### Vim mode

Vim mode is for moving through text the way Vim users already do. It covers navigation and leaves
out editing, which a read-only viewer has no use for.

**Included.**

| Group | Keys |
| --- | --- |
| Characters and lines | `h` `j` `k` `l`, `0` `^` `$`, `gg` `G`, `{count}` before a motion |
| Words | `w` `b` `e` `ge`, and `W` `B` `E` |
| Find in line | `f` `F` `t` `T`, then `;` and `,` |
| Blocks | `{` `}` by paragraph, `%` to the matching bracket |
| Screen | `Ctrl-d` `Ctrl-u`, `Ctrl-f` `Ctrl-b`, `H` `M` `L`, `zz` `zt` `zb` |
| Search | `/` `?` `n` `N`, `*` `#` |
| Selection and copy | `v` `V`, then `y` to copy to the system clipboard |
| Jumps and marks | `Ctrl-o` `Ctrl-i`, `m{a-z}`, `'{a-z}`, `''` |
| Folds | `za`, `zM`, `zR` |
| Code navigation | `gd` `gi` `gr` `K`, `]c` `[c`, `]q` `[q` |

**The review actions fit in the gaps.** Vim's editing keys (`x`, `r`, `c`, `s`, `a`, `d`) do
nothing in a read-only buffer, so in Vim mode they are the review actions: accept, needs changes,
comment, split, assistant, comparison. They are the same keys as in standard mode, so the two modes differ only in how
you move.

**Left out.** Insert mode and every editing command, registers other than the clipboard, macros,
and the command line apart from `:` with a line number, which otherwise opens the command palette.

**Text fields.** The composer and the chat use ordinary text editing in both modes. Vim editing
inside those fields is a possible later option.

**Where it comes from.** The motions are a layer over the viewer's cursor, not a second viewer, so
everything else (selection, comments, the location list, the assistant's context) works the same in
both modes. How that layer is built depends on the viewer: see
[decisions.md](decisions.md#d2-code-viewer).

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
