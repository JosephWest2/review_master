# Decisions: reading

Where a reason, an alternative or what would change a decision is missing, none was recorded.

## D3: Navigation without a language server

**Decision.** Navigation in tiers: a parser tier that is always on, an optional precise index and an
optional live language server. When the parser is unsure, it shows a ranked list instead of jumping.

**Status.** Accepted 2026-12-19. The parser and the index (D38) are built. The language-server tier is
not (see [planned.md](../planned.md#precise-navigation)).

**Reason.** A language server alone needs a checkout and usually a build, warms up slowly, covers one
snapshot, and may run code from the change under review. The parser alone has no types, and a tool that
silently jumps to the wrong place would not be trusted.

**What would change it.** A larger comparison on real diffs could justify recommending an index for a
language that misses the [accuracy bar](../budgets.md#navigation-accuracy-bar-proposed).

**Alternatives.** A language server only, or the parser only, for the reasons above. Tables of framework
names in the parser, for C# values named like their type: they would have fixed 84 of 109 such places in
12 C# trees, against 2,982 that are right without. A table is data to maintain, and an index answers
these.

## D15: Pointing, not a cursor

**Decision.** The mouse pointer names the target, and there is no text cursor. Single keys act on the
target. A selection or a clicked name overrides the pointer until you click away or press Esc. After a
jump the arrow keys move the target, so the viewer can be used without a mouse.

**Status.** Accepted 2026-12-19. Built. The symbols list is the box of D44.

**Reason.** Nothing is typed into the code here, so a cursor would only be a second pointer to move to
where the eyes already are.

**What would change it.** Nothing foreseen.

**Alternatives.** A text cursor, for the reason above. A Vim mode: there is no cursor for it to drive.

## D24: Solid code, a plain header and a curated reading list

**Decision.** Nothing is inserted between lines of code: threads, drafts, questions and annotations are
markers beside their lines and open over the code. The header is plain: the title, *Blocking* only when
the review blocks, and the options, with no counters and no sign of whether an agent listens. The
explorer shows every file. The reading list is curated and never filled from the diff.

**Status.** Accepted as built.

**Reason.** The reader sees the path the agent chose, and the explorer shows the rest.

**What would change it.** Nothing foreseen.

**Alternatives.** An *unlisted* item for every change that the list did not cover: the reader no longer
sees the agent's chosen path.

## D26: A right panel that can be put away

**Decision.** A left and a right panel, each of which can be put away. The right one holds the chat with
the assistant. The open item's note and the review's summary open at the top right. The first time a
review or its newest revision is opened, it opens on the summary, unless a link or an agent leads to a place.
Closed, the note is one button in the bar. Open, it is a pane over the code that can be moved anywhere in
the window and resized at its edges. *Collapse* takes it back to the top right, and it opens there the next
time. Until then it keeps its place for the next entries, also for a short note. Its size is kept, its place
is not. It opens by itself only where it leaves the lines of the entry in view, so a large one can stay
closed until it is asked for.

**Status.** From the owner 2026-12-11, the size of the note 2026-12-31 (#1247), the pane 2027-01-02 (#1271); a working reference, not final. The left panel, item note and
summary are built. The right panel and the chat are not.

**Reason.** The chat is also how a reading list gets written when there is none. Why a change is needed
comes before the code. Whether it was opened before is what the queue goes by, so opening a link to a
place counts too. The keys that step or check off first show the place under such a summary, because it
would be checked off unseen.

**Alternatives.** No right panel: no place for the chat. A summary card over the code: it covered the
code. Lists of threads and annotations in a panel: dropped in D24.

## D29: A compact comparison control that agents can set

**Decision.** Two pickers side by side, what you are at and what it is compared with, each showing only a
name. With no comparison the second reads *None*, in a different colour from a branch name. An agent can
set both.

**Status.** Accepted as built.

**Reason.** Spelling the comparison out took too much room. *None* in a branch's colour could be read as
a branch.

**Alternatives.** One merged control (`main -> sessions-to-db`): the two must be separate. Icons: likely
to confuse. A menu of kinds of comparison: overdone.

## D30: File filters in the explorer

**Decision.** A filter panel: Include and Exclude for paths, Contains and Lacks for the text in a file,
and Changed only for a comparison. There is no "all" option: everything shows until a filter is on. An
agent can set the filters.

**Status.** Accepted as built.

**Alternatives.** A switch between all files and changed files, which the panel replaced.

## D35: Documentation beside the code

**Decision.** As soon as a resolved name is underlined, a card shows its signature, where it comes from
and the start of its comment, beside the code or, when space is tight, above it. The source stays still.

**Status.** Accepted 2026-12-12. Built.

**Reason.** Reading often means checking several names in a row, and the reader keeps their place. The
text arrives with the links, with no request on pointer movement.

## D36: Go is parsed with a maintained fork of its grammar

**Decision.** Parse Go with `stefanvanburen/tree-sitter-go`, pinned by commit, instead of the last
upstream release, 0.25.0. The fork reads Go 1.26's `new(expr)` and Go 1.27's generic methods.

**Status.** Accepted 2026-12-20. Built ([#483](https://github.com/JosephWest2/review_master/issues/483)).

**Reason.** With 0.25.0 a file with either form had a parse error, and navigation after it was wrong or
lost: a few hundred files in large Go projects. Editors such as nvim-treesitter use the same fork.

**What would change it.** An upstream release that reads both forms, or the fork falling behind the
language as upstream did.

**Alternatives.** Waiting for upstream: the misreading stays. Vendoring a patched grammar: we carry its
upkeep. Working around it in navigation: each new syntax needs a repair, and highlighting stays wrong.

## D37: Navigation reads `Cargo.toml`

**Decision.** Rust navigation reads each package's library name and root, and the dependency tables of
the importing file's package, so that `use other_crate::Thing` jumps to the crate in the same repository.
Nothing is run, and a manifest that cannot be read leaves the answer as it was without it.

**Status.** Accepted 2026-12-20 (option C on
[#333](https://github.com/JosephWest2/review_master/issues/333)). Built.

**Reason.** Cargo sets the crate name in a `use` line, not the directory: a dependency can be renamed,
take its path from the workspace or have a library name of its own. In ten workspaces most imports across
crates gave a list before this. Reading only these fields needs no toolchain.

**What would change it.** An attached index or language server (D3) answering these imports.

**Alternatives.** Matching crate names to directory names: wrong for renames and `[lib] name`. Calling
`cargo metadata`: needs a toolchain and can run build code.

## D38: Indexers are fetched, builds run in the daemon

**Decision.**
- Review Master fetches each language's indexer itself, at the version, address and SHA-256 that its
  `index.<language>` setting pins, with the runtime it needs. The project supplies its own toolchain and
  dependencies.
- The daemon runs one build at a time, with the caller's toolchain variables. Whether an outer project
  covers an inner one is read from the finished index, because manifests do not say it reliably. Only a
  member of a Cargo workspace always belongs to that.
- A window may start builds by itself after one yes per repository, as an editor asks whether to trust a
  project. The window makes the offer, not agents. Such a build never replaces a current index. In Go it
  stays offline, because the settings that keep names of private modules from a public server can be
  missing. That was decided in the review of
  [#1140](https://github.com/JosephWest2/review_master/pull/1140), and the owner may overrule it.
- Java and C# builds run in a private copy, because scip-java has to start from nothing, which would
  delete the person's compiled classes, and a C# restore or target can write anywhere.
- A build whose inputs changed meanwhile is discarded, except for a commit, which leaves the files alone.
  In an unclear case it counts as changed. An index answers for every snapshot with the tree it was built
  for, and its inputs outside the tree are checked again before it is used.
- A precise answer wins. Where the index has nothing, or a symbol that is known to be uncertain, the
  parser answers, and a list that lacks something says so. A definition comes from another index only on
  proof that it is the one meant: equal names and versions are none
  ([#656](https://github.com/JosephWest2/review_master/issues/656)). In C and C++ a name that is also
  defined outside the repository is a list.
- A build removes the indexes that nobody can expect. One in a review, with a comment, in an open window
  or attached by hand is never removed, and in doubt an index counts as a commit's.

**Status.** Proposed. Built for Rust, TypeScript, JavaScript, Python and Go
([#491](https://github.com/JosephWest2/review_master/issues/491)), Java and C#
([#664](https://github.com/JosephWest2/review_master/issues/664)). Builds after one yes accepted
2026-12-28.

**Reason.** A pinned binary behaves the same on every machine and leaves the person's toolchain alone. An
indexer can take several gigabytes. A build runs the project's scripts, which opening a repository to
read it must not. A wrong jump is worse than the parser's answer.

**What would change it.** An indexer in the toolchain that release binaries cannot match, or measurements
showing that reviews need indexes of commits other than the one checked out.

**Alternatives.** The rustup `rust-analyzer`: adding it changes the person's toolchain. Building at a
commit in a temporary checkout: a second full build for each commit. One index for all projects: a
failure in one costs them all. Asking about builds in a dialog, or again later: the parser answers
meanwhile, and an offer left alone is an answer. Keeping the indexes of all commits: 1 GB in two hours
beside an agent (#1078).

## D41: A second pane instead of Peek

**Decision.** The code view is there twice. `v` opens in the second pane and `g` in the main one,
wherever the name is. The second pane stays until the person closes it, has a history of its own, and
shows one side of a file in the version of the main pane. The keys act in the pane that the pointer last
moved in or the wheel last turned in.

**Status.** From the owner 2026-12-28 ([#133](https://github.com/JosephWest2/review_master/issues/133)).
Built.

**Reason.** Who explores code keeps one place as a reference while the other moves, and a card that
closed with the next jump could not be that. Both panes use one renderer, because in Peek's own each
feature had to be built again and differed a little.

**What would change it.** A wish for a third place, or for tabs in one.

**Alternatives.** Letting Peek stay open: a second renderer to keep equal. A selected name that keeps the
keys across panes: `v` in the second pane would open the clicked name again. Layouts in the second pane:
a definition has one side.

## D42: Markdown opens as a page

**Decision.** A Markdown file opens as a page wherever it is opened, also in a comparison and at lines.
The source opens for old lines, a deleted file, a search match, a jump, a comment, a step to a change,
and lines of which none has a place on the page, such as a comment. One line above the page says, each
with a way there, that the file changed, which lines of the entry have text that the page lacks, such as
HTML, and how many discussions are open. An entry with such lines goes to the source once before it is
checked off. An entry for a whole file does not, because the line names all that the page lacks.

**Status.** From the owner 2026-12-31 (#1236).

**Reason.** Prose is written to be read as a page. A page must not hide that a file changed, and an
entry must not be checked off when text of it was never on screen. In 24 READMEs of well-known projects
11 of 123 entries with lines had such text, too many to do without that rule.

**What would change it.** A page that marks what changed in it could take steps to changes too.

**Alternatives.** The source in a comparison, as before; `viewer.markdown` still offers it. The source as
soon as one line has no place: 36 of the 123 opened so, many only for definitions of links or comments.

## D44: A name is found in the parser's index

**Decision.** One box finds functions, classes, methods, types and constants in all files or in the open
one. The daemon searches its parser index for each key that is typed, and keeps no other list of names.
While files are still to come it says so, and an empty answer says which files it is about.

**Status.** From the owner 2026-12-30 ([#1235](https://github.com/JosephWest2/review_master/issues/1235)):
one box for both. The rest is built and proposed.

**Reason.** A large project has 800,000 such names. The index holds them already, and reading them all
takes less than a tenth of a second ([budgets.md](../budgets.md)).

**What would change it.** Projects where typing gets slow.

**Alternatives.** All names in the page, as *Find a file* has all paths: tens of megabytes to send and to
keep. A sorted copy in the daemon: more memory for each project. A precise index: it has no better kinds,
and only some projects have one. A list in a side panel: the owner chose the box.
