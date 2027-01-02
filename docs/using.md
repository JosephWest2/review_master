# Using Review Master

Press `?` or `Ctrl-Shift-P` anytime to search every command and shortcut (use `↑` / `↓` and `Enter`). On macOS, use `Cmd` in place of `Ctrl`. All keys below are defaults and can be [changed](#shortcuts). For installation, browser mode, backups, and troubleshooting, see [Installing](installing.md).

## Open code and reviews

- Run `rvw .` or `rvw <path>[:line]` to open a repository, plain directory, or file. Pass `--at <rev>` and `--compare <rev>` to pick the snapshot and comparison. Linked worktrees and submodules open as repositories of their own.
- Run `rvw open [review]` to open the launcher or a specific review. Commands and agent actions start the desktop app automatically.
- Press `Shift-L` to open the launcher: pending reviews, **Explanations** (repository reading lists), **Resolved** reviews (where you can reopen or close them), and repositories (type a folder path, or click **Open a folder…** in the desktop app).
- Flag a review in the launcher to find it later; agents do not see flags. New blocking reviews show a notice (`notify.*` settings control which notices appear).

## Review a change

- **Summary** (`i`) explains why the change exists, lets you toggle **Make blocking** / **Make non-blocking**, and opens on the first visit to a review or new revision (`viewer.open_summary`).
- Step through the reading list with `j` / `k`, and through an item's line ranges with `Shift-J` / `Shift-K` (`b` returns to the current item). Long item notes expand over the code with `Shift-N`; drag the note's left or bottom edge to resize it.
- Press `x` to check off an item and advance, or `Shift-X` to tick one range. Check-offs mean "read", not approval — agents can see them but cannot change them. Click the eye button to hide or show read items.
- Click **+** (or run **Add item**) to add a file or lines to the list. Changed files the agent left out appear in **Files**; `x` marks them read locally (invisible to agents), and without a reading list `j` / `k` and `x` move through changed files.
- Press `r` to **Respond**: pick an answer (click or press `1`–`9`), write a comment, do both, or neither (without an answer, the agent goes by what you wrote and nothing is approved). An agent can also record your response for you. **Undo** cancels the response for 15 seconds (`review.undo_ms`) before delivering it and any held comments to the agent.
- When an agent sends a new revision, the bar tells you and you switch when ready. Open earlier revisions or compare against them from **Summary** or the command list (`viewer.revisions_in_bar` puts both above the code). Exploring another comparison never disturbs your check-offs or response on the submitted one.

## Read and compare code

- Use the two pickers above the code (`Shift-D` for "Compare with") to pick a working tree, branch, tag, commit (such as `HEAD~1`), or **None**. Press `d` to toggle comparison on and off.
- Press `s` for **Split**, `u` for **New only**, `z` for **Changes only**, and `y` for **Wrap lines**, or use the menu beside the file path (`viewer.default_layout` sets how changed files open). Click a count of folded lines, or press `Shift-U` there, to expand them in place.
- Press `Alt-↓` / `Alt-↑` for next and previous change. Click or drag the scroll overview strip to jump to changes, listed ranges, and comments.
- Press `l` to copy a line or selection reference; click the file path to copy the full path.
- Press `o` to open the current file on disk in your editor (**Settings → Reading → Editor command**, or the system default).
- Markdown files open as rendered pages with Mermaid diagrams and reading-list ranges marked. Press `m` (or click **Source** / **Rendered**) to switch to source when commenting or viewing diffs, HTML, and open discussions.
- Drag the gaps between panes (or Tab to a gap and use arrow keys; double-click resets it). Press `[` to toggle the left panel.
- Working-tree views refresh automatically. If lines on screen changed or a card is open on them, **Changed on disk** waits for **Reload**.
- Everything works with keyboard alone and with a screen reader.

## Navigate without a cursor

There is no text cursor. Point at a name (or click it to keep it selected) and press:

- `g` (or `Ctrl-click` / `Cmd-click`) — go to definition
- `v` — open definition in the second pane (`Shift-V` moves it right or below)
- `w` — **Where used**
- `f` — find the name in this file

Pointing at a name shows its signature and doc comment beside (or above) the code. **Scoped** and **Resolved** mean the target comes directly from the code (`g` jumps); **Best matches** opens a ranked list to pick from; **External** means outside the repository.

- `Alt-←` / `Alt-→` go back and forward.
- `F8` / `Shift-F8` step through an open definition or usage list (up to three lists stay open).
- `Esc` or `q` closes what the pointer last rested on, or what you opened or used since; press again to close the one before it (change to newest-first in **Settings → Reading → What closes first**). While typing, `Esc` closes the box you are typing in.
- The second pane stays open while you move in the main pane; navigation keys act in whichever pane you last pointed at or scrolled (except `f`).
- The status bar shows **Parser** (built-in, zero setup — [supported languages](parser-support.md)) or **SCIP** (type-aware index — see [Precise indexes](indexes.md)).

## Find files, symbols, and text

- `Ctrl-P` finds a file. Type words in any order: `'word` exact substring, `^word` prefix, `word$` suffix, `!word` exclude. `Ctrl-G` goes to a line.
- `Ctrl-O` finds functions, classes, methods, types, and constants across the snapshot (same search syntax); `Ctrl-Shift-O` lists symbols in the active file (press either key to switch modes). In a comparison, *removed* marks symbols only on the old side.
- `Ctrl-F` searches the current file; `Ctrl-Shift-F` searches every file in the snapshot, checked out or not.
- Press `e` to reveal the open file in **Files**, and `Shift-E` to filter files by path and contents (`*.yaml` and `docs/` match at any depth, `./docs/` only at the root, `**` crosses folders, `*.{ts,tsx}` matches either, commas separate patterns).
- *"Filtered files may have changed"* means a Git filter applies that Review Master does not run, so a same-size edit may not be listed as changed.

## Comment and push to agents

- Press `c` to comment on the pointed line or marked selection (the command list also has file-wide and review-wide comments). Post with `Ctrl-Enter`.
- In a review, comments reach the agent immediately unless you enable **Hold until I publish** in **Comments** (`t`), which keeps them editable or discardable until you publish or respond.
- Press `p` (or check **Push**) and **Send now** (`Ctrl-Enter`) to send the code and an optional question directly to a listening agent — if none is listening yet, the next one gets it. The box shows whether an agent is listening and names who received and claimed it.
- Pressing `Esc` keeps your text as a draft (reopen from the line marker; responses never send drafts). Drafts persist in the desktop app, but **closing a browser tab loses its drafts**.
- Press `t` for **Comments** (drafts and discussions needing you first). **Outdated** threads show the original lines; you or an agent can resolve and reopen discussions. Comments made outside a review stay with the repository for the next agent working there.

## Work with agents in your window

- Connected agents can open files, display location lists, set comparison pickers and file filters, and leave annotations on code (`n` hides or shows them).
- Agents see your active view and pointer target, so *"explain this"* refers to the code under your pointer.
- Ask an agent to explain part of a codebase and it writes a repository reading list with notes. Each explanation keeps its own list — switch lists from the reading-list title menu or under **Explanations** in the launcher.
- While you are typing, incoming views wait in a notice with **Show** (as do repository lists while a review is open).
- For the full MCP and CLI operation reference and Git hooks (`rvw gate`), see [Agents and CLI reference](agents.md).

## Customize settings and shortcuts

- Press `Ctrl-,` for searchable Settings, ask an agent, or run `rvw config`. Changes apply immediately with a notice and **Undo**.
- **Your standing instructions** sends your personal rules to every agent. **Appearance** configures fonts, sizes, visible UI parts, [your own CSS](styling.md), and the color scheme: 13 dark and 8 light ones that change the whole window. **Colors** (and **Light colors**, for a scheme that is on while the system is light) begins with the scheme and changes single colors of it, such as the resize bars, the *Blocking* tag or the gear with a warning.
- Settings live in `config.toml` (live-reloaded; invalid lines are ignored and turn the gear amber; an unreadable file keeps the last valid settings and blocks saving changes until you fix it). Repositories can set review defaults (such as `review.require_read`) in `.review-master/` on the default branch. Pass `--repo <path>` to `rvw config set` to override a setting locally for one repository.

### Shortcuts

Open **Settings → Shortcuts**, click any command, and press the new keys (**+** adds a key, **×** removes one; conflicts are flagged).

- `Ctrl` also means `Cmd` on macOS.
- Choose **Type it** to bind `Esc`. `Tab` always moves between controls.
- Keys reserved by browsers (such as `Ctrl-W`) work in the desktop window.

## Fixed limits

When a configurable limit is hit, the app names it (`rvw config search git` lists Git limits). Fixed limits:

- Search times out after 30 seconds; all-file search stops at 10,000 matching lines and skips files over 2 MiB.
- Files over 1 MiB, or with any line over 16 KiB, are shown without syntax highlighting. Markdown over 1 MiB opens as source.
- A comment quotes up to 64 KiB.
- Git LFS files display the pointer stored by Git.
