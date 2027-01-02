# Requirements

What a change must keep that the code and its tests do not already say, each with its reason
where the reason is not obvious. The design rules in [AGENTS.md](../AGENTS.md#the-design) are
requirements too and are not repeated here.

## Out of the box

Everything works with no configuration.
A feature that cannot work without setup is justified on this page, and its setup is one step.

- A person never tells Review Master what language a repository uses, where its source roots
  are or how it builds.
- The installed app needs Git 2.36 or newer and nothing from the project's own toolchain: you can
  review Java on a machine that never had a JDK. Grammars and queries ship in the executable.

## Reviews

- A check-off carries the target the reader saw. If the list changed since, the check is refused
  and the reader decides again on the new list. A tick on one range is refused the same way.
- Only a whole item counts as read, for the count, for hiding and for required reading. Ticking
  its last range checks the item off.
- A check-off is saved to the list that it was made in, also when another one is open by then.
- The last choice counts, for a tick and for a mark, in whatever order a page's requests arrive, also
  when it closes. Another window's choices are never taken for older ones.
- Range ticks survive a new note, section or order. They go when the item's target changes. A new
  revision keeps them when the target and the text of each range are unchanged; they are not
  matched to ranges that moved.
- A mark on a changed file is for the file's name, mode and content on both sides, so a new commit
  that leaves the file alone keeps it, in every window, review and repository. Where an edit could go
  unseen, a file cannot be marked. Agents are not told of marks, and required reading asks for the
  list alone.
- A snapshot that left anything out, or holds a file that may differ from what Git would commit
  because a filter other than Git LFS applies to it, cannot satisfy a blocking gate. An approval
  must cover every byte that will ship.
- A file that Git calls unchanged is not listed as changed. Where only a filter program could
  tell, the program is not run, and both the person and the agent are told that the file may have
  changed.
- Reviews and comments saved by an earlier version stay readable after an upgrade. A person's
  record of past reviews must not be lost to a schema change.

## The window

- What you are reading never changes under you. A new revision arriving mid-review shows a
  notice, and you switch when you choose.
- A live update leaves a response you are typing, the code focus and the scroll position alone.
- A changing working tree does not close what a person opened. The window goes on to the next
  version, with the second pane, once the lists are closed; a hover card or marked text holds it for up to a
  minute, because a pointer can rest on a name for hours. While it stays it says so, without moving
  the code, and who looks for a file or a text finds what is there now. When the open file itself
  changed, it goes on only if no line on screen changes or moves.
- The links of what a person opens or comes back to are ready first. A window that follows a
  changing working tree goes after it, also when that window is the one in use. *Where used* there
  comes first, but only until the files change again.
- Nothing takes focus from a field you are typing in, such as a reply arriving or a notice
  appearing. Single letters are commands on the code, so stolen focus turns typing into commands.
- A control fills the bar or row it sits in, and its hover colour shows the whole area that
  reacts. There is no dead space around a small button: *Respond* is painted smaller than the bar, and
  takes a click over its full height.
- When rows change height (the window is resized, the font changes, wrapped lines are measured
  again), the row under the pointer stays where it is on screen.
- When the interface size changes, a list keeps its first visible row, and its chosen row stays in
  view if it was in view before.
- Every action is reachable from the command palette, whatever happens to its key. In a browser
  tab some keys belong to the browser, and not every browser lets a page take them.
- The client depends on nothing from the desktop shell, so everything also works in a paired
  browser. A browser opens only when a person asks for one. Without the shell nothing opens, and
  whoever asked is told so
  ([D1](decisions/platform.md#d1-application-shell)).
- Whatever a person can set about what the window shows, an agent can set too, because agents
  drive the window as a first-class interface
  ([D30](decisions/reading.md#d30-file-filters-in-the-explorer)).
- A key hint never changes with the focus or the pointer, also while the focus is in a text field,
  where a letter is typed. Only where letters are always text, as in a comment, it leaves them out.

## The code renderer

These are acceptance items for the custom renderer, and for its fallback if it is ever replaced
([D2](decisions/platform.md#d2-code-viewer)). The measurements are on [budgets.md](budgets.md).

- The target under the pointer is found correctly through wrapped lines, tabs, non-ASCII text,
  combining characters, right-to-left text, split view and removed lines. It stays correct while
  scrolling, while an answer streams in above it and through a resize, and it is found within a
  frame on every kind of row.
- A blurb opens under any line.
- Selection and copy work across rows that are not rendered.
- Search in the file, wrapped lines, unified and split view.
- It is usable with the keyboard alone and with a screen reader
  ([D15](decisions/reading.md#d15-pointing-not-a-cursor)).

## Navigation

- A jump happens only on what the code says. A match by name alone always shows a list, even of
  one entry, and says it may be incomplete while indexing runs
  ([D3](decisions/reading.md#d3-navigation-without-a-language-server)).
- A member access such as `x.get()` never jumps on spelling alone. It lists, except through
  `self` or `this` inside the enclosing type, and a declared receiver type only orders the list.
- For a name from a library, the useful answer is "defined outside this repository", and a jump
  to a local namesake misleads. An import that points outside the repository is a correct answer
  and shows the import line.
- The accuracy a language must reach to be called first class is the
  [navigation accuracy bar](budgets.md#navigation-accuracy-bar-proposed).

## Settings

- Agents and files refer to settings by key, so keys are stable.
