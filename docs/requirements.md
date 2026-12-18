# Requirements

What a change must keep that the code and its tests do not already say, each with its reason
where the reason is not obvious. The design rules in [AGENTS.md](../AGENTS.md#the-design) are
requirements too and are not repeated here. Security rules are in [security.md](security.md),
performance budgets in [budgets.md](budgets.md), and priorities and scope in
[overview.md](overview.md).

## Out of the box

Everything works with no configuration ([AGENTS.md](../AGENTS.md#the-design) states the rule).
A feature that cannot work without setup is justified on this page, and its setup is one step.

- A person never tells Review Master what language a repository uses, where its source roots
  are or how it builds.
- The installed app needs Git 2.36 or newer and nothing from the project's own toolchain: you can
  review Java on a machine that never had a JDK. Grammars and queries ship in the executable.

## Reviews

- A check-off carries the target the reader saw. If the list changed since, the check is refused
  and the reader decides again on the new list.
- A snapshot that left anything out or holds raw filtered changes cannot satisfy a blocking gate,
  because an approval must cover every byte that will ship. No test pins this yet.
- Reviews and comments saved by an earlier version stay readable after an upgrade. A person's
  record of past reviews must not be lost to a schema change.

## The window

- What you are reading never changes under you. A new revision arriving mid-review shows a
  notice, and you switch when you choose.
- A live update leaves a response you are typing, the code focus and the scroll position alone.
- Nothing takes focus from a field you are typing in, such as a reply arriving or a notice
  appearing. Single letters are commands on the code, so stolen focus turns typing into commands.
- When rows change height (the window is resized, the font changes, wrapped lines are measured
  again), the row under the pointer stays where it is on screen.
- Every action is reachable from the command palette, whatever happens to its key. In a browser
  tab some keys belong to the browser, and not every browser lets a page take them.
- The client depends on nothing from the desktop shell, so everything also works in a paired
  browser. The browser is the fallback when the shell is missing or broken
  ([D1](decisions/platform.md#d1-application-shell)).
- Whatever a person can set about what the window shows, an agent can set too, because agents
  drive the window as a first-class interface
  ([D30](decisions/reading.md#d30-file-filters-in-the-explorer)).

## The code renderer

These are acceptance items for the custom renderer, and for its fallback if it is ever replaced
([D2](decisions/platform.md#d2-code-viewer)). The measurements are on [budgets.md](budgets.md).

- The target under the pointer is found correctly through wrapped lines, tabs, non-ASCII text,
  combining characters, right-to-left text, split view and removed lines. It stays correct while
  scrolling, while an answer streams in above it and through a resize, and it is found within a
  frame on every kind of row.
- A blurb opens under any line.
- Selection and copy work across rows that are not rendered.
- Search in the file works with wrapped lines and in unified and split view.
- It is usable with the keyboard alone and with a screen reader
  ([D15](decisions/reading.md#d15-pointing-not-a-cursor)).

## Navigation

- A jump happens only on what the code says. A match by name alone always shows a list, even of
  one entry, and says it may be incomplete while indexing runs. A tool that sometimes jumps to
  the wrong place without saying so would not be trusted
  ([D3](decisions/reading.md#d3-navigation-without-a-language-server)).
- A member access such as `x.get()` never jumps on spelling alone. It lists, except through
  `self` or `this` inside the enclosing type, and a declared receiver type only orders the list.
  A confident jump to an unrelated `get` on a library type costs that trust.
- For a name from a library, the useful answer is "defined outside this repository", and a jump
  to a local namesake misleads. An import that points outside the repository is a correct answer
  and shows the import line.
- The accuracy a language must reach to be called first class is the
  [navigation accuracy bar](budgets.md#navigation-accuracy-bar-proposed).
- Kotlin, Swift, Ruby, Zig and Lua are navigation goals; the levels and goals are in
  [planned.md](planned.md#precise-navigation).

## Settings

- Agents and files refer to settings by key, so keys are stable. A renamed setting keeps working
  under its old key, and `rvw config` says what it became. Not built yet: no setting has been
  renamed, and the registry has no field for old keys.
