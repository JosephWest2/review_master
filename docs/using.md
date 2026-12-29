# Using Review Master

Press `?` or `Ctrl-Shift-P` to list every command and its key. Type part of a name or a related word,
choose with `↑` and `↓`, and run it with `Enter`. The ones named here get you started, and you can
[change any of them](#shortcuts). Work that is decided but not built is in [planned.md](planned.md).

## Getting started

- Install with `make desktop-install` into a prefix and put its `bin` on PATH
  (steps: [Install from source](../README.md#install-from-source)). The window pairs itself and can open a repository
  or a review before any agent client is registered.
- `rvw install` registers the MCP server in the clients it finds (Claude Code, Codex, Antigravity
  CLI, Gemini CLI) and pairs a browser. `--dry-run` shows the plan; `rvw uninstall` removes it.
- `rvw .`, `rvw <path>[:line]` or `rvw <path> --at <rev> --compare <rev>` opens a repository like
  an editor would, on the README of its root or else the first file there; a plain directory opens
  without comparisons, and a subdirectory opens its repository with the explorer there. Linked worktrees and submodules are separate scopes. A
  `.git` directory with neither `HEAD` nor `objects` counts as none, and a damaged one is refused.
  Where Git refuses a repository, the message says why and what to do.
- `viewer.explore_compare` names what a repository that you open is compared with, such as `HEAD` or
  `main`, for all or with `--repo` for one. It does not apply with `--at` or `--compare`, or when an
  agent shows you code. If the name is missing, the repository opens without a comparison and says so.
- `rvw open [review]` opens the queue or a review in the running window, otherwise in a paired
  browser (`--browser` always uses the browser). A review link in a paired browser opens in the
  window. A tab that you reload or go back to stays a tab. Closing the window leaves the daemon running. It opens again where it was, with the
  same size, at the file and lines you were reading, and moves into view if it was over the edge of
  the screen. If the file is gone, it opens the repository and says so. While
  you type in the window, what a command opens waits in a notice with **Open**, also if you begin
  as the page is on its way. The command says so.
  An update that replaces the daemon keeps the window open, with what you are writing in it. A
  notice says so: open the window again to use the new version. A browser tab needs only a reload.
  If the new version does not start, the window says so and goes on once the daemon runs again.
- If the browser does not open, open the printed pairing file by hand; a Snap or Flatpak browser
  may not be able to read it. Pair again after revoking a session or after a long idle spell.
  `rvw sessions` lists and revokes sessions.
- `rvw stop` stops the daemon. Your data is in a private `review-master` directory under the XDG
  data home (Linux) or Application Support (macOS). To back it up or move it, stop the daemon and
  copy the directory, keeping any `reviews.sqlite-wal` and `-shm` files beside the database.
- The default port is fixed so that links and browser pairing survive a restart. If it is taken,
  `rvw config set server.port=0` moves to a free one, chosen anew at each start, after which
  old links and browser pairings stop working.

## The launcher, queue and history

- A review appears when a coding agent submits one; ask the agent for a review of its work.
- **rvw** counts new reviews since you last viewed the launcher in this window. Open the
  launcher to clear the count. One that arrives there counts until it was on the screen. New
  revisions of existing reviews don’t add to it.
  The count starts at zero the first time this window reads the launcher list from a store.
- Type the path of a folder in the launcher to open it, `~` included, or click *Open a folder…* in
  the desktop window.
- `Shift+l` opens the launcher: reviews from every repository, and agents beside repositories. The
  repository you opened last is the first, and one whose folder is gone is at the end. Sort,
  search or filter by mode (*Blocking* or *Non-blocking*). Each entry shows who asked and from
  which session.
- Click a repository to explore it. The filter button beside it shows only its reviews. `Enter` in
  the search opens the marked row: the first match, a review before a repository, until `↑` or `↓`
  chooses another. With nothing typed, that is a review.
- Pending reviews are the queue; answered, closed and withdrawn ones fold under **Resolved**.
  Expand *Message* to read the note sent with an answer without reopening the review.
  You can also reopen a review or close one yourself.
- Select *Flag this review* when answering to mark it for later. The flag appears on delivery
  and stays through new revisions. Choose *Flagged* in the launcher to see only marked reviews.
  In the launcher, click the flag beside any open or resolved review to mark or unmark it
  immediately. You can also clear a flag when recording a response. Agents cannot see your flags.
- Answering takes a review out of the queue at once, with undo. A new revision brings it back;
  later agent replies only mark its history entry.
- A new blocking review or revision shows a notice with **Open**, and a desktop notification if the
  browser already has permission. The desktop window has none. The notice shows the title, mode and
  revision the review has now, and goes once you open it in any window or it is answered or
  withdrawn. The launcher lists the reviews itself, so no notice shows there. A review that was on
  the screen in its list for a moment has none later. For the others it comes when you leave, and
  *N new not shown* above the list shows those that a filter hides.
  `notify.blocking`, `notify.non_blocking` and `notify.desktop_alerts` choose what you hear about,
  also per repository.

## Reviewing

- The header shows a *Blocking* mark on blocking reviews only, *Summary* and the
  review's answers. *Summary* shows why the change is needed, the agent's summary and, on the latest pending revision,
  *Make non-blocking* or *Make blocking* unless policy requires blocking;
  agents can change the mode too. For a later revision it starts with your last answer and what
  the agent has said of each revision since.
- The review name and commit pickers sit to the left of the file path or above it. The reading list keeps
  the author's sections and order, with each file's ranges, check and open threads.
  The header counts what you have read. An entry shows its folder only where two files have the
  same name, unless `viewer.list_paths` is `folder` or `path`.
  Reopen a review or a repository from the launcher to go to the first unchecked item, at its
  first unticked range if you have read part of it. If every item is checked, or nothing is
  ticked yet, you start at the top. A link to a specific item still takes you there. An item
  without line ranges opens at the first change of its file. A review
  without a reading list opens at the first change of the first changed file.
- A file that you open from *Find a file* or the explorer is its first entry that is not checked off, or
  the first if all are. The file that is open stays at its entry. A jump through the code or from a
  search leaves your place in the list.
- The current item's note opens at the top right, below the controls in a narrow window, and takes
  up to 40% of the window's height (`viewer.note_height`), less in a low window
  with the second pane at the bottom. Its place stays free for an item without a note, so the
  controls do not move. A note with a diagram takes all of
  that from the start, except for a flowchart from left to right, which can move the code when it
  is drawn. *Show all* (`Shift-n`) opens a longer one whole over the code, until you
  close it or go to another item. You can also scroll inside it, or use *Collapse* to give the code
  more room. While the focus is in the note, `↑`, `↓`, the page keys, `Home` and
  `End` scroll it.
- `j` and `k` move between items. At the end they say how many are not read. `x` there goes on
  to the first of those, and says so. A held `x` checks off one item. Within a multi-range item, `Shift-j` and `Shift-k` move
  forward and back by starting line, head ranges first, then base ranges. They stop at either
  end. A jump opens the whole source, even from changes only, marks the range in blue and
  shows its number above the code. `Alt-Down` and `Alt-Up` still move between changes.
  Without a reading list, and in a comparison while you explore, `j` and `k` go through the changed
  files in the order of the explorer, and `Alt-Down` and `Alt-Up` go on into the next one.
  `viewer.after_last_change` can make them go round in the file, stop there, or go on with a list too.
  The list then stays at the entry it was at.
  A changed symbolic link is a stop too, which only says what it is.
  The line above the code also says when the layout hides the range you are at, and how many
  ranges a shortened file no longer has. A reload keeps the range, the layout and the scroll
  position.
- In any comparison `x` marks an open changed file that is not on the reading list as read, and takes
  the mark back. Checking off an entry of the list does not mark its file. The explorer shows the
  marks, says `120/665 read` and ticks a folder whose changed files are all marked. Its eye hides them,
  and `j` and `k` then pass over them (`explorer.hide_read` starts with that). A mark goes when the file
  has another change, before or after, and comes back with the same one. It lasts a year. Agents do not
  see it, and an answer does not need it.
- An item with several ranges lists them below its name once you open it; `1/3` folds and unfolds
  them and marks the one you are at. Tick each range as you read it: `Shift-x` ticks the marked
  one, and a box ticks or clears its own. The last one checks the item off, and the item's own box ticks or clears them
  all. Going to a range does not tick it.
- `x` checks the item off and moves to the next (`review.after_check` can make the boxes do so
  too, or stay), and the eye hides checked items. A check means
  "read", not a verdict. Agents see counts, and which ranges of an item
  you have ticked. They cannot change them.
- The list is curated: a changed file nobody listed is not in it, and the explorer marks it. The
  plus button adds a path with optional ranges, section and note; your additions survive an
  agent's replacement list.
- Respond with a header button or `r` and a number, with an optional note, which is kept until you
  record it, like a comment draft. `r` opens on the first answer, or on the one that
  *Undo* put back. `Ctrl-Enter` records it. One *Respond* button takes the place of
  the answers where they do not all fit. *Undo* puts the note, the chosen answer and a flag set with
  it back into the dialog. If required reading is on, every item needs a check first. You can always
  close without answering, or ask a coding agent to answer for you; the summary shows which session
  did.
- *Record response* holds the answer for an undo window (`review.undo_ms`, 15 s); then the answer,
  its note and any held comments reach agents together. When your answer completes the review,
  the launcher opens in the window where you answered, even if you reload or move around
  the review during the undo window. `review.after_answer` can open the next review instead, or stay. *Undo answer* is also a
  command. If you undo, switch reviews or answer an older revision,
  you stay in the reader.
- *Revision* appears once the agent has sent a second version and chooses which one to read.
  A newer one arrives as a notice, and you can still answer an older one. *Previous revision*,
  or an earlier revision in *Compare with*, goes to the first change between the submissions, in the
  open file if it changed, and the reading list marks the entries it touches; *Submitted* restores
  both sides.
- You can look at any other comparison in a review; check-offs and your answer stay with the
  submitted one. An entry whose lines are not in the code on screen brings the submitted one back. A
  comment made there anchors to the review's head or base when its line exists.
  Otherwise it belongs to the whole review, and **Outside the review** shows the file, line,
  version and quote it was written at.

## Reading code

- The heavier outline marks **Reading (new side)**. The other picker shows **Compared against
  (old side)**. *Working tree* names its branch, as far as there is room. Hover or focus either
  for the whole branch name, the commit, date, subject and which commit is checked
  out in the working tree. A merge base is the common ancestor used for the comparison.
  *None* means no comparison.
  Pick *Working tree*, a branch or, in a review, an earlier revision or the *Saved working tree*
  from submission, or type a tag, commit or `HEAD~1`. Enter takes the highlighted row: an exact
  name first, then names that begin with the text. The last row sends the text itself to Git. Typing also
  finds tags and remote branches, such as `origin/main`.
- With no review open the layout is the same, without answers; the reading list's place shows the
  reviews waiting on the repository and any repository reading list. Opening a waiting review
  here keeps your place if the file exists in the review.
- Click the path above the code to copy the absolute path. A toast shows what was
  copied. Press `l` to copy a reference such as
  `/project/src/main.rs:12-15 @ <full commit hash>` for the selection or the current line.
  Stopping a selection at the start of the next line leaves that line out. Rendered Markdown uses the selected blocks' source lines
  or the pointed or first visible block. The old side uses its own path, commit and line
  numbers. A snapshot without a commit says `WORKTREE`.
  To include the complete lines, use `rvw config set viewer.reference_format=with_text`.
- **Unified** shows changes inline. **Split** (`s`) puts the sides next to each other and gives
  the full width to the side with text when the other is empty. **New only** (`u`) keeps the
  new side. A rule counts removed lines even with signs off. Point at the rule or its count to
  see the lines. Click it, or press `Shift+U` on its line, to show them in place, and again to
  fold them. They stay open while the new side changes, and fold when you open another file or
  compare with another old version of this one. The count is amber when there is a comment on one
  of its lines. Press `u` again to return. Set
  `viewer.default_layout` to `new` to open comparisons this way, or to `new_changes_only` or
  `split_changes_only` for just the changes. Following an old-side
  target switches to **Split** for that visit without changing the default. `u` hides it again.
- Switch between **Whole file** and **Changes only** with `z`. In Changes only, a row counts the
  unchanged lines left out at each place, and any comments on them. Click it, or press `Shift+U`
  on the line below, to show the lines, and again to fold them. *Go to line* and a step to
  the next match show them too. They stay open while the new side changes, and *Back* opens them
  again. `viewer.context_lines` sets how many lines stay around each change, 0 to 100. With 0, New
  only still keeps one beside removed lines, to count them on. Press `y` to wrap lines.
- A jump puts its line a third of the way down. `viewer.jump_position` can put it at the top or in
  the center instead, in both panes. A line already in view does not move.
- Long lines scroll sideways together. Use the bar below the code, Shift and the wheel, or `←`
  and `→`. In split view each side has its own bar.
- Middle click code, a panel or a document, then move the pointer to scroll that way. Click, press a
  key or turn the wheel to stop. You can also hold the button, move and let go.
  `viewer.autoscroll` sets its speed in percent, and 0 turns it off.
- Changed words have a highlight and underline by default, red for removals and green for
  additions. Change either in *Settings → Appearance*.
- Drag the right edge of the side panel, the divider below the expanded reading list, or the
  divider in a split comparison. The panes resize as you drag. Escape cancels the drag.
  Tab to a divider and use the arrow keys to move it. Double-click to restore the default for that divider.
- Sizes apply across windows and repositories. `viewer.panel_width` is in pixels (0 uses the
  usual width), `viewer.list_height` is a percentage of the panel (0 fits the list up to 49%),
  and `viewer.split_width` is the left side’s percentage of the code area (50 by default).
  The window limits the sizes to keep both panes visible. Moving a divider updates open
  windows quietly. Changes made with `rvw config` still show an Undo notice.
- **Open in editor** (`o`) opens the file from the working tree at the displayed path, even when reading
  a commit. Renames use the new path. Contents and line numbers may differ. The button needs a
  regular file at that path with no symlinks. The system opener gets just the path.
  To jump to the line under the pointer or the active line, pick one of the editors found on
  this computer in *Settings → Reading → Editor command*, or type a command there. The same
  setting from a terminal is
  `rvw config set 'editor.command=["code","--goto","{path}:{line}"]'`. Each argument is literal
  except for those two substitutions. In rendered Markdown the line is the start of the last
  pointed block still visible, otherwise the first item or row starting in view. A paragraph
  or code fence that fills the screen uses its first source line. The line defaults to 1
  and the path is appended if omitted.
  `rvw config unset editor.command` restores the system opener. A command that cannot start, or
  fails within five seconds, shows a message.
- Amber bars to the left of the line numbers mark reading list ranges. The scroll bar shows
  each range from first line to last on the left, changes in green on the right, and marks for
  comments and annotations. Click an amber range to jump to its first line, or drag to scroll.
- Files outside the change open at the snapshot you came from, with a banner. Symlinks are listed
  but do not open.
- Markdown opens rendered when there is nothing to compare and as source when there is, and you
  can switch. `viewer.markdown` picks one for all, but items with old lines still open as source. Mermaid diagrams are drawn locally, in light or dark colours after your scheme. A wide
  table uses the margins beside the text, and then scrolls. Footnotes are numbered and stand at the end.
  Lines are up to 75 characters wide. `viewer.document_width` changes that, and 0 uses the full width.
- A link in a rendered file opens the file it names at the same snapshot, at its heading or at a line
  (`#L12`), and Back returns. A link to a folder opens its `README.md`. One whose file or heading is not
  there, or that leads out of the repository, says so. Links to HTML anchors (`<a id>`) are not followed.
- Web links (`http` and `https`) in a rendered file, summary, note or comment open in your browser, from
  a browser window in a new tab. A click or `Enter` opens one, and its address stands beside it. One to
  a page of the app opens in the desktop window, and one to another address of the app does nothing
  there. In an answer's button and in location lists they are text.
- Comments are on the source: in a rendered file `c` and *Comment* show it at the same place. `m`
  switches between the two, and keeps the line you went to in the source in view. A drag over a
  link selects its text, and does not follow it.
- Summaries, notes, comments and annotations render the same way, and images show their description. The keys that scroll
  code also scroll a rendered file. Find shows its source, and closing Find returns to
  the page, at the place you had scrolled on to. After you go to a match or move by keys in the
  source, the source stays.
- You can read without a mouse. Screen readers hear the active row's side, line and text, the match
  and count of Find, how many places a list has, and each place you step to. A button says its keys
  apart from its name.
- A file name too long for the bar over the code is cut there, and nothing beside it moves. Pointing
  at it shows the whole path.

## Pointing and navigating

- Point at a name or click it to select it. The selected name stays marked while you hover
  over other names to read their documentation. Click another name in either pane
  to move the selection. While the name is out of view, keys use the pointer again.
  Scroll back to resume using the name. Click outside a name in the code or press Esc to clear the
  selection. Esc closes open cards and then panels first, and a notice that something failed. So does
  `q`, except while you type in a text field or in the box of a comment.
  Drag to select text or double-click a word. Ctrl or Cmd + C copies what was marked last, in
  the code or beside it.
- Press `g` to go to the definition, `v` to open it in the second pane, `w` for *Where used* (changed files first)
  or `f` to search the open file. A right click keeps its browser action.
- A jump to a definition, a use, a range, a comment or an agent's place shows some lines above it, or
  all the removed lines that it replaced if they take at most half of the pane. When the place is
  in view already, the code does not move.
- `v` opens a definition, a use or a row of a list in the **second pane**, and `g` opens it in the
  main one, wherever the name is: in either pane, in a list or under its card. The second pane stays,
  at its place in the file, while you go on in the main one, search or go back there. The next `v`
  takes its place. `q` or its button closes it, and Escape does not. It is there after a reload of
  the page, and closes when you open another repository.
- It is to the right of the code when both have room for about 70 columns, and at the bottom
  otherwise. `Shift-v` moves it, and `viewer.second_pane` keeps the choice (`auto`, `right` or
  `bottom`). Drag the border between them. Each of the two places keeps its size. In a low window the
  one at the bottom keeps room for about five lines, and a note above gives way to it. The line that you
  read stays at its height meanwhile, or comes up as far as it needs to stay in view. A pane that
  moves keeps its line in view too.
- Names there have the same colours, cards, lists and marks. In a comparison it shows only the side of
  the name, and the definition stays marked in blue. A rendered document, *Find*, *Go to line* and the
  layouts are for the main pane, and `y` wraps the lines of both.
- Keys act in the pane that you last moved the pointer in, or that Tab brought the focus to. After a
  jump in the main pane they act there, until the pointer moves. So `Alt-Left` and `Alt-Right` with the pointer over the
  second pane go through what `v` opened, and leave the history of the main one alone. `f` over it finds
  the name in the file of the main pane, and `F8`, `j`, `k`, `x` and the changes are always for the main one.
- It shows the same version as the main pane, also after a reload or a new revision. It finds the line
  again there, and says when the file has changed since you opened it or is gone. An old side keeps
  its line number. What an agent shows opens in the main pane.
- Shift-click extends a selection. Ctrl-click (Cmd-click on macOS) goes to a definition as `g` does, in either pane.
  Alt+Left goes back. A pointer resting on a list stays inactive until it moves, even when a
  zoom uncovers code under it.
- Pointing at a resolved name shows its signature, how it was found, owner, path and comment
  (`viewer.signature_delay_ms` delays it). The comment takes up to nine lines (`viewer.card_lines`),
  and about half as many when the card opens above or below the name. The parser gives its first 320
  characters, an index more. **Scoped** and **Resolved** answers open directly;
  **Best matches** asks you to choose. A name from outside the repository shows its import. With
  an index, an overloaded Python function shows all its forms, one under the other.
- `var(--name)` in a stylesheet or component leads to the declaration of the
  [CSS custom property](parser-support/css.md), or lists all of them.
- Choices and *Where used* open beside the name, in place of its card, with an
  arrow at the name. Parser and index answers look the same. The pop-up opens above or below
  the name when the lines leave no room beside it. It is fixed there: it scrolls with the code
  and leaves the view with its name. It takes a new place only when its rows arrive, when the
  pane or the layout changes, or when a Find match, line or change you go to is under it.
  Follow one of its rows out of view of the name, and it waits in the corner of the pane until
  the name is back.
- Pin a list of definitions with `g` or `v`, or a list of uses with `w`. Point at another name
  to see its card and pin that list too. You can keep three lists open. A fourth closes the
  oldest. Set `viewer.pin_limit` to keep fewer. Switching between definitions and uses at the
  same name reuses its pop-up.
- Each pop-up leaves the other pinned names clear where space allows.
  In a crowded pane the lists can overlap. The newest is on top. Use the × at the top right to
  close one. *Where used* shows up to eight uses before it scrolls (`viewer.usage_rows`),
  fewer if the space runs out. File headings and the definition don’t count as uses. The card above
  them has one signature and the first sentence of the comment. When it finds none and the index is
  incomplete, it offers to search all files for the name.
- `F8` and `Shift-F8` step through the list under the pointer, or the newest list elsewhere,
  even one out of view.
  `Esc` closes one list in the same order and returns focus to the code. Over a list, ↑ and ↓
  step through it. Over a row, `g` opens that row and `v` shows it in the second pane, even with a name
  selected. With no visible clicked name, `f` finds the list’s name and `w` shows its uses.
- Offline cards cover Python built-ins, Go predeclared identifiers, Rust primitives and JavaScript
  standard globals. For some Python functions the definition opens bundled source, read-only.
- Click **Indexes** on the status line, which also says what answers for the file (*Parser* or
  *SCIP*), or press `Shift-i` for *Repository indexes*. The panel opens on the side you were
  reading. Choose *head* or *base* to see that snapshot's indexes and skipped files. Tab to an
  action. Keep reading with the panel open, or press `Esc` to close it. It refreshes on focus and
  follows running builds, whoever starts them.
- *Install* gets an indexer for all repositories. *Remove indexer* leaves its indexes in place.
  Each language lists its projects by directory. *Detach* removes one project's index from the
  selected snapshot. *Build* and *Rebuild* always use the working tree on disk, and are not
  offered while you look at other code. The panel
  says when a build request reused a current index, until the working tree no longer has it.
  Only matching snapshots gain its answers. *Cancel build* also cancels queued projects
  in this repository.
- An agent can attach a SCIP index built from a snapshot (`rvw index attach <rev> <file>` or
  MCP `attach_index`). Each side of a comparison uses its own snapshot's indexes.
  A current index that covers a file answers for the names it knows and the status line shows
  **SCIP**. Of several, the one built in the closest directory around the file answers, except
  [where a build made an inner one by itself](#precise-index-projects).
  Elsewhere, including files held by two equally close indexes, the parser answers. *Where used* combines uses across indexes only for identical global
  SCIP symbols with a scheme, package manager, package name and valid descriptors.
  Possible uses from the parser follow in files no index answers for.
  They also follow, and the list says *Index incomplete*, for a TypeScript or JavaScript member that
  the indexer cannot name outside its file: a field in `A & { field: string }`, or a method
  written `load() {}` in an object.
  With current index files, when two readable manifests in the saved tree declare the same
  package manager, name and version, the parser answers for that package, including hover
  and *Where used*.
  Go modules, Python packages without a version and Cargo packages inheriting a workspace
  version can match any version of the same name.
  A definition in another project of the repository is found too: a Go module that `go.mod` or
  `go.work` takes from a directory here, a release in `vendor/`, and a name that a second index of the
  same file knows.
  Without an index of the other project the parser answers. *External* means code outside the
  repository, such as a release of a module that is also here. *No definition* means a name of the
  repository without a known place, as a macro in Rust makes. A Python or TypeScript name without a
  place is *External* too, because its index does not say for certain which code it is from. For
  TypeScript, a declaration or overload in a separate index can be missing from the answer.
- Where an index has less than the parser, you get the parser's: the comment of a declaration that
  the index does not describe, and the import for the name of a Go package. In Rust and Python the
  name of a module leads to its file.
- `rvw index build` (MCP `build_index`) builds each Rust, TypeScript/JavaScript, Python, Go,
  Java and C# [project in the repository](#precise-index-projects), one at a time. The first build fetches the
  indexer and a private Node runtime where needed. Builds can run project code and take minutes.
  The parser keeps answering while they run. [Choose one language](agents.md#which-operations-are-where)
  to build or detach with `--language`, or one directory with `--project`. `rvw index detach <rev>` clears them all.
- The project supplies Cargo or Go. Like `go build`, `rvw index build` downloads missing Go modules
  with your own Go settings, and a newer Go if the project needs one and they allow it. A build that the
  window starts has no settings of your shell, unless a build from there came before it since Review
  Master started. Without them it asks no Go server for anything, and names what is missing. The Go indexer has no Intel Mac release.
  Go workspace checksum writes go to a private copy. For missing module checksums, run
  `go mod download all` in the module to populate `go.sum`, then build again.
  Install the project's JavaScript packages, and put its Python
  packages in an environment that is active or in a `.venv` of the project, for names from
  dependencies. If they are missing, `rvw .`, `rvw index list --repo .` and the answer to the
  build request say so before the build runs. With no TypeScript
  or JavaScript config, Review Master uses a temporary one outside the repository.
- [Java](#java-projects) needs a JDK, 17 or newer, and the project's Maven or Gradle.
- [C#](#c-projects) needs the project's .NET SDK and a runtime of .NET 8 or newer.
- You can commit while an index builds. If a file or another input differs at the end, or a file was
  changed and changed back, the build discards the result, names a file and asks you to build again.
  For Rust, a new file counts only if it is source, a manifest or a Cargo or toolchain setting. A file the indexer reached through a link to a
  directory is checked where it really is, and the parser answers for it. A project that reads
  sources through a link to a directory outside the repository gets no index, because nothing can
  show whether those stayed the same. A link to a single file there is followed and compared. An
  edit to an ignored source that is undone during indexing can still leave a wrong jump marked
  **SCIP**. If an indexed generated file outside the saved tree changes
  later, or Rust code that a build script wrote to a target directory in the repository, the
  reader falls back to the parser. A target directory elsewhere is not checked.
- Cargo can create `Cargo.lock` and leave build files in its target directory (usually
  `target/`). Git shows them as untracked unless you ignore them. Rust builds keep Cargo's
  choice of directory because moving it outside the project can hide generated signatures
  from hover and *Where used*.
- Review Master rechecks resolution inputs when it serves links, definitions or uses, reports
  navigation or build status, and refreshes indexed links on window focus. A jump or selection
  from an indexed list checks the source again before opening the destination. Hover uses cached
  links. An edit while a file stays open takes effect at the next check. An out-of-date index
  gives way to the parser until it is built again.
- **An index without asking for each build.** A window on a repository that has code an indexer reads
  and no index offers one, once: *Build* or *No*. The parser answers meanwhile. An offer that you leave
  unanswered does not come back. The answer is the setting `index.build` of that repository, shared
  by its worktrees; a clone in another directory is asked for itself. The panel shows and changes it.
  - After a yes, up to `index.max_projects` projects are built. Each is built again once the code has been
    unchanged for `index.rebuild_seconds` (30), by an edit or a commit, or when packages were
    installed, while a window shows the repository.
  - Such a build leaves an index that is current alone. An index keeps the paths and flags it was built
    with, such as the Python environment, `GOFLAGS` and `JAVA_HOME`, and later builds without your shell use
    them. It does not keep `MAVEN_ARGS`, `MAVEN_OPTS`, `GRADLE_OPTS` and the options for Java, which can
    hold a password, and an older index kept nothing. If a build could lose something, the index stays
    out of date, and the panel says to run `rvw index build`.
  - What is gone since then, such as a deleted environment or an old Go directory, does not stop such a
    build. It uses what the project or Review Master has now. If nothing took the place of an environment
    or a toolchain, the panel says what the index was built without.
  - *Undo* on the notice of a yes is a no for that repository. What was built stays.
  - *Build all projects* and an agent's `rvw index build` are a yes too. A build of one language or
    project keeps only that up to date, as does an index built before this setting existed. A file
    attached by hand is no answer, and nothing is offered beside it. After a no, an agent's build is
    built once.
  - For everything at once: `rvw config set index.build=always`, or `never`. A repository's own
    settings file cannot say yes.
  - Nothing is offered where no project can be built, because the toolchain is not there. Missing
    packages do not stop the offer, and the panel names them.
  - Such a build runs at a lower priority, and on Linux stops when less than an eighth of the
    memory, or 1 GB on a larger machine, is left. What fails is said once. It is tried again after an
    edit or an install, up to three times until you ask or Review Master restarts. Java source that does
    not compile yet is said only after the third time, and then tried again after ten minutes at the
    earliest. After three builds in a row during which files changed it waits for the next edit, because
    the build itself can be what writes them.
  - A file that something writes after each build, such as a log, keeps it building unless Git ignores
    the file. A project whose index you detach is not built again by itself, until you ask for it.
- The status line says *Building index…* during a build, or that it waits for one of another
  repository, and a notice says how it ended.
- A Rust method that a macro makes has no place in an index. Its type is listed instead where
  only one can be meant.
- TypeScript and JavaScript check extended and referenced configs, root lockfiles and package
  manager install markers. Python checks the active virtual environment, interpreter, package
  names, distribution versions and `.pth` files. Go checks the module, workspace, sums, vendor
  manifest, toolchain and Go settings. Java checks the JDK, `~/.m2/settings.xml`, Gradle's
  `gradle.properties` and the Java, Maven, Gradle and Android variables. C# checks the SDK, and the
  solution, project, `Directory.*`, `global.json`, NuGet and lock files. A Python or TypeScript index built without packages is out
  of date once they are installed. An index answers for the settings shown by
  `rvw index list` and when opening a repository. Only `rvw index build` compares the
  caller's environment and rebuilds for different settings, even after a restart.
  The window sends no shell environment.
  The list shows the current working tree's attachments separately from a running, failed
  or cancelled attempt. A build attaches its index before it finishes and is listed once, as
  running, until then. Use `--repo` to check one working tree. Without it, list checks
  each repository with a saved index.
  A hand edit inside an unexported installed package or the Go module cache that leaves names,
  versions and install markers unchanged, or a Java dependency installed again under the same
  version, can go unnoticed until the next build.
- A build removes this repository's older indexes. Those of the last five commits built stay
  (`index.max_commits`), and those of uncommitted states that a page read in the last day. Any that
  is in a review, has a comment or is in an open window stays too, and one attached by hand until you
  detach it. If you go back to a removed one, the parser answers until you build again. The panel says
  how much a repository's indexes take.
- An index answers for every commit with the code it was built for. It stays after you commit the
  changes, reword a commit, or merge or rebase without changing the code. If one attached by hand to
  another commit and a build both have that code, the newer one answers. Detaching removes both.
- A window on the working tree goes on to each new version by itself, also when the open file changed,
  as long as the lines on screen stay as they are. When they do not, or in a rendered document, a file
  opened at chosen lines, or while a card, marked text or a comment is open, *Changed on disk*
  waits for you to *Reload*. With `viewer.changed_file` at `reload`, changed lines and rendered
  documents show by themselves, and only what you have open, marked or chosen still waits. Lines that are in the file more than once can also wait. The page then looks for the lines
  less and less often, up to once a minute, and soon after you scroll to others. With more
  than 100,000 files the page rests after each look for four times as long as it took, or until you
  come back to the window. For other files it stays on its version while a list or a jump that waits is open, and up to a minute for a
  hover card or marked text.
  *Other files changed on disk* over the code, or *Older version* in a narrow window, then says that a
  newer one is there. *Reload*, also a command, goes on at once and closes them. With no comparison, a
  file that was renamed meanwhile offers its new name. *Find a file*, *Search in all files* and the explorer show the newest
  version when you open, use or point at them; opening a file or a match from there goes on to it.
- Back and Forward restore the comparison, layout, scroll and the name you followed, also after a
  page reload.
- The toolbar shows a layout or comparison as soon as you choose it, with a key or a click. A
  slow file does not hold a layout up. While a comparison or a place from the history loads,
  what you choose takes effect after it, and the keys for the next and previous item, Back and
  Forward wait for their turn. After 10 seconds the next of these keys ends the wait. They
  wait for *Reload* too, but a layout does not. What you open during *Reload* stops it, and
  what waited goes with it. A click on a file or an item does not wait.
- A new version that the window goes on to by itself closes nothing that you opened.
- What you open while a review, a revision or a comparison loads, such as *Find a file* or the
  summary, stays open when it comes, with what you typed. An answer, a comment or a new entry of
  the reading list is for the revision on screen, and opening one stops the load and says so. A list of
  uses and a whole note go with their code.
- You can read while indexing runs; a request that needs the index shows progress, and an
  incomplete index is marked.

## Searching and the explorer

- Search the open file, or every file of the snapshot, checked out or not, optionally only changed
  files or one directory. Results from the folders around the open file come first. Both ignore
  case by default and offer whole word and regular expressions.
- `f` on a name (or a one-line selection) searches the open file for it, whole word and with its
  case, starting from that occurrence, without moving the code. Your own query and options come
  back when you close the bar, and the options also when you type another query.
- Find a file with Ctrl+P by typing words in any order, skipping letters as needed.
  A capital makes that word case-sensitive, `'word` matches consecutive letters,
  `^word` and `word$` anchor the path and `!word` excludes it. Files that the comparison deletes come
  after the others.
- Go to a line. *Back* returns from one that was out of view.
- The explorer shows every file of the snapshot (a commit exactly, a working tree without ignored
  files), with status letters in a comparison and a dot on listed files, and reveals the open file.
  With more than 4,096 files it reads a folder when you open it. With more than 60,000 the first
  file is there before the explorer has the list. A comment that you post on it is saved when all are
  listed, also if you close the page before that.
  `explorer.order` can put folders first, also for `j` and `k`. With `explorer.follow` off the
  explorer stays where it is, and `e` goes to the open file.
  Moved files are found the way `git diff -M` finds them. With very many left to compare, those
  that are found stay, and the explorer says that there may be more.
- A Git LFS file is shown as the pointer that Git stores. "Filtered files may have changed" means
  that another filter, such as git-crypt's, or a `working-tree-encoding` applies to a file, and
  only an edit that changes its size is certain to be listed. Its tooltip names the files.
- A chain of single directories such as `main/java/org/messaging` opens and closes as one row.
  Scroll sideways in Files or the reading list, or pause over a cut-off name to see its full path.
- Click *Filter* or press `Shift+E` to open the file filters. Click *Filter* again or press
  `Esc` in a field to close them without clearing them.
- *Filter* narrows the tree by Include and Exclude (file patterns), Contains
  and Lacks (text in the file) and, in a comparison, Changed only. Patterns are separated by commas:
  `*.yaml` and `docs/` match at any depth and `./docs/` only at the top. `**` crosses folders, and
  `*.{ts,tsx}` is either. `.*` in a field makes it a regular expression.
- The location list shows definitions, uses, search results and agents' lists without moving the
  code; you step through it, and *Earlier lists* recalls the last eight. With a search, the first
  `Esc` closes the bar and the next one the results. A list of
  definitions or uses closes when its index has changed, and says so.

## Commenting

- Point at a line, in either pane, or select text and press `c` to comment. You can also
  comment on a file or the review. Marked text counts wherever the pointer is, for `c`, `p` and `l`,
  while some of it can be read. Without it, the *Comment* button means the line you clicked or went
  to last, while that is in view, also after a change to a layout that shows it.
- After a click on a line, the arrow keys go on from it until the mouse moves. With a clicked name or
  marked text they scroll, and it stays selected.
- When the second pane opens under a resting pointer, these keys stay with the line of the main pane
  until the pointer moves. Code that is marked in either pane comes before the line under the pointer.
  Check the location at the top of the editor before sending.
- In a review or while exploring, `p` opens the same box with **Push** checked. A new comment with
  `c` starts unchecked. You can change the toggle in the box. In a review's custom comparison,
  the selected text must map back to the submission. If it doesn't, the question stays in the editor.
- Press Esc to keep a draft and its toggle. Click its marker to resume. With no
  selection in view, `c` resumes the only draft marked on that side of the line, including a reply or
  a comment on selected text. If several drafts share a marker, click it to cycle through them.
  A new selection targets that selection. `p` leaves replies and held comments alone. If the
  exact line or selection already has a comment draft, either key keeps its saved toggle.
  Several drafts from other versions of the code on one line open in turn.
- A draft stays with the code it was written on. After **Reload**, in another comparison or in a
  newer revision it is on the same lines, also when they moved. **Feedback** lists the drafts of
  this tab, and as **Outdated** one whose lines are gone. You can still read, send or discard it.
  In a withdrawn review you can still read, copy and discard your drafts, and the box says why
  nothing can be sent. Closing the tab loses drafts. The app keeps them.
- An answer does not send drafts. Its dialog says how many there are and leads to them.
- Posting or holding clears the draft. To discard it, turn off **Push**, erase the text and press Esc.
- **Send now** (Ctrl or Cmd + Enter) publishes just the selection and any question immediately,
  even while you hold other comments. The discussion stays open for the reply. Ask a coding
  agent to listen on the repository when exploring or on this review when reviewing.
  With **Push** on, the box says whether an agent is listening: one whose wait would receive
  this push, or whose last wait ended in the past 15 seconds. If none is, the next listener gets it.
- Threads show as markers beside their lines; clicking opens one over the code, and agent replies
  arrive live. **Resolve** and **Reopen** work on a published discussion, for you and for agents.
  While a comment or reply is open and the focus is in its box or on nothing, letters go into its
  field and run no shortcut. A control outside the box keeps its keys.
- **Feedback** (`t`) lists your drafts and then the discussions in this review or repository. Those
  that need you come first: **Answered** by an agent, **Addressed** or **Declined**. Those
  **Waiting** for an agent follow, and **Resolved** ones are folded. A discussion keeps its place
  while the list is open. The first published agent reply is the **Answer**.
- Click a row or choose with ↑ and ↓ (or `j` and `k`), Home, End or the page keys, and press Enter. Opening another
  discussion keeps your draft in this tab. Esc returns focus.
  **Moved** takes you to the new lines. **Outdated** shows the original quote when the
  lines no longer match, in the middle of the window over the nearest place in its file. If the file
  is gone it says **Not in this file**. **Open original** takes you back to the saved snapshot when available.
- In a review, comments reach the submitting agent as you post them. *Hold until I publish*
  (under **Feedback**) keeps them private until **Publish** or until your answer is delivered.
- A held comment opens in the box again, from its mark and from **Feedback**, to change it or to
  **Discard** it. A discussion opens with the last one you hold there. If it was published
  meanwhile, it stays as it is and your text becomes a reply. A published comment cannot be changed.
- You can ask a coding agent to send the author a question on selected code.
- With no review open, a comment belongs to the repository, goes out at once and reaches the next
  agent working there. It follows its quoted text across snapshots.

## Agents in your window

- An agent you are talking to elsewhere can show you a file at given lines, a list of places with
  a reason each, or a tour with narration.
- It can set the pickers and explorer filters, and it sees what you are looking at (file, visible
  lines, selection, target, filters), so "explain this" means the code under your pointer.
- While you have a comment, an answer or a new item of the list open, or type in a field, what an
  agent shows waits in a notice with **Show**, until you reload the page. The next one of the same
  agent takes its place.
- Agents leave annotations on code in named sets. *Annotations* in the footer counts them and lists the
  sets with their agent, to step through, show or hide. Those that no longer match are listed beside it.
- While exploring, ask an agent for a reading list ("show me how sessions expire"), or add the
  first item yourself.
- Everything an agent shows or writes names its agent and session.

## Settings

- *Your standing instructions* under *Agent guidance* tells every agent what you always want, such
  as "Always use a SCIP indexer. Install it as needed." Agents get it as your instruction when
  they connect, open a project or submit a review. Without
  that, an agent leaves an index to [the window's offer](#pointing-and-navigating) or your request. Also:
  `rvw config set guidance.custom_instructions="…"`.
- The gear opens Settings. Choose a group from the list, or search all of them by name,
  description or alias. **Modified** marks values that differ from their defaults, and the group
  of that name lists them all. One that you reset there stays until you choose another group. Reset one
  setting, a whole group or all settings in the window. Search leaves the scope of each reset
  unchanged.
  Saved pane sizes, provider keys and repository overrides stay separate.
- In a one-line text field, Enter saves and Shift+Enter adds a line. A change that was not saved
  stays listed at the top of the window. Closing the window repeats it as a notice.
- *Reading*, *Explorer*, *Search* and *Launcher* decide how things open. An open window follows a
  change until you choose otherwise in it. Your choice lasts until you reload, and in the launcher
  until you close it. The side panel also returns to its setting when the window turns narrow or
  wide, and the reading list after you explore a repository without one.
- *Appearance* sets the fonts, sizes and colour scheme in every open window, and shows or hides
  each part of the code view, such as line numbers, only the old ones in Unified, or the `+` signs.
  The fonts in its lists come with the app, except the system's own, and any other font has to be
  installed. *Colors* changes single colours of the scheme, of the code and of the window around it.
  The sample at the top shows them as you change them, also in a search that finds one of these
  settings.
- *Light color scheme* follows the operating system's light and dark mode: that scheme is on while the
  system is light, and *Color scheme* while it is dark. *Light colors* then holds your own colours
  for the light one, apart from *Colors*. Colours you chose before stay with *Color scheme*, and
  how strong the tints and highlights are is shared. The sample and the pickers show the scheme in
  use now.
- *Status bar* and *Keys on buttons* there can be hidden. The keys still work, and the command list
  has every command with its key. The bar takes along the line, the language, *SCIP* or *Parser*,
  *Unverified notes*, "Index incomplete", "Colors incomplete" and the progress of an index build.
- *Motion* there sets how much moves when things open and close. It follows the operating system's
  setting for reduced motion until you choose otherwise.
- *Interface size* scales everything except code and *Code size* only code. Zooming the window
  scales both. In a code font whose letters differ in width, a file with long lines can scroll
  past their end.
- *Text size of notes and documents* (`viewer.prose_scale`) covers notes, summaries, comments and
  rendered files, on top of the interface size. *List spacing* (`viewer.list_spacing`) sets the
  height of the rows in the files, the reading list, search results, uses and Feedback.
- Use the picker or type a CSS colour such as `#329acb`, `coral` or `rgb(10 80 90)`.
  `color-mix()`, `var()` and colours made `from` another are refused. Your
  colours stay when you switch scheme, and *Follow scheme* gives one back to it. *Color scheme* says
  how many are on top and gives all of them back, and so does *Light color scheme* for its own. Some colours
  start from another: search matches from *Warning*, added lines from *Success*, the current
  line from *Accent*. Changing the first changes both until the second has its own.
- Added and deleted lines, highlights and underlines can also name `Green`, `Red`, `Blue` or
  `Amber`, which follow the scheme. Use lowercase for literal CSS names.
- For added and deleted text, set *word highlight* to *Faint* and turn on *Keep syntax colors*
  for a subtle highlight with the original syntax colours. Set *Underline* to *Off* to remove
  the rule. Line tint and word highlight can each be turned off too. *Follow line* follows the
  corresponding line colour.
- In a review, *Rubric and policy* shows the rules saved with the
  revision. The gear turns amber for a policy change or a review warning.
- You can also ask a coding agent or use `rvw config` (`search`, `get`, `set`,
  `unset`, `log`, `undo`). Open windows show who changed what, with **Undo**, for 15 seconds
  (`notify.setting_ms`). Other notices, such as one of a new review, stay until you close them, or for
  as many seconds as you choose in `notify.seconds`. Errors, warnings and
  what asks you to do something always stay.
- Your settings are in `review-master/config.toml` in the platform's config directory, and hand
  edits apply at once. Review Master changes only the settings you ask it to change. If the
  file changes during a save, check your edits and retry. The directory and file can be symlinks. A
  file link must point to an existing regular file. Review Master saves the target and keeps the link.
- A line in `config.toml` with an unknown key, or with a value the setting cannot have, has no
  effect: the setting keeps its default and the rest of the file counts. The gear turns amber, and
  Settings, `rvw config` and agents get the key, the line and the nearest known key. The line stays
  in the file until you correct it. Of a key set in two ways, one counts and the other is
  warned about. While the file has such a line and no `assistant.address`, a saved provider key and
  its address stay. Set the address again, in Settings too, to write it to the file. Another key
  can be saved once the file has the address, or together with it.
- A file that is not valid TOML, or cannot be read, is refused whole. The last valid settings stay
  in effect, and nothing can be saved until you correct it.
- Give each setting its own line under a table header or use a dotted or quoted key at the
  top level. Inline tables work on one line, with newlines in values escaped. For a nested
  setting, the inner table must already exist inside the braces. Edit a table by hand if its
  braces span several lines or it also has separate assignments, even through a quoted key
  such as `'guidance.tools.submit_review'` alongside `guidance.tools={}`.
- Undo restores the original text. If you changed the assignment, even just its comment, or
  its original position is unclear, Undo leaves the file alone and tells you what to restore
  by hand.
- Under `[guidance]`, `instructions = { markdown = "team.md" }` reads the file beside
  `config.toml`. Changing the instructions replaces the reference with your new text and leaves
  `team.md` alone. Undo restores the reference and reads the file as it is now. Undo edits to
  `team.md` in that file.
- A repository can set review defaults in `.review-master/` on its default branch. Changes made
  with `--repo` go in your own settings file.

### Shortcuts

*Shortcuts* in Settings lists every command with its keys. Click a command and press the new keys.
**+** adds another, **×** removes one and *Reset* returns to the default. Open windows follow at
once, and so do the hints. Find a command by its name or its key, such as `ctrl+j`.

- Ctrl also means Cmd, and a Mac shows ⌘. So `Ctrl-k` answers to both keys on every system. A key
  works only with exactly the modifiers written for it.
- When two commands that can apply at once have the same key, both say so. **Swap** gives the other
  command your old key. **Keep both** leaves it. A key you chose then comes before another
  command's default, and otherwise the first that can run does. In the desktop window the zoom keys
  come before both. An open search or comment box counts together with the code. The tree and lists
  have keys of their own that win while one of them has the focus.
- Escape and Tab end the recording. To use Escape itself, choose **Type it**. Tab always moves
  between controls. Typing in a field and its own editing keys stay as they are, so a letter
  does nothing there. Settings says so when a command used in a field gets one.
- A browser tab keeps the keys that open, close and change tabs for itself, such as `Ctrl-w` and
  `Ctrl-PageDown`. Settings marks them. They work in the desktop window.
- The command list has every command that acts on the code, the review or the window, with or
  without a key, whenever it can run. Commands that act only inside something open or in progress,
  such as picking an answer, moving in a list or cancelling a drag, are not in it: click, or drag
  back. *Commands* at the bottom of the window opens the list, and the gear opens Settings.
- Agents and `rvw config set 'shortcuts.next_item=["n", "Alt-ArrowDown"]'` change them too, and `[]`
  removes every key. A repository cannot set them.

### Your own CSS

*Appearance → Your own CSS* holds one stylesheet for every window. It is the file `style.css`
beside `config.toml`, so any editor works too, and a saved change shows at once. Agents change it as
the setting `viewer.stylesheet`. A repository cannot set it.

```css
:root { --code-paper: #10141c; --interface-font: "Iosevka Aile"; }
[data-area="side-panel"] { background: #0b0e14; font-size: 0.95em; }
```

Your rules win over the app's without `!important`, and over the settings. A setting that your CSS
decides says so. A mistake drops only the rule or declaration it
is in. These names stay the same from one version to the next. Other class names can change.

| Set on `:root` | Names |
| --- | --- |
| Window colours | `--paper` (page), `--panel`, `--raised`, `--bar`, `--status`, `--edge`, `--line`, `--hover`, `--highlight` |
| Text colours | `--ink`, `--strong`, `--muted` |
| Meaning | `--blue` (accent), `--green`, `--red`, `--amber` |
| Code colours | `--code-paper`, `--selection`, `--current-line`, `--added`, `--deleted`, `--keyword`, `--string`, `--comment`, `--function`, `--type`, `--number` |
| Fonts | `--interface-font`, `--code-font` |
| Sizes, 1 is normal | `--interface-scale` (0.75 to 1.5), `--code-scale`, `--line-spacing`, `--list-spacing`, `--prose-scale` |

| Area | Selector |
| --- | --- |
| Top bar | `[data-area="top-bar"]` |
| Side panel, and its two lists | `[data-area="side-panel"]`, `[data-area="file-explorer"]`, `[data-area="reading-list"]` |
| Buttons above the code, and Find under them | `[data-area="toolbar"]`, `[data-area="find-bar"]` |
| Code view, and a rendered Markdown file | `[data-area="code-view"]`, `[data-area="document"]` |
| Second pane, with a code view of its own | `[data-area="second-pane"]` |
| Summary | `[data-area="summary"]` |
| Note of a reading-list item, above the code or in full | `[data-area="note"]` |
| Comments | `[data-area="comments"]` |
| Status bar | `[data-area="status-bar"]` |
| Notices | `[data-area="notices"]` |
| Pop-ups: dialogs, lists and cards | `[data-area="pop-up"]` |
| Settings | `[data-area="settings"]` |
| Launcher | `[data-area="launcher"]` |

- In the code view you can change colours, fonts, borders, backgrounds and decoration, and the sizes
  through the names above. Where each line is stays fixed: rules that move, scale or resize a line,
  or move the code inside its area, have no effect. Text too tall for its line is cut off.
- Nothing loads from the network: `@import`, pictures and web fonts from other addresses, and
  `data:` addresses do not work. Installed fonts do.
- Diagrams are drawn apart from the page, so your rules do not reach inside them.
- If a rule hides the window, run `rvw open --without-stylesheet`, or add `?stylesheet=off` to the
  address in a browser. That window leaves your CSS out until you open or reload it without the
  option. `rvw config set viewer.stylesheet_enabled=false` turns it off everywhere.

## Limits you can meet

A text file shows, with its changes, up to 16 MB, 500,000 lines and 2 MB for one line. A new file
that Git does not track shows up to 1 MB, and up to 16 MB after `git add`. For any other file the
page says what it is or which limit it passes, and has a button for your editor. A browser cannot draw
a page of any height, so with large text or on a sharp screen the end of a very long file can be out of
reach. A line above the code says so. `rvw config search
git` lists the reader limits you can change. One is `git.files`: a repository, or a commit you compare
with, can have up to 1,000,000 files and folders together, and up to 10,000,000 if you raise it. These
you cannot change:

- Search in all files leaves out files over 2 MB and says how many it skipped. Find in the open file
  has no such limit.
- Search takes a query up to 4,096 bytes, stops at 100,000 matches in a file or 10,000 matching
  lines across files, and has 30 seconds. The status says when a limit was reached.
- Markdown over 1 MiB, or past another rendering limit, opens as source with the reason.
- A comment on a selection over 64 KiB is refused.
- Changed lines over 8 KiB or 512 tokens together lose their word marks.
- A file over 1 MiB, or with a line over 16 KiB, shows as plain text with the reason.
- A diagram that cannot be drawn, or is too large, stays as source.

### Precise index projects

A build looks for `Cargo.toml`, `tsconfig.json`, `jsconfig.json`, `package.json`,
`pyproject.toml`, `setup.py`, `setup.cfg`, `requirements.txt`, `go.mod`, `pom.xml`,
`settings.gradle`, `build.gradle` and their `.kts` forms, `*.sln`, `*.slnx` and `*.csproj` in the
saved tree and builds the directories that also hold source of that language.

- `Pipfile` and `pyrightconfig.json` mark a Python project too.
- Hidden directories and those named `node_modules`, `vendor`, `third_party`, `dist`, `test`,
  `tests`, `__tests__`, `testdata`, `fixtures`, `example`, `examples` or `templates` are passed
  over. Name one with `--project` to build it.
- A worktree or clone inside the repository is not its code. An agent can work in a worktree there
  while the index builds, unless the project uses code from it. A `tsconfig.json` or Pyright that
  takes in every directory uses each one whose path has no name with a dot in front.
- A Go module that `go.work` does not list is built without it. In a project with cgo, the parser
  answers in the files that import `C`, and in every language in files that are not UTF-8.
- Ignored files, submodules and links are not in the saved tree as files, so they never count.
- A project inside another of its language is built with the outer one. It gets its own index
  when that build fails or does not answer for most of its files. Go modules, and TypeScript
  projects with their own config below a directory without one, are always separate.
- The members of a Cargo workspace are built with it, whether that build works or not. A crate that
  its `exclude` names, or with a `[workspace]` of its own, is a project like any other.
- A `tsconfig.json` or `jsconfig.json` decides what names mean in the files below it. An index
  built with another config leaves those files to the parser until their project is built. Projects
  an outer `tsconfig.json` lists in `references` are compiled with their own, so its index answers
  for them too, except for files their config leaves out, such as tests. The indexer does not
  follow `references` in a `jsconfig.json`. A directory without a config uses the closest one
  above it.
- When an inner project was built only because the outer index leaves much of it out, its index
  answers just where the outer one has no answer. Name the project with `--project` to let its own
  index answer for all its files.
- Python files that `include` in the Pyright settings leaves out, often the tests, are indexed too
  if Git does not ignore them. Those in `exclude` are not, and nothing is added when the settings
  use `extends`. The panel and `rvw index list` count the files of a project without
  precise answers, without vendored code, and name the largest directories.
- One request builds up to `index.max_projects`, largest first. Current indexes do not count
  towards it, so building again continues with the rest, then with those that failed, longest ago
  first. One whose failure named something missing goes first, once, so that following the advice
  and building again builds it. When a Rust build writes `Cargo.lock`, an index that was current
  needs a new build.
  Beyond the limit it is listed as cancelled, with the reason.

### Java projects

scip-java compiles main and test sources with the project's own Maven or Gradle build, using your
caches and settings as that build would. The source has to compile.

- The build runs in a private copy of the saved files, the ignored build inputs and the Git
  history. Your `target/`, `build/` and `.gradle` are neither read nor written, so each build
  compiles everything and needs disk space for it. Other worktrees in the repository and links that
  lead out of it are left out. A build that reads files outside by relative path does not find
  them, and one whose settings name an absolute path still writes there.
- scip-java cannot build under a path with a space. If the data directory has one, as on macOS,
  the copy is made in `~/Library/Caches/review-master`, on Linux in `~/.cache/review-master`.
- The wrapper (`mvnw` or `gradlew`) closest above the project is used, then `mvn` or `gradle`
  on `PATH`. A directory with both kinds of build uses Maven, unless only Gradle has a wrapper.
- `JAVA_HOME` is used, then the JDK of `java` on `PATH`. If neither is 17 or newer and starts,
  another JDK in a usual location is used, 21 first. `rvw index list` shows the choice.
- Maven runs without the Enforcer, Checkstyle, Spotless and RAT checks. A module that needs another
  one's packaged file, such as a shaded jar, finds it only after `mvn install`, which writes
  `target/` directories into the checkout and the modules into `~/.m2`.
- Generated sources are compiled and then skipped, since the saved tree does not hold them.
- Error Prone options that span several lines in `pom.xml` make the compile fail in scip-java
  0.14.2.

### C# projects

scip-dotnet loads the projects with your .NET SDK, after a `dotnet restore` with your NuGet settings
and package cache. Source that does not compile yet is indexed as far as it goes.

- In a directory, the solution that names the most C# projects is loaded, the first by name if two
  name as many. Without a solution it is every project there. Tests are indexed if the solution has
  them. A project that it leaves out gets an index of its own.
- The SDK is the first that `global.json` accepts, from `DOTNET_ROOT`, `dotnet` on `PATH`, `~/.dotnet`
  and the usual places. The same directory needs a runtime of .NET 8 or newer, which scip-dotnet runs on.
- The build runs in a private copy of the saved files, as for Java. Your `obj/` and `bin/` are neither
  read nor written.
- A project or package that could not be loaded is named in a warning, and the rest is indexed. If
  nothing can be, the build fails and says why.
- For a project with several target frameworks the index has one, and the parser answers in the code
  of the others.
- scip-dotnet does not record constructor calls, names with type arguments, as `Box<int>`, `nameof` of a
  method, indexers and operators. If a name in the source or in a `.razor` or `.cshtml` file has no
  answer from the index, *Where used* of anything called so adds what the parser finds there, and says
  that its list can be incomplete. That is so for every constructor, and for the members of an
  `extension` block that another file uses.
- It numbers overloads, and the number is not always right: for generic and extension methods, and for
  a file that two projects compile differently. Calls of these and their named arguments are left to
  the parser. So is a name that two projects declare in different branches of one file, as in `#if` and
  `#else`. Where a project uses another one's build for a framework that is not the indexed one, the
  same goes for what that one declares in an `#if` or in a file that only some builds have. This
  can miss a declaration in a rare form, as an enum member in both branches of an `#if`, and a project
  that sets `GenerateTargetFrameworkAttribute` to false.
- It gives `Box` and `Box<T>` one name, and also two classes named `Program` in one solution. What
  shares a name like that, members included, is left to the parser too.
- Code that source generators make is not shown, and names from it have no place.

### Precise index limits

Each project's index has its own allowance. `rvw config search index.max` finds the settings.
They apply on the next import, including an automatic build. A failed import leaves the
previous index in place.

| Setting | Default | Maximum |
| --- | ---: | ---: |
| `index.max_bytes` (bytes) | 268435456 (256 MiB) | 402653184 (384 MiB) |
| `index.max_documents` | 100,000 | 125,000 |
| `index.max_symbols` | 500,000 | 750,000 |
| `index.max_occurrences` | 3,000,000 | 4,000,000 |

The result names every setting that is too low and the value the index needs. For that the
import goes on past a setting, up to its maximum. Raise them or export a narrower project. Symbols count both descriptions (including
external ones) and distinct identities, each against the same limit.

The result counts skipped files and gives up to ten paths with reasons. Files missing
from the snapshot or disagreeing with saved text lose precise navigation. Files over
2 MB (or a lower `git.diff_bytes`) have no navigation inside them. The parser also skips files over 1 MiB.
Definitions in oversized files open at the top with a size notice in the signature.
They remain choices alongside other definitions. *Where used* shows *Index incomplete*
for names with sites in those files, and for names used under an alias, as an operator,
inside a macro or at a column that cannot be read, or defined by a macro. In C and C++ uses inside
macros are the common reason. At least one usable name must remain.

Fixed safeguards limit a record to 16 MiB and the direct entries in each document's
symbol and occurrence vectors to 32 MiB. Path storage is limited to 16 MiB and cumulative
symbol strings to 384 MiB. The temporary SQLite file can use up to 768 MiB, leaving
128 MiB of the space free at import start.
