# Using Review Master

`?` or `Ctrl-Shift-P` lists every command with its key. Type part of a name, choose with `↑` and `↓`, and
press `Enter`. The keys named here are the defaults, and you can [change them](#shortcuts). What a
setting does stands beside it in Settings. What is decided but not built is in [planned.md](planned.md).

## Getting started

- [Install from source](../README.md#install-from-source). The window works before any agent is set up.
- `rvw install` registers Review Master in the agent clients it finds. `--dry-run`
  shows what it would do, and `rvw uninstall` takes it back. `review-master` is the same command.
- `rvw .` or `rvw <path>[:line]` opens a repository, a directory or a file. `--at <rev>` and
  `--compare <rev>` choose the version and what it is compared with. Linked worktrees and submodules
  count as repositories of their own.
- `rvw open [review]` opens the queue or a review. All of these, and an agent that shows something, start
  the app if it does not run.
- `--browser` pairs a browser and opens the page there. To always use it, turn on **Use a browser instead
  of the app**. If the browser does not open, open the printed pairing file by hand. A Snap or Flatpak
  browser may not be able to read it. `rvw sessions` lists paired browsers and revokes them.
- Closing the window leaves the daemon running. `rvw stop` stops it.
- Your data is in a private `review-master` directory under the XDG data home (Linux) or Application
  Support (macOS). To back it up or move it, stop the daemon and copy the whole directory, with any
  `reviews.sqlite-wal` and `-shm` files beside the database.
- If the port is taken, `rvw config set server.port=0` uses a free one, another at each start. Old links
  and browser pairings then stop working.

## The launcher

- `Shift-l` opens the launcher: the reviews and repositories you have, with search, sorting and filters.
  A folder's path opens that folder.
- A review appears when a coding agent submits one. Those waiting for an answer are the queue, and the
  others fold under **Resolved**. You can reopen one there, or close one yourself.
- Click the flag beside a review to find it again later. Agents do not see flags.
- A notice tells of a new blocking review. The `notify.*` settings choose what you hear about.

## Reviewing

- *Summary* (`i`) shows why the change is needed and what the agent says of it, and can make the review
  blocking or not. A review or new revision opens on it the first time (`viewer.open_summary`).
- The reading list has the places the agent chose. `j` and `k` go through them, `Shift-j` and `Shift-k`
  through the line ranges of one. Its note is at the top right. `Shift-n` opens a long one over
  the code, where its left and lower edges can be dragged.
- `x` checks an item off and goes on, and `Shift-x` ticks one range. A check means "read" and is no
  verdict. Agents see it and cannot change it.
- A changed file that the agent did not list is in the explorer only. `+` adds a file or lines to the
  list. In any comparison `x` marks a changed file as read that is not on the list, and without a list it
  goes on to the next one that is not marked. Agents do not see those marks.
- *Respond* (`r`) finishes the review. Choose one of the answers with a click or its number, write a
  comment, do both or neither: without an answer the agent goes by what you wrote, and nothing is
  approved. An agent can also record your response for you. *Undo* takes it back for 15 seconds
  (`review.undo_ms`). Then the agent gets it, with the comments you held.
- The bar says when the agent has sent changes, and you switch when you choose. *Summary* and the command
  list show what changed since an earlier revision and open older ones. `viewer.revisions_in_bar` puts
  both above the code.
- You can look at any other comparison in a review. Checks and the answer stay with the submitted one.

## Reading code

- Two pickers above the code choose the version you read and what it is compared with (`Shift-d`): the
  working tree, a branch, a tag, a commit such as `HEAD~1`, or *None*. `d` turns the comparison off and
  on.
- `s` puts the sides next to each other, `u` shows only the new side, `z` only the changes, and `y` wraps
  lines. The menu beside the path has the same choices. `viewer.default_layout` chooses how files open.
  Click a count of left-out lines, or press `Shift-u` there, to show them in place.
- `Alt-↓` and `Alt-↑` go to the next and previous change. Without a reading list `j` and `k` go through
  the changed files.
- The scroll bar shows changes, reading-list ranges and comments. Click to jump, or drag.
- `l` copies a reference to the line or selection. Clicking the path copies the path.
- `o` opens the file in your editor, always as it is on disk now. Choose the editor in *Settings →
  Reading → Editor command*, or it opens in the system's own.
- Markdown opens as a page, with the lines of an entry marked, and `m` switches to its source and back.
  The line above it leads to what the page does not show: changes, text in HTML and open discussions.
  Diagrams in Mermaid are drawn.
- Drag the borders between the panes, or reach them with Tab and use the arrow keys. A double click puts
  one back.
- A working tree goes on to each new version by itself. If the lines on screen changed, or you have
  something open on them, *Changed on disk* waits for *Reload*.
- You can read without a mouse, also with a screen reader.

## Pointing and navigating

- There is no text cursor. Point at a name, or click it so that it stays chosen, and press:
  - `g` to go to its definition, as Ctrl-click does (Cmd-click on a Mac),
  - `v` to open the definition in a second pane,
  - `w` for *Where used*,
  - `f` to find it in the file.
- Pointing at a name shows its signature and comment. **Scoped** and **Resolved** say that the answer
  comes from the code, and `g` jumps. **Best matches** are guesses to choose from. *External* is code
  outside the repository.
- `Alt-←` and `Alt-→` go back and forward.
- `Esc` or `q` closes what the pointer last rested on, or what you opened or used since. Press again for the
  one before it. While you write, `Esc` closes what the text belongs to. *What closes first* in Settings can
  make it always the newest.
- The second pane stays while you go on in the main one. The keys for a name or a line act in the pane
  you last pointed at or scrolled, except `f`. `Shift-v` moves it to the side or below.
- Where there are several places, a list opens at the name, and lists of up to three names stay open.
  `F8` and `Shift-F8` step through a list.
- The status line says who answers: the built-in *Parser*, or *SCIP*, an exact index that knows types.
  The parser needs nothing. [Indexes](indexes.md) says how to get the other one.

## Searching and files

- `Ctrl-F` searches the file and `Ctrl-Shift-F` all files of the version you read, checked out or not.
- `Ctrl-P` finds a file. Type words in any order: `'word` has to match letter for letter, `^word` and
  `word$` at the start or end of the path, and `!word` leaves files out. `Ctrl-G` goes to a line.
- `Ctrl-O` finds a function, class, method, type or constant of the version you read by its name, with the
  same words, and `Ctrl-Shift-O` lists those of the file in the active pane. Each key also
  switches while the box is open. In a comparison, *removed* marks what only the old side has.
- The explorer shows every file, with those that changed marked. `e` finds the open file in it.
- `Shift-E` filters it by path and by the text in files. `*.yaml` and `docs/` match at any depth,
  `./docs/` only at the top, `**` crosses folders, `*.{ts,tsx}` is either, and commas separate patterns.
- "Filtered files may have changed" means that a Git filter applies which Review Master does not run. An
  edit that keeps a file's size may not be listed there.

## Commenting

- `c` comments on the line you point at or on the marked text. The box says which place that is. The
  command list has comments on the whole file or review.
- In a review the agent gets comments as you post them. *Hold until I publish* under **Feedback** keeps
  them until you publish them or your answer goes out. A held comment can still be changed or discarded.
- `p` opens the same box with **Push** on. **Send now** (`Ctrl-Enter`) then sends that code and your
  question at once to an agent that listens. The box says whether one has. If not, the next one gets it.
  The comment then names the agent that received it, and the one that has taken it to answer.
- `Esc` keeps what you wrote as a draft, and the mark beside the line opens it again. An answer does not
  send drafts. **Closing a browser tab loses its drafts**; the app keeps them.
- `t` opens **Feedback**: drafts and discussions, those that need you first. **Outdated** means that the
  lines are gone, and shows the text they had. You and agents can resolve a discussion and reopen it.
- With no review open, a comment belongs to the repository and reaches the next agent working there.

## Agents in your window

- An agent you talk to elsewhere can show you files and lists of places, set the pickers and filters, and
  leave notes on code (`n` hides them).
- It sees what you look at, so "explain this" means the code under your pointer.
- Ask "show me the key files" or "how do sessions expire", and it writes a reading list for the repository
  with a note for each place. The list opens at its first entry, and what you added to it stays.
- Each explanation has a list of its own. The title of the list is a menu of them, and the launcher has
  them below the open reviews.
- While you write or type, what an agent shows waits in a notice with **Show**. So does a repository's
  list while a review is open.

## Settings

- `Ctrl-,` opens Settings, with a search over all of them. You can also ask an agent, or use
  `rvw config`. Open windows follow at once, and a notice says who changed what, with **Undo**.
- *Your standing instructions* tells every agent what you always want.
- *Appearance* has fonts, sizes, colours, a scheme for light and one for dark, which parts of the window
  show, and [your own CSS](styling.md).
- The file is `review-master/config.toml` in the platform's config directory. Edits there apply at once.
  A line with a mistake has no effect, and the gear turns amber. If the file as a whole cannot be read,
  the last valid settings stay, and nothing can be saved until you correct it.
- A repository can set review defaults in `.review-master/` on its default branch, such as
  `review.require_read`: no answer before every item is checked off. `--repo` keeps a
  setting for one repository in your own file.

### Shortcuts

*Shortcuts* in Settings lists every command. Click one and press the new keys. **+** adds another and
**×** removes one. It says when two commands have the same key.

- Ctrl also means Cmd on a Mac.
- To use Escape as a key, choose **Type it**. Tab always moves between controls.
- A browser keeps some keys for itself, such as `Ctrl-W`. They work in the desktop window.

## Limits you can meet

When a limit is met, the page names it. `rvw config search git` finds those you can change. These are
fixed:

- A search has 30 seconds. In all files it stops at 10,000 matching lines and leaves out files over 2 MB.
- A file over 1 MiB, or with a line over 16 KiB, has no colours. Markdown over 1 MiB opens as source.
- A comment can quote up to 64 KiB.
- A Git LFS file shows the pointer that Git stores.
