# User interface

The same viewer opens a repository or a code review. You point at code and press a key.
The launcher lists repositories and code reviews. Standalone questions and other kinds of
review are outside the project for now ([D34](decisions.md#d34-project-scope)).

## Principles

- **Nothing you did not ask for.** No editing, no terminal, no extensions panel, no settings
  sprawl. Each control on screen serves reading, deciding or commenting.
- **It works before you configure anything.** Every option has a default chosen to be right for
  most people. Changing an option is remembered. There is no first-run wizard.
- **The next thing is always one key away.** The reading list is a queue. Checking an item off moves
  to the next.
- **Point, then press.** Whatever is under the mouse pointer is what a key acts on. There is no
  cursor to move there first.
- **Never wait, never lose your place.** Files open from precomputed data. The next item is
  prefetched. Every jump can be undone with one key.
- **Never change what you are reading.** New revisions and new events arrive as notices.

## Layout

```
+----------------------------------------------------------------------------------------------+
| Move sessions to the database    BLOCKING [Settings] [Summary] [Request changes] [Approve]   |
+------------------------+------------------------------------------------------------------+--+
| READING LIST  2/5 [eye]| src / auth / session.rs                             Unified  ... |  |
| Session storage        |------------------------------------------------------------------|= |
|   [ ] session.rs  41–97|  39     fn load(&self, id: &Id) -> Option<Session>               |= |
|   [x] 0042_sessions.sql|  40     let row = self.db.get(id)?;                              |=o|
| Sign in                |  41 -   self.map.get(id).cloned()                                |= |
|   [x] mod.rs           |  41 + i let session = Session::from(row);                        |[]|
|   [ ] login.rs         |  42 + 2 if session.expires_at < now {                            |[o|
| Dependencies           |  43 +       return None;                                         |[]|
|   [ ] Cargo.lock       |  44 +   }                                                        |= |
|------------------------|  45 +   Some(session)                                            |= |
| FILES         [Filter] |  46     }                                                        |=o|
| v src                  |                                                                  |= |
|   v auth               |                                                                  |  |
|     > session.rs   M   |                                                                  |  |
|       token.rs         |                                                                  |  |
+------------------------+------------------------------------------------------------------+--+
```

- **Header.** The title, a *Blocking* mark when the review is blocking, the
  [Settings](#settings) gear, *Summary* and the review's response options. The submission
  sets the options. The two in the picture are examples. See [Responding](#responding).
  The header has no counters or indication of whether an agent is listening. Only blocking
  reviews carry a mark, both here and in the launcher.
- **Summary.** The document icon and *Summary* label show and hide the summary of the whole
  review. They light up while it is open. A vertical divider separates this control from the
  answers, *Respond* or *Undo*. It disappears when no response action is available.
  When space is tight, the summary keeps its icon, the held label shortens to keep
  *Undo* visible and the revision link keeps the new number. The summary opens at the top right, under the header and over everything
  else there, the assistant included. The box is big enough to read a real summary, with
  headings and lists, and scrolls if the summary is longer. It is not a card over the code
  ([D26](decisions.md#d26-a-right-panel-that-can-be-put-away)). The summary is the one the agent
  wrote, or the pull request's description when the review was opened from a pull request
  ([D31](decisions.md#d31-a-pull-request-can-be-reviewed-and-its-description-is-the-summary)).
- **Waiting for an answer.** On the latest pending revision, open *Summary* and choose
  *Make informational* to let the agent continue, or *Make blocking* to ask it to wait.
  A policy that requires blocking appears here in place of the button. The control
  stays hidden while an answer is held. A change from here or from an agent updates
  the header, summary and launcher filters without moving you or changing the choices.
- **Note bar.** The open item's note has one line above the code. If the rendered Markdown
  fits across the whole bar, there's no button. When a line wraps or more content follows,
  click anywhere on the bar to expand or collapse it, or focus the button and press Enter or
  Space. A click on text waits briefly so you can double-click to select a word. Clicking empty
  space or the button works immediately. Selecting text and clicking links leave the bar alone.
  The first line stays in place and a long note scrolls separately from the code.
  The bar checks the fit again when you resize, toggle a panel or zoom. Opening another item
  starts with its note folded.
- **Left panel.** The reading list above the file explorer. Both are visible, so you see the file
  being revealed in the tree when you open it. Either can be collapsed.
- **Centre.** The code viewer. Nothing is ever inserted between lines of code. A thread, a draft
  or an annotation is a marker beside its line (`i` and `2` in the picture), and what it holds
  opens over the code. See [Over the code, never between the lines](#over-the-code-never-between-the-lines).
- **Marks strip.** The scrollbar at the right edge shows the whole file, with a coloured mark
  for each annotation, comment and question. Click a mark to go to it.
- **Right panel.** It can be put away, and so can the left panel. It is where you talk to the
  assistant, including asking it to write a reading list
  ([D26](decisions.md#d26-a-right-panel-that-can-be-put-away)). It holds no list of the threads
  or annotations in a file. The [symbols list](#finding-things) opens here when asked for.
- **Location list.** A floating panel on the right shows possible definitions, uses,
  search results and places an agent has picked out.

You move between reviews and repositories with a launcher: a button at the top left opens it
over the whole window, with reviews (open, then resolved) beside repositories. This is the working
reference, chosen from the [mockups](mockups/README.md) over a rail and over sidebar tabs. The rest of this section follows the owner's feedback on them
([D24](decisions.md#d24-solid-code-a-plain-header-and-a-curated-reading-list)).

The launcher shows one list of reviews across repositories and agents, newest first by
default. You can filter by repository and blocking status, change the order, and search
previous reviews. Each entry shows who asked and from which session. Pending reviews are the
queue. Answered, closed and withdrawn reviews are folded under **Resolved** at the bottom.
Unfold them to see what you chose and reopen a review as you left it. You can resolve a
review yourself by closing it. A new revision returns the review to the queue. See
[D25](decisions.md#d25-one-list-of-everything-and-plain-comment-and-question-boxes) and
[queue and history](review-model.md#queue-and-history). A new blocking review or
revision gives you an in-window notice with an Open button. Browsers with notification
permission also show a desktop notification. The viewer never asks for that permission.

### The review client

The same client runs at the paired browser origin and inside the desktop window.
The desktop window uses the review header or launcher as its title bar. Drag the title
or empty space to move the window. The system window controls stay clear of the review
actions and search field, including when you zoom. If the review actions scroll
sideways, you can still drag the window by the text above the scrollbar.
Background colors separate the sidebar, file toolbar, source and scrollbar. The
scrollbar thumb darkens or lightens on hover and while dragging. Focus rings,
the active line marker and the separator between comparison sides remain visible.

The launcher list scrolls below the header. In narrow windows its search field and Back to code move below the
window controls. Fullscreen and browser tabs use the regular header.

`l` opens the launcher. The repositories column filters reviews. Use `rvw .` to explore a
repository or a plain directory. In a review, *Revision* chooses the submission to read.
*At* and *Compare with* change the code shown alongside it.
Changing a comparison leaves the review and its reading requirements intact. When a newer
revision arrives you can open it from the header or continue where you are. A live update
leaves a response you are typing, code focus and scroll position alone.

`[` toggles the left panel. At widths up to 57 rem the panel starts closed, opens over the
code and closes when you choose a file or item, press Escape or click the backdrop.
`?` opens the commands and keys. The footer has the same command. Zoom scales the whole interface.
In the desktop app, press `Ctrl-+` or `Ctrl-=` to zoom in, `Ctrl--` to zoom out and
`Ctrl-0` to return to 100%. The numeric keypad works too. On macOS you can also
use Command. In a browser, use its zoom controls. When zooming makes the left panel
an overlay, an active file filter stays open so you can keep typing. If you leave
the pointer still over code, commands follow the line and side now under it.
This also works after switching files or layouts. Zoom preserves keyboard
selections and destinations reached with the keyboard, a marker, Back or Forward.
For example, after `j` or `k`, a comment still belongs to the reading-list
destination until you move the pointer or scroll that destination out of view.
If a results list covers that spot, closing the list keeps the last source target.

### One viewer, with or without a diff

There is one viewer and it has no modes. What it shows is set by two things, each with its own
small picker in the header:

```
src / auth / session.rs      [ sessions-to-db  v ]  vs  [ main  v ]
```

The first picker is what you are looking at and the second is what it is compared with. They are
picked independently. With no comparison the second reads *None*. Each shows only a name, and the
header carries no other words
([D29](decisions.md#d29-a-compact-comparison-control-that-agents-can-set)).

Each picker opens a short menu, and the two menus are the same apart from their title and one
line:

```
COMPARE WITH
[ Search...            ]
  None
* main
  sessions-to-db
  fix-login-test
```

- a title: "Compare with" on the second picker;
- a search field;
- *None* at the top of the second picker's menu, which shows the code as it is with no diff. It
  is in a different colour from the branch names, in the menu and in the picker, so that it is
  not taken for a branch called "None";
- *Working tree* and the local branch names. In a review, *Compare with* also offers earlier
  revisions.

The menu scrolls vertically, with one choice per row. Long names wrap within the row.
When you reopen a menu, the current choice is highlighted at the top, just after *None*
if that option is present. The arrow keys move through the list, including earlier revisions.
The highlight stays on the same choice as branches load. Typing narrows the list and keeps
the current choice in view if it still matches. You can also find a tag or enter a commit id
or expression such as `HEAD~1`. An agent can set either picker to any commit
([mcp-api.md](mcp-api.md#show-and-annotate)).

Git resolves a name you type. When a branch and tag share a name, you can pick a specific
row by clicking it or using the arrow keys and Enter. Confirming the checked row keeps the
snapshot you are reading, even if the branch has moved or a tag with the same name has
appeared. The menu remembers which branch or tag Git chose. For an expression or an older
snapshot without that information, it keeps the original name.

Changing either one changes what the diff layer shows and nothing else. The file stays open at the
same place, and the explorer, highlighting, navigation, search, the assistant and voice carry on as
they were. Press `d` to hide the comparison and again to restore it. Without a previous
comparison, exploration compares with `HEAD`.

When the base file changes or the comparison is hidden, the viewer keeps the active line
in place using the head side of its row. If that row has no head line or the target is
off screen, the first visible head line stays in place. If the whole view shows deletions,
the viewer uses the next head line, or the last one at the end of the file.

In a review, *Saved working tree* is the snapshot taken at submission. Choose *Working tree*
to follow edits on disk. Choosing an earlier revision in *Compare with* or pressing
*Previous revision* changes only the base to that revision’s saved head. The selection
in *At* stays in place. *Submitted* restores both sides of the selected submission.

Opening a directory with no review, `rvw .`, starts with the working tree and no comparison.
It is meant to be as habitual as opening an editor in a directory. A directory that is not in a git
repository opens the same way: it is a snapshot of the files on disk, with everything except
comparisons. Opening a review starts with the review's head compared with its base, and adds the
reading list, check-offs and threads. In a review you can still change the comparison to look around.
The review itself stays tied to the comparison it was submitted with, and that is one click away.
Check-offs and your response always belong to that comparison, whatever is on screen. A comment made
while looking at something else is anchored to the review's head or base when its line is in one
of them, which is the usual case. Otherwise it is attached to the file, with the line quoted.

An agent can set both, in the window you have open, through `show`
([mcp-api.md](mcp-api.md#show-and-annotate)). What is fixed is that there is one viewer and that
the comparison is optional.

**With no review open**, the layout is the same with less in it. The header shows the repository
and the two selectors, and no options. The left panel shows the file explorer. Where a review's
reading list would be, it shows the reviews waiting on this repository and any repository
reading list. You can start that list by adding an item. The marks
strip shows comments and annotations on the open file.

**Opening a review from there does not leave the window.** The reading list and the options
appear, the comparison changes to the review's, and a file that is in both stays open at the same
place. *Back to repository* restores your file, position, focus and comparison. So a review is something you
step into from a repository you are already reading, as well as something you open from the queue.

## Reading list

Items grouped into sections, in the order their author gave them. Each row shows the file name,
the line ranges, whether you have checked it off, and a count of open threads. Selecting a row
opens the file with the first line of the first range active. The header of the list says how many items you have read.

The reader leaves some code above a short range, placing its midpoint about a third of
the way down the code pane. Wrapped lines and intervening rows from the other side of a
comparison count towards its height. If that would hide the start, the first line sits
at the top instead. Scrolling stops at the file edges. If the lines above arrive later,
the reader adjusts for wrapping unless you've already scrolled, selected text or jumped
elsewhere. Back and Forward restore where you were reading. Opening the file from
the explorer starts at the top.

The author names and orders the sections. A list might start with "Follow the request"
and end with "Tests". There are no prescribed sections. Items sit a little indented under
their section title, one level deep. An item can also stand on its own.
See [D32](decisions.md#d32-the-sections-of-a-reading-list-are-free-form).

Every item has a checkbox. The eye button in the list header hides the items you have
checked off and shows them again. A section with no items left in view disappears until
there is something to show. The progress count always covers the whole list.

The list is curated. An agent writes it, or you add to it yourself, and nothing is put into it
automatically: a changed file that nobody listed is not in the list. You find such a file in the
[file explorer](#file-explorer), which marks every changed file and shows a dot on files in the list.
A repository with no review can have a reading list too, written by an agent when you ask for one.

`x` checks the current item off and moves to the next. A check-off means you have read the item.
It says nothing about what you thought of it: that goes in a comment.

For #8, send the [target shown in the row](mcp-api.md#the-uis-api) with each check or
uncheck. If the item changed or disappeared, refresh the list, checkboxes and progress
count. Explain the change and leave the next action to the reader. This also applies to
`x`, which advances only after a successful check.

The eye hides or shows read items. Open [Settings](#settings) for the review's rubric.
The plus button adds a path and optional line ranges, section and note. You can remove
your additions. A missing target stays on the list with its original path and ranges.
Choose an earlier revision to inspect it. The missing item has its own checkbox and
`x` works there too.

## Responding

The header shows each answer as a button with the label supplied for this review.
One review may offer only *Seen*, another *Approve* and *Reject*, another three alternatives.
The summary, response dialog, undo notice and history use those same labels.
If you give the choice to a coding agent, the summary shows which agent session
recorded it. The history can show a closed review and its chosen answer together.

`r` opens the choices from the keyboard. A number picks an option, and there is a field
for a note. Each option can include a description of what the agent will do next.
All choices have equal emphasis. By default you can answer at any time. When required
reading is on, every choice waits for a check on every listed item, including missing
ones. You can still close without answering.

Choose *Record response* to save the answer on this revision. You have 15 seconds
to undo by default. When the undo period ends, the answer, note and any held
comments become visible to agents together. The dialog shows how many held
comments will be published. Drafts left in the editor with Escape stay in that tab.
An agent waiting for feedback can pick up the response right away. Others can read
it later. See [review-model.md](review-model.md#responding).

## File explorer

The explorer shows the tree of the snapshot. For a commit it is read from git, so it shows exactly
what is in the commit and nothing else. For a working tree it is read from the files on disk,
leaving out what the ignore files leave out.

- The tree shows every file in the snapshot, changed or not. When there is a comparison, changed
  files carry a status letter (added, modified, deleted), and files in the reading list carry a dot.
  Directories show a count of changed files beneath them.
- The Files tree uses [Symbols](https://github.com/miguelsolorio/vscode-symbols) icons for
  folders and familiar filenames and extensions. Other files get a document icon. The icons
  ship together with the reader and work offline. The arrow beside a folder shows whether
  it is open.
- **Opening any file reveals it in the tree**: the tree expands to the file and scrolls it into
  view, whether you got there from the reading list, a link, or go-to-definition.
- The tree shows everything until you narrow it. See [Filters](#filters).
- The file finder opens any file in the snapshot by name. See [Finding things](#finding-things).

### Filters

A *Filter* button at the top of the explorer opens a small panel over the tree. It
shows Include, Exclude, Contains and Lacks. A comparison adds Changed only. Each filter is off until you use it
([D30](decisions.md#d30-file-filters-in-the-explorer)):

```
FILES                      [Filter 5]
Include   [ ^src/                .* ]
Exclude   [ test|\.lock$         .* ]
Contains  [ SessionStore            ]
Lacks     [ deprecated              ]
[x] Changed only               Clear
6 of 214 files
```

| Filter | What you give it | What is left in the tree |
| --- | --- | --- |
| **Include** | A regular expression | Files whose path matches |
| **Exclude** | A regular expression | Files whose path does not match |
| **Contains** | Text | Files with that text inside them |
| **Lacks** | Text | Files that don’t contain that text |
| **Changed only** | A tick | Files that differ in the current comparison |

There is no "all" choice, because all is what you have with no filter on. A field with nothing in
it is off. The button shows how many filters are on, also while the panel is closed, and *Clear*
turns them all off. The tree keeps the directories that lead to a file that is left, opens them,
and says how many files are left.

The details below are proposed:

- The filters that are on apply together: a file is shown when it passes every one of them.
- Include and Exclude match the path from the root of the repository, anywhere in it unless the
  expression is anchored. An expression that does not parse is marked, and that filter stays off.
- Contains and Lacks use one [search](#finding-things) of the *At* snapshot. Both look for
  literal text and ignore case, independently of the search options. The tree fills in as
  files are found. Empty files pass Lacks. Deleted files, binary files and files the reader
  couldn’t search stay out of both results.
- With no comparison, Changed only is hidden and has no effect on the files or the filter count.
  Its previous choice returns with the comparison. The *Clear* button resets all five filters,
  including any hidden choice.
- The filters narrow the explorer only. The reading list and the file finder are not affected.
- The filters stay as they are when you open another file or change either picker.

An agent can set the filters while you are looking, as it can set the two pickers: you ask for
"only the changed files that mention SessionStore", and the panel fills in. This is from the
owner. It goes through `show` ([mcp-api.md](mcp-api.md#show-and-annotate)), and the panel stays
yours to change afterwards.

## Code viewer

When there is a comparison, the default view is the **whole file, with changes inline**: added lines in green, removed
lines in red in the place they were removed from, changed words marked inside changed lines. This is
the unified view of a normal git diff, except that the whole file is there, so you read the change
in its context and can scroll anywhere.

On a pair of changed lines a stronger shade marks the words that differ. The marks stay
on the same words when you switch to split view. A line added or removed on its own,
or too long for the [word comparison](viewer-api.md#file_rows), keeps its line colour.

Toggles, each a named command. Split and changes-only have keys by default. The others are in
the command palette and can be given keys:

| Toggle | Effect |
| --- | --- |
| Changes only | Collapse unchanged regions to a few lines of context |
| Split | Base on the left, head on the right |
| Whitespace | Hide whitespace-only changes |
| Fold unchanged | Fold functions the change did not touch |
| Wrap | Wrap long lines |

The review client opens each review with `viewer.default_layout` from the settings
registry (unified by default). Changes to split and changes-only apply as you move between
files in that review. `y` toggles wrapping and the browser remembers that preference.
If every line fits, switching wrapping on or off keeps the text and line numbers in place,
even when the first visible line is partly scrolled out of view.
Whitespace and folding are future commands.

The source is a virtual list. Focus stays on the list as the active row changes, and rows
announce the side, line number, change and text. Up and Down move one row. Page Up and
Page Down move by a screen, Home and End reach the ends, and Left and Right in split
view choose a side. Hold Shift as you move to select whole lines. Drag for precise
endpoints, double-click a word, or use Ctrl-A (Cmd-A on macOS) to select all on one
side. Ctrl-C or Cmd-C copies that side from the saved source, with the original line
endings, including unmounted rows and context between changes. The operating system
may normalize line endings on the clipboard. Soft wraps and the gutter add no text.

Drag the shaded thumb on the right to scroll. You can also start a drag anywhere on
the strip and keep moving outside it. Dragging across or away from a mark leaves its
discussion closed. You can keep dragging through a live comment update or a resize.
Page Up and Page Down work from the visible page when you have scrolled away
from the active line. Click the strip to jump to a line. The thumb disappears
when the whole file fits.

The green track in the scrollbar marks changes and the amber track marks requested
ranges. Their positions follow display rows across the file, with mark heights limited
to 3–24 pixels for legibility. Clicking an amber mark targets its first row on the
marked side, even on a shared line. Where amber marks overlap, clicking the overlap
leaves the target in place. The green track still jumps to the change.
Both the marks and the next item's first page come from
the [viewer API](viewer-api.md). The explorer loads in pages after the file opens.

In the gutter and margins:

- Line numbers for head, and for base on removed lines.
- A bar beside the ranges the agent pointed at. The note appears in the note bar above the code.
- Markers for threads.
- Markers for annotations: notes an agent left on a range of code. Resting the pointer on one
  shows its first line, and clicking opens it over the code. See
  [assistant.md](assistant.md#annotations).
- A scrollbar overview showing where the changes, the agent's ranges and the threads are in the
  file.

Files that are not part of the change open in the same viewer, at the snapshot you came from (the
head, unless you followed a name from the base side), with a banner saying so. That is where
go-to-definition usually lands.

### Markdown

A Markdown file can be shown two ways, and `m` switches between them:

- **Rendered**, laid out as a document. This is the default when there is no comparison, which is
  the usual case when exploring: a README or a design document opens looking like one. A Markdown
  file that is entirely new in a change opens rendered too, since there is nothing to compare it
  with.
- **Source**, as text with highlighting. This is the default when the file has changes to compare,
  because a diff is about exact lines.

Rendered Markdown draws fenced `mermaid` blocks locally, including flowcharts,
sequences, state diagrams, entity relationships and user journeys. Journey
boxes widen to fit longer task and section names. Open **Diagram source** to
read or copy the text. Wide diagrams use the margins beside the document.
Scroll sideways to read the labels, or choose **Fit width** for an overview and
**Enlarge** to return. The text remains readable while a diagram loads and if
it cannot be drawn. The same rendering works in review summaries, notes and comments.

The rendered view is not a dead end for review. Pointing works there as it does in code: the target
is the block under the pointer, and `c` and `q` act on it. A comment made on a rendered paragraph
is anchored to its lines in the file, so the agent receives it like any other comment. With a
comparison on, blocks that changed carry a bar in the margin. *(Proposed.)*

The viewer uses the defaults above. Rendered shows the head, or the base for a
deleted file. If a document exceeds 1 MiB or another rendering limit, the viewer
shows Source with the reason. Comments on rendered blocks and configurable Markdown
defaults are future work.
Everything agents write to you (summaries, notes, replies, answers) is
rendered the same way. What the renderer supports is in
[code-intelligence.md](code-intelligence.md#markdown).

### Pointing, not a cursor

An editor has a text cursor because text is typed at it. Nothing is typed into the code here, so
there is no cursor to move and no cursor position to keep track of. The mouse pointer does that
job.

**The target** is what a key acts on. It is the code under the pointer: the token, the line it is
on, and the function or type around it. The viewer shows it as you move: the line is lightly
marked, and a name that can be followed is underlined. The viewer
[loads answers with the file](code-intelligence.md#what-is-computed-when).
Pointing at a name can bring a pending refresh forward. Once the answers
are ready, moving between names needs no requests.

The target is the first of these that applies:

1. **An open blurb keeps its own place.** A comment or a question stays on the code it was opened
   on, whatever the pointer does afterwards. This holds for that blurb only. Other keys go on
   following the pointer.
2. **A selection, while the pointer is on it.** With text selected and the pointer on the selection
   or on its lines, the selection is the target. A selection the pointer has left, or one that has
   scrolled out of view, stays selected for copying and stops being the target.
3. **A place a key jumped to**, until the pointer moves. *(Proposed.)* When a key takes you
   somewhere (the next change, a search match, a line number, an entry in the symbols list or the
   location list), that place is marked and is the target. A movement of up to four pixels does not
   count, so a nudged mouse does not lose it.
4. **The code under the pointer.**
5. **The last code target**, when the pointer is somewhere else: on a panel, in the chat, on the
   header. This is what the chat and the voice key mean by the target.

Four more rules cover the cases those leave open:

- **Scrolling changes what is under the pointer**, so the target is recomputed as the code moves
  and not only when the pointer does. A jump is the exception, by rule 3.
- **A jump's place stops being the target** when the pointer moves, when you select text, or when
  you scroll it out of view. After that the target is the code under the pointer again.
  *(Proposed.)*
- **When the pointer leaves the window, or the window loses focus**, the last code target is kept,
  by rule 5, and keys do nothing until the window has focus again. *(Proposed.)*
- **Every target has a side.** In the unified view the pointer targets the base for a removed
  line and the head for every other line. A jump to a checked location targets the side the
  agent quoted, even on a line shared by both sides. In split view the left column is the base
  and the right column the head, for unchanged lines too. A selection that spans
  both is anchored to the side it started on, and the quoted text carries the rest. Following a
  name from a base-side target looks it up in the base snapshot and opens the result there, with a
  banner saying which snapshot it is.
- **`c` can target a selection.** The quoted source can be up to
  [65,536 bytes](mcp-api.md#submit_review). Navigation uses a selection when
  it names a single symbol and otherwise uses the name under the pointer.

- **The code does not move under the pointer.** When something is inserted above what you are
  reading (a reply arriving in a thread, a blurb opening, an answer growing, a setting that changes
  the layout), the row under the pointer stays where it is on screen. Replies that arrive while you
  are reading come in folded to one line. If an answer moves your view away from the blurb it is
  written in, it carries on in the chat panel, and the blurb keeps a link to it. The same holds
  when rows change height after they were measured: the window is resized, the font changes, a
  reply streams in, an image loads. The rows are measured again and the row under the pointer is
  held in place while they are. *(Proposed.)*

These keys act on the target.

| Key | What it does at the target |
| --- | --- |
| `c` | Opens a comment there. See [Commenting](#commenting). |
| `g`, or `Ctrl`-click (`Cmd`-click on macOS) | Goes to the definition |
| `w` | Shows where the name is used |
| `v` | Peeks at the definition without leaving the file |

The proposed keys for [asking in place](#asking-in-place), going to implementations
and folding a block are `q`, `Shift-g` and `f`. These features are planned.

### Navigation

Point at a name, or jump to a line and use the left and right arrows to move among
its names. A single selected name takes precedence while the pointer is on that
line. The same commands work in a review and when exploring a snapshot by itself
or with any comparison.

- **Go to definition** with `g`, `Ctrl`-click or `Cmd`-click on macOS. A plain click
  leaves you in the file.
- **Documentation** appears with the underline when you point at a resolved
  name or move to it with the left or right arrow. The card shows the signature,
  how the viewer found it, the owner when known, the path and line, and any
  attached documentation. Holding a modifier such as Ctrl keeps the card
  open. A selection on the same line takes priority over a different name
  under the pointer, so that name gets neither an underline nor a card.
  Recognizable declaration tokens use the source colors.
  The text keeps its original spelling and spacing. Offline references show
  the bundled version and origin.

  For an uncertain name, **Possible definitions** previews up to five ranked
  choices with signatures and locations. Press `g` to pin that card, then
  click a definition to open it. Scroll for any remaining choices in the
  same order. The preview shows fewer choices when the window is too short
  for five complete rows. A single possible match still needs a choice.
  While the index is warming up, pointing at a name advances the lookup.
  A resolving card or provisional choices update under the stationary
  pointer. Choices you pin are usable while the lookup finishes. If you
  choose one, a late answer leaves your choice in place.
  If the file's links fail to load after retries, the card says
  **Unavailable** and the name loses its underline. A known name
  without a target shows **Unresolved** without an underline. Plain text,
  whitespace and comments do not get a speculative destination.

  The excerpt separates paragraphs, headings, lists and fenced examples. It
  shows inline code and emphasis, and gives parameters, returns and exceptions
  their own lines. Code can contain punctuation such as `*.rs` inside
  emphasis. File patterns such as `**/*.txt` and `"*.py"` keep their wildcards.
  Names such as `__init__`, HTML, links and images stay as text.
  Fenced examples can include options such as `rust,no_run`. An unfinished
  example runs to the end of the excerpt. The reader understands common
  JSDoc and Javadoc tags, including optional parameters with array defaults.
  PHPDoc and unrecognized tags stay literal.

  Beside the source, the card expands to fit the declaration and full location
  when there is room. A short declaration and location keep a compact card
  even with a long comment. Longer signatures wrap at the edge of the pane.
  In a short window the card keeps the location in
  view and brings the recognized function name into the visible part of
  the declaration. Longer comments show their first few lines. Follow the
  name to read the full comment in the source.

  The card sits 16 pixels to the right of the visible source in that pane,
  aligned with the line. In a wide pane, a long line well away from the card
  can extend farther right. If the card cannot fit, a shorter card floats above
  the code. At the top of a small window it can go below the name to keep it
  visible. Until pinned, the card ignores clicks
  and leaves wrapping and selection alone. Selecting the name, moving it
  by scrolling, leaving the viewer or losing focus hides the card. Pointing
  at a name in a visible window shows its card even while another window
  has keyboard focus. Pointing at a name as
  scrolling finishes shows its card at the new position. The card stays visible
  when another split line scrolls sideways or when loading wrapped lines above
  the name keeps it under the pointer. As nearby lines load and wrap, the
  card moves to fit the available space without waiting again.
  When the pointer sets the target,
  a horizontal scroll makes peek follow the name now under the pointer.
  The global setting `viewer.signature_delay_ms` defaults to zero.
  An explicit delay of up to 10,000 milliseconds counts from pointing at
  the name. When indexing returns the same definition and documentation
  for the same occurrence, the delay keeps running and a visible card stays
  in place. While the setting loads, only the card waits. If the read fails,
  the viewer uses the last known delay or the default on startup.
  See [D35](decisions.md#d35-documentation-beside-the-code).
- **SCIP** in the status line indicates [attached navigation](code-intelligence.md#tier-1-a-precise-index)
  on this side of the file. Hover shows any supplied signature and documentation.
  **External** identifies a library symbol even when its source is absent.
  If the export names a symbol but omits its definition, **Checking…** means
  the reader is still looking in the snapshot. Press `g` once to follow the
  definition as soon as the reader finds it.
  The status line names the index. Cards, destinations and lists describe
  the answer, such as **Definition** or **Multiple definitions**.
  Attaching or removing an index refreshes answers in place.
- **Scoped** and **Resolved** identify answers found through local scope and
  cross-file resolution. A single such definition opens directly. Several answers
  appear with signatures and paths, in the order returned by
  the [index](code-intelligence.md#go-to-definition-in-tiers). **Possible definitions**
  always lets you choose, even for one result. A name defined outside the
  repository shows the import or a description of the built-in.
- **[Offline reference](offline-reference.md)** cards identify the bundled
  version. For Python’s `sum`, `len`, `statistics.mean` and `statistics.median`,
  `v` and `g` open a read-only excerpt or file over the viewer. Press Escape,
  Alt+Left or **Back** to return. The source stays separate from the snapshot.
- **Peek** with `v` opens an excerpt on the same side below the code. Open the
  definition from there or press `Escape` to close it. An ambiguous name offers
  the same list as `g`.
- **Where used** with `w` pins the same card beside the name and shows uses
  there. The arrow points back to the code. Files have their own headings,
  with line numbers and previews below.
  For a symbol covered by an attached index, definitions come first, followed
  by uses of that symbol. Otherwise it shows **Possible uses**. Changed
  files come first. Possible uses can include other symbols with the same
  name. They show a line preview when the reader already has the text, or
  the name and column otherwise. *More uses* fetches the next page. If
  the attached index changes, you can still reopen the original results
  from **Earlier lists**. Press `w` on the name again to get a fresh list.
  Use `F8` and `Shift-F8` to step through results. The panel stays in place as
  the reader brings each occurrence into view. In a narrow window, it opens
  above or below the name and keeps that position as you move through the list.
- A name on the base side stays in that snapshot, even on an unchanged line in
  split view. A jump outside the loaded rows opens the whole file so that a
  definition hidden by *Changes only* is visible. The browser's Back and Forward
  buttons and `Alt-Left` and `Alt-Right` restore the comparison, layout, scroll
  position and targeted name. Back returns to the name you followed, including
  a selected name or the name that opened a peek or list. As you step through
  a list, Back returns to the previous location. The banner identifies the
  destination of each jump, even within a file. The reading list keeps its
  selection. Press `b` to return to the item.
- You can read while indexing runs. A request that needs the index waits for it
  and shows progress. Moving to a different target cancels that request. An
  incomplete index is marked on the list.

**Go to implementation** on an interface, a trait or one of its methods is planned.

### Finding things

With no cursor to move, getting around is pointing, following names, and searching. These are the
only tools for it, and each opens with one key.

| Tool | Key | What it does |
| --- | --- | --- |
| **Search in the file** | `Ctrl-f` | Finds text in the open file. Matches are marked in the code and in the scrollbar. `Enter` and `Shift-Enter` step through them. Options for case, whole word and regular expression. |
| **Search in all files** | `Ctrl-Shift-f` | Finds text in every file of the snapshot. The results open in the location list, grouped by file, and fill in as they are found. The same options, plus limiting the search to changed files or to a directory. |
| **Find a file** | `Ctrl-p` | Opens a file by typing part of its name or path. Matching is fuzzy and changed files rank first. |
| **Symbols in the file** | `o` | Shows the symbols list. |
| **Go to a line** | `Ctrl-g` | Scrolls to a line number. |

Search in the file is the viewer's own and not the browser's, because the viewer draws only the
rows on screen and the browser's search would miss the rest. Search in all files runs in the daemon
over the snapshot, so it finds what is in the commit you are looking at, whether or not that commit
is checked out. By default both searches ignore case. Regular expressions match within
a line. In the open file, each occurrence counts, including those on removed lines.
Across files, each matching line in the selected snapshot appears once. Editing the query
replaces the results immediately. Pressing `Enter` or `F8` before the first matches arrive
steps into the new results when they appear. Changing or closing the query cancels that
pending jump. A newer jump, including keyboard movement or extending a selection,
takes priority over a match still loading in the open file. The list moves clear
of the destination once its row is drawn. Scrolling alone leaves the list in place.
A directory limits results to the subtree at that relative path. The status shows skipped files and result limits. The file finder looks through
the whole selected snapshot.

**The symbols list** is every function, type and method in the open file, in file order and nested
as the code is. It is hidden until you ask for it, and then it stays open in the right panel as
you move between files.

- Selecting a symbol scrolls to it. Stepping through the list with the arrow keys moves the code
  with you.
- Typing narrows the list.
- The symbol the target is inside is marked, so the list also tells you where you are in a long
  file.
- When there is a comparison, symbols the change touched are marked, and one toggle shows only
  those.

Finding a symbol in any file by name is the same lookup go-to-definition uses, and is a small
addition to the file finder. *(Proposed.)*

### Location list

Any set of places in the code is shown the same way: a titled list of locations, optionally grouped,
each with its file, its lines, a preview of the line and, when there is one, a reason. Selecting an
entry opens it in the viewer with the range highlighted. Two keys step to the next and previous
entry from anywhere (`F8` and `Shift-F8`), so you can walk a list while your attention stays on the
code.

**Definitions** and **Where used** share the card beside the name. Once
pinned, it stays open as you move across other names to click a row.
Until you choose a result, pressing `g` or `w` with the pointer on the card
still acts on the name that opened it. The card keeps its place as you
step through results, including across files.
If you press `g` while a name is still resolving and there are choices,
the card grows to show them. If it won't fit beside the source, it opens
above or below the name. In a short window it can extend over the toolbar
to keep the name, the controls and a complete result visible. The reader
scrolls a covered destination into the free space. In **Where used**, each
file's heading stays in view when there is room for both a heading and a result.

Other lists open over the code, towards the bottom right when you're reading near the top and
towards the top right when you're near the bottom. On a narrow screen it can span most of
the width. The list takes clicks and scrolls independently, even where it covers
a comment or annotation marker. Opening it, loading more results or closing it leaves
the code at the same size and position, with the same selection. Use the close button or
press `Escape` to dismiss definition or use results. When you follow a result, step through
matches or use Go to Line, search and agent lists move above or below the destination. On a wrapped
line it leaves the matched text visible. Go to Line keeps the text on the chosen side
clear of the list, including deleted lines on the base side. If the line, name or
match takes more than half the view, it keeps the start of the text visible so
there is still room for results.

Definitions, Where used, search in all files and agent lists share this panel. A list stays
until it is replaced or closed. *Earlier lists* recalls up to eight previous lists in this window. The command
palette can also reopen the last one. Each entry opens the snapshot it came from.
If another list replaced the results of a repository search, returning to the search
field runs the same query again.

### Why a custom viewer

An editor component would bring editing, a text cursor, input methods and incremental parsing, none
of which is needed here. What is needed (tokens computed elsewhere, removed lines that are real
navigable text, floating comment and question boxes, switching between unified and split
without re-layout) cuts against how an editor models a document. The proposal is a small
virtualized renderer over the daemon's rows. The risks are the things an editor core gives for
free: text selection and copy across rows that are not in the DOM, find-in-file, wrapped lines, and
accessibility. And either choice has to map the pointer to a token and a line on every kind of row.
The owner chose the custom renderer on 2026-12-12, so those are things it has to build, and they
are checked when the web client is accepted. [decisions.md](decisions.md#d2-code-viewer) compares the options.

## Commenting

Commenting has to be as cheap as thinking the thought.

- Point at a line and press `c`. A comment blurb opens over the code beside the line, ready to
  type or dictate into. With text selected, the selection is the anchor. Otherwise the line is.
- Write the comment in your own words. The model interprets it. There is no intent picker,
  classification prompt or required category. `c` is a comment for the agent and `q` is a
  question for the assistant
  ([D25](decisions.md#d25-one-list-of-everything-and-plain-comment-and-question-boxes)).
- `Enter` starts a new line and `Ctrl-Enter` posts. `Escape` closes the blurb and keeps the
  draft.
- A thread shows as a marker beside its lines. Replies from the agent appear live, and the marker
  shows that there is something new.
- Comments can also be left on a whole file or on the review.

A comment is for the agent that submitted the review. It reaches that agent with the rest of your
feedback, as you go or held until you respond, as
[review-model.md](review-model.md#feedback-as-you-go) describes. It is not answered on the spot.
For an answer now, ask the assistant with `q`.

You can also select text and ask a coding agent to send the author a question.
The [published discussion](mcp-api.md#start_thread) appears beside the selected
code under that agent's session name. **Hold until I publish** still applies to
your own comments. An annotation leaves a note for you without sending feedback.

In the review client, **Feedback** in the footer holds the file and review commands,
the switch **Hold until I publish**, the count of held messages and **Publish**.
You can open Feedback while the file loads. The menu stays open when the code appears.
Changing files or reviews closes it and keeps any unfinished draft.
Use **Read threads** and **Next thread** to go through conversations one at a time,
including whole-file, review and outdated threads. An outdated thread shows the
original quote. The reading list counts open published threads on its ranges.

On a published discussion, **Resolve** marks it settled and **Reopen** returns it
to open work. You can also ask an agent to do either, including the agent that made
the fix. When an agent changes the state, its session appears beside the state.
The last reply and the claim each show their own author. An agent can give up
its claim while leaving the thread open. These changes appear as you read, both in
a review and while exploring. On an answered review, a new discussion, reply or change of state
marks the history entry until you open it again.

Escape keeps unfinished text in this tab through a reload. Return to its marker or
repeat the file or review command to continue. Emptying the box clears that draft.
Only posting sends text to the daemon. A posted message marked *Held* is private
until publication or delivery of a response. A dashed marker indicates a draft,
a blue edge indicates a new reply and a grey marker indicates resolution.
Click a shared marker repeatedly to cycle through the places it covers.
Go to line offers both sides in a comparison. While a jump loads, the previous
line is no longer a comment target. Wait for the destination to light up.

Dragging or extending a selection with Shift keeps the side where the selection
started. Copy and comment use the first and last selected lines on that side,
skipping gaps at either end and including any context hidden between them by
Changes only. Select all stops at the outermost lines shown on that side.
Escape clears the selection and returns the target to the active row.
Jumping to a deletion targets the removed line even in split view.

In a comparison with a previous revision the left side is that revision's head. A comment there
belongs to that earlier revision. Rendered Markdown block targeting is still
proposed. Switch to Source to comment on lines.

### Over the code, never between the lines

The code stays solid. A thread, a draft, a question to the assistant and an annotation are each a
small marker in the gutter beside the line they belong to. Pointing at a marker previews what it
holds. Clicking it opens it in a box that floats over the code, and `Escape` closes the box. The
lines of code never move apart to make room.

The marks strip at the right edge shows the same markers for the whole file, zoomed out, so you
can see that a file has annotations or comments without scrolling through it. Each kind has its
own colour: annotations purple, comments yellow, questions another colour. Clicking a mark in the
strip targets its line on the marked side, even when both sides share a row in unified view.
Closing the box leaves that target in place. There is no separate list of the threads or
annotations in a file.

An agent's location list opens over the code without moving the reader. `F8` and `Shift-F8`
step through verified places. A tour adds the current stop's narration above the results.
A single untitled place opens directly and goes into jump history. `Alt-Left` returns to
the earlier position. While the tour is open, Back and Forward restore the stop and its
narration. Changing either comparison picker, including hiding the comparison with `d`,
keeps your place and clears the checked highlight and narration. Selecting a stop again
opens the snapshot and comparison where it was checked. `F8` continues from the last
stop you visited.

Use `n` to toggle annotations, or search for a set by name in the
command palette to hide it or step through it. The marker previews the note and opens it
over the code. A click in the marks strip opens the notes on that row even while the
code is loading. Closing them keeps them closed when the lines arrive.
The footer gives access to unverified notes without pointing to a guessed
location. Each list, tour and note identifies its agent and caller session.

With no review open, `c` works the same way. The comment belongs to the repository, it goes out
at once, and the next agent that works there picks it up
([review-model.md](review-model.md#comments-with-no-review), proposed).

## Assistant

Agents answer questions about the code and take you to it. Any agent can: one you are talking to
in another window can open files, lists and annotations in this one
([assistant.md](assistant.md#any-agent-can-drive-the-viewer)). The built-in assistant is the one
you reach from inside the viewer. There are two ways in, and they are one conversation.

### Asking in place

Point at code and press `q`. A question blurb opens over the code beside the line. Type or dictate the question
and press `Enter` (`Shift-Enter` starts a new line). It goes to the assistant at once, with the target attached: the token, the line,
the function around it, and the selection if there is one. The answer appears in the blurb as it
is written.

- **It can act on your view.** The assistant has its full set of read and viewer tools, so an answer
  can scroll to a place, highlight a range, open a location list or start a tour, as well as
  explain in words. A question is a request, so it may move your view. Every move goes into the
  jump history, and one key takes you back.
- **An empty question means "explain this".** Pressing `Enter` straight away asks for an
  explanation of the target.
- **It is private to you.** A question and its answer are not a comment. They are not part of the
  review and are not sent to the submitting agent. One action turns an exchange into a comment
  draft when you do want the agent to act on it.
- **It is answered where you asked.** Each question has its own box and its own answer, so
  several can be open at once without running together. A closed blurb leaves a marker beside the
  line and a mark in the strip at the right edge, and the exchange is in the chat's history.
- **If you have moved on when the answer arrives**, a notice says so and takes you back to it. It
  does not move your view by itself.
- **One action continues it in the chat**, with the place attached, when the exchange outgrows
  the box.
- **With no assistant connected**, the blurb shows the list of ways to connect one, and nothing is
  used until you pick. See [zero-setup.md](zero-setup.md#connecting-the-assistant).

A question box only ever asks the assistant
([D25](decisions.md#d25-one-list-of-everything-and-plain-comment-and-question-boxes)). To ask the
agent that submitted the change why something was done the way it was, write a comment with `c`.
It is answered when that agent next reads its feedback.

Questions about code stay in their conversation. Asking one leaves the review queue unchanged.

### The chat panel

`a` opens the chat in the right panel, for a longer conversation or one that is not about a
particular place. `Shift-q` opens it with the target attached, for asking about a place in the
chat instead of in a box
([D27](decisions.md#d27-questions-are-answered-where-they-are-asked)). What matters for the UI:

- It opens with your current context attached: the file, the visible lines, the selection, the
  target.
- Questions asked in place appear in it too, each with a link back to where it was asked.
- The model and the effort are chosen by the message box. So are any
  [selectors](assistant.md#selectors-your-own-switches-for-how-it-answers) you have added: each
  is a drop-down list of options of your own making, such as *Simple* and *Detailed*, and the
  chosen option adds its text to what the assistant is asked. There are none until you add one.
- A question box has none of these controls. It uses what the panel is set to, or defaults of its
  own if you have chosen that
  ([D28](decisions.md#d28-model-effort-and-selectors-are-set-in-the-assistant-panel)).
- Its answers do things in the viewer. A list of related files arrives as a location list. "Take me
  to" opens the place and highlights it. A walkthrough arrives as a tour, with the narration for each
  stop shown beside the code.
- Every reference to code in an answer is a link to a location that has been checked against the
  snapshot.
- It never checks items off, resolves threads or responds for you. It can draft a comment for you to post.

## Voice

Every text field accepts dictation: the comment blurb, the question blurb, the assistant chat,
and response notes. Hold the voice key and speak, and the text appears as you talk. In the chat and in a
question blurb, releasing the key sends the message. With the pointer on code and no field open,
holding the voice key asks about the target, so "show me where this is used" needs no typing and
no other key. A speech provider is chosen automatically for the platform. See
[voice.md](voice.md).

## Settings

Click the gear in a review, a repository or the launcher, or press `Ctrl-,`
(`Cmd-,` on macOS). Press `Esc` to close Settings.

### Appearance

The reader starts with **Commit Mono** and **One Dark**. The sample shows how
code looks as you change the font and colors. Changes apply to open readers and
are saved for the next time you open Review Master.

- **Code font** offers Commit Mono, JetBrains Mono, Fira Code, Source Code Pro,
  IBM Plex Mono and your system monospace font. The five named fonts come with
  the app and work offline.
- **Ligatures and arrows** is on by default. Commit Mono joins operators such
  as `===` and `=>` where they appear in code. Other fonts use the features they
  provide. You can still select and copy each character separately.
- **Color scheme** offers One Dark, GitHub Dark, Dracula, Nord, GitHub Light
  and Solarized Light. The palette covers code, panels and dialogs.

Choose **Reset appearance** to restore all three defaults. The change notice
offers **Undo**, including after a reset.

### Review policy

In a review, the command palette offers both *Settings* and a shortcut directly
to *Rubric and policy*.

*Rubric and policy* shows the read-only record for the selected revision. Choose an
earlier revision to see the rubric and rules saved with it. Repository advice is
labelled separately when a local override supplied different advice. If an older
revision has no saved rules, Settings says so. Its response options still work.

The gear turns amber for a change to repository policy files or a review warning.
The notice below the reading list opens the same record, including affected paths
and warning details. The gear stays available when the left panel is hidden.

To change review defaults, ask a coding agent or use `rvw config`. Use
`rvw config log` to see the history.
A searchable settings page and the built-in assistant are planned. See
[configuration.md](configuration.md).

## Keyboard

One hand is on the mouse and the other on the keyboard. The actions used most are single letters,
most of them under the left hand. There is nothing to learn before the first review: pointing and
scrolling work as they do on a web page, and `?` shows the keys. The command palette
lists the actions available in the current view. Custom bindings are planned.
The table also marks proposed shortcuts for future features.

| Action | Key |
| --- | --- |
| Comment on the target | `c` |
| Ask the assistant about the target, answered in place | `q` (planned) |
| Ask about the target in the chat | `Shift-q` (planned) |
| Go to definition | `g`, or `Ctrl`-click (`Cmd`-click on macOS) |
| Go to implementation | `Shift-g` (planned) |
| Where used | `w` |
| Peek the definition | `v` |
| Fold or unfold at the target | `f` (planned) |
| Back / forward in jump history | `Alt-Left` / `Alt-Right`, or the mouse's back and forward buttons |
| Next / previous change in the file | `Alt-Down` / `Alt-Up` |
| Next / previous entry in the location list | `F8` / `Shift-F8` |
| Next / previous item in the reading list | `j` / `k` |
| Return to the current item | `b` |
| Check the item off and move to the next | `x` |
| Respond to the review | `r`, then the option's number |
| Open the assistant chat | `a` (planned) |
| Zoom in, out or reset the desktop reader | `Ctrl-+`, `Ctrl--`, `Ctrl-0` |
| Search in the file | `Ctrl-f`, then `Enter` / `Shift-Enter` |
| Search in all files | `Ctrl-Shift-f` |
| Find a file | `Ctrl-p` |
| Show or hide the symbols list | `o` (planned) |
| Go to a line | `Ctrl-g` |
| Toggle split view | `s` |
| Turn the comparison off / on | `d` |
| Choose what to compare with | `Shift-d` |
| Changes only / whole file | `z` |
| Markdown: rendered / source | `m` |
| Show the explorer and reveal the current file | `e` |
| Show or hide the summary of the review | `i` (proposed) |
| Filter the files in the explorer | `Shift-e` (proposed) |
| Show or hide annotations | `n` |
| Scroll | The wheel, `PageUp` `PageDown`, `Home` `End`, and the arrow keys (which move the target instead once a jump has set one) |
| Select text | Drag, or double-click a word |
| Copy the selection | `Ctrl-c` |
| Command palette | `p`, or `Ctrl-Shift-p`, or the button in the footer |
| Dictate (hold or tap) | `Ctrl-Space` (planned) |
| Settings | `Ctrl-,` (`Cmd-,` on macOS) |
| Show all keys | `?` |

Jump history is tied to the browser's history, so the browser's own back and forward buttons and
keys do the same thing. In the desktop app, Back stops at the first screen you opened,
whether you started in the launcher or followed a link straight to a review.

Some of these keys (`Ctrl-p`, `Ctrl-Shift-p`, `Ctrl-Shift-f`) belong to the browser when the UI
runs in an ordinary tab, and not every browser lets a page take them. The defaults are therefore
settled by testing in each browser, and every action is reachable from the command palette whatever
happens to its key. The [Electron shell](decisions.md#d1-application-shell) frees
those keys. The browser and the app both run on the machine hosting the daemon.
In a browser tab `F12` opens the developer tools, so the defaults avoid it.

The footer button, `?`, `p` and `Ctrl-Shift-p` open the same searchable list of
commands and keys. Use `Ctrl-Shift-p` while typing a comment for thread commands.
`y` toggles wrapping, `[` toggles the left panel and `l` opens the launcher.
The palette also has commands to target either side in split view.

Platforms differ too. On macOS `Cmd` takes the place of `Ctrl` in this table, as it does in
browsers, and `Ctrl`-click is left alone because it opens the context menu there. `Ctrl-Space`
switches input sources or input methods on some systems. The proposed dictation
shortcut may need a different default on those systems.

Single letters can be actions because nothing can be typed into the code. Inside a text field (a
comment or question blurb, the chat, an answer box) keys type text as usual, and `Escape` returns
to the code. While an input method is composing text, `Enter` belongs to it. Nothing takes focus
away from a field you are typing in: a reply arriving or a notice appearing never moves focus,
so text meant for a field cannot land on the code as commands.

### Without a pointer

A keyboard jump sets the target. Try the next change, a search match, a line number, an
entry in the location list or the next reading-list item. Press `c` to comment there or `g`
to follow a name. The command palette lists the available actions.

Use `Up` and `Down` to move by line and `Left` and `Right` to move through names on the line.
Hold `Shift` with `Up` or `Down` to select whole lines. Moving the mouse hands the target
back to the pointer.

The code is a focusable list. A highlight and a short gutter stroke mark the active
line. The viewport has no focus frame. The active row names the side, line number and source text.
The viewer mounts rows near the viewport and updates the active row as you move, including
after a page loads. In Chrome on Linux, Orca announced lines while moving by arrow key,
page, `Home` and `End` in a 20,000-line file. Press `Escape` to focus the code and
wait for Orca to announce the line and focus mode before using single-letter commands.
If automatic reading moves focus away during startup, press `Escape` again.
Other readers, including VoiceOver on macOS, still need checking. A separate
plain-text reading mode remains an idea. See [D15](decisions.md#d15-pointing-not-a-cursor).

### Considered and dropped: a Vim mode

An optional mode for moving a cursor with Vim's motions was raised and then dropped by the owner.
With no cursor there is nothing for the motions to move. Search in the file, the symbols list and
jump history cover what the motions were wanted for.

## How it stays fast

- The daemon sends rows and tokens. The client does no diffing and no parsing.
- The viewer draws only the rows on screen. Code rows share one height, so positions are computed,
  not measured. The exceptions (wrapped lines and peek panels)
  are measured, kept in an index of offsets, and measured again when the width, the font or their
  content changes.
- While scrolling, the viewer looks up to 384 display rows beyond the mounted window in
  the direction of travel. After more than two screens in the same direction it
  looks 768 rows ahead. Reversing direction, pausing for over 100 ms between row
  movements or jumping more than a screen resets that distance. Opening a file
  and large jumps use a shorter 192-row forward lookahead.
  Each movement reads ahead by at most one page at the nearest gap. This adds no
  rows to the DOM, but the cache can retain unused pages at both ends of a trip.
  At 180 pixels per frame and 60 Hz, 768 unwrapped rows give about 1.4 seconds
  of lead. A jump outside the cache, faster scrolling, longer or repeated stalls
  or pages shortened by the [byte limit](viewer-api.md#file_rows) can still leave
  a gap until the rows arrive.
- The target is found from the pointer by arithmetic on those offsets and on the row's tokens. It
  is not looked up in the DOM and it needs no request. Rows with tabs, wide characters or
  combining marks are measured, since arithmetic on a fixed width is wrong for them.
- Opening a link from cold has its own budget, because a click in a chat window opens a new tab
  each time.
- A rendered Markdown document is drawn block by block through the same list, so a long document
  costs what is on screen.
- The next item in the reading list is fetched before you ask for it.
- Recently viewed files stay in memory, so back and forward are instant.
- Payloads are compact and compressed. Live updates come over one event stream.


## Measuring the review client

Run `RVW_MEASURE_CLIENT=1 make desktop-test` in the isolated test environment described
in [AGENTS.md](../AGENTS.md). The optional benchmark uses the installed binary, a paired
headless Chromium tab and a 50,000-path snapshot. It tags the first visible source text
with Element Timing and reports paint and presentation from navigation start or an item
click. It waits for the prefetched reply and checks the cold file was never requested.

On a 20,000-line file it scrolls 180 pixels per frame for 240 frames. The trace reports
the union of main-thread event dispatch, style, layout, pre-paint and paint spans between
scrolls. It records blank samples and animation frame intervals separately. A 60 Hz
display has nominal 16.67 ms intervals even with little processing. The trace excludes GPU
work. Timing is diagnostic and depends on the machine. CI runs the behavioural tests
without a wall-clock threshold. The browser test holds a page for 30 scroll movements
of 180 pixels, then tests a 72-movement hold after sustained scrolling. It waits for
the intervening pages to render before starting the second run. A test clock advances
by one 60 Hz interval per movement (500 and 1,200 ms for the two holds). The test checks
the text of every visible row and the mounted row count on each step. It also jumps
into the file and holds a preceding page while scrolling back through uncached rows.
